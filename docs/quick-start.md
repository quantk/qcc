# Quick start

This page assumes qcc and at least one agent are installed (see [Installation](installation.md)).
No agent yet? The built-in `echo` provider is a test agent that answers without any account; in the
app it is hidden until **Show example plugins** is turned on in the settings.

## Bring your projects

On a clean install, with no thread and no project yet, the app and a phone's browser open a short
setup in three steps. Each step can be skipped, or all of them with **Skip setup**:

1. **Agents.** The ones found, each with a switch, how to install the others, **Check again**, and
   the default agent.
2. **Projects.** The folders you worked in with those agents, with their name, path, agents, last
   use and number of sessions. The checked ones become [projects](projects-and-worktrees.md#projects);
   those used in the last 30 days are checked to begin with.
3. **Done.** Start a first thread in one of them.

The daemon remembers that the setup was finished or skipped, so no other window shows it again.
**Settings → Setup** runs it again, or only imports projects.

The CLI does the same:

```sh
qcc project import                    # list what was found; asks which to take in a terminal
qcc project import --recent           # those used in the last 30 days; --all for every one
qcc project import ~/src/shop-api     # the folders you name
```

Only folders are taken: a path, a name, a time and a count of sessions. Conversations are not
imported, and the agents' files and settings are not changed. A git worktree counts as its
repository, and folders that are gone, temporary folders, your home folder and `/` are left out.
What each agent can tell differs:

| Agent | Where its folders come from | What is missing |
| --- | --- | --- |
| Claude Code | the folder names in `~/.claude.json` and its session files | time and count of a folder known from `~/.claude.json` alone |
| Codex | its latest 500 session files and the folders in `config.toml` | time and count of a folder known from `config.toml` alone |
| opencode | `opencode api --standalone GET /api/project`, which opencode logs like any run of it | number of sessions |
| DeepSeek Harness | `~/.dsh/storages/workspace.json` | |
| Antigravity | `~/.gemini/projects.json` and Antigravity's list of last conversations | number of sessions; the time of a folder without a last conversation |
| Cursor | nowhere: it keeps chats under hashes and slugs that do not say which folder | every folder |

Only installed agents are asked. One that cannot answer is named in a warning, and the others are
listed all the same.

## In the app

1. Open the app. It starts the daemon if none is running.
2. Press `Ctrl+N` for a new thread. Pick the directory (or a project and its folder), the agent,
   the model, the effort and the [permission mode](agents.md#permission-mode). Turn on the
   worktree switch to give the thread a git worktree of its own, so the agent does not touch your
   checkout.
3. Write the first message. The timeline shows what the agent does as it does it: messages,
   commands with their output, edits with diffs, tool calls.
4. When the agent asks for permission or asks a question, the thread shows **Needs your answer**
   in the sidebar; answer it in the thread.
5. Write the next message while the agent works: it is queued for the next turn, or, with
   **Steer**, mixed into the running one.
6. For a worktree thread, look at the **Changes** tab, comment on lines if something should be
   different, then **Apply to …** or **Merge** the work into your checkout.

Everything the app shows is described in [Desktop app](desktop.md).

## From the CLI

Start a thread and follow it until the first turn ends:

```sh
qcc thread spawn --provider claude-code --permission-mode ask --prompt 'what is in this directory?' --follow
```

`--follow` streams the thread's events to the terminal. Without it the command prints the thread's
id and returns; the agent goes on working in the daemon.

```sh
qcc thread list                                # every thread and its state
qcc thread show <thread-id> --last 20          # the last lines of its timeline
qcc thread send <thread-id> 'and one more thing'            # queued behind a running turn
qcc thread send <thread-id> 'use the other API' --steer     # mixed into the running turn
```

When an agent waits for an answer (its state is `waiting`), the request is in its timeline:

```sh
qcc thread list --state waiting
qcc thread show <thread-id> --last 5
qcc interaction resolve <thread-id> <interaction-id> --option <option-id>   # or --text '…', or --cancel
qcc interaction resolve <thread-id> <interaction-id> --answer 0 --answer 1,2 --answer '=my own words'
```

Several questions asked together take one `--answer` per question, in order: option ids separated
by commas, `=` and words of your own, or both (`1=but only on weekdays`). `qcc thread show` lists
each question with its options' ids.

```sh
```

### Work in a worktree

```sh
qcc thread spawn --provider codex --env git-worktree --prompt 'add tests for the parser'
qcc thread changes <thread-id>     # files changed and commits made since the base
qcc thread diff <thread-id>        # all of it as one patch
qcc thread deliver <thread-id>     # apply the work to your checkout as uncommitted changes
qcc thread deliver <thread-id> --merge   # or merge the thread's branch
qcc thread archive <thread-id>     # release the session and remove the worktree
```

More on worktrees, their branches and setup scripts in [Projects and
worktrees](projects-and-worktrees.md).

### Let an agent delegate

Inside a session qcc started, the agent has `qcc` (`$QCC_BIN`) and its own thread id
(`$QCC_THREAD_ID`). A thread it spawns becomes its child, inherits its project, model and
permission mode, and tells it when it finishes: qcc sends the parent a message with the child's
answer, so the agent can end its turn meanwhile. When it needs the answer right away, it waits:

```sh
qcc thread spawn --prompt 'fix the flaky test in tests/e2e.rs' --env git-worktree
qcc thread wait <child-id>
```

The bundled `orchestration` plugin gives every agent a skill that teaches it this. See
[Orchestration](orchestration.md).

## Without an agent

From a checkout of the repository, `./dev demo` starts a temporary daemon, runs a few threads of
the `echo` agent through it and stops it:

```sh
./dev demo
```

With a daemon running, the same agent is available to the CLI:

```sh
qcc thread spawn --provider echo --prompt 'hello from qcc' --follow
qcc thread spawn --provider echo --prompt '/tool grep' --follow
```
