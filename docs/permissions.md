# Permission modes

A permission mode says what an agent may do without asking you. This page lists the modes, what each
agent supports and how it enforces them, and how agents ask questions.

## Permission mode

Set it with `--permission-mode` on `thread spawn`, later with `qcc thread mode <id> <mode>`, or with
the [permission chip](timeline.md#agent-model-and-effort-chips) in the app (locked while a turn
runs).

| Mode | Meaning |
| --- | --- |
| *(not set)* | the agent's own configuration decides; qcc changes nothing |
| `read-only` | the agent only reads and looks; what would change something is refused, and nobody is asked |
| `ask` | everything the agent wants approved is asked of you |
| `accept-edits` | file edits in the working directory go through; everything else is a question |
| `auto` | the agent's own automatic reviewer decides; you are not asked |
| `full` | nothing is asked, no sandbox |

Requests addressed to you arrive in the timeline and are closed in the app or with
`qcc interaction resolve`. A thread started by another agent never runs looser than its parent (see
[Orchestration](orchestration.md)).

### Which agents have which modes

| Agent | `read-only` | `ask` | `accept-edits` | `auto` | `full` |
| --- | :-: | :-: | :-: | :-: | :-: |
| Claude Code | yes | yes | yes | yes | yes |
| Codex | yes | yes | yes | yes | yes |
| DeepSeek Harness | yes | yes | yes | | yes |
| Antigravity | | yes | yes | | yes |
| opencode | | yes | | | yes |
| Cursor | | yes | | | yes |

`qcc plugin list` shows them too. Every agent can also run with no mode set.

If a thread has a mode its agent no longer offers, its session starts in the nearest stricter mode
the agent has (`accept-edits` becomes `ask`, which shows in the thread). A mode with nothing
stricter (`read-only` for opencode) stops the start with an error until you pick another. A default
mode in the agent's settings or an automation's mode is carried over the same way, and so is the
[mode of reviews](reviews.md#what-it-may-do-unasked).

### Commands that only look

Claude Code and DeepSeek Harness in `read-only` mode, and opencode in `ask`, let through `git diff`,
`git log`, `git show`, `git status`, `git blame`, `git ls-files`, `qcc thread diff`,
`qcc thread changes`, `qcc thread show`, `qcc comment list`, `ls` and the [`qcc memory`](memory.md)
commands but `export`.

A command that looks may still take an option that writes (`git diff --output=<file>`); Claude
Code's allow rules match by prefix and cannot tell.

## How each agent applies the mode

`read-only` is the strictest mode, so any thread may start a child in it. A provider offers it only
when it can enforce it, not just tell the agent.

### Claude Code

The mode is the `--permission-mode` flag. For `read-only` qcc uses `dontAsk` with only the reading
tools (`Read`, `Grep`, `Glob`) and `Bash` limited to [commands that look](#commands-that-only-look),
and `--restricted`, so that allow rules in your settings files cannot loosen it. Anything else is
refused without a prompt, skills and MCP tools included.

### Codex

The mode becomes the sandbox, the approval policy and the reviewer (`user` or `auto_review`). For
`read-only` it is the `read-only` sandbox with approvals `never`: a command that writes fails in the
sandbox. That sandbox also keeps `qcc` from reaching the daemon's socket, so a Codex session in this
mode reads changes with git and cannot save to [memory](memory.md).

### opencode

For opencode (and the other ACP agents) qcc answers permission requests, and the agent's own rules
decide what it asks about. opencode allows almost everything by default and would have nothing to
ask, so qcc gives it permission rules in `OPENCODE_CONFIG_CONTENT`, which opencode merges over its
configuration files. If you set that variable for opencode in qcc's settings, qcc keeps yours and
adds its rules.

- **`ask`**: file edits, commands, web fetches, files outside the project and other tools are asked
  about. Reading, searching, the task list and the [looking commands](#commands-that-only-look) go
  through; `.env` files are asked about. Only opencode's own `general` and `explore` sub-agents run.
  On opencode 2.0 they work under the same rules and their questions come to you under their call.
  Before 2.0 a sub-agent's request would hang the turn, so there they may only look. Until qcc knows
  your opencode version, sub-agents may only look too. A refusal reaches the agent, which usually
  stops there; opencode 2.0 ends the turn, which shows as interrupted.
- **`full`**: everything is allowed, outside the project too, so nothing is asked.

Rules are matched in order and the last match wins. qcc's rules name the tools, so a rule of yours
for one of them gives way; a rule of yours for a tool qcc does not name may still hold.

`opencode acp` also runs an HTTP server on `127.0.0.1`, which can run anything the agent can. qcc
starts every opencode session with a random `OPENCODE_SERVER_PASSWORD`, so other programs on the
machine get `401`. 1.x listens on port 4096, or a random one when that is taken; 2.0 runs a server of
its own for each session, on a random port with a random password, and it exits with the session.

### Antigravity

`ask` and `accept-edits` set the session's ACP `mode` option. `full` passes
`--dangerously-skip-permissions` and approves any request that arrives.

### Cursor

Sessions start in Cursor's default agent mode. `full` adds `--force` and approves any request that
still arrives. All sessions pass `--trust` (see [Cursor](agents.md#cursor)).

### DeepSeek Harness

A saved `permission.defaultPreset` in dsh would override `DSH_PERMISSION_MODE`, so qcc's plugin sets
the mode inside dsh:

| Mode | dsh sandbox, approvals | What runs without a question |
| --- | --- | --- |
| *(not set)* | your dsh configuration | what your configuration lets |
| `read-only` | `read-only`, `never` | reading and searching, the task list, sub-agents, one looking command at a time |
| `ask` | `workspace-write`, `ask` | reading and searching, web search, the task list, sub-agents |
| `accept-edits` | `workspace-write`, `ask` | also commands and edits inside the working directory, `web_fetch`, `workflow` |
| `full` | `danger-full-access`, `never` | everything |

In `ask` and `accept-edits` anything else is asked about, MCP tools included; a command that asks to
leave the sandbox is asked about once. In `read-only` everything else is refused, and `bash` runs
only one of the [looking commands](#commands-that-only-look) with no second command, redirection or
substitution. Sub-agents never ask you: what would need your approval is refused to them, so in
`ask` they can only read.

dsh's sandbox limits which files a command may write, not the network or local sockets, so a command
running without a question in `accept-edits` can reach both.

## Questions from agents

A question is not a permission request. Claude Code asks with `AskUserQuestion` (up to four
questions in one call), Codex with `request_user_input` (in plan mode). The questions of one call
arrive as one request, each with a header and options (and a preview if the agent gave one),
whether several may be chosen, and room for your own words. You answer them together, in the app's
[question card](timeline.md#questions-and-permission-requests) or with
`qcc interaction resolve … --answer` once per question. Cancelling, or the turn ending first,
refuses the whole call, and the agent is told that nobody answered.

opencode, Antigravity and DeepSeek Harness have no tool that asks you; qcc does not support
Cursor's custom question and plan requests.
