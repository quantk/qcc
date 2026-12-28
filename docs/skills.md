# Skills

A skill is a set of instructions offered to agents. This page covers the skills qcc's plugins add,
the agents' own skills and slash commands, and the app's Skills screen.

A session learns each skill's name, when to read it and the path to its file, and the agent reads the
file when a task fits. ([DeepSeek Harness](agents.md#deepseek-harness) loads it with its own `skill`
tool.)

## Turning skills on and off

Most skills go to every session; an "on request" skill goes only to a thread that asks for it. A skill
can be turned off for all threads or for one:

```sh
qcc skill list                                   # who offers what, "on request", "off"
qcc skill disable qcc-orchestration              # no session gets it
qcc skill enable qcc-orchestration
qcc thread spawn --skill echo-demo --without-skill qcc-orchestration --prompt "…"
qcc thread skills <thread-id> --on echo-demo --off qcc-orchestration
```

A running session learns about a skill turned on in its thread with the next message. A skill turned
off disappears with the thread's next session: what the agent has already read cannot be taken back. A
thread's choice is not passed to its children.

The `qcc-orchestration` skill and the commands of the `orchestration` plugin are described in
[Orchestration](orchestration.md#the-orchestration-plugin).

## The agents' own skills

qcc only shows the skills an agent finds by itself (from `~/.claude/skills`, `~/.agents/skills`, its
plugins and so on); turning them on and off is up to the agent's configuration.

```sh
qcc provider skills claude-code [--refresh] [--thread <id>]
```

With `--thread`, the agent is asked in that thread's working directory, so the project's own skills
are among them; without it, as on the app's Skills screen, in the daemon's own. A project's skill is
opened from that directory or from one above it in the same repository. The list costs no model request. Skills the agent comes with are marked `built-in`;
skills of agent plugins, an administrator's and claude.ai-synced ones count as installed. The user's
come first.

Claude Code and Codex say what skills they have. For the others qcc reads their folders:

| Agent | In the working directory | In your home |
| --- | --- | --- |
| opencode | `.opencode/skills`, `.opencode/skill`, `.agents/skills`, `.claude/skills` | `~/.config/opencode/skills` (and `skill/`), `~/.agents/skills`, `~/.claude/skills` |
| Antigravity | `.agents/skills`, `.agent/skills` | `~/.agents/skills`, `~/.gemini/config/skills` |
| Cursor | `.cursor/skills`, `.agents/skills`, `.claude/skills`, `.grok/skills` | the same names under `~` |
| DeepSeek Harness | `.dsh/skills`, `.agents/skills` | `~/.dsh/skills`, `~/.agents/skills` |

opencode reads the folders above the working directory too, which qcc does not list, nor its built-in
skills. The app shows a skill's text where qcc knows its file: not for Claude Code's plugin skills.

## Slash commands

`qcc provider commands <provider> [--thread <id>] [--refresh]` lists what an agent runs when a message
starts with `/name`. The app offers them after `/` next to the skills.

| Agent | Commands |
| --- | --- |
| Claude Code | built-in ones, `.claude/commands` of the user and project, and its plugins'. Left out: what qcc does itself (`/model`, `/effort`, `/clear`, `/rename`, `/fast`) and what needs its terminal UI |
| opencode | while a session runs, what it lists; else `/init`, `/review`, `/compact` and your command files and `opencode.json` commands |
| Antigravity | while a session runs, what it lists; else its built-in ones (`/goal`, `/compact`, `/plan`, …) |
| Cursor | only what a running session lists |
| Codex, DeepSeek Harness | none |

Claude Code runs a command only from a message that is just a string starting with it, so the message
goes exactly as written; what qcc would add to it (notes, attached files' paths) comes with the next
one. For Codex, a skill is still written `/name`: qcc sends it as Codex's own skill mention.

## In the app

![The Skills screen: the qcc group folded, Claude Code's installed and built-in skills, and the text of the commit-style skill open on the right](images/skills.png)

The **Skills** screen (also in the palette) lists every skill in folding groups: **qcc** first, then
one per agent. The header counts all
skills; the search looks in names, descriptions and plugins of every group and opens the groups with
a match. A group's header says how many it holds and, on a wide screen, how many of qcc's are on or a
button that asks the agent again. Which groups are open is remembered. A row is the
skill's name, its plugin and the first line of its description. qcc's skills have a switch for all
threads ("on request" marks those only threads that ask get); in an agent's group, **Installed** comes
before **Built-in**.

A click opens the skill in a panel at the right (drag its edge to resize it; the cross or `Esc`
closes it), or on a phone on its own screen, with a button back: its text rendered (Preview), the
source, the files of its folder, and the frontmatter and where it comes from (Details). The "…" menu
switches a qcc skill, copies the name or path, and in the desktop app opens the file in the editor.

Typing `/` in the composer lists the skills this thread's sessions get, marked `qcc`, the agent's own,
marked by where they come from, and, in a group of their own, its slash commands. A skill added on disk
shows up a moment later without restarting. A thread's own switches are in the CLI
(`qcc thread skills`).
