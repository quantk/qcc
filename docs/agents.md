# Agents and sessions

qcc has no agent loop of its own. Real agent CLIs do the work, each through a provider plugin
(a bridge):

| Provider      | Agent                             | Tested with                  |
| ------------- | --------------------------------- | ---------------------------- |
| `claude-code` | `claude -p`, stream-json          | Claude Code 2.1.325, 2.1.332 |
| `opencode`    | `opencode acp` (shared ACP bridge) | opencode 1.19.4, 2.0.32      |
| `codex`       | `codex app-server`                | codex-cli 0.166.0            |
| `agy`         | `agy acp` (shared ACP bridge)      | Antigravity CLI 1.5.27       |
| `cursor`      | `agent acp` (shared ACP bridge)    | Cursor Agent / grok 2.0.25   |
| `dsh`         | `dsh --profile acp` (shared ACP bridge) | DeepSeek Harness 0.3.0-rc.5 |
| `echo`        | test agent, example plugin        | —                            |

Cursor continues a thread with ACP `session/resume` on the unified CLI (falling back to
`session/load` on the classic `cursor` channel). It does not offer `session/fork`.

`echo` is not a real agent. It repeats the text it receives, and on commands (`/slow`, `/ask`,
`/approve`, `/fail`, …) it imitates what real agents do. It is the daemon's test provider and an
example of a plugin with UI (the "Echo" and "Echo canvas" tabs on its threads). Its manifest marks
it `example = true`, and the app hides such plugins until **Show example plugins** is turned on in
the settings. In the CLI it is always available.

## Which agents are offered

An agent is offered for new threads when it is installed. Each provider names the program its
agent runs, and qcc looks for that program; until you choose otherwise, an agent is on exactly
when the program is found. A choice you make stays: an agent turned off is not offered however
installed it is, and one turned on stays listed, marked "not installed", while its program is
missing. Threads an agent already has open and work either way.

```sh
qcc provider list                              # each agent: on or off, where its program is, or how to install it
qcc settings provider codex --enabled off      # on, off, or auto (on when installed)
```

The programs are looked for anew every time the list is asked for, so an agent installed while
the daemon runs appears when you open the settings or the new-thread dialog, or press **Check
again**; nothing polls in the background.

The default agent of a new thread is the one you set (`qcc settings default-provider`, Settings →
General) while it is on and installed, and otherwise the first installed one. `--provider` names
an agent whether it is on or not; if its program is missing, the error says so and how to install
it. With no agent installed the new-thread dialog shows how to install one.

**Where programs are looked for.** A path set with `qcc settings program <name> <path>`, or else
the daemon's `PATH`, or else the folders of your home that agents and their runtimes are usually
installed in: `~/.local/bin`, `~/.npm-global/bin`, `~/.nix-profile/bin`,
`~/.local/state/nix/profile/bin`, `~/.bun/bin`, `~/.opencode/bin`, `~/.claude/local`,
`~/.volta/bin`, `~/.yarn/bin`, `~/.local/share/pnpm`, `~/.deno/bin` and `~/.cargo/bin` (on macOS
also `/opt/homebrew/bin` and `/usr/local/bin`). A daemon started by the desktop app does not read
your shell's startup files, so its `PATH` can lack what your terminal has. The folders a version
manager keeps per version (nvm, fnm, asdf, mise) are not searched: name the program with `qcc
settings program`, or put the manager's shim folder on the `PATH` of your desktop session.

## DeepSeek Harness

The `dsh` provider runs DeepSeek's agent through its Agent Client Protocol profile. Install `dsh`
(the `@deepseek-ai/dsh` package) so that qcc finds it in `PATH`, or name the file with
`qcc settings program dsh <path>`. The first start creates the `acp` profile in `~/.dsh`.

**Signing in.** Once, outside qcc, in either way:

- **A DeepSeek account:** run `dsh web` and sign in in its settings. The `acp` profile uses the
  same sign-in.
- **An API key:** save it in `dsh web` under Settings → Models, or give it to qcc with
  `qcc settings provider dsh --env DEEPSEEK_API_KEY=…`. That variable reaches sessions, but not
  the listing of models. A variable exported in your shell does not reach the agent.

With neither, a session starts and its first turn fails with dsh's own error and these two ways.
dsh's default model needs an API key: with an account and no key, qcc's sessions that name no
model run the account's first one.

**How qcc drives it.** Every start of dsh gets a patch of the profile (`--patch`) and a small
plugin, both written into the qcc plugin's data folder; your dsh configuration and profiles are
not edited. The plugin applies the thread's [permission mode](#permission-mode) to every agent of
the session, and picks the account's model as above. To list models qcc starts a session whose
history goes to a folder that is removed with it, so nothing is added to your dsh sessions.

**Skills.** The thread's qcc [skills](#skills) are in the catalog of dsh's own `skill` tool, next
to yours (`.dsh/skills`, `.agents/skills`), instead of being listed in the first message. Loading
one, or reading its file, is never asked about, in any mode. A skill of the same name in the
project wins over qcc's; qcc's wins over one in your home folder. A skill turned on in a running
session is in the catalog from your next message.

**Permission modes.** `DSH_PERMISSION_MODE` alone would not hold — a `permission.defaultPreset`
saved in dsh overrides it, and a resumed session keeps the mode it had — so qcc's plugin sets the
mode inside dsh:

| Mode           | dsh sandbox, approvals          | What runs without a question                              |
| -------------- | ------------------------------- | --------------------------------------------------------- |
| *(not set)*    | your dsh configuration          | what your configuration lets                              |
| `read-only`    | `read-only`, `never`            | reading and searching, the task list, sub-agents, one looking command at a time (below) |
| `ask`          | `workspace-write`, `ask`        | reading and searching, web search, the task list, sub-agents |
| `accept-edits` | `workspace-write`, `ask`        | also commands and edits inside the working directory, `web_fetch`, `workflow` |
| `full`         | `danger-full-access`, `never`   | everything                                                |

In `ask` and `accept-edits` anything else is asked about, MCP tools included; a command that asks
to leave the sandbox is asked about once. In `read-only` everything else is refused, and `bash`
runs only one of the commands that look (listed under [Permission mode](#permission-mode)) with no
second command, redirection or substitution. `auto` is not offered. Sub-agents never ask you: what
would need your approval is refused to them, so in `ask` they can only read.

**Limits of `ask` and `accept-edits`:** dsh's sandbox limits which files a command may write, not
the network or local sockets, so a command running without a question in `accept-edits` can reach
both.

**What dsh does not do over ACP:**

- Messages and thoughts arrive whole, not word by word.
- No steering (a message to a busy thread is queued), forks, compaction, slash commands or
  session titles; it asks no questions of its own.
- No token counts: qcc shows how full the context is, not what was spent. No breakdown of the
  context and no usage limits.
- A sub-agent shows as its call only, not its steps.
- It takes no images in a prompt: attached images reach it as paths of the files, which it can
  read.
- No status of MCP servers. A server it cannot reach would fail the whole session, so qcc starts
  the session without it and says so in the thread.

## Models

qcc asks the agent itself for the list of models instead of keeping its own: Claude Code answers
`initialize` in stream-json (the same list as in `/model`), Codex answers `model/list` in
`codex app-server`, opencode answers `opencode models --verbose` (1.x) or
`opencode api --standalone GET /api/model` (2.x, which has no `--verbose`; `--standalone` keeps it
from starting opencode's background service and leaving it running). Which one, qcc learns from
`opencode --version`, run before each listing. Antigravity answers `agy models`, whose
effort-suffixed entries are grouped by base model. DeepSeek Harness tells its models only in a
session, so qcc starts one, selects each model to learn its effort levels, and leaves no history
of it. The request costs nothing: no message is sent to
the agent, and the process exits right after the answer (or after 20 s, 60 s for DeepSeek Harness). The daemon remembers the
answer until `--refresh`.

Cursor is not listed this way. `agent models` prints ids the ACP session rejects, and the session
names its models only after it starts. Type the id the session uses, such as
`composer-2.5[fast=true]`.

```sh
qcc provider models claude-code [--refresh]   # ids for `thread spawn --model` and effort levels
```

In the app the model field is a searchable list. A model that is not in the list can be typed in
as is.

**The model a session runs.** A thread without a model of its own runs the agent's default. The
agent says which one once its session starts, and qcc keeps it in the thread (`session_model`,
`session_effort`): `qcc thread show` prints `model <name> (the agent's default)`, and the chip
beside the composer and the metrics name it instead of "default model". Claude Code says it in
`init` (the full name, also when the thread chose an alias such as `haiku`), Codex in its answer to
`thread/start` (with the effort) and when it moves a turn to another model (`model/rerouted`), an
ACP agent in its session's config options (`model` and `thought_level`, also when it changes them
itself). A level an ACP agent calls `default` is no level qcc can name, so the effort stays unsaid.
Choosing another agent, model or effort forgets what the old session said.

## Thread titles

A thread is named after its first message until a name comes from elsewhere. Agents that name
their conversations name the thread too: opencode titles a session after its first message (qcc
asks for it with ACP's `session/list` after each turn; opencode does not send it on its own).
Cursor names a session the same way. Any ACP agent that sends `session_info_update` with a `title`
does, and so does a name given in Codex
itself (`thread/name/updated`). Claude Code's own titles never leave its terminal UI. A name given
in qcc — `qcc thread rename`, the app's "Rename", `thread spawn --title`, a fork's name — is the
user's: the agent's names no longer replace it.

## Effort

Effort is how deeply the model thinks. Each model has its own levels, and the agent names them
itself: Claude Code reports `supportedEffortLevels` in the same `initialize` answer (passed with
the `--effort` flag); Codex reports `supportedReasoningEfforts` and `defaultReasoningEffort` in
`model/list` (passed as `model_reasoning_effort`); opencode lists a model's `variants` in its
model listing (set through the session's `thought_level` option over ACP, after the model);
Antigravity groups the effort levels from `agy models` and sets `thought_level` over ACP too;
DeepSeek Harness names them in the session (`reasoning_effort`, the same `thought_level` option).
opencode does not say which level is its default. Without an effort the agent works at its default
level; a level the agent does not offer for the model is reported as a warning in the thread and
the turn goes on at the agent's own level.

```sh
qcc thread spawn --provider codex --effort high --prompt "…"
qcc thread agent <thread-id> codex --effort low   # a different level between turns
qcc settings provider codex --effort medium       # the level for new threads of this agent
```

A child thread of the same agent inherits its parent's effort. In the app, effort is chosen next
to the model: in the new thread dialog, in the effort chip beside the composer, and in the
agent's settings. The list of levels depends on the selected model. A level the new model does not
know is reset to "default".

## Switching agent and model

Between turns a thread can be moved to another model, another effort or another agent:

```sh
qcc thread agent <thread-id> claude-code --model sonnet   # another model of the same agent
qcc thread agent <thread-id> codex                        # another agent, with its default model
```

The current session is released. With the next message the same agent resumes it with the new
model and effort.
A different agent cannot continue someone else's session, so it starts its own in the same
directory. As its first message it receives the thread's conversation (the latest messages, if the
conversation is long) and the user's new message. A [permission mode](#permission-mode) the new
agent does not support is reset to "default". In the app the agent and model chip beside the composer does the
same, and asks before it switches to another agent.

## Settings

The daemon keeps the settings (`<data>/settings.json`, readable only by its owner), so they apply
both in the app (the "Settings" screen) and in the CLI:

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
  `codex`, `opencode`, `git`, …). The setting only says which file stands behind a name. Without
  it the name is looked up as [above](#which-agents-are-offered). The settings screen shows which
  file will run, or why there is none.
- **Default agent, model, effort and permission mode** are filled into a new thread when they are
  not given (`thread spawn`, the new thread dialog).
- **Environment variables** are given to every session of this agent (an API key, a configuration
  directory). `LD_*`, `DYLD_*` and `QCC_*` cannot be set.

The same screen has the switch for showing example plugins, the interface scale, and the list of
plugins with their contributions and permissions, where each can be turned off or on
([Turning plugins on and off](plugins.md#turning-plugins-on-and-off)).

### Plugin settings

A plugin can declare its own settings: typed fields — text, a flag, a choice from a list, an
agent, a model of the agent from another field, an effort of that model, a permission mode, the
name of a [secret](secrets.md) (with whether it is set, and buttons to set it), a list of rows
(see [Writing a plugin](plugins.md#settings)). The daemon stores the values (`plugins` in `settings.json`) and checks them against the type. The
plugin receives them, with defaults filled in, when the daemon starts and on every change. In the
app the fields are drawn in the plugin's card on the "Settings" screen (a model field uses the
same list as when creating a thread). In the CLI:

```sh
qcc plugin settings provider-echo          # fields, values and the defaults
qcc plugin set provider-echo greeting hi   # set a value
qcc plugin set provider-echo greeting      # restore the default
```

## MCP servers

Servers configured in qcc are given to every new session of any agent, **in addition to** the
ones named in the agent's own configuration (`~/.claude.json`, `~/.codex/config.toml`, the opencode
config, `~/.gemini/config/mcp_config.json`, `~/.cursor/mcp.json`, `~/.grok/config.toml`). qcc manages only its own servers: it turns them on and
off for all agents and for a single thread (see [below](#turning-a-server-off-in-one-thread)).
Servers from the agent's config are shown with their status, but qcc does not toggle them; that is
done in the agent itself.

```sh
qcc mcp add docs --env TOKEN=… -- npx -y docs-mcp       # a program the agent talks to over stdio
qcc mcp add search --url https://…/mcp --header Authorization="Bearer …"   # an HTTP server
qcc mcp list                                            # what is configured and what is off
qcc mcp disable docs                                    # stays in the settings, but sessions do not get it
qcc mcp enable docs
qcc mcp remove search
```

A server name consists of Latin letters, digits, `_` and `-`. Bridges pass the servers the way the
agent accepts them: Claude Code through `--mcp-config`, Codex through an override of `mcp_servers`
in the thread's config, opencode, Antigravity, Cursor and DeepSeek Harness through `mcpServers` of
the ACP protocol. An ACP
agent that does not take HTTP servers gets each of them as a stdio server, `qcc mcp connect <name>`
(see [below](#stdio-for-agents-without-http)); without the daemon's socket in the session's
environment it is left out, with a warning in the timeline.

### Servers that sign in with OAuth

Many hosted MCP servers (Linear, GitHub's, Notion, …) want a token from an OAuth sign-in, as the
[MCP authorization spec](https://modelcontextprotocol.io/specification/2025-06-18/basic/authorization)
describes. An agent in a qcc session cannot sign in itself, and each agent would have to sign in on
its own anyway. So qcc signs in once, for every agent and every project, and puts itself between
the agents and the server:

```sh
qcc mcp add linear --url https://mcp.linear.app/mcp   # answers 401: marked to sign in
qcc mcp login linear                                  # opens the browser, waits for it to come back
qcc mcp list                                          # linear  https://…  [signed in]
qcc mcp logout linear
```

- **Which servers sign in.** `qcc mcp add --url` asks the server: one that answers an
  unauthenticated `initialize` with 401 gets `oauth` in its settings. `--oauth` and `--no-oauth`
  decide without asking, and `qcc mcp login` marks any HTTP server it is run for. The desktop app
  asks the same way when an HTTP server is added, and its form has a switch for it.
- **Signing in.** The daemon follows the server's 401 (`WWW-Authenticate: Bearer
  resource_metadata=…`) to its Protected Resource Metadata (RFC 9728), and that to the authorization
  server's metadata (RFC 8414 or OpenID Connect discovery, with the spec's fallbacks, and the
  2025-03-26 defaults for a server without metadata). It registers itself as a client (Dynamic Client
  Registration, RFC 7591) and signs in with the authorization code grant, PKCE (S256) and the
  `resource` parameter (RFC 8707), asking for the scopes the 401 or the metadata names. An
  authorization server that does not register clients needs one registered by hand:
  `qcc mcp add … --client-id ID [--client-secret-from SECRET] [--scopes "a b"]`, where `SECRET` is
  the name of a global [secret](secrets.md) holding the client's secret. Register it with the
  redirect URI `qcc mcp login` prints (the daemon's own, below), or, when the provider fixes the
  redirect URI itself, give qcc the one it issued with `--redirect-uri` (below).
- **How the client proves itself** at the token endpoint, for the code exchange and every refresh:
  `--token-auth-method client_secret_basic|client_secret_post|none` (the Client authentication field
  of the desktop app's form). Without it, a client without a secret sends only its `client_id`
  (`none`); a dynamically registered one goes the way its registration named; a client registered
  by hand with a secret sends it in a Basic `Authorization` header (`client_secret_basic`, the
  RFC 6749 default), or in the form (`client_secret_post`) when the server's metadata lists only
  that. Servers often list both while each client accepts one, so when the server refuses the
  client (`invalid_client`) qcc asks once more the other way, which is safe: the server checks the
  client before the code, so a refused try does not spend it. The way that worked is remembered
  and refreshes go it at once. A client refused both ways fails the sign-in with a message pointing
  to `--token-auth-method`; a method the settings fix is used alone, without the second try.
- **The browser comes back** to the daemon itself, on `http://127.0.0.1:<port>/oauth/callback`. The
  port is chosen once and kept in `<data>/mcp-proxy.json`, so a registered client's redirect URI stays
  right; when it is taken at a start, another is chosen and dynamically registered clients register
  again. A browser on another machine than the daemon (a remote daemon, a browser over SSH) cannot
  reach it: `qcc mcp login <name> --paste` prints the page and reads the address the browser ended on
  (it does not load; copy it from the address bar), or only the code. `--no-browser` prints the page
  without opening it and still waits.
- **A redirect URI of the provider's.** Some providers
  register a client by hand and fix its redirect URI, and their authorization server wants exactly
  that one. `--redirect-uri` (the Redirect URI field of the desktop app's form) makes qcc use it in
  the authorization request and in the code exchange:

  ```sh
  qcc mcp add vkusvill --url https://mcp.vkusvill.ru/mcp \
    --client-id <the issued id> --redirect-uri http://localhost:3000/callback
  qcc mcp login vkusvill
  ```

  When it is plain `http` to this machine (`localhost`, `127.0.0.1` or `[::1]`), the daemon listens
  on its port only while a sign-in waits (on both 127.0.0.1 and ::1 for `localhost`), answers only on
  its path and only to that sign-in, and stops once signed in, when a new sign-in to the server
  replaces it, or when the sign-in times out. A port another program holds fails the sign-in with a
  message saying so: free the port, or sign in with `--paste`, which does not listen. Any other
  redirect URI (`https`, another host) cannot be listened on: `qcc mcp login --paste` finishes the
  sign-in with the address the browser ends on, and `qcc mcp login` without it says so. The desktop
  app's sign-in dialog asks for the address right away there.
- **Tokens** (access, refresh, expiry and the client registration) are kept where
  [secrets](secrets.md#where-the-values-are-kept) are, under the key `mcp/<server>`: the system
  keyring, or the private values file. They are never logged, never in the protocol, and agents
  never see them. The daemon refreshes a token a minute before it runs out (and up to five minutes
  ahead while nothing uses it), and when the server answers 401. A refresh the authorization server
  refuses makes the sign-in **expired**; a server never signed in or signed out is **not signed in**;
  `qcc mcp list` and `mcp.status` say which. Signing in is global: one account per server, for all
  projects.

**The proxy.** The daemon listens on the same port of 127.0.0.1 for `/mcp/<server>`. A session gets
a server that signs in as `http://127.0.0.1:<port>/mcp/<server>` with an `Authorization: Bearer`
token of the proxy's own, made for its thread (a MAC of the thread's id under a key that lives as
long as the daemon): another program on the machine without the token is refused. The proxy
forwards each request as it is — method, body, query, `Mcp-Session-Id`, `MCP-Protocol-Version`,
`Last-Event-ID` and the other headers, minus those about the connection — adds the server's own
headers, puts the server's token in `Authorization`, and streams the answer back as it comes (an SSE
stream is never gathered first). A 401 from the server gets the token refreshed and the request sent
once more. The server's `WWW-Authenticate` is not passed on, so an agent never starts a sign-in of
its own. Requests with a `Host` other than the loopback names are refused.

**What threads see.** Until qcc is signed in, sessions do not get the server, and each thread with
a session shows it as needing sign-in, with the hint `qcc mcp login <name>`. After the sign-in the
server reaches running sessions the way any change does (see
[below](#changes-reach-running-sessions)): at once for Claude Code, after the turn for Codex,
opencode, Antigravity, Cursor and DeepSeek Harness; the same when a sign-in expires or is signed out.

### Stdio for agents without HTTP

`qcc mcp connect <name>` is an MCP server over stdio made of an HTTP one: every line it reads is a
JSON-RPC message it POSTs to the server through the daemon's proxy, and what comes back — a JSON
answer, the events of an SSE stream, the messages the server sends on its own GET stream — it writes
out a message per line. Run inside a thread it goes in as that thread. It works for every HTTP server
set up in qcc, signing in or not.

### Changes reach running sessions

A change of the settings — a server added, replaced, turned on or off, removed — reaches every
thread that is running, not only the sessions started after it. Each thread gets the servers that
are on in the settings minus those it keeps off (see [below](#turning-a-server-off-in-one-thread)).
How the change gets into a running session depends on the agent:

- **Claude Code** takes it at once, even in the middle of a turn: the bridge replaces qcc's servers
  of the session with the `mcp_set_servers` request. A new server connects, a removed one is shut
  down and leaves the status list, one set up anew (`qcc mcp add` with the same name) connects
  again with its new configuration. The servers of Claude Code's own configuration stay as they
  are.
- **Codex, opencode, Antigravity, Cursor and DeepSeek Harness** cannot change the servers of a running
  session. qcc releases
  their session as soon as the current turn ends, and the next message continues it (`resume`) with
  the new servers. A thread without a session gets them when its next session starts.

A provider tells qcc that it can do the former with the `mcp_live` capability (see
`qcc plugin list`).

### Status

The agent reports how each MCP server of its session is doing, including the servers from its own
config: connecting, ready, failed (with the reason) or waiting for sign-in. The status is stored in
the thread and shown in `qcc thread show` (the `mcp` lines), in the app (see
[MCP servers](desktop.md#mcp-servers) in the desktop docs) and in `thread.mcp_servers` of the
protocol. Claude Code is asked right after the session starts, before the first turn (once a second
while servers are connecting, and again after every turn). Codex reports server startup by itself.
opencode, Antigravity, Cursor and DeepSeek Harness do not report status. A new session starts the list over.

### Turning a server off in one thread

A new thread gets every qcc server that is on in the settings. It can be turned off in a single
thread: there it stays off, while other threads and the children of this thread keep it.

```sh
qcc thread mcp <id>                  # the session's servers (the agent's own too, with status) and what is off
qcc thread mcp <id> --off docs
qcc thread mcp <id> --on docs
```

A server kept off is not given to the agent at all. The switch reaches a running session the same
way a change of the settings does (see [above](#changes-reach-running-sessions)): Claude Code drops
or connects the server at once, Codex, opencode, Antigravity, Cursor and DeepSeek Harness get the
change in the session that continues after the current turn.

## Permission mode

A thread has a mode that qcc passes to the agent: `--permission-mode` on `thread spawn`, later
`qcc thread mode <id> <mode>`. In the app it is the permission mode chip beside the composer, locked
while a turn runs.

| Mode           | Meaning                                                              |
| -------------- | -------------------------------------------------------------------- |
| *(not set)*    | the agent's own configuration decides; qcc changes nothing           |
| `read-only`    | the agent only reads and looks; what would change something is refused, and nobody is asked |
| `ask`          | everything the agent wants approved is asked of the user             |
| `accept-edits` | file edits in the working directory go through; everything else is a question |
| `auto`         | the provider's own automatic reviewer decides; the user is not asked |
| `full`         | nothing is asked, no sandbox                                         |

How the mode reaches the agent: Claude Code gets the `--permission-mode` flag; Codex gets the
sandbox, the approval policy and the reviewer (`user` or `auto_review`) in `thread/start`; for ACP
agents the bridge answers permission requests, and the agent's own rules decide what it asks
about. A provider declares the modes it supports, see `qcc plugin list`.

opencode offers only `ask` and `full` (and its own configuration, with no mode set). It allows
almost everything by default and would have nothing to ask, so qcc gives it permission rules in
`OPENCODE_CONFIG_CONTENT`, which opencode merges over its configuration files; the rest of your
configuration stays. If you set `OPENCODE_CONFIG_CONTENT` for opencode in qcc's settings
(`env`), qcc keeps it and puts its rules in: `permission`, and `permission` of the `general` and
`explore` agents.

- **`ask`**: file edits, commands, web fetches, files outside the project and any other tool are
  asked about (`session/request_permission`); reading, searching, the task list and the looking
  commands listed below go through, `.env` files are asked about. Only opencode's own `general`
  and `explore` sub-agents run (`task`, `subagent` in 2.0); others are refused. On opencode 2.0
  sub-agents work under the same rules and their questions come to you under their call. Before
  2.0 opencode never passed a sub-agent's permission request on and the turn hung, so there they
  may only look. The rules are set before the agent starts and tells its version, so qcc uses the
  version it last learned (from `opencode --version` before a model listing, or from an earlier
  session's handshake); until it knows one, sub-agents may only look. A refusal reaches the agent,
  which usually stops there; opencode 2.0 ends the turn, which shows as interrupted.
- **`full`**: everything is allowed, outside the project too, so nothing is asked; should a
  request come anyway, the bridge allows it once.

Rules are matched in their order and the last match wins. qcc's rules name the tools, so a rule
of yours for one of them gives way; a rule of yours for a tool qcc does not name may still hold.

Antigravity (`agy`) offers `ask`, `accept-edits` and `full` (and its own configuration, with no
mode set); it does not offer `read-only` or `auto`. `ask` and `accept-edits` set the session's
ACP `mode` config option (`default` and `accept-edits`), while `full` passes
`--dangerously-skip-permissions` and auto-approves any permission request in the bridge.

Cursor (`agent`) offers `ask` and `full` (and its own configuration, with no mode set). It does
not offer `read-only`, `accept-edits` or `auto`. Sessions start in its default agent mode. Every
session passes `--trust`, because classic Cursor Agent refuses `session/new` in a workspace it has
not been told to trust. `--trust` trusts project rules, skills, hooks and MCP servers in the
working directory, so qcc prints a warning in the timeline when a session starts. `full` adds
`--force`, and the bridge approves any permission request that still arrives.

A thread keeps a mode an agent no longer offers (opencode once had `read-only` and
`accept-edits`). When its session starts it moves to the nearest stricter mode the agent has
(`accept-edits` becomes `ask`, which shows in the thread); a mode with nothing stricter
(`read-only` for opencode) stops the start with an error until you pick another one. A default
mode in the agent's settings or an automation's mode is carried over the same way.

`opencode acp` 1.x also runs opencode's HTTP server on `127.0.0.1` (port 4096, or a random one
when that is taken), which can run anything the agent can. qcc starts every opencode session with a
random `OPENCODE_SERVER_PASSWORD`, so other programs on the machine get `401`. opencode 2.0 runs a
server of its own for each `opencode acp` (`serve --stdio`, a random port, a random password), which
exits with it.

`read-only` is the strictest mode, so any thread may start a child in it. A provider declares it
only when it can enforce it, not just tell the agent:

- **Claude Code**: `--permission-mode dontAsk` with only the tools that read (`Read`, `Grep`,
  `Glob`) and `Bash` limited to commands that look (`git diff`, `git log`, `git show`,
  `git status`, `git blame`, `git ls-files`, `qcc thread diff`, `qcc thread changes`,
  `qcc thread show`, `qcc comment list`, `ls`, and the [`qcc memory`](memory.md) commands but
  `export`), and `--restricted`, so that allow rules in the
  user's settings files cannot loosen it. Anything else is refused without a prompt; should a
  prompt come anyway, the bridge refuses it.
- **Codex**: the `read-only` sandbox with the approval policy `never`. A command that writes fails
  in the sandbox. The sandbox also keeps `qcc` from reaching the daemon's socket, so a Codex
  session in this mode reads changes with git and cannot save to [memory](memory.md).
- **DeepSeek Harness**: its `read-only` sandbox with approvals `never`, set inside dsh by qcc's
  plugin, which also refuses every tool that does more than read and every command but the ones
  above (see [DeepSeek Harness](#deepseek-harness)).
- **opencode** does not offer `read-only`.
- **Antigravity (`agy`)** does not offer `read-only`.
- **Cursor (`agent`)** does not offer `read-only`.

Known limits: a command that looks may still take an option that writes (`git diff
--output=<file>`); Claude Code's allow rules match by prefix and cannot tell. Requests addressed to the user arrive in the timeline and are closed with
`qcc interaction resolve`.

Claude Code's questions (`AskUserQuestion`, up to four in one call) are not a permission request.
The bridge asks all of a call's questions at once, as one request: each with its short header, its
options (label, description and, if the agent gave one, a preview), whether several options may be
chosen, and room for an answer of one's own. They are answered together, in the app's question card
or with `qcc interaction resolve … --answer` once per question. Claude Code gets the answers keyed by
question text; several choices, and one's own words after them, are joined by ", " as Claude Code
joins them itself. Cancelling, or a turn ending first, refuses the whole call, and the agent is told
that nobody answered.

Codex asks the same way with its `request_user_input` tool (in plan mode): its questions become one
request, a question without options takes only words, and the answers go back by question id as
Codex's own UI gives them (the chosen label, then one's own words as `user_note: …`). opencode,
Antigravity and DeepSeek Harness have no tool that asks the user; qcc does not support Cursor's custom question and plan
requests.

## Messages during a turn

By default `qcc thread send` to a busy thread puts the message **in the queue**: it goes out as a
separate turn when the current one ends. With `--steer` the message is **mixed into the running
turn** (Claude Code, Codex). If the provider cannot do that (opencode, Antigravity, Cursor, DeepSeek
Harness), the message is
queued. The queue is stored in the journal and survives a daemon restart. `qcc thread stop` clears
it, and `qcc thread unqueue <thread-id> <queue-id>` takes one message back (the id is printed by
`thread send --json`).

In the app, while the agent is working, the send button becomes **Queue** or **Steer**: what Enter
does then (Alt+Enter does the other thing). The chevron attached to it picks which, at any time, also
before a turn starts, and the choice is remembered. Queued messages are shown
above the composer; each one can be mixed into the running turn ("Steer now"), returned to the
composer for editing, or deleted. Agents without steer have no chevron: the button only queues.

## New conversation and compaction

```sh
qcc thread reset <thread-id>              # start the conversation over in the same thread
qcc thread compact <thread-id> [--follow] # ask the agent to compact its context
```

**New conversation** (`thread reset`): the next message starts a new agent session instead of
continuing the old one. Nothing is deleted. Earlier conversations stay in the journal and in the
timeline (in the app they are collapsed above the "A new conversation" divider), while the thread
transcript — for `handoff`, `review`, `thread wait` and switching agents — starts with the latest
conversation. A reset is rejected while a turn is running.

**Context compaction** (`thread compact`): the agent summarizes the conversation itself and
continues from the summary. This is a provider capability (`compact` in `qcc plugin list`): Claude
Code, opencode and Antigravity receive `/compact` (opencode and Antigravity as an ACP prompt; ACP
has no request for it), Codex receives `thread/compact/start`. Compaction runs as a separate turn
without a user message and ends with a note in the timeline saying how many tokens there were before
and after (if the agent says). Compaction the agent does by itself when the context is full is
marked the same way. A thread without a live session first resumes it. In the app these are the
"Compact the context" and "Start a new conversation" items in the thread menu.

## Task list

Agents keep a list of what they are going to do and tick it off as they go. qcc shows the latest
list of each thread:

| Agent       | What the list is                                   |
| ----------- | -------------------------------------------------- |
| Claude Code | its task tools (`TaskCreate`, `TaskUpdate`, `TaskList`), or `TodoWrite` |
| Codex       | its plan (`update_plan`, `turn/plan/updated`)      |
| opencode    | its `todowrite` tool, before 2.0 (2.0 has none; any ACP agent's `plan` updates too) |
| Antigravity | ACP `plan` updates                                 |
| Cursor      | ACP `plan` updates                                 |
| DeepSeek Harness | its `todo_write` tool                         |
| echo        | `/todo [x] done; [~] in progress; to do` sets one  |

Each entry is to do, in progress or done. An entry in progress may also say what it is doing
(Claude Code's `activeForm`, `Running the tests`): that is what the thread's activity line shows.
What else an agent says about an entry (an ACP entry's priority, Codex's explanation of a change,
a Claude task's description) is left out. Every time the
agent changes the list, the timeline gets an item with the whole list as it then stood, and the
thread keeps the latest one that went through (a call that was refused or failed changes nothing):
`qcc thread show` lists it under `todos`, and `--json` has it as the thread's `todos`. A new
conversation (`thread reset`) starts with no list. Codex's proposed plan in plan mode is not a task
list: it stays a plan item of text. A list a Claude Code sub-agent keeps is its own: its calls are
shown as plain tool calls among its steps and leave the thread's list alone.

**Claude 5 models keep no task list by default.** Claude Code (2.1.332) gives its task tools
(`TaskCreate`, `TaskUpdate`, `TaskList`, `TaskGet`) only to older models — Claude 3, and Claude 4
models before Opus 4.7, Sonnet 4.6 and Haiku 4.5 — and to models it does not know; for the Claude
5 family they are off on purpose, in the interactive mode too. With those models a thread shows no
task list unless you ask for the tools:

- in the app: Settings → Plugins → Claude Code → **Task list tools**;
- in the CLI: `qcc plugin set provider-claude-code todo-tools true` (`qcc plugin set
  provider-claude-code todo-tools` puts the default, off, back).

With it on, qcc starts Claude Code with `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`, unless the provider's
environment in `qcc settings` sets that variable itself, which then decides. The setting takes
effect for sessions started afterwards: a running session keeps the tools it started with. Older
models have the tools, or `TodoWrite`, without it.

The task tools change one task per call, so the provider follows the list and reports it whole
after each change. Claude Code keeps the tasks with
its session, and so does the provider: it saves the list of each session in its key-value store
(the `kv` permission), and a resumed session — after a restart of the agent or of the daemon — or a
fork goes on from it. When the provider cannot follow a call (an update of a task it never heard
of, say, from before qcc kept the list) it leaves the list as it was rather than guess; the next
`TaskList` the agent makes sets the whole list again.

## Background waits

An agent can end its turn with work still pending: a command it left running, a monitor, a
sub-agent in the background, a timer it set to wake itself. When one of them fires, the agent
starts a turn on its own. Until then the thread looks idle, so qcc shows what it waits on:

| Agent       | What it waits on                                                              |
| ----------- | ----------------------------------------------------------------------------- |
| Claude Code | `Bash` with `run_in_background`, `Monitor`, `Agent` with `run_in_background`, `ScheduleWakeup`, `CronCreate` |
| Codex       | its sleep tool, while it sleeps within a turn; commands it left running, though it does not come back for them |
| opencode    | nothing: ACP has no background work                                           |
| Antigravity | nothing: ACP has no background work                                           |
| Cursor      | nothing: ACP has no background work                                           |
| DeepSeek Harness | nothing: ACP has no background work                                      |
| echo        | `/wake <seconds> <text>` sets a wakeup that starts a turn saying `<text>`     |

Each wait has a kind (command, monitor, sub-agent, timer, scheduled prompt), a label in the agent's
words (the command's description, the prompt a timer brings back) and, when the agent says, when it
fires: a wakeup's time, a scheduled prompt's next run, the time a monitor gives up at the latest
(five minutes unless the agent asks for longer; a persistent monitor has no end). A recurring
prompt also says how often (`every minute`). `qcc thread show` lists them under `waits` with the
time to go, `qcc thread list` adds `(waits on timer, command)` to the thread's line, and `--json`
has them as the thread's `waits`.

What ends a wait:

- Claude Code lists its background tasks whole each time one starts or ends (`system` messages of
  subtype `background_tasks_changed`); a command that finished, a monitor whose stream ended or
  timed out, a sub-agent that is done and a task stopped with `TaskStop` all leave the list. A
  wakeup ends when it fires (a `command_lifecycle` message opens the turn it brings) or when the
  agent calls it off; there is one at a time. A scheduled prompt goes with `CronDelete`, and
  `CronList` sets the whole list again. When a prompt fires Claude Code does not say which one:
  qcc takes the one that was due first. A one-off prompt is then done; a recurring one stays, but
  when it fires next Claude Code does not say, so its time is left out.
- Codex's sleep ends when its item completes or its turn ends.
- Every wait belongs to the agent's process: when the session ends (the thread is stopped, the
  agent exits or fails, the daemon restarts), its waits are gone, and so are they in qcc. A
  background sub-agent's own steps between turns go under its call in the timeline (see
  [Sub-agents](#sub-agents)); the agent hears how it went and says so in the turn that follows.

Codex does not start a turn when a command it left running ends, so that command is shown but does
not count as something the thread waits on: a development server left running does not keep the
thread from being done, for `qcc thread wait` and for the parent alike. `qcc thread list` says
`(left running: command)` instead of `waits on`.

## Stopping one task

You can stop one thing the agent runs and leave the rest of its work alone: in the app
([what it looks like](desktop.md#stopping-what-an-agent-runs)) or with
`qcc thread stop-task <thread> <task>`; without a task it lists what runs, and `--all` stops
everything that can be stopped.

| Agent       | What can be stopped                                                           |
| ----------- | ----------------------------------------------------------------------------- |
| Claude Code | commands, in the background and, from some 3 seconds in, within a turn; monitors; sub-agents. Not timers and scheduled prompts |
| Codex       | commands, within a turn and left running                                      |
| opencode, Antigravity, Cursor, DeepSeek Harness | nothing: ACP has no way to stop less than the turn |
| echo        | `/run`, `/run-bg`, `/serve`, `/subagent-bg`                                   |

- A task is **stopping** until the agent confirms that it ended. If the agent refuses, or says
  nothing for 15 seconds, the task is shown as running again and you are told why.
- Stopping a command within a turn does not end the turn: the agent sees the command fail and goes
  on.
- The agent is not started because a task was stopped. qcc adds a note to the next message it gets,
  whoever sends it: what the user stopped, and that it should not be started again unless the user
  asks. `--tell`, or **Tell agent now** in the app, sends that as a message of its own, once the
  agent is at rest. (Claude Code itself starts a turn when a background *sub-agent* of its was
  stopped.)
- Stopping a `qcc thread wait` the agent runs stops only the waiting; the threads go on working,
  and the agent is told so.

## Output while a command runs

qcc shows what a command prints as it prints it, in the app and to any client that follows the
thread, as far as the agent tells:

| Agent       | While a command runs                                                             |
| ----------- | -------------------------------------------------------------------------------- |
| Codex       | what it prints, also after the turn ended and left it running                     |
| opencode    | what it prints                                                                   |
| Antigravity | what it prints, if the agent says                                                |
| Cursor      | what it prints, if the agent says                                                |
| DeepSeek Harness | only when the command ends                                                  |
| Claude Code | what it prints, from some 3 seconds in; commands in the background and monitors at once |
| echo        | `/run <ms> <n> <command>` and `/run-bg …` print a line every `<ms>`              |

The daemon keeps the last 64 KiB or so of each running command in memory and sends new output to
clients a few times a second at most, so a chatty command costs neither the disk nor the
connection. A client that opens the thread halfway gets what was kept. The journal gets the output
once, when the command ends; output of a command cut off by the end of its session or of the daemon
is what the agent said last.

A command the agent leaves running stays open in the timeline past its turn, and what it prints goes
under it. So does a monitor of Claude Code.

Claude Code does not send the output itself: it has each command write to a file of its own in the
temporary folder (`claude-<uid>/<directory>/<session>/tasks/<task>.output`), and qcc reads what is
added to that file, up to three times a second. Its plugin may read those files and nothing else
there, never through a link and never another user's (the `output-files`
[permission](plugins.md#commands-skills-and-threads)). With a file it cannot find (the user set another temporary
folder for the agent only, say) the command shows its output when it ends, as before.

## Sub-agents

An agent can hand part of its work to a sub-agent of its own: Claude Code's `Agent` tool, Codex's
multi-agent `spawn_agent`, opencode's `task` tool (`subagent` in 2.0). The sub-agent's steps — what it thought, read,
ran and said — are not the thread's: in the timeline they go under the call that runs it instead
of between the thread's own items. Each step is an item of the timeline like any other, with a
`parent`: the id of that call. The call itself is a tool item with `subagent` (its short task, its
kind such as `Explore`, its prompt and, for one in the background, the id of its wait), and its
output is what the sub-agent reported back.

| Agent       | What qcc sees of a sub-agent                                                   |
| ----------- | ------------------------------------------------------------------------------ |
| Claude Code | every step, as it finishes (its messages come whole, not streamed), also of one in the background after its turn ended |
| Codex       | every step, streamed: a sub-agent is a thread of its own on the same connection |
| opencode    | 2.0: every step, streamed, with its calls counted: opencode sends them in the thread's session. 1.x: only the call and its result, as ACP does not report the session a task runs in |
| Antigravity | only the tool call and its result, as ACP does not report a sub-agent's session |
| Cursor      | only the tool call and its result, as ACP does not report a sub-agent's session |
| DeepSeek Harness | only the call that starts it, for the same reason                          |
| echo        | `/subagent <task>` runs one; `/subagent-bg <ms> <task>` one in the background, a step every `<ms>` |

How a sub-agent reports back depends on the agent. A Claude Code sub-agent either ends with its
report in words, or — in the `auto` permission mode — hands it back with its `SubagentHandback`
tool, and the result of the `Agent` call only says where the report went. Either way the call's
output in qcc is the report itself, without the frame and the ids Claude Code puts around it for
the model, and the hand-back is no step of its own. A report that auto mode's review flagged comes
with its warning above it; one it withheld is not shown. Claude Code also counts what a sub-agent
spent — tokens, tool calls, time — and the call's `subagent` has it as `tokens`, `tool_uses` and
`duration_ms` once the sub-agent is done. Codex's sub-agent's call has its final answer as the
output.

A step belongs to the turn of the call that runs it, even when it comes later. A sub-agent in the
background (Claude Code's `Agent` with `run_in_background`) goes on after its call returned and
after its turn ended: its steps still come, under the call, while the thread is idle or busy with
another turn, and the thread [waits](#background-waits) on it until it is done. Its call returns
before it reports, so its report — handed back or in words — is its last step under the call, and
what it spent is not known to the call. When it is done,
what it left running is settled as interrupted; so is whatever is still open when the session
ends. A sub-agent's steps do not change the thread's task list, and one in the background does not
change what the thread was last doing.

`qcc thread show` prints a sub-agent's start, `[agent] Explore: Find the config loader (started)`,
its steps set off under it with `  | `, and then the call with what it spent
(`(20666 tokens, 1 tool call, 3.1s)`) and the sub-agent's report. In
`thread events --json` each step has its `parent`. The app folds a sub-agent into one card; see
[Thread](desktop.md#thread) in the desktop docs.

Claude Code also keeps a full log of each sub-agent in its own files
(`~/.claude/projects/<project>/<session>/subagents/`). qcc does not read them: what Claude Code
sends over stream-json is the same log, the sub-agent's prompt included.

## Forking a thread

```sh
qcc thread turns <thread-id>                            # the ended turns, numbered, and which can be forked from
qcc thread fork <thread-id> [<turn>] [--prompt '…']     # a new thread that goes on from that turn [default: the latest]
qcc thread fork <thread-id> 2 --env git-worktree        # …in a worktree of its own
qcc thread fork <thread-id> 2 --same-dir                # …in the thread's own directory
qcc thread fork <thread-id> 2 --files                   # …in a new worktree with the files as they were after turn 2
```

A fork is a new thread whose agent goes on from the end of a turn: it knows the conversation up
to there and nothing after. The thread it came from is left as it is, its agent session too. The
agent makes the fork itself, from its own session, so the fork has everything the agent had at
that point (tool calls and their output included), not a retelling:

| Agent       | Forks from              | How                                                              |
| ----------- | ----------------------- | ---------------------------------------------------------------- |
| Claude Code | any turn                | `--resume <session> --resume-session-at <message> --fork-session` |
| Codex       | any turn                | `thread/fork` with `lastTurnId`                                  |
| opencode    | only its latest turn    | ACP `session/fork`, which copies the whole session               |
| Antigravity | only its latest turn    | ACP `session/fork`, which copies the whole session               |
| Cursor      | cannot                  | ACP has no `session/fork`                                        |
| DeepSeek Harness | cannot             | it does not fork over ACP                                        |

Without `--files` only the conversation is forked: the files are as they are now. A fork works in the thread's own
directory, or in a new worktree from the current commit there (`--env git-worktree`); a thread
that has a worktree of its own gets one for its fork by default, since two agents in one
directory step on each other's files. What is not committed in the thread's directory yet does
not go into the new worktree. The fork keeps the thread's agent, model, effort, permission mode,
skills and project, and stands beside it (under the same parent, if any), not under it. Its
`thread show` says `forked from thread … at turn …`, and its transcript (`thread wait`, handoff,
another agent taking over) starts with the conversation it was forked from.

### Going back to the files of a turn

Before each turn but the first, the thread's environment saves its files as a **checkpoint**, so
a fork can start with the files as they stood after any earlier turn, and a
[rewind](#rewinding-a-thread) can put them back in the thread's own directory: `qcc thread fork <id> <turn>
--files`, or **Restore the files as they were after this reply** in the app's fork dialog.
`thread turns` shows which turns have one (`files: checkpoint …`); for the latest turn, while no
turn runs, the files as they are now are saved when the fork is made.

- Checkpoints are saved by `git-worktree`: for a thread in a worktree of its own, and for a thread
  working right in a git checkout. Everything git does not ignore is saved — committed,
  uncommitted, staged or not, new files — as a commit on top of the commit checked out then. It is
  made with a copy of the index and kept by a ref `refs/qcc/checkpoints/<thread>/<commit>`: your
  branches, index and files are left alone, and nothing is pushed unless you push those refs. The
  latest 100 checkpoints of a thread are kept. If the untracked files take more than 100 MiB, or the
  directory is not a git checkout with a commit, no checkpoint is saved and the turn goes on. The
  plugin's setting **Checkpoints before turns** turns saving off.
- A fork with `--files` always gets a new worktree, on a new branch from the commit the
  checkpoint was saved on, with the rest as uncommitted changes and new files untracked, as they
  were. The thread it came from, its directory and whatever you or other threads changed there
  are left as they are; nothing is overwritten. To bring the fork's work back, use `thread deliver`
  like for any worktree.
- Only the files go back. What the agent did outside them — commands it ran, commits it pushed,
  messages it sent — stays done, and so do files git ignores.
- A checkpoint holds the files as they were when the next turn started, so it includes what you
  changed between the turns.

`thread turns` says why a turn cannot be forked from: an agent that cannot fork (Cursor, DeepSeek
Harness), earlier turns of ACP agents that fork only the latest turn (opencode, Antigravity), or a
turn without a point to fork from — turns made before qcc
could fork, or a turn in which the agent said nothing. Claude Code's `--resume-session-at` is not
in its `--help`; should a later version drop it, the fork fails with Claude's error rather than
starting without the conversation.

## Rewinding a thread

When an agent went the wrong way, take the thread itself back to an earlier reply instead of
forking it: the same thread goes on from there, in the same directory.

```sh
qcc thread rewind <thread-id> <turn> [--files] [--dry-run]   # turn: its number in `thread turns`, or its id
qcc thread rewind <thread-id> --undo [--dry-run]
```

In the app: **Rewind here** beside a reply (shown on hover, next to the copy button and the **…**
menu, where **Rewind the thread to here…** is too). The dialog says how many turns the agent
forgets and, when a checkpoint holds the files as they stood after that reply, lists every file
that would be overwritten, deleted or brought back, with a box to put the files back too.

- **The conversation.** The thread's next session is made from the session of that turn at its
  end, the way a fork's is (`--resume-session-at` for Claude Code), so the agent knows the
  conversation up to that reply and nothing after. The live session, if any, is released first.
  The later turns stay in the timeline: a **Rewound to turn N** mark folds them (**Show the
  rewound turns** brings them back, dimmed), and `thread turns` marks them `rewound`; the
  transcript and the conversation told to a new agent leave them out. A rewound turn can be gone
  back to as well: its session is still there.
- **The files** (`--files`, or the box). The files of the thread's directory are put back from the
  checkpoint saved before the next turn (see [Going back to the files of a
  turn](#going-back-to-the-files-of-a-turn)): files it holds are written, files it does not are
  deleted. Before anything is written, the files as they are now — whatever you changed since the
  reply included — are saved as a checkpoint of their own. All or nothing: if the files cannot all
  be put back, nothing changes. Files git ignores and anything outside the git checkout are not
  touched; nor are your branches, commits, `HEAD` or staged changes (what was staged stays staged,
  so `git status` may show it against the restored file). The latest reply has no checkpoint after
  it, so only the conversation can go back to it.
- **Undo.** Until the next turn starts, **Undo rewind** on the mark (or `--undo`) puts the
  conversation back where it was and, if the rewind put the files back, the files too, from the
  checkpoint saved just before. After a turn, the saved files are still in that checkpoint: `qcc
  thread events` prints it on the rewind's line, and a fork with the files can start from it.
- **When it is refused.** While a turn runs or the thread waits for an answer (stop it first);
  when the files are asked for and another thread is working in the same git checkout; for an agent
  that cannot fork (Cursor, DeepSeek Harness; opencode and Antigravity only to their latest reply); for a reply
  from before the conversation was started afresh, before the thread moved into a worktree, or by
  another agent than the thread has now — fork from it instead. Other threads in the same
  checkout (not those of another worktree, or of a repository around this one) that are idle are
  named in the dialog, a few at a time: their agents will find the files changed.
- Plugins see the thread as before: its branch, directory and worktree stay; only the files in it
  change.

## What the context is made of

```sh
qcc thread context <thread-id> [--json]   # how full the window is, and its parts
```

Every provider knows how full the context window is (`context_used`/`context_window` in the thread
projection). The breakdown into parts — system prompt, system tools, MCP tools, memory files,
skills, agents, messages, autocompact buffer, free space — comes from a provider with the
`context_usage` capability (visible in `qcc plugin list`). Currently that is Claude Code: after
every turn and when the session starts, the bridge sends it the `get_context_usage` control request
(the same thing `/context` shows; the model is not called). The breakdown arrives in the timeline
as a `context/usage` event, together with the contents of the large parts (which memory files, MCP
tools and skills take how much). The thread projection keeps only the parts (`context`). opencode
tells the window size with its usage reports; a new session takes it from `limit.context` in
its model listing already when it starts (once the models were listed, see
[Attachments](#attachments)), so the window is known before the first turn. Parts
marked "deferred" are known to the agent but not loaded into the window. Codex, opencode,
Antigravity and Cursor do not give a breakdown. For them the app shows an estimate from the usage reports (the
smallest request in a conversation is its beginning: the system prompt, tools and the first
message; the rest is the conversation), clearly marked "estimate".

ACP agents report the tokens of a turn with its prompt's response; thought tokens count as output.
opencode before 2.0 reports only the turn's last model request there, so after each of its turns
qcc reads what the whole session spent with `opencode export <session>` (in the background, about
half a second) and counts that; if the export fails, the last request counts. A thread forked
from an opencode 1.x session counts the conversation it was forked from too.

## Subscription usage limits

```sh
qcc provider limits [<provider>] [--refresh] [--json]
```

```
claude-code (max)  as of 3m ago
  5-hour                 42%  resets in 2h 10m
  Weekly                 44%  resets in 6h 40m
  Weekly · Fable         26%  resets in 6h 40m
codex (prolite)  as of 3m ago
  Weekly                  4%  resets in 1d 12h
```

Claude and ChatGPT subscriptions limit how much an agent may do in a 5-hour window and in a week
(and, on some plans, per model). These limits belong to the account an agent signs in with, not to
a thread: every thread of the provider spends the same allowance. So qcc keeps them per provider —
the latest report and when it came — in its database, where they survive a restart of the daemon.
Each window has a stable id, a label (`5-hour`, `Weekly`), a scope when it covers one model only,
the share spent in percent, when it starts over (`resets_at`, milliseconds since the epoch), its
length and, when the agent says, a status (`allowed`, `warning`, `exceeded`).

Where the numbers come from (the `rate_limits` capability, visible in `qcc plugin list`):

- **Claude Code.** When a session starts, the bridge sends the `get_usage` control request (what
  `/usage` shows, read from the claude.ai usage endpoint; the model is not called): the plan, the
  5-hour and weekly windows and the per-model weekly ones. After that every `rate_limit_event`
  Claude Code sends when a response moved a limit updates the 5-hour and weekly windows. An account
  signed in with an API key or through a cloud provider has no such limits, and none are shown.
- **Codex.** After the handshake the bridge asks `account/rateLimits/read`, and Codex sends
  `account/rateLimits/updated` after every turn. Its windows are named by their length: on some
  plans there is only a weekly one. Buckets of single models (`rateLimitsByLimitId`) are listed
  with their name as the scope.
- **opencode, Antigravity, Cursor and DeepSeek Harness** do not say, so nothing is shown for them.

Without `--refresh` the command shows what the daemon remembers and asks the agents only when it
knows nothing yet. `--refresh` (and the method `provider.limits` with `refresh`) asks each
provider now: it starts the agent for a moment without a prompt (`claude -p` answering `get_usage`,
`codex app-server` answering `account/rateLimits/read`), which costs nothing of the limits
themselves. A client that watches threads (`thread.watch`) also gets `limits.updated` with a
provider's limits whenever they change. A window whose reset time has passed is shown as reset:
what was spent in it no longer counts.

### Resuming after a limit

A turn that a usage limit cuts off ends as failed, and the thread would stay as it is until someone
writes to it. With `qcc settings resume-after-limit on` (off by default) or `qcc thread auto-resume
<thread> on|off|default` for one thread, qcc goes on by itself:

- A thread whose turn failed, while its provider's account has a window with the status `exceeded`
  and a reset time ahead, waits. This is read from the limits above, so any provider that reports
  them works the same; the failure's text is not parsed. An agent that reports the limit only after
  the failed turn is covered too (a report within a minute of the failure counts).
- The wait is journaled (`resume/scheduled`, the window and the time), so it shows in the timeline,
  in `qcc thread show` (`resumes after the 5-hour usage limit, at …`) and in the app, and it
  survives a restart of the daemon. When two windows are exhausted, the later reset counts.
- Ten seconds after the reset the thread gets "Continue. …" in its own provider session, so the
  context is kept. If the limit turns out not to be over, the wait moves to the new reset time.
- Threads of one provider are resumed at least 30 seconds apart, so that many threads that hit the
  same limit do not burn the new window at once.
- A new message, `qcc thread cancel-resume`, a reset of the conversation or archiving ends the wait.
- While it lasts, the thread counts as working: `qcc thread wait` on it (a parent waiting for a
  child) does not return early, its parent is not told it finished, and an automation whose previous run waits skips its next run
  (overlap `skip`), so no duplicate runs pile up.

## Notes on a message

Along with a message, qcc can tell the agent a few facts the user did not write: what the message
is about (`--about <thread-id>`: "the user is looking at thread X, its title, agent and state"), or
what has changed since the session started. The bridge passes the notes the way its agent accepts
them; Claude Code, Codex, opencode, Antigravity, Cursor and DeepSeek Harness receive them as a `<qcc-notes>` block before the
text. Notes are stored in the timeline with the message and are shown under it, both in the app and
in `qcc thread show`.

```sh
qcc thread send <thread-id> "why did it fail?" --about <other-thread-id>
```

## Attachments

Files and images can be attached to a message: `--attach <file>` (repeatable) on `thread send` and
`thread spawn`. In the app: the paperclip button in the composer, pasting from the clipboard
(`Ctrl+V`: an image, or files copied in a file manager), and dragging files onto the window. Before
sending, attachments are shown above the input field, and each one can be removed. qcc keeps a copy
of every file in the data directory (`attachments/<thread-id>/`), so the message in the timeline
looks the same later too. A file can be up to 50 MiB. Attachments are shown under the message in
the timeline (images as thumbnails) and in `qcc thread events`.

The bridge decides how an attachment reaches the agent. A provider that declared the `images`
capability (visible in `qcc plugin list`) gets the bytes of images (PNG, JPEG, GIF, WebP) and passes
them to the agent as images: Claude Code as stream-json image blocks, Codex as `localImage` with the
path of the copy, Antigravity and Cursor as an ACP image block if the agent said during the handshake that it
accepts images, and opencode the same way unless its model says otherwise (`capabilities.input` in
its model listing; `opencode/big-pickle`, for one, takes no images). The model's details
are known once its models were listed (the model picker in the app, `qcc provider models`) since the
daemon started; until then the agent's word holds. Other files (and images for an agent without this capability) reach the agent as a
note listing the paths of the copies, and the agent reads them itself.

```sh
qcc thread send <thread-id> "what is wrong in the screenshot?" --attach ~/shot.png --attach build.log
```

## When memory runs out

Agents run builds and tests, and several at once can use up the machine's memory. On Linux with a
user systemd every session gets a cgroup of its own, away from the daemon, the app and the other
sessions, so what the system kills is one session, not all of qcc:

- When the kernel kills a single process, such as a compiler, the agent goes on and sees the
  command fail.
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

A project's setup and teardown scripts ([worktrees](projects-and-worktrees.md)) get a scope the same
way. Without a user systemd (macOS, containers, other init systems), and in the cases listed in
[Installation](installation.md#the-daemons-cgroup), sessions run as plain children of the daemon.

## Skills

A skill is a set of instructions a plugin offers to agents. A session learns the skill's name,
when to read it and the path to its file; the agent reads the file itself when a task fits
([DeepSeek Harness](#deepseek-harness) loads it with its own `skill` tool). Most
skills are given to every session; an "on request" skill (`on-request` in the contract) is given
only to a thread that asked for it. A skill can be turned off for all threads or for one:

```sh
qcc skill list                                   # who offers what, "on request", "off"
qcc skill disable qcc-orchestration              # no session gets it
qcc skill enable qcc-orchestration
qcc thread spawn --skill echo-demo --without-skill qcc-orchestration --prompt "…"
qcc thread skills <thread-id> --on echo-demo --off qcc-orchestration
```

**The agents' own skills** (from `~/.claude/skills`, `~/.agents/skills`, their plugins) are only
shown by qcc: `qcc provider skills claude-code [--refresh]` and a group per agent on the
"Skills" screen. With `--thread <id>` the agent is asked in that thread's working directory, so the
project's own skills (`.claude/skills`, `.agents/skills` there) are among them; the app's composer
asks this way for the skills it offers after `/`. The list is requested from the agent itself, without a model request: Claude Code
answers `reload_skills` in stream-json, Codex answers `skills/list` in app-server. opencode tells
its skills only inside a session, so qcc reads its folders the way its documentation says it does:
`.opencode/skills` (and `skill/`), `.agents/skills`, `.claude/skills` in the working directory (not
in the folders above it, which opencode also reads) and `~/.config/opencode/skills` (and `skill/`),
`~/.agents/skills`, `~/.claude/skills`. opencode's own skills (`customize-opencode` in 1.x,
`opencode` and `report` in 2.0) are not listed. Antigravity's skills are read from `.agents/skills`
and `.agent/skills` in the working directory and `~/.agents/skills` and `~/.gemini/config/skills`.
Cursor's skills are read from `.cursor/skills`, `.agents/skills`, `.claude/skills` and
`.grok/skills` in the working directory and `~/.cursor/skills`, `~/.agents/skills`,
`~/.claude/skills` and `~/.grok/skills`.
DeepSeek Harness's are read from `.dsh/skills` and `.agents/skills` in the working directory and
`~/.dsh/skills` and `~/.agents/skills`.
Turning these skills on and off is up to the agent's own configuration.

Each skill also says whether the user has it or the agent comes with it (`origin`: `installed` or
`built-in`; `qcc provider skills` marks the latter `built-in`). The provider decides from what the
agent tells: Claude Code marks its bundled skills `builtin`, Codex gives its own the scope `system`,
and opencode has none of its own. The list comes in the provider's order, the user's own first: Claude Code's
user, project, plugins', claude.ai-synced, then built-in; Codex's `user`, `repo`, `admin`, then
`system`; opencode's user, then project; by name within each. Skills of agent plugins, an administrator's (Codex's `admin`) and
the ones synced from claude.ai count as installed.

Where a skill's `SKILL.md` is comes back with it when the agent tells (Codex, and opencode's folders
above), as an absolute path. Claude Code does not tell: for its user's and project's skills qcc
names `~/.claude/skills/<name>/SKILL.md` and `.claude/skills/<name>/SKILL.md`, which is where
Claude Code keeps them; its plugins' skills have no path. The app reads a skill's text and the files
of its folder with `skill.read` (a plugin's skill by name, an agent's by that path); the daemon reads
only skills it knows of that way, never another file.

**Slash commands.** `qcc provider commands <provider> [--thread <id>] [--refresh]` lists what an
agent runs when a message starts with `/name`, and the app's composer offers them after `/` next to
the skills:

- **Claude Code**: the commands its `initialize` answer lists: the built-in ones, `.claude/commands`
  of the user and the project, and its plugins'. Left out are the ones qcc does itself (`/model`,
  `/effort`, `/clear`, `/rename`, `/fast`) and the ones that need its terminal UI or a confirmation
  (`/color`, `/focus`, `/design`, `/ultrareview`, …). Claude Code runs a command only from a
  message that is a plain string starting with it, so such a message goes exactly as written; what
  qcc would add to it (notes, the paths of attached files) comes with the next message.
- **opencode**: while the thread's session runs, what the session itself lists (ACP's
  `available_commands_update`, sent when the session starts or with its first message): the
  built-in ones, the commands of its folders and configuration and, before 2.0, its skills. Without
  a session, its built-in `/init`, `/review` and `/compact`, and the commands in `.opencode/commands` (and
  `command/`), `~/.config/opencode/commands` and the `commands` table of `opencode.json`, read from
  disk like its skills. In ACP it runs a prompt that starts with a command or a skill's name as
  that command or with that skill, so the message goes first in the prompt.
- **Antigravity (`agy`)**: while the thread's session runs, what the session itself lists via
  `available_commands_update`; without a session, its built-in commands (`/goal`, `/compact`,
  `/schedule`, `/browser`, `/plan`, `/grill-me`, `/teamwork`, `/learn`, `/boost`).
- **Cursor (`agent`)**: while the thread's session runs, what the session itself lists via
  `available_commands_update`. Without a session none are listed. qcc does not send `/compact`:
  Cursor has not been checked for that command, so compaction is not offered.
- **DeepSeek Harness** runs no commands from a message over ACP, so none are listed.
- **Codex** runs no commands from a message (its own are part of its terminal UI), so none are
  listed. A skill is still written `/name`: the bridge sends a message that starts with the name of
  one of Codex's skills as Codex's own skill mention, `$name` with the skill's file, and asks Codex
  for its skills again when it says they changed.

A running session learns about a skill turned on in its thread right away, as a note on the next
message. A skill turned off disappears with the thread's next session: what the agent has already
read cannot be taken back. A thread's choice is not passed to its children. In the app: the
"Skills" screen with a switch for all threads, and the summary (ⓘ) of a thread's side panel.

The `qcc-orchestration` skill and the commands of the `orchestration` plugin are described in
[Orchestration](orchestration.md#the-orchestration-plugin).
