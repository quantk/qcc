# MCP servers

MCP servers set up in qcc are given to every session of every agent, on top of the servers in the
agent's own configuration. This page covers adding them, signing in with OAuth, their status and the
app's screen.

qcc manages only its own servers: it turns them on and off for all agents and per thread. Servers
from the agent's config (`~/.claude.json`, `~/.codex/config.toml`, the opencode config,
`~/.gemini/config/mcp_config.json`, `~/.cursor/mcp.json`, `~/.grok/config.toml`) are shown with their
status but are changed in the agent itself.

## Adding servers

```sh
qcc mcp add docs --env TOKEN=… -- npx -y docs-mcp       # a program the agent talks to over stdio
qcc mcp add search --url https://…/mcp --header Authorization="Bearer …"   # an HTTP server
qcc mcp list                                            # what is configured and what is off
qcc mcp disable docs                                    # stays in the settings, but sessions do not get it
qcc mcp enable docs
qcc mcp remove search
```

A server name is Latin letters, digits, `_` and `-`. An ACP agent that does not take HTTP servers
gets each as a [stdio server](#stdio-for-agents-without-http). Without the daemon's socket in the
session's environment such a server is left out, with a warning in the timeline.

## Servers that sign in with OAuth

Many hosted MCP servers (Linear, GitHub's, Notion, …) want a token from an OAuth sign-in, as the
[MCP authorization spec](https://modelcontextprotocol.io/specification/2025-06-18/basic/authorization)
describes. An agent in a qcc session cannot sign in, so qcc signs in once, for every agent and
project, and stands between the agents and the server.

```sh
qcc mcp add linear --url https://mcp.linear.app/mcp   # answers 401: marked to sign in
qcc mcp login linear                                  # opens the browser, waits for it to come back
qcc mcp list                                          # linear  https://…  [signed in]
qcc mcp logout linear
```

`qcc mcp add --url` asks the server: one that answers an unauthenticated `initialize` with 401 is
marked to sign in. `--oauth` and `--no-oauth` decide without asking, and `qcc mcp login` marks any
HTTP server it is run for. Signing in is global: one account per server, for all projects. Sessions
do not get the server until qcc is signed in; a thread shows it as needing sign-in, with the hint.

The daemon discovers the authorization server from the server's metadata, registers itself as a
client and signs in with PKCE. Tokens are kept where [secrets](secrets.md#where-the-values-are-kept)
are (the keyring or the private values file), never logged and never shown to agents. They are
refreshed automatically; when a refresh is refused the sign-in is **expired**. Signing in, signing
out and an expired sign-in reach running sessions the same way as a [change of the
settings](#changes-reach-running-sessions).

### When the server does not register clients

Some authorization servers need a client you register by hand:

```sh
qcc mcp add NAME --url URL --client-id ID [--client-secret-from SECRET] [--scopes "a b"]
```

`SECRET` is the name of a global [secret](secrets.md) with the client's secret. Register the client
with the redirect URI `qcc mcp login` prints. If the provider fixes the redirect URI itself, give qcc
that one:

```sh
qcc mcp add vkusvill --url https://mcp.vkusvill.ru/mcp \
  --client-id <the issued id> --redirect-uri http://localhost:3000/callback
qcc mcp login vkusvill
```

A plain `http` redirect to this machine (`localhost`, `127.0.0.1`, `[::1]`) is listened on only
while a sign-in waits. A port another program holds fails the sign-in: free it, or use `--paste`.
Other redirect URIs (`https`, another host) cannot be listened on, so finish with
`qcc mcp login --paste`; without it `login` says so. In the app the form has a **Redirect URI**
field, and for such a URI the sign-in dialog asks for the address right away.

If the token endpoint refuses the client,
`--token-auth-method client_secret_basic|client_secret_post|none` (the Client authentication field
in the app) says how the client proves itself. Without it qcc tries the way the server says, and the
other once if it is refused; a method you set is used alone.

### Signing in from another machine

The browser comes back to the daemon itself, on `http://127.0.0.1:<port>/oauth/callback`. The port
is chosen once and kept, so a registered redirect URI stays right. If it is taken when the daemon
starts, another one is chosen: dynamically registered clients register again, and a client you
registered by hand needs the new URI. A browser on
another machine than the daemon (a remote daemon, a browser over SSH) cannot reach it:
`qcc mcp login <name> --paste` prints the page and reads the address the browser ended on (it does not
load; copy it from the address bar), or only the code. `--no-browser` prints the page without opening
it and still waits.

### How sessions reach the server

A session gets such a server as `http://127.0.0.1:<port>/mcp/<server>` with a token of the proxy's
own, made for its thread; other programs without it are refused. The daemon forwards each request,
adds the server's token and streams the answer back. A 401 refreshes the token and sends the request
once more, and the server's sign-in challenge is not passed to the agent.

## Stdio for agents without HTTP

`qcc mcp connect <name>` is an MCP server over stdio made of an HTTP one: each JSON-RPC line it reads
goes to the server through the daemon's proxy, and what comes back is written out, one message per
line. Run inside a thread, it goes in as that thread. It works for every HTTP server set up in qcc.

## Changes reach running sessions

A change of the settings (a server added, replaced, turned on or off, removed) reaches every running
thread, not only later sessions. Open windows of the app show it at once, wherever it was made.

- **Claude Code** takes it at once, even in the middle of a turn (the `mcp_live` capability).
- **Codex, opencode, Antigravity, Cursor and DeepSeek Harness** cannot change a running session's
  servers. qcc releases the session when the current turn ends, and the next message resumes it with
  the new servers.

## Status

The agent reports how each server of its session is doing, its own included: connecting, ready, failed
(with the reason) or waiting for sign-in. It shows in `qcc thread show` (the `mcp` lines), in the app
and in `thread.mcp_servers` of the protocol. opencode, Antigravity, Cursor and DeepSeek Harness do not
report status.

## Turning a server off in one thread

A new thread gets every qcc server that is on. It can be turned off in a single thread; other threads
and this thread's children keep it.

```sh
qcc thread mcp <id>                  # the session's servers (the agent's own too, with status) and what is off
qcc thread mcp <id> --off docs
qcc thread mcp <id> --on docs
```

The switch reaches a running session the same way as a [change of the
settings](#changes-reach-running-sessions).

## In the app

![The MCP servers screen: counters of ready, needing sign-in and disabled servers, qcc's servers with a switch each, and one server from Claude Code's own configuration](images/mcp.png)

The **MCP servers** screen (and the palette) has:

- counters of servers ready, needing sign-in, disabled or failed (click to filter), and a search by
  name, command, URL or agent;
- **Managed by qcc**: a row per server with an on/off switch and a menu (details, edit, remove);
- **From agents**: what running threads report from the agents' own configs.

A row shows the worst state across threads and how many threads use the server. A click opens the
details: transport, command or URL (names of environment variables and headers, not their values),
where it is configured, which agents get it, errors, and the tools agents have called from it. Changes
are written at once.

A server that signs in shows "Signed in", "Not signed in" or "Sign-in expired". **Sign in** opens
the server's page in the browser and waits for it to come back; when the browser is on another
computer, the dialog takes the address it ended on. **Sign out** forgets the tokens. A server's
details say why a refresh failed. Adding an HTTP server asks it whether it signs in and switches
"Sign in with OAuth" on when it does.

A thread's [summary](side-panel.md#summary) has its servers: how many are ready, need sign-in, are
off or failed, with each one's state in this thread and switches that turn qcc servers off in this
thread (and let go of an agent's own server it turned off earlier). The gear there and **Manage MCP
servers** open this screen.
