# Side panel

What you open from a thread — changes, files, pages, terminals — stands in tabs beside the
conversation. This page covers the panel itself, reviewing changes, reading files and opening them
in your editor.

## Tabs

`Ctrl+B` or the button in the thread header shows and hides the panel. Its strip has, from the
left:

- **ⓘ**, the thread's [summary](#summary), and any section you have pinned beside it;
- the tabs, in the order they were opened;
- **+**, with everything the panel can open;
- **Expand**, at the right end.

About the tabs:

- Opening what is open already shows it rather than a second one.
- The tab shown closes with its cross or `Ctrl+W`, any tab with the middle mouse button. The
  right-click menu has Close, Close others and Close all.
- Drag a tab to move it. When the tabs no longer fit, the strip scrolls sideways.
- What an agent opens by itself (a page in the browser, a terminal) gets a tab, but neither shows
  the panel nor takes you away from the tab you are on.

The **+** menu has these; the letters work while the menu is open:

| Entry | Letter | Opens |
| --- | --- | --- |
| Page | `B` | one more page of the [browser](browser.md) |
| Terminal | `T` | one more [terminal](terminal.md) |
| Files | `F` | the [file tree](#files) |
| Changes | `D` | the [changes](#changes) |
| Agents | `A` | the [agents the thread started](#agents), once it has any |
| plugins' sections, such as Merge requests | the first letter of the title, if free | the section |

Beside some entries is what the app knows already: how many files changed, how many agents, the
number of the merge request. "Closed lately" lists the last five tabs you closed.

**Expand** gives the tab the whole thread view, with the same strip over it, and under it the
agent's last reply on one line and the message box. It stays expanded from tab to tab; **Show
chat**, the same button or `Ctrl+B` brings the conversation back.

With no tab open, the panel shows its first page:

- **In this thread**: the page of a dev server that a running command serves, or an address the
  thread mentioned; the changed files; a pull or merge request with its state.
- **Open**: the same entries as the "+" menu, with the same letters, which work here too unless you
  are typing.

A pull or merge request is listed once its section was open since the app started: the app does
not ask the forge on its own, and says when it last looked if that was a while ago.

Each thread remembers its tabs, their order and the one shown, also across restarts; archiving a
thread forgets them. A tab comes back scrolled where you left it (until the app restarts).

Sections are [blocks](settings.md#block-layout): **Pin in the side panel** in a tab's right-click
menu keeps a section beside ⓘ in every thread.

## Side panel width

Drag the edge of the thread list or of the side panel to resize it (arrow keys work when the edge
has focus); a double click restores the original width. The daemon keeps the widths
(`qcc desktop set sidebar-width 320`, `side-panel-width`), and the thread always stays visible.

Until you choose a width, the side panel takes half of what the thread list leaves. The width is
the same for all its tabs. The panel stands beside the conversation while that leaves 740 pixels
for both, as in half of a full HD screen with the thread list collapsed. Otherwise it opens over
the conversation, and `Esc` closes it.

## Summary

The thread on one page (ⓘ):

- **Now**: its state, the number of the turn and how long it has run, or how long the last one
  took.
- **Context**: how full the window is, and the share of the conversation, tools and MCP, the
  system prompt, memory and skills. **What is in it, request by request** opens the Context
  section.
- **Work**: changed files, the pull or merge request (once its section was open), agents the thread
  started and what they are at, and the commands run, with how many failed. Each leads to its
  section, and **All activity** to Activity.
- **MCP servers** of the thread, with [their switches](mcp.md#in-the-app).
- **Thread**: the project; the working directory and the one it was made from; the state of its
  environment ("Git worktree: ready") and its base; the thread id and the agent's session id, all
  with copy buttons; when it was created; the thread it was started from, and the one that started it
  on your behalf (click to open).

The agent, model, effort and permissions are [beside the composer](timeline.md#the-composer).

## Sections

"Context" and "Activity" open from the summary. To have them in the "+" menu too, move them to the
side panel in Settings → Layout.

### Context

How full the context window is, what fills it and how it grew request by request. See
[What the context is made of](context-and-limits.md#what-the-context-is-made-of).

### Activity

- The thread's state (Running, Waiting, Failed, Idle), and the current turn with its number and a
  ticking clock, or the last turn with how long it took and how it ended.
- Cards of turns completed, commands (and how many failed), working time and program runs.
- Failed and interrupted turns, average and longest turn, errors and unanswered questions, when
  there are any.
- Programs run, tools, MCP calls by server and skills used, as bars: the six most used and "Other",
  which **View all** unfolds. A row's tooltip has failures and the average and longest time.

### Pull requests and merge requests

The pull requests (the [`github` plugin](github.md)) or merge requests (the
[`gitlab` plugin](gitlab.md)) of the thread's branch, with their checks, reviews and unresolved
threads. Without a token or a matching remote, the section says why. Plugins can add sections
here the same way.

### Agents

![The Agents section of a lead thread in the side panel: one child is done, one is working, one waits for permission to run a command, with Allow and Deny on its card](images/agents.png)

A thread that started other threads has this section: what each one is doing, with their
permission requests, which you can answer right there.

- The threads are shown as a tree (grandchildren under their parent); "Direct" keeps only direct
  children. Archived ones are behind a switch with their count.
- Filter by status (Waiting, Failed, Working, Idle, Done) and agent, search by title, and sort (as
  started, recent, by status). If only a grandchild matches, its parent stays as a faded row.
- The view (archived, depth, order) is one setting for all threads
  (`qcc desktop set agents-sort recent`); filters are remembered per thread while the window is
  open.

## Changes

![Changes in the side panel beside the conversation: the diffs of a worktree thread with a comment on a line, and the buttons Send to agent, Apply to invoicer and Merge](images/changes.png)

Press `D` in the "+" menu, or click the changed files under a reply, in the summary or on the
panel's first page.

At the left stand the changed files under their folders, each with how it changed and how many
lines, the one in view highlighted; a click scrolls to its diff. In a panel too narrow for both,
the list folds into a button (**4 files +212 −9**) at the start of the header. **Expand** in the
panel's strip gives the diff the whole thread view.

The **Apply to …** and **Merge** buttons [bring the work back](projects-and-worktrees.md#worktree)
from a worktree into your checkout.

### What the diff covers

- A thread in a worktree: everything it did.
- A thread in its own checkout: what is uncommitted relative to `HEAD`.

Once a worktree thread has commits, a picker at the start of the header narrows the diff to the
uncommitted work, one commit, or a run of them (shift-click a second row). The uncommitted work is
a row too, so "this commit and everything after it" is one shift-click. When the agent amends or
rebases away a commit you were looking at, the view goes back to all the changes.

### Reading a diff

- A button next to a changed file (in the list and in its header) opens that file's diff alone in
  its own tab, kept current as the agent works.
- The button at the end of a file's header (**Show the whole file**) shows it with the
  changes marked in place,
  and scrolls to the first one; press it again to go back.
- The header of the file at the top stays pinned while you scroll.
- Code is highlighted by the file's language, here and in edits in the timeline. Collapsed and very
  large files stay plain.

The unchanged lines a diff leaves out can be shown a step at a time. Each hunk header (and a row
closing a file's diff) has buttons in its gutter: **↓** shows 20 more lines under the hunk above,
**↑** 20 more over the hunk below, and **↕** the whole gap (a gap of 20 lines or fewer has only
that one). The expanded lines can be commented on and searched. The file is read whole on the
first click; what you expanded is forgotten when the agent changes the file. A diff tab shows only
the changes.

### Renamed files

A file that was renamed or moved is one file of the change: marked **R** at its new place in the
list, with both paths in the header (`old → new`; when they do not fit, shorter:
`src/{chat → features/chat}/Card.tsx`, then only the ends that differ; the tooltip has them in full)
and only the lines that changed in the diff. One
that was renamed and not edited is a header and nothing under it. Comments left on the file under
its old name stay with it, and the search finds it by either path.

What counts as renamed is up to git: a file that is gone and a new one at least half alike. So:

- an agent's `mv` shows as one file deleted and one new until git is told of the new one (`git add`,
  `git mv` or a commit);
- a file edited so much that less than half is left shows as deleted and added;
- two files that swapped names, or a new file under the old name, show as edited;
- when more than 1000 files are gone and as many are new, or the search takes over 20 seconds, git
  tells only the exact and the obvious ones, or none; the rest show as deleted and added.

[Taking the work](projects-and-worktrees.md#worktree) into your checkout, checkpoints and the patch
of `qcc thread diff` do not depend on any of this.

### Search in changes

`Ctrl+F` (`Cmd+F` on macOS) with the focus in Changes opens a search bar. It finds the text,
ignoring case, in file paths and in the lines the diffs show (added, deleted, context and expanded
lines, not hunk headers), marks every match and says which is current (`3 of 12`).

- `Enter` and the down arrow go to the next match, `Shift+Enter` and the up arrow to the one
  before. The view scrolls to it and unfolds a folded file.
- While the search is open every file's diff is read; until all are, the count ends with `+`.
- `Esc` closes the bar; `Ctrl+F` again keeps the last query, selected.

### Words and definitions in a diff

A click on a word marks where else it stands in that file's diff, and `Ctrl`+click goes to its
definition, as in [Files](#words-and-usages). The file's header says which of how many (`2/5`);
`F3` or `Enter` steps through them, `Esc` clears, and `Shift+F12` or **Usages** lists all the
places in the thread's files. This works in a diff tab and in the diff of an edit in the timeline
too. Only the lines shown count: a folded file has none, and with the whole file shown, all of it.

## Line comments

A button next to the line number in a diff opens a comment field; `Ctrl+Enter` saves. Comments are
shown under their lines and follow them when the code moves. Those whose line is gone are shown
above the file or above the diff.

While there are comments, a bar stays above the diff:

- how many are open (or "Comment 2 of 5" once you step through them);
- arrows to the previous and next open comment (`P`/`N` or `Alt+↑`/`Alt+↓` when not typing);
- **Send to agent**, which passes the open comments to the agent (see
  [Comments on changes](projects-and-worktrees.md#comments-on-changes)).

Comments the agent resolved are struck through, with its note; you can also resolve, reopen or
delete one yourself. **Sent** marks an open comment already handed to the agent. A comment a
plugin left carries the name and severity the plugin gave it; **Outdated** means the changes moved
on since it was made. When a comment comes from another thread's work, a click on the name opens
that thread.

## Files

A file of the thread's directory (its worktree, for a thread in one) opens in a tab, read only,
with line numbers and highlighting (files over 5,000 lines stay plain), at the line asked for.

- A markdown file is drawn, with a switch to its source; its links to other files of the directory
  open them too.
- An HTML file has a **Preview** beside its source, like an
  [HTML mockup](timeline.md#html-mockups). It shows only what the file holds, not styles or
  pictures next to it. The globe button, **Open in browser**, shows
  [the page with its files](browser.md#a-page-made-of-the-threads-files); a line over the preview
  offers it when the page has scripts or stylesheets the preview leaves out.
- A picture is shown as itself, and a [video, a sound or a 3D model](timeline.md#video-sound-and-3d-models)
  as in the timeline. Any other binary file, or text over 2 MiB, only says its size.
- The header has the path, a copy button, [Open in editor](#open-in-editor), the
  [default app](#open-in-the-default-app) and reload. The file is also read again as the agent
  edits files and when it ends a turn.

### Where files open from

- **The Files tab** (`F` in the "+" menu): the directory as git sees it. What `.gitignore` leaves
  out, `.git`, `node_modules`, `target` and the like are not listed; folders are read as you unfold
  them. The eye button shows ignored files too, dimmed (all but `.git`); the choice holds for every
  thread (`qcc desktop set show-ignored-files true`), and `@` suggestions and word search still
  leave them out. Files the thread changed are marked (`M`, `A`, `N`, `D`, as in Changes), and so are
  their folders. The tree is read again when the agent ends a turn and by its button.
- **Paths in the timeline**: links to local paths, and inline code that names a file, as
  `src/lib.rs`, `src/lib.rs:42`, `src/lib.rs:42:7` or `src/lib.rs#L42`. Inline code becomes a link
  only once the file is known to be there.
- **Steps that work on a file** (an edit, a read, a tool whose input names a file) have a file
  button at the end of their line. A read of part of a file shows its lines
  (`src/lib.rs:120-159`) and opens there. Codex reads files with shell commands; one that only reads
  a file is shown as a read.
- **Changes**: the file button on a changed file.

Absolute paths inside the thread's directory count, and so do those inside the folder a worktree
was made from, which stand for the same file of the worktree.

### Words and usages

A click on a word of the source (letters of any script, digits and `_`, plus `$` in JavaScript and
PHP and `-` in CSS, Nix and Lisps) marks every place the same word stands in the file, whole and
with the same case. The header says which of how many it is (`3/17`), and ticks beside the
scrollbar show the others. `F3` or `Enter` goes to the next, with `Shift` to the previous; `Esc`
or a click on blank space clears the marks.

`Shift+F12`, or the **Usages** button beside the count, lists where the word stands in all the
thread's files, in a tab of its own (`Usages: <word>`). It is a plain text search that skips what
`.gitignore` leaves out, so a name in a comment or string counts too. The list is by file; click a
line to open the file there. The header has switches for **Whole word** and **Match case** (both on
at first) and a button that searches again; the search also runs again as the agent edits files and
when it ends a turn. A search shows at most 500 matches at first (`500+`); **Search for more** asks
for up to 5,000.

### Go to definition and outline

`Ctrl`+click (`Cmd`+click on macOS) on a name goes to its definition; `F12` does the same for the
word clicked last. The definition is looked for first in the file, then in the thread's other
files that have the name (at most 40, the same language and nearby folders first): one opens at
its line, several are offered to pick from, and if there is none the header says so.

The **Outline** button next to the path lists the file's symbols (functions, methods, types,
modules, constants), nested as in the code and filtered as you type.

Both read the code by its syntax, not with a language server, so a method call finds every method
of that name. Supported: Rust, TypeScript and TSX, JavaScript and JSX, Go, Python, Java and
Kotlin.

A link with a line and a column (`src/a.rs:12:5`) puts the caret there the same way.

### Files outside the thread's directory

A file outside it opens by its absolute path, which is what its tab shows and copies, and what
**Open in editor** and the default app are given. A relative path never leads outside: the daemon
refuses one that leaves the directory by `..` or a symbolic link. Such a file is not in the Files
tab or in Changes, and code navigation stays within it: no **Usages**, no definitions in other
files. An HTML preview loads nothing from the disk; [pictures](timeline.md#pictures) that the
timeline or a Markdown file name are read from it to be shown.

## Open in editor

**Open in editor** opens:

- from the thread header (the button left of the side panel's, `Ctrl+Shift+E`, the thread menu or
  the palette): the directory the thread works in, which for a worktree thread is the worktree;
- from the file viewer's header: that file, with the editor started in the file's folder.

The thread's button is disabled, with the reason in its tooltip, while the worktree is not made or
could not be made, once it is removed, and when the directory is gone. If the editor cannot be
started or fails at once, the app says so with what it printed.

The editor is the **Editor** command in Settings → General (`qcc desktop set editor …`), such as
`code`, `zed`, `idea --new-window` or a full path. Quotes and backslashes group words as in a
shell. The directory is passed as the last argument, or in place of `{path}` wherever the command
has it (`--folder={path}`).

With the field empty the app takes the first of `code`, `cursor`, `zed`, `zeditor`, `windsurf`,
`codium`, `subl`, `idea`, `idea-ultimate` and `idea-community` it finds (Settings shows which), and
otherwise the system's default app for a directory.

An app started from a desktop menu does not see your shell's `PATH`, so programs are looked up in
the app's `PATH`, then in the one your login shell sets up, then in `~/.local/bin`,
`~/.nix-profile/bin`, `/etc/profiles/per-user/$USER/bin`, `/run/current-system/sw/bin`,
`/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, `/snap/bin` and Flatpak's exports. Closing the
app leaves the editor open.

## Open in the default app

A file can also be opened in the program the system associates with it: the button with a window
icon in the file viewer's header and next to each changed file in Changes, or **Open in the
default app** in the right-click menu of a file in the Files tab. On a folder the item is **Open
in the file manager**; outside any row it opens the thread's directory. For a worktree thread the
path is the worktree's copy.
