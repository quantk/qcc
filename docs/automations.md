# Automations

An automation is a prompt the daemon sends an agent on a schedule: "every hour, look at the failing
CI jobs", "every weekday at nine, summarize what changed in the repository". On its schedule qcc
starts a thread with the prompt, exactly as `qcc thread spawn` would, and records the run.

```sh
qcc automation add "Morning summary" --schedule "0 9 * * mon-fri" \
    --prompt "Summarize yesterday's commits and open TODOs" \
    --provider claude-code --model haiku --cwd ~/src/app --permission-mode accept-edits
qcc automation list                    # when each runs next and how its last run went
qcc automation show "Morning summary"  # its settings and its latest runs, with their threads
qcc automation run "Morning summary"   # run it now; its schedule goes on as before
qcc automation edit "Morning summary" --schedule @daily --env git-worktree
qcc automation disable "Morning summary"   # and `enable`
qcc automation remove "Morning summary"    # its threads stay
```

Without `--provider` the automation uses the agent of the session the command runs in (an agent
asked to "do this every hour" makes the automation with its own agent), else the default provider
of `qcc settings`; without `--cwd`, the current directory. An automation is named by its id
(`aut_…`) or its exact name. Every command takes `--json`. The app has the same on its
[Automations screen](#in-the-app).

## Schedules

| schedule | when |
| --- | --- |
| `every 30m`, `every 1h30m`, `every 2d`, `every 45s` | at that interval, counted from the previous scheduled run (units `s`, `m`, `h`, `d`) |
| `0 9 * * mon-fri` | a cron expression: `minute hour day-of-month month day-of-week` |
| `@hourly`, `@daily`, `@weekly`, `@monthly`, `@yearly` | the usual cron shorthands (`@midnight`, `@annually` too) |

Cron fields take `*`, numbers, names (`jan`–`dec`, `sun`–`sat`; `0` and `7` are both Sunday),
ranges `1-5`, steps `*/15` or `10-50/20`, and lists `5,35`. When both the day of the month and the
day of the week are restricted, a day matching either one counts, as in classic cron. Cron times
are wall-clock times of the daemon's local time zone: `0 9 * * *` is nine o'clock in winter and in
summer; a time the clock skips when it goes forward runs right after the jump. The interval after
`every` counts from when the automation was made, switched on, given its schedule or last came
due; a run by hand does not move it.

A schedule is checked when the automation is made or changed, and so are the provider, the
directory, the environment and the permission mode: a mistake shows up then, not at night.

## What a run is

Each run sends the automation's prompt with its provider, model, effort and permission mode, in its
directory, optionally in an environment of its own (`--env git-worktree`: a fresh worktree and
branch for every run). Model and effort left unset mean the defaults set for the agent
(`qcc settings provider`), then the agent's own.

- **A new thread for every run** (the default, `--threads new`). Runs do not see each other, and
  each one can be read, archived or delivered on its own. This is the right choice for most jobs.
- **One thread for all runs** (`--threads continue`). The first run starts a thread; every later
  run is a message to it, so the agent remembers what it did before. When that thread is archived,
  the next run starts a new one.

A thread an automation started is named after it and carries its id: `qcc thread show` prints
"started by automation aut_…", the JSON has `"automation": "aut_…"`, and the desktop app links the
thread to the automation. The thread is the user's own like any other: it belongs to the project
of its directory, shows in the sidebar, and can be answered, continued, archived or delivered.

An agent may make automations through the CLI, as the `qcc-orchestration` skill tells it to when
the user asks for regular work. Like a thread started with `thread spawn --root`, a run is a thread
of the user's own: it is not held to the permission mode of the agent that made the automation.

Nobody watches a scheduled run. In `ask` mode an agent that wants approval waits in the thread
until you answer; pick the mode the job needs (`accept-edits` for a job that edits files in a
worktree, for example).

## When runs collide or are missed

**The previous run is still at work** (its turn runs, or the agent waits for an answer). By
default the new run is skipped and recorded as skipped, with the thread it waited on. With
`--overlap allow` it goes ahead: a new thread runs alongside, or, in `continue` mode, the message
waits in the thread's queue.

**The daemon was not running** (or the computer slept) when a run was due. By default the missed
run is recorded as skipped and the automation waits for its next time. With `--catch-up` it is
made up for as soon as the daemon notices — once, however many runs were missed. A run counts as
missed when it starts more than a minute late (or more than half the interval, for intervals
shorter than two minutes).

Switching an automation on, or giving it a new schedule, counts from that moment: runs it would
have had before are not owed. `qcc automation run` works on an automation that is switched off,
which is a way to keep a prompt at hand without a schedule.

## History

The daemon keeps the latest 100 runs of each automation: when it was due, when it ran, why
(`schedule`, `missed`, `manual`), what came of it (`started`, `skipped`, `failed`) with the reason,
and the thread. How the agent's work went is the thread's to tell: open it, or
`qcc thread wait <id>` for its last answer. Removing an automation removes its history; its
threads stay.

## In the app

The **Automations** screen (calendar-clock icon) and the palette ("Automations", "New automation")
show a card per automation: name, schedule (in words on hover for the simple shapes), prompt, agent,
model and directory, when it runs next (or that it is off) and how its latest run went. Buttons run it
now (a run that starts a thread opens it; a skipped one says why), edit it and delete it; the switch
turns its schedule on and off, and an automation that is off still runs by hand. **Recent runs**
unfolds the last 20 runs with when, why, what came of it and a link to the thread.

The dialog for a new or changed automation takes a name, a schedule (the buttons fill in examples), the
prompt, the agent, model, effort and permission mode, the directory (typed, picked from a project's
folders or browsed), a separate git worktree for each run, a new thread or one continued, what to do
while the previous run is at work (skip, or run alongside or queue), whether to make up for a missed
run, and whether it is on. What the daemon refuses (a schedule it cannot read, a directory that does
not exist) is shown in the dialog.

A thread an automation started has a button with its name in the header; it opens the screen with
that automation's runs unfolded.

## Protocol

The daemon's methods are `automation.list`, `automation.create`, `automation.update`,
`automation.set_enabled`, `automation.delete`, `automation.run` and `automation.runs`. A client that
watches threads is also told `automations.updated` whenever an automation changes or runs.
