# Desktop app

The desktop app shows all your agents at once and lets you answer any of them. This page covers the
window: opening it, the thread list, new threads, projects and notifications.

| Page | What is there |
| --- | --- |
| [A thread in the app](timeline.md) | the timeline, questions, the composer, replies, voice input, charts and diagrams |
| [Side panel](side-panel.md) | changes, line comments, files, Open in editor |
| [Browser](browser.md) | web pages beside the thread, for you and the agent |
| [Terminal](terminal.md) | shells beside the thread |
| [Keyboard](keyboard.md) | every shortcut and the Vim mode |
| [Settings and layout](settings.md) | the settings screen, moving blocks, `qcc desktop` |

## Opening the app

[Install a release](installation.md#installing-a-release) or the
[Nix package](installation.md#nix-and-nixos), then:

- **Linux** (`install.sh`, `.deb` or Nix): start **qcc** from your applications menu. The Nix
  package also has the command `qcc-desktop`.
- **macOS**: open `qcc.app`.

The app starts the daemon it carries if none is running. Closing the window leaves the daemon and
the agents running. Only one window runs at a time: starting the app again brings up the open one.
On macOS closing the window leaves the app in the Dock, still notifying; `Cmd+Q` quits it.

If the window comes up blank, `--disable-gpu` makes the app draw on the CPU. On Wayland the window
is native when `XDG_SESSION_TYPE` is `wayland`; `--ozone-platform=wayland` or
`--ozone-platform=x11` chooses by hand. Building the app from source is described in
[Development](development.md#running-the-desktop-app).

On a clean install the app opens the [setup](quick-start.md#bring-your-projects) first: agents,
projects from the folders they were used in, and a first thread. Later it is in Settings → Setup.

## The window

- **The sidebar** on the left: [screens](#screens), the [thread list](#thread-list), usage limits
  and a count of agents at work.
- **The middle**: the open [thread](timeline.md), or a screen.
- **The [side panel](side-panel.md)** on the right, which you open for changes, files, pages and
  terminals.

Where each block stands is [up to you](settings.md#block-layout). On a phone the same app runs in a
[browser](remote-access.md#the-app-in-a-browser), in one column.

## Screens

Screens open with icon buttons in the sidebar (name and shortcut in the tooltip). Above the threads
are the places where you watch agents; at the bottom is configuration and the archived threads
switch.

| Screen | Page |
| --- | --- |
| Metrics | [Metrics](context-and-limits.md#metrics) |
| Reviews | [Reviews](reviews.md) |
| Memory and other plugin screens | [The Memory screen](memory.md#the-memory-screen) |
| Automations | [Automations in the app](automations.md#in-the-app) |
| MCP servers | [MCP servers in the app](mcp.md#in-the-app) |
| Skills | [Skills in the app](skills.md#in-the-app) |
| Settings | [Settings](settings.md) |

`Alt+1` … `Alt+9` open screens in the order of the buttons, and `Ctrl+,` opens the settings. With no
thread open, the app shows the first screen in the list, Metrics unless you rearranged them.

The **Usage limits** section at the bottom of the sidebar shows
[how much of your subscriptions is left](context-and-limits.md#subscription-usage-limits).

## Thread list

The sidebar lists every thread, one line each, grouped by project or folder. Reviews you started are
listed instead of them while you are at the [reviews](reviews.md#started-reviews), by repository, and
only there.

### Status dot

The dot says what the thread's agent is doing, in the same colors everywhere in the app:

| Dot | State |
| --- | --- |
| amber, pulsing | working |
| blue | waiting for your answer |
| red | failed |
| green | a finished turn you have not opened yet |
| grey | done and seen, idle, archived |

The background of a row only says which thread is selected.

### What a row shows

- The dot and the title, cut where it does not fit. A thread with an unread answer has a bold
  title; it becomes read when you open it. Threads started by other agents never count as unread:
  their parent collects the answers.
- A chip with the repository the thread works on: the last folder of its directory, or of the
  checkout a worktree is made from, with a branch icon for a worktree. A root thread leaves the chip
  out where it would only repeat the group's heading (a thread of `home-repo` under `home-repo`, or
  under a project made of that one folder); a thread started by another agent always shows it. Hover
  the chip for the full path.
- At the end, the agent's logo or initials, and when the thread was last active (a child's row
  leaves the time to the title's tooltip).
- How far the agent's [task list](running-threads.md#task-list) got (a checklist icon and `3/7`),
  until the turn that finished the list is over. Hover it for what the agent works on.
- An hourglass when the agent [waits on something in the
  background](running-threads.md#background-waits), with how soon it fires (`⌛ 4m`) or how many
  waits there are; hover it for the list. An idle thread with an hourglass is not done: its agent
  comes back on its own.
- A globe while an agent uses a [page](browser.md#agents-in-the-browser).

Hover the title for all of it: what the agent is doing now (`Needs your answer`, `Run cargo test`),
the agent and how long ago it was active.

### Finding, pinning and archived threads

- **Find**: the field at the top ("Find a thread", `Ctrl+Shift+F`; on a phone the magnifier; "Find a
  thread…" in the palette) searches every thread, archived ones too, by title, folder and worktree
  base; words may come in any order. Results are a flat list, title matches first, with the
  [reviews](reviews.md#started-reviews) counted apart. `Esc` clears it.
- **Pin**: "Pin to the top" in a thread's menu puts it first among its siblings. The pin button of a
  group heading puts the project or folder first. Pins are kept in this window.
- **Archived** threads are hidden. The switch at the bottom of the sidebar shows them in every group
  until the app restarts; the archive button in a group heading shows them in that group and is
  remembered. On connecting they arrive a moment after the others, so that they hold nothing up;
  over a slow link the list and the search say they are still loading.

At the foot of the sidebar, `● 2 waiting ● 3 running` counts the agents waiting for you and those
working, in every project. A click lists them, waiting first, with their project and what each is
doing, and opens the one you pick. On a phone the same line stands above every screen.

## Agents started by agents

Threads started by [another agent](orchestration.md) stand under their parent, indented and joined
by a line, and a family is set apart from the threads around it. A parent's row ends with a branch
icon and how many threads it started.

- The chevron folds and unfolds the family; this is remembered. A folded family counts the threads
  hidden in it and shows a dot when one waits for an answer or failed. Opening a thread unfolds its
  families.
- Drag a thread onto the middle of another to make it its child, onto the edge between threads to
  place it next to them, or onto a group header to make it standalone. Moves stay within a group. A
  tooltip says why when the daemon would refuse (the thread is freer than the new parent, or the
  target is its descendant).
- A child has a button to its parent in the header.
- The **Started agents** chip under the parent's input field counts its children and how many wait,
  work, failed and finished; a click lists them, and the
  [Agents section](side-panel.md#agents) shows them all.

## Projects

Threads are grouped by [project](projects-and-worktrees.md#projects) or folder. A project heading
has buttons for **new thread in the project** and **project settings**: name, folders, and on a
second tab its [secrets](secrets.md#in-the-app).

To make one, use "+ Project" or the palette. In the dialog, add folders by typing a path (`~` is
your home) and `Enter` or "+", with "Browse folders", or from "Recent folders" (the directories of
existing threads). A folder that a thread works in, or below one, is marked "Git repository" when it
is in one and "Not found" when it is gone; other folders have no mark. A new project is named after
its first folder until you name it, and threads already working in its folders join it.

**Import projects…** (Settings → Setup, next to **Set up again**, or the palette) makes projects
from the folders you used your agents in ([Importing
projects](projects-and-worktrees.md#importing-projects)).

In the dialog you can also choose:

- **A color**: the sidebar fills the project's heading and threads with a faint shade of it.
- **An icon**: a grid of about sixty icons with a color palette, or an emoji; "Default" goes back to
  the folder icon. It shows in the sidebar and in project lists.

The sidebar shows a picked color at once; closing without saving brings the saved one back.

To move a thread to a project, use its menu or the palette ("Move this thread to a project…").

**Folding**: click a heading (or `Enter`/`Space`) to fold a project or folder; `Alt`+click, or the
button next to "+ Project", folds them all. Folds are remembered. A folded heading sums up what is
hidden with colored pills (waiting, failed, working, new replies) and the thread count. The open
thread stays in sight under its folded group. Moving a thread into a folded project unfolds it.

## Collapsing the sidebar

The button left of "qcc" in the sidebar's header (`Ctrl+Shift+B`, "Show or hide the thread list" in
the palette) collapses the sidebar into a rail
of icons: a new thread, search (which expands the sidebar), the agents at work (a number counts
those waiting for you, a dot says some are only working, greyed out when there are neither), and the
screen buttons, with configuration at the bottom. Sections such as **Usage limits** and the archived
threads switch show only in the expanded sidebar. The same button expands it to the width it had.
The window remembers it. A phone has no rail.

## New thread

`Ctrl+N`, the "New thread" button or the palette.

- **Agent**: the offered agents ([which ones](agents.md#which-agents-are-offered)) are cards in a
  row. One you turned on whose program is missing says "not installed" and
  cannot start a thread. With none on offer, the
  dialog shows how to install one, with **Check again**.
- **Message**: the large field, with attachments as in the composer.
- **Where**: chips for the project, the folder (of the project, a recent one, or any directory typed
  in) and the worktree. "Worktree on" makes the agent work in its own git checkout on a new branch,
  from the base in its menu. It is off by default and not remembered.
- **How**: chips for the model, effort (the selected model's levels) and permissions.

`Ctrl+Enter` starts the thread. On a phone the dialog is a sheet from the bottom, with **Start
thread** at its foot.

The dialog starts with:

- the agent last used in the project, else the **Default agent** of the settings, else the one
  used last anywhere (the first installed one if that is not on offer);
- the model, effort and permission mode you last chose for that agent in the project (or
  overall), else the agent's defaults in Settings → Agents.

Opened with `Ctrl+N`, the "New thread" button or the palette, it has no project and the directory
of your last thread outside one. Opened with a project's button, it has that project and the folder
last used there.

## Thread menu

Right-click a thread in the sidebar (on a phone, press and hold):

- open, open in editor, rename (`qcc thread rename`), pin to the top;
- move to a project, mark as read or unread, copy the id or a path;
- [move into a worktree](projects-and-worktrees.md#worktree),
  [compact the context or start a new conversation](running-threads.md#new-conversation-and-compaction);
- [resume after a usage limit](context-and-limits.md#resuming-after-a-limit);
- [plugin commands](#plugin-commands);
- stop the turn, archive.

**Archiving** asks first when:

- the worktree has uncommitted work;
- the thread has threads under it: the dialog lists every one that goes with it, marking those that
  are working (they are stopped) or have uncommitted work (it is discarded);
- a program runs in a [terminal](terminal.md) of one of them.

An archive that takes longer than 300 ms shows its progress in the dialog, thread by thread; hiding
the dialog lets it go on. If a thread still refuses, the app says which stayed and offers to archive
them anyway.

## Back and forward

`Alt+←` / `Alt+→`, the side mouse buttons or the arrows in the sidebar header go back and forward
between opened threads and screens, as in a browser.

Within a thread the history also remembers the side panel's tabs: showing a tab, opening a file or
diff, and going to a definition are each a step. Before leaving a file, the history notes the spot
you last clicked (or the line in view), so back returns there, reopening the tab if needed. Stepping
through a word's places, scrolling and a tab's own switches are not steps. The last 100 places are
kept while the window is open.

## Plugin commands

`Ctrl+K` opens the command palette, which also has the commands of plugins. Those that act on a
thread are in its menu too (not for archived threads); a plugin with more than two gets a submenu.
A dialog asks for the parameters.

## Notifications

When an agent finishes its turn, fails or waits for an answer, the app shows a system notification:
the thread's title, what happened and the start of the agent's last message or question. Click it to
open the thread (on Linux desktops that report clicks; elsewhere the
notification only informs). Nothing is shown about the thread you have
open while the window has focus.

They come from the bundled `notify` plugin. Its settings, in its card in Settings → Plugins or with
`qcc plugin set notify …`:

| Setting | Default | What it does |
| --- | --- | --- |
| `on-finished` | `true` | a turn ended as it should |
| `on-failed` | `true` | a turn failed, or the agent's session could not start or died |
| `on-waiting` | `true` | the agent waits for an approval or an answer |
| `children` | `when-waiting` | threads another agent started: `never`, `when-waiting` (their agent cannot answer for you) or `always` |
| `quiet-when-shown` | `true` | nothing about the thread open while the window has focus |

A turn you interrupted is not told. Turning the plugin off (`qcc plugin disable notify`) stops all
of them, on your phone too. On the computer they reach you only while the app runs; the daemon does
not keep them for later.

A phone paired for remote access can have the same notifications, also with the app closed: see
[Notifications on a phone](remote-access.md#notifications-on-a-phone).
