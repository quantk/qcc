import { describe, expect, it } from "vitest";

import type { AgentWait, Item, Thread } from "../api/protocol.gen";
import {
  COMPLETED_SHOWN_MS,
  type CommandItem,
  activityTitle,
  activityThreads,
  activityTone,
  backgroundActivities,
  blockText,
  countParts,
  groupSpawns,
  isDismissible,
  isSpawnItem,
  isWaitItem,
  spawnCount,
  spawnedThreads,
  subthreadState,
  summarize,
  waitedIds,
} from "./subthreads";
import type { Entry } from "./timeline";

const P = "thr_" + "0".repeat(32);
const A = "thr_" + "a".repeat(32);
const B = "thr_" + "b".repeat(32);
const C = "thr_" + "c".repeat(32);

function thread(id: string, more: Partial<Thread> = {}): Thread {
  return { id, provider: "echo", cwd: "/work", parent: P, status: "idle", created_at: 1000, updated_at: 1000, last_seq: 1, ...more } as Thread;
}

const running = (id: string, more: Partial<Thread> = {}) => thread(id, { status: "active", ...more });
const done = (id: string, at = 5000) => thread(id, { last_turn_status: "completed", last_turn_at: at, updated_at: at });
const failed = (id: string, at = 5000) => thread(id, { last_turn_status: "failed", last_turn_at: at, updated_at: at });
const asking = (id: string, type: "approval" | "questions" = "approval") =>
  running(id, {
    pending_interactions: [
      { id: "i", request: type === "approval" ? { type, title: "Run rm", options: [] } : { type, questions: [] } },
    ] as Thread["pending_interactions"],
  });

function command(command: string, more: Partial<CommandItem> = {}): CommandItem {
  return { type: "command", id: `cmd-${command.length}`, command, status: "completed", exit_code: 0, ...more } as CommandItem;
}

function entry(item: Item, ts = 1000, endTs?: number, key = `k${ts}`): Entry {
  return { kind: "item", key, ts, endTs, item };
}

const user = (ts: number): Entry => ({ kind: "user", key: `u${ts}`, ts, text: "go", notes: [], attachments: [], steered: false, queued: false });

const byId = (...threads: Thread[]) => Object.fromEntries(threads.map((t) => [t.id, t]));

describe("reading qcc commands", () => {
  it("knows a spawn however qcc is called", () => {
    expect(spawnCount(`qcc thread spawn --prompt "a"`)).toBe(1);
    expect(spawnCount(`"$QCC_BIN" thread spawn --prompt a && "$QCC_BIN" thread spawn --prompt b`)).toBe(2);
    expect(spawnCount(`/home/me/.local/bin/qcc thread spawn --model haiku`)).toBe(1);
    expect(spawnCount(`\${QCC_BIN} thread spawn`)).toBe(1);
    expect(spawnCount(`qcc thread list`)).toBe(0);
    expect(spawnCount(`echo "my-qcc thread spawn"`)).toBe(0);
  });

  it("knows a spawn wherever the line runs it", () => {
    expect(spawnCount(`cd /w && FOO=1 qcc thread spawn --prompt a`)).toBe(1);
    expect(spawnCount(`for p in a b; do qcc thread spawn --prompt "$p"; done`)).toBe(1);
    expect(spawnCount(`id=$(qcc thread spawn --prompt a) && echo "$(qcc thread spawn --prompt b)"`)).toBe(2);
    expect(spawnCount(`start() { qcc thread spawn --prompt "$1"; }; start a`)).toBe(1);
    expect(spawnCount(`bash -lc 'qcc thread spawn --prompt a'`)).toBe(1);
    expect(spawnCount(`qcc thread spawn --prompt "$(cat <<'EOF'\nRun \`QCC_SOCKET=/s qcc thread spawn\`, don't ask\nEOF\n)"`)).toBe(1);
  });

  it("takes no mention of a spawn or a wait for one", () => {
    for (const verb of ["spawn", `wait ${A}`]) {
      expect(isSpawnItem(command(`qcc thread ${verb} --help`, { status: "pending" }))).toBe(false);
      for (const text of [
        `qcc thread ${verb} --help | head -50`,
        `grep -rn 'qcc thread ${verb}' docs`,
        `cat > run.sh <<'EOF'\nqcc thread ${verb}\nEOF`,
        `git commit -m "Describe \\\`qcc thread ${verb}\\\`"`,
        `ls # qcc thread ${verb}`,
        `./dev qcc thread ${verb}`,
        `QCC_SOCKET=/tmp/d.sock qcc thread ${verb}`,
        `export QCC_DATA_DIR=/tmp/d; qcc thread ${verb}`,
      ]) {
        expect(spawnCount(text), text).toBe(0);
        if (!text.includes("--help")) expect(waitedIds(text), text).toBeNull();
      }
    }
  });

  it("takes the ids a wait is given", () => {
    expect(waitedIds(`qcc thread wait ${A} ${B}`)).toEqual([A, B]);
    expect(waitedIds(`qcc thread wait --any ${A}`)).toEqual([A]);
    expect(waitedIds(`qcc thread show ${A}`)).toBeNull();
    expect(waitedIds(`qcc thread wait`)).toBeNull();
    expect(waitedIds(`qcc thread wait ${A} & qcc thread wait ${B}; qcc thread show ${C}`)).toEqual([A, B]);
  });

  it("draws a spawn as subthreads only while it runs or once it printed ids", () => {
    expect(isSpawnItem(command("qcc thread spawn --prompt a", { status: "pending" }))).toBe(true);
    expect(isSpawnItem(command("qcc thread spawn --prompt a", { output: `${A}\n` }))).toBe(true);
    expect(isSpawnItem(command("qcc thread spawn --prompt a", { output: "qcc: no such provider", exit_code: 1 }))).toBe(false);
    expect(isWaitItem(command(`qcc thread wait ${A}`))).toBe(true);
    expect(isWaitItem(command(`git status`))).toBe(false);
  });
});

describe("a subthread's state", () => {
  it("is finer than the thread's status", () => {
    expect(subthreadState(running(A))).toBe("running");
    expect(subthreadState(running(A, { environment: { id: "git-worktree", source_dir: "/w", state: "pending" } }))).toBe("starting");
    expect(subthreadState(asking(A))).toBe("attention");
    expect(subthreadState(done(A))).toBe("completed");
    expect(subthreadState(failed(A))).toBe("failed");
    expect(subthreadState(thread(A, { status: "failed" }))).toBe("failed");
    expect(subthreadState(thread(A, { last_turn_status: "interrupted" }))).toBe("cancelled");
    expect(subthreadState(thread(A))).toBe("idle");
  });
});

describe("summarizing a group", () => {
  it("is spawning while threads are still being created", () => {
    const summary = summarize([running(A)], 2);
    expect(summary.phase).toBe("spawning");
    expect(summary.segments).toEqual(["running", "pending", "pending"]);
    expect(blockText(summary, [running(A)]).title).toBe("Creating 3 subthreads");
  });

  it("is running, partly completed, with the counts most pressing first", () => {
    const threads = [done(A), running(B), running(C)];
    const summary = summarize(threads);
    expect(summary.phase).toBe("running");
    expect(summary.finished).toBe(1);
    expect(countParts(summary, threads).map((part) => part.text)).toEqual(["2 running", "1 completed"]);
    expect(blockText(summary, threads).title).toBe("3 subthreads");
  });

  it("needs attention when one waits for the user, and names what for", () => {
    const threads = [asking(A), running(B), running(C)];
    const summary = summarize(threads);
    expect(summary.phase).toBe("attention");
    expect(blockText(summary, threads).detail).toBe("1 needs approval · 2 running");
    expect(blockText(summarize([asking(A, "questions")]), [asking(A, "questions")]).detail).toBe("1 needs an answer");
  });

  it("settles into completed, finished with errors, or cancelled", () => {
    const all = [done(A), done(B), done(C)];
    expect(summarize(all).phase).toBe("completed");
    expect(blockText(summarize(all), all)).toEqual({ title: "3 subthreads completed", detail: "All agents finished" });

    const errors = [done(A), done(B), failed(C)];
    expect(summarize(errors).phase).toBe("failed");
    expect(blockText(summarize(errors), errors)).toEqual({ title: "3 subthreads finished", detail: "2 completed · 1 failed" });

    const stopped = [done(A), thread(B, { last_turn_status: "interrupted" }), thread(C, { archived: true })];
    expect(summarize(stopped).phase).toBe("cancelled");
    expect(blockText(summarize(stopped), stopped).detail).toBe("1 completed · 2 cancelled");
  });
});

describe("threads of spawn steps", () => {
  it("keeps the printed ids of threads started here, and counts what a running spawn still creates", () => {
    const known = byId(running(A), running(B), thread(C, { parent: "someone else" }));
    const steps = [
      { item: command("qcc thread spawn --prompt a", { output: `${A}\n` }), ts: 900 },
      { item: command("qcc thread spawn --prompt b && qcc thread spawn --prompt c", { status: "pending", output: `${B}\n` }), ts: 950 },
    ];
    const spawned = spawnedThreads(steps, P, known);
    expect(spawned.threads.map((t) => t.id)).toEqual([A, B]);
    expect(spawned.pending).toBe(1);
    expect(spawned.startedAt).toBe(900);
    // Another thread's id in the output is not one of these.
    expect(spawnedThreads([{ item: command("qcc thread spawn", { output: C }), ts: 1 }], P, known).threads).toEqual([]);
  });

  it("groups spawns in a row into one block, across thinking with nothing to show", () => {
    const silent: Item = { type: "reasoning", id: "r", text: "", status: "completed" } as Item;
    const message: Item = { type: "agentMessage", id: "m", text: "Started", status: "completed" } as Item;
    const rows = [
      entry(command("qcc thread spawn --prompt a", { output: A }), 1),
      entry(silent, 2),
      entry(command("qcc thread spawn --prompt b", { output: B }), 3),
      entry(message, 4),
      entry(command("qcc thread spawn --prompt c", { output: C }), 5),
    ];
    const grouped = groupSpawns(rows as Extract<Entry, { kind: "item" }>[]);
    expect(grouped.map((row) => row.kind)).toEqual(["subthreads", "item", "subthreads"]);
    expect(grouped[0]!.kind === "subthreads" && grouped[0]!.entries.length).toBe(2);
  });
});

describe("the activity bar", () => {
  const spawnDone = entry(command("qcc thread spawn --prompt a && qcc thread spawn --prompt b", { output: `${A}\n${B}\n` }), 1000, 1100, "spawn");

  it("shows a spawn while it runs", () => {
    const spawning = entry(command("qcc thread spawn --prompt a", { status: "pending" }), 1000, undefined, "spawn");
    const activities = backgroundActivities({ thread: thread(P, { parent: null }), entries: [user(900), spawning], threads: {}, now: 2000 });
    expect(activities.map((activity) => activity.kind)).toEqual(["spawn"]);
    expect(activityTitle(activities[0]!)).toBe("Spawning 1 subthread");
  });

  it("shows threads working on their own, by their state, and words the title by whether the agent waits", () => {
    const threads = byId(running(A), running(B));
    const parent = thread(P, { parent: null, status: "active" });
    const own = backgroundActivities({ thread: parent, entries: [user(900), spawnDone], threads, now: 2000 });
    expect(own.map((activity) => activity.kind)).toEqual(["wait"]);
    expect(activityTitle(own[0]!)).toBe("2 subthreads running");
    expect(activityThreads(own[0]!).map((child) => child.id)).toEqual([A, B]);

    const wait = entry(command(`qcc thread wait ${A} ${B}`, { status: "pending" }), 1200, undefined, "wait");
    const activities = backgroundActivities({ thread: parent, entries: [user(900), spawnDone, wait], threads, now: 2000 });
    expect(activities.map((activity) => activity.kind)).toEqual(["wait"]);
    expect(activityTitle(activities[0]!)).toBe("Waiting on 2 subthreads");
  });

  it("does not show another thread's subthreads, nor archived ones", () => {
    const parent = thread(P, { parent: null });
    const threads = byId(running(A, { parent: "someone else" }), running(B, { archived: true }), running(C, { hidden: true }));
    expect(backgroundActivities({ thread: parent, entries: [user(900)], threads, now: 2000 })).toEqual([]);
  });

  it("counts down as they finish and says when one needs attention", () => {
    const parent = thread(P, { parent: null, status: "active" });
    const wait = entry(command(`qcc thread wait ${A} ${B}`, { status: "pending" }), 1200, undefined, "wait");
    const partly = backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads: byId(done(A), running(B)), now: 2000 });
    expect(activityTitle(partly[0]!)).toBe("Waiting on 1 subthread");
    const attention = backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads: byId(done(A), asking(B)), now: 2000 });
    expect(activityTitle(attention[0]!)).toBe("1 subthread needs attention");
    expect(activityTone(attention[0]!)).toBe("attention");
  });

  it("does not wait on none: settled threads read as done before the command returns", () => {
    const parent = thread(P, { parent: null, status: "active" });
    const wait = entry(command(`qcc thread wait ${A} ${B}`, { status: "pending" }), 1200, undefined, "wait");
    const [activity] = backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads: byId(done(A), done(B)), now: 6000 });
    expect(activityTitle(activity!)).toBe("All subthreads completed");
    expect(activityTone(activity!)).toBe("done");
  });

  it("says briefly that all completed, then goes", () => {
    const parent = thread(P, { parent: null, status: "active" });
    const wait = entry(command(`qcc thread wait ${A} ${B}`, { output: "…" }), 1200, 5000, "wait");
    const threads = byId(done(A, 4900), done(B, 5000));
    const now = backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads, now: 5000 + 1000 });
    expect(activityTitle(now[0]!)).toBe("All subthreads completed");
    expect(activityTone(now[0]!)).toBe("done");
    expect(backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads, now: 5000 + COMPLETED_SHOWN_MS })).toEqual([]);
  });

  it("keeps a failure until it is dismissed or the user sends the next message", () => {
    const parent = thread(P, { parent: null });
    const wait = entry(command(`qcc thread wait ${A} ${B}`, { output: "…", exit_code: 1 }), 1200, 5000, "wait");
    const threads = byId(done(A), failed(B));
    const later = 5000 + 60 * COMPLETED_SHOWN_MS;
    const [failure] = backgroundActivities({ thread: parent, entries: [user(900), spawnDone, wait], threads, now: later });
    expect(activityTitle(failure!)).toBe("1 subthread failed");
    expect(isDismissible(failure!)).toBe(true);
    expect(
      backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads, now: later, dismissed: new Set([failure!.key]) }),
    ).toEqual([]);
    expect(backgroundActivities({ thread: parent, entries: [spawnDone, wait, user(9000)], threads, now: later })).toEqual([]);
  });

  it("says what the user stopped, until the agent hears of it or the line is put away", () => {
    const task = { id: "t1", kind: "command" as const, label: "npm run dev", background: true };
    const parent = thread(P, { parent: null, stopped: [task] });
    const [stopped] = backgroundActivities({ thread: parent, entries: [], threads: {}, now: 3000 });
    expect(activityTitle(stopped!)).toBe("Stopped npm run dev");
    expect(isDismissible(stopped!)).toBe(true);
    const dismissed = new Set([stopped!.key]);
    expect(backgroundActivities({ thread: parent, entries: [], threads: {}, now: 3000, dismissed })).toEqual([]);
    // Another one stopped after that is news; what still runs comes first.
    const more = thread(P, {
      parent: null,
      stopped: [task, { ...task, id: "t2" }],
      waits: [{ id: "t3", kind: "command", label: "make", passive: true, can_stop: true }],
    });
    const both = backgroundActivities({ thread: more, entries: [], threads: {}, now: 3000, dismissed });
    expect(both.map(activityTitle)).toEqual(["make", "Stopped 2 background tasks"]);
  });

  it("follows a wait sent to the background while the agent says it waits on that task", () => {
    const task: AgentWait = { id: "bwl6mh2v4", kind: "command", label: "Wait for the subthreads" };
    const wait = entry(
      command(`qcc thread wait ${A} ${B}`, { output: "Command running in background with ID: bwl6mh2v4" }),
      1200,
      1210,
      "wait",
    );
    const parent = thread(P, { parent: null, waits: [task] });
    const activities = backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads: byId(running(A), running(B)), now: 3000 });
    // The task is the wait itself, not a background command of its own.
    expect(activities.map((activity) => activity.kind)).toEqual(["wait"]);
    expect(activities[0]!.kind === "wait" && activities[0]!.endedAt).toBeUndefined();
  });

  it("follows a background wait whose step is still open and names its task", () => {
    const task: AgentWait = { id: "b1", kind: "command", label: "Wait" };
    const wait = entry(
      command(`qcc thread wait ${A}`, { status: "pending", task: { id: "b1", background: true } }),
      1200,
      undefined,
      "wait",
    );
    const parent = thread(P, { parent: null, waits: [task] });
    const activities = backgroundActivities({ thread: parent, entries: [spawnDone, wait], threads: byId(running(A)), now: 3000 });
    expect(activities.map((activity) => activity.kind)).toEqual(["wait"]);
  });

  it("leads each background task to the entry that started it", () => {
    const tool = (item: Partial<Extract<Item, { type: "tool" }>>): Item =>
      ({ id: "tool", status: "completed", type: "tool", name: "Agent", input: {}, ...item }) as Item;
    const waits: AgentWait[] = [
      { id: "bk1x9", kind: "command", label: "Build" },
      { id: "ag7", kind: "agent", label: "Look around" },
      { id: "mon42", kind: "monitor", label: "Watch the log" },
      { id: "gone1", kind: "command", label: "Not in the timeline" },
    ];
    const entries = [
      entry(command("cargo build", { output: "Command running in background with ID: bk1x9" }), 1500, undefined, "build"),
      entry(tool({ id: "a", subagent: { description: "Look around", wait: "ag7" } }), 1600, undefined, "agent"),
      // A sub-agent that is not this one, though its prompt may say the id.
      entry(tool({ id: "b", output: "ag7", subagent: { description: "Other", wait: "ag8" } }), 1700, undefined, "other"),
      entry(tool({ id: "m", name: "Monitor", output: '{"taskId":"mon42"}' }), 1800, undefined, "monitor"),
    ];
    const [background] = backgroundActivities({ thread: thread(P, { parent: null, waits }), entries, threads: {}, now: 2000 });
    expect(background!.kind === "background" && background!.waits.map((known) => known.entryKey)).toEqual([
      "build",
      "agent",
      "monitor",
      undefined,
    ]);
  });

  it("keeps showing a wait left to the background in an earlier turn, with its threads and without a task of its own", () => {
    const task: AgentWait = { id: "bwl6mh2v4", kind: "command", label: "Wait for child thread to finish" };
    const wait = entry(command(`qcc thread wait ${A}`, { output: "Command running in background with ID: bwl6mh2v4" }), 1200, 1210, "wait");
    const parent = thread(P, { parent: null, waits: [task] });
    const entries = [user(900), spawnDone, wait, user(3000)];
    const activities = backgroundActivities({ thread: parent, entries, threads: byId(running(A), running(B)), now: 4000 });
    expect(activities.map((activity) => activity.kind)).toEqual(["wait"]);
    expect(activityTitle(activities[0]!)).toBe("Waiting on 2 subthreads");
    expect(activityThreads(activities[0]!).map((child) => child.id)).toEqual([A, B]);
  });

  it("lists a thread that waits for the user, waited on or not", () => {
    const parent = thread(P, { parent: null });
    const activities = backgroundActivities({ thread: parent, entries: [spawnDone], threads: byId(asking(A), running(B)), now: 2000 });
    expect(activities.map((activity) => activity.kind)).toEqual(["wait"]);
    expect(activityTone(activities[0]!)).toBe("attention");
    expect(activityTitle(activities[0]!)).toBe("1 subthread needs attention");
  });

  it("drops what settled before the user's latest message, and keeps what still runs", () => {
    const parent = thread(P, { parent: null });
    const threads = byId(failed(A, 2000), running(B));
    const entries = [user(900), spawnDone, user(3000)];
    const [activity] = backgroundActivities({ thread: parent, entries, threads, now: 100_000 });
    expect(activityThreads(activity!).map((child) => child.id)).toEqual([B]);
    expect(backgroundActivities({ thread: parent, entries, threads: byId(failed(A, 2000), done(B, 2500)), now: 100_000 })).toEqual([]);
  });

  it("shows the agent's own background work and the worktree being made", () => {
    const parent = thread(P, {
      parent: null,
      status: "active",
      environment: { id: "git-worktree", source_dir: "/w", state: "pending" },
      waits: [{ id: "bk1x9", kind: "command", label: "Build" }],
    });
    const build = entry(command("cargo build", { output: "Command running in background with ID: bk1x9" }), 1500);
    const activities = backgroundActivities({ thread: parent, entries: [build], threads: {}, now: 2000 });
    expect(activities.map((activity) => activity.kind)).toEqual(["environment", "background"]);
    expect(activities.map(activityTitle)).toEqual(["Preparing worktree", "Running cargo build"]);

    const failedEnv = thread(P, { parent: null, environment: { id: "git-worktree", source_dir: "/w", state: "failed" } });
    const [failure] = backgroundActivities({ thread: failedEnv, entries: [], threads: {}, now: 0 });
    expect(activityTone(failure!)).toBe("failed");
  });

  it("puts the most pressing activity first", () => {
    const parent = thread(P, { parent: null, status: "active", waits: [{ id: "t", kind: "timer", label: "Check again", at: 10_000 }] });
    const activities = backgroundActivities({ thread: parent, entries: [], threads: byId(asking(B)), now: 2000 });
    expect(activities[0]!.kind).toBe("wait");
    expect(activities.at(-1)!.kind).toBe("background");
  });
});
