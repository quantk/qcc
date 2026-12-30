# Provider plugins

A provider is a plugin that drives an agent. This page covers the capabilities that only providers
need, on top of [Writing a plugin](plugins.md). The contract is `wit/plugin.wit`, and
`plugins/provider-echo` shows most of it.

## The agent's program

`ProviderInfo::program` names the program the agent runs, as the `process` permission names it, with
a command that installs it and a page that says more. qcc looks for the program to tell an installed
agent from one that is not: an agent the user chose nothing about is offered exactly when its program
is found (see [Which agents are offered](agents.md#which-agents-are-offered)). `None` is for an agent
that runs no program, which is always there.

## The agent's mark

`ProviderInfo::icon` is the agent's logo as an SVG document, which the app shows where the agent's
name does not fit, such as a thread's row in the sidebar, at 12 to 16 pixels. Only its shape
counts: the app uses it as a mask and paints it in the color of the text around it, so it fits the
light and the dark theme alike and its own colors, scripts and links play no part. Give a mark of
one color on a transparent background with a square `viewBox`, up to 16 KiB; anything else (larger,
or not starting with `<svg`) is left out by the host. Without a mark the app shows the initials of
the agent's name. The bundled providers keep theirs next to their code (`icon.svg`,
`include_str!`), with where the mark comes from and its license noted inside the file.

## Permission modes of a provider

A provider lists the permission modes it can enforce in `ProviderCapabilities::permission_modes`;
qcc never starts its agent in another one. `PermissionMode::ReadOnly`, the strictest, promises
two things: nothing that changes a file runs, and the user is never asked. Declare it only if the
agent itself can be held to that (its sandbox, its tool list, its permission rules), and refuse in
the bridge whatever permission request still comes. How the bundled providers do it is in
[Permission modes](permissions.md). A plugin that starts threads can check the list
(`threads::providers`) and fall back when an agent does not offer the mode.

## An agent's skills and commands

The provider capabilities `list-skills` and `list-commands` let `Provider::skills` and
`Provider::commands` answer what the agent finds by itself, in a thread's working directory when
`cwd` is given.

- A skill's `origin` says whether the user has it (`installed`: their own, their project's, an agent
  plugin's, an administrator's, their account's; also when the agent does not tell) or the agent comes
  with it (`built-in`). The app lists the two apart.
- Commands are the ones the agent runs when a message sent through qcc starts with `/name`. Leave out
  those that only work in the agent's own terminal UI or that qcc does itself (choosing the model,
  starting over).
- A message that starts with a command must reach the agent the way it runs one:
  `qcc_plugin_sdk::slash_command` recognises it, and `with_notes` puts qcc's notes after such a
  message instead of before it.
- A session that tells its commands itself reports them with the delta `session-commands` (the whole
  list each time); while it runs, qcc answers with them for its thread instead of calling `commands`.

## What a session is

Two deltas, needing no capability: `session-title` is the agent's name for its conversation, which
names the thread unless it was named in qcc; `session-model` is the model and effort the session
actually runs (the agent's defaults when the thread chose none, or what it switched to), each report
replacing the one before.

## What a running command prints

Report what a command prints as it prints it with the delta `item-output-delta`, and declare the provider
capability `live-output`. The app then takes a command that has printed nothing for minutes for a
silent one and [says so](timeline.md#while-the-agent-works). An agent that tells the output only when
the command ends must not declare it: its silence means nothing.

## The user's folders

With the provider capability `list-folders` and the permission `agent-folders`, `Provider::folders`
answers with the folders the user worked in with the agent, each with its path and, where the agent
tells, a name, when it was last used and how many sessions it had. qcc offers them as
[projects](projects-and-worktrees.md#importing-projects).

Read no more than that: take the names with `files::keys`, the first lines with `files::head`, and
leave the conversations alone. A folder that cannot be told is left out, and an agent that keeps none
answers an empty list. The daemon drops what is not a folder to work in, folds git worktrees into
their repository and merges what several agents tell. `qcc_plugin_sdk::home` has the reading behind a
trait, `Home`, which `qcc_plugin_testkit::DirHome` implements over a folder of made-up files.

## Forking sessions

A provider that can start a new session from a point of an old one, leaving the old one as it
was, declares `ProviderCapabilities::fork`: `ForkSupport::Any` for any turn, `Latest` for only the
session as it is now (ACP's `session/fork`), `None` otherwise. The bridge ends each turn with a
point (`qcc_plugin_sdk::boundary_at`, or `TurnBoundary::point`): whatever names, in its agent's
terms, where the session stands after the turn — Claude Code's last message uuid, Codex's turn id.
qcc keeps it with the turn and, to fork the thread from there, starts the new thread's first
session with `SessionStart::resume` set to that turn's session and `fork_at` to the point. The
bridge makes the fork and names it (`SessionStarted::provider_session`, or `session-identity`
later), never with `resume`'s name; a fork the agent refuses fails the session rather than
starting an empty one. A turn without a point cannot be forked from. `plugins/provider-echo`
forks from any turn; `qcc_plugin_testkit::Harness::fork` and `points` test a bridge's forks.

## Commands that print as they run

`Delta::ItemOutputDelta { key, text }` is a piece of what an open command or tool call printed.
Pieces are only added; the core keeps their end in memory for the clients that follow the thread and
never writes them to the journal, so the item's close must still carry the whole output.
`Delta::ItemTask { key, id, background }` names the agent's own task behind an open item. An item in
the `background` is one the agent went on without waiting for: it stays open past its turn until the
bridge closes it or its session ends, and its output and its close may come when no turn is open. When
the agent also [waits](#what-the-agent-waits-on) on that task, use the same id for both, so that the
wait leads to the item. `can_stop` says that the user can have the task
[stopped](#stopping-a-task). In tests, `qcc_plugin_testkit::Harness::printed` is what an item has printed so
far. `plugins/provider-codex` does this, and `plugins/provider-echo` with `/run` and `/run-bg`.

## What the agent waits on

A provider whose agent can leave work pending past its turn (a background command, a timer that
wakes it) reports it with `Delta::Waits`: the whole list each time it changes, each `AgentWait`
with the agent's own id, a `WaitKind`, a label and, when known, the time it fires (`at`, in
milliseconds since the epoch). An agent that says only how long from now gives `after_ms`
instead; qcc counts it from when it first hears of the wait, and keeps that time when the list is
reported again. `every` says how often a recurring one fires. Report an empty list when the last
wait ends, before opening the turn that takes it up (`Delta::TurnOpen`). The turn may come a moment
later: qcc counts the thread as done only if it has not opened within three seconds. The waits go
with the session: qcc forgets them when it ends or a new one starts, so a bridge need not clear them
on exit. `plugins/provider-claude-code/src/waits.rs` follows Claude Code's background tasks, wakeups
and scheduled prompts; `plugins/provider-echo` sets one with `/wake` and `/wake-after`.

`passive` marks a wait the agent does not come back for when it ends, such as a server it left
running: it is shown and can be stopped, but the thread is done without it. `can_stop` says that the
user can have it [stopped](#stopping-a-task).

## Stopping a task

A user can stop one task of an agent and leave its turn and its other tasks alone. Declare it per
task, with `can_stop` on `Delta::ItemTask` and on `AgentWait`; qcc asks only for those. The request
is `Provider::stop_task(TaskStop { thread, task })`, with the id the task was declared by. Pass it on
to the agent and return; an `Err` refuses it at once. That the task stopped qcc learns the way it
learns that any task ended: its item closes and its wait leaves the list. If the agent refuses later,
send `Delta::TaskStopFailed { id, message }`; one that says nothing for 15 seconds counts as refused.
Do not tell the agent who stopped the task: qcc does, for every provider, with the next message. In
tests, `qcc_plugin_testkit::Harness::stop_task` asks for it. `plugins/provider-claude-code` and
`plugins/provider-codex` pass it to the agent, `plugins/provider-echo` shows it without one.

## Sub-agents

A provider whose agent starts sub-agents of its own shows each as a tool item with `subagent` (a
`subagent` record: its short task, kind, prompt and, for one in the background, the id of the
`agent-wait` that stands for it; once it is done, what it spent: `tokens`, `tool-uses`,
`duration-ms`). The call's output is the sub-agent's report. Every delta of an item the sub-agent
produced carries `parent`: the key of that call. The core gives the item the call's id as its
`parent` and puts it in the call's turn, so the steps of a sub-agent in the background may still
come after that turn ended (no turn needs to be open); the end of a turn leaves them open while
their call has settled, and the end of the session settles them. A `parent` the core does not know
is dropped and the item is the thread's own. Anonymous text streams of a sub-agent need keys of
their own (the call's id in them), and a sub-agent's tool call ends only the text streams of the
same sub-agent. `plugins/provider-claude-code` and `plugins/provider-codex` do this;
`plugins/provider-echo` imitates both kinds with `/subagent` and `/subagent-bg`.
