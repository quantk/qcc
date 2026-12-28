# Using plugins

Almost everything beyond qcc's core is a plugin: the agents, git worktrees, notifications, GitHub
and GitLab. This page covers what comes bundled, installing a plugin, its permissions and settings,
and turning plugins on and off. To make one, see [Writing a plugin](plugins.md).

## Bundled plugins

| Plugin | What it adds |
| --- | --- |
| `provider-claude-code`, `provider-codex`, `provider-acp` (opencode), `provider-agy` (Antigravity), `provider-cursor`, `provider-dsh` (DeepSeek Harness) | the [agents](agents.md) |
| `provider-echo` | a test agent, hidden in the app until **Show example plugins** is on |
| `env-git-worktree` | [a git worktree per thread](projects-and-worktrees.md#worktree) |
| `orchestration` | [agents starting agents](orchestration.md#the-orchestration-plugin) |
| `memory` | [one memory for every agent](memory.md) |
| `secrets` | the skill for [secrets](secrets.md) |
| `desktop` | skills about [the app](settings.md#settings-kept-by-the-daemon), its [browser](browser.md), [terminals](terminal.md) and [charts](timeline.md#charts) |
| `notify` | [notifications](desktop.md#notifications) |
| `github`, `gitlab` | [pull](github.md) and [merge requests](gitlab.md) of a thread's branch; `gitlab` also lists [reviews](reviews.md) |
| `local-voice` | [voice input](timeline.md#voice-input) with speech models on this computer |
| `codex-transcribe` | [voice input](timeline.md#voice-input) through Codex |
| `plugin-dev` | the skill that teaches agents to write qcc plugins |

A plugin can add commands (run as `qcc <plugin> <command>` or from the app), skills, settings, and
screens, thread tabs and timeline items in the app. `qcc command list` shows the commands of all
plugins; in the app they are in the [palette and thread menu](desktop.md#plugin-commands).

## Installing and permissions

A third-party plugin is a `plugin.toml` and a built `plugin.wasm` in `<data>/plugins/<id>/`, where
`<data>` is the data directory `qcc daemon status` shows. Copy them there and enable it; the daemon
does not need a restart:

```sh
data=~/.local/share/qcc
mkdir -p "$data/plugins/hello"
cp plugin.toml "$data/plugins/hello/"
cp target/wasm32-wasip2/release/hello.wasm "$data/plugins/hello/plugin.wasm"
qcc plugin enable hello
```

Every capability of the host (storage, processes, threads, skills, secrets, HTTP and so on) is a
permission the manifest asks for. A third-party plugin is granted them by the file
`<data>/grants/<id>.toml`, in the format of the manifest's `[permissions]` section; without it the
plugin is loaded without permissions. Read the manifest before you grant. `qcc plugin list` and the
plugin's card in the app show what each one may do.

Bundled plugins get what they request, so their ids are reserved: the daemon puts each into
`<data>/plugins/<id>/` on every start and refuses any other directory whose manifest claims one.

To remove a plugin, disable it and delete its folder and grant.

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

In the app, each plugin's card in [Settings → Plugins](settings.md#plugins) has the switch.

## Plugin settings

A plugin can declare its own settings: text, a flag, a choice, an agent, a model, an effort, a
permission mode, the name of a [secret](secrets.md) or a list of rows. The daemon stores the values
(`plugins` in `settings.json`), checks them against the type and gives them to the plugin when it
starts and on every change. In the app the fields are in the plugin's card in Settings → Plugins. In
the CLI:

```sh
qcc plugin settings provider-echo          # fields, values and the defaults
qcc plugin set provider-echo greeting hi   # set a value
qcc plugin set provider-echo greeting      # restore the default
```
