# Running threads

What happens while a thread works and between its turns: messages, attachments, task lists,
background work, stopping it, sub-agents, titles and starting over.

## Messages during a turn

By default `qcc thread send` to a busy thread puts the message **in the queue**: it goes out as a
separate turn when the current one ends. With `--steer` it is **mixed into the running turn**
(Claude Code, Codex). If the agent cannot do that (opencode, Antigravity, Cursor, DeepSeek Harness),
the message is queued.

The queue survives a daemon restart. `qcc thread stop` clears it, and `qcc thread unqueue
<thread-id> <queue-id>` takes one message back (the id is printed by `thread send --json`).

In the app, while the agent works the send button becomes **Queue** or **Steer**: that is what
`Enter` does, and `Alt+Enter` does the other. The chevron beside it picks which, also before a turn
starts, and the choice is remembered. Queued messages are shown above the composer; each can be
mixed in now ("Steer now"), returned to the composer for editing, or deleted. Agents without steer
have no chevron.

## Attachments

Files and images can be attached to a message: `--attach <file>` (repeatable) on `thread send` and
`thread spawn`. In the app: the paperclip button, `Ctrl+V` (an image, or files copied in a file
manager) and drag and drop. Each attachment can be removed before sending.

```sh
qcc thread send <thread-id> "what is wrong in the screenshot?" --attach ~/shot.png --attach build.log
```

qcc keeps a copy of every file in the data directory (`attachments/<thread-id>/`), so the message
looks the same later. A file can be up to 50 MiB. Attachments show under the message in the
timeline (images as thumbnails) and in `qcc thread events`.

How an attachment reaches the agent:

- **Images** (PNG, JPEG, GIF, WebP) go as images to agents that take them (the `images` capability
  in `qcc plugin list`): Claude Code, Codex, and Antigravity, Cursor and opencode if the agent says
  it accepts images. For opencode the model matters too (`opencode/big-pickle` takes none); qcc
  learns that once the models were listed since the daemon started.
- **Other files**, and images for an agent that takes none, reach it as a note listing the paths of
  the copies, and it reads them itself.

## Notes on a message

qcc can send the agent a few facts you did not write along with a message: what it is about
(`--about <thread-id>`: "the user is looking at thread X, its title, agent and state"), or what has
changed since the session started. Agents receive them as a `<qcc-notes>` block before the text.
Notes are stored with the message and shown under it, in the app and in `qcc thread show`.

```sh
qcc thread send <thread-id> "why did it fail?" --about <other-thread-id>
```

## Task list

Agents keep a list of what they are going to do and tick it off as they go. qcc shows the latest
list of each thread:

| Agent | What the list is |
| --- | --- |
| Claude Code | its task tools (`TaskCreate`, `TaskUpdate`, `TaskList`), or `TodoWrite` |
| Codex | its plan (`update_plan`, `turn/plan/updated`) |
| opencode | its `todowrite` tool, before 2.0 (2.0 has none; `plan` updates count too) |
| Antigravity, Cursor | ACP `plan` updates |
| DeepSeek Harness | its `todo_write` tool |
| echo | `/todo [x] done; [~] in progress; to do` sets one |

Each entry is to do, in progress or done. An entry in progress may say what it is doing
("Running the tests"). Every change adds a line to the timeline with the list as it then stood, and
`qcc thread show` lists the latest one under `todos` (`--json` has it as the thread's `todos`). A call
that was refused or failed changes nothing. A new conversation starts with no list. Codex's
proposed plan in plan mode is not a task list, and a list a Claude Code sub-agent keeps is its own.

In the app the list stands over the composer: a line with how many are done (`Tasks 3/7` and a bar,
and what the agent works on) that unfolds into the whole list. It stays folded or unfolded as you
leave it, except that a finished list starts folded; once the turn that finished it is over, it goes
away until the agent starts another. It is a [block](settings.md#block-layout): moved to the chips,
it shows only `3/7`.

### Claude 5 models keep no task list by default

Claude Code (2.1.332) gives its task tools only to older models (Claude 3, and Claude 4 models
before Opus 4.7, Sonnet 4.6 and Haiku 4.5) and to models it does not know. For the Claude 5 family
they are off on purpose. Turn them on in Settings → Plugins → Claude Code → **Task list tools**, or:

```sh
qcc plugin set provider-claude-code todo-tools true    # without a value: the default, off
```

qcc then starts Claude Code with `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`, unless that variable is set in
the agent's `qcc settings`. It applies to sessions started afterwards.

## Background waits

An agent can end its turn with work still pending: a command it left running, a monitor, a sub-agent
in the background, a timer it set to wake itself. When one fires, the agent starts a turn on its
own. Until then the thread looks idle, so qcc shows what it waits on:

| Agent | What it waits on |
| --- | --- |
| Claude Code | `Bash` with `run_in_background`, `Monitor`, `Agent` with `run_in_background`, `ScheduleWakeup`, `CronCreate` |
| Codex | its sleep tool, while it sleeps within a turn; commands it left running, though it does not come back for them |
| opencode, Antigravity, Cursor, DeepSeek Harness | nothing: ACP has no background work |
| echo | `/wake <seconds> <text>` sets a wakeup that starts a turn saying `<text>`; `/wake-after <ms> <gap ms> <text>` starts that turn a while after the wait is over, or never without `<text>` |

Each wait has a kind (command, monitor, sub-agent, timer, scheduled prompt), a label and, when the
agent says, when it fires (a monitor gives up after five minutes unless the agent asks for longer; a
persistent one never does).

In the app the wait shows as an hourglass on the thread's row and on the
[activity line](timeline.md#activity-line). In the CLI, `qcc thread show` lists them under `waits`
with the time to go, `qcc thread list` adds `(waits on timer, command)`, and `--json` has them as
`waits`.

Waits belong to the agent's process: when the session ends (the thread is stopped, the agent exits
or the daemon restarts), they are gone. When a scheduled prompt fires, Claude Code does
not say which one, so qcc takes the one due first. A one-off prompt is then done; a recurring one
stays, without the time of its next run.

A command Codex left running does not wake it, so it is shown but does not count as something the
thread waits on: a development server left running does not keep the thread from being done, for
`qcc thread wait` and the parent alike. `qcc thread list` says `(left running: command)`.

## Stopping one task

You can stop one thing the agent runs and leave the rest of its work alone.

```sh
qcc thread stop-task <thread>            # lists what runs
qcc thread stop-task <thread> <task>     # stops it; --all stops everything that can be stopped
```

In the app, a command, monitor or sub-agent that runs has a square after its line; under the pointer
it turns into a red **Stop**. It stops that one task without asking again, and the agent's turn goes
on. The square is there only where the agent can do it (see the table below). The line says "stopping…"
until the agent confirms, then "stopped by you" and how long it ran; what it printed stays. A
sub-agent is stopped on its own line, not on its steps.

| Agent | What can be stopped |
| --- | --- |
| Claude Code | commands (in the background, and from some 3 seconds in within a turn), monitors, sub-agents. Not timers and scheduled prompts |
| Codex | commands, within a turn and left running |
| opencode, Antigravity, Cursor, DeepSeek Harness | nothing: ACP has no way to stop less than the turn |
| echo | `/run`, `/run-bg`, `/serve`, `/subagent-bg` |

- If the agent refuses, or says nothing for 15 seconds, the task is shown as running again and you
  are told why.
- Stopping a command within a turn does not end the turn: the agent sees it fail and goes on.
- The agent is not started because a task was stopped. qcc adds a note to the next message it gets:
  what you stopped, and that it should not start it again unless you ask. `--tell`, or **Tell agent
  now** on the [activity line](timeline.md#activity-line), sends that at once, when the agent is at
  rest. (Claude Code itself starts a turn when a background sub-agent of its was stopped.)
- Stopping a `qcc thread wait` the agent runs stops only the waiting; the threads go on, and the
  agent is told so.

## Output while a command runs

qcc shows what a command prints as it prints it, as far as the agent tells:

| Agent | While a command runs |
| --- | --- |
| Codex | what it prints, also after the turn ended and left it running |
| opencode | what it prints |
| Antigravity, Cursor | what it prints, if the agent says |
| DeepSeek Harness | only when the command ends |
| Claude Code | what it prints, from some 3 seconds in; background commands and monitors at once |
| echo | `/run <ms> <n> <command>` and `/run-bg …` print a line every `<ms>` |

The daemon keeps the last 64 KiB or so of each running command in memory; a client that opens the
thread halfway gets what was kept. The journal gets the output once, when the command ends; a
command cut off by the end of its session or of the daemon keeps what the agent said last. A command
left running stays open past its turn, and so does a Claude Code monitor.

Claude Code writes each command's output to a file in the temporary folder, and qcc reads it from
there. If the file cannot be found (you set another temporary folder for the agent only), the command
shows its output when it ends. [How the app draws it](timeline.md#commands).

## Sub-agents

An agent can hand part of its work to a sub-agent of its own: Claude Code's `Agent` tool, Codex's
`spawn_agent`, opencode's `task` tool (`subagent` in 2.0). The sub-agent's steps are not the
thread's own: in the timeline they go under the call that runs it.

| Agent | What qcc sees of a sub-agent |
| --- | --- |
| Claude Code | every step, as it finishes, also of one in the background after its turn ended |
| Codex | every step, streamed |
| opencode | 2.0: every step, streamed, with its calls counted. 1.x: only the call and its result |
| Antigravity, Cursor | only the call and its result |
| DeepSeek Harness | only the call that starts it |
| echo | `/subagent <task>`; `/subagent-bg <ms> <task>` in the background |

In the app a sub-agent is one line: its kind and task, how many steps it took, the tokens it spent
(the hint has tool calls and time), how long, and whether it still runs. Unfolded, it shows its log:
the prompt it was given, each step drawn as the thread's own, and what it reported back.

The call's output in qcc is the sub-agent's report itself. Claude Code also says what a sub-agent
spent, once it is done; a report its `auto` mode review flagged comes with the warning above it, and
one it withheld is not shown.

A sub-agent in the background goes on after its call returned and after its turn ended: its steps
still come under the call, and the thread [waits](#background-waits) on it. Its report is its last
step, and what it spent is not known. When it is done, or the session ends, what it left open is
settled as interrupted. A sub-agent's steps do not change the thread's task list.

`qcc thread show` prints a sub-agent's start, `[agent] Explore: Find the config loader (started)`,
its steps set off under it with `  | `, then the call with what it spent
(`(20666 tokens, 1 tool call, 3.1s)`) and the report. In `thread events --json` each step has its
`parent`, and a Claude Code call's `subagent` has `tokens`, `tool_uses` and `duration_ms` once it is
done.

## Thread titles

A thread is named after its first message until a name comes from elsewhere. Agents that name their
conversations name the thread too: opencode, Cursor and other ACP agents that send a title, and Codex
when the name is given in Codex itself. Claude Code's titles never leave its terminal UI.

A name given in qcc (`qcc thread rename`, the app's "Rename", `thread spawn --title`, a fork's name)
is yours: the agent's names no longer replace it.

## New conversation and compaction

```sh
qcc thread reset <thread-id>              # start the conversation over in the same thread
qcc thread compact <thread-id> [--follow] # ask the agent to compact its context
```

In the app these are "Start a new conversation" and "Compact the context" in the
[thread menu](desktop.md#thread-menu).

**New conversation** (`thread reset`): the next message starts a new agent session. Nothing is
deleted. Earlier conversations stay in the timeline (in the app, collapsed above the "A new
conversation" divider), while the thread's transcript (for `handoff`, `review`, `thread wait` and
switching agents) starts with the latest one. It is refused while a turn runs.

**Compaction** (`thread compact`): the agent summarizes the conversation and continues from the
summary. Claude Code, Codex, opencode and Antigravity can do it (the `compact` capability in
`qcc plugin list`). It runs as a separate turn and ends with a note saying how many tokens there
were before and after, if the agent says. Compaction the agent does by itself when the context is
full is marked the same way. A thread without a live session resumes it first.
