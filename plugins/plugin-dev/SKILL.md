# Writing a plugin for qcc

You run inside qcc, a control center for coding agents. qcc itself is extended with
**qcc plugins**: WebAssembly components written in Rust that the qcc daemon (`qccd`)
loads. They add commands (`qcc <plugin> <command>` and the app's palette), screens,
thread tabs and side panels in the app, settings, skills for agents, agents
(providers) and thread environments, and can react to what threads do.

When the user asks for "a plugin for qcc", "a qcc plugin", or a new tab, panel,
command or setting in qcc, this is what they mean. It is **not** a plugin, extension
or mod of Claude Code, Codex or opencode, and none of their plugin formats apply.

This guide is complete on its own; you do not need qcc's sources. The commands are
written `qcc …`; if your shell does not find `qcc`, use `"$QCC_BIN"` instead.

This qcc is version {qcc_version} and implements plugin API {api}. Check with
`qcc daemon status`, which prints the daemon's version and its data directory
(`<data>` below; `~/.local/share/qcc` unless `QCC_DATA_DIR` or `XDG_DATA_HOME` says
otherwise, on macOS too).

## What you need

- Rust 1.90 or newer with the `wasm32-wasip2` target: `rustup target add wasm32-wasip2`
  (without rustup, a toolchain that includes that target).
- The SDK, `qcc-plugin-sdk`. It is not on crates.io: take it from qcc's repository at
  the tag of the user's release, so it speaks the same plugin API as their daemon.

## A plugin, start to finish

A plugin is its own Cargo project, outside any other workspace:

```
hello/
  Cargo.toml
  plugin.toml
  src/lib.rs
```

`Cargo.toml`:

```toml
[package]
name = "hello"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
# "ui" adds the builders for views; leave it out if the plugin draws none.
qcc-plugin-sdk = { git = "https://github.com/quantk/qcc", tag = "v{qcc_version}", features = ["ui"] }

[profile.release]
opt-level = "s"
lto = true
strip = true
```

If cargo cannot find that tag (a build of qcc between releases), use the commit the
user's qcc was built from (`rev = "<sha>"`) or `branch = "main"`; what matters is that
the SDK's plugin API equals the daemon's.

`plugin.toml`, the manifest:

```toml
id = "hello"                  # lowercase letters, digits and dashes; names the plugin everywhere
name = "Hello"
description = "Greets people from the CLI and shows the last greeting beside the thread."
version = "0.1.0"             # the plugin's own version
api = "{api}"                 # must equal the daemon's plugin API exactly
wasm = "plugin.wasm"          # the component, relative to the plugin's folder

[permissions]                 # what the plugin asks for; see "Permissions"
```

`src/lib.rs`: one command with a positional parameter, a panel beside the thread,
and a setting.

```rust
use qcc_plugin_sdk::{prelude::*, ui};

const VIEW: &str = "hello";

#[derive(Default)]
struct Hello {
    greeting: String,
    last: Option<String>,
}

impl Plugin for Hello {
    fn ui(&mut self) -> Option<&mut dyn Ui> {
        Some(self)
    }

    fn commands(&mut self) -> Option<&mut dyn Commands> {
        Some(self)
    }

    fn settings(&self) -> Vec<SettingField> {
        vec![SettingField {
            id: "greeting".into(),
            label: "Greeting".into(),
            description: Some("The word put before the name.".into()),
            kind: SettingKind::Text,
            default: Some("Hello".into()),
        }]
    }

    fn on_settings(&mut self, values: Vec<(String, String)>) {
        for (id, value) in values {
            if id == "greeting" {
                self.greeting = value;
            }
        }
        // A view on screen does not ask again by itself.
        let _ = views::refresh(VIEW, None);
    }
}

impl Commands for Hello {
    fn commands(&self) -> Vec<CommandInfo> {
        vec![CommandInfo {
            id: "greet".into(),
            title: "Greet someone".into(),
            description: "Say hello to a name.".into(),
            thread: false,
            params: vec![CommandParam {
                name: "name".into(),
                label: "Name".into(),
                required: true,
                placeholder: Some("world".into()),
                positional: true,
            }],
        }]
    }

    fn run(&mut self, call: CommandCall) -> Result<Reply<CommandResult>, String> {
        let name = call.args.iter().find(|(k, _)| k == "name").map(|(_, v)| v.clone());
        let name = name.ok_or("name is required")?;
        let message = format!("{}, {name}!", self.greeting);
        self.last = Some(message.clone());
        let _ = views::refresh(VIEW, None);
        Ok(Reply::Now(CommandResult { message, thread: None, data: None }))
    }
}

impl Ui for Hello {
    fn views(&self) -> Vec<UiViewInfo> {
        vec![UiViewInfo {
            id: VIEW.into(),
            title: "Hello".into(),
            placement: UiPlacement::ThreadPanel,
            scope: UiScope::AllThreads,
            web: None,
            icon: Some("sparkles".into()),
        }]
    }

    fn render(&mut self, _request: UiRender) -> Result<String, String> {
        let last = self.last.clone().unwrap_or_else(|| "Nobody greeted yet.".into());
        Ok(ui::stack([ui::heading("Hello"), ui::text(last), ui::button("Clear", "clear")]).to_json())
    }

    fn action(&mut self, action: UiAction) -> Result<String, String> {
        if action.action == "clear" {
            self.last = None;
        }
        self.render(UiRender { view: action.view, thread: action.thread })
    }
}

qcc_plugin_sdk::export_plugin!(Hello);
```

Every method of `Plugin` has a default: implement only what the plugin contributes.

## Build, install, reload

```sh
cargo build --release --target wasm32-wasip2
data=~/.local/share/qcc                    # the "data dir" of `qcc daemon status`
mkdir -p "$data/plugins/hello"
cp plugin.toml "$data/plugins/hello/"
cp target/wasm32-wasip2/release/hello.wasm "$data/plugins/hello/plugin.wasm"
qcc plugin enable hello                     # loads it now; no daemon restart
```

The `.wasm` is named after the crate, with `-` turned into `_`. The folder name is only
a location; the manifest's `id` names the plugin. The daemon scans the folder at start,
and `qcc plugin enable` picks up a new one without a restart.

To load a new build, copy the files again and reload the plugin:

```sh
qcc plugin disable hello && qcc plugin enable hello
```

`disable` refuses while the plugin's agents work; `--force` cuts their turns short.

## Check it without the app

- `qcc plugin list` shows each plugin, whether it is on, its commands and its
  effective permissions; `--json` adds its skills, settings fields and an `error` for
  a plugin that is on but failed to start. `qcc plugin enable` prints why a plugin cannot start
  (a missing or broken `.wasm`).
- A manifest the daemon cannot read (wrong `api`, unknown key, bad `id`) is skipped:
  the plugin is simply missing from the list and `enable` says it is not installed.
  The reason is in the daemon's log, for example `plugin targets API 0.9, this host
  implements {api}`.
- The daemon's log: `<data>/qccd.log` when the app started the daemon, the terminal's
  stderr when it was started by hand (`qccd`). Messages from `log::info(...)` and the
  other `log` functions of the SDK go there too.
- `qcc hello greet Alice` runs a command (`--json` prints its `data`); `qcc command
  list` lists every plugin command. A command with `thread: true` acts on `--thread
  <id>`, or on your own thread inside an agent session.
- `qcc plugin settings hello` and `qcc plugin set hello greeting Hi` read and change
  settings; `on_settings` hears the change at once.
- Views are seen only in the app (its settings screen also lists plugins); ask the
  user to look at a view, or check its tree through `render` in a unit test.

## Permissions

What a plugin may touch is requested in its manifest and granted by the user:

- A plugin you install gets **no** permissions until the user grants them in
  `<data>/grants/<id>.toml`. It has the format of the manifest's `[permissions]`
  table, without the header:

  ```toml
  kv = true
  timers = true
  http = ["https://api.example.com"]
  ```

- The plugin gets what it requests and was granted (`requested ∩ granted`, per entry
  for lists); `qcc plugin list` shows the result. A grant is read when the plugin
  loads: reload the plugin after changing it.
- Granting is the user's decision. Tell them what you request and why, and write the
  grant file only with their consent, especially for the dangerous permissions below.
- The ids of the plugins bundled with qcc (`secrets`, `github`, `notify`,
  `orchestration`, `provider-*`, `env-git-worktree`, …) are reserved: another folder
  that claims one is refused. Pick an id of your own.

Without any permission a plugin can still have commands, views, item kinds and
settings, redraw its views (`views::refresh`), answer later (`completions`) and log.

## What a plugin can do

Each line: what, how in the SDK, and the permission it needs.

- **Commands** for the CLI and the palette: `Commands` (`commands`, `run`); none.
- **Views** from UI nodes (`stack`, `row`, `heading`, `text`, `markdown`, `code`,
  `badge`, `key_values`, `table`, `button`, `input`, `select`, `switch`, `tabs`,
  `form` with `field`s, `link`, `settings`, `divider`, `group`, `list` of `item`s,
  `split` (list and detail; the root `.wide()`), `column`, `timeline` of `event`s,
  `details`, `diff`, `card`, `section`, `spacer`, `status`, `time` in
  `qcc_plugin_sdk::ui`; a table with
  `.on_row(action, values)` and an item with `.on_click(action, value)` are
  clickable): `Ui` (`views`, `render`, `action`),
  placement `App` (a screen of its own), `ThreadTab` (a tab of the thread) or
  `ThreadPanel` (the panel beside it), scope `AllThreads` or `OwnThreads` (threads of
  the plugin's own agents); none.
- **View and node icons**: a lucide name from this set; anything else draws a puzzle
  for a view and nothing for a node: `activity`, `archive`, `bell`, `book-open`,
  `bot`, `bug`, `chart-line`, `check`, `circle-alert`, `circle-check`,
  `clipboard-list`, `cloud`, `code`, `database`, `download`, `file-text`,
  `flask-conical`, `folder`, `git-branch`, `git-commit-horizontal`, `git-merge`,
  `git-pull-request`, `globe`, `history`, `key-round`, `layout-dashboard`,
  `list-checks`, `message-square`, `message-square-code`, `notebook-pen`, `package`,
  `palette`, `pencil`, `plus`, `puzzle`, `rocket`, `rotate-ccw`, `search`, `server`,
  `settings`, `shield`, `sparkles`, `terminal`, `trash-2`, `undo-2`, `upload`,
  `users`, `workflow`, `wrench`, `x`.
- **Web views**: `web = "web"` in the manifest, `web: Some("index.html".into())` in the
  view; a sandboxed page without network that reaches the plugin only through
  `postMessage` actions to `Ui::action`; none.
- **Timeline items of its own kind** `<id>/<name>`: `Ui::item_kinds`, `render_item`;
  none.
- **Settings**: `Plugin::settings` with `SettingKind` (`Text`, `Flag`, `Choice`,
  `Provider`, `Model`, `Effort`, `PermissionMode`, `Secret`, `Records`), values in
  `on_settings`; none.
- **Skills** (instructions offered to agent sessions): `Plugin::skills`; `skills = true`.
- **Key-value store** that survives restarts: `kv::get/put/remove/keys`; `kv = true`.
- **Timers**: `timers::start(ms)`, fired to `on_timer`; `timers = true`.
- **HTTP**: `http::send`, the answer to `on_http_response`;
  `http = ["https://api.example.com", "https://*.example.com"]`.
- **The user's secrets**: `secrets::get(name, thread)`; `secrets = ["MY_TOKEN", "MY_*"]`.
- **Processes**: `process::spawn`, output and exit to `on_process`;
  `process = ["git"]` (exact executable names, looked up in the daemon's `PATH`). Set
  `workload: Some(thread)` for an agent's session or a script that builds things, so that
  running out of memory ends it alone; `None` for quick helpers.
- **Files**: `files::read/list/head/entries/keys` in a thread's directory, the plugin's own
  `<data>/plugin-data/<id>`, or listed home folders; `files = true`, plus
  `home-files = [".config/x"]` for the home.
- **Output files of an agent's commands** in the temporary folder, as they grow:
  `output_files::read(path, offset, max)`;
  `output-files = ["agent-{uid}/*/tasks/*.output"]`.
- **The agents' own memory**: `agent_memory::providers/read`, the answer to
  `on_native_memory_read`; `read-native-memory = true`. A provider offers it with
  the capability `read_native_memory` and `Provider::read_native_memory`.
- **Speech to text** for the app's voice input: `Plugin::transcriber`, a `Transcriber`
  that answers `recognizers` (what the user can choose from, and its state) and either
  `transcribe` (a whole recording → text, usually deferred) or, for a `live` one, `open`,
  `audio` and `finish`, with `transcription::live` meanwhile; `transcription = true`.
- **Changes to review** for the app's Reviews screen: `Plugin::reviews`, a `Reviews` that
  answers `info`, `list`, `get` and `find` (usually deferred); `reviews = true`.
- **Threads**: create, read, message and watch threads, their diffs and changes,
  agents and models (`threads::…`, answers to `on_thread_settled`, `on_thread_diff`,
  `on_thread_changes`, `on_provider_models`); `threads = true`.
- **Turn events**: every turn that ends, in every thread, to `on_turn_ended`;
  `turn-events = true`.
- **Thread events**: every state change of every thread with the start of what the
  agent said, to `on_thread_changed`; `thread-events = true`.
- **Notifications** on the desktop and on paired phones: `notifications::show`;
  `notifications = true`.
- **Comments** on lines of a thread's changes: `comments::add/list/resolve/send`,
  `on_comments_changed`; `comments = true`.
- **Agents (providers)**: `Provider`, a bridge that runs an agent CLI and reports its
  work with `deltas::emit`; `deltas = true` and `process` for the agent's executable.
  `ProviderInfo::program` names that executable and how to install it, so qcc can tell
  whether the agent is installed. With the capability `list-folders` and
  `agent-folders = true`, `Provider::folders` offers the folders the user worked in with
  the agent as projects (`qcc_plugin_sdk::home` reads its files).
- **Environments** (where a thread works, like git worktrees): `Environment`
  (`prepare`, `remove`, `changes`, `diff`, `deliver`); usually `process` for the tools
  it runs.

## Things that bite

- **Contributions are read once**, when the plugin loads: views, item kinds,
  commands, skills, settings fields, agents and environments. Changing them at run
  time does nothing; rebuild and reload the plugin.
- **The plugin's memory is not kept**: a reload or a daemon restart starts a fresh
  instance (`Default`). Keep what must survive in `kv`.
- **Nothing blocks.** `http::send`, `process::spawn`, `timers::start` and the `threads`
  queries return an id at once; the answer comes later as an event (`on_http_response`,
  `on_process`, …). A command that needs such an answer returns `Reply::Later(token)`
  and finishes with `completions::complete(token, Ok(Outcome::CommandResult(...)))`.
  After something a view shows changes, call `views::refresh(view, thread)`.
- **One event at a time.** The plugin is a single-threaded actor; each call (a command,
  a render, an event) may take up to 10 s.
- **Limits**: 256 MiB of memory; 1024 pending deferred calls and timers; `kv` values up
  to 1 MiB, 64 MiB and 10,000 keys in all; HTTP bodies up to 4 MiB, 16 requests in
  flight, timeout up to 120 s (30 s by default), redirects not followed; files read up
  to 1 MiB.
- **Dangerous permissions**: `process = ["bash"]` (or any shell or interpreter) lets the
  plugin run anything as the user; `skills` puts its text into every agent session;
  `thread-events` and `turn-events` read what every agent does and says; `threads`
  drives agents; `http = ["https://*"]` reaches any host; `secrets` with a wide prefix
  reads many tokens. Ask for the narrowest you can.

## Remove a plugin

```sh
qcc plugin disable hello
rm -r "$data/plugins/hello" "$data/grants/hello.toml"
```

It leaves the list at the daemon's next start. Data it kept in `kv` and
`<data>/plugin-data/hello` stays unless you remove that too.

## More

qcc's repository is public: the plugin guide
<https://github.com/quantk/qcc/blob/v{qcc_version}/docs/plugins.md> (agent providers:
`provider-plugins.md` next to it), the contract
with every type and import `wit/plugin.wit`, and the bundled plugins in `plugins/` as
examples (`provider-echo`: views, commands, settings, a web view; `github`: HTTP and
secrets; `notify`: thread events and notifications; `orchestration`: threads and a
skill). Run `cargo doc --open` in your plugin for the SDK's documentation.
