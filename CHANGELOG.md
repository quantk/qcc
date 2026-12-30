# Changelog

All notable changes to qcc are written down here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and qcc follows
[Semantic Versioning](https://semver.org/); see [Versioning](docs/releasing.md#versioning).

## [0.16.0] - 2026-12-30

Protocol version 63, plugin API 0.34: the daemon, CLI and app of 0.15 cannot talk to those of this
release; update them together. Plugins built for API 0.22 must be rebuilt for 0.34.

### Added

- Reviews, in the desktop app: a screen with the GitLab merge requests that wait for you, those you
  opened and all open ones, with filters and a preview. Open one, and the whole change is there to read in
  a worktree of its own, forks included; a repository you have no project for is cloned. Nothing in the
  change is run. See [Reviews](docs/reviews.md). In a review:
  - an agent can read the change first and say what to look at, with your own prompt if you like. See
    [Pre-review](docs/reviews.md#pre-review);
  - pick lines or a name and ask about them; the answer comes under the same lines. See
    [Asking about the change](docs/reviews.md#asking-about-the-change);
  - findings, your questions and the discussions on GitLab are one list of threads, which you can rate,
    skip, answer and resolve. See [Threads](docs/reviews.md#threads);
  - write comments to the author, by yourself or with the agent's help, send them one at a time or all
    together, and approve. Agents get no command to send or approve: you do it. See
    [Comments to the author](docs/reviews.md#comments-to-the-author);
  - when the author has pushed, update the review, read only what is new since your review, and have an
    agent check which threads are taken care of. See
    [Checking the threads](docs/reviews.md#checking-the-threads).
- `qcc settings reviews` for the agent, prompt, permission mode and clones of reviews, and `qcc review` to
  list and clean up what they take on the disk.
- Voice input that stays on your computer: download GigaAM v4 (Russian and English) or Parakeet v3 (25
  European languages) in Settings → Voice, and the words appear at the cursor while you talk. On Intel and
  AMD it takes a processor with AVX2. Codex, which sends recordings to OpenAI, is still there. See
  [Voice input](docs/timeline.md#voice-input).
- Notifications on a phone: a browser paired for remote access is told when an agent finishes, fails or
  waits for you, also with the page closed, and a tap opens the thread. It needs HTTPS. See
  [Notifications on a phone](docs/remote-access.md#notifications-on-a-phone).
- Video, sound and 3D models (`stl`, `glb`) in replies and in the file viewer. See
  [Video, sound and 3D models](docs/timeline.md#video-sound-and-3d-models).
- Interactive mockups: an agent can give you a page with sliders or variants to try, and you add the values
  you settled on to your message. Its scripts run in a frame without access to the network, the app or your
  files. See [Interactive mockups](docs/timeline.md#interactive-mockups).
- For plugins: listing changes to review (permission `reviews`), environments that fetch and clone
  repositories, live speech recognizers, and `live-output` for providers. See [Plugins](docs/plugins.md).

### Changed

- All an agent does between two replies is one folded line, from the first step on. While it works, the
  line shows the current step and says when a command or the agent has been silent for minutes. To see every
  step as it happens, turn on **Unfold steps while the agent works** in Settings → General. See
  [Steps](docs/timeline.md#steps).
- A renamed file is one file in Changes, old → new, with only the lines that changed. See
  [Renamed files](docs/side-panel.md#renamed-files).
- Faster on large data: threads open without the long outputs of finished steps, which load when you unfold
  them; archived threads no longer hold up connecting; Metrics no longer reads the whole journal; and many
  new files in a worktree are compared at once. The first start of this release counts the metrics of your
  journal once, which can take a moment.
- The window uses less of the processor while agents work.
- A device paired for remote access sees the names of the environment variables of agents and MCP servers,
  not their values.
- The documentation of the app and of agents is split into pages by topic.

### Fixed

- `qcc thread wait` no longer answers with the message before when background work has just ended and the
  agent is about to go on.
- Changes made from the command line, such as `qcc mcp` or `qcc settings`, show in open windows at once.
- A settings file the daemon cannot read is kept as `settings.json.broken` instead of being overwritten.
- Handing a conversation over to another agent fails with a reason when the conversation cannot be read.
- A GitLab or GitHub token the server refused is not sent again until something changes or you ask.
- The GitLab panel no longer shows the pipeline of an older commit as that of the merge request.
- A list of skills or commands that failed to load is asked for again.
- A project's skill opens from the Skills screen where the agent found it.
- On a phone, opening a thread no longer brings up the keyboard.
- Previews of replies in lists show plain words instead of Markdown marks, and a link to a thread has the
  same status dot as the sidebar.

## [0.15.0] - 2026-12-27

Protocol version 43, plugin API 0.22: the daemon, CLI and app of 0.14 cannot talk to those of this
release; update them together. Plugins built for API 0.20 must be rebuilt for 0.22.

### Added

- Terminals beside the chat, in the desktop app: your login shell in the thread's directory, in as many
  tabs as you need (up to 16 a thread), with search, links to the thread's files and dev servers, and
  **Add to message** for what you have selected. The shells live in the daemon, so closing the window
  ends nothing. See [Terminal](docs/terminal.md).
- Agents can use the same terminals: run a dev server, a REPL or tests that watch where you see them, with
  `qcc terminal`, which the new `qcc-terminal` skill explains to them. In a terminal you opened an agent
  has to ask first. See [Agents in the terminal](docs/terminal.md#agents-in-the-terminal).
- Two more agents:
  - **Cursor**, by Dmitrii Mitrichev ([#3](https://github.com/quantk/qcc/pull/3)). It offers the
    permission modes `ask` and `full`. Every session trusts the working directory, with its rules, hooks
    and MCP servers, and says so in the timeline; see [Permission mode](docs/permissions.md#permission-mode).
  - **DeepSeek Harness** (`dsh`). Its replies arrive whole rather than word by word; signing in and the
    other limits are in [DeepSeek Harness](docs/agents.md#deepseek-harness).
- A setup on a clean install: which agents were found and how to install the others, then projects from
  the folders you used those agents in. Later it is in Settings → Setup, and `qcc project import` does
  the same from the command line. Only folders are taken, not conversations. See
  [Bring your projects](docs/quick-start.md#bring-your-projects).
- A Vim mode for working the window from the keyboard: go through threads, tabs and the blocks and
  sentences of an answer, copy them, quote them or leave a note. It is off until you turn it on in
  Settings → Keyboard. See [Vim mode](docs/keyboard.md#vim-mode).
- **Open in browser** for an HTML file of the thread: the page opens in the browser beside the chat with
  its styles, scripts and files. See
  [A page made of the thread's files](docs/browser.md#a-page-made-of-the-threads-files).
- For plugins: a provider can name the program its agent runs and list the folders the user worked in
  (permission `agent-folders`), and a plugin can write files into its own folder (permission
  `own-files`). See [Plugins](docs/plugins.md).

### Changed

- An agent is offered for new threads when it is installed, unless you chose otherwise; agents you had
  hidden stay off. `qcc provider list` shows each agent, where its program is or how to install it. See
  [Which agents are offered](docs/agents.md#which-agents-are-offered).
- With no default agent set, or one that is off or not installed, `qcc thread spawn` and
  `qcc automation add` without `--provider` take the first installed agent.
- Archiving a thread asks first when a program runs in one of its terminals; `qcc thread archive` refuses
  without `--stop-terminals`.
- The screens of the desktop app share one scale of sizes and the same headers, cards and empty states.

### Removed

- `qcc settings provider --hidden`: use `--enabled on|off|auto`.

### Fixed

- Agents installed for one user (`~/.npm-global/bin`, `~/.bun/bin`, `~/.local/bin` and the like) are
  found when the daemon's `PATH` lacks their folder, as it often does when the desktop app starts it.
- Keyboard shortcuts work on layouts without Latin letters.
- Many open tabs no longer make the side panel wider than its place.

## [0.14.0] - 2026-12-26

Protocol version 40: the daemon, CLI and app of 0.13 cannot talk to those of this release; update
them together. The plugin API stays at 0.20, so plugins built for 0.13 keep working.

### Added

- A browser beside the chat, in the desktop app: open the agent's dev server or any site, in as many
  tabs as you need, laid out as on a desktop, a tablet or a phone. Point at an element, or take the
  page's console errors or a picture of it, and it goes to the agent with your next message. Links to
  this computer in the timeline open there. See [Browser](docs/browser.md).
- Agents can use these pages too: open, read, click, type and take screenshots with `qcc browser`,
  which the new `qcc-browser` skill explains to them. An agent works in a tab of its own and leaves
  yours where they are. Pages of this computer are free for it; for any other site the app asks you
  first. **Take over** gives you its page, **Hand back** returns it with a note of what you did. See
  [Agents in the browser](docs/browser.md#agents-in-the-browser).
- Browser profiles: each project has cookies of its own, and you can add named profiles or import
  sign-ins from Firefox, Chrome and their relatives. A profile, or the whole browser, can be closed
  to agents in Settings → Browser. See [Browser profiles](docs/browser.md#browser-profiles).
- The sidebar collapses into a narrow rail of icons with a button in its header or `Ctrl+Shift+B`.
  See [Collapsing the sidebar](docs/desktop.md#collapsing-the-sidebar).
- A section can be pinned in the side panel, from its tab's right-click menu or with
  `qcc desktop layout pin`.

### Changed

- The conversation always stays in the middle of a thread. Files, diffs, Changes, Agents, pages and
  plugins' sections open beside it, in tabs of the side panel: its "+" menu has them all, **Expand**
  gives a tab the whole view, and each thread remembers its tabs. What you had open moves there, and
  blocks you have placed yourself stay where they are. See
  [Side panel](docs/side-panel.md).
- The first tab of the side panel (ⓘ) is a summary of the thread: its state, context, work and MCP
  servers. It takes the place of "Thread info".
- The order of notes in a message is offered only with two or more notes on the thread's replies.

### Fixed

- The timeline stays at its end when its width changes.

## [0.13.0] - 2026-12-26

Protocol version 38, plugin API 0.20: the daemon, CLI and app of 0.12 cannot talk to those of this
release; update them together. Plugins built for API 0.19 must be rebuilt for 0.20.

The desktop app now runs on Electron, with a Chromium of its own, instead of the system's webview
(Tauri). On Linux, WebKitGTK held the window to 60 frames a second on some systems, for example with
the NVIDIA driver; the app now draws at the rate of your screen. The price is a larger download
(the `.deb` is about 100 MB instead of 32, the AppImage 129 MB instead of 107, the `.dmg` about
three times as large) and more memory. Pinned and read threads and the rest of what the window kept
are taken over at the first start.

Before updating:

- macOS 12 or newer is needed.
- On Ubuntu 23.10 and later the app installed by `install.sh` needs one step with `sudo`, which the
  script prints; the `.deb` needs none, and the AppImage run as a file does not start there. See
  [The sandbox on Ubuntu](docs/installation.md#the-sandbox-on-ubuntu).
- There are no builds for Intel Macs any more; 0.12.1 is the last one with them.

### Added

- Stop one thing an agent runs without stopping its turn: a command or a sub-agent, or a Claude Code
  monitor, from the timeline, the line over the composer or `qcc thread stop-task`. The agent is
  told with your next message, or at once if you choose. Claude Code and Codex support it. See
  [Stopping one task](docs/running-threads.md#stopping-one-task).
- The output of a command shows while it runs: its last line under the folded command, all of it in
  a box that scrolls inside. Codex, opencode and Claude Code report it, and Antigravity if the agent
  says. A command left running stays in the timeline until it ends. See
  [Output while a command runs](docs/running-threads.md#output-while-a-command-runs).
- Commands that Codex left running are shown as background activity. A thread does not wait for
  them: `qcc thread wait` still counts it as done.
- A project can have a color that fills its heading and threads in the sidebar: pick it in the
  project dialog, where the sidebar shows it at once, or with `qcc project color`. See
  [Projects](docs/projects-and-worktrees.md).
- A pinch on a touchpad zooms a diagram or a picture on Linux, too.
- For plugins, API 0.20 adds output of running commands, stopping of tasks and the `output-files`
  permission.

### Changed

- Replies to a selection and notes are now cards inside the message box, each with its quote and
  your text, numbered in the reply too. They follow the order of the passages, of adding them, or
  your own. The sent message shows as pairs of quote and answer. See
  [Replies and notes](docs/timeline.md#replies-and-notes).
- Scrolling is smoother in the timeline, the changes, files and the thread list, also while an
  answer is being written. Pictures appear much faster, and code that comes back into view keeps its
  colors.
- The app needs GTK 3, NSS and glibc 2.35 on Linux instead of WebKitGTK 4.1. Voice input no longer
  needs GStreamer plugins.
- Only one window of the app runs at a time: starting it again brings up the open one.
- The AppImage run as a file needs `fusermount` rather than the FUSE 2 library.
- If the window comes up blank, start the app with `--disable-gpu`; the `WEBKIT_*` variables have
  no effect any more.

### Fixed

- Ending a wait for a usage limit with `qcc thread cancel-resume` or `qcc thread reset` is final: a
  late report of the same limit no longer brings it back, so qcc does not write to the thread on its
  own.
- The timeline stays still when a chart or a diagram above the view is drawn.

### Removed

- Builds for Intel Macs, of the app, the CLI and the daemon. 0.12.1 was the last release with them;
  `install.sh` still installs it with `QCC_VERSION=v0.12.1`.

## [0.12.1] - 2026-12-24

Protocol version 36, plugin API 0.19: the daemon, CLI and app of 0.11 cannot talk to those of this
release; update them together. Plugins built for API 0.18 must be rebuilt for 0.19.

The v0.12.0 tag could not be published. This release includes its changes plus the macOS build fix.

### Added

- Running out of memory no longer takes all of qcc along: on Linux with a user systemd the daemon,
  the app and every agent session get a cgroup of their own, so the system kills one session. Its
  turn then fails with the reason, and the next message resumes the conversation. qcc sets no
  limits, but systemd's own work on these units. For plugins, API 0.19 adds `workload` to spawn
  options and `out-of-memory` to a process's exit. See
  [When memory runs out](docs/agents.md#when-memory-runs-out).
- Pictures in the timeline: image files an agent reads or names in its markdown are shown as
  thumbnails, and a click opens them, like attachments, over the window with zoom and pan. Pictures
  of web addresses stay links and are never loaded.
- Charts: a ` ```chart ` block in a reply is drawn as a line, bar, area or scatter chart, with the
  same data as a table. The new `qcc-charts` skill teaches agents the format. See
  [Charts](docs/timeline.md#charts).
- A line under a turn's last reply says what the turn edited, which commits it made and how its
  last test run ended.
- Code blocks in replies are highlighted and have a button that copies their source.
- A Mermaid diagram opens over the window with zoom and pan.
- Every session starts with a short list of what the app's timeline draws from a reply; turning the
  `desktop` plugin off stops it.

### Changed

- Files outside a thread's directory open from the timeline by their absolute path, and
  `qcc thread cat` reads them too. Relative paths still cannot leave the directory. A device with
  remote access can therefore read any file your account can.

### Fixed

- macOS desktop builds no longer collide on the names of the picture components and cache module.

- A daemon stopped right after an MCP sign-in, token refresh or logout no longer loses the change.
- Mermaid diagrams are redrawn when the theme changes.

## [0.12.0] - 2026-12-23

Not published; superseded by 0.12.1.

Protocol version 36, plugin API 0.19: the daemon, CLI and app of 0.11 cannot talk to those of this
release; update them together. Plugins built for API 0.18 must be rebuilt for 0.19.

### Added

- Running out of memory no longer takes all of qcc along: on Linux with a user systemd the daemon,
  the app and every agent session get a cgroup of their own, so the system kills one session. Its
  turn then fails with the reason, and the next message resumes the conversation. qcc sets no
  limits, but systemd's own work on these units. For plugins, API 0.19 adds `workload` to spawn
  options and `out-of-memory` to a process's exit. See
  [When memory runs out](docs/agents.md#when-memory-runs-out).
- Pictures in the timeline: image files an agent reads or names in its markdown are shown as
  thumbnails, and a click opens them, like attachments, over the window with zoom and pan. Pictures
  of web addresses stay links and are never loaded.
- Charts: a ` ```chart ` block in a reply is drawn as a line, bar, area or scatter chart, with the
  same data as a table. The new `qcc-charts` skill teaches agents the format. See
  [Charts](docs/timeline.md#charts).
- A line under a turn's last reply says what the turn edited, which commits it made and how its
  last test run ended.
- Code blocks in replies are highlighted and have a button that copies their source.
- A Mermaid diagram opens over the window with zoom and pan.
- Every session starts with a short list of what the app's timeline draws from a reply; turning the
  `desktop` plugin off stops it.

### Changed

- Files outside a thread's directory open from the timeline by their absolute path, and
  `qcc thread cat` reads them too. Relative paths still cannot leave the directory. A device with
  remote access can therefore read any file your account can.

### Fixed

- A daemon stopped right after an MCP sign-in, token refresh or logout no longer loses the change.
- Mermaid diagrams are redrawn when the theme changes.

## [0.11.1] - 2026-12-21

Protocol version 35 and plugin API 0.18, the same as 0.11.0: the daemon, the CLI, the app and the
plugins of that release work with this one. Only the app changed.

### Changed

- The activity bar over the composer lists a thread's own subthreads by their state, whether or not
  its agent waits on them; a background `qcc thread wait` no longer shows as a separate task. Once
  they all settled, completed ones go after a moment, and a failed or stopped one stays until you
  put it away or send the next message.
- A background task in the activity bar leads to the timeline entry that started it.

## [0.11.0] - 2026-12-15

Protocol version 35, plugin API 0.18: the daemon, CLI and app of 0.10.0 cannot talk to those of
this release; update them together. Plugins built for API 0.16 must be rebuilt for 0.18.

### Added

- Checkpoints: before each turn qcc saves the thread's files (environments declare checkpoints in
  plugin API 0.17; git-worktree keeps them as commits under `refs/qcc/checkpoints/`, leaving
  branches, the index and the files alone). `qcc thread fork --files`, and the app's fork dialog,
  start the fork in a new worktree with the files as they were after the reply.
- Rewind a thread to one of its turns in place: `qcc thread rewind <thread> <turn> [--files]`, or
  "Rewind here" beside a reply in the app. The agent forgets the later turns; with files, the
  turn's checkpoint is put back (plugin API 0.18 adds the environment request `restore`). The
  dialog lists the files that would be overwritten, deleted or brought back, and the threads in the
  same checkout. `--undo` (or "Undo rewind") takes it back until the next turn starts.
- Resume after a usage limit: with `qcc settings resume-after-limit on`, or `qcc thread auto-resume`
  for one thread, a thread whose turn a limit cut off waits for the reset and then goes on in its
  own session. The wait shows in the timeline and `qcc thread show`, survives a daemon restart and
  ends on a new message or `qcc thread cancel-resume`. See [Agents](docs/context-and-limits.md#resuming-after-a-limit).
- Children tell their parent when they finish: once the parent is settled, qcc sends it one
  message about the children its agent started or gave work to and that finished meanwhile. The
  setting `report-children` and `qcc thread spawn --notify`/`--no-notify` control it; in the app
  the message is a card, and a setting turns it off.
- The GitHub and GitLab plugins can watch a thread's pull or merge request (panel button, or
  `qcc github|gitlab watch`) and wake its agent on failed checks or pipelines, new reviews and
  comments, or a new conflict, also while the app is closed.
- The GitLab plugin can review a merge request in the panel: files with diffs, discussions,
  replies and comment drafts, sending files and discussions to the agent. Comments are posted only
  when you confirm them, and need a token with the `api` scope. See [GitLab](docs/gitlab.md).
- The app shows a thread's subthreads as a card in the timeline, and a bar over the composer with
  background activity.

### Changed

- `qcc thread wait` waits until a thread has finished, including background work its agent waits
  on; `--turn` waits for the turn only.

### Fixed

- git-worktree: a file edited within the same second as a checkout is no longer left out of a
  checkpoint.

## [0.10.0] - 2026-12-15

Protocol version 32, plugin API 0.16: the daemon, CLI and app of 0.9.0 cannot talk to those of
this release; update them together. Plugins built for API 0.14 must be rebuilt for 0.16.

### Added

- Voice input in a thread's composer: use the microphone button or Ctrl+Shift+Space
  (Cmd+Shift+Space on macOS) to record; Escape cancels. The transcript goes at the cursor and is
  not sent automatically. Recordings stop after three minutes. The bundled Codex voice input plugin
  uses your Codex sign-in and sends recordings to OpenAI, which may retain them. The button needs a
  ready transcription plugin and microphone support; browser access needs HTTPS or localhost, and
  Linux WebKitGTK needs GStreamer plugins. See [The desktop app](docs/timeline.md#voice-input).
- Plugin API 0.16 adds a `transcription` permission and transcriber interface. The app uses the
  first ready transcriber by plugin id. Plugin views gain grouped lists, responsive split views,
  event timelines, diffs and other layout and settings elements. See [Plugins](docs/plugins.md).

### Changed

- The Memory screen groups entries by global and project scope, with details beside the list (or
  on a separate screen on a phone). Add entries by hand, browse the journal by day with diffs,
  and choose an agent and preview the counts before importing its memory.

### Fixed

- Dialogs, menus and other popups no longer use opening and closing animations or a blurred dialog
  backdrop, to reduce flicker in WebKitGTK's GPU renderer on NVIDIA.

## [0.9.0] - 2026-12-12

Protocol version 31, plugin API 0.14, the same as 0.8.0: the daemon, the CLI, the app and the plugins
of that release work with this one. qcc now runs Antigravity.

### Added

- Antigravity (`agy`) as an agent: the bundled `provider-agy` plugin runs the local Antigravity CLI
  over ACP, with sessions, forks, models, commands and skills. See [Agents](docs/agents.md).
- Claude Code: the files a Bash command changed are shown under the command in the thread.

### Changed

- The Memory screen shows all of memory by default, and an import leads to its entries.
- The code ACP agents share (the bridge, model and version probes, the skill and command catalog)
  moved into one crate, `qcc-acp`, used by the opencode and Antigravity providers.

### Fixed

- Memory: items of an import that was undone are no longer kept out of the next import.
- The app keeps WebKit on the GPU under NVIDIA: it turns off the driver's explicit sync instead of
  the DMA-BUF renderer.

## [0.8.0] - 2026-12-08

Protocol version 31, plugin API 0.14: a daemon, the CLI and the app of 0.7.0 do not talk to those of
this release, and plugins built for API 0.12 have to be rebuilt. qcc now signs in to MCP servers
that use OAuth, and its agents share one memory.

### Added

- MCP servers that sign in with OAuth. The daemon finds the server's authorization server, registers
  a client or uses one given, signs in with the code grant and PKCE, keeps the tokens in the secrets
  store and refreshes them. Agents reach the server through a proxy of the daemon on 127.0.0.1 and
  never see its token; a session gets the server only while qcc is signed in to it.
- `qcc mcp login` and `qcc mcp logout`, with `--paste` for a browser on another machine;
  `qcc mcp list` shows whether qcc is signed in. `qcc mcp add --url` asks the server whether it
  signs in (`--oauth` / `--no-oauth` decide without asking) and takes `--client-id`,
  `--client-secret-from`, `--scopes`, `--redirect-uri` for a client whose redirect URI the provider
  fixed, and `--token-auth-method` for how the client proves itself at the token endpoint. Without
  it qcc follows the client's registration, else tries the secret in a header, then in the form,
  and remembers which one the server took.
- `qcc mcp connect` serves an HTTP MCP server over stdio through the daemon's proxy, for agents that
  take only servers they start. ACP agents without HTTP support get their HTTP servers this way
  instead of going without them.
- The app signs in to MCP servers and out of them from the MCP screen, a server's details and a
  thread's MCP panel, with a field for the address a browser on another computer ends on. Adding an
  HTTP server that asks for a token marks it to sign in; the server form has switches and fields
  for the OAuth client.
- One memory for every agent, the bundled `memory` plugin: agents save entries with
  `qcc memory save`, each session starts with an index of the entries that matter where it runs, and
  `qcc memory search`, `show`, `update`, `confirm`, `retract`, `log` and `undo` find and change the
  rest. Saving checks for secrets and duplicates. See [Memory](docs/memory.md).
- The Memory screen in the app: entries by scope with search and filters, an entry's details, edit,
  confirm, retract, restore and undo, the journal, entries that need attention, import and the
  plugin's settings.
- `qcc memory import claude-code|codex [--dry-run]` turns what Claude Code and Codex keep in their own
  memory into low-confidence entries, leaving out temporary folders, duplicates, credentials and
  what was imported or retracted before. The app shows a preview first.
- The memory plugin's `consolidators` setting: an ordered list of agent, model and effort for tidying
  memory up. It is kept and shown; nothing runs it yet.
- The app previews ` ```html ` blocks in agents' answers and HTML files as pages, at the answer's
  width or a phone's, tablet's or desktop's, and full screen. The page is drawn in a sandboxed frame
  with no scripts and no network; it grows in place while the agent writes it, and a re-read file
  keeps its scroll.
- Plugins (API 0.14): `session-context` adds text to every session that starts, `native-memory`
  turns agents' own memory off, `read-native-memory` reads it through providers that declare it,
  `project-keys` tells which repository a directory or thread belongs to, and `files.head` reads
  the start of a file of any size. Commands learn their caller and working directory. Records
  settings get provider, model and effort columns and reorderable rows; plugin UI gets tabs, forms,
  fields, clickable table rows and ghost buttons.

### Changed

- While the memory plugin is on, Claude Code's and Codex's own memory is off, so agents do not keep
  two memories that disagree. The plugin's `native-memory` setting set to `keep` leaves it on, and
  disabling the plugin brings it back.
- A plugin command's flag with no value after it means `true`: `qcc memory import codex --dry-run`.

### Fixed

- Markdown tables in the app keep words whole and wrap long code at its separators.
- Root threads in the sidebar keep a chevron column, so a parent's dot lines up with its childless
  siblings'.

## [0.7.0] - 2026-12-07

Protocol version 27, plugin API 0.12: a daemon, the CLI and the app of 0.6.0 do not talk to those of
this release, and plugins built for API 0.11 have to be rebuilt. Sessions can now name their thread,
report the model and effort they run and list their commands.

### Added

- An agent's session names its thread: Codex from its own thread name, ACP agents from
  `session/list`. A title from the agent replaces the automatic one, never a title given in qcc.
- Codex, Claude Code and ACP agents report the model and effort their session runs; a thread with no
  model of its own shows that model, and the effort as the default.
- ACP agents list their commands live, compact through the agent's own command, and report command
  exit codes, the model's context window, image support and the context after a prompt that brought
  no usage, such as `/compact`.
- opencode: effort levels from its model variants, todo lists from `todowrite`, and support for
  opencode 2.x: its model listing, sub-agents with their steps under the call that started them,
  diffs of file changes and compactions the agent made by itself.

### Changed

- The sidebar's thread tree takes one line per thread: status dot, title, repository chip, agent
  mark and time. Parents count the threads they started and fold; children stand right of their
  parent under a family line. Opening a thread unfolds its family.
- opencode runs in Ask and Full only, through permission rules merged into the user's own
  `OPENCODE_CONFIG_CONTENT`; every opencode process gets a random server password. Thought tokens
  count as output, and the spending of a session of opencode before 2.0 is read in whole.
- A thread, a default or an automation that keeps a permission mode its agent no longer offers
  starts in the nearest stricter mode; with none stricter, the start stops instead of loosening it.

### Fixed

- The composer keeps its context ring whenever any source knows the window, such as during a resumed
  Claude Code session's long first turn, and shows the same numbers as the panel.
- Status dots in the sidebar are round at every zoom.

### Removed

- The reviewers plugin. The daemon deletes the copy an older daemon installed, so it does not load
  as a third-party plugin.

## [0.6.0] - 2026-12-07

Protocol version 26, plugin API 0.11: a daemon, the CLI and the app of 0.5.0 do not talk to those of
this release, and plugins built for API 0.10 have to be rebuilt. An agent's skill now carries an
`origin`, `installed` or `built-in`.

### Added

- Files and pictures can be attached to a new thread's first message: the composer's paperclip,
  paste and drop.
- A thread's right panel has tabs: Context window with a breakdown and the history of requests,
  Activity with the current turn, Thread info with whole paths, and the thread's MCP servers.
- A thread id in the text of the timeline, inline code included, is drawn as a chip with the
  thread's status and title and leads to the thread.
- Runs of the agent's finished steps in the timeline fold into one line that counts them.
- The thread list has search, All/Running/Needs attention filters, pinned threads and groups,
  two-line titles, an activity line and folded usage limits.
- `skill.read` for plugins: a skill's text and the files of its folder.

### Changed

- The app's design is reworked: one scale of sizes and spacing, AA contrast for secondary text,
  status badges, and dialogs that open as sheets on narrow screens.
- The New thread dialog is denser: agent cards in a row, a large message field with project,
  folder and worktree chips, model, effort and permission chips under it; advanced settings fold
  away and are remembered per project. The New project dialog shows folder rows with Git marks and
  recent folders.
- Skills live on their own screen only, with no tab in the settings: one kind of folding group for
  qcc and each agent, search, and an inspector of a skill's text, source, files and details. An
  agent's own skills come first, in the agent's order, and the built-in ones under a heading of
  their own.
- The MCP servers screen is an integrations manager: state counters that filter, search, compact
  rows with a switch and a menu, and a details sheet.
- Metrics has a value axis on the chart and a ranking of projects, agents and models with share
  bars.
- The timeline uses one type scale: step lines at 13px, paths, commands and tool input in a smaller
  monospace.
- A thread is shown as Done in green only until it is opened.
- Agents are told to name threads by their whole id.

### Fixed

- On a phone: bottom tabs that stay under the list and every screen, the system's back gesture
  leaves a thread, select lists and popups stay on the screen, dialogs focus themselves rather than
  a field and scroll when taller than the screen, and Settings, agent cards and titles fit the
  width.

## [0.5.0] - 2026-12-06

Protocol version 24, plugin API 0.10: a daemon, the CLI and the app of 0.4.0 do not talk to those of
this release, and plugins built for API 0.9 have to be rebuilt. Interactions now carry a list of
questions answered together instead of a single question.

### Added

- Remote access: `qccd` serves the app to a browser over HTTP and its API over a WebSocket, to
  devices paired with a token. `qcc remote enable|disable|pair|devices|revoke`, pairing by a QR
  code, and a Remote access section in the app's settings. Works behind a reverse proxy: `--host`
  names, `--trusted-proxy`, and `--url` for the public address pairing links lead to. See
  [Remote access](docs/remote-access.md).
- The app in a browser and on a phone: one column on narrow screens, touch-friendly rows, a PWA
  manifest; features that need the native app are left out.
- Questions asked together are answered together in one card, with a tab per question, option
  descriptions and previews, multi-select and own words. Claude Code's `AskUserQuestion` and
  Codex's `request_user_input` come as one such interaction; the CLI answers with `--answer` once
  per question.
- The GitHub plugin shows the pull requests of a thread's branch beside the thread.
- The app shows its version in the settings and a button when a newer release is out.
- Nix packages in the flake (`qcc`, `desktop`, `default`); `install.sh` points NixOS to the flake.
- The bundled `qcc-plugins` skill tells agents how to write, build and install a qcc plugin.
- The MIT license text.

### Changed

- Zoom, timeline text size and panel widths are kept for each device apart: the desktop app and
  every paired remote device.
- qcc's skills are switched on and off in the settings, not in a thread's side panel.

### Fixed

- A plugin that claims the id of a bundled plugin from another directory is refused instead of
  getting the bundled plugin's permissions.

## [0.4.0] - 2026-12-05

Protocol version 19: a daemon, the CLI and the app of 0.3.0 do not talk to those of this release.
The plugin API stays at 0.9, but `input-tokens` of `token-usage` no longer includes cached input:
a bridge whose agent counts the cache within the input takes it out.

### Added

- `qcc desktop`: see and change the app's settings and block layout from the command line
  (`qcc desktop layout list|move|hide|show|reset`, `qcc desktop set|unset|show|reset`).
- The bundled `desktop` plugin gives agents the `qcc-desktop` skill, so they can rearrange the app
  when asked.

### Changed

- The app's settings (block layout, panel widths, interface scale and timeline text size, the
  editor, showing example plugins and ignored files, what Enter does while an agent works, the
  Agents view) are kept by the daemon in `<data>/desktop.json` instead of the window; every open
  window follows a change at once. Settings kept by the window before are moved over once.
- Token usage counts cached input apart from input for every agent; Codex's reports have the cache
  taken out of input, and the usage already recorded from Codex is migrated the same way.

## [0.3.0] - 2026-12-05

Protocol version 18, plugin API 0.9: a daemon, the CLI and the app of 0.2.0 do not talk to those of
this release, and plugins built for API 0.7 have to be rebuilt.

### Added

- A website with the documentation and search: [qcc.quantick.dev](https://qcc.quantick.dev), with
  new introduction, installation, quick start and concepts pages and a CLI reference generated from
  the CLI's definitions.
- A file read in the timeline opens in the viewer at the lines that were read: reads carry their
  line range. Codex's reads of one file show as reads.
- Open a file in the system's default app from Changes, the file tree and the viewer.
- A project's archived threads are shown on their own in the sidebar, remembered per group.
- Plugin views name their icon, which the side panel draws instead of the puzzle piece.

### Changed

- The side panel's tabs are icons with the name in a tooltip.
- Changes is only a thread tab, no longer in the side panel.
- The composer's bar stays on one line, shedding words and then whole chips as it narrows.
- The new thread dialog keeps the model, effort and permissions per agent and draws effort and
  permission mode like the composer's chips.
- The link to the parent thread is an icon button with the parent's name in its tooltip.
- A group's archived-threads toggle sits left of its other actions.

### Removed

- The Overview and Live screens: the sidebar already shows who waits, works or is done.

## [0.2.0] - 2026-12-04

Protocol version 17, plugin API 0.7: a daemon, the CLI and the app of 0.1.0 do not talk to those of
this release, and plugins built for API 0.3 have to be rebuilt.

### Added

- Secrets: tokens and passwords kept by the daemon in the system keyring or a file store, per
  project or global. `qcc secret set`, `list`, `rm`, `exec` (runs a command with secrets in its
  environment and redacts their values from the output) and `ask`, with which an agent asks the
  user for a missing secret; values are redacted from timelines. The app manages them in the
  settings and on a project's Secrets tab, and shows an agent's request as a hidden field. The
  `qcc-secrets` skill tells agents how to use them.
- A GitLab plugin: the merge requests of a thread's branch in a panel beside it, with instances set
  up as rows of a URL and a token.
- Sub-agents in the timeline: the steps of a sub-agent of Claude Code, Codex or opencode go under
  the call that runs it, which the app shows as a card that unfolds into its log, with the
  sub-agent's report and what it spent.
- What an agent waits on in the background (commands, monitors, sub-agents, wakeups, scheduled
  prompts, Codex sleeping within a turn), pinned over the composer with countdowns and marked
  wherever the thread is listed.
- The agent's task list (Claude Code's TodoWrite and task tools, Codex plans, ACP plans) over the
  composer, its count on cards and rows, and its items in the timeline. Claude Code's task tools
  are used only when the `todo-tools` setting is on; Claude 5 models go without them by default.
- Notes on the agent's replies, left where they belong in the text and sent with the next message.
- Changes: the unchanged lines hidden between hunks expand, and find searches a thread's changes,
  folded lines included.
- The files tree shows ignored files, dimmed, behind a toggle (`thread.list_dir` lists them on
  request).
- Plugin settings of the `secret` and `records` kinds, and a settings UI node; a plugin's settings
  open from its view.
- A timeline text size apart from the interface scale.
- `install.sh` installs the desktop app too: on Linux x86_64 the AppImage unpacked to
  `~/.local/lib/qcc-desktop` with a menu entry, on macOS `qcc.app` in `/Applications` (or
  `~/Applications`) with the quarantine flag cleared. `QCC_NO_DESKTOP=1` or `--no-desktop` skips
  it. Desktop bundles get a `.sha256` in the release, which the installer checks.

### Changed

- The composer bar carries the agent and model selector, the permission mode and a context ring
  instead of the header; effort and permission chips show how strong the setting is; queue or
  steer is picked from a split send button, also before a turn starts; work shows as a pulsing dot.
- Switching a thread's agent asks for confirmation; other agents' models are asked for only when
  needed; the search text is offered as a model id only when no listed model matches.
- Plugin thread commands are in the thread's context menu (several of one plugin share a submenu)
  instead of a More menu and an Archive button in the header.
- Settings are on tabs, with folded plugin cards and grouped general settings.

### Fixed

- The project dialog scrolls instead of growing past the window.
- Styled scrollbars, so the sidebar's no longer shows through menus.
- The plugin host keeps thread changes from plugins without the `thread-events` permission.
- The desktop app builds on macOS again: two of its files differed only in case.

## [0.1.0] - 2026-11-28

The first release. Protocol version 12, plugin API 0.3.

### Added

- `qccd`, a daemon that runs agent sessions as threads, keeps their timelines in a SQLite journal
  and keeps working when no client is connected; `qcc`, its CLI, with `--json` on every command.
- Providers for Claude Code (`claude -p`), Codex (`codex app-server`) and opencode (`opencode acp`),
  turned into one timeline: messages, reasoning, plans, commands with output, edits with diffs, tool
  and MCP calls, permission prompts and questions.
- Per-thread model, effort and permission mode (including read-only), switching them or the agent
  itself between turns; queueing a message or steering it into the running turn; compaction, a new
  conversation in the same thread, and forking a thread from any turn.
- Git worktree environments: a thread on its own branch, its changes by part (uncommitted work,
  commits), comments on lines of the diff for the agent, delivering the work back to the checkout,
  and archiving.
- Orchestration: agents start, wait for and read other agents through the CLI; children inherit the
  parent's project, model and permission mode and never run looser than the parent.
- Projects that group threads, with icons; automations that send an agent a prompt on a schedule.
- MCP servers, skills and per-agent settings kept in the daemon and added to every agent's own,
  switchable per thread.
- Context window usage and its breakdown, token and tool metrics, and the usage limits of the Claude
  and Codex subscriptions.
- A desktop app (Tauri) over the same daemon: an overview of who needs you, a Live wall of running
  agents, the timeline with answers to prompts, Changes with review comments, Metrics, settings,
  attachments and pasted images, and desktop notifications.
- WebAssembly plugins (`wasm32-wasip2`) with explicit permissions, a declarative UI and sandboxed web
  views; the built-in providers, worktrees, orchestration, reviewers and notifications are plugins
  themselves.
- Reviewers: a plugin whose agents review a thread's changes on their own and leave findings on it.
- Files in the desktop app: a thread's directory as a tree in the side panel, a read-only file
  viewer with highlighting, markdown and pictures, and paths in the timeline (links, inline code,
  the file a step works on) that open the file at its line. Files and the diff of one file open in
  tabs of the thread, which each thread remembers across restarts; `Open in editor` on a file.
- Code navigation in the file viewer and in diffs, read with tree-sitter (Rust, TypeScript and TSX,
  JavaScript and JSX, Go, Python, Java, Kotlin): a click on a word marks where else it stands in the
  file (`F3`/`Enter` go between them); `Shift+F12` lists its usages in all the thread's files in a
  tab; `Ctrl+click` or `F12` goes to a definition in the file or the thread's other files; an
  outline of the file's symbols. Back and forward remember a thread's tabs and the spot in a file.
- Completion in the composer: skills and the agent's slash commands after `/` (the project's own
  skills included), files and folders of the thread's directory after `@`, matched fuzzily.
- Agents' slash commands: Claude Code's and opencode's commands are listed
  (`qcc provider commands`) and a message starting with `/name` reaches the agent the way it runs
  one; a skill written `/name` goes to Codex as its own skill mention.
- CLI commands over a thread's files, the same the app uses: `qcc thread paths` (fuzzy search),
  `qcc thread ls`, `qcc thread cat` and `qcc thread search` (where a word is used, as ripgrep
  does it).
- The agent's logo in a thread's sidebar row (providers declare it as an SVG mark), next to the
  thread's project and its status.
- Release builds for Linux (x86_64, aarch64) and macOS: `install.sh`, which installs `qcc` and
  `qccd` with one command (`curl -LsSf https://raw.githubusercontent.com/quantk/qcc/main/install.sh | sh`),
  the shell installers of each, and desktop bundles (`.deb`, AppImage, `.dmg`) with both inside.

### Changed

- The right panel of a thread has five tabs: Context takes in Usage, Thread takes in Details and
  the thread's MCP servers and skills (which move there from the thread's own tabs), and Activity
  leaves out what Changes shows.
- Since the candidates, the protocol went from 8 to 12 and the plugin API from 0.1 to 0.3: providers
  can declare an `icon` and `list-commands`, `list-skills` takes a working directory, and file
  access has `working-dir` and `home` roots (`home-files` in `plugin.toml`). Plugins built for 0.1
  have to be rebuilt.

### Fixed

- Long diff lines stay inside the file's box in Changes, dialog content inside its popup, and the
  duration, copy and menu buttons of a reply line up on one row.
- The macOS builds run on `macos-26` runners: GitHub retired `macos-14`, which cancelled every macOS
  job of 0.1.0-rc.1.
