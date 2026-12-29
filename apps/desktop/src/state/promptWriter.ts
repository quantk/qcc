// The agent at work on the prompt of the pre-review: what it was asked, how its thread goes
// and what it wrote. It hands the text to whoever shows it and changes no settings.

import type { Question, Thread, ThreadId } from "../api/protocol.gen";
import { errorMessage } from "../util/format";
import { type Clarified, type PromptRequest, QUESTIONS_MAX, clarification, promptRequest, readReply, revision } from "./promptHelper";
import type { PickedAgent } from "./reviewAgent";
import { type Exchange, exchangesOf, questionState } from "./reviewQuestions";
import { failureText } from "./selectors";
import type { Timeline } from "./timeline";

export type WriterCalls = {
  start(agent: PickedAgent, text: string): Promise<Thread>;
  send(thread: ThreadId, text: string): Promise<void>;
  end(thread: ThreadId): void;
};

export type WriterPhase =
  | { kind: "idle" }
  | { kind: "working" }
  /** It wants something only the user can give, such as leave to run a command. */
  | { kind: "waiting"; requests: Exchange["requests"] }
  | { kind: "question"; question: Question }
  /** `said`: an answer that is no prompt, as it is. */
  | { kind: "failed"; why: string; said?: string };

export type WriterState = {
  phase: WriterPhase;
  thread: ThreadId | null;
  /** The prompt, once there is one; the user edits it too. */
  text: string | null;
};

/** What stays the same through all of it. */
export type WriterBase = Omit<PromptRequest, "clarified" | "redo">;

export class PromptWriter {
  private state: WriterState;
  private listeners = new Set<() => void>();
  private asked: { agent: PickedAgent; request: PromptRequest } | null = null;
  private sent = 0;
  /** When the turn before the one waited for ended. */
  private endedBefore: number | null = null;
  /** An answer to a start given up meanwhile is told by it. */
  private run = 0;

  constructor(
    private readonly calls: WriterCalls,
    text: string | null = null,
  ) {
    this.state = { phase: { kind: "idle" }, thread: null, text };
  }

  getState = (): WriterState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private set(patch: Partial<WriterState>) {
    this.state = { ...this.state, ...patch };
    for (const listener of this.listeners) listener();
  }

  private fail = (why: string, said?: string) => this.set({ phase: { kind: "failed", why, said } });

  /** A new prompt from the answers; the one written before goes. */
  write(agent: PickedAgent, base: WriterBase): Promise<void> {
    this.set({ text: null });
    return this.begin(agent, { ...base, clarified: [] });
  }

  /** From the start, in a thread of its own: whatever became of the one before. */
  private async begin(agent: PickedAgent, request: PromptRequest): Promise<void> {
    this.release();
    const run = this.run;
    this.asked = { agent, request };
    this.set({ phase: { kind: "working" } });
    try {
      const { id } = await this.calls.start(agent, promptRequest(request));
      if (run !== this.run) return this.calls.end(id);
      this.sent = 1;
      this.endedBefore = null;
      this.set({ thread: id });
    } catch (error) {
      if (run === this.run) this.fail(errorMessage(error));
    }
  }

  /** In the same conversation, or in a new one that is told all of it if that one is gone. */
  private async goOn(agent: PickedAgent, request: PromptRequest, text: string): Promise<void> {
    const { thread } = this.state;
    // Another agent chosen meanwhile knows nothing of the conversation.
    if (!thread || !this.asked || !sameChoice(agent, this.asked.agent)) return this.begin(agent, request);
    const run = this.run;
    this.asked = { agent, request };
    this.sent += 1;
    this.endedBefore = this.lastEnd;
    this.set({ phase: { kind: "working" } });
    try {
      await this.calls.send(thread, text);
    } catch {
      if (run === this.run) await this.begin(agent, request);
    }
  }

  answer(clarified: Clarified): Promise<void> {
    if (!this.asked) return Promise.resolve();
    const { agent, request } = this.asked;
    const next = { ...request, clarified: [...request.clarified, clarified] };
    return this.goOn(agent, next, clarification(next));
  }

  /** `text` stays until there is another. */
  redo(agent: PickedAgent, base: WriterBase, wish: string): Promise<void> {
    const redo = { text: this.state.text ?? "", wish };
    return this.goOn(agent, { ...base, clarified: this.asked?.request.clarified ?? [], redo }, revision(redo));
  }

  /** The same again, from the start: the conversation may be what went wrong. */
  retry(agent: PickedAgent): Promise<void> {
    return this.asked ? this.begin(agent, this.asked.request) : Promise.resolve();
  }

  edit = (text: string | null) => this.set({ text });

  /** Gives up what is under way; what was written stays. */
  stop = () => {
    this.release();
    this.set({ phase: { kind: "idle" } });
  };

  private release() {
    this.run += 1;
    const { thread } = this.state;
    if (thread) {
      this.calls.end(thread);
      this.set({ thread: null });
    }
  }

  private lastEnd: number | null = null;

  /** How its thread stands now, and what was said in it. */
  observe(thread: Thread | undefined, timeline: Timeline | undefined) {
    const { phase } = this.state;
    if (!thread || thread.id !== this.state.thread) return;
    this.lastEnd = thread.last_turn_at ?? null;
    if (phase.kind !== "working" && phase.kind !== "waiting") return;
    if (thread.archived) return this.fail("The agent was stopped: qcc was restarted, or it was left alone for an hour.");
    if (!timeline || timeline.lastSeq < thread.last_seq) return;
    const exchanges = exchangesOf(timeline).filter(({ queueId }) => queueId === undefined);
    const exchange = exchanges.length < this.sent ? undefined : exchanges.at(-1);
    const state = questionState(thread);
    if (state === "waiting" && exchange && exchange.requests.length > 0) {
      return this.set({ phase: { kind: "waiting", requests: exchange.requests } });
    }
    // A turn that ended before the last message is not the answer to it.
    const over = thread.status === "failed" || (exchange !== undefined && this.lastEnd !== this.endedBefore);
    if (state === "working" || state === "waiting" || !over) {
      if (phase.kind !== "working") this.set({ phase: { kind: "working" } });
      return;
    }
    if (state === "failed") return this.fail(exchange?.error ?? failureText(thread));
    if (state === "limited") return this.fail(exchange?.error ?? "The agent hit a usage limit.");
    if (state === "stopped") return this.fail("The agent was stopped before it answered.");
    const said = exchange?.answer ?? "";
    const reply = readReply(said);
    switch (reply.kind) {
      case "prompt":
        return this.set({ phase: { kind: "idle" }, text: reply.text });
      case "question":
        // One that asks on and on, or in place of a revision, would never get to it.
        if (this.asked?.request.redo || (this.asked?.request.clarified.length ?? 0) >= QUESTIONS_MAX) {
          return this.fail("The agent asked again instead of writing the prompt.", said);
        }
        return this.set({ phase: { kind: "question", question: reply.question } });
      case "unread":
        return this.fail(said ? "The agent answered with something other than a prompt." : "The agent said nothing.", said || undefined);
    }
  }
}

const sameChoice = (a: PickedAgent, b: PickedAgent): boolean => a.provider === b.provider && a.model === b.model && a.effort === b.effort;
