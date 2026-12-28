# Agents

qcc has no agent loop of its own: real agent CLIs do the work, each through a provider plugin. This
page covers which agents are supported and offered, where their programs are found, their settings
and what is special about some of them.

## Supported agents

| Agent | Provider | qcc runs | Tested with |
| --- | --- | --- | --- |
| Claude Code | `claude-code` | `claude -p`, stream-json | 2.1.325, 2.1.332 |
| Codex | `codex` | `codex app-server` | codex-cli 0.166.0 |
| opencode | `opencode` | `opencode acp` | 1.19.4, 2.0.32 |
| Antigravity | `agy` | `agy acp` | 1.5.27 |
| [Cursor](#cursor) | `cursor` | `agent acp` | Cursor Agent 2026.12.15, grok 2.0.25 |
| [DeepSeek Harness](#deepseek-harness) | `dsh` | `dsh --profile acp` | 0.3.0-rc.5 |
| Test agent | `echo` | nothing | |

Install the ones you want and log in to them as usual (see
[Installing the agents](installation.md#installing-the-agents)).

`echo` is not a real agent. It repeats the text it receives, and on commands (`/slow`, `/ask`,
`/approve`, `/fail`, …) it imitates real ones. It is the daemon's test provider and an example of a
plugin with UI. The app hides it until **Show example plugins** is on; the CLI always has it.

What agents can do differs. The topic pages say which agent does what:
[permission modes](permissions.md), [steering](running-threads.md#messages-during-a-turn),
[background waits](running-threads.md#background-waits),
[sub-agents](running-threads.md#sub-agents), [forks](fork-and-rewind.md),
[context breakdown and usage limits](context-and-limits.md),
[skills and slash commands](skills.md).

## Which agents are offered

An agent is offered for new threads when it is installed: qcc looks for the program its provider
runs. A choice you make stays. An agent turned off is not offered however installed it is; one
turned on stays listed, marked "not installed", while its program is missing. Threads an agent
already has work either way.

```sh
qcc provider list                              # each agent: on or off, where its program is, or how to install it
qcc settings provider codex --enabled off      # on, off, or auto (on when installed)
```

Programs are looked for anew every time the list is asked for, so an agent installed while the
daemon runs appears when you open the settings or the new-thread dialog, or press **Check again**.

The default agent of a new thread is the one you set (`qcc settings default-provider`, or Settings →
General) while it is on and installed, else the first installed one. In the app's
[new thread dialog](desktop.md#new-thread), the agent last used in the project comes before it.
`--provider` names an agent whether it is on or not; if its program is missing, the error says how
to install it.

## Where programs are looked for

In this order:

1. a path set with `qcc settings program <name> <path>`;
2. the daemon's `PATH`;
3. the folders of your home that agents and their runtimes are usually installed in:
   `~/.local/bin`, `~/.npm-global/bin`, `~/.nix-profile/bin`, `~/.local/state/nix/profile/bin`,
   `~/.bun/bin`, `~/.opencode/bin`, `~/.claude/local`, `~/.volta/bin`, `~/.yarn/bin`,
   `~/.local/share/pnpm`, `~/.deno/bin`, `~/.cargo/bin` (on macOS also `/opt/homebrew/bin` and
   `/usr/local/bin`).

A daemon started by the desktop app does not read your shell's startup files, so its `PATH` can
lack what your terminal has. The per-version folders of nvm, fnm, asdf and mise are not searched:
name the program with `qcc settings program`, or put the manager's shim folder on the `PATH` of
your desktop session.

## Settings

The daemon keeps the settings (`<data>/settings.json`, readable only by its owner), so they apply in
the app and in the CLI:

```sh
qcc settings show                                   # where things are and what is set
qcc settings program claude ~/opt/claude/bin/claude # which file to run instead of searching PATH
qcc settings program claude                         # search PATH again
qcc settings default-provider codex                 # default agent for new threads
qcc settings provider claude-code --model sonnet --effort high --permission-mode accept-edits
qcc settings provider codex --env OPENAI_API_KEY=… --unset-env OLD_VAR
qcc settings provider opencode --enabled off        # do not offer it for new threads
```

- **Programs.** A plugin can run only the programs named in its `process` permission (`claude`,
  `codex`, `opencode`, `git`, …). The setting only says which file stands behind a name.
- **Default agent, model, effort and permission mode** fill a new thread when they are not given.
- **Environment variables** are given to every session of this agent (an API key, a configuration
  directory). `LD_*`, `DYLD_*` and `QCC_*` cannot be set.

A file the daemon cannot read or parse (a trailing comma after an edit by hand, say) is not lost:
the daemon starts with the defaults, logs a warning, and before it first writes the file it renames
yours to `settings.json.broken` (then `.broken-2`, …). To use it again, stop the daemon, mend the
copy and put it back. The same holds for `desktop.json`, `remote.json` and `secrets/index.json`.

In the app they are on the [Settings screen](settings.md#agents). Plugins have
[settings of their own](using-plugins.md#plugin-settings).

## DeepSeek Harness

Install `dsh` (the `@deepseek-ai/dsh` package) so that qcc finds it in `PATH`, or name the file with
`qcc settings program dsh <path>`. The first start creates the `acp` profile in `~/.dsh`. qcc does
not edit your dsh configuration or profiles.

### Signing in

Once, outside qcc, in either way:

- **A DeepSeek account:** run `dsh web` and sign in in its settings. The `acp` profile uses the same
  sign-in.
- **An API key:** save it in `dsh web` under Settings → Models, or give it to qcc with
  `qcc settings provider dsh --env DEEPSEEK_API_KEY=…`. That variable reaches sessions, but not the
  listing of models. A variable exported in your shell does not reach the agent.

With neither, a session starts and its first turn fails with dsh's own error and these two ways.
dsh's default model needs an API key: with an account and no key, qcc's sessions that name no model
run the account's first one. Listing models leaves no trace in your dsh sessions.

### What is different

- Its [permission modes](permissions.md#deepseek-harness) are set by qcc inside dsh.
- The thread's qcc [skills](skills.md) are in the catalog of dsh's own `skill` tool, next to yours
  (`.dsh/skills`, `.agents/skills`). Loading one, or reading its file, is never asked about, in any
  mode. A skill of the same name in the project wins over qcc's; qcc's wins over one in your home
  folder. A skill turned on in a running session is in the catalog from your next message.
- Messages and thoughts arrive whole, not word by word.
- No steering (a message to a busy thread is queued), forks, compaction, slash commands or session
  titles; it asks no questions of its own.
- No token counts: qcc shows how full the context is, not what was spent. No breakdown of the
  context and no usage limits.
- A sub-agent shows as its call only, not its steps.
- It takes no images in a prompt: attached images reach it as paths of the files.
- No status of MCP servers. A server it cannot reach would fail the whole session, so qcc starts the
  session without it and says so in the thread.

## Cursor

- qcc cannot list Cursor's models beforehand (see [Models](models.md#models)): type the id the
  session uses.
- Every session passes `--trust`, which trusts project rules, skills, hooks and MCP servers in the
  working directory; qcc warns about it in the timeline.
- It cannot fork a thread. qcc continues a thread with ACP `session/resume`.

## When memory runs out

Agents run builds and tests, and several at once can use up the machine's memory. On Linux with a
user systemd every session gets a cgroup of its own, away from the daemon, the app and the other
sessions, so what the system kills is one session, not all of qcc:

- When the kernel kills a single process, such as a compiler, the agent goes on and sees the command
  fail.
- When the agent itself is killed, by the kernel or with its whole session by systemd-oomd, its turn
  fails with "claude was killed: the system ran out of memory". The other threads are not touched.
  Send the thread a message to go on: the conversation is resumed.

qcc learns the reason from the systemd journal. Where that is not readable the turn fails with a
plain "claude was killed".

The sessions are visible as `qcc-<agent>-<thread>-<pid>.scope`:

```sh
systemd-cgls --user-unit app-qcc.slice                    # each session and what it runs
systemctl --user status 'qcc-*'                           # memory and CPU of each
systemd-cgtop                                             # the same, live
```

A program an agent leaves in the background stays when the session ends, as it would without
systemd, and keeps the session's scope until it exits.

**Limits.** qcc sets none. systemd's own settings work on these units, if you want them:

```sh
systemctl --user set-property app-qcc.slice MemoryMax=20G   # all sessions together
```

```ini
# ~/.config/systemd/user/qcc-.scope.d/memory.conf, then `systemctl --user daemon-reload`:
# each session started afterwards
[Scope]
MemoryMax=8G
```

A project's setup and teardown scripts ([worktrees](projects-and-worktrees.md#worktree)) get a scope
the same way. Without a user systemd (macOS, containers, other init systems), and in the cases
listed in [Installation](installation.md#the-daemons-cgroup), sessions run as plain children of the
daemon.
