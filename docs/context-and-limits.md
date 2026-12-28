# Context, limits and metrics

How full an agent's context is, how much of your subscription is left, and what your agents have
spent over time.

## What the context is made of

```sh
qcc thread context <thread-id> [--json]   # how full the window is, and its parts
```

Every agent says how full its context window is; `qcc thread show` has it too.

The breakdown into parts (system prompt, system tools, MCP tools, memory files, skills, agents,
messages, autocompact buffer, free space) comes from Claude Code (the `context_usage` capability),
after every turn and when a session starts, without calling the model. It includes what the large
parts consist of. Parts marked "deferred" are known to the agent but not loaded into the window.

Codex, opencode, Antigravity and Cursor give no breakdown. For them the app shows an estimate from
the usage reports, marked "estimate": the smallest request of a conversation is its beginning
(system prompt, tools, first message), the rest is the conversation. DeepSeek Harness gives no
token counts.

ACP agents report a turn's tokens with its response, and thought tokens count as output.

opencode before 2.0 reports only the last model request of a turn, so qcc reads what the whole
session spent with `opencode export` after each turn; if that fails, the last request counts. A thread
forked from an opencode 1.x session also counts the conversation it was forked from.

### In the app

The ring under the message box shows how full the context is. The **Context** section of the
[side panel](side-panel.md#sections) has:

- how full the window is, the tokens used and still available, and a bar of used, reserved (kept for
  compacting) and free room;
- **Context breakdown**: the tokens in use, a bar of their parts and a row per part with its share.
  A part with contents (memory files, skills, MCP tools) unfolds into them. What requests added since
  the last breakdown is "Since the breakdown". Deferred tools have a row of their own;
- **Request history**: a bar per request of the conversation, the latest in the brand color, with a
  dashed line where the agent compacts when the requests come near it, or else the average request;
- context compactions, and the tokens the thread spent over all its sessions.

## Subscription usage limits

Claude and ChatGPT subscriptions limit how much an agent may do in a 5-hour window and in a week
(on some plans, per model too). The limits belong to the account, not to a thread, so qcc keeps them
per provider, across restarts.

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

- **Claude Code** and **Codex** report them; running sessions keep them current. An account signed in
  with an API key or through a cloud provider has no such limits, and none are shown.
- **opencode, Antigravity, Cursor and DeepSeek Harness** do not say, so nothing is shown.

Without `--refresh` the command shows what the daemon remembers and asks the agents only when it
knows nothing yet. `--refresh` starts each agent for a moment without a prompt, which costs nothing
of the limits. A window whose reset time has passed shows 0%.

### In the app

**Usage limits** at the bottom of the sidebar is one line at first, each agent's 5-hour window (its
week, or the first it has, when there is none):
`Claude ▬ 36% · Codex ▬ 9%`. A click unfolds a line per agent with its main windows
(`Claude 5h 42% · week 18%`), and this is remembered. A window turns amber past 80% and red at 95%
or once the agent says the limit is reached.

A click opens the details: the plan, every window with when it resets, how old the numbers are (with
a clock mark past 15 minutes) and **Refresh**. The app asks the agents again when it connects or the
details open and the numbers are older than 5 minutes, and on Refresh or "Refresh usage limits" in
the palette. When an agent cannot be asked, its last numbers stay, marked old, with the reason.

"Usage limits in full" is a [block](settings.md#block-layout) with all of it, not placed by default:
open it from the palette ("Usage limits") or put it where you like.

### Resuming after a limit

A turn a usage limit cuts off ends as failed, and the thread stays as it is until someone writes to
it. With `qcc settings resume-after-limit on` (off by default), or `qcc thread auto-resume <thread>
on|off|default` for one thread, qcc goes on by itself. In the app: "Resume after a usage limit" in
Settings → General and in a thread's menu.

- A thread waits when its turn failed while its provider has a window with the status `exceeded` and a
  reset time ahead. The failure's text is not parsed, and a limit reported within a minute after the
  failure counts.
- The wait shows in the timeline and `qcc thread show` (`resumes after the 5-hour usage limit, at …`),
  and in the app as an hourglass in the thread list and a bar over the composer with **Cancel**. It
  survives a restart of the daemon. When two windows are exhausted, the later reset counts.
- Ten seconds after the reset the thread gets "Continue. …" in its own session, so the context is
  kept. If the limit is not over, the wait moves to the new reset time. Threads of one provider resume
  at least 30 seconds apart.
- A new message, `qcc thread cancel-resume`, a new conversation or archiving ends the wait.
- While it lasts the thread counts as working: `qcc thread wait` on it does not return, its parent is
  not told it finished, and an automation whose previous run waits skips its next run (overlap `skip`).

## Metrics

The **Metrics** screen shows spending and turns of all agents over time, for 7d, 30d, 90d or all
(days in local time), for everything or for one project, agent or model.

- **Cards**: tokens (input + output, with cached input beside), turns, the share of failed turns and
  the agents' working time with the average turn.
- **A chart** of tokens by day, split by project, agent or model.
- **Where tokens went**: the projects, agents or models from the largest, each with its share, input,
  cached, output, turns, failure share, average turn and working time.
- How tokens split into fresh input, cached input and output, and among agents; the threads that
  spent the most.
- **What agents used**: tools, MCP tools (with totals per server), skills and programs (by the first
  word of the command): how often, in how many threads, failure share, your refusals, average and
  longest time. MCP calls are recognised for Claude Code and Codex, skill use for Claude Code.

Cached input is counted apart and left out of the token totals (some agents count it inside input, so
its share there is a lower bound). Cost in money is not computed. The daemon methods behind it are
`usage.history` and `usage.tools`.
