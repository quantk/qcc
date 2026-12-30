# Orchestration

An agent can hand work to other agents through the same CLI. Every session gets `QCC_THREAD_ID`,
`QCC_SOCKET` and `QCC_BIN` (the full path to `qcc`), so a thread started from inside an agent
automatically becomes its child.

```sh
qcc thread spawn --prompt '…' [--provider codex] [--env git-worktree]   # the default provider is the parent's
qcc thread spawn --prompt '…' --env git-worktree --env-dir tasks/T-1/app --branch feature/T-1   # a worktree where you say
qcc thread spawn --prompt '…' --no-notify      # a child that does not tell its parent when it finishes
qcc thread wait <id>… [--any] [--timeout 100]   # wait until the threads finish; prints their last answers
qcc thread list --parent <id>                  # children; without --parent, everything as a tree
qcc thread parent <id> <parent-id>             # move a thread under another one; none makes it standalone
qcc thread archive <id> [--force] [--no-descendants]   # put the thread and everything under it away
qcc thread fork <id> [<turn>] --prompt '…'     # try another way from an earlier turn, leaving the thread as it is
```

A child inherits from its parent whatever is not set explicitly at start: the provider, the
project, the permission mode, the model and the effort (the model and effort only if the provider
is the same). If the child's provider does not support the parent's mode, the nearest stricter
mode is used. The agent's own settings (`qcc settings provider … --permission-mode`) apply only if
the parent has no mode.

A child never works with more freedom than its parent (the order from strict to free: `ask`,
`accept-edits`, `auto`, `full`) — neither at start nor later through `thread mode`. Otherwise an
agent could bypass its own mode through a child. A parent without a mode works by its agent's
configuration, which qcc cannot see, so its children can only have `ask` or the same "agent's
default" mode. A child's mode can be loosened only by loosening the parent's mode first. For the
same reason `thread parent` does not put a thread under a parent stricter than the thread, nor
under itself or its own descendant.

**A thread on the user's behalf.** An agent that helps manage qcc starts the user's threads, not
children: `thread spawn --root` from inside a session makes the thread standalone (no parent, no
ceiling from the parent's mode) and records the session that started it in `started_by`
(`qcc thread show` prints "started by thread …"). This is not a new loophole: a standalone thread
can be started anyway by unsetting `QCC_THREAD_ID`; `started_by` just says honestly where it came
from.

For an agent that reads state rather than timelines:

```sh
qcc thread list --state waiting --json   # who is waiting for the user (working, waiting, idle, failed, archived)
qcc thread show <id> --last 20           # the last lines of the timeline, not all of it
```

**A service thread.** `thread spawn --hidden` (or `hidden` in a plugin's `threads.spawn`) is a
thread for a plugin's own needs. The app does not show it in the sidebar, and
`thread list` shows it only with `--hidden`; it is addressed by id. A plugin that did not give a
`cwd` in `threads.spawn` gets its own directory for the thread, `<data>/plugin-data/<id>/threads`.

![A lead thread after its three children finished: the Subthreads card, the answer naming each child by a chip that opens its thread, and the children under the lead in the sidebar](images/orchestration.png)

## When a child finishes

A thread **has finished** when it is done or waits for the user:

- **done**: idle, failed or archived, and its agent waits on nothing in the background that would
  bring it back on its own (the `waits on …` that `qcc thread list` shows: a background command, a
  monitor, a timer). A command that is only `left running`, such as a development server of Codex,
  does not count: the agent does not come back for it. When the last of these ends, the agent has
  three seconds to start the turn that takes it up, and until then the thread is not done; if no turn
  comes (the task was stopped, say), it is done after that. A thread whose last turn was interrupted
  or failed is done even so. A thread waiting for a usage limit to reset (`pending_resume`) is
  working.
- **waiting for the user**: it cannot go on until the user answers an approval or a question, so
  whoever waits on it should hear about it now.

**The parent is told.** A child started with a prompt (`qcc thread spawn --prompt …` from inside a
session) tells its parent when it finishes: qcc sends the parent's thread a message of its own
that starts with `[qcc] A notification from qcc, not a message from the user` and lists each
finished child with its id, title, state, branch and working directory, and its last message
(clipped to 1,500 characters), followed by the commands that read more (`thread show`,
`thread changes`, `thread diff`). So an agent can start its children and end its turn; qcc wakes
it when they are done, and it does not need to hold `thread wait` or poll `thread list`.

- The message goes only while the parent is idle or failed: a parent in a turn, or one waiting for
  the user, hears once that is over. Children that finish within two seconds of the first one
  come in one message.
- A parent that is waiting on a child with `thread wait` hears of it from the wait and gets no
  message for it; a wait that ended (timed out, or `--any` returned for another thread) leaves the
  rest to the message.
- A child waiting for the user is reported as such, and reported again once it is done.
- A child the parent gives more work (`qcc thread send` from inside the parent's session) tells it
  again when it has finished that. Messages from the user to a child, forks, threads moved under a
  parent with `thread parent` and threads plugins start (`threads.spawn`, which they follow with
  `threads.watch`) tell nobody.
- Nothing is sent to an archived parent. What a child owes its parent is kept in memory: a restart
  of the daemon forgets it (the restart ends the children's turns anyway).
- On by default; `qcc settings report-children off` (Settings → General in the app) turns it off,
  and `thread spawn --notify` / `--no-notify` sets one child otherwise. Over the protocol the
  child's setting is `report_to_parent` in `thread.spawn` and on the thread, the message's
  `input/submitted` carries `origin: {kind: "children_finished", threads: [...]}`, and
  `thread.send` takes `from`, the sender's thread.

**`thread wait`** is for a result needed within the turn. It returns when every thread has
finished in the sense above (`--any`: one of them), so a child with a monitor or a timer running
does not let the wait go early, and a child waiting for the user lets it go at once with the state
`waiting for the user`. `--turn` returns as soon as no turn runs, even while an agent still waits
on background work; the output then says `still waits on N tasks in the background`. Exit code: 0 —
all turns completed (or a thread waits for the user), 1 — some failed or was interrupted, 124 —
the timeout expired. Delegation depth is limited: no more than four levels below the thread a
human started.

## Archiving a tree of threads

`qcc thread archive <id>` archives the thread and every thread started under it, at any depth
(an archived thread in between is looked through: what is under it still goes). It works one thread
at a time, deepest first, and prints a line per archived thread, the one asked for last.

- **Working descendants are stopped.** Archiving releases a descendant's session, which ends its
  turn the way `thread stop --release` does; the report marks it `(stopped)`. The thread you archive
  must not be working itself: stop it first, as when archiving a single thread. A tree with a
  session that is still starting or stopping is refused whole, before anything is touched.
- **While it runs, the tree is held**: its threads take no messages, run nothing from their queues,
  get no new children and cannot be moved under another parent.
- **A refusal keeps what is above it.** A descendant that refuses (uncommitted work in its worktree
  without `--force`, an environment error) stays as it was, and so do its ancestors, the thread
  you archive included; the other branches are archived. No archived thread is left with live
  threads under it. The command prints why each thread stayed and exits with 1; run it again with
  `--force` to discard the uncommitted work, or commit it first.
- **Programs in terminals.** A thread with a program running in one of its
  [terminals](terminal.md) refuses too, and says which; `--stop-terminals` ends them.
- `--no-descendants` archives only the thread and leaves its children as they are.
- **Progress.** An archive that takes longer than 300 ms (removing large worktrees, agents slow to
  let go of their sessions) shows a live list on a terminal: each thread with its step (waiting,
  stopping the agent, closing the session, removing its Git worktree, archived, not archived, kept)
  and how many of the tree are done. It goes to stderr and is erased when the archive ends, so the
  printed result is the same as without a terminal; piped, nothing extra is printed.

Over the protocol this is `thread.archive` with `descendants: true`; without it the method archives
one thread, as before, and answers just `{ thread }`. With it the answer also lists `archived`,
`stopped`, `refused` (with the error code and message of each) and `kept`. A thread is never
spawned under an archived thread or one being archived.

A client that wants to show progress passes `progress`, an id of its choosing. While the call runs,
the daemon sends `thread.archive_progress` notifications with that id to the connection that asked
(not to other clients). Each carries every thread of the call in the order they are archived,
deepest first, with its title, its parent in the tree and its `step`: `waiting`,
`stopping_session` (`working`: a turn is being stopped), `removing_environment` (`environment`: the
environment's name), then one of the final `archived`, `refused` (`code`, `message`) or `kept`. A
refusal turns its ancestors to `kept` at once. The last notification, sent before the answer, has
every thread in a final step.

## The orchestration plugin

The `orchestration` plugin is an ordinary plugin on the public API (permissions `threads`,
`skills`, `kv`):

- **Skill** `qcc-orchestration`: how to delegate through `qcc`. The daemon writes it to
  `<data>/skills/orchestration/qcc-orchestration/SKILL.md`, and each bridge tells its agent about
  it in the agent's usual way: Claude Code through `--append-system-prompt`, Codex through
  `developerInstructions`, ACP/opencode as the first block of the first request of a new session.
  The user's home configs are not changed. Tested live: Claude Code and Codex read the file on
  their own and start a child.
- **`qcc orchestration handoff --thread <id> [--to codex] [--note '…']`** — a new thread in the
  same directory continues the task with the original thread's conversation.
- **`qcc orchestration review --thread <id> [--by codex] [--focus '…']`** — a reviewer looks at
  what the thread did; when it finishes, its remarks go to the original thread as a message.

From inside an agent `--thread` can be omitted: by default it is the agent's own thread.
`qcc command list` shows the commands of all plugins.

How skills are offered, turned on and off is described in [Skills](skills.md).
