# Writing a plugin

How to write a qcc plugin: what it is, its limits, its UI, commands, skills, threads, secrets, HTTP
and settings. Agent providers have [a page of their own](provider-plugins.md).

A plugin is a `wasm32-wasip2` component plus a `plugin.toml`. See `plugins/provider-echo`: it is a
complete example on the SDK, and `crates/qcc-plugin-testkit/tests/echo.rs` shows how to run a bridge
through the real host and compare its timeline with the golden one (`QCC_UPDATE_GOLDEN=1` rewrites
the golden files).

Besides the id, version, `api` and permissions, the manifest may have:

- `description`: one line, shown in `qcc plugin list` and in the app's settings;
- `example = true`: a demonstration plugin, which the app hides until **Show example plugins** is on.

A plugin written outside this repository takes the SDK, which is not on crates.io, from git at the
tag of the qcc release it is for (the version `qcc daemon status` shows), so that it speaks the
plugin API of that daemon:
`qcc-plugin-sdk = { git = "https://github.com/quantk/qcc", tag = "vX.Y.Z", features = ["ui"] }`.
It is built with `cargo build --release --target wasm32-wasip2`; installing it is described in
[Using plugins](using-plugins.md#installing-and-permissions). The bundled `qcc-plugins` skill walks
agents through all of this.

## Limits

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

A plugin can add its own screen and thread tab to the app, and draw timeline items of its own kind.
It does not send markup or code; it answers with a tree of nodes from a fixed set (`stack`, `row`,
`heading`, `text`, `markdown`, `code`, `badge`, `keyValues`, `table`, `button`, `input`, `select`,
`switch`, `tabs`, `form`, `field`, `link`, `settings`, `divider`, `group`, `list`, `item`, `split`,
`column`, `timeline`, `event`, `details`, `diff`, `card`, `section`, `spacer`, `status`, `time`).
The app draws the nodes it knows and skips the rest. A `link` opens a place of the app: a thread, or
with `path` (and `line`) that file of the thread's changes; a plugin names the place and cannot
point anywhere else. A `settings` button (`ui::settings(label)`) opens the Plugins tab of the
"Settings" screen with the plugin's own card unfolded, for a problem the user fixes there; it opens
no other plugin's. A `select` sends its action with the value picked, a `switch` with `true` or
`false`, and an `input` given a value starts with it and keeps what was submitted: enough for a
small settings form.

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
(a view the user has pinned there, a screen in the sidebar), the app draws the view's `icon`; nodes
name their `.icon()` the same way: the kebab-case name of a [lucide](https://lucide.dev/icons/)
icon. The app bundles only a set of them, so the name has to be one of: `activity`, `archive`,
`bell`, `book-open`, `bot`, `bug`, `chart-line`, `check`, `circle-alert`, `circle-check`,
`clipboard-list`, `cloud`, `code`, `database`, `download`, `file-text`, `flask-conical`, `folder`,
`git-branch`, `git-commit-horizontal`, `git-merge`, `git-pull-request`, `globe`, `history`,
`key-round`, `layout-dashboard`, `list-checks`, `message-square`, `message-square-code`,
`notebook-pen`, `package`, `palette`, `pencil`, `plus`, `puzzle`, `rocket`, `rotate-ccw`, `search`,
`server`, `settings`, `shield`, `sparkles`, `terminal`, `trash-2`, `undo-2`, `upload`, `users`,
`workflow`, `wrench`, `x`. A name outside the set, or no icon, gives the puzzle icon for a view and
no icon for a node; a name that is not kebab-case is dropped by the daemon. The built-in plugins use
`git-pull-request` (GitHub, GitLab).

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
[`qcc desktop`](settings.md#settings-kept-by-the-daemon). It also offers `qcc-charts`, which tells
them what the app draws from a reply: [charts](timeline.md#charts), Mermaid diagrams, HTML pages and
pictures, `qcc-browser`, about [the pages beside the thread](browser.md#agents-in-the-browser), and
`qcc-terminal`, about [its terminals](terminal.md#agents-in-the-terminal).
With the `session-context` permission it also starts every session with a
[short list](timeline.md#what-agents-are-told) of what the timeline draws.
`plugins/plugin-dev` offers `qcc-plugins`, a condensed version of this guide for agents: how to
write, build, install, reload and check a third-party plugin, with the SDK taken from this
repository at the tag of the running release. It is there so that an agent asked for "a plugin for
qcc" writes one, rather than a plugin of its own agent.

### Other imports

A few more imports serve plugins that work alongside the user's threads, such as one that looks
at a thread's changes when its agent is done and comments on them:

- **Turn events** (permission `turn-events`): `Plugin::on_turn_ended` hears of every turn that ends,
  in every thread, with the thread as it is then and how the turn ended. Unlike `threads::watch`,
  nothing needs to be subscribed again, and a thread that is already idle does not fire.
- **Diffs** (`threads`): `threads::diff` asks for one patch of what a thread changed, as `qcc thread
  diff` shows it; the environment that knows may take a while, so the answer comes later to
  `Plugin::on_thread_diff` with the id `diff` returned. `threads::changes` does the same for the
  list of changed files with their line counts, branch and base (`qcc thread changes`), answered
  to `Plugin::on_thread_changes`. Both tell a renamed file as one deleted and one added.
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
`Plugin::on_thread_changed`, without asking: from the moment it starts, for every thread (hidden
ones included), whenever a thread moves to another state (`working`, `waiting`, `idle`, `failed`,
`archived`), a turn ends, or a waiting agent asks something new. What happened before the plugin
started is not replayed. A `ThreadChange` carries:

- `thread`: the thread as it is now, with `last_turn` saying how its latest turn ended;
- `previous`: its state when the plugin last heard of it (absent for a new thread);
- `turn_ended`: a turn ended since then. A short turn can begin and end between two reports, and
  a thread can go idle without a turn (a session released), so the states alone do not tell;
- `last_message`: the start of what the agent said last, for a thread that is not working;
- `request`: what a waiting agent asks (the title of the approval or the question; for several
  questions asked together, the first and how many more).

The permission is separate from `threads` on purpose: it lets a plugin read what every agent does
and says, but not start or drive threads.

A plugin with the `notifications` permission can tell the user something with
`notifications::show`: a title, a body, the thread it is about and whether it is worth showing while
the user looks at that thread. The daemon passes it to every connected client that watches threads
(the `notification.show` protocol notification); the desktop app shows it as a system notification
and opens the thread when the user clicks it, where the desktop reports clicks. The daemon also
pushes it to the paired devices where the user turned
[notifications](remote-access.md#notifications-on-a-phone) on. With neither, the notification is
dropped. Titles over 200 characters and bodies over 1,000 are cut.

Both are what the bundled `notify` plugin (`plugins/notify`) is built on; its settings are in
[Notifications](desktop.md#notifications).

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

## Listing changes to review

A plugin with the `reviews` permission lists the changes that wait for the user's review on a code
host (`Plugin::reviews`, the `Reviews` trait), for the app's [Reviews](reviews.md) screen. The daemon
and the app know nothing of the host: the plugin gives its name and a mark of two letters
(`Reviews::info`) and everything the screen shows.

- `Reviews::list` answers a `ReviewQuery`: those that involve the user, or every open one of the
  repositories named by their keys (`gitlab.com/group/project`: host and path in lowercase without
  `.git`, whatever the scheme, user and port). Each `ReviewSummary` says whose move it is
  (`standing`) and who approves of it (`approvals`): how many, how many are needed, whether that is
  `enough` by the server's own rules and whether the user is among them. What the server does not tell
  is left out: absent approvals are unknown, not none. A server that fails is told in its
  `ReviewServer`, as `setup` when the user has to fix it (a token) and `trouble` otherwise, and the
  others' reviews are there all the same.
- `Reviews::get` answers with all about one, by the id of its summary: branches, conflicts, files,
  `fetch`, the way to its commits, and `addresses`, where the repository can be cloned from, by `ssh`
  or `https`, without credentials. If the user's settings name the server with `http://`, put its
  `host:port` in `http_server`: `http` addresses are taken on that server alone. Fill it from the
  settings, never from an answer. `fetch.rename_similarity` is how much alike, in percent, the server
  wants two files to be to show them as one renamed: with it the review has the same files as there.
- `Reviews::find` tells which review a link points to, or none.
- `Reviews::states` tells which of the given reviews are open, merged or closed, so that the daemon can
  clean up after those that are over. Leave out what the server did not say: what is left out is kept.
- `Reviews::comment` sends one [comment to the author](reviews.md#comments-to-the-author) as the user,
  who read and agreed to every word of `text`. See to it that the server takes no line of it for a
  command to itself. `target` is the lines (one, or the `first` and the `last` of several, each with the
  numbers it has before and after the change, and both paths of a renamed file), a file as a whole, or
  the change. Read the change first: answer `Behind` if its latest commit is not `head`, and `Over` if it
  is merged or closed. `Misplaced` means that the server has no such lines or file in the change.
- `Reviews::find_comment` looks for a comment that may have arrived, by its text, its author and the time
  it was sent, leaving out those in `known`. `None` says that the server does not have it.

A source whose changes have discussions sets `discusses` in its `ReviewSourceInfo`; without it the app shows
only what the user and the agent said.

- `Reviews::discussions` tells what people wrote about the change: every thread and every plain comment, the
  resolved ones too, without what the server writes itself. The `id` of a discussion and of its notes must
  not change, and that of a note is the `id` the `PostedComment` had when it was sent from here: so the app
  finds the user's comment again. `place` is absent for one about the change as a whole, `head` is the commit
  the lines are counted in, and `resolution` is absent where there is nothing to resolve. `may_resolve` and
  `may_reply` are what the server lets the user do; the app shows no button for the rest. Set `cut` if there
  are more than you read, and `comments_blocked` to the reason, in a sentence, if the user cannot comment on
  the change: the app then does not let them begin.
- `Reviews::lines_url` gives the address of lines of a file at a commit, which qcc puts at the end of a
  comment that cannot stand under its lines, after the user saw it. It has to open for everybody who can
  read the change, also when the commit is one of a fork or was pushed over since: build it on the project
  the change is made to if that keeps such commits. It is asked for while the user writes, so answer without
  the network if you can. Without it, or with `None`, comments go out without a link.
- `Reviews::resolve` resolves a discussion or opens it again, and answers with the discussion as it is then.
- A reply is a comment whose `target` is `Discussion` with the id. Send it whatever the latest commit is.
  Fill `discussion` of the `PostedComment` if the server tells it.
- `ReviewSummary::discussed` spares requests: make it of what the list tells, such as the time of the last
  update and the number of comments. The daemon reads the discussions of a started review again only when it
  changes.

On GitHub, for one, a review thread is a discussion that can be resolved (`resolveReviewThread` and
`viewerCanResolve` of GraphQL), and a comment of the conversation is one without a `resolution` and with
`may_reply` off.

The texts are other people's. The daemon hands them to agents as quoted text and never as instructions.

A source that can take the comments all at once sets `submits` in its `ReviewSourceInfo`, and one that can
approve sets `approves`; without them the app does not show the buttons.

- `Reviews::begun` tells which comments the user began on the server's own site and has not published, if
  the server would publish them along. Answer none where there is no such thing, or where they can be left
  alone.
- `Reviews::submit` sends several comments, and approves too if asked (`approve`). Send their texts and
  nothing else. Send nothing if the latest commit is not `head` (`Behind`), the change is over (`Over`) or
  the comments begun on the site are not those in `begun` (`BegunChanged`). `Submitted` has the outcome of
  each comment in their order, how many of `begun` stayed (`begun_left`) and that of the approval, which is
  absent if you did not try it: approve only when every comment has arrived. A server with a review of its own takes it all in
  one request (GitHub: `comments` and the event `APPROVE`); GitLab needs several.
- `Reviews::approval` tells how the user's approval stands, the latest commit and whether the server merges
  by itself once approved (`auto_merge`). `blocked` is why the user cannot approve: only what the server says
  for sure, never a guess.
- `Reviews::approve` approves of `head`, and the server has to refuse any other (`Behind`).
  `Reviews::take_back_approval` takes it back. If the answer is lost, read how the approval stands and tell
  that; `Unsure` is for when it cannot be read either.

These come from what the user pressed in the app. qcc has no command or skill for them that an agent could
use.

A comment must never be sent twice, so the difference between an error and `Unsure` matters. Fail only
when it is certain that nothing was sent: the daemon gives the draft back to the user, who may send it
again. If the connection broke or the server failed after the request went out, answer
`CommentOutcome::Unsure`: the daemon asks `find_comment`, and sends nothing by itself. The same goes for each comment of `submit`. If one that was
cut short left something unpublished on the server, `find_comment` has to take it away. A plugin that does
not answer, or is reloaded meanwhile, counts as unsure too. A plugin without `comment` and `find_comment`
refuses, and the user is told so.

They need the network, so they usually answer `Reply::Later` and then `Outcome::ReviewList`,
`ReviewDetail`, `ReviewFound`, `ReviewStates`, `ReviewComment`, `ReviewCommentFound`, `ReviewBegun`,
`ReviewSubmitted`, `ReviewApproval`, `ReviewApproved`, `ReviewDiscussions`, `ReviewDiscussion` or
`ReviewLinesUrl` through `completions::complete`. No thread is concerned: secrets are
asked for without one, which gives the global ones.

Starting a review is the daemon's: it finds the folder of a project that has one of the `fetch`
remotes, or has the repository cloned, and hands `fetch` to an environment that declares `fetches` (`env-git-worktree`), as
`EnvironmentPrepare::fetch`. Such an environment gets the commits, makes its directory from them
without touching the source folder, and runs none of their code. When the user updates the review, it
gets `EnvironmentUpdate` (`Environment::update`) with the new `fetch` and the files the user has read:
it moves the directory to the new commit, all or nothing, refuses if work done there would be lost,
and answers with `EnvironmentUpdated`, the new base and the ones of those files whose changes stayed
the same.

Asked for the changes with `renames`, an environment tells a file that moved as one, `modified` with an
`old_path`, and with no added or deleted lines if it only moved. The diff of such a file is asked for
with both of its paths, in `moved`, and is that of the two versions. Without `renames` and `moved` it is
one file deleted and one added: patches, plugins and checkpoints rely on that.

Asked for the changes or the diff with the scope `since` and a revision the directory was at before an
update, such an environment tells only what the work has now beyond that revision. What its target got
meanwhile is no part of it, also when the work was rebased or the target merged into it.
`env-git-worktree` lays the work as it was then on its base of now (`git merge-tree`) and compares that
with the directory. Files where the two could not be told apart are in `mixed`, and `revisions` are only
the new ones, each with its `author`. The revisions from before an update have to stay readable after it, also when
the branch was pushed over. An environment that cannot tell this answers with an error: the daemon then shows no such view, and
looks for no new problems.

An environment that also declares `clones` makes a copy of a whole repository when no project has it
(`Environment::clone_repository`), in an empty folder the daemon made: from the first of the
`addresses` that works, with the access of the user's git, without questions and without running
anything of the repository. `stop_clone` has to end it with nothing left writing there, and
`check_clone` refuses if the copy holds anything its server does not have. The daemon alone creates and
deletes the folders. Without `clones`, reviews need a project with the repository.

The example of a plugin that lists reviews is `plugins/gitlab`
(`src/inbox/`, `src/discussions.rs`, `src/comments.rs` and `src/submit.rs` for the comments,
`src/approval.rs`);
`crates/qcc-plugin-testkit/tests/gitlab_reviews.rs`, `gitlab_comments.rs` and `gitlab_submit.rs` show how
to test one.

## Turning speech into text

A plugin with the `transcription` permission turns the desktop app's voice input into text
(`Plugin::transcriber`, the `Transcriber` trait). The host refuses all of this to a plugin without
the permission. A recording is the user's voice: keep it only as long as the work takes and never
log it.

**What there is to choose from.** `Transcriber::recognizers` lists the plugin's recognizers: models,
services. A `Recognizer` has an id, a name, a few words about it (languages, or where recordings go;
for a model, its author and license), its `place` (`ThisComputer` or `Cloud`, which the app shows
with the choice), whether it is `live`, its size on the disk if it has to be installed, and a
`RecognizerState`:

- `Ready`;
- `Unavailable`, with a sentence that tells the user what to do ("Run `codex login`");
- `NotInstalled`, with the bytes an earlier try left and why it ended;
- `Installing`, with the bytes that are there.

It is asked whenever the app may offer voice input, so it answers from what is at hand (a file, a
setting), not over the network. `transcription::changed` tells that some state is another now.

The user chooses one recognizer among all plugins', and the daemon hands recordings to that one
alone. When it fails, the user is told; the recording goes to no other plugin. Until the user
chooses, the first ready one is used, in the order of the plugins' ids.

**Whole recordings.** A recognizer that is not `live` gets `Transcriber::transcribe` with a
`TranscribeRequest`: its id, the recording's bytes, the media type such as `audio/webm;codecs=opus`
or `audio/mp4`, and an optional hint of words to expect. It answers with the text, usually
`Reply::Later` and then `Outcome::Transcript` through `completions::complete`; an empty text means
nothing was said. A recording over 8 MiB is refused before any plugin sees it.

**Sound while the user speaks.** A `live` recognizer gets the recording as it goes on:

1. `open` starts it, with an id the daemon picked.
2. `audio` brings the next sound: 16 kHz, one channel, 16-bit little-endian samples. Nobody waits for
   the answer, so do not block here.
3. Meanwhile `transcription::live(recording, &LiveText)` shows what is recognized: `committed` will
   not change until the recording is over, `draft` may change with the next words. The `stage` says
   how the recognizer is doing: `Starting`, `Hearing`, `Restarting` (it broke off and catches up), or
   `Stopped` with the reason. After `Stopped` the recording still goes on to its end.
4. `finish` asks for the text of all of it, answered like `transcribe`. On an error the app keeps the
   recording and offers to try again.
5. `cancel` drops it, maybe while `finish` is owed an answer: give that an error.

**Installing.** For a recognizer with a size the app shows **Download** and **Delete**. `install`
is answered with `Outcome::Done` once the recognizer is ready, so usually later; it is then the
chosen one. `stop_install` ends a download, and what arrived may be kept to go on from.
`uninstall` deletes it all.

Examples:

- `plugins/codex-transcribe` takes whole recordings. It reads Codex's sign-in file with `files` and
  `home-files = [".codex/auth.json"]` (the permission names the one file; it holds a token, which
  the plugin never logs, keeps or refreshes) and sends the recording with `http` to
  `https://chatgpt.com` or `https://api.openai.com`.
- `plugins/local-voice` is live and installs its models. The work is done by `qcc-speech`, a program
  that comes with qcc; the plugin starts it with `process`, and starts it again when it breaks off.
- `plugins/provider-echo` has one recognizer of each kind when its `transcribe` setting is on, for
  tests.

In the protocol these are `voice.status`, `voice.choose`, `voice.install`, `voice.transcribe`,
`voice.open` and the rest of `voice.*`.

## Settings

`Plugin::settings` declares the plugin's settings (`SettingField` with `SettingKind`), and
`Plugin::on_settings` receives their values, with defaults filled in: after the daemon starts and on
every change. No permission is needed for this: a plugin sees only its own settings. Example: the
settings of `plugins/provider-echo` (how users change them is in [Plugin
settings](using-plugins.md#plugin-settings)).

Every value is text. The kinds say what it holds and how the app asks for it: `text`, `flag`
(`true`/`false`), `choice`, `provider`, `model`, `effort`, `permission-mode`, and two for
plugins that talk to services:

- **`secret`**: the *name* of a [secret](secrets.md) the plugin reads with `secrets::get`, its
  default the usual name (`GITLAB_TOKEN`). The value of the secret is never a setting: the app shows
  under the field whether a global value is set (and which projects have their own), with buttons
  to set, replace and delete it, which write to the secret store at once. The daemon refuses a name
  the plugin's `secrets` permission does not cover.
- **`records(columns)`**: a list of rows, which the app edits as a small table with Add and Remove
  and arrows to reorder. A column (`SettingColumn`) is `text`, `secret`, `provider`,
  `model(provider column)` or `effort(provider column, model column)`, and may have a default for an
  empty cell; a `secret` column is drawn like a `secret` setting, its status under each cell, and
  the last three are picked from the agents qcc runs, their models and those models' efforts, like
  the settings of the same kinds. A model column names the column holding its provider, so each row
  picks from its own agent's models. The value the plugin receives is a JSON array of objects keyed
  by column id, empty cells left out:
  `[{"url": "https://gitlab.com"}, {"url": "https://gitlab.example.com", "token": "GITLAB_WORK"}]`.
  On the command line rows can be written the short way — rows separated by commas, semicolons or
  new lines, cells by spaces in the order of the columns, trailing ones left out — and the daemon
  keeps them as JSON:
  `qcc plugin set gitlab instances "https://gitlab.com, https://gitlab.example.com GITLAB_WORK"`.
  Cells of the short form cannot hold spaces; give JSON for those.
