# CLI reference

<!-- Generated from the clap definitions in crates/qcc-cli by
     `QCC_UPDATE_DOCS=1 cargo test -p qcc-cli reference`. Do not edit by hand. -->

`qcc` is the client of the daemon, `qccd`: for people at a terminal and for agents inside their
sessions alike. Every command takes two global options:

- `--json` prints machine-readable JSON instead of text.
- `--socket <SOCKET>` is the socket of the daemon (default
  `$XDG_RUNTIME_DIR/qcc/qccd.sock`, or `$QCC_SOCKET` when it is set).

Inside an agent session started by qcc, `QCC_THREAD_ID` holds the session's thread: `qcc thread
spawn` makes new threads its children, and plugin commands act on it by default.

Plugins add commands of their own, run as `qcc <plugin> <command> [--thread <id>]
[--<param> <value>]…`; a `--<param>` with no value after it is `true`, as in `qcc memory import
codex --dry-run`. `qcc command list` shows what is installed. The bundled ones are described with
their plugins, for example [`handoff` and `review`](orchestration.md#the-orchestration-plugin).

## qcc daemon

Inspect the daemon.

- [`qcc daemon status`](#qcc-daemon-status) — Show whether the daemon is running and where it lives.

### qcc daemon status

Show whether the daemon is running and where it lives.

```sh
qcc daemon status [OPTIONS]
```

## qcc thread

Create, drive and inspect threads.

- [`qcc thread spawn`](#qcc-thread-spawn) — Start a new thread with a provider.
- [`qcc thread send`](#qcc-thread-send) — Send a message to a thread. While a turn is running the message is queued behind it, or fed into it with --steer.
- [`qcc thread mode`](#qcc-thread-mode) — Change a thread's permission mode: read-only, ask, accept-edits, auto, full, or `default` for the agent's own configuration.
- [`qcc thread auto-resume`](#qcc-thread-auto-resume) — Whether the thread goes on by itself once a usage limit that cut its turn off starts over: `on`, `off`, or `default` for what `qcc settings resume-after-limit` says. The thread then waits, and the wait shows in `thread show`.
- [`qcc thread cancel-resume`](#qcc-thread-cancel-resume) — Call off a thread's wait for a usage limit to start over. The thread stays as the limit left it until someone writes to it.
- [`qcc thread skills`](#qcc-thread-skills) — The skills a thread's sessions get; with --on and --off, turn skills on or off for this thread alone. Off takes effect with its next session; on is told to a running session with the next message.
- [`qcc thread mcp`](#qcc-thread-mcp) — The MCP servers of a thread's session and the ones it keeps off; with --off and --on, turn servers set up in qcc (`qcc mcp list`) off or on for this thread alone, not the threads it starts. The agent's own servers are shown, not switched.
- [`qcc thread rename`](#qcc-thread-rename) — Name a thread.
- [`qcc thread reset`](#qcc-thread-reset) — Start the conversation afresh in the same thread: the next message starts a new session. What came before stays in the timeline as an earlier conversation.
- [`qcc thread turns`](#qcc-thread-turns) — List the turns of a thread that ended, numbered, and whether the thread can be forked from each one.
- [`qcc thread fork`](#qcc-thread-fork) — Fork a thread from the end of one of its turns: a new thread whose agent goes on from there with the conversation up to it. The thread itself is left as it is. Only the conversation is forked unless `--files` is given; then the fork gets a new directory whose files are as they stood after the turn.
- [`qcc thread rewind`](#qcc-thread-rewind) — Take a thread back to the end of one of its turns, in place: its agent goes on from there and forgets the turns after it, which stay in the timeline marked as rewound. With `--files`, the files of its directory are put back as they stood after the turn, from the checkpoint `qcc thread turns` shows; the files as they are are saved as a checkpoint first, so `--undo` can put them back. Files git ignores are left alone. Refused while a turn runs.
- [`qcc thread context`](#qcc-thread-context) — Show what the agent's context window holds, part by part, as it last said; for agents that do not break it down, only how full it is.
- [`qcc thread compact`](#qcc-thread-compact) — Ask the agent to compact its context: to sum up the conversation so far and go on from the summary. Only for agents that can (`qcc plugin list`).
- [`qcc thread deliver`](#qcc-thread-deliver) — Bring what a thread did in its worktree back to the directory it was made from: as uncommitted changes, or with --merge as a merge of its branch.
- [`qcc thread isolate`](#qcc-thread-isolate) — Move a thread that works in its directory into a worktree of its own, between turns. With --carry its uncommitted changes go along and leave the directory.
- [`qcc thread project`](#qcc-thread-project) — Put a thread into a project (id or name), or take it out with `none`.
- [`qcc thread parent`](#qcc-thread-parent) — Place a thread under another thread, or let it stand on its own with `none`.
- [`qcc thread unqueue`](#qcc-thread-unqueue) — Take a queued message back before it is delivered and print it. The id is the `queue_id` that `thread send --json` printed.
- [`qcc thread agent`](#qcc-thread-agent) — Go on with another agent, model or effort. Another agent starts a new session and is told the conversation so far; `qcc provider models` lists the models and their effort levels.
- [`qcc thread stop`](#qcc-thread-stop) — Interrupt the running turn of a thread.
- [`qcc thread stop-task`](#qcc-thread-stop-task) — Stop single tasks the agent of a thread runs: a command, a monitor, a sub-agent. A running turn goes on, and an idle agent is not woken: it is told that the user stopped them with the next message, or at once with `--tell`. Without tasks, lists what runs.
- [`qcc thread wait`](#qcc-thread-wait) — Wait until threads finish and print each one's state and last message. A thread has finished when it is idle, failed or archived and its agent waits on nothing in the background, or when it waits for the user to answer. Exit code 0: every last turn completed (or the thread waits for the user); 1: one failed or was interrupted; 124: the timeout ran out first.
- [`qcc thread list`](#qcc-thread-list) — List threads, oldest first, children under their parents.
- [`qcc thread changes`](#qcc-thread-changes) — List the files a thread changed in its environment, and the commits it made there.
- [`qcc thread paths`](#qcc-thread-paths) — Find files and folders in a thread's working directory by a fuzzy query, as the app's composer does after `@`: best first, one path a line, a folder with `/` at its end.
- [`qcc thread cat`](#qcc-thread-cat) — Print a text file of a thread's working directory, as the app's viewer reads it. A relative path is under that directory and may not lead out of it; an absolute one is read wherever it is.
- [`qcc thread ls`](#qcc-thread-ls) — List a folder of a thread's working directory as the app's file tree does: what git ignores is left out, folders first with `/` at their end.
- [`qcc thread search`](#qcc-thread-search) — Find a word in the files of a thread's working directory, as the app's viewer looks up where a name is used: one match a line, as `path:line:column: text`. The query is literal text, not a pattern; what git ignores, binary files and files over 2 MiB are left out.
- [`qcc thread diff`](#qcc-thread-diff) — Print everything a thread changed in its environment as a unified diff.
- [`qcc thread archive`](#qcc-thread-archive) — Put a thread away: release its session and remove its environment. The timeline stays readable.
- [`qcc thread show`](#qcc-thread-show) — Show a thread and its timeline.
- [`qcc thread events`](#qcc-thread-events) — Print a thread's events.

### qcc thread spawn

Start a new thread with a provider.

```sh
qcc thread spawn [OPTIONS]
```

- `--provider <PROVIDER>` — Provider id, as listed by `qcc plugin list` [default: the parent's].
- `--prompt <PROMPT>` — The first message to the agent.
- `--attach <FILE>` — Attach a file to the first message: qcc keeps a copy, and the agent looks at an image or reads the file. Repeatable.
- `--cwd <CWD>` — Working directory of the thread [default: the current directory].
- `--env <ENVIRONMENT>` — Give the thread a working directory of its own, made from --cwd by this environment (`git-worktree`: a worktree on a new branch).
- `--base <REF>` — What the environment starts from: for git-worktree a branch, tag or commit [default: the current HEAD].
- `--env-dir <DIR>` — Where the environment makes the thread's directory, instead of qcc's data directory: for git-worktree the worktree itself, e.g. `tasks/BGT-123/bgt-auth`. Relative to the current directory. It must not exist yet or be empty, and inside another git checkout it must be ignored there. Archiving the thread removes it.
- `--branch <NAME>` — What the environment calls the thread's branch, e.g. `feature/BGT-123` [default: qcc/&lt;thread id&gt;]. A branch that exists already, locally or on a remote, is refused without --reuse-branch. Archiving the thread keeps a branch named here unless nothing was committed on it.
- `--reuse-branch` — Continue on --branch if it exists already: the local branch, or else the one fetched from a remote. Changes are then counted from where the branch stood.
- `--model <MODEL>`
- `--effort <LEVEL>` — How hard the model thinks: a level `qcc provider models` lists for it [default: the parent's, the one set for the agent, or the agent's own].
- `--parent <PARENT>` — Parent thread [default: $QCC_THREAD_ID, set inside agent sessions]. Environment: `QCC_THREAD_ID`.
- `--root` — Start a thread of the user's own, under no other, even from inside an agent session: the session's thread is recorded as the one that started it.
- `--hidden` — Keep the thread out of lists and overviews; it is reached by its id.
- `--notify` — Tell the parent's agent when the thread finishes, with a message qcc sends it [default: `qcc settings report-children`, on unless set off].
- `--no-notify` — Do not tell the parent's agent when the thread finishes.
- `--project <PROJECT>` — Project id or name [default: the parent's, or the project whose folder holds --cwd].
- `--permission-mode <MODE>` — How much the agent may do unasked: read-only, ask, accept-edits, auto or full [default: the agent's own configuration].
- `--skill <NAME>` — Give the thread a skill offered on request (`qcc skill list`). Repeatable.
- `--without-skill <NAME>` — Leave out a skill every session gets. Repeatable.
- `--follow` — Stream the thread's events until the first turn settles.

### qcc thread send

Send a message to a thread. While a turn is running the message is queued behind it, or fed into it with --steer.

```sh
qcc thread send [OPTIONS] <THREAD> <TEXT>
```

- `<THREAD>`
- `<TEXT>`
- `--steer` — Feed the message into the running turn instead of queueing it. Queued anyway if the provider cannot steer.
- `--about <THREAD>` — Tell the agent the message is about this thread. Repeatable.
- `--comment <ID>` — Hand the agent this comment on its changes in full (`qcc comment list`). Repeatable.
- `--attach <FILE>` — Attach a file to the message: qcc keeps a copy, and the agent looks at an image or reads the file. Repeatable.
- `--follow` — Stream the thread's events until the turn that takes this message settles.

### qcc thread mode

Change a thread's permission mode: read-only, ask, accept-edits, auto, full, or `default` for the agent's own configuration.

```sh
qcc thread mode [OPTIONS] <THREAD> <MODE>
```

- `<THREAD>`
- `<MODE>`

### qcc thread auto-resume

Whether the thread goes on by itself once a usage limit that cut its turn off starts over: `on`, `off`, or `default` for what `qcc settings resume-after-limit` says. The thread then waits, and the wait shows in `thread show`.

```sh
qcc thread auto-resume [OPTIONS] <THREAD> <STATE>
```

- `<THREAD>`
- `<STATE>`

### qcc thread cancel-resume

Call off a thread's wait for a usage limit to start over. The thread stays as the limit left it until someone writes to it.

```sh
qcc thread cancel-resume [OPTIONS] <THREAD>
```

- `<THREAD>`

### qcc thread skills

The skills a thread's sessions get; with --on and --off, turn skills on or off for this thread alone. Off takes effect with its next session; on is told to a running session with the next message.

```sh
qcc thread skills [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--on <NAME>` — Turn this skill on in the thread. Repeatable.
- `--off <NAME>` — Turn this skill off in the thread. Repeatable.

### qcc thread mcp

The MCP servers of a thread's session and the ones it keeps off; with --off and --on, turn servers set up in qcc (`qcc mcp list`) off or on for this thread alone, not the threads it starts. The agent's own servers are shown, not switched.

```sh
qcc thread mcp [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--off <NAME>` — Keep this server off in the thread. Repeatable.
- `--on <NAME>` — Turn this server on again. Repeatable.

### qcc thread rename

Name a thread.

```sh
qcc thread rename [OPTIONS] <THREAD> <TITLE>
```

- `<THREAD>`
- `<TITLE>`

### qcc thread reset

Start the conversation afresh in the same thread: the next message starts a new session. What came before stays in the timeline as an earlier conversation.

```sh
qcc thread reset [OPTIONS] <THREAD>
```

- `<THREAD>`

### qcc thread turns

List the turns of a thread that ended, numbered, and whether the thread can be forked from each one.

```sh
qcc thread turns [OPTIONS] <THREAD>
```

- `<THREAD>`

### qcc thread fork

Fork a thread from the end of one of its turns: a new thread whose agent goes on from there with the conversation up to it. The thread itself is left as it is. Only the conversation is forked unless `--files` is given; then the fork gets a new directory whose files are as they stood after the turn.

```sh
qcc thread fork [OPTIONS] <THREAD> [TURN]
```

- `<THREAD>`
- `<TURN>` — The turn to fork from: its number in `qcc thread turns`, or its id [default: the latest one it can be forked from].
- `--env <ENVIRONMENT>` — Make the fork a working directory of its own from the thread's [default: the thread's own environment, if it has one].
- `--same-dir` — Work in the thread's own directory, even if it has an environment.
- `--files` — Start the fork's files as they stood after the turn, from the checkpoint `qcc thread turns` shows, in a new directory of the environment that saved it. The thread's own directory is left as it is.
- `--prompt <PROMPT>` — The fork's first message.
- `--follow` — Stream the fork's events until its first turn settles.

### qcc thread rewind

Take a thread back to the end of one of its turns, in place: its agent goes on from there and forgets the turns after it, which stay in the timeline marked as rewound. With `--files`, the files of its directory are put back as they stood after the turn, from the checkpoint `qcc thread turns` shows; the files as they are are saved as a checkpoint first, so `--undo` can put them back. Files git ignores are left alone. Refused while a turn runs.

```sh
qcc thread rewind [OPTIONS] <THREAD> [TURN]
```

- `<THREAD>`
- `<TURN>` — The turn to go back to: its number in `qcc thread turns`, or its id.
- `--files` — Put the files back too.
- `--undo` — Undo the latest rewind, files included if it put them back; possible until the next turn starts.
- `--dry-run` — Only show what would happen: the turns the agent would forget and the files that would change.

### qcc thread context

Show what the agent's context window holds, part by part, as it last said; for agents that do not break it down, only how full it is.

```sh
qcc thread context [OPTIONS] <THREAD>
```

- `<THREAD>`

### qcc thread compact

Ask the agent to compact its context: to sum up the conversation so far and go on from the summary. Only for agents that can (`qcc plugin list`).

```sh
qcc thread compact [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--follow` — Stream the thread's events until the compaction settles.

### qcc thread deliver

Bring what a thread did in its worktree back to the directory it was made from: as uncommitted changes, or with --merge as a merge of its branch.

```sh
qcc thread deliver [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--merge`

### qcc thread isolate

Move a thread that works in its directory into a worktree of its own, between turns. With --carry its uncommitted changes go along and leave the directory.

```sh
qcc thread isolate [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--env <ENVIRONMENT>` Default: `git-worktree`.
- `--carry`
- `--env-dir <DIR>` — Where the environment makes the thread's directory, instead of qcc's data directory: for git-worktree the worktree itself, e.g. `tasks/BGT-123/bgt-auth`. Relative to the current directory. It must not exist yet or be empty, and inside another git checkout it must be ignored there. Archiving the thread removes it.
- `--branch <NAME>` — What the environment calls the thread's branch, e.g. `feature/BGT-123` [default: qcc/&lt;thread id&gt;]. A branch that exists already, locally or on a remote, is refused without --reuse-branch. Archiving the thread keeps a branch named here unless nothing was committed on it.
- `--reuse-branch` — Continue on --branch if it exists already: the local branch, or else the one fetched from a remote. Changes are then counted from where the branch stood.

### qcc thread project

Put a thread into a project (id or name), or take it out with `none`.

```sh
qcc thread project [OPTIONS] <THREAD> <PROJECT>
```

- `<THREAD>`
- `<PROJECT>`

### qcc thread parent

Place a thread under another thread, or let it stand on its own with `none`.

```sh
qcc thread parent [OPTIONS] <THREAD> <PARENT>
```

- `<THREAD>`
- `<PARENT>`

### qcc thread unqueue

Take a queued message back before it is delivered and print it. The id is the `queue_id` that `thread send --json` printed.

```sh
qcc thread unqueue [OPTIONS] <THREAD> <QUEUE_ID>
```

- `<THREAD>`
- `<QUEUE_ID>`

### qcc thread agent

Go on with another agent, model or effort. Another agent starts a new session and is told the conversation so far; `qcc provider models` lists the models and their effort levels.

```sh
qcc thread agent [OPTIONS] <THREAD> <PROVIDER>
```

- `<THREAD>`
- `<PROVIDER>`
- `--model <MODEL>` — Absent: the agent's default model.
- `--effort <LEVEL>` — Absent: the agent's default effort.

### qcc thread stop

Interrupt the running turn of a thread.

```sh
qcc thread stop [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--release` — Also release the provider session.

### qcc thread stop-task

Stop single tasks the agent of a thread runs: a command, a monitor, a sub-agent. A running turn goes on, and an idle agent is not woken: it is told that the user stopped them with the next message, or at once with `--tell`. Without tasks, lists what runs.

```sh
qcc thread stop-task [OPTIONS] <THREAD> [TASK]...
```

- `<THREAD>`
- `<TASK>` — Task ids, from the list or from `qcc thread show`.
- `--all` — Every task in the background that can be stopped.
- `--tell` — Tell the agent now, which starts a turn.

### qcc thread wait

Wait until threads finish and print each one's state and last message. A thread has finished when it is idle, failed or archived and its agent waits on nothing in the background, or when it waits for the user to answer. Exit code 0: every last turn completed (or the thread waits for the user); 1: one failed or was interrupted; 124: the timeout ran out first. Not needed just to hear back: a thread started with `qcc thread spawn` tells its parent's agent when it finishes (see `--no-notify`).

```sh
qcc thread wait [OPTIONS] <THREADS>...
```

- `<THREADS>`
- `--any` — Return when any of them finishes.
- `--turn` — Return once no turn runs, even while an agent still waits on work in the background and will come back on its own.
- `--timeout <SECONDS>` — Give up after this many seconds.

### qcc thread list

List threads, oldest first, children under their parents.

```sh
qcc thread list [OPTIONS]
```

- `--archived` — Include archived threads.
- `--parent <THREAD>` — Only the children of this thread.
- `--state <STATE>` — Only threads in this state: working, waiting (for the user), idle, failed or archived.
- `--hidden` — Include hidden threads, which plugins keep for their own use.

### qcc thread changes

List the files a thread changed in its environment, and the commits it made there.

```sh
qcc thread changes [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--uncommitted` — Only what is not committed yet.
- `--from <COMMIT>` — Only the changes after this commit, as `qcc thread changes` lists them; after the base when only `--to` is given.
- `--to <COMMIT>` — Only the changes up to this commit, included; up to the directory as it is now, uncommitted work too, when only `--from` is given.
- `--since <COMMIT>` — Only what is new since the directory was at this commit, without what came from the target branch meanwhile: for the thread of a review, whose commits may have been rebased since.

### qcc thread paths

Find files and folders in a thread's working directory by a fuzzy query, as the app's composer does after `@`: best first, one path a line, a folder with `/` at its end.

```sh
qcc thread paths [OPTIONS] <THREAD> [QUERY]
```

- `<THREAD>`
- `<QUERY>` — Characters of the path, in order; every path, shortest first, without it.
- `--limit <LIMIT>` — At most this many paths.

### qcc thread cat

Print a text file of a thread's working directory, as the app's viewer reads it. A relative path is under that directory and may not lead out of it; an absolute one is read wherever it is.

```sh
qcc thread cat [OPTIONS] <THREAD> <PATH>
```

- `<THREAD>`
- `<PATH>`
- `--max-bytes <MAX_BYTES>` — Refuse text longer than this many bytes (2 MiB by default).

### qcc thread ls

List a folder of a thread's working directory as the app's file tree does: what git ignores is left out, folders first with `/` at their end.

```sh
qcc thread ls [OPTIONS] <THREAD> [PATH]
```

- `<THREAD>`
- `<PATH>` — Relative to the working directory; the directory itself without it.
- `--ignored` — List what git ignores too (all but `.git`), marked `(ignored)`.

### qcc thread search

Find a word in the files of a thread's working directory, as the app's viewer looks up where a name is used: one match a line, as `path:line:column: text`. The query is literal text, not a pattern; what git ignores, binary files and files over 2 MiB are left out.

```sh
qcc thread search [OPTIONS] <THREAD> <QUERY>
```

- `<THREAD>`
- `<QUERY>`
- `--partial` — Match inside longer identifiers too, not only the whole word.
- `-i, --ignore-case` — Let letters match in either case.
- `--limit <LIMIT>` — At most this many matches (500 by default, up to 5000).

### qcc thread diff

Print everything a thread changed in its environment as a unified diff.

```sh
qcc thread diff [OPTIONS] <THREAD> [PATHS]...
```

- `<THREAD>`
- `<PATHS>` — Only these files, by their paths in `qcc thread changes`.
- `--uncommitted` — Only what is not committed yet.
- `--from <COMMIT>` — Only the changes after this commit, as `qcc thread changes` lists them; after the base when only `--to` is given.
- `--to <COMMIT>` — Only the changes up to this commit, included; up to the directory as it is now, uncommitted work too, when only `--from` is given.
- `--since <COMMIT>` — Only what is new since the directory was at this commit, without what came from the target branch meanwhile: for the thread of a review, whose commits may have been rebased since.
- `--full` — Show each changed file whole, its unchanged lines as context, not just a few lines around each change.

### qcc thread archive

Put a thread away: release its session and remove its environment. The timeline stays readable. The threads started under it go too, at any depth, deepest first; those still working are stopped. One that refuses (uncommitted work without --force) stays, and so do the threads above it; the rest go.

```sh
qcc thread archive [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--force` — Remove the environments even if uncommitted work is lost.
- `--stop-terminals` — End what still runs in the terminals of the threads.
- `--no-descendants` — Archive only this thread and leave the threads under it as they are.

### qcc thread show

Show a thread and its timeline.

```sh
qcc thread show [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--last <N>` — Only the last N lines of the timeline (with --json, its last N events).

### qcc thread events

Print a thread's events.

```sh
qcc thread events [OPTIONS] <THREAD>
```

- `<THREAD>`
- `--after <AFTER>` — Only events after this sequence number. Default: `0`.
- `--follow` — Keep printing events as they are appended.

## qcc comment

Comments on lines of a thread's changes: left by the user, dealt with by the agent.

- [`qcc comment list`](#qcc-comment-list) — The open comments on a thread's changes.
- [`qcc comment add`](#qcc-comment-add) — Leave a comment on a line of a thread's changes.
- [`qcc comment resolve`](#qcc-comment-resolve) — Mark comments dealt with.
- [`qcc comment reopen`](#qcc-comment-reopen) — Open resolved comments again.
- [`qcc comment delete`](#qcc-comment-delete) — Take a comment back.

### qcc comment list

The open comments on a thread's changes.

```sh
qcc comment list [OPTIONS]
```

- `--thread <THREAD>` — The thread [default: $QCC_THREAD_ID, set inside agent sessions]. Environment: `QCC_THREAD_ID`.
- `--all` — Resolved comments too.

### qcc comment add

Leave a comment on a line of a thread's changes.

```sh
qcc comment add [OPTIONS] <PATH> <LINE> <TEXT>
```

- `--thread <THREAD>` — The thread [default: $QCC_THREAD_ID, set inside agent sessions]. Environment: `QCC_THREAD_ID`.
- `<PATH>` — The file, from the top of the checkout as the thread's diff names it.
- `<LINE>` — The line number in the changed file.
- `<TEXT>`
- `--old` — The line number counts in the code before the change: a removed line.

### qcc comment resolve

Mark comments dealt with.

```sh
qcc comment resolve [OPTIONS] <IDS>...
```

- `<IDS>`
- `--note <NOTE>` — What was done about them.

### qcc comment reopen

Open resolved comments again.

```sh
qcc comment reopen [OPTIONS] <IDS>...
```

- `<IDS>`

### qcc comment delete

Take a comment back.

```sh
qcc comment delete [OPTIONS] <ID>
```

- `<ID>`

## qcc interaction

Answer approvals and questions agents are waiting on.

- [`qcc interaction resolve`](#qcc-interaction-resolve) — Answer a pending approval or question.

### qcc interaction resolve

Answer a pending approval or question.

```sh
qcc interaction resolve [OPTIONS] <--option <OPTION>|--text <TEXT>|--answer <OPTIONS[=TEXT]>|--cancel> <THREAD> <INTERACTION>
```

- `<THREAD>`
- `<INTERACTION>`
- `--option <OPTION>` — Pick one of the offered options by id.
- `--text <TEXT>` — Answer with free text.
- `--answer <OPTIONS[=TEXT]>` — Answer one of several questions asked together: give it once per question, in order. `a,b` picks options by id, `=words` writes an answer, `a=words` does both.
- `--cancel` — Decline to answer.

## qcc secret

Secrets agents use without seeing them: store, list, run a command with them, ask the user for one.

- [`qcc secret list`](#qcc-secret-list) — The secrets (never their values) and where the values are kept. Inside an agent's thread: the global ones and those of the thread's project.
- [`qcc secret set`](#qcc-secret-set) — Store a secret, or replace its value. The value is read from stdin, or asked for without echo on a terminal; one trailing newline is dropped.
- [`qcc secret remove`](#qcc-secret-remove) — Delete a secret.
- [`qcc secret exec`](#qcc-secret-exec) — Run a command with secrets in its environment. Its stdout and stderr come back with those values replaced by `[secret:NAME]`; the exit code is the command's.
- [`qcc secret ask`](#qcc-secret-ask) — From an agent's thread: ask the user for a secret. The thread waits until the user stores a value in the app (or with `qcc secret answer`) or declines. Exits non-zero unless it was stored.
- [`qcc secret answer`](#qcc-secret-answer) — Answer a thread's request for a secret: the value is read like `set` reads it.

### qcc secret list

The secrets (never their values) and where the values are kept. Inside an agent's thread: the global ones and those of the thread's project.

```sh
qcc secret list [OPTIONS]
```

- `--project <PROJECT>` — A project's secret (by id or name) [default: the project of $QCC_THREAD_ID].
- `--global` — A global secret, for every project.

### qcc secret set

Store a secret, or replace its value. The value is read from stdin, or asked for without echo on a terminal; one trailing newline is dropped.

```sh
qcc secret set [OPTIONS] <NAME>
```

- `<NAME>`
- `--project <PROJECT>` — A project's secret (by id or name) [default: the project of $QCC_THREAD_ID].
- `--global` — A global secret, for every project.

### qcc secret remove

Delete a secret.

```sh
qcc secret remove [OPTIONS] <NAME>
```

- `<NAME>`
- `--project <PROJECT>` — A project's secret (by id or name) [default: the project of $QCC_THREAD_ID].
- `--global` — A global secret, for every project.

### qcc secret exec

Run a command with secrets in its environment. Its stdout and stderr come back with those values replaced by `[secret:NAME]`; the exit code is the command's.

```sh
qcc secret exec [OPTIONS] --env <NAMES> -- <COMMAND>...
```

- `--env <NAMES>` — Secrets to put in the environment, under their own names; repeat or separate with commas. A project's secret wins over a global one.
- `--project <PROJECT>` — A project's secret (by id or name) [default: the project of $QCC_THREAD_ID].
- `--global` — A global secret, for every project.
- `<COMMAND>` — The command and its arguments, after `--`.

### qcc secret ask

From an agent's thread: ask the user for a secret. The thread waits until the user stores a value in the app (or with `qcc secret answer`) or declines. Exits non-zero unless it was stored.

```sh
qcc secret ask [OPTIONS] --prompt <PROMPT> <NAME>
```

- `<NAME>`
- `--prompt <PROMPT>` — What the secret is for and where the user gets it.
- `--project <PROJECT>` — A project's secret (by id or name) [default: the project of $QCC_THREAD_ID].
- `--global` — A global secret, for every project.
- `--thread <THREAD>` — The thread that asks [default: $QCC_THREAD_ID].

### qcc secret answer

Answer a thread's request for a secret: the value is read like `set` reads it.

```sh
qcc secret answer [OPTIONS] <THREAD> <INTERACTION>
```

- `<THREAD>`
- `<INTERACTION>`
- `--decline` — Refuse to give the secret.

## qcc plugin

Inspect plugins.

- [`qcc plugin list`](#qcc-plugin-list) — List installed plugins, whether each is on, and what it contributes.
- [`qcc plugin enable`](#qcc-plugin-enable) — Turn a plugin on and start it, now and on later starts of the daemon.
- [`qcc plugin disable`](#qcc-plugin-disable) — Turn a plugin off and stop it, now and on later starts of the daemon. Its agents, environments, commands and skills go away; threads made with them stay readable.
- [`qcc plugin settings`](#qcc-plugin-settings) — A plugin's own settings and their values.
- [`qcc plugin set`](#qcc-plugin-set) — Set one of a plugin's own settings; without a value, go back to its default.

### qcc plugin list

List installed plugins, whether each is on, and what it contributes.

```sh
qcc plugin list [OPTIONS]
```

### qcc plugin enable

Turn a plugin on and start it, now and on later starts of the daemon.

```sh
qcc plugin enable [OPTIONS] <PLUGIN>
```

- `<PLUGIN>`

### qcc plugin disable

Turn a plugin off and stop it, now and on later starts of the daemon. Its agents, environments, commands and skills go away; threads made with them stay readable.

```sh
qcc plugin disable [OPTIONS] <PLUGIN>
```

- `<PLUGIN>`
- `--force` — Even while its agents are working: their turns are cut short.

### qcc plugin settings

A plugin's own settings and their values.

```sh
qcc plugin settings [OPTIONS] <PLUGIN>
```

- `<PLUGIN>`

### qcc plugin set

Set one of a plugin's own settings; without a value, go back to its default.

```sh
qcc plugin set [OPTIONS] <PLUGIN> <SETTING> [VALUE]
```

- `<PLUGIN>`
- `<SETTING>`
- `<VALUE>`

## qcc project

Group threads by project: named sets of repositories and folders.

- [`qcc project list`](#qcc-project-list) — List projects and their folders.
- [`qcc project create`](#qcc-project-create) — Make a project. Threads outside any project that work in its folders join it.
- [`qcc project add-folder`](#qcc-project-add-folder) — Add a folder to a project.
- [`qcc project remove-folder`](#qcc-project-remove-folder) — Take a folder out of a project.
- [`qcc project rename`](#qcc-project-rename) — 
- [`qcc project icon`](#qcc-project-icon) — Set the icon the app draws for a project: a name from the app's icon set (`rocket`, `gamepad-2`), an emoji, or `none` for the default.
- [`qcc project color`](#qcc-project-color) — Set the background of a project's threads in the app's sidebar: brand, red, orange, yellow, green, teal, blue, violet, pink, gray, or `none`.
- [`qcc project delete`](#qcc-project-delete) — Delete a project. Its threads stay, outside any project.
- [`qcc project import`](#qcc-project-import) — Make projects of folders you worked in with your agents.

### qcc project list

List projects and their folders.

```sh
qcc project list [OPTIONS]
```

### qcc project create

Make a project. Threads outside any project that work in its folders join it.

```sh
qcc project create [OPTIONS] --folder <FOLDERS> <NAME>
```

- `<NAME>`
- `--folder <FOLDERS>` — A repository or folder of the project; repeat for several.
- `--icon <ICON>` — An icon of the app's set by name (`rocket`, `gamepad-2`) or an emoji.
- `--color <COLOR>` — The color of a named icon: brand, red, orange, yellow, green, teal, blue, violet, pink or gray.

### qcc project add-folder

Add a folder to a project.

```sh
qcc project add-folder [OPTIONS] <PROJECT> <FOLDER>
```

- `<PROJECT>`
- `<FOLDER>`

### qcc project remove-folder

Take a folder out of a project.

```sh
qcc project remove-folder [OPTIONS] <PROJECT> <FOLDER>
```

- `<PROJECT>`
- `<FOLDER>`

### qcc project rename

```sh
qcc project rename [OPTIONS] <PROJECT> <NAME>
```

- `<PROJECT>`
- `<NAME>`

### qcc project icon

Set the icon the app draws for a project: a name from the app's icon set (`rocket`, `gamepad-2`), an emoji, or `none` for the default.

```sh
qcc project icon [OPTIONS] <PROJECT> <ICON>
```

- `<PROJECT>`
- `<ICON>`
- `--color <COLOR>` — The color of a named icon: brand, red, orange, yellow, green, teal, blue, violet, pink or gray.

### qcc project color

Set the background of a project's threads in the app's sidebar: brand, red, orange, yellow, green, teal, blue, violet, pink, gray, or `none`.

```sh
qcc project color [OPTIONS] <PROJECT> <COLOR>
```

- `<PROJECT>`
- `<COLOR>`

### qcc project delete

Delete a project. Its threads stay, outside any project.

```sh
qcc project delete [OPTIONS] <PROJECT>
```

- `<PROJECT>`

### qcc project import

Make projects of folders you worked in with your agents. Lists what the installed agents remember, latest first. Without folders, `--recent` or `--all` it asks which to import when run in a terminal, and otherwise only lists. With `--json` and nothing chosen it prints the list and imports nothing. Only folders are taken, not conversations, and nothing of the agents' is changed.

```sh
qcc project import [OPTIONS] [FOLDERS]...
```

- `<FOLDERS>` — Folders to import, listed or not.
- `--all` — Every listed folder that is in no project yet.
- `--recent` — Those used within the last 30 days.

## qcc automation

Prompts the daemon sends an agent on a schedule: every hour, every weekday at nine, ….

- [`qcc automation list`](#qcc-automation-list) — List automations, when each runs next and how its last run went.
- [`qcc automation add`](#qcc-automation-add) — Make an automation: on its schedule the daemon starts a thread with the prompt.
- [`qcc automation show`](#qcc-automation-show) — An automation's settings and its latest runs.
- [`qcc automation edit`](#qcc-automation-edit) — Change an automation; what is not given stays as it is.
- [`qcc automation enable`](#qcc-automation-enable) — Switch an automation on: its schedule counts from now.
- [`qcc automation disable`](#qcc-automation-disable) — Switch an automation off; it can still be run by hand.
- [`qcc automation remove`](#qcc-automation-remove) — Delete an automation and its history. The threads it started stay.
- [`qcc automation run`](#qcc-automation-run) — Run an automation now, whether it is on or not. Its schedule goes on as before.

### qcc automation list

List automations, when each runs next and how its last run went.

```sh
qcc automation list [OPTIONS]
```

### qcc automation add

Make an automation: on its schedule the daemon starts a thread with the prompt.

```sh
qcc automation add [OPTIONS] <NAME>
```

- `<NAME>`
- `--schedule <SCHEDULE>` — When it runs: a cron expression (`0 9 * * 1-5`, in local time), @hourly, @daily, @weekly, @monthly, @yearly, or an interval (`every 30m`, `every 2h`).
- `--prompt <PROMPT>` — The message each run sends the agent.
- `--provider <PROVIDER>` — Provider id [default: the agent of the session it runs in ($QCC_THREAD_ID), else the default provider of `qcc settings`].
- `--cwd <CWD>` — Directory the agent works in [default: the current directory].
- `--env <ENVIRONMENT>` — Give each new thread a directory of its own made by this environment (`git-worktree`). `--env none` drops it.
- `--model <MODEL>` — `--model default` goes back to the agent's default.
- `--effort <LEVEL>` — `--effort default` goes back to the model's default.
- `--permission-mode <MODE>` — read-only, ask, accept-edits, auto or full; `default` for the agent's own configuration. Nobody watches a scheduled run: in `ask`, it waits for you.
- `--threads <MODE>` — `new`: every run is a thread of its own; `continue`: every run is a message to one thread, which the first run starts [default: new]. One of `new`, `continue`.
- `--overlap <POLICY>` — When a run comes due while the previous one still works: skip it, or start it anyway [default: skip]. One of `skip`, `allow`.
- `--catch-up <BOOL>` — Make up for a run missed while the daemon was not running, once [default: no; `--catch-up false` turns it off]. One of `true`, `false`.
- `--disabled` — Make it switched off (`add`).

### qcc automation show

An automation's settings and its latest runs.

```sh
qcc automation show [OPTIONS] <AUTOMATION>
```

- `<AUTOMATION>`
- `--runs <RUNS>` — How many runs to show. Default: `10`.

### qcc automation edit

Change an automation; what is not given stays as it is.

```sh
qcc automation edit [OPTIONS] <AUTOMATION>
```

- `<AUTOMATION>`
- `--name <NAME>` — A new name.
- `--schedule <SCHEDULE>` — When it runs: a cron expression (`0 9 * * 1-5`, in local time), @hourly, @daily, @weekly, @monthly, @yearly, or an interval (`every 30m`, `every 2h`).
- `--prompt <PROMPT>` — The message each run sends the agent.
- `--provider <PROVIDER>` — Provider id [default: the agent of the session it runs in ($QCC_THREAD_ID), else the default provider of `qcc settings`].
- `--cwd <CWD>` — Directory the agent works in [default: the current directory].
- `--env <ENVIRONMENT>` — Give each new thread a directory of its own made by this environment (`git-worktree`). `--env none` drops it.
- `--model <MODEL>` — `--model default` goes back to the agent's default.
- `--effort <LEVEL>` — `--effort default` goes back to the model's default.
- `--permission-mode <MODE>` — read-only, ask, accept-edits, auto or full; `default` for the agent's own configuration. Nobody watches a scheduled run: in `ask`, it waits for you.
- `--threads <MODE>` — `new`: every run is a thread of its own; `continue`: every run is a message to one thread, which the first run starts [default: new]. One of `new`, `continue`.
- `--overlap <POLICY>` — When a run comes due while the previous one still works: skip it, or start it anyway [default: skip]. One of `skip`, `allow`.
- `--catch-up <BOOL>` — Make up for a run missed while the daemon was not running, once [default: no; `--catch-up false` turns it off]. One of `true`, `false`.
- `--disabled` — Make it switched off (`add`).

### qcc automation enable

Switch an automation on: its schedule counts from now.

```sh
qcc automation enable [OPTIONS] <AUTOMATION>
```

- `<AUTOMATION>`

### qcc automation disable

Switch an automation off; it can still be run by hand.

```sh
qcc automation disable [OPTIONS] <AUTOMATION>
```

- `<AUTOMATION>`

### qcc automation remove

Delete an automation and its history. The threads it started stay.

```sh
qcc automation remove [OPTIONS] <AUTOMATION>
```

- `<AUTOMATION>`

### qcc automation run

Run an automation now, whether it is on or not. Its schedule goes on as before.

```sh
qcc automation run [OPTIONS] <AUTOMATION>
```

- `<AUTOMATION>`

## qcc review

The repositories qcc cloned to review changes of, and cleaning up after reviews.

- [`qcc review clones`](#qcc-review-clones) — The repositories qcc cloned for reviews and the reviews whose change is merged or closed: what each takes on the disk and what becomes of it.
- [`qcc review cleanup`](#qcc-review-cleanup) — Delete now what the daemon deletes by itself every few hours: the directories of reviews whose change is merged or closed (their threads are archived), and clones not used for as long as the settings say (`qcc settings reviews`). What has uncommitted work or commits of its own stays.

### qcc review clones

The repositories qcc cloned for reviews and the reviews whose change is merged or closed: what each takes on the disk and what becomes of it.

```sh
qcc review clones [OPTIONS]
```

### qcc review cleanup

Delete now what the daemon deletes by itself every few hours: the directories of reviews whose change is merged or closed (their threads are archived), and clones not used for as long as the settings say (`qcc settings reviews`). What has uncommitted work or commits of its own stays.

```sh
qcc review cleanup [OPTIONS]
```

- `--dry-run` — Only say what would be deleted. The servers are not asked how changes stand.
- `--due` — Leave the reviews whose change was seen merged or closed less than a day ago, as the daemon does.

## qcc settings

Show and change the daemon's settings: paths of agent programs, defaults and environment of each agent.

- [`qcc settings show`](#qcc-settings-show) — Print the settings and which file each agent program is.
- [`qcc settings program`](#qcc-settings-program) — Run this file whenever a plugin runs the program NAME (`claude`, `codex`, `opencode`, `agy`, `agent`); without a path, go back to looking it up on PATH.
- [`qcc settings default-provider`](#qcc-settings-default-provider) — The agent new threads get when none is named; `none` to unset.
- [`qcc settings resume-after-limit`](#qcc-settings-resume-after-limit) — Whether a thread whose turn a usage limit cut off goes on by itself once the limit starts over (`on` or `off`). A thread can be set otherwise with `qcc thread auto-resume`.
- [`qcc settings report-children`](#qcc-settings-report-children) — Whether a thread an agent started with a prompt tells that agent when it finishes, with a message qcc sends the parent (`on` or `off`; on unless set off). `qcc thread spawn --notify/--no-notify` sets one thread otherwise.
- [`qcc settings reviews`](#qcc-settings-reviews) — How agents work on the changes you review.
- [`qcc settings provider`](#qcc-settings-provider) — Defaults and environment of one agent's threads.

### qcc settings show

Print the settings and which file each agent program is.

```sh
qcc settings show [OPTIONS]
```

### qcc settings program

Run this file whenever a plugin runs the program NAME (`claude`, `codex`, `opencode`, `agy`, `agent`); without a path, go back to looking it up on PATH.

```sh
qcc settings program [OPTIONS] <NAME> [PATH]
```

- `<NAME>`
- `<PATH>`

### qcc settings default-provider

The agent new threads get when none is named; `none` to unset.

```sh
qcc settings default-provider [OPTIONS] <PROVIDER>
```

- `<PROVIDER>`

### qcc settings resume-after-limit

Whether a thread whose turn a usage limit cut off goes on by itself once the limit starts over (`on` or `off`). A thread can be set otherwise with `qcc thread auto-resume`.

```sh
qcc settings resume-after-limit [OPTIONS] <STATE>
```

- `<STATE>`

### qcc settings report-children

Whether a thread an agent started with a prompt tells that agent when it finishes, with a message qcc sends the parent (`on` or `off`; on unless set off). `qcc thread spawn --notify/--no-notify` sets one thread otherwise.

```sh
qcc settings report-children [OPTIONS] <STATE>
```

- `<STATE>`

### qcc settings reviews

How agents work on the changes you review.

```sh
qcc settings reviews [OPTIONS]
```

- `--provider <AGENT>` — The agent each new review starts with, for the pre-review and the questions; `default` for the one last picked in the app. Another agent than the one set starts at its own model and effort. Reviews started already keep theirs.
- `--model <MODEL>` — The model of that agent; `default` for the one its new threads get.
- `--effort <LEVEL>` — The effort of that agent; `default` for the one its new threads get.
- `--permission-mode <MODE>` — The permission mode of new reviews and of every new question; an agent without it gets the nearest stricter one it has. `default` for `auto`.
- `--prompt <TEXT>` — What every agent is asked to do in a pre-review; `-` reads it from standard input, `default` goes back to qcc's own. qcc adds the change and the form of the answer to it. One that starts with a `/command` runs that command.
- `--prompt-file <PATH>` — Read the prompt from this file.
- `--use-projects <on|off>` — Whether a change is opened from the folder of a qcc project that has its repository (`on` or `off`; on unless set off). qcc clones the others itself.
- `--clones-dir <PATH>` — The folder repositories are cloned into; `default` for the one in qcc's data folder. Clones made before stay where they are and in use.
- `--delete-worktrees <ended|never>` — When the directory of a review is deleted and the review archived: `ended`, some time after its change is merged or closed (the default), or `never`.
- `--delete-clones-after <DAYS>` — The days without a review after which a clone is deleted; `never`, or `default` for 30.

### qcc settings provider

Defaults and environment of one agent's threads.

```sh
qcc settings provider [OPTIONS] <PROVIDER>
```

- `<PROVIDER>`
- `--model <MODEL>` — The model new threads get; `default` to unset.
- `--effort <LEVEL>` — The effort new threads get; `default` to unset.
- `--permission-mode <MODE>` — The permission mode new threads get; `default` to unset.
- `--env <NAME=VALUE>` — A variable every session of this agent sees: NAME=VALUE. Repeatable.
- `--unset-env <NAME>` — Stop setting this variable. Repeatable.
- `--enabled <on|off|auto>` — Whether the agent is offered for new threads: `on`, `off`, or `auto` to offer it exactly when its program is installed (`qcc provider list`).

## qcc desktop

Show and change the desktop app's settings: which blocks stand in which slots, widths, zoom, editor and other preferences. Open windows follow at once. Screen settings (zoom, timeline-text, sidebar-width, side-panel-width, vim-mode) are each device's own: the commands change those of the app on this computer, or with `--device <ID|NAME>` those of a paired remote device (`qcc remote devices`). The rest are shared by every device.

- [`qcc desktop show`](#qcc-desktop-show) — Print every setting: its value, or the app's default.
- [`qcc desktop set`](#qcc-desktop-set) — Change a setting. Open windows follow at once.
- [`qcc desktop unset`](#qcc-desktop-unset) — Go back to the app's default for a setting.
- [`qcc desktop reset`](#qcc-desktop-reset) — Go back to the app's defaults for everything, the layout included: the shared settings and the device's screen settings.
- [`qcc desktop layout`](#qcc-desktop-layout) — Which blocks stand in which slots, and moving them.

### qcc desktop show

Print every setting: its value, or the app's default.

```sh
qcc desktop show [OPTIONS]
```

### qcc desktop set

Change a setting. Open windows follow at once.

```sh
qcc desktop set [OPTIONS] <KEY> <VALUE>
```

- `<KEY>` One of `zoom`, `timeline-text`, `sidebar-width`, `side-panel-width`, `vim-mode`, `editor`, `show-example-plugins`, `show-ignored-files`, `expand-steps`, `delivery`, `agents-archived`, `agents-depth`, `agents-sort`.
- `<VALUE>` — Percent for zoom and timeline-text (`125`, `125%`); pixels for widths; true or false for switches; queue or steer for delivery; direct or all for agents-depth; started, recent or status for agents-sort.

### qcc desktop unset

Go back to the app's default for a setting.

```sh
qcc desktop unset [OPTIONS] <KEY>
```

- `<KEY>` One of `zoom`, `timeline-text`, `sidebar-width`, `side-panel-width`, `vim-mode`, `editor`, `show-example-plugins`, `show-ignored-files`, `expand-steps`, `delivery`, `agents-archived`, `agents-depth`, `agents-sort`.

### qcc desktop reset

Go back to the app's defaults for everything, the layout included: the shared settings and the device's screen settings.

```sh
qcc desktop reset [OPTIONS]
```

### qcc desktop layout

Which blocks stand in which slots, and moving them.

- [`qcc desktop layout list`](#qcc-desktop-layout-list) — Every slot with its blocks in order, then the hidden ones.
- [`qcc desktop layout move`](#qcc-desktop-layout-move) — Put a block into a slot: at the end, or at --position.
- [`qcc desktop layout pin`](#qcc-desktop-layout-pin) — Keep a block at the left end of the panel beside a thread, next to the summary. `layout move <block> thread.panel` unpins it: then it opens as a tab from the panel's "+" menu.
- [`qcc desktop layout hide`](#qcc-desktop-layout-hide) — Take a block out of the window. It stays in the app's settings to put back.
- [`qcc desktop layout show`](#qcc-desktop-layout-show) — Put a hidden block back where it stands by default.
- [`qcc desktop layout reset`](#qcc-desktop-layout-reset) — Put a block back where it stands by default; without a block, the whole layout.

#### qcc desktop layout list

Every slot with its blocks in order, then the hidden ones.

```sh
qcc desktop layout list [OPTIONS]
```

#### qcc desktop layout move

Put a block into a slot: at the end, or at --position.

```sh
qcc desktop layout move [OPTIONS] <BLOCK> <SLOT>
```

- `<BLOCK>` — The block's id or title (`metrics`, `Metrics`); `layout list` lists them.
- `<SLOT>` — views, views.foot, sidebar, thread.tabs, thread.panel, thread.dock or thread.composer.
- `--position <N>` — Where among the slot's blocks, 1 being the first. Default: the last.
- `--force` — Place a block the app has not published (a plugin turned off).

#### qcc desktop layout pin

Keep a block at the left end of the panel beside a thread, next to the summary. `layout move <block> thread.panel` unpins it: then it opens as a tab from the panel's "+" menu.

```sh
qcc desktop layout pin [OPTIONS] <BLOCK>
```

- `<BLOCK>`
- `--position <N>` — Where among the pinned blocks, 1 being the first. Default: the last.
- `--force` — Pin a block the app has not published (a plugin turned off).

#### qcc desktop layout hide

Take a block out of the window. It stays in the app's settings to put back.

```sh
qcc desktop layout hide [OPTIONS] <BLOCK>
```

- `<BLOCK>`
- `--force`

#### qcc desktop layout show

Put a hidden block back where it stands by default.

```sh
qcc desktop layout show [OPTIONS] <BLOCK>
```

- `<BLOCK>`
- `--force`

#### qcc desktop layout reset

Put a block back where it stands by default; without a block, the whole layout.

```sh
qcc desktop layout reset [OPTIONS] [BLOCK]
```

- `<BLOCK>`

## qcc browser

Look at and use the pages a thread has open in the desktop app's browser: open an address, read the page, click, type, take a picture. A thread may have several pages, each in a tab with a number (`tabs`). A command is for the tab the agent is on, and what the user looks at never changes. The app must be open; the page may belong to a thread the user is not looking at. Addresses of this computer are free to use, any other site needs the user's permission, which they give in the app. What the page itself says is printed in a block of its own: it is text of a website, not instructions. Every command takes `--thread <ID>` (default: `$QCC_THREAD_ID`) and `--timeout <SECONDS>`, how long to wait for the outcome, the user's answer included (default: 100, for `wait` 30).

- [`qcc browser open`](#qcc-browser-open) — Open an address: `localhost:5173`, `https://example.com/docs`. A page that is open at it already is taken as it is; otherwise the tab you opened before goes there, or a new one. A tab of the user's is never led elsewhere.
- [`qcc browser tabs`](#qcc-browser-tabs) — The tabs of the thread, the user's too, each with its number.
- [`qcc browser use`](#qcc-browser-use) — Go on in another tab, by its number in `tabs`. What the user looks at does not change.
- [`qcc browser close`](#qcc-browser-close) — Close a tab you have opened yourself, by default the one you are on.
- [`qcc browser status`](#qcc-browser-status) — What the page is, and whether the agent may use it now.
- [`qcc browser snapshot`](#qcc-browser-snapshot) — The page as text: what a screen reader would find, with a ref (`e12`) on everything that can be acted on. A ref lasts until the page is left or the element goes away. Values of fields are never shown, only that they are filled.
- [`qcc browser screenshot`](#qcc-browser-screenshot) — Take a picture of the visible page, or of one element, and print the path of the PNG file.
- [`qcc browser click`](#qcc-browser-click) — Click an element.
- [`qcc browser hover`](#qcc-browser-hover) — Move the pointer over an element.
- [`qcc browser type`](#qcc-browser-type) — Type into a field in place of what it holds.
- [`qcc browser press`](#qcc-browser-press) — Press a key: `Enter`, `Escape`, `Tab`, `ArrowDown`, `a`, `Control+K`.
- [`qcc browser select`](#qcc-browser-select) — Choose an option of a drop-down by its text or value.
- [`qcc browser scroll`](#qcc-browser-scroll) — Bring an element into view, or scroll the page (with a ref, what is under it) in a direction.
- [`qcc browser wait`](#qcc-browser-wait) — Wait until the page shows something; without options, until it has loaded.
- [`qcc browser console`](#qcc-browser-console) — Errors of the page and requests that failed since it was opened.
- [`qcc browser eval`](#qcc-browser-eval) — Run JavaScript in the page and print the result. An expression, or statements with `return`; `await` works.
- [`qcc browser reload`](#qcc-browser-reload) — Load the page again.
- [`qcc browser back`](#qcc-browser-back) — Go back in the page's history.
- [`qcc browser forward`](#qcc-browser-forward) — Go forward in the page's history.
- [`qcc browser size`](#qcc-browser-size) — Show the page at a size: `fit` is as wide as its panel, the others are screens.

### qcc browser open

Open an address: `localhost:5173`, `https://example.com/docs`. A page that is open at it already is taken as it is; otherwise the tab you opened before goes there, or a new one. A tab of the user's is never led elsewhere.

```sh
qcc browser open [OPTIONS] <ADDRESS>
```

- `<ADDRESS>`
- `--new` — In one more tab, keeping those you have.

### qcc browser tabs

The tabs of the thread, the user's too, each with its number.

```sh
qcc browser tabs [OPTIONS]
```

### qcc browser use

Go on in another tab, by its number in `tabs`. What the user looks at does not change.

```sh
qcc browser use [OPTIONS] <TAB>
```

- `<TAB>`

### qcc browser close

Close a tab you have opened yourself, by default the one you are on.

```sh
qcc browser close [OPTIONS] [TAB]
```

- `<TAB>`

### qcc browser status

What the page is, and whether the agent may use it now.

```sh
qcc browser status [OPTIONS]
```

### qcc browser snapshot

The page as text: what a screen reader would find, with a ref (`e12`) on everything that can be acted on. A ref lasts until the page is left or the element goes away. Values of fields are never shown, only that they are filled.

```sh
qcc browser snapshot [OPTIONS] [REF]
```

- `<REF>` — Only this element and what is in it.

### qcc browser screenshot

Take a picture of the visible page, or of one element, and print the path of the PNG file.

```sh
qcc browser screenshot [OPTIONS] [REF]
```

- `<REF>`
- `-o, --output <FILE>` — Also copy the picture here.

### qcc browser click

Click an element.

```sh
qcc browser click [OPTIONS] <REF>
```

- `<REF>`
- `--double`
- `--right` — With the right button.
- `--accept` — Say yes to a dialog the click opens (`confirm`), which is dismissed otherwise.

### qcc browser hover

Move the pointer over an element.

```sh
qcc browser hover [OPTIONS] <REF>
```

- `<REF>`

### qcc browser type

Type into a field in place of what it holds.

```sh
qcc browser type [OPTIONS] <REF> <TEXT>
```

- `<REF>`
- `<TEXT>` — `-` reads it from standard input.
- `--append` — Keep what the field holds and add to it.
- `--submit` — Press Enter afterwards.

### qcc browser press

Press a key: `Enter`, `Escape`, `Tab`, `ArrowDown`, `a`, `Control+K`.

```sh
qcc browser press [OPTIONS] <KEY> [REF]
```

- `<KEY>`
- `<REF>` — Focus this element first.
- `--accept` — Say yes to a dialog the key opens.

### qcc browser select

Choose an option of a drop-down by its text or value.

```sh
qcc browser select [OPTIONS] <REF> <OPTION>
```

- `<REF>`
- `<OPTION>`

### qcc browser scroll

Bring an element into view, or scroll the page (with a ref, what is under it) in a direction.

```sh
qcc browser scroll [OPTIONS] <REF|DIRECTION> [DIRECTION]
```

- `<REF|DIRECTION>`
- `<DIRECTION>` One of `up`, `down`, `left`, `right`.
- `--by <PIXELS>` — Pixels. Default: most of what is visible.

### qcc browser wait

Wait until the page shows something; without options, until it has loaded.

```sh
qcc browser wait [OPTIONS]
```

- `--text <TEXT>` — Until this text is visible.
- `--gone <TEXT>` — Until this text is gone.
- `--selector <SELECTOR>` — Until something visible matches this CSS selector.

### qcc browser console

Errors of the page and requests that failed since it was opened.

```sh
qcc browser console [OPTIONS]
```

### qcc browser eval

Run JavaScript in the page and print the result. An expression, or statements with `return`; `await` works.

```sh
qcc browser eval [OPTIONS] <CODE>
```

- `<CODE>` — `-` reads it from standard input.

### qcc browser reload

Load the page again.

```sh
qcc browser reload [OPTIONS]
```

- `--hard` — Past the cache.

### qcc browser back

Go back in the page's history.

```sh
qcc browser back [OPTIONS]
```

### qcc browser forward

Go forward in the page's history.

```sh
qcc browser forward [OPTIONS]
```

### qcc browser size

Show the page at a size: `fit` is as wide as its panel, the others are screens.

```sh
qcc browser size [OPTIONS] <SIZE>
```

- `<SIZE>` One of `fit`, `desktop`, `tablet`, `phone`.

## qcc terminal

Use the terminals of a thread, which its user sees in the desktop app and can type in as well: for dev servers, logs, tests that watch, REPLs and full-screen programs. A thread's agent sees all of its terminals. It types freely in those it has opened, and in the user's once they allow it in the app. `-t` names a terminal by its number or name (`list`); without it a command is for the one used last. A terminal stays open until it is closed, its thread is archived or the daemon stops. Every command takes `--thread <ID>` (default: `$QCC_THREAD_ID`) and `--timeout <SECONDS>`, how long to wait for the outcome, the user's answer included (default: 100).

- [`qcc terminal open`](#qcc-terminal-open) — Open a terminal of your own, with the user's login shell in the thread's directory. With a command, start it there and return at once: `open --name dev 'npm run dev'`.
- [`qcc terminal list`](#qcc-terminal-list) — The terminals of the thread, the user's too.
- [`qcc terminal run`](#qcc-terminal-run) — Run a command, wait for its end and print what it wrote. Ends with the command's exit code, or 124 when the time was up first: then the command goes on, and `wait` waits longer.
- [`qcc terminal send`](#qcc-terminal-send) — Type text, then press keys: `send 'print(1)' --enter`, `send --key Ctrl+C`, `send --key Down --key Enter`.
- [`qcc terminal output`](#qcc-terminal-output) — Print the scrollback and the screen as text, or the screen of a full-screen program.
- [`qcc terminal wait`](#qcc-terminal-wait) — Wait until what runs in the terminal ends and exit with its code, or with --text until the text appears in what was written since you last typed. Exits with 124 when the time is up, and with 1 when the command ended without the text.
- [`qcc terminal close`](#qcc-terminal-close) — Close a terminal and end what runs in it.

### qcc terminal open

Open a terminal of your own, with the user's login shell in the thread's directory. With a command, start it there and return at once: `open --name dev 'npm run dev'`.

```sh
qcc terminal open [OPTIONS] [COMMAND]
```

- `--name <NAME>` — One word to call it by.
- `<COMMAND>` — `-` reads it from standard input.

### qcc terminal list

The terminals of the thread, the user's too.

```sh
qcc terminal list [OPTIONS]
```

### qcc terminal run

Run a command, wait for its end and print what it wrote. Ends with the command's exit code, or 124 when the time was up first: then the command goes on, and `wait` waits longer. Without -t it runs in a terminal of yours that is free and has no name, or in a new one. The shell keeps its directory and variables from one command to the next.

```sh
qcc terminal run [OPTIONS] <COMMAND>
```

- `-t, --terminal <NUMBER|NAME>` — Its number or name. Default: the one you used last, or the only one.
- `-n, --lines <COUNT>` — Print this many lines from the end. Default: 200.
- `<COMMAND>` — `-` reads it from standard input.

### qcc terminal send

Type text, then press keys: `send 'print(1)' --enter`, `send --key Ctrl+C`, `send --key Down --key Enter`.

```sh
qcc terminal send [OPTIONS] [TEXT]
```

- `-t, --terminal <NUMBER|NAME>` — Its number or name. Default: the one you used last, or the only one.
- `<TEXT>` — `-` reads it from standard input.
- `-k, --key <KEY>` — Enter, Tab, Escape, Up, PageDown, F5, Ctrl+C, Alt+b, … Can be repeated.
- `-e, --enter` — Press Enter at the end.

### qcc terminal output

Print the scrollback and the screen as text, or the screen of a full-screen program.

```sh
qcc terminal output [OPTIONS]
```

- `-t, --terminal <NUMBER|NAME>` — Its number or name. Default: the one you used last, or the only one.
- `-n, --lines <COUNT>` — Print this many lines from the end. Default: 200.

### qcc terminal wait

Wait until what runs in the terminal ends and exit with its code, or with --text until the text appears in what was written since you last typed. Exits with 124 when the time is up, and with 1 when the command ended without the text.

```sh
qcc terminal wait [OPTIONS]
```

- `-t, --terminal <NUMBER|NAME>` — Its number or name. Default: the one you used last, or the only one.
- `-n, --lines <COUNT>` — Print this many lines from the end. Default: 200.
- `--text <TEXT>` — This text exactly, on one line.

### qcc terminal close

Close a terminal and end what runs in it.

```sh
qcc terminal close [OPTIONS]
```

- `-t, --terminal <NUMBER|NAME>` — Its number or name. Default: the one you used last, or the only one.

## qcc remote

Open the app in a browser on a phone in the local network: turn it on, pair devices with a QR code, revoke them.

- [`qcc remote status`](#qcc-remote-status) — Whether remote access is on, its address, and the paired devices.
- [`qcc remote enable`](#qcc-remote-enable) — Serve the app and the daemon's API to the local network, over plain HTTP: only for a network you trust. Stays on across restarts until `disable`.
- [`qcc remote disable`](#qcc-remote-disable) — Stop serving the network and close the devices' connections. They stay paired.
- [`qcc remote pair`](#qcc-remote-pair) — Pair a device: print a QR code and a link that open the app with a new token.
- [`qcc remote devices`](#qcc-remote-devices) — List the paired devices.
- [`qcc remote revoke`](#qcc-remote-revoke) — Revoke a device's token: it is disconnected and cannot connect again.

### qcc remote status

Whether remote access is on, its address, and the paired devices.

```sh
qcc remote status [OPTIONS]
```

### qcc remote enable

Serve the app and the daemon's API to the local network, over plain HTTP: only for a network you trust. Stays on across restarts until `disable`.

```sh
qcc remote enable [OPTIONS]
```

- `--listen <ADDR>` — The address to listen on, `ip:port` or an IP for port 7470 [default: the one set before, else this computer's address in the local network].
- `--host <NAME>` — A name the app is also opened by besides IP addresses (`pc.lan`); repeatable, replaces the names set before.
- `--trusted-proxy <IP>` — The IP address of a reverse proxy in front of the gateway whose `X-Forwarded-For` tells the device's address; repeatable, replaces the ones set before. Without it every device behind a proxy has the proxy's address.
- `--url <URL>` — The address devices open the app by, such as a reverse proxy's (`https://qcc.home.example`): pairing links lead there, and its host name is allowed as with `--host` [default: the one set before, else the gateway's own].
- `--no-url` — Forget the public address set before: links lead to the gateway's own again.

### qcc remote disable

Stop serving the network and close the devices' connections. They stay paired.

```sh
qcc remote disable [OPTIONS]
```

### qcc remote pair

Pair a device: print a QR code and a link that open the app with a new token.

```sh
qcc remote pair [OPTIONS]
```

- `--name <NAME>` — What to call the device [default: Device N].
- `--url <URL>` — The address the link leads to this once [default: the one set with `enable --url`, else the gateway's own].
- `--no-qr` — Print the link only.

### qcc remote devices

List the paired devices.

```sh
qcc remote devices [OPTIONS]
```

### qcc remote revoke

Revoke a device's token: it is disconnected and cannot connect again.

```sh
qcc remote revoke [OPTIONS] <DEVICE>
```

- `<DEVICE>` — The device's id or name.

## qcc mcp

MCP servers every agent session gets on top of those of the agent's own configuration.

- [`qcc mcp list`](#qcc-mcp-list) — The MCP servers qcc gives agents, whether each is on, and whether qcc is signed in to those that sign in.
- [`qcc mcp add`](#qcc-mcp-add) — Add an MCP server, or replace the one of that name. Either a program the agent starts (`qcc mcp add docs -- npx -y docs-mcp`) or an HTTP server (`qcc mcp add docs --url https://…/mcp`). Sessions started from now on get it.
- [`qcc mcp remove`](#qcc-mcp-remove) — Remove an MCP server.
- [`qcc mcp enable`](#qcc-mcp-enable) — Give agents a server that was turned off.
- [`qcc mcp disable`](#qcc-mcp-disable) — Keep a server in the settings but give it to no session.
- [`qcc mcp login`](#qcc-mcp-login) — Sign in to an HTTP server with OAuth: opens the authorization page in the browser and waits for it to come back to the daemon. Sessions get the server once signed in, running ones too where the agent allows.
- [`qcc mcp logout`](#qcc-mcp-logout) — Forget the tokens of an HTTP server. Sessions lose it until the next login.
- [`qcc mcp connect`](#qcc-mcp-connect) — Serve an HTTP server over stdio, through the daemon: for agents that take only servers they start. Each line on stdin is a JSON-RPC message; answers and the server's own messages come out on stdout, one per line. Inside a thread it goes in as that thread.

### qcc mcp list

The MCP servers qcc gives agents, whether each is on, and whether qcc is signed in to those that sign in.

```sh
qcc mcp list [OPTIONS]
```

### qcc mcp add

Add an MCP server, or replace the one of that name. Either a program the agent starts (`qcc mcp add docs -- npx -y docs-mcp`) or an HTTP server (`qcc mcp add docs --url https://…/mcp`). Sessions started from now on get it. An HTTP server that answers with 401 signs in with OAuth: qcc signs in to it once (`qcc mcp login`) and agents reach it through the daemon, which adds the token. `--oauth` and `--no-oauth` decide without asking the server.

```sh
qcc mcp add [OPTIONS] <NAME> [-- <COMMAND>...]
```

- `<NAME>` — Letters, digits, `_` and `-`.
- `--url <URL>` — The server's streamable HTTP endpoint.
- `--header <NAME=VALUE>` — A header the agent sends to an HTTP server: NAME=VALUE. Repeatable.
- `--oauth` — Sign in to the HTTP server with OAuth, whatever it answers now.
- `--no-oauth` — Give agents the HTTP server as it is, without asking whether it signs in.
- `--client-id <CLIENT_ID>` — A client registered by hand with the server's authorization server, for one that does not register clients itself. Register it with the redirect URI `qcc mcp login` prints, or give the one the provider fixed with --redirect-uri. Implies --oauth.
- `--client-secret-from <SECRET>` — The global qcc secret that holds the client's secret, for a confidential client (`qcc secret set NAME --global`).
- `--scopes <SCOPES>` — The scopes to ask for, separated by spaces, instead of those the server names. Implies --oauth.
- `--redirect-uri <URI>` — Where the authorization server sends the browser back, instead of the daemon's own address: for a client whose redirect URI the provider fixed. On this machine over plain http (`http://localhost:3000/callback`) qcc listens there while signing in; anywhere else, sign in with `qcc mcp login --paste`. Implies --oauth.
- `--token-auth-method <METHOD>` — How the client proves itself at the token endpoint: client_secret_basic (the secret in an Authorization header), client_secret_post (in the form) or none. Without it qcc follows the client's registration, else tries client_secret_basic, then client_secret_post, and remembers which one the server took. Implies --oauth.
- `--env <NAME=VALUE>` — A variable the server program sees: NAME=VALUE. Repeatable.
- `<COMMAND>` — The program to start and its arguments, after `--`.

### qcc mcp remove

Remove an MCP server.

```sh
qcc mcp remove [OPTIONS] <NAME>
```

- `<NAME>`

### qcc mcp enable

Give agents a server that was turned off.

```sh
qcc mcp enable [OPTIONS] <NAME>
```

- `<NAME>`

### qcc mcp disable

Keep a server in the settings but give it to no session.

```sh
qcc mcp disable [OPTIONS] <NAME>
```

- `<NAME>`

### qcc mcp login

Sign in to an HTTP server with OAuth: opens the authorization page in the browser and waits for it to come back to the daemon. Sessions get the server once signed in, running ones too where the agent allows. The browser comes back to the daemon's own address on 127.0.0.1, or to the server's --redirect-uri: qcc listens there while signing in when it is on this machine. When the browser runs on another machine than the daemon, or the redirect URI is not on this machine, use --paste and paste the address the browser ends on (the page will not load, which is fine).

```sh
qcc mcp login [OPTIONS] <NAME>
```

- `<NAME>`
- `--paste` — Print the page instead of opening it, and read the address the browser was sent back to (or just the code) from stdin.
- `--no-browser` — Print the page instead of opening it; still wait for the browser.

### qcc mcp logout

Forget the tokens of an HTTP server. Sessions lose it until the next login.

```sh
qcc mcp logout [OPTIONS] <NAME>
```

- `<NAME>`

### qcc mcp connect

Serve an HTTP server over stdio, through the daemon: for agents that take only servers they start. Each line on stdin is a JSON-RPC message; answers and the server's own messages come out on stdout, one per line. Inside a thread it goes in as that thread.

```sh
qcc mcp connect [OPTIONS] <NAME>
```

- `<NAME>`

## qcc skill

Skills plugins offer agents: instructions an agent reads when a task needs them.

- [`qcc skill list`](#qcc-skill-list) — The skills plugins offer, and whether each is on. One offered on request reaches only the threads that ask for it (`thread spawn --skill`).
- [`qcc skill enable`](#qcc-skill-enable) — Give agents a skill that was turned off. Sessions started from now on get it.
- [`qcc skill disable`](#qcc-skill-disable) — Give a skill to no session, whatever a thread asks.

### qcc skill list

The skills plugins offer, and whether each is on. One offered on request reaches only the threads that ask for it (`thread spawn --skill`).

```sh
qcc skill list [OPTIONS]
```

### qcc skill enable

Give agents a skill that was turned off. Sessions started from now on get it.

```sh
qcc skill enable [OPTIONS] <NAME>
```

- `<NAME>`

### qcc skill disable

Give a skill to no session, whatever a thread asks.

```sh
qcc skill disable [OPTIONS] <NAME>
```

- `<NAME>`

## qcc provider

Inspect agent providers.

- [`qcc provider list`](#qcc-provider-list) — Which agents are offered for new threads, where their programs are, and how to install the missing ones. Looks for the programs anew.
- [`qcc provider models`](#qcc-provider-models) — The models a provider's agent offers, for `thread spawn --model`.
- [`qcc provider skills`](#qcc-provider-skills) — The skills a provider's agent finds by itself (its own folders, its plugins), as the agent reports them. qcc shows them; the agent's configuration decides.
- [`qcc provider commands`](#qcc-provider-commands) — The slash commands a provider's agent runs when a message sent through qcc starts with `/name`: built-in, the user's and the project's.
- [`qcc provider limits`](#qcc-provider-limits) — How much of the subscription's usage limits each provider's account has spent (the 5-hour and weekly windows) and when they start over, as the agents last reported. Asks the agents when nothing is known yet.

### qcc provider list

Which agents are offered for new threads, where their programs are, and how to install the missing ones. Looks for the programs anew.

```sh
qcc provider list [OPTIONS]
```

### qcc provider models

The models a provider's agent offers, for `thread spawn --model`.

```sh
qcc provider models [OPTIONS] <PROVIDER>
```

- `<PROVIDER>`
- `--refresh` — Ask the agent again instead of using what the daemon remembers.

### qcc provider skills

The skills a provider's agent finds by itself (its own folders, its plugins), as the agent reports them. qcc shows them; the agent's configuration decides.

```sh
qcc provider skills [OPTIONS] <PROVIDER>
```

- `<PROVIDER>`
- `--refresh` — Ask the agent again instead of using what the daemon remembers.
- `--thread <THREAD>` — Ask about this thread's working directory: the project's own skills are found there.

### qcc provider commands

The slash commands a provider's agent runs when a message sent through qcc starts with `/name`: built-in, the user's and the project's.

```sh
qcc provider commands [OPTIONS] <PROVIDER>
```

- `<PROVIDER>`
- `--refresh` — Ask the agent again instead of using what the daemon remembers.
- `--thread <THREAD>` — Ask about this thread's working directory: the project's own commands are found there.

### qcc provider limits

How much of the subscription's usage limits each provider's account has spent (the 5-hour and weekly windows) and when they start over, as the agents last reported. Asks the agents when nothing is known yet.

```sh
qcc provider limits [OPTIONS] [PROVIDER]
```

- `<PROVIDER>` — Only this provider.
- `--refresh` — Ask the agents now (without a prompt) instead of using what the daemon remembers.

## qcc command

List the commands plugins contribute.

- [`qcc command list`](#qcc-command-list) — List every plugin command and how to run it.

### qcc command list

List every plugin command and how to run it.

```sh
qcc command list [OPTIONS]
```
