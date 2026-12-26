# qcc desktop

The control panel for qcc: an Electron window over the daemon's API. The same build also runs in a
browser, served by the daemon's remote gateway ([Remote access](../../docs/remote-access.md)).

```
electron/         the shell: one connection to qccd, requests and notifications passed through, and
                  what a page cannot do ([below](#the-shell))
src/api/          the typed door to the daemon; protocol.gen.ts is generated from qcc-protocol;
                  api.ts talks through the backend, web.ts through the gateway's WebSocket;
                  backend.ts is the one door to the shell around the page
src/state/        the store (mirror of the daemon) and pure folds: timeline, diff, block layout,
                  delegated threads (children.ts: states, counts, filters of the Agents tab)
src/ui/registry   the extension points; src/ui/blocks: slots drawn under the user's layout
src/ui/kit/       shared building blocks: Markdown, DiffView, InteractionPrompt (with
                  QuestionsPrompt, the card for questions asked together; its state is
                  state/questions.ts),
                  ItemTrace and its kin (the AI Elements Terminal, Tool and Reasoning patterns),
                  links to a thread's files (FileLinks), the reader of its changes (useChanges)
src/components/ui shadcn components, added with the shadcn CLI and owned by us from then on
src/shell/        the frame: sidebar, thread frame, command palette
src/modules/      every feature, each a module that registers contributions
```

## The shell

`electron/` is the main process and the preload script. They pass JSON between the page and
`qccd` and know nothing of threads.

| File | |
| --- | --- |
| `main.cts` | the window, the commands the page may call, the schemes `qcc-app` and `qcc-plugin` |
| `preload.cts`, `bridge.cts` | `window.qccDesktop`, all the page gets: `invoke`, `on`, `pathForFile` |
| `daemon.cts`, `launch.cts` | the connection, and starting `qccd`: `QCC_DAEMON_BIN`, else the one beside the app, else from `PATH` |
| `env.cts` | takes what Electron, an AppImage and our launchers put in the environment out of the daemon's and the editors' |
| `editor.cts` | editors, `xdg-open` and `open` |
| `policy.cts` | the content security policies and where a page may go |
| `menu.cts` | the menu of macOS, without which copying and quitting have no keys, and the one of a right click |
| `releases.cts` | asks GitHub for the latest release |
| `tauriStorage.cts` | takes over what the window kept up to 0.12, when it was Tauri's; may go once nobody updates from there |

Modules reach it through `src/api/backend.ts` only. A new command is an entry in `commands` of
`main.cts` and a method of `backend.ts`; check its arguments, as they come from the page.

What keeps a page harmless stays as it is: `sandbox` and `contextIsolation` on, no Node in the page,
a content security policy without the network, no navigation, no new windows, commands from the
app's own frame only. A packaged app also has Electron's fuses set (`electron/build/package.mjs`):
no `ELECTRON_RUN_AS_NODE`, `NODE_OPTIONS` or `--inspect`, code only from `app.asar`. It has no
developer tools; under `./dev desktop` they open with Ctrl+F12.

`./dev desktop` serves the page from Vite, through the app's own scheme, so its origin, storage and
policy are those of the built app. What changes in `src/` reloads; for `electron/` run it again.

Packages are made by `electron/build/package.mjs` and tried by `electron/build/smoke.mjs`, which
starts a built app with temporary directories and looks whether it connects to its own daemon; see
[Releases](../../docs/releasing.md#making-a-release). In the Nix shell and packages Electron comes from
nixpkgs. Keep the `electron` package in `package.json` equal to its version: releases download
that one, and the types come from it.

## Smooth scrolling

A frame of a 144 Hz screen is 6.9 ms, so scrolling must not wait for the main thread:

- A scroller has an opaque background of its own (`bg-background`, `var(--panel)`). Without one
  Chromium draws all of it again in every frame instead of moving a layer, and compiling shaders on
  the way freezes it. With `scrollbar-gutter: stable` the scroller's own background does not count,
  so the timeline has it on a box around the content. `LAYER=1` of the benchmark tells which it is.
- A row of the timeline that comes into view renders alone: the virtualizer's `getItemKey` keeps
  its identity between renders (a new one estimates the height of every row again), and rows are
  memoized, so what they are given must keep its identity too. `state/rowThread.ts` and
  `state/traceGroups.ts` see to that while an answer streams.
- What grows above the view after it was measured (a chart, a diagram, a page) does not move the
  view: `modules/timeline/keepViewOnResize.ts`.
- An answer being written is parsed by its end only (`state/markdownChunks.ts`).
- Code seen before is drawn in its colors at once, from the caches in `lib/highlighter.tsx`.

`bench/scroll` measures it (see `bench/scroll/README.md`).

## Styling

The app's own styles live in `src/styles.css`, inside Tailwind's `base` layer.
Components come from [shadcn/ui](https://ui.shadcn.com) on Base UI: `pnpm dlx shadcn@latest
add <name>` copies one into `src/components/ui`, where it is ours to change. Patterns of
[AI Elements](https://ui.shadcn.com/docs/ai-elements) (Tool, Terminal, Reasoning, …) are not
installed; they are compositions of those components, written in `src/ui/kit` against
timeline items rather than AI SDK messages.

`src/theme.css` maps shadcn's tokens (`--background`, `--primary`, `--muted`, …) onto the
palette, so a component follows the app's colors and its light and dark scheme. Because
the app's rules sit in a layer, a utility class on a component always wins over them; the
app's global `button` rule skips elements with a `data-slot`, which is how shadcn
components mark themselves.

Text the app marks without wrapping it in elements — the passages notes are on in a
reply (`modules/timeline/NoteMarks.tsx`) — is painted with the CSS Custom Highlight API:
the ranges go into a named `Highlight`, and `::highlight(<name>)` rules at the end of
`styles.css` style it. The rendered markdown's nodes stay React's, so nothing has to be
split or put back when the text or the notes change.

The timeline has a text size of its own on top of the interface scale (the page's zoom):
`--timeline-text` on the root element, set from Settings (`modules/settings/scales.ts`).
Tailwind's sizes are in `rem` and would not follow a font size set on an element, so the
`.timeline-text` scope in `theme.css` redefines the theme variables they read (`--spacing`,
`--text-xs` … `--text-2xl`) and `--text-scale`, which the app's own pixel font sizes in
`styles.css` multiply by (`calc(12.5px * var(--text-scale, 1))`). A new fixed size that should
follow the timeline uses the same form; arbitrary `[13px]` values do not scale.
`.timeline-text-input` scales only the text of the composer, not its frame.

### Design tokens and primitives

The scales are in `theme.css`; use them rather than new numbers. The window and a phone share
the same components: only the layout differs, through the `narrow:` variant (below 720px, the
same width as `NARROW` in `state/layout.ts`).

| Scale | Tokens (Tailwind classes) |
| --- | --- |
| Spacing | Tailwind's 4px step; `px-gutter` (16px, a screen's edge on a phone), `gap-item` (8px, between controls), `gap-group` (12px, between groups) |
| Corners | `rounded-control` (8px: buttons, fields), `rounded-card` (12px), `rounded-sheet` (16px: dialogs, sheets) |
| Text | `text-sm` is the main text: 14px, 15px on a phone (the body too); `text-meta` (= `text-xs`, 12px) for metadata; fields are 16px on a phone, or a phone's Safari zooms in on focus |
| Timeline steps | A step's line (a command, an edit, a read, a tool, thinking, a group of steps) is `text-(length:--timeline-step-text)` (13px, 14px on a phone), muted; a path, a command or a tool's input in it is `TraceCode` (monospace, `--timeline-mono-text`, 0.96 of the step); outputs, diffs and code blocks share that monospace size; inline code in Markdown is `0.9em` of the text around it. Both follow the timeline text size. Write the `text-(length:…)` form: `cn` drops a custom `text-*` size it does not know next to a text color |
| Color of secondary text | `text-muted-foreground` (`--text-muted`), and `text-faint` (`--text-faint`) for line numbers, counters and quiet icons; both keep 4.5:1 on `--bg`, `--panel` and `--raised` in both schemes. Do not dim them further with `/70` |
| Touch | `touch-hit` gives a small control a 44px (`--touch-target`) tap area on a phone without growing it: every icon `Button` has it; `data-touch-hit="off"` opts out where the area would cover something else (a diff's line). `min-h-touch` for rows |
| Motion | `duration-(--motion-fast)` (120ms: hovers, popups) and `duration-(--motion-base)` (200ms: sheets), `ease-standard` |

`Button` variants: `default` is the primary action (brand color), `outline` the secondary (a
border), `ghost` for toolbars and icons; `secondary` (filled panel) and `destructive` are rarer.

`components/ui/sheet.tsx` is a dialog that adapts: a centered `Dialog` on a wide screen, a bottom
sheet on a phone's (full width, a handle, up to 90% of the height, content that scrolls under a
footer that stays, closed by a swipe down, a tap outside or Esc, room for the home indicator).
Its parts are `Dialog`'s under other names (`Sheet`, `SheetContent`, `SheetHeader`, `SheetTitle`,
`SheetDescription`, `SheetFooter`, `SheetClose`), so a dialog moves to it by renaming; prefer it
for new dialogs. `modules/thread-menu`'s Rename and Isolate dialogs, the new thread dialog and the project dialog use it.

A status is drawn with `StatusBadge` (a dot and a label) or `StatusDot` (the dot alone, named by
its `title`) from `ui/kit`, in one of five tones (`StatusTone` in `state/status.ts`): `running`
(brand, pulsing), `ready` (green: ready, done), `failed` (red), `waiting` (blue: needs the user)
and `muted` (idle, off, archived). `state/status.ts` maps the app's states to tones
(`attentionTone`, `childStateTone`, `mcpStateTone`).

Run it with `./dev desktop` from the repository root; check it with
`nix develop .#desktop -c ./scripts/check-desktop.sh`.

## Modules

The shell draws a frame and nothing else. Whatever fills it is contributed through
`UiRegistry` (`src/ui/registry.ts`), and the built-in features use the same calls a
plugin's UI does.

### Blocks and slots

Most of the window is made of **blocks**: a block is a unit of UI with an id, a title,
the context it needs and a `render`. A block of scope `app` needs nothing; a block of
scope `thread` is drawn with a `ThreadContext` and may say with `when` whether it
applies to a thread. The window has seven **slots** that show blocks (`state/blocks.ts`):

| Slot | Where | Gives |
| --- | --- | --- |
| `views` | the screens' buttons at the top of the sidebar | nothing |
| `views.foot` | the screens' buttons at its foot: setup and preferences | nothing |
| `sidebar` | folding sections at the bottom of the sidebar | nothing |
| `thread.tabs` | the tabs of the thread view | the thread |
| `thread.panel` | the tabs of the side panel at the right of a thread | the thread |
| `thread.dock` | panels over the message box, one above another, in view while the timeline scrolls | the thread |
| `thread.composer` | chips in the bar under the message box, each opening its block in a popover | the thread |

A block goes into any slot that gives what it needs: an app's block anywhere, a
thread's block only beside a thread. Each block names its default `placement` (a slot
and an order, or no slot: offered but hidden); the user's **layout** moves, orders and
hides blocks over those defaults. The layout keeps only what the user changed, by
block id, so a block that comes later (a plugin's, on the next connection) takes its
default place, and one that is gone for now keeps its place for when it comes back. The
logic is pure and tested in `state/blocks.ts`; `ui/blocks.tsx` has the hooks the shell
draws slots with (`useSlot`) and `placeBlock`. The slot ids are the protocol's
`DesktopSlot`: the daemon and `qcc desktop layout` check places against the same set
(`crates/qcc-protocol/src/desktop.rs` mirrors `arrange` and `moveBlock`).

### Settings in the daemon

The layout and the other preferences (widths, scales, editor, example plugins, ignored
files, delivery, the Agents view) are `DesktopSettings`, kept by the daemon
(`desktop.get`, `desktop.set`) so the CLI can change them. The store holds them as
`desktop` and derives `blockLayout`, `sidebarWidth`, `sidePanel.width` and
`showExamples` from it; change them with `store().setDesktop(patch)` (`null` is the
default), which shows the change at once and sends it. `desktop.updated` from the daemon
replaces them, with changes not yet confirmed kept on top. Logic lives in
`state/desktopSettings.ts`: the one-time move of values an earlier version kept in local
storage, how they meet the daemon's on connecting, and the local copy used to draw the
window before the daemon answers. `main.tsx` publishes the registry's blocks
(`store.publishBlocks` → `desktop.publish`) so the CLI knows their ids, scopes and
default places. A new preference goes into `DesktopSettings` in the protocol, a key of
`qcc desktop set`, and the store; what is this window's state (open tabs, folds, what
was read) stays in local storage.

The user changes the layout in Settings → Layout (drag a block by its handle, or use
its arrows and its slot menu; Reset layout puts everything back), or by right-clicking
a screen's button, a tab or a sidebar section (move it to another slot, hide it, Arrange blocks…). The
palette has `Open settings` (Ctrl+,), `Arrange blocks` and `Reset the layout of blocks`, so
a screen hidden by mistake, Settings included, is always one step from coming back. A
screen opened by name (a command or a link) shows even when its block was moved out of
the screens' list.

A slot wraps each block in a column that scrolls: a block that scrolls by itself (the
timeline, a diff) fills it, and one that does not scrolls in it, so the same block
works as a screen, a tab or a panel tab.

### Extension points

| Extension point | Call | Built-in example |
| --- | --- | --- |
| A block: a screen, a sidebar section, a thread tab, a side panel tab, a panel over the composer or a chip beside it | `ui.block` | `modules/metrics`, `modules/limits`, `modules/timeline`, `modules/changes`, `modules/files`, `modules/insights`, `modules/context`, `modules/lineage`, `modules/mcp`, `modules/skills`, `modules/todos` |
| A kind of tab the user opens in a thread (a file, the diff of one file), and opening one | `ui.tabKind`, `ui.openTab` | `modules/files` (`file`), `modules/changes` (`diff`) |
| A control beside a file the window shows (the file viewer's header) | `ui.fileAction` | `modules/open-in-editor` |
| Marks over code the window draws (a file in the viewer, a file's diff), fed by clicks and keys there | `ui.sourceDecorator` | `modules/code-nav` |
| A badge on a thread's row in the sidebar | `ui.threadBadge` | `modules/todos` |
| A control in the thread header | `ui.threadAction` | `modules/thread-controls`, `modules/lineage`, `modules/open-in-editor` |
| An entry of a thread's right-click menu (a long press on a phone) | `ui.threadMenuItem` | `modules/thread-menu`, `modules/thread-list`, `modules/projects`, `modules/plugin-commands` |
| A button on a project or folder in the sidebar, and an entry of its heading's right-click menu | `ui.groupAction` | `modules/new-thread`, `modules/projects`, `modules/thread-list` |
| Where a link in a plugin's view to a file (and line) of a thread's changes goes; without one it goes to the thread | `ui.changesOpener` | `modules/changes` |
| How a timeline item is drawn (a call that runs a sub-agent also gets its `steps`) | `ui.itemRenderer` | `modules/timeline/items.tsx`, `modules/todos` |
| An entry of the "…" menu under a reply, disabled with a reason when it cannot run; with `button`, also a button beside the menu | `ui.itemMenuItem` | `modules/fork`, `modules/rewind` |
| A line under a settled reply of the agent | `ui.replyFooter` | `modules/turn-summary` |
| A completion list in the composer, opened by a trigger character (`/`, `@`) | `ui.composerCompletion` | `modules/skills`, `modules/mentions` |
| Text put into a thread's composer: at the end (`changeComposer`, the caret after it) or at the caret (`insertIntoComposer`); kept in the thread's draft while no composer is drawn | `state/composerInput.ts` | `modules/timeline/QuoteSelection.tsx`, `modules/voice-input` |
| A command (palette, shortcut, sidebar buttons) | `ui.command` | `modules/new-thread`, `modules/projects`, `modules/settings` |
| A modal dialog | `ui.showDialog` | `modules/new-thread` |
| A tab of the Settings screen, after Layout | `ui.settingsSection` | `modules/secrets`, `modules/updates` |
| A notice at the foot of the sidebar, above its buttons, drawn only while it has something to say | `ui.sidebarFootItem` | `modules/updates`, `modules/thread-list` |
| The same on a phone, above every screen | `ui.narrowBarItem` | `modules/thread-list` |
| A tab of a project's dialog, after General | `ui.projectSection` | `modules/secrets` |

`openSettings(tab)` from `modules/settings` opens the Settings screen on a tab: a
section's id, or one of `GENERAL_TAB`, `AGENTS_TAB`, `PLUGINS_TAB`, `LAYOUT_TAB` from
`modules/settings/tabs.ts`. The tab chosen last is kept for the session.

A screen is a button in the sidebar, so a block gives an `icon` (a lucide component;
plugin blocks get a generic one) and may give `useBadge`, a count on the button (a
hook, called while the button is drawn). Whether a screen's
button stands in the top row or at the foot with setup and preferences is not a
property of the block but its slot, `views` or `views.foot`, so the user can move it.
The navigation module binds `Alt+1`…`Alt+9` to the screens in the order of their
buttons (`src/ui/views.ts`).

In the sidebar's sections an app block's `summary` is its folded face: the section starts folded
and shows the summary in one line where the title would be (`modules/limits`); whether each section
is open is kept in local storage.

A block beside the composer stands as a chip: its `summary` (a component given the
same context as `render`, drawn inside the chip's button), or its icon and title when
it has none; a click opens `render` in a popover. A summary that marks an element
with `data-attention` tints the chip, for something that waits for the user. A block
with a `chip` component draws the whole chip itself instead (still inside the block's
right-click menu): `modules/thread-controls` does so for **Agent and model** (block
`agent.model`), whose trigger opens the AI Elements model selector
(`components/ai-elements/model-selector.tsx`, vendored from registry.ai-sdk.dev without
its models.dev logos, which the CSP blocks) as a dialog; its `render`, shown where the
layout moves it to a tab or panel, is the same list inline. The groups, which agents to ask
for models (`providersToList`: the own one, then the ones seen or searched), the search filter
and what a pick sends to `setAgent` are in `state/modelSelector.ts`; a pick of another agent is
confirmed first. Next to it stands the block `agent.permission-mode`
(`PermissionMode.tsx`, also a `chip`): the modes `modeChoices` in `state/selectors.ts` allows,
none looser than the parent's. For archived threads, which have no composer, the header action
`archived-agent` shows the agent, model, effort and permission mode read-only
(`archivedSummary`). How strong an effort level or a mode is (bars and a tone, ranked by place
in the model's list of levels, not by name) is `state/levels.ts`; `ui/kit/Level.tsx` draws it
(`LevelBars`, `ModeIcon`, the tone classes on theme variables). `ui/kit/LevelSelect.tsx` puts
that into selects (`LevelSelect`, and on it `EffortPicker` and `ModePicker`), so the composer's
chips and the new thread dialog draw levels alike. A `Choice` option's
`detail` is the line under it in the list. The composer's bar is one line and a `composer`
container: as it narrows, its chips and controls give up their words in steps (the order and the
widths are in a comment in `modules/timeline/Composer.tsx`). The model chip drops the model's
name once it would show less than a few letters (`useNameRoom` in `ModelSelect.tsx`), and a chip
that still does not fit is hidden whole, never cut or pushed under Send (`useWholeChips` in
`modules/timeline/wholeChips.ts`). The
timeline module draws this slot under its message box (`BlockChips` from
`ui/blocks.tsx`), so the chips are there wherever the timeline is. By default
`modules/lineage` puts **Started agents** there (block `agents.glance`), shown only
for a thread that started others: how many it started, with how many wait for the
user (blue, and the chip is tinted), work, failed or are done
(`state/lineage.ts`). Its popover lists them, the ones that want the user first, each
leading to its thread, and leads to the full **Agents** tab where their questions can
be answered. A block can be brought into view where the layout put it with
`showThreadBlock(id)` from `ui/blocks.tsx`.

A block over the composer (`thread.dock`) is drawn whole, in its own frame, under the
timeline and above the queued messages (`BlockStack` from `ui/blocks.tsx`); a right click
on it moves or hides it. It should stay short and fold: it takes room from the timeline.
By default `modules/todos` puts the agent's **task list** there (block `todos.list`), shown
only while the thread has one worth showing (`Thread.todos`, the latest list the agent settled,
and not one it finished in a turn that is over: `showsTodos`): `Tasks
3/7`, a bar and, folded, what the agent works on; unfolded, the checklist. Moved beside the
composer, its summary is the count. The same module puts the count on the thread's card and
sidebar row (`ui.threadBadge`, drawn by `ThreadBadges` from `ui/badges.tsx`) and draws the
`todos` timeline items, one per change of the list, folded to their count. The counting is
in `state/todos.ts`. Last over the composer `modules/activity` puts the **background activity** bar (block
`activity.bar`): one line for the most pressing thing the thread does in the background, folding
out into all of them — threads being spawned or waited on (`qcc thread wait`, in the foreground or
as a background command whose task id the agent's `Thread.waits` still lists), a thread started
here that waits for the user, the worktree being made, the agent's own approvals and questions, and
`Thread.waits` (background commands, monitors, timers). What shows, in which order, and for how
long (a completed wait for `COMPLETED_SHOWN_MS`, a failed one until dismissed or the next user
message) is decided in `state/subthreads.ts` (`backgroundActivities`), tested beside it. A block
in this slot may render nothing once its moment passes; `BlockStack` then leaves no gap for it.
`modules/waits` keeps the hourglass with the soonest countdown, or the count, on the thread's card
and sidebar row (`passive` waits, which do not bring the agent back, are left out of it); the wording and how often the clock ticks (`tickMs`: every second in the last two
minutes, else every 15 s) are in `state/waits.ts`.

Stopping one task is `store().stopTask`: which steps and waits offer it, and which are being
stopped, `state/stops.ts` reads from the `Thread` (`waits`, `stopping`, `stopped`), so the timeline
(`modules/timeline/stopStep.tsx`) and the bar always agree. The button (`StopButton` from the kit)
goes in `ItemTrace`'s `actions`, beside what folds the line, never in it. A stopped step keeps
`stoppedTs` in its timeline entry, which also keeps it out of step groups.

Threads an agent starts through `qcc thread spawn` are drawn in the timeline as a **Subthreads**
card (`modules/subthreads/SubthreadsTrace.tsx`) instead of the commands. Which threads a step
started comes from the ids the command printed, kept only when the store knows a thread by that id
whose `parent` (or `started_by`) is this thread; the command line only tells a spawn from other
commands and, while it runs, how many threads it is about to create. Spawn steps in a row are one
row of the timeline (`groupSpawns`, after `groupSteps`); a lone one drawn elsewhere (in a group of
steps, a sub-agent's log) is a card of its own through the `command` renderer, which also draws
`qcc thread wait` as a "Waiting for subthreads" line. A spawn that found no thread falls back to
the plain command. The message qcc sends a parent when its children finish (`input/submitted`
with `origin.kind === "children_finished"`, kept as `origin` on the timeline's `user` entry) is
drawn as a `ChildReport` card (`modules/subthreads/ChildReport.tsx`): a compact row per child and
the text the agent got, folded; not as a bubble of the user's. The states, counts and segment colors are pure functions in
`state/subthreads.ts`; the colors are the palette's `--progress-*` variables (`text-progress-done`,
`bg-progress-running-segment`, …). The repository chip is `RepoChip` from `ui/kit`, shared with the
sidebar rows.

The `sidebar` slot is for what is worth having always in view whatever is open. By
default `modules/limits` puts **Usage limits** there (block `limits.glance`): the
subscription windows of each agent's account, which belong to the provider and not to a
thread, as small bars with a popover of details, and offers `limits.view` with all of
them. The store mirrors the daemon's `provider.limits` (kept current by
`limits.updated`) and asks the agents again (`refreshLimits`) when it connects or the
details open and the numbers are older than five minutes; what to show, how worrying
it is and how old it is comes from `state/limits.ts`.

A sub-agent's steps (items with a `parent`) never become timeline entries: `state/timeline.ts`
keeps them in `Timeline.steps` under the id of the call that runs them, and `ItemView`
(`modules/timeline/ItemView.tsx`) hands them to the call's renderer as `steps`.
`modules/timeline/SubAgent.tsx` folds the call into a card and draws each step with `ItemView`
again, inside a `RememberedScope` so that what is unfolded in one step is kept apart from the
others.

### Open tabs

A thread's view has two sorts of tabs. Its blocks (the `thread.tabs` slot: Timeline,
Agents, Changes, plugins' tabs) stand on the left, are always there and are placed by
the layout. After a separator stand the tabs the user **opened**: instances of a kind
of tab, made by an action (a click on a file), each closed by its cross, the middle
button, `Ctrl+W` (`modules/tabs`) or its right-click menu (close, close others, close
all); a row too long for the window scrolls sideways. A module draws a kind:

```tsx
ui.tabKind<{ path: string; line?: number }>({
  kind: "file",
  key: ({ path }) => path,            // the same key again shows that tab, not a second
  title: ({ path }) => baseName(path), // util/format
  hint: ({ path }) => path,           // the tooltip
  icon: FileTextIcon,
  render: ({ thread, params, tab }) => <FileViewer thread={thread} path={params.path} line={params.line} />,
});
```

and any module opens one without knowing who draws it:
`ui.openTab(thread.id, { kind: "file", params: { path, line } })`. It says whether the
kind is drawn at all, goes to the thread unless `{ select: false }`, and on a key
already open shows that tab with the new `params`; `tab.opened` counts the times it was
asked for, so a view can scroll to `params.line` again. There are no preview tabs:
each open is a tab of its own, deduplicated by key.

Each thread keeps its open tabs and the tab it shows (a block's id or an open tab's) in
the store (`threadTabs`, pure logic in `state/openTabs.ts`), saved in the window's
storage (`qcc.thread-tabs`), so a thread comes back on the tab it was left on, after a
restart too. `params` must therefore be JSON. Tabs of a kind no module draws any more are
dropped at start (`dropUnknownTabKinds`); the tabs of archived threads and of threads the
daemon no longer lists are forgotten. Closing the tab shown shows its right neighbour,
else its left one, else the block shown last.

Back and forward (`state/history.ts`, driven by the store) remember a `Place`: the thread or
screen and, in a thread, the tab it showed — a block's id, or an open tab's kind, key and
`params`, enough to open it again if it was closed. Selecting a thread, `store().showTab`
on the thread shown and `ui.openTab` (hence `openFile`) are places gone to; a module needs
no code of its own for that. `ui.openTab(…, { record: false })` changes a tab where it
stands instead (a switch of the tab's own view: it updates the current place, adds none).
A tab that has a spot within itself tells it with `useTabPosition(props, read)` from
`ui/registry.ts`: `read` returns the tab's `params` as they would open it at that spot,
and the store asks it the moment before the user goes elsewhere (and before back or
forward), so the place left is where they were. The file viewer answers with the last
click since it was asked for (line and column, so the word is marked again) or the line
in view (`modules/files/position.ts`). Going back to a place opens its tab with those
`params`, which bumps `tab.opened` and scrolls there.

### Files and paths

`modules/files` draws the `file` kind of tab (`FileViewer.tsx`: `thread.read_file`, lines
virtualized and highlighted with shiki, markdown drawn through `ui/kit/Markdown` or as
source, pictures from their bytes) and puts the **Files** block in the side panel
(`FileTree.tsx`: `thread.list_dir` per folder as it is unfolded, the changed files marked
from the same reader as Changes, `useChanges` in `ui/kit`). What is unfolded, what each
folder held and the rows that shows are `state/fileTree.ts`: a row's path is its folder's
path and its name, so a folder reached through a link (`.claude/skills` to `.agents/skills`)
has rows of its own, each path is shown once, and only the latest read of a folder counts
when answers come back out of order. The viewer's header draws the
registered `ui.fileAction`s, each given the thread and the file's path; `modules/open-in-editor`
adds its button there.

Code the window draws is open to `ui.sourceDecorator`s, in every view that draws it: the file
viewer (`modules/files/SourceLines.tsx`) and the diffs (`ui/kit/DiffView.tsx`, used by a diff
tab and by edits in the timeline, and `modules/changes/ChangesDiff.tsx`). What they share is
in `ui/kit`:

- A view hands its documents to `useSourceSurface` (`sourceSessions.ts`). A `SourceDocument`
  is the file in the viewer (`view: "file"`) or one open file of a diff (`view: "diff"`, one
  document per file; folded and binary files are none): its id, thread, path, language,
  `lines` and `origin(line)` — where a line stands in the file (`oldLine`/`newLine`, and for a
  diff `change`: `add`, `del` or `context`). A diff's lines are those drawn, in order, with
  hunk headers and notes as empty lines of no origin (`state/sourceLines.ts`: `diffLines`,
  `fileLines`).
- `SourceSessions` attaches a session of every decorator to each document as it comes
  (`attach(view)`; the `SourceView` has the `document`, `reveal(line)` and `changed()`), calls
  `documentChanged()` when its lines change and `dispose()` when it goes. A click goes to the
  document clicked and makes it the one keys go to.
- `SourceCode.tsx` draws a line with its marks (`CodeText`: decorations cut through the
  highlighter's tokens with `pieces` from `state/sourceText.ts`, so highlighted and plain code
  alike, only the lines drawn) and turns clicks and keys into `SourceClick`s (`clickSource`,
  `keySource`). A view marks each row with `data-source-doc` and `data-source-line` and the
  code's own text (no gutter, no `+`/`−`) with `data-source-code`; a click outside the rows is
  not the decorators', and keys count only when pressed on the view itself, not in a field
  inside it. Each view sets `sessions.reveal` to bring a line of a document into view its own
  way (the virtualizer, the stuck header of Changes, `scrollIntoView`).

A session answers with `decorations()` — spans of a line (`line` from 1, UTF-16 `start`/`end`)
of a `kind` whose look the views own (`DECORATION_CLASSES`, theme colors), optionally with a
tick on the file viewer's scrollbar (`ruler`) — and a `status()` (`3/17`) that the file
viewer, a diff tab and a file's header in Changes or in a diff show. It gets `click`s on the
text (`SourceClick`: the document, so whether a file or a diff and whose path, the position,
the line's `origin`, the word under it judged by `state/sourceText.ts` — null on blank or
punctuation — and the mouse event; none while text is being selected) and `key`s pressed while
the view has focus (true takes the key), and, while Ctrl (Cmd) is held, `hover`s: the word under
the mouse (`SourceHover`, from `hoverSource`/`leaveSource`), null once the mouse leaves the text
or the key is let go. `modules/code-nav` marks the places of the clicked word with it
(`occurrences.ts`) and goes to definitions (`definitionSession.tsx`); a new look is a new
`SourceDecorationKind` (`link` underlines the word a Ctrl+click would follow). A `status()` may also be
a button (`{ text, title, run }`): views draw the list with `SourceStatusList`
(`SourceCode.tsx`), buttons as spans that keep the press from the header under them (a diff's
file header folds on a click).

The usages of a word are a second decorator of `modules/code-nav` (`usages.ts`), asked before
the occurrences so it sees Escape too: it remembers the word clicked last in each document and
offers a **Usages** status button and Shift+F12, which open a tab of kind `usages`
(`UsagesTabParams`: `word`, `from` — the path clicked in, listed first — `wholeWord`,
`caseSensitive`, `limit`; one tab per word, its switches kept in its parameters). The tab
(`UsagesTab.tsx`) calls `thread.search`, again on the same moments the file viewer reads its file
again, and draws each line with `CodeText`, the matches as `occurrence` marks. The daemon counts
columns in characters and may cut a long line (`text_start`); `matchSpan` turns that into UTF-16
offsets of the line shown and `groupUsages` makes the files and rows (both tested). A click on a
row opens the `file` tab with `{ path, line, column }`: `column` (from 1, in characters, as
`path:line:column` is read) makes the viewer hand the decorators a click at that place once the
file is read (`useCaret` in `FileViewer.tsx`) and take the focus, so the word is marked and F3
works at once — which links with a column (`openFile`) get too. Ctrl/Cmd+click is left for going
to a definition.

### Code navigation with tree-sitter

Go to definition and the outline work the way GitHub's search-based code navigation does:
tree-sitter grammars and their `queries/tags.scm`, no language server and no index.

- `lib/treeSitterGrammars.ts` lists the grammars by the highlighter's language name: Rust,
  TypeScript, TSX, JavaScript (and JSX), Go, Python, Java and Kotlin. Each is the prebuilt
  `.wasm` its npm package ships (`tree-sitter-rust`, …, `@tree-sitter-grammars/tree-sitter-kotlin`)
  and that package's `queries/tags.scm`, imported with Vite's `?url` and `?raw`, so the
  lockfile pins grammar, query and `web-tree-sitter` together and `pnpm install` is all a build
  needs. All grammars are MIT. Their install scripts (native Node bindings) are off in
  `pnpm-workspace.yaml`. `lib/tags/*.scm` are patterns of ours on top of upstream's
  (constants, enums, type aliases, fields, Rust's `impl` blocks as outline containers) and the
  whole of Kotlin's, whose grammar ships no tags query.
- `lib/tags.ts` (`Tagger`) parses a file and turns the query's `@definition.<kind>` captures and
  their `@name` into `Tag`s: name, kind (made finer from the node: `struct`, `enum`, `trait`,
  a function in a type is a `method`), the name's span, and `depth` by nesting. It runs in
  `lib/tags.worker.ts`; the window asks through `lib/tagsClient.ts` (`fileTags`), which keeps
  the last 64 files' tags by path and text. The worker fetches the `.wasm` assets, so the CSP in
  `electron/policy.cts` allows `'wasm-unsafe-eval'` and `connect-src 'self'`. The tests
  (`lib/tags.test.ts`) run the same code under node, reading the `.wasm` from `node_modules`.
- `modules/code-nav/definitions.ts` finds a name's definitions: the tags of the document looked
  from (a file; not a diff, whose lines are not a file), else `thread.search` for the name as a
  whole word and the tags of at most 40 of the files it names, the same language and nearer
  directories first; in other languages only when the language's family (TS/JS, Java/Kotlin)
  has none. `definitionSession.tsx` calls it on Ctrl/Cmd+click or F12, opens the one found,
  offers several in `DefinitionPicker.tsx`, says "No definition" in the status for a moment.
  `Outline.tsx` is a `ui.fileAction` (the `FileContext` carries the viewer's `document`).

To add a language: add its grammar package with an exact version (it must ship a `.wasm` of an
ABI the pinned `web-tree-sitter` reads: 13–15 for 0.27), list it under `allowBuilds: false` in
`pnpm-workspace.yaml`, add an entry to `grammars` (its `.wasm` and query sources, plus a
`lib/tags/<lang>.scm` for what upstream leaves out), make sure `state/languages.ts` maps its
extensions, and add a case to `lib/tags.test.ts`. A language whose query does not compile
fails that test.

Paths in the timeline become links through `ui/kit/FileLinks.tsx`, which knows neither the
viewer nor the thread it is in. The thread view wraps its content in `ThreadFiles`, which says
which thread paths belong to; `Markdown` links local paths and inline code
(`useFileRef`), `ItemTrace` takes `actions` after its line, where `modules/timeline` puts an
`OpenFileButton` for an edit, a read or a tool whose input names a file (`toolFileRef`). A
link opens the `file` kind with `ui.openTab`, so without a module drawing files paths stay
text. What text is a path and where it leads in the thread (`src/a.rs:12`, `#L12`, absolute
paths inside the directory or inside the folder a worktree was made from, relative ones from a
markdown file's folder via `FileBase`) is `state/filePaths.ts`. Inline code is a link only once
`thread.stat` said the file is there: `state/fileExistence.ts` gathers the paths asked about in
a moment into one request per thread and keeps the answers, forgetting what was missing when
the agent stops.

Header controls, menu entries and item renderers are not blocks: they are small parts of
a frame the shell already draws, not units the user would move.

The side panel stays in view beside whichever thread tab is open, so it is the place
for what is worth glancing at while reading the timeline. By default
it holds Files, Context and, from `modules/insights`, Activity (turns and
their times, errors, unanswered questions, commands, and from `state/tools.ts` the tools, MCP
calls by server, skills and programs used) and Thread (directory, environment, project,
session, the parent, then the thread's MCP servers with their switches, drawn by `ThreadMcp` of
`modules/mcp`; qcc's skills are switched only for all threads, on the Skills screen). What the composer's chips
show (agent, model, effort, permissions) and what Changes lists is not repeated there. Blocks that
were retired (`insights.usage`, `insights.details`, `mcp.panel`, `skills.panel`, `changes.panel`) are listed in
`RETIRED_BLOCKS` in `state/blocks.ts`: a stored layout forgets them, and a side panel left on
one opens its successor. The numbers come from `state/stats.ts`, folded from the same events
as the timeline. `modules/context` adds Context (block `context.window`): how full the
window is and what it holds, the context at each request, compactions and the tokens the thread
spent over all its sessions; from `state/context.ts` — the agent's own breakdown
(`context/usage` events, or the thread's projection while the timeline loads), else a
reckoning from the usage reports marked as an estimate. Each part keeps one color group
whatever else the window holds. The Metrics view adds up the same tool rows across threads
from the daemon's `usage.tools` buckets (`modules/metrics/ToolsSection.tsx`).
`modules/changes` adds the Changes tab (block `changes`, in the thread's tabs, not in the side
panel): the diff of a thread's worktree, or of
the uncommitted work in its own git checkout,
read again whenever the agent settles an edit or a command, so it keeps up with the agent. Diffs (`ui/kit/DiffView`) are highlighted with shiki by the language the file
name suggests (`state/languages.ts`); a view adds its own rows to a diff through a
`DiffAddon`, which is how `modules/changes/review.tsx` puts comments under lines.

Changes stay fast however much the agent changed. The tab, the diff tabs and the Files tree share
one reader per thread (`state/changes.ts`): it reads the list of files (`thread.changes`) and then
the diff of only the files in view, a batch at a time (`thread.diff` with `paths`), keeps
what it read while the agent works and reads a file again only when it is back in view,
keeping the very object on screen when nothing in it changed. Lockfiles, build output and
files with more than 400 changed lines start folded; binary files are not read at all.
`modules/changes/ChangesDiff.tsx` draws the diff as one virtualized list of rows
(`state/diffRows.ts`: file headers, lines of a fixed height, comments, notes) that scrolls
sideways as one, and keeps the row at the top in place while diffs above it come in. The
lines in view are highlighted by a worker (`lib/diffHighlights.ts`,
`lib/highlight.worker.ts`), a hunk side at a time; long lines and files over 10 000 lines
stay plain. `bench/` measures it in headless Chrome (see `bench/README.md`).
The views draw `shownDiffs(state)`, not the diffs as read: `state/diffGaps.ts` marks the
unchanged lines each diff hides (`DiffFile.gaps`, by the hunk header they sit at) and puts
in those the user expanded, taken from the file read whole (`thread.diff` with `full`, kept
in the reader's `wholes`), so rows, comments, highlighting and search all index the same
lines. Search (`state/diffSearch.ts`) runs over those files and the paths; its marks are
the `search` source decorations.
Where a comment goes once the code has moved is decided in `state/comments.ts`; the
comments themselves live in the store, read with `comment.list` and kept current by
`comments.updated`. Ctrl+B or the button in the thread header shows and hides the panel;
in a window too narrow for it, it opens over the thread and Escape puts it away.

The composer takes attachments: the paperclip opens the system file dialog, `Ctrl+V`
pastes images or files from the clipboard (a file manager's copied files come as a
`text/uri-list`), and files dropped anywhere on the window (`onFileDrop` of the backend)
join the message being written. Picked files go to the daemon by path; pasted ones by
their bytes. Thumbnails of picked pictures are read by the backend command
`attachment_preview`, since the page cannot read files. The pure part lives in
`state/attachments.ts`; `ui/kit/Attachments.tsx` draws the tiles in the composer and
under a sent message, whose pictures are read back with `thread.attachment`. Whether
the agent looks at images is its provider's `images` capability; the paperclip's hint
says when it does not.

The composer completes a word that starts with a trigger character at the start of
the message or after whitespace: `/` for skills, `@` for paths. The lists come from
`ui.composerCompletion` sources, each with its trigger, a heading and an (often async)
`complete(query, { thread, provider })`; an answer that arrives after a newer question
is dropped. `ui/kit/Completion.tsx` holds the hook that finds the word under the caret,
asks the sources and takes the keys (↑/↓, Enter, Tab, Escape) before the composer's
own Enter, and the list, a cmdk `Command` whose selection the hook controls while the
focus stays in the textarea. The word and its replacement are `state/completion.ts`;
`state/fuzzy.ts` ranks what the window holds (skills) the way the daemon ranks paths
(`thread.paths`, in `crates/qcc-daemon/src/paths.rs`). The `/` list has two sources in
`modules/skills`: the thread's qcc skills that are on with its agent's own, and the
agent's commands (minus the names that are skills). Both come from
`store.agentCatalogs` (`state/agentCatalog.ts`), which asks `provider.skills` and
`provider.commands` about the thread's directory and keeps the answer. A source's
`opened` runs once each time the list opens for a word: there the catalog looks again
with `refresh` in the background, throttled per thread, since asking may run the
agent. A source's `subscribe` tells the hook that it found something new, and the
hook asks `complete` again, keeping the chosen entry. The `@` list asks the daemon on
each keystroke and lets it keep the directory's scan.

The Skills screen (`modules/skills/SkillsView.tsx`) puts qcc's skills and each agent's
(`store.agentSkills`, asked once per connection) into one kind of folding group
(`SkillList.tsx`). Rows are `SkillEntry`s made once per answer in `state/skills.ts`, with a
lowercased `haystack` the search matches every term against (`matchingEntries`); the query is
deferred and rows are memoized, so a search over a thousand skills redraws only what changes.
Which groups are open (`groupOpen`: the ones with matches while searching) is kept in local
storage, as is the width of the inspector beside the list. The inspector
(`SkillInspector.tsx`) reads the skill with `skill.read` (a plugin's by name, an agent's by the
path its provider gave) and splits the frontmatter off with `splitFrontmatter`; on a phone it
replaces the list, so the Skills tab's second press, which remounts the screen, goes back.

The timeline reaches its composer through `modules/timeline/composerInput.ts`: a
thread's composer listens while it is drawn and takes the caret and the focus, and
text sent while it is not drawn waits in the thread's draft. That is how the Reply
button over a selection (`QuoteSelection.tsx`, drawn outside the scrolling viewport,
whose paint containment would clip it) adds a quote, formatted by `state/quote.ts`.
Copying goes through `util/clipboard.ts`, the page's clipboard API, and `CopyButton`
in `ui/kit` (the reply's copy button under each agent message).

A project's icon is drawn everywhere by `ProjectIconView` (`ui/kit/ProjectIcon.tsx`),
which also holds the curated set of lucide icons the picker offers and the palette: its
colors are the `--brand`, `--red`, `--orange`, … variables of `styles.css`, so a project
follows the light or dark theme. A name outside the set draws the default icon. What a
pick in the picker (`modules/projects/IconPicker.tsx`) does is in `state/projectIcon.ts`.

Both sides of the window can be resized by dragging their edge (`ui/kit/ResizeHandle`,
arrow keys when it has focus, a double click resets it). The widths live in the store
and are bounded by `state/layout.ts`, which also keeps room for the thread.

A module is an id and an `activate` function:

```tsx
// src/modules/notes/index.tsx
import type { UiModule } from "../../ui/registry";

export const notesModule: UiModule = {
  id: "notes",
  activate(ui) {
    ui.block({
      id: "notes",
      title: "Notes",
      hint: "Notes kept with the thread",
      scope: "thread",
      placement: { slot: "thread.tabs", order: 20 },
      when: ({ thread }) => !thread.archived,
      render: ({ thread }) => <NotesView thread={thread} />,
    });
    ui.itemRenderer("extension:notes/card", ({ item }) => <NoteCard item={item} />);
    ui.command({ id: "notes.open", title: "Open notes", shortcut: "Ctrl+Shift+N", run: openNotes });
  },
};
```

An item renderer is given the item, its thread and `timing`, when the item started and
settled, which `ItemTrace` turns into a duration after the title (`timing` prop; the
thresholds are in `state/durations.ts`); the last reply of an ended turn also gets
`turn`, the whole turn's times.

List it in `src/modules/index.ts` and it is part of the app. `ui.deactivate(id)` takes
out everything the module registered; activating the same id again replaces it, which
is how contributions that arrive at runtime stay current.

### Voice input

`modules/voice-input` is the **Voice input** block (`voice-input`), a `chip` in `thread.composer`
before the agent's chips. It shows only when the page can record (`navigator.mediaDevices` and a
`MediaRecorder` type out of `VOICE_MIME_TYPES`: webm/opus, then mp4) and the daemon has a ready
transcriber: `plugin.list` says whether some enabled plugin has the `transcription` permission,
and only then `voice.status` is asked, again when the plugins change and when the window gets the
focus, at most every 10 s (`status.ts`); readiness is never kept longer, as an agent's sign-in
changes without qcc knowing. `recorder.ts` holds the one recording (32 kbit/s, at most three
minutes) and sends it base64 to `voice.transcribe`; the phases and their moves, the shortcut's
keys, the format choice and the error sentences are `state/voiceInput.ts`, with tests. The text
goes in through `insertIntoComposer`, so the module never reaches into the timeline's composer.
The shortcut (Ctrl+Shift+Space: held, it records until let go; tapped, it toggles) and Escape are
caught on the window in the capture phase while the chip is drawn, which is for the shown thread
only. Leaving the thread mid-recording ends it, and the text lands in that thread's draft.

The shell grants the page the microphone (`electron/main.cts`; nothing else is granted, and
plugins' iframes, of another origin, stay off it). To try it without one, start the app with
`--use-fake-device-for-media-stream`, which records Chromium's fake device (beeps); the
`provider-echo` plugin with its `transcribe` setting on (`qcc plugin set provider-echo transcribe
true`) turns any recording into `heard <n> bytes of <type>` without a service.

## In a browser

`main.tsx` picks the transport: in the app's window (`native` from `src/api/platform.ts`, which
looks for the shell's bridge) the backend's `rpc` command and events, in a browser `WebSocketApi`
(`src/api/web.ts`), which implements the same `Api` against `/ws` of the page's own host. It sends
the device's token as its first message, keeps the daemon state (`connecting`, `connected`,
`disconnected` with a reason) as the backend does, reconnects with a growing pause and at once when
the page becomes visible again, and gives up on a token the gateway refused (close code 4401). The
token comes from `#pair=<token>` in the address, which it removes at once, and lives in local
storage (`qcc.remote-token`).

What needs the backend is the business of the module that uses it, not of the shell: a module
checks `native` and registers less (`open-in-editor`, `updates`, `notifications`, plugin web views
in `plugin-ui`), or draws a control only with it (Browse… buttons), or does it the browser's way
(`ComposerAttachments` picks files with an `<input type="file">` and sends their bytes, `Markdown`
opens links with `window.open`). `modules/remote` is both sides of remote access: the Settings tab
that turns the gateway on and pairs devices in the window, and in a browser the pairing dialog (when
the daemon state says the page is not paired) and the "This device" tab. In tests `native` is
false; a test of desktop behavior mocks `../../api/platform` (see `modules/plugin-ui/index.test.ts`).

Below 720px (`NARROW` in `state/layout.ts`; the window's minimum width is larger) the shell shows
one column: the sidebar, or what was opened from it with a button back. Under the list and the screens (not a thread) `shell/PhoneTabs.tsx` draws the bottom tabs:
Threads and the `views.foot` slot, with More for what passes five; which tab is lit and what a
press does is `state/phoneTabs.ts`. A press on the shown screen's tab remounts it (its `key`), so a
screen that keeps what it opened inside in React state returns to its root. A thread opened there
pushes an entry of the browser's history, so the system's back returns to the list. Above both stand the
registry's `narrowBarItem`s (the activity line of `modules/thread-list`), the phone's counterpart
of `sidebarFootItem`. It switches to the opened
side on every `visits` tick of the store, which counts each going somewhere (also to the thread
already selected). The Settings screen turns its column of tabs into a strip above the pane that scrolls
sideways, and scrolls the open tab into view. A block's row on its Layout tab puts its controls on a line under the
block's name, and a plugin's card leaves out the "bundled" badge. A card on a thread's Agents tab moves the agent and the time under its
title. Rows of the thread list are dragged with a mouse only, so a finger scrolls the
list. A dialog (`DialogContent`) is never taller than the screen and scrolls inside, and on a
touch screen (`TOUCH_SCREEN` in `ui/dialogFocus.ts`) it focuses itself rather than a text field, so
the keyboard does not cover it and does not jump the page away under a tap on a select. There the
interface scale (`modules/settings/scales.ts`) is the browser's own zoom, set through the viewport
tag (`ui/viewportZoom.ts`): under CSS `zoom` on the root, Floating UI scales every popup's offset
twice, so a list runs off the screen and the browser pans the page after it. Anchored popups keep
`POPUP_EDGE_GAP` (`components/ui/popup.ts`) from the screen's edges, and a select's list opens
beside its trigger, never over it (`alignItemWithTrigger` is off by default): that mode places the
list by the layout viewport and its own 5px margins, which a phone's browser does not keep to. `public/` holds the web manifest and icons a phone uses to add the page to its home screen.

To try it, build the frontend (`pnpm build` here), start the dev daemon (`./dev`, which serves
`apps/desktop/dist`), then `./dev qcc remote enable --listen 127.0.0.1:7470` and open the link of
`./dev qcc remote pair`; a narrow browser window or the device toolbar of the browser's developer
tools shows the phone's layout.

## Plugin UI

Plugins of the daemon contribute through the same registry. `modules/plugin-ui` reads
`ui.contributions` on every connection and turns each entry into a registration: a
block (an `app` view becomes a block of the screens, a `threadTab` a thread block
offered for all threads or only for the plugin's own providers, a `threadPanel` the
same in the panel beside the thread; the user can move
either to any slot that fits it, like a built-in block; its icon is looked up by name in
`modules/plugin-ui/icons.ts`, puzzle if unknown) or the renderer of the plugin's
extension items. What a plugin draws is a tree of UI nodes;
`ui/kit/NodeView.tsx` draws the closed set of node types with the app's own components
and ignores everything else, so a plugin's view is data and never code.

A view can also be a page of the plugin's web bundle (`web` in the contribution).
`modules/plugin-ui/PluginWebView.tsx` shows it in a sandboxed frame served by the
backend under `qcc-plugin://<plugin-id>/`: an origin of its own, a response policy
without network access, no bridge to the shell. The page reaches its plugin through
`postMessage({ qcc: 1, id, action, value })`; the app forwards it as `ui.action` for
that plugin only and posts the answer back.

Adding a node type means adding a case to `NodeView` and a builder to
`crates/qcc-plugin-sdk/src/ui.rs`.

A view is asked for again when its thread settles and when its plugin says it changed
(`ui.changed`, counted per view and per thread in `state/uiChanges.ts`).

Plugin commands (`command.list`) go the same way: `modules/plugin-commands` registers
each as a palette command, offers the ones that act on a thread in the thread's context
menu (a plugin with many gets a `submenu`, see `ThreadMenuItem`), and asks for their parameters in a dialog before `command.run`.

Rules that keep modules independent:

- A module talks to the daemon through `store().api.call(...)` and reads state with
  `useApp(...)`. It does not reach into another module's files; shared pieces go to
  `src/ui/kit`.
- Per-thread contributions get a `ThreadContext` (`thread`, `timeline`, `provider`,
  `parent`, `children`) and
  decide with `when` whether they apply. The shell never asks which provider or which
  environment a thread has.
- A block does not assume its slot: it may be a screen today and a narrow panel tab
  tomorrow. Draw for any width, and keep block ids stable, since the user's layout
  remembers places by them.
- A timeline item without a renderer is shown as its data, so a new item kind is
  visible before anyone draws it.
- The timeline is virtualized (`@tanstack/react-virtual`): only entries near the view
  are mounted, so a renderer is unmounted when its item scrolls away. State that should
  survive that, like whether something is unfolded, goes through `useRemembered` from
  `src/ui/kit` instead of `useState`; `ItemTrace` already does this.
- Safari, which shows the app on a phone, has no scroll anchoring. Something in the timeline that opens or closes on a
  click calls `keep(element)` from `useKeepInPlace` (`src/ui/kit`) right before the
  change: the element stays put on the screen, and the timeline stops following its end
  until the reader scrolls. Do not put a box that scrolls by itself into the timeline:
  it takes the wheel from it; show the start and a button for the rest, as `Code` in
  `AgentTrace.tsx` does.
