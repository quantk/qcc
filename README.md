<p align="center">
  <img src="docs/images/banner.svg" alt="qcc — a control center for coding agents" width="100%">
</p>

<p align="center">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-eaa953?style=flat-square">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1d212a?style=flat-square&logo=rust&logoColor=white">
  <img alt="Electron" src="https://img.shields.io/badge/Electron-43-1d212a?style=flat-square&logo=electron&logoColor=9FEAF9">
  <img alt="Plugins: WebAssembly" src="https://img.shields.io/badge/plugins-WebAssembly-1d212a?style=flat-square&logo=webassembly&logoColor=white">
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-1d212a?style=flat-square&logo=linux&logoColor=white">
</p>

<p align="center">
  <b>Run Claude Code, Codex, opencode, Antigravity, Cursor and DeepSeek Harness side by side.<br>
  Watch every agent in one place, answer whichever one needs you, and let agents delegate to agents.</b>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#a-closer-look">Screenshots</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="https://qcc.quantick.dev">Website</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <img src="docs/images/demo.gif" alt="A lead agent starts three children in their own git worktrees; they appear under it in the sidebar, one asks for permission to run its tests and is allowed from Agents in the side panel, and the lead sums up their work, naming each child by a chip that opens its thread" width="100%">
  <br>
  <sub><i>A lead agent hands three tasks to children in their own worktrees. They work side by side under it in the sidebar; one waits for permission to run its tests, answered from Agents in the side panel, and the lead reports back.</i></sub>
</p>

---

qcc has no agent loop of its own. The real agent CLIs do the work; qcc runs their sessions as
**threads**, keeps every thread's timeline in a journal, isolates threads in git worktrees, lets
agents start other agents, and is extended with WebAssembly plugins.

## Features

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>🧵 One timeline for every agent</h3>
      Claude Code, Codex, opencode, Antigravity, Cursor and DeepSeek Harness speak different protocols. qcc turns each into the same
      timeline: messages, commands with output, edits with diffs, tool and MCP calls, permission
      prompts and questions, and the agent's task list ticked off as it goes.
    </td>
    <td width="33%" valign="top">
      <h3>🛰️ Many agents at once</h3>
      The thread list shows who needs you, who is working and who is done, and which idle agents
      still wait on a background job or a timer. Search it, filter it by state, pin what matters.
      Metrics of tokens, turns and tools over time.
    </td>
    <td width="33%" valign="top">
      <h3>✋ Answer from anywhere</h3>
      Approve a command or answer an agent's question from its thread, from the parent's view of
      the agents it started, from the CLI, or from your phone's browser at home.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🌿 Isolated worktrees</h3>
      A thread can get its own git worktree on its own branch. Review the changes, comment on lines
      like in a code review, then apply or merge the work into your checkout.
    </td>
    <td valign="top">
      <h3>🪆 Agents start agents</h3>
      Agents delegate through the <code>qcc</code> CLI. Children inherit the parent's project,
      model and permission mode and never run with more freedom than the parent.
    </td>
    <td valign="top">
      <h3>🔀 Switch mid-thread</h3>
      Change the model, effort, permission mode or even the agent between turns; the new agent gets
      the conversation so far. Queue a message or steer it into the running turn. Fork a thread from
      any reply to try another way.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🔍 Context you can see</h3>
      How full the context window is, what fills it (system prompt, tools, MCP, memory, skills),
      how it grew request by request, and compaction on request. How much of the Claude and Codex subscription limits is left,
      always in the sidebar.
    </td>
    <td valign="top">
      <h3>🧰 Shared setup</h3>
      MCP servers, skills and per-agent settings live in the daemon and reach every agent, on top
      of each agent's own configuration.
    </td>
    <td valign="top">
      <h3>🧩 Plugins all the way down</h3>
      Providers, worktrees and orchestration are ordinary <code>wasm32-wasip2</code> plugins with
      explicit permissions. Yours can add commands, skills, settings, screens and tabs.
    </td>
  </tr>
  <tr>
    <td colspan="3" valign="top">
      <h3>🖥️ Browser and terminals beside the chat</h3>
      Open a dev server or your shell in the side panel of a thread. Agents work in the same pages and
      terminals through <code>qcc browser</code> and <code>qcc terminal</code>, so you see what they do and can take over.
    </td>
  </tr>
</table>

## A closer look

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/timeline.png" alt="A thread in a worktree: the agent's edits as highlighted diffs, the tests and the commit it ran, its answer and the turn's summary line; the side panel shows how full the context window is, what fills it and the size of each request">
      <p align="center"><b>Timeline</b><br><sub>Commands, edits with highlighted diffs and the answer. Beside them, the context window: what fills it and how it grew request by request.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/changes.png" alt="A worktree thread with Changes open in the side panel beside the conversation: the diff of the new files and a review comment on a line, ready to send to the agent">
      <p align="center"><b>Review</b><br><sub>Comment on lines of a worktree's diff, send the comments to the agent, apply or merge.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/orchestration.png" alt="A lead thread whose three subthreads have finished: the answer names each child by a chip that opens its thread, and the children sit under the lead in the sidebar">
      <p align="center"><b>Orchestration</b><br><sub>A lead agent delegated three tasks, waited for them and reports back. Each child is a chip that opens its thread.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/agents.png" alt="Agents open in the side panel of a lead thread: one child is done, one is working, one waits for permission to run a command, with Allow and Deny right on its card">
      <p align="center"><b>Agents</b><br><sub>What each child of a thread is doing. Answer a permission prompt right from the card.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/browser.png" alt="The project's dev server open in the side panel beside the conversation: the agent has highlighted the overdue invoices and clicked the Overdue filter; a bar says Claude Code is using this page, with a Take over button">
      <p align="center"><b>Browser</b><br><sub>The agent checks its change in a page you see beside the chat. Take over whenever you like.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/terminal.png" alt="A terminal in the side panel, opened by the agent, beside the conversation: a test watcher showed one failure and, after the agent's fix, all six tests passing">
      <p align="center"><b>Terminal</b><br><sub>Tests or a dev server the agent started keep running where you can watch them and type.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/mcp.png" alt="The MCP servers screen: counters of ready, needing sign-in and disabled servers, the servers qcc gives every agent with a switch each, and a server from the agent's own configuration">
      <p align="center"><b>MCP servers</b><br><sub>Servers qcc gives every agent, each with a switch, next to the agents' own, with their state across threads.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/skills.png" alt="The Skills screen: Claude Code's installed skills in a list and one skill's text open beside it">
      <p align="center"><b>Skills</b><br><sub>qcc's skills and each agent's own in one list. Open one to read its text, source and files.</sub></p>
    </td>
  </tr>
  <tr>
    <td colspan="2" valign="top">
      <img src="docs/images/remote.png" alt="qcc in a phone's browser, three screens: the thread list with one thread waiting, a permission prompt with Allow and Deny, and a lead's summary of its children's work">
      <p align="center"><b>From your phone</b><br><sub>The same app in the browser through remote access: see who needs you and answer. It notifies you with the page closed, too.</sub></p>
    </td>
  </tr>
</table>

## How it fits together

```mermaid
flowchart LR
  app["🖥️ Desktop app"] --> qccd
  cli["⌨️ qcc CLI"] --> qccd
  agentcli["🤖 agents, through the CLI"] --> qccd
  qccd[("qccd<br>daemon · SQLite journal")]
  subgraph plugins ["WASM plugins"]
    claude["provider-claude-code"]
    codex["provider-codex"]
    acp["provider-acp"]
    agy["provider-agy"]
    cursor["provider-cursor"]
    dsh["provider-dsh"]
    wt["env-git-worktree"]
    orch["orchestration"]
    notify["notify"]
    gh["github"]
    gl["gitlab"]
  end
  qccd --> claude --> c1["claude -p"]
  qccd --> codex --> c2["codex app-server"]
  qccd --> acp --> c3["opencode acp"]
  qccd --> agy --> c4["agy acp"]
  qccd --> cursor --> c5["agent acp"]
  qccd --> dsh --> c6["dsh acp"]
  qccd --> wt --> git["git"]
  qccd --> orch
  qccd --> notify -. "notification.show" .-> app
  qccd --> gh -. "https" .-> github["GitHub API"]
  qccd --> gl -. "https" .-> gitlab["GitLab API"]
```

- **`qccd`**, the daemon, holds the threads, the event journal and the plugin host. Agents keep
  working when the app is closed.
- **`qcc`**, the CLI, has `--json` on every command. Agents use the same CLI to start other agents
  and wait for them.
- **The desktop app** (Electron + React) is a control panel over the same daemon.

The rule behind it: *the bridge knows the dialect, the core knows the timeline.* The core never
branches on which agent it talks to, and the built-in plugins use the same public API as yours.

## Getting started

Releases for Linux (x86_64, aarch64) and macOS (Apple silicon) are on the
[releases page](https://github.com/quantk/qcc/releases); 0.12.1 was the last one for Intel Macs.

There are two ways to install it; [Installation](docs/installation.md) has the details.

**Linux (other than NixOS) and macOS:** one command installs the CLI and the daemon (`qcc` and
`qccd`, into `$XDG_BIN_HOME` or `~/.local/bin`) and the desktop app, without root:

```sh
curl -LsSf https://raw.githubusercontent.com/quantk/qcc/main/install.sh | sh
```

On Linux x86_64 the app goes to `~/.local/lib/qcc-desktop` with an entry in the applications menu;
it needs Ubuntu 22.04 or an equivalent, and from Ubuntu 23.10 on [one step more or the
`.deb`](docs/installation.md#the-sandbox-on-ubuntu). On macOS (12 or newer) `qcc.app` goes to
`/Applications`, or `~/Applications` if that is not writable. Linux aarch64 has no app build and gets only the CLI and
the daemon. Pass `sh -s -- --no-desktop` (or set `QCC_NO_DESKTOP=1`) to skip the app,
`QCC_VERSION=vX.Y.Z` for a particular release. The app starts the `qccd` it carries when no daemon
is running; keep the app and the CLI from the same release.

**Nix and NixOS:** use the flake. On NixOS it is the only way to get the app: the AppImage from
`install.sh` does not start there. It builds the CLI, the daemon and the app from source (there is
no binary cache, so the first build takes a while):

```sh
nix profile install github:quantk/qcc      # the app, qcc and qccd
```

`nix run github:quantk/qcc` opens the app without installing it. As a flake input:
`inputs.qcc.url = "github:quantk/qcc";` and `inputs.qcc.packages.${pkgs.system}.default` in
`environment.systemPackages` or `home.packages`; see
[Installation](docs/installation.md#nix-and-nixos).

**From source:** qcc is developed on Linux. Everything builds inside a Nix flake, and `./dev`
enters it by itself.

```sh
git clone https://github.com/quantk/qcc.git && cd qcc
./dev app        # build a release, install it to ~/.local/lib/qcc and open the app
```

The CLI of that build is `~/.local/lib/qcc/qcc`; put the directory on your `PATH` to call it as
`qcc`. An installed release has `qcc` on your `PATH` already.

Install the agents you want (`claude`, `codex`, `opencode`, `agy`, `agent`, `dsh`) and log in to them as usual. qcc finds
them in `PATH`, or you can point it at a binary in the settings. Then:

```sh
qcc thread spawn --provider claude-code --permission-mode ask --prompt 'what is in this directory?' --follow
qcc thread spawn --provider codex --env git-worktree --prompt 'add tests for the parser'
qcc thread list
qcc thread send <thread-id> 'and one more thing' --steer
qcc thread diff <thread-id>
qcc thread deliver <thread-id>     # apply the worktree's work to your checkout
```

No agent installed yet? `./dev demo` runs a few threads of the built-in `echo` test agent against a
temporary daemon.

| Agent       | Provider      | Through                  | Tested with         |
| ----------- | ------------- | ------------------------ | ------------------- |
| Claude Code | `claude-code` | `claude -p`, stream-json | Claude Code 2.1.325, 2.1.332 |
| Codex       | `codex`       | `codex app-server`       | codex-cli 0.166.0   |
| opencode    | `opencode`    | `opencode acp`           | opencode 1.19.4, 2.0.32 |
| Antigravity | `agy`         | `agy acp`                | Antigravity CLI 1.5.27  |
| Cursor      | `cursor`      | `agent acp`              | Cursor Agent / grok 2.0.25 |
| DeepSeek Harness | `dsh`    | `dsh --profile acp`      | DeepSeek Harness 0.3.0-rc.5 |

## Documentation

The documentation is also on the website, with search: **[qcc.quantick.dev](https://qcc.quantick.dev)**.
New here? Start with the [quick start](docs/quick-start.md) and the [concepts](docs/concepts.md);
every command is in the [CLI reference](docs/cli.md).

| | |
| --- | --- |
| 🖥️ [Desktop app](docs/desktop.md) | the window and thread list; [timeline](docs/timeline.md), [side panel and changes](docs/side-panel.md), [browser](docs/browser.md), [terminal](docs/terminal.md), [shortcuts](docs/keyboard.md), [settings and layout](docs/settings.md) |
| 🤖 [Agents](docs/agents.md) | supported agents, their settings; [models, effort and switching agents](docs/models.md) |
| 🛡️ [Permission modes](docs/permissions.md) | what an agent may do without asking, per agent |
| 🧵 [Running threads](docs/running-threads.md) | queue and steer, attachments, task list, background work, sub-agents, compaction; [forks and rewind](docs/fork-and-rewind.md) |
| 📊 [Context, limits and metrics](docs/context-and-limits.md) | what fills the context, subscription limits, resuming after one, spending |
| 🔌 [MCP servers](docs/mcp.md) | one set of servers for every agent, OAuth sign-in; [skills and slash commands](docs/skills.md) |
| 🌿 [Projects and worktrees](docs/projects-and-worktrees.md) | projects, isolated worktrees, delivering work back, comments on changes |
| 🪆 [Orchestration](docs/orchestration.md) | agents starting agents, permission inheritance, `handoff` and `review` |
| ⏰ [Automations](docs/automations.md) | prompts sent to an agent on a schedule: cron or intervals, overlapping and missed runs, history |
| 🧠 [Memory](docs/memory.md) | one memory for every agent in place of each one's own: entries agents save, an index at the start of each session, search, retract and undo |
| 🔑 [Secrets](docs/secrets.md) | tokens and passwords agents use without seeing them: keyring storage, `qcc secret exec` with redacted output, asking the user through a hidden field |
| 📱 [Remote access](docs/remote-access.md) | the app in a phone's browser, with notifications |
| 🐙 [GitHub](docs/github.md) | pull requests of a thread's branch beside the thread: checks, mergeability, reviews, unresolved review threads; a watch that wakes the agent on failed checks, reviews and conflicts; github.com and GitHub Enterprise |
| 🦊 [GitLab](docs/gitlab.md) | merge requests of a thread's branch beside the thread: pipeline, mergeability, approvals, open discussions; a watch that wakes the agent on a failed pipeline, comments and conflicts; review of a merge request: diff, discussions, draft comments posted only on confirmation, files and discussions handed to the agent; the [Reviews](docs/reviews.md) screen with the merge requests that wait for you, each opened in full in a worktree, with an agent to ask about its lines and the discussions to answer and resolve; gitlab.com and self-hosted |
| 🧩 [Plugins](docs/using-plugins.md) | installing and permissions; [writing a plugin](docs/plugins.md), [provider plugins](docs/provider-plugins.md) |
| 🛠️ [Development](docs/development.md) | dev commands, architecture, recorded agent traffic |

Contributing with a coding agent? [AGENTS.md](AGENTS.md) has the rules of the codebase.

## License

MIT.
