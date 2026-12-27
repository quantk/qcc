# Writing a plugin

A plugin is a `wasm32-wasip2` component plus a `plugin.toml`. See `plugins/provider-echo`: it is a
complete example on the SDK, and `crates/qcc-plugin-testkit/tests/echo.rs` shows how to run a bridge
through the real host and compare its timeline with the golden one (`QCC_UPDATE_GOLDEN=1` rewrites
the golden files).

A plugin written outside this repository takes the SDK, which is not on crates.io, from git at the
tag of the qcc release it is for (the version `qcc daemon status` shows), so that it speaks the
plugin API of that daemon:
`qcc-plugin-sdk = { git = "https://github.com/quantk/qcc", tag = "vX.Y.Z", features = ["ui"] }`.
It is built with `cargo build --release --target wasm32-wasip2`; installing it is described in
[Installing and permissions](#installing-and-permissions). The bundled `qcc-plugins` skill walks
agents through all of this.

Each plugin instance is a single-threaded actor with an event queue, and the host limits it: the
memory of all instances of one plugin is up to 256 MiB, one `handle` call takes up to 10 s, and
pending calls (`deferred`) and timers are limited to 1024. If a plugin cannot keep up with a
process's output, the process waits while more than 8 MiB is queued. The executable is looked up
in the daemon's `PATH`, not in a `PATH` passed by the plugin. A process that does a thread's work and
starts programs of its own (an agent's session, a setup script) is spawned with `workload` set to the
thread's id: the host then keeps it [apart from the rest](agents.md#when-memory-runs-out), and its
exit says `out_of_memory` when that is what killed it. The `kv` store allows values up to
1 MiB, up to 64 MiB and 10,000 keys in total.

The contract is `wit/plugin.wit`; how the pieces fit together is in
[Development](development.md#architecture).

## Plugin UI

A plugin can add its own screen and thread tab to the app, and draw timeline items of its own
kind. It does not send markup or code; it answers with a tree of nodes from a fixed set (`stack`,
`row`, `heading`, `text`, `markdown`, `code`, `badge`, `keyValues`, `table`, `button`, `input`,
`select`, `switch`, `tabs`, `form`, `field`, `link`, `settings`, `divider`, `group`, `list`,
`item`, `split`, `column`, `timeline`, `event`, `details`, `diff`, `card`, `section`, `spacer`,
`status`, `time`). The app draws the nodes it knows and skips the rest. A `link` opens a place of the app: a thread, or with `path` (and `line`) that file of the
thread's changes; a plugin names the place and cannot point anywhere else. A `settings` button
(`ui::settings(label)`) opens the Plugins tab of the "Settings" screen with the plugin's own card unfolded, for a problem the user
fixes there; it opens no other plugin's. A `select`
sends its action with the value picked, a `switch` with `true` or `false`, and an `input` given a
value starts with it and keeps what was submitted: enough for a small settings form.

For a screen with more to it:

- `ui::tabs([(id, label)…], current, action)` draws a tab bar and sends its action with the tab
  picked; the plugin draws the tab's content after it.
- `ui::form(id, submit, action, fields)` gathers its `ui::field(name, label, value)` (one line,
  `.multiline()`, or `ui::choice_field` with options) and sends one action whose value is a JSON
  object of name → text. A form with another `id` starts from the values given, so an edit form
  per entry does not keep what was typed into the last one.
- A table with `.on_row(action, values)` is clickable: a click on row *n* sends the action with
  `values[n]`, and `.selected(value)` marks the row shown.
- A button can be `.ghost()`, for secondary actions beside a primary one.
- `ui::group(title, nodes)` is a part of the screen the user folds, with `.icon()`, `.count()`
  and `.collapsed()` to start folded. Inside, `ui::list(items)` draws rows of
  `ui::item(title)`: each with `.description()`, `.meta([badges…])`, `.trailing(text)` or
  `.at(ms)` (a day, in the user's time zone), `.icon()` or `.agent(provider)` (that agent's mark),
  `.dimmed()` for something no longer in force, and `.on_click(action, value)` to open it; the
  list's `.selected(value)` marks the item shown.
- `ui::split(master, detail, close)` puts a list and the detail of what is picked side by side;
  `detail` is `None` while nothing is. On a phone, or in a panel too thin for both, an open
  detail takes the whole view, with a back arrow; on a wide screen it has a close button. Both
  send `close`. `.label()` names what the detail shows.
- A view is a column of reading width. A screen with a list beside its detail marks its root
  `.wide()` to take the room of both, and should do so in every state, so that it does not
  change width as the user moves between its tabs; there, `ui::column(nodes)` keeps the content
  of a page without a detail at reading width on the left, lined up with the list of a split
  (which keeps that width too while nothing is open). A `heading` with `.description()` is a
  screen's title with a line under it, and a button with `.compact()` shows only its icon on a
  narrow screen.
- `ui::timeline(events)` draws `ui::event(label, nodes)`s in the order given under a heading for
  each day of their `.at(ms)`: an `.icon()`, the label coloured by `.tone()`, `.meta()` badges,
  the time, the nodes, `.details([…])` folded under "Details" (ids and such) and `.actions([…])`
  at the right; `.dimmed()` for one taken back.
- `ui::diff(before, after)` shows how a text changed, `ui::details(summary, nodes)` folds nodes
  away, `ui::card(nodes)` boxes them and `ui::section(title, nodes)` puts them under a small
  title. In a row, `ui::spacer()` pushes what follows to the right; `ui::status(text)` is a state
  with a dot of its tone, and `ui::time(ms)` a day ("today", "Dec 11") after its `.label()`.
- `.icon(name)` puts one of the [icons below](#view-icons) before a `text`, `badge`, `button`,
  `item`, `group` or `event`. A `link` to a thread with `.chip()` is drawn as the app's thread
  chip, with the thread's status and title. An `input` with `.search()` is a search field, sent
  with Enter and cleared with a button that sends an empty value. A `switch` with
  `.description()` is a settings row: the label and the description, the switch at the right. A
  `divider` may carry a `.label()`.

The `memory` plugin's screen (`plugins/memory/src/view.rs`) uses most of these.

```rust
use qcc_plugin_sdk::{prelude::*, ui};   // feature "ui"

impl Ui for Notes {
    fn views(&self) -> Vec<UiViewInfo> {
        vec![UiViewInfo {
            id: "notes".into(),
            title: "Notes".into(),
            placement: UiPlacement::ThreadTab,   // or ThreadPanel: both in the panel beside a thread; App: a separate screen
            scope: UiScope::AllThreads,          // or OwnThreads: only threads of its own providers
            web: None,
            icon: Some("notebook-pen".into()),   // see "View icons" below
        }]
    }

    fn render(&mut self, request: UiRender) -> Result<String, String> {
        Ok(ui::stack([ui::heading("Notes"), ui::button("Add", "add").primary()]).to_json())
    }

    // A button press or an input field submission; the answer replaces the view.
    fn action(&mut self, action: UiAction) -> Result<String, String> { /* … */ }
}
```

When nodes are not enough (a canvas, a chart, a complex form), a view can be a page of a web
bundle: `web = "web"` in the manifest, `web: Some("index.html".into())` in the contribution. The
page opens in a sandboxed frame under the plugin's own origin (`qcc-plugin://<id>`), with no access
to the app and its IPC, to other plugins, or to the network. The only way out is a `postMessage`
bridge that delivers an action to the same plugin's `Ui::action` and returns its answer (example:
`plugins/provider-echo/web`).

A timeline item of its own kind (`ItemShape::Extension`, the kind is always `<plugin-id>/<name>`)
is drawn through `item_kinds` and `render_item`; a plugin cannot take over other plugins' kinds. A
working example is the "Echo" tab and the `/card` command in `plugins/provider-echo`. In the app,
plugin contributions are registered in the same registry as the built-in modules
(`apps/desktop/src/modules/plugin-ui`).

### View icons

Beside a view's title (in the "+" menu of the thread's side panel and on its tab), or in place of it
(a view the user has pinned there, a screen in the sidebar), the app draws the view's `icon`; nodes name their `.icon()` the same way: the kebab-case name
of a [lucide](https://lucide.dev/icons/) icon. The app bundles only a set of them, so the name
has to be one of: `activity`, `archive`, `bell`, `book-open`, `bot`, `bug`, `chart-line`, `check`,
`circle-alert`, `circle-check`, `clipboard-list`, `cloud`, `code`, `database`, `download`,
`file-text`, `flask-conical`, `folder`, `git-branch`, `git-commit-horizontal`, `git-merge`,
`git-pull-request`, `globe`, `history`, `key-round`, `layout-dashboard`, `list-checks`,
`message-square`, `message-square-code`, `notebook-pen`, `package`, `palette`, `pencil`, `plus`,
`puzzle`, `rocket`, `rotate-ccw`, `search`, `server`, `settings`, `shield`, `sparkles`, `terminal`,
`trash-2`, `undo-2`, `upload`, `users`, `workflow`, `wrench`, `x`. A name outside the set, or no
icon, gives the puzzle icon for a view and no icon for a node; a name that is not kebab-case is
dropped by the daemon. The built-in plugins use `git-pull-request` (GitHub, GitLab).

## Commands, skills and threads

`Commands` adds commands for the CLI (`qcc <plugin-id> <command>`) and the app's palette. A command
has a title, a description, an "acts on a thread" flag and text parameters. One parameter may be
`positional`: the CLI's words without a `--name` go to it, separated by spaces (`qcc notes
add buy milk`). A result may carry `data`, JSON for programs, which `qcc … --json` prints instead
of the message. A `CommandCall` says who ran it: `caller` is the thread whose agent did (the CLI's
`QCC_THREAD_ID`, if such a thread exists) and `cwd` the directory the CLI ran in. The daemon itself checks
that the thread exists and that required parameters are given. `Plugin::skills` offers instructions
to agents (the `skills` permission: their text can reach every session); a skill with `on_request`
is given only to threads that asked for it (`SpawnOptions::skills_enabled`). The `threads` import
(the `threads` permission) creates, reads and directs threads as a client of the daemon, and
`threads::watch` sends the `on_thread_settled` event when a thread finishes. An example of all of
this is `plugins/orchestration` (see [Orchestration](orchestration.md)).

`plugins/secrets` is the smallest example of a skill: it has only the `skills` permission and
offers `qcc-secrets`, which teaches agents the [`qcc secret`](secrets.md) commands. A plugin
that needs a value itself asks for it with the `secrets` import, below. `plugins/desktop` is built the
same way: its `qcc-desktop` skill teaches agents to rearrange the app with
[`qcc desktop`](desktop.md#settings-kept-by-the-daemon). It also offers `qcc-charts`, which tells
them what the app draws from a reply: [charts](desktop.md#charts), Mermaid diagrams, HTML pages and
pictures, `qcc-browser`, about [the pages beside the thread](desktop.md#agents-in-the-browser), and
`qcc-terminal`, about [its terminals](desktop.md#agents-in-the-terminal).
With the `session-context` permission it also starts every session with a
[short list](desktop.md#what-agents-are-told) of what the timeline draws.
`plugins/plugin-dev` offers `qcc-plugins`, a condensed version of this guide for agents: how to
write, build, install, reload and check a third-party plugin, with the SDK taken from this
repository at the tag of the running release. It is there so that an agent asked for "a plugin for
qcc" writes one, rather than a plugin of its own agent.

A few more imports serve plugins that work alongside the user's threads, such as one that looks
at a thread's changes when its agent is done and comments on them:

- **Turn events** (permission `turn-events`): `Plugin::on_turn_ended` hears of every turn that ends,
  in every thread, with the thread as it is then and how the turn ended. Unlike `threads::watch`,
  nothing needs to be subscribed again, and a thread that is already idle does not fire.
- **Diffs** (`threads`): `threads::diff` asks for one patch of what a thread changed, as `qcc thread
  diff` shows it; the environment that knows may take a while, so the answer comes later to
  `Plugin::on_thread_diff` with the id `diff` returned. `threads::changes` does the same for the
  list of changed files with their line counts, branch and base (`qcc thread changes`), answered
  to `Plugin::on_thread_changes`.
- **Skills of a thread** (`threads`): `threads::set_skill` turns one of the plugin's own skills on or
  off in a thread, the way the user can. **Agents** (`threads`): `threads::providers` lists them,
  and `threads::models(provider, refresh)` asks which models one offers, as `qcc provider models`
  shows them (from the daemon's cache unless `refresh`; asking the agent may take a while). The
  answer comes later to `Plugin::on_provider_models` with the id `models` returned; an empty list
  means the agent does not say.
- **Redrawing a view** (no permission: a plugin redraws only its own views): `views::refresh(view,
  thread)` tells the app that a view shows something else now, for one thread's copy of a thread
  view or for every copy without a thread. The daemon sends watching clients `ui.changed`, and the
  app asks for the view again. Use it when something the view shows arrives after it was drawn.
- **Comments** (permission `comments`): `comments::add` leaves a comment on a line of a thread's
  changes, and `comments::list` reads them; `comments::resolve` resolves or reopens comments the
  plugin left (others' are refused), and `comments::send` (with `threads` too) hands comments to
  the agent with a message, the way the user's "Send to agent" does. A comment's `sent-at` says
  when it last went to the agent, whoever sent it. `Plugin::on_comments_changed` hears of every
  change to a thread's comments. The daemon records the plugin as the comment's author
  (with the name, severity, thread and stale mark the plugin gives); the app shows it, and
  the note that hands comments to an agent says whose each one is.
- **Files** (permission `files`): `files::read` and `files::list` read text files in a thread's
  working directory (`Root::Thread`, or `Root::WorkingDir(path)` for a request about a working
  directory rather than a thread, such as `list-skills`; a folder no thread works in is refused) or
  in the plugin's own folder `<data>/plugin-data/<id>` (`Root::Own`); paths are relative and cannot
  leave the root, through `..` or a link. Files are read up to 1 MiB. `Root::Home` reads the
  user's home folder, but only inside the folders the manifest names in
  `home-files = [".config/opencode", …]` (relative to the home; a link inside may lead elsewhere in
  the home, not out of it). The app and `qcc plugin list` show those folders among the plugin's
  permissions. `files::head` reads only the start of a file, however large (up to `max-bytes`,
  1 MiB at most, never cutting a character): the first lines of an agent's session log, say.
  `files::entries` lists a folder with whether each entry is a folder and when it was last
  written, and `files::keys` gives the names in a table of a JSON or TOML file without their
  values, from files of up to 16 MiB: what a plugin needs from a file that also holds tokens.
- **Writing its own files** (permission `own-files`): `own_files::write(path, content)` creates or
  replaces a file in the plugin's own folder, atomically and up to 1 MiB, and returns its absolute
  path. For what a program the plugin runs reads from disk, such as a settings overlay.
- **Commands' output files** (permission `output-files = ["claude-{uid}/*/*/tasks/*.output"]`): for
  an agent that writes what its commands print to files in the system's temporary folder.
  `output_files::read(path, offset, max-bytes)` gives what was added since `offset`, in whole
  characters, and where to go on from. A pattern is a path below the temporary folder (`TMPDIR` of
  the daemon, or `/tmp`): `{uid}` is the user's id, `*` any part of one name, and its first name
  cannot begin with `*`. The host refuses any other path, a link anywhere on the way, a file with
  more than one name, and whatever is not the user's own.
- **An agent's skills and commands** (provider capabilities `list-skills`, `list-commands`):
  `Provider::skills` and `Provider::commands` answer what the agent finds by itself, in a thread's
  working directory when `cwd` is given. A skill's `origin` says whether the user has it (`installed`:
  their own, their project's, an agent plugin's, an administrator's, their account's; also when the
  agent does not tell) or the agent comes with it (`built-in`); the app lists the two apart. Commands are the ones the agent runs when a message sent
  through qcc starts with `/name`; leave out those that only work in the agent's own terminal UI or
  that qcc does itself (choosing the model, starting over). A message that starts with a command
  must reach the agent the way it runs one: `qcc_plugin_sdk::slash_command` recognises it, and
  `with_notes` puts qcc's notes after such a message instead of before it. A session that tells
  its commands itself reports them with the delta `session-commands` (the whole list each time);
  while it runs, qcc answers with them for its thread instead of calling `commands`.
- **What a session is** (deltas, no capability): `session-title` is the agent's name for its
  conversation, which names the thread unless the thread was named in qcc; `session-model` is the
  model and effort the session actually runs (the agent's defaults when the thread chose none, or
  what it switched to), each report replacing the one before.

- **The agent's program** (`ProviderInfo::program`): the name of the program the agent runs, as
  the `process` permission names it, with a command that installs it and a page that says more.
  qcc looks for the program to tell an installed agent from one that is not: an agent the user
  chose nothing about is offered exactly when its program is found (see
  [Agents](agents.md#which-agents-are-offered)). `None` for an agent that runs no program, which
  is always there.
- **The user's folders** (provider capability `list-folders`, permission `agent-folders`):
  `Provider::folders` answers with the folders the user worked in with the agent, each with its
  path and, where the agent tells, a name, when it was last used and how many sessions it had. qcc
  offers them as [projects](quick-start.md#bring-your-projects). Read no more than that: take the
  names with `files::keys`, the first lines with `files::head`, and leave the conversations
  alone. A folder that cannot be told is left out, and an agent that keeps none answers an empty
  list. The daemon drops what is not a folder to work in, folds git worktrees into their
  repository and merges what several agents tell. `qcc_plugin_sdk::home` has the reading behind a
  trait, `Home`, which `qcc_plugin_testkit::DirHome` implements over a folder of made-up files.

## Secrets and HTTP

A plugin that talks to a service on the user's behalf needs the user's token and the network. Both
are imports with permissions that name exactly what the plugin may reach; `plugins/github` and
`plugins/gitlab` use them (see [GitHub](github.md), [GitLab](gitlab.md)); what they share, in
`crates/qcc-forge`, is an ordinary library on the same SDK.

- **Secrets** (permission `secrets = ["GITLAB_TOKEN", "SENTRY_*"]`): `secrets::get(name, thread)`
  gives the value of one of the user's [secrets](secrets.md), or none when there is no such secret.
  An entry is a name or a prefix ending in `*`; a bare `*` allows nothing. The host refuses a name
  the permission does not cover before it asks the daemon. With a thread, the thread's project's
  secret comes first and the global one second, as for `qcc secret exec` in that thread; without
  one, only global secrets. The daemon answers from the values it keeps in memory to redact
  timelines, so the call does not wait on the keyring; right after a start, before those are read,
  it fails and is worth trying again. The daemon logs which plugin read which name and scope, never
  the value. Values a plugin puts in a timeline are redacted like any other, but a plugin should
  not put them there, nor in its views or logs.
- **HTTP** (permission `http = ["https://api.example.com", "https://*.example.com", "https://*"]`):
  `http::send(request)` sends a request (method, URL, headers, body, timeout up to 120 s, 30 s by
  default) and returns an id at once; the answer comes later to `Plugin::on_http_response` with
  that id: the status, headers (names in lowercase) and body, or an error when no answer came. Any
  status is an answer, 4xx and 5xx included. An entry of the permission is an origin: a scheme, a
  host or `*.` and a domain for its subdomains, or `*` for any host, and an optional `:port` (any
  port without one). The URL's origin is checked before anything is sent; redirects are not
  followed, so a 3xx is the answer and the plugin decides whether its `location` is allowed. A
  body over 4 MiB fails the request, and a plugin has at most 16 requests in flight. Requests go
  from the daemon, over TLS checked against the system's certificates, and honour the usual proxy
  variables; the daemon logs the method and URL, never header values.

Both appear among the plugin's permissions in `qcc plugin list` and in the app. For a plugin whose
user names the server (a self-hosted GitLab), `https://*` is the honest permission: the plugin
checks that a request goes to a server the user named, the host only that it is https.

## Following every thread and notifying the user

`threads::watch` follows one thread a plugin is interested in, and `turn-events` tells only of turns
that end. A plugin with the `thread-events` permission hears of every change of every thread
instead, waiting for the user and a session that fails without a turn included, through
`Plugin::on_thread_changed`, without asking: from the moment it starts, for every thread (hidden ones included), whenever a thread moves to another
state (`working`, `waiting`, `idle`, `failed`, `archived`), a turn ends, or a waiting agent asks
something new. What happened before the plugin started is not replayed. A `ThreadChange` carries:

- `thread`: the thread as it is now, with `last_turn` saying how its latest turn ended;
- `previous`: its state when the plugin last heard of it (absent for a new thread);
- `turn_ended`: a turn ended since then. A short turn can begin and end between two reports, and
  a thread can go idle without a turn (a session released), so the states alone do not tell;
- `last_message`: the start of what the agent said last, for a thread that is not working;
- `request`: what a waiting agent asks (the title of the approval or the question; for several
  questions asked together, the first and how many more).

The permission is separate from `threads` on purpose: it lets a plugin read what every agent does
and says, but not start or drive threads.

A plugin with the `notifications` permission can tell the user something on their desktop with
`notifications::show`: a title, a body, the thread it is about and whether it is worth showing while
the user looks at that thread. The daemon passes it to every connected client that watches threads
(the `notification.show` protocol notification); the desktop app shows it as a system notification
and opens the thread when the user clicks it, where the desktop reports clicks. With no app connected
the notification is dropped. Titles over 200 characters and bodies over 1,000 are cut.

Both are what the bundled `notify` plugin (`plugins/notify`) is built on. It notifies when an agent
finishes its turn, fails or waits for an answer; its settings, in the app's plugin card or with
`qcc plugin set notify …`:

| setting | default | what it does |
| --- | --- | --- |
| `on-finished` | `true` | a turn ended as it should |
| `on-failed` | `true` | a turn failed, or the agent's session could not start or died |
| `on-waiting` | `true` | the agent waits for an approval or an answer |
| `children` | `when-waiting` | threads another agent started: `never`, `when-waiting` (their agent cannot answer for the user) or `always` |
| `quiet-when-shown` | `true` | nothing about the thread open in the app while its window has focus |

A turn the user interrupted is not told. The notification's title is the thread's title, its body
the state and the start of the agent's last message or of what it asks. Turning the plugin off (`qcc
plugin disable notify`) stops the notifications.

## Adding to sessions and standing in for the agents' memory

Three capabilities let a plugin keep something for every agent, the way the bundled `memory`
plugin keeps [memory](memory.md):

- **Session context** (permission `session-context`): before a session of any agent starts, the
  core asks every plugin with it through `Plugin::on_session_opening`. The `SessionOpening` names
  the thread, the provider, the working directory, its project key (below) and what the provider
  can do about its agent's own memory. The answer's `text` reaches the agent along with the skills:
  the core passes the texts of all plugins in `SessionStart::context`, and a bridge that uses
  `qcc_plugin_sdk::session_context` (or puts `context` where it puts skills) delivers it. The start
  waits three seconds at most; a plugin that is slower or fails adds nothing.
- **Native memory** (permission `native-memory`): an answer with `replaces_memory` says the plugin
  keeps the agents' memory in their place. A provider that declares
  `ProviderCapabilities::native_memory = Switchable` then gets `SessionStart::native_memory =
  false` and turns its agent's own memory off for the session: Claude Code with
  `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` (unless the user set it for the agent), Codex with
  `features.memories = false` in the thread's config and `thread/memoryMode/set` to `disabled`.
  `None` is for agents without such memory (opencode), `AlwaysOn` for ones that cannot turn it off.
  Without the permission, `replaces_memory` is ignored. Turning the plugin off gives the agents
  their memory back from the next session.
- **Project keys** (permission `project-keys`): `project_keys::of_dir(dir)` and
  `project_keys::of_thread(thread)` say which project a directory or a thread's working directory
  belongs to, so that a worktree, a symlink and the main checkout are one project. The key is the
  main repository's remote, normalised (`github.com/owner/repo`); without a remote, `path:` and the
  main repository's real path; outside git, `path:` and the real path of the qcc project folder
  around it, or of the directory itself. `root` is that real path.
- **Reading the agents' memory** (permission `read-native-memory`): a provider that declares
  `ProviderCapabilities::read_native_memory` answers `Provider::read_native_memory` with what its
  agent keeps in its own memory, parsed without a model: a `NativeMemoryReport` of items (kind,
  title, text, why, tags, the folder it is about or `user_without_dir`, where it came from) and the
  files it left out with the reason. A plugin with the permission lists such providers with
  `agent_memory::providers()` and asks one with `agent_memory::read(provider)`; the answer comes
  later in `Plugin::on_native_memory_read`, matched by the request number `read` returned. The
  provider reads the files through `files` with `home-files`, so the user sees which folders it
  may read. The `memory` plugin uses it for `qcc memory import`.

## Turning speech into text

A plugin with the `transcription` permission turns the desktop app's voice input into text
(`Plugin::transcriber`, the `Transcriber` trait). `Transcriber::status` says whether it can now:
`TranscriberStatus::Ready`, or `Unavailable` with a sentence that tells the user what to do ("Run
`codex login`"). It is asked whenever the app may offer voice input, so it answers from what is at
hand (a file, a setting), not over the network. `Transcriber::transcribe` gets a
`TranscribeRequest` (the recording's bytes, its media type such as `audio/webm;codecs=opus` or
`audio/mp4`, and an optional hint of words to expect) and answers with the text, usually
`Reply::Later` and then `Outcome::Transcript` through `completions::complete`; an empty text means
nothing was said. The recording is the user's voice: keep it only as long as the request takes and
never log it. The daemon asks every such plugin, in the order of their ids, and uses the first
ready one (`voice.status`, `voice.transcribe`); a recording over 8 MiB is refused before any plugin
sees it. The host refuses both requests to a plugin without the permission.

The bundled `codex-transcribe` plugin is the example: it reads Codex's sign-in file with
`files` and `home-files = [".codex/auth.json"]` (the permission names the one file; it holds a
token, which the plugin never logs, keeps or refreshes) and sends the recording with `http` to
`https://chatgpt.com` or `https://api.openai.com`. `provider-echo` stands in for a transcriber when
its `transcribe` setting is on, for tests.

## Settings

`Plugin::settings` declares the plugin's settings (`SettingField` with `SettingKind`), and
`Plugin::on_settings` receives their values: after the daemon starts and on every change. No
permission is needed for this: a plugin sees only its own settings. Example: the settings of
`plugins/provider-echo` (how users change them is in
[Plugin settings](agents.md#plugin-settings)).

Every value is text. The kinds say what it holds and how the app asks for it: `text`, `flag`
(`true`/`false`), `choice`, `provider`, `model`, `effort`, `permission-mode`, and two for
plugins that talk to services:

- **`secret`**: the *name* of a [secret](secrets.md) the plugin reads with `secrets::get`, its
  default the usual name (`GITLAB_TOKEN`). The value of the secret is never a setting: the app shows
  under the field whether a global value is set (and which projects have their own), with buttons
  to set, replace and delete it, which write to the secret store at once. The daemon refuses a name
  the plugin's `secrets` permission does not cover.
- **`records(columns)`**: a list of rows, which the app edits as a small table with Add and
  Remove and arrows to reorder. A column (`SettingColumn`) is `text`, `secret`, `provider`,
  `model(provider column)` or `effort(provider column, model column)`, and may have a default for
  an empty cell; a `secret` column is drawn like a `secret` setting, its status under each cell,
  and the last three are picked from the agents qcc runs, their models and those models' efforts,
  like the settings of the same kinds. A model column names the column holding its provider, so
  each row picks from its own agent's models. The value
  the plugin receives is a JSON array of objects keyed by column id, empty cells left out:
  `[{"url": "https://gitlab.com"}, {"url": "https://gitlab.example.com", "token": "GITLAB_WORK"}]`.
  On the command line rows can be written the short way — rows separated by commas, semicolons or
  new lines, cells by spaces in the order of the columns, trailing ones left out — and the daemon
  keeps them as JSON: `qcc plugin set gitlab instances "https://gitlab.com, https://gitlab.example.com GITLAB_WORK"`.
  Cells of the short form cannot hold spaces; give JSON for those.

## Permission modes of a provider

A provider lists the permission modes it can enforce in `ProviderCapabilities::permission_modes`;
qcc never starts its agent in another one. `PermissionMode::ReadOnly`, the strictest, promises
two things: nothing that changes a file runs, and the user is never asked. Declare it only if the
agent itself can be held to that (its sandbox, its tool list, its permission rules), and refuse in
the bridge whatever permission request still comes. How the bundled providers do it is in
[Permission mode](agents.md#permission-mode). A plugin that starts threads can check the list
(`threads::providers`) and fall back when an agent does not offer the mode.

## The agent's mark

`ProviderInfo::icon` is the agent's logo as an SVG document, which the app shows where the agent's
name does not fit, such as a thread's row in the sidebar, at 12 to 16 pixels. Only its shape
counts: the app uses it as a mask and paints it in the color of the text around it, so it fits the
light and the dark theme alike and its own colors, scripts and links play no part. Give a mark of
one color on a transparent background with a square `viewBox`, up to 16 KiB; anything else (larger,
or not starting with `<svg`) is left out by the host. Without a mark the app shows the initials of
the agent's name. The bundled providers keep theirs next to their code (`icon.svg`,
`include_str!`), with where the mark comes from and its license noted inside the file.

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
wait ends. The waits go with the session: qcc forgets them when it ends or a new one starts, so a
bridge need not clear them on exit. `plugins/provider-claude-code/src/waits.rs` follows Claude
Code's background tasks, wakeups and scheduled prompts; `plugins/provider-echo` sets one with
`/wake`.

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
`duration-ms`). The call's output is the sub-agent's report. Every delta of an item the sub-agent produced carries `parent`:
the key of that call. The core gives the item the call's id as its `parent` and puts it in the
call's turn, so the steps of a sub-agent in the background may still come after that turn ended
(no turn needs to be open); the end of a turn leaves them open while their call has settled, and
the end of the session settles them. A `parent` the core does not know is dropped and the item is
the thread's own. Anonymous text streams of a sub-agent need keys of their own (the call's id in
them), and a sub-agent's tool call ends only the text streams of the same sub-agent.
`plugins/provider-claude-code` and `plugins/provider-codex` do this; `plugins/provider-echo`
imitates both kinds with `/subagent` and `/subagent-bg`.

## Installing and permissions

An installed plugin lives in `<data>/plugins/<id>/`. A third-party plugin is granted permissions by
the file `<data>/grants/<id>.toml`, in the format of the manifest's `[permissions]` section; without
it the plugin is loaded without permissions. Bundled plugins get what they request, so their ids
are reserved: the daemon puts each into `<data>/plugins/<id>/` on every start and refuses any other
directory whose manifest claims a bundled id. A plugin an older daemon bundled and this one no
longer ships (`reviewers`) is deleted from `<data>/plugins/` on start, if the copy there is the one
that daemon installed. The manifest may carry a one-line `description`, shown
in `qcc plugin list` and in the app's settings.

## Turning plugins on and off

Any plugin can be turned off, bundled ones included (they have no privileges, so nothing depends on
them being there):

```sh
qcc plugin list                          # every installed plugin; "disabled" marks those turned off
qcc plugin disable provider-codex        # stop it now and on every later start
qcc plugin disable provider-codex --force   # even while its agents are working
qcc plugin enable provider-codex         # start it again, no restart needed
```

The choice is kept in `settings.json` (`disabled_plugins`) and is changed only by these commands
(`plugin.enable` / `plugin.disable` in the protocol): `settings.set` leaves it as it is. Both apply
at once. A plugin turned off is unloaded: its processes are killed, and its agents, environments,
commands, skills, settings fields and views disappear from the daemon and the app. Watching
clients get a `plugins.updated` notification. `plugin.list` still lists it, with `enabled: false`
and what its manifest says (version, description, permissions), but with no contributions. A
plugin that is on but failed to start is listed with its `error`.

Threads made with a plugin that is off:

- **Working agents block turning it off.** `plugin disable` is refused (`THREAD_BUSY`, naming the
  threads) while one of its agents is in a turn or starting a session, or while it is preparing or
  removing a worktree; `--force` cuts those turns short instead (they settle as interrupted). Idle
  sessions of its agents are closed either way, the way a daemon shutdown closes them: the
  timeline gets `session/ended` with the reason "plugin … was turned off".
- **The timeline stays readable**: it lives in the journal, not in the plugin.
- **New messages are refused** with `PLUGIN_DISABLED` (-32009): `agent "codex" belongs to
  plugin provider-codex, which is turned off`. So is a new thread with its agent or environment.
  Messages already queued wait and are delivered once it is back on, and the session is resumed
  as after a restart. A thread already in a worktree keeps working when only the worktree plugin
  is off, but its changes cannot be listed, and archiving it needs `--force`, which leaves the worktree on
  disk.

To tell which plugin an agent or environment belonged to once it is off, the daemon remembers what
each plugin contributed when it last ran (`<cache>/plugins/<id>.json`); without that record the
error is the plain "no plugin provides …".
