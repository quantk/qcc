# Introduction

qcc is a control center for coding agents. It runs Claude Code, Codex, opencode, Antigravity, Cursor
and DeepSeek Harness side by side:
you watch every agent in one place, answer whichever one needs you, and agents can hand work to
other agents.

qcc has no agent loop of its own. The real agent CLIs do the work; qcc runs their sessions as
**threads**, keeps every thread's timeline in a journal, isolates threads in git worktrees, lets
agents start other agents, and is extended with WebAssembly plugins.

![A thread in a worktree: the agent edits the code, runs the tests and explains the fix; the right panel shows how full the context window is, what fills it and the size of each request](images/timeline.png)

## What it does

- **One timeline for every agent.** Claude Code, Codex, opencode, Antigravity, Cursor and DeepSeek
  Harness speak different protocols. qcc turns each into the same timeline: messages, commands with
  output, edits with diffs, tool and
  MCP calls, permission prompts and questions, and the agent's task list ticked off as it goes.
- **Many agents at once.** The sidebar of the app shows who needs you, who is working and who is
  done, and which idle agents still wait on a background job or a timer.
- **Answer from anywhere.** Approve a command or answer an agent's question from its thread, from
  the parent's view of the agents it started, or from the CLI.
- **Isolated worktrees.** A thread can get its own git worktree on its own branch. Review the
  changes, comment on lines like in a code review, then apply or merge the work into your checkout.
- **Agents start agents.** Agents delegate through the `qcc` CLI. Children inherit the parent's
  project, model and permission mode and never run with more freedom than the parent.
- **Switch mid-thread.** Change the model, effort, permission mode or even the agent between turns;
  the new agent gets the conversation so far. Queue a message or steer it into the running turn.
  Fork a thread from any reply to try another way.
- **Context you can see.** How full the context window is, what fills it, compaction on request,
  and how much of the Claude and Codex subscription limits is left.
- **Shared setup.** MCP servers, skills and per-agent settings live in the daemon and reach every
  agent, on top of each agent's own configuration.
- **Plugins all the way down.** Providers, worktrees and orchestration are ordinary
  `wasm32-wasip2` plugins with explicit permissions. Yours can add commands, skills, settings,
  screens and tabs.

## How it fits together

- **`qccd`**, the daemon, holds the threads, the event journal (SQLite) and the plugin host. Agents
  keep working when the app is closed.
- **`qcc`**, the CLI, has `--json` on every command. Agents use the same CLI to start other agents
  and wait for them.
- **The desktop app** (Electron + React) is a control panel over the same daemon.
- **Plugins** connect the daemon to the agents (`provider-claude-code`, `provider-codex`,
  `provider-acp` for opencode, `provider-agy` for Antigravity, `provider-cursor` for Cursor,
  `provider-dsh` for DeepSeek Harness),
  make worktrees (`env-git-worktree`), teach agents to delegate
  (`orchestration`), show notifications, GitHub pull requests and GitLab merge requests.

The rule behind it: *the bridge knows the dialect, the core knows the timeline.* The core never
branches on which agent it talks to, and the built-in plugins use the same public API as yours.
The words used throughout these pages — thread, turn, timeline, provider, environment — are
explained in [Concepts](concepts.md).

## Where to go next

- [Installation](installation.md): the install script, the desktop bundles, building from source.
- [Quick start](quick-start.md): the first threads, from the app and from the CLI.
- [Desktop app](desktop.md): the window, and a page for each part of it.
- [Agents](agents.md): which agents are supported, their models and permissions.
- [CLI reference](cli.md): every `qcc` command and option.
