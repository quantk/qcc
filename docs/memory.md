# Memory

One memory for every agent qcc runs. What a Claude Code session learns about a project, the next
Codex session in it knows too. Agents save entries explicitly with `qcc memory save`. Each session
starts with an index of the entries that matter where it runs, and finds the rest with
`qcc memory search`. While this memory is on, the agents' own memory is off, so they do not keep
two memories that disagree.

It is the bundled `memory` plugin. To go back to each agent's own memory:

```sh
qcc plugin disable memory      # no index, no commands; agents use their own memory again
qcc plugin enable memory       # back from the next session
```

The entries are kept while the plugin is off.

```sh
qcc memory save --kind lesson --title "nix build of the desktop needs the pnpm hash updated" \
  --body "After a change to pnpm-lock.yaml, update pnpmDeps.hash in nix/desktop.nix" \
  --refs nix/desktop.nix --tags nix,desktop
qcc memory search pnpm hash
qcc memory show mem_k3f9q2a1b0
qcc memory index               # what a session here starts with
qcc memory log                 # what changed, newest first
qcc memory undo ev_12
qcc memory import claude-code --dry-run   # what taking over Claude Code's memory would bring
```

In the app, the **Memory** screen (the book icon in the sidebar) shows the same memory: see
[The Memory screen](#the-memory-screen).

## Entries

An entry is one thing worth knowing later:

| kind | what it holds |
| --- | --- |
| `preference` | how the user wants the work done: a rule, a correction, with its reason (`--why`) |
| `fact` | something true about the project that the code and its docs do not say plainly |
| `lesson` | what did not work and what does |
| `reference` | where to look: a dashboard, a ticket, a document outside the repository |

Each entry has:

- a one-line `--title`, which the index shows;
- optionally a `--body`, a `--why`, `--tags` and `--refs` (files and symbols it relies on);
- a `--confidence`: `low`, `medium` (the default) or `high`;
- a status: `active`, `superseded` (replaced by a newer entry) or `retracted` (taken back as wrong,
  with the reason).

Only active entries reach the index and search, unless `--all true` asks for the others.

Flags take a value (`--new true`), lists are comma-separated (`--tags ci,nix`), and text goes as
one quoted argument.

## Projects and the user

An entry belongs to a **project** (the default) or to the **user** (`--scope user`), for what
holds in every project, like how they want answers written. A session sees the user's entries and
its project's.

A project is named by the core's project key, the same for every checkout of a repository:

- the main repository's remote, normalised: `github.com/owner/repo`;
- without a remote, `path:` and the main repository's real path;
- outside git, `path:` and the real path of the [qcc project](projects-and-worktrees.md#projects)
  folder around the directory, or of the directory itself.

So a thread in a worktree, one in the main checkout and one reached through a symlink share their
entries.

Which project a command uses:

- run by an agent, its thread's (`QCC_THREAD_ID`);
- run by hand, that of the directory it runs in;
- `--project <dir>` (or a key from the index) looks at another one.

## Saving

`qcc memory save` refuses two things:

- **Credentials.** A private key, a known token prefix (`ghp_`, `glpat-`, `sk-ant-`, `AKIA`, …), a
  JWT, a password in a URL, or a value assigned to a name like `password` or `api_key` stops the
  save. Memory reaches every session, so secrets go in the [secret store](secrets.md) and an entry
  names only the secret.
- **Something alike without saying how it relates.** If an active entry of the same scope and
  project has a similar title or text, the save lists it and asks the agent to decide:
  - `qcc memory confirm <id>` if the entry already says it;
  - `qcc memory update <id>` to add to it;
  - `--supersedes <id>` to replace it: the old one becomes `superseded`;
  - `--contradicts <id>` to keep both, marked as disagreeing, until someone decides;
  - `--new true` if it is about something else.

The `qcc-memory` skill tells agents when to save, what never to save and what to do in each case.

## The index

A session starts with the index, along with the skills. It holds:

- a short note on what memory is and how to use it;
- the user's preferences, in full;
- one line per other entry: `- [id] kind: title`;
- when entries do not fit, how many were left out and how to find them.

It is cut to a budget of about 2,000 tokens. Entries rank by confidence, confirmations, use and
how recent they are, and the project's own come before the user's general ones.
`qcc memory index` shows what a session in the current directory would get.

## Changing and taking back

| command | what it does |
| --- | --- |
| `confirm <id>` | the entry held when checked: it ranks higher, and its review date moves on |
| `update <id> --title … --body …` | changes what it says |
| `retract <id> --reason …` | takes it back as wrong; it leaves the index and search |
| `restore <id>` | brings back a retracted or superseded entry |
| `log [--since 7d] [--id <id>]` | the journal of changes, newest first |
| `undo ev_<n>` | takes one change back, if its entries did not change since |
| `export` | every entry this project sees, as markdown, to stdout |

Every change is an event in the journal: who made it (the thread), when, and the entry before and
after. An undo is an event too, so nothing is lost.

## The Memory screen

The plugin adds a **Memory** screen to the app, with four tabs:

- **Entries.** The entries in groups that fold: **Global** (the user's, in every project) first,
  then one group per project, each with how many it lists. Above them, how many entries are
  active, when memory last changed, how many **need attention** (suspect ones and active ones that
  contradict another; a click lists them), which project to look at (all of memory by default),
  a filter (active, needing attention, retracted or replaced, all) and a search over titles and
  text. If the chosen place has none, the screen says how many are elsewhere and offers to show all
  of memory. A row shows an entry's title, kind and the day it last changed; retracted and
  replaced ones are dimmed. A click opens the entry beside the list (on a phone, as a screen of its
  own with a way back): what it says, whose it is and its status, where it came from with a chip
  of the thread that saved it, and its history with **Undo** on each change. From there an entry
  can be edited (title, text, why, kind, confidence, tags), confirmed, retracted with a reason or
  restored. **Add memory** writes a new entry by hand, the user's or a project's; one that
  resembles a kept entry is not saved unless asked to be.
- **Journal.** The latest changes to all of memory, newest first under a heading per day: what
  happened, to whose entries, the entry it changed (an edit shows the text before and after), and
  **Undo**. An undone change stays, dimmed. Event numbers, entry ids and the thread that made a
  change are under **Details**.
- **Import.** Takes over an agent's own memory, after a preview that counts the new entries, those
  that replace or contradict kept ones and what is left out: see [Importing](#importing). When it
  is done, **Show the imported entries** opens them in Entries.
- **Settings.** What the settings below are set to, with a button to the plugin's settings.

The screen changes memory the way the commands do: every change is an event in the journal, made
by no thread.

## Importing

Agents that keep a memory of their own can hand it over, so switching to this memory does not
start from nothing. Claude Code and Codex can:

```sh
qcc memory import claude-code --dry-run   # what would come in, and what would not and why
qcc memory import claude-code
qcc memory import codex
```

The **Import** tab of the screen does the same: a preview button per agent, a table of what goes
where and what is left out, then **Import N entries**.

What is read, without a model, as the files say it:

- **Claude Code**: the files under `~/.claude/projects/*/memory/` with a frontmatter (`name`,
  `description`, `type`), except the `MEMORY.md` index. `type: user` and `feedback` become
  preferences, `project` a fact, `reference` a reference; a `**Why:**` line becomes the entry's
  why. The project is the folder the sessions next to the memory ran in (`cwd` in their logs);
  `type: user` entries go to the user.
- **Codex**: the items under `User preferences` and `Reusable knowledge` of each task group in
  `~/.codex/memories/MEMORY.md`, as preferences and facts of the project in the group's
  `applies_to: cwd=`. A preference whose folder is gone goes to the user. `memory_summary.md`, the rollout summaries and the
  `Failures and how to do differently` sections are not imported.

Left out, and listed with the reason:

- items about a temporary folder (`/tmp`, macOS's `/var/folders`, …): live checks, not projects;
- items whose folder is gone, or whose folder nothing says;
- items repeated in the agent's memory (the same file reached through two project folders);
- items that look like a credential;
- items imported before, and items whose text is already in memory.

So importing again brings only what is new. An entry retracted after an import does not come
back. If an item changed in the agent's memory since, the new text replaces the entry an earlier
import made of it; if that entry changed in qcc too, both are kept, marked as contradicting.

Imported entries start with `low` confidence, their source names the agent and the item's file.
An import is an event in the journal (one per 40 entries), so `qcc memory undo ev_<n>` takes it
back. Entries taken back this way do not count as imported or retracted: the next import brings
those items again.

## Settings

In the plugin's card in the app, or with `qcc plugin set memory …`:

| setting | default | what it does |
| --- | --- | --- |
| `native-memory` | `off` | `off`: agents that can turn their own memory off do so while this plugin is on; `keep`: they keep it too |
| `budget` | `2000` | the index's size, in tokens |
| `consolidators` | Claude Code `haiku`, then Codex `gpt-6-luna` at `high` effort | an ordered list of agent, model and effort for tidying memory up; **not used yet** |

The consolidators are for a later release: a light model that once a day merges duplicates,
replaces what went stale and checks what is flagged, taking the first agent of the list that is
available. The list is kept and shown, nothing runs it yet.

What "off" means for each agent:

- **Claude Code**: `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` in its environment, unless the user set the
  variable for the agent in qcc.
- **Codex**: `features.memories = false` in the thread's config, so the session gets no memory.
  The thread is also marked `disabled` for memory (`thread/memoryMode/set`), so Codex does not
  learn from it later.
- **opencode** has no memory of its own to turn off.
- **Antigravity (`agy`)** does not expose a native memory setting to turn off.
- **Cursor (`agent`)**: qcc turns nothing off.
- **DeepSeek Harness**: qcc turns nothing off.

## Read-only threads

The `qcc memory` commands, except `export`, are among the commands a read-only thread may run.
They write only to this memory, never to a file. In a read-only Codex session the sandbox keeps
`qcc` from reaching the daemon, so the commands fail there. The session still gets the index, and
the skill asks the agent to write what it would have saved at the end of its answer.

## Where it is kept

In the plugin's key-value store, `<data>/plugin-data/memory/kv/`. The plugin is the only writer.

- `log/<n>`: segments of the event journal;
- `m/<id>`: the entries as they stand;
- `meta`: the next event's number;
- `threads`: which agent each recent thread runs, so an entry's source can name it.

An event is written before the entries it changes, and loading replays the journal past what the
entries took in, so a stop between the two writes loses nothing. Search runs in the plugin's
memory: BM25 over words, with forms of a word (Russian endings included) matched through
trigrams.
