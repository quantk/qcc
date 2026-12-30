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
                  delegated threads (children.ts: states, counts, filters of the Agents section)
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
| `main.cts` | the window, the commands the page may call, the schemes `qcc-app`, `qcc-plugin` and `qcc-mockup` |
| `preload.cts`, `bridge.cts` | `window.qccDesktop`, all the page gets: `invoke`, `on`, `pathForFile` |
| `daemon.cts`, `launch.cts` | the connection, and starting `qccd`: `QCC_DAEMON_BIN`, else the one beside the app, else from `PATH` |
| `env.cts` | takes what Electron, an AppImage and our launchers put in the environment out of the daemon's and the editors' |
| `editor.cts` | editors, `xdg-open` and `open` |
| `policy.cts` | the content security policies, where a page may go, and what a page of the browser may do |
| `guests.cts` | the pages of the [in-app browser](#in-app-browser): the one place that holds their `webContents`, by thread |
| `agent.cts` | [agents at work](#agents-on-a-page) on those pages: `qcc browser` commands one after another, who has the page, which sites it may be on |
| `drive.cts`, `snapshot.cts` | how a command is done on a page, and the page as text with its refs |
| `permissions.cts` | the sites the user allowed agents, by project and [profile](#browser-profiles), and the file that keeps them |
| `fileServers.cts` | [the files of a thread's folder](#files-served-to-pages), served to the browser |
| `media.cts` | [videos and sounds](#videos-sounds-and-3d-models) of a thread's files, served to the window |
| `profiles.cts` | the browser's profiles, who uses which, what the user has set for the browser, and the file that keeps it |
| `browser.cts` | the commands of the settings and the profile menu: profiles, imports, permissions |
| `import/` | [cookies from other browsers](#importing-cookies) |
| `commands.cts` | the commands as `qcc-protocol` has them; `src/api/browser.test.ts` compares the two |
| `inspect.cts` | functions sent to such a page as text: the element at a point, its source file, scrolling |
| `shared.mts` | what the main process and the page must agree on: loopback hosts, how a shortcut is matched, which profile a thread has |
| `menu.cts` | the menu of macOS, without which copying and quitting have no keys, and the one of a right click |
| `releases.cts` | asks GitHub for the latest release |
| `tauriStorage.cts` | takes over what the window kept up to 0.12, when it was Tauri's; may go once nobody updates from there |

Modules reach it through `src/api/backend.ts` only. A new command is an entry in `commands` of
`main.cts` and a method of `backend.ts`; check its arguments, as they come from the page.

What keeps a page harmless stays as it is: `sandbox` and `contextIsolation` on, no Node in the page,
a content security policy without the network, no navigation, no new windows, commands from the
app's own frame only. The pages of the in-app browser are not the app's and have rules of their
own ([below](#security)). A packaged app also has Electron's fuses set (`electron/build/package.mjs`):
no `ELECTRON_RUN_AS_NODE`, `NODE_OPTIONS` or `--inspect`, code only from `app.asar`. It has no
developer tools; under `./dev desktop` they open with Ctrl+F12.

`./dev desktop` serves the page from Vite, through the app's own scheme, so its origin, storage and
policy are those of the built app. What changes in `src/` reloads; for `electron/` run it again.

Packages are made by `electron/build/package.mjs` and tried by `electron/build/smoke.mjs`, which
starts a built app with temporary directories and looks whether it connects to its own daemon; see
[Releases](../../docs/releasing.md#making-a-release). In the Nix shell and packages Electron comes from
nixpkgs. Keep the `electron` package in `package.json` equal to its version: releases download
that one, and the types come from it.

## Interactive mockups

The page of an ```` ```html interactive ```` block is an agent's text, so its scripts are strangers. The
usual preview (`PreviewFrame`) is a `srcdoc` frame of the app's origin without scripts, which the app
reaches into. A page with scripts gets none of that:

- The frame (`ui/kit/InteractivePreview.tsx`) has `sandbox="allow-scripts"` and never
  `allow-same-origin`. A `srcdoc` would inherit the app's policy, which forbids inline scripts, so it
  loads a shell, `public/mockup.html`, with a policy of its own: `MOCKUP_CSP` in
  `electron/policy.cts` and in `crates/qcc-daemon/src/remote/gateway.rs`; a test compares them.
- The app posts the page to the shell once, and the shell writes it into its document. Back come only
  messages, taken from that frame's window alone and read by `state/mockup.ts`: `ready`, `height`,
  `values` and `escape`, checked, limited in size and counted. A second `ready` means that the page
  went elsewhere, and it is stopped.
- The app's `frame-src` decides where the frame may go, whatever the page does with `location`.
- The policy does not cover WebRTC, DNS lookups and prerendering. In the window its session has no
  network (`noNetwork`: a proxy that is not there) and Blink does not look names up ahead. So what
  the main process asks of the network goes through a session of its own, `outside()` in `main.cts`.
  In a browser the gateway sends `Connection-Allowlist: ()`; one that does not know it shows the page
  without scripts (`mockupScripts`).
- In the window every frame has a host of its own, `qcc-mockup://m1/`, and so a process of its own: an
  endless loop hangs that page alone, and removing the frame ends the process.
- Full screen is the same frame, its `<dialog>` made modal: a frame moved in the document or made
  again would lose its state.

## Outputs that come cut

The backlog of a thread is asked for as a brief timeline (`BriefTimeline` in
`crates/qcc-protocol/src/methods.rs`): the long outputs of finished steps come as excerpts, marked
by `Item.cut`. Events that arrive while the thread is open are whole.

- What is shown without unfolding must be the same as with the whole output. An excerpt has the
  first and last lines and those that match `TELLING_LINES` of `state/briefTimeline.ts`. Code that
  reads anything else off `item.output` adds the pattern of its lines there, exported beside the
  code that reads them, and a case to `state/briefTimeline.test.ts`. The core knows none of this: it
  gets the patterns with the request, in the syntax of Rust's `regex`.
- What shows, copies or quotes an output takes it from `useOutput` (`ui/kit/OutputRest.tsx`) or
  `readOutput` of the store, which read the whole once and keep it.
- Never cut a brief timeline short by `seq`: what a later event finished or replaced has already
  been taken out of the earlier ones. To see a thread as it was, as a fork does, ask with `until`.
- `state/fixtures/brief-timeline.json` is what the daemon makes of `brief-journal.json`, and
  `brief-fork.json` what it makes of it up to the end of the first turn. A test on each side holds
  to them; the head of `briefTimeline.test.ts` says how to write them again.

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
`--text-count`, `--text-xs`, `--text-code`, `--text-compact`, `--text-sm` … `--text-2xl`) and `--text-scale`, which the app's own pixel font sizes in
`styles.css` multiply by (`calc(12.5px * var(--text-scale, 1))`). A new fixed size that should
follow the timeline uses the same form; arbitrary `[13px]` values do not scale.
`.timeline-text-input` scales only the text of the composer, not its frame.

An endless animation — `animate-pulse`, a `@keyframes` of one's own with `infinite` — changes
ten times a second, not on every frame of the screen, and all of them change together:
`ui/animationClock.ts` holds each to one clock as it starts, so that any number of them
costs about ten frames a second. A new one needs nothing for this, and its CSS keeps its
duration and curve. What plays a few times and is over stays smooth; so does what JavaScript draws
frame by frame, like the wave of a voice recording.

Ten steps a second suit what changes where it stands, like a dot that dims. What moves jerks in
them, so either it does not move or it is smooth:

- Whatever may go on for long is shown by `Spinner` of `ui/kit`: its light goes from ray to ray.
- The line of a running step has `sweep` (`theme.css`), a light that runs over the text. It is
  smooth, as is `animate-spin`, which is only for the arrow of a refresh button: both move by
  `transform` alone, which the compositor does without the page painting anything. A light made by
  the text's own background, as `shimmer` does, takes twice the processor time.

### Design tokens and primitives

The scales are in `theme.css`; use them rather than new numbers. The window and a phone share
the same components: only the layout differs, through the `narrow:` variant (below 720px, the
same width as `NARROW` in `state/layout.ts`).

| Scale | Tokens (Tailwind classes) |
| --- | --- |
| Spacing | Tailwind's 4px step; `px-gutter` (16px, a screen's edge on a phone), `gap-item` (8px, between controls), `gap-group` (12px, between groups) |
| Text | `text-meta` (= `text-xs`, 12px): metadata; `text-compact` (13px): secondary text such as hints, sidebar rows and small buttons; `text-sm` (14px, 15px on a phone, as the body): the main text; `text-base` (16px): the title of a panel or a dialog; `text-lg` (18px): the title of a screen. Fields are 16px on a phone, or a phone's Safari zooms in on focus |
| Text, the named exceptions | `text-count` (11px) for counters and times, and the names under a phone's tabs; `text-code` (the size of `--timeline-mono-text`) for paths and code outside the timeline. Big figures (the tiles of Metrics and MCP, the Context and Activity panels), the letters of an agent's badge and the timeline's own sizes are listed with their reasons in `scripts/check-design.mjs` |
| Control height | `h-6` (24px, `size="xs"`) in a row, `h-7` (28px, `size="sm"`) in headers and panels, `h-8` (32px, the default) in forms. Take it from `size`, not from `className`. A phone's taller targets (`narrow:h-11`, `touch-hit`, `min-h-touch`) stay |
| Corners | `rounded-control` (8px: buttons and fields of any size), `rounded-card` (12px), `rounded-sheet` (16px: dialogs, sheets); `rounded-xs` and `rounded-sm` for marks smaller than a control |
| Timeline steps | A step's line (a command, an edit, a read, a tool, thinking, a group of steps) is `text-(length:--timeline-step-text)` (13px, 14px on a phone), muted; a path, a command or a tool's input in it is `TraceCode` (monospace, `--timeline-mono-text`, 0.96 of the step); outputs, diffs and code blocks share that monospace size; inline code in Markdown is `0.9em` of the text around it. Both follow the timeline text size. Write the `text-(length:…)` form |
| Color of secondary text | `text-muted-foreground` (`--text-muted`), and `text-faint` (`--text-faint`) for line numbers, counters and quiet icons; both keep 4.5:1 on `--bg`, `--panel` and `--raised` in both schemes. Do not dim them further with `/70` |
| Touch | `touch-hit` gives a small control a 44px (`--touch-target`) tap area on a phone without growing it: every icon `Button` has it; `data-touch-hit="off"` opts out where the area would cover something else (a diff's line). `min-h-touch` for rows |
| Motion | `duration-(--motion-fast)` (120ms: hovers, popups) and `duration-(--motion-base)` (200ms: sheets), `ease-standard` |

Import `cn` from `@/lib/utils`, never from the `cn` package. The package takes a `text-*`
it does not know for a color, so `cn("text-meta", "text-muted-foreground")` would lose the
size; ours is told our sizes and radii. A new `--text-*` or `--radius-*` token goes into that
list too.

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

### Parts of a screen

A screen is made of these, from `ui/kit`, so that neighbouring screens match. Do not write
another header, section label, card or empty state by hand.

- `ScreenHeader`: the title (18px, semibold), an optional `description` under it (the header
  is then taller than its 55px) and `actions` on the right, `sm` buttons. `screenColumn` is
  the 720px column a screen's content stands in (Automations, MCP servers, Skills,
  Settings); Metrics and Memory use the whole width.
- `SectionHeading`: a section's label, 12px in capitals, with an optional `count`, `info`
  popover, `hint` and `actions`; `sectionLabel` is its class for a label that is not a heading.
- `Card` (`cardClass` for another element): the card color, 12px corners and a border.
- `EmptyState` for a screen or a list with nothing in it, `EmptyLine` for a quiet line in a
  small place.

A plugin's screen gets the same header from the tree it draws: `screenHead`
(`state/pluginNodes.ts`) takes a `heading` with a description at the top, and the buttons
beside it, out of the tree and `PluginView` draws them as `ScreenHeader`.

### The check of the scale

`pnpm check:design` (part of `scripts/check-desktop.sh`) fails with a file, a line and what
to take instead on:

- an arbitrary text size (`text-[13px]`, `text-[0.8rem]`), a text size above `text-lg`, or
  an arbitrary radius (`rounded-[6px]`);
- a height or a text size off the scale given to `Button`, `Input`, `InputGroup`,
  `SelectTrigger`, a toggle or a picker through `className`, also from a constant;
- a `font-size` in px or rem off the scale in a stylesheet, or a numeric `fontSize`;
- `cn` imported from the package.

`EXCEPTIONS` in `scripts/check-design.mjs` lists what is off the scale on purpose, each
with its reason; an entry that no longer matches fails too. It does not look at
`border-radius` in `styles.css`, at spacing or at colors.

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
| `thread.tabs` | tabs over the conversation; with the timeline alone in it there is no strip | the thread |
| `thread.panel` | the side panel of a thread: pinned at its left end, or offered by its "+" menu | the thread |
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

In `thread.panel` the order says one thing more: a block with a negative order is **pinned**
(`isPinned`), the others are offered by the "+" menu and shown in a tab once asked for. So orders
stored before there were pinned blocks still mean what they meant, and nobody's panel fills up.

The side panel can be drawn over the whole thread (`store().expandPanel(thread, true)`, the button in
its strip), whichever tab it shows. Under it stays what the thread's blocks leave there
(`whenCovered`): the timeline leaves the last reply and the composer.

### The collapsed sidebar

`store().toggleSidebar()` (the button in the sidebar's header, `Ctrl+Shift+B`) swaps
`shell/Sidebar.tsx` for `shell/Rail.tsx`, a column `RAIL_WIDTH` wide. Like the side panel's being
open it is the window's own (`state/sidebar.ts`, local storage), and the width chosen for the list
stays as it was. The rail is not a slot of its own: it draws the `views` and `views.foot` blocks
with the sidebar's buttons (`shell/ViewButton.tsx`), the `railItem`s, and the `rail` faces of the
`sidebarFootItem`s. The `sidebar` slot's sections are not shown there. The sidebar unmounts, so
what it should come back with lives outside it (the search's query, where the list was scrolled).

### Threads or reviews

The list of the sidebar shows either the threads or the started reviews (`SidebarMode` in
`state/startedReviews.ts`). The mode is not kept: `sidebarMode()` derives it from what is open and
from the layout, so every way of getting somewhere sets it. A thread is of a review when it or one of
its ancestors has `review`. Whatever walks the list as the user sees it (keys, "next thread") takes
its threads from `listedThreads(state, mode, prefs)`; what must find anything (search, palette) goes
over all of them. The groups of reviews have keys of their own (`reviews/…`), so what is folded or
pinned in one mode does not change the other.

### Threads in two listings

On connecting the store asks `thread.watch`, which lists the threads that are not archived and
the archived ancestors of those, and after the next frame `thread.list_archived` for the other
archived ones (nearly all of a long-used daemon's bytes). Those come cut down, without what the
window shows only of an open thread, so whatever is opened (`hold`) and held only cut down is
read whole with `thread.get`; `mergeThreads` never lets a cut down copy take the place of a whole
one as recent. Until the archive is in, `archivePending` is set: a thread that is not in
`threads` may only be on its way, so a view must not call such a thing empty or deleted, and
nothing kept about a missing thread is forgotten (`knowsEveryThread`). After a reconnect the
window sends the `revision` it holds, and an unchanged archive is not sent again.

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
| A block: a screen, a sidebar section, a section of the side panel, a tab over the conversation, a panel over the composer or a chip beside it | `ui.block` | `modules/metrics`, `modules/limits`, `modules/timeline`, `modules/changes`, `modules/files`, `modules/insights`, `modules/context`, `modules/lineage`, `modules/mcp`, `modules/skills`, `modules/todos` |
| A kind of tab in the side panel (a file, the diff of one file, a page), and opening one | `ui.tabKind`, `ui.openTab` | `modules/files` (`file`), `modules/changes` (`diff`), `modules/browser` (`page`), `modules/terminal` (`terminal`) |
| How the "+" menu offers a section, and what the summary and the panel's first page say of it | `menu` and `useGlance` of `ui.block` | `modules/changes`, `modules/lineage`, `modules/browser`, `modules/plugin-ui` |
| A control beside a file the window shows (the file viewer's header), with a line over an HTML preview if it has `previewNote` | `ui.fileAction` | `modules/open-in-editor`, `modules/browser` |
| Marks over code the window draws (a file in the viewer, a file's diff), fed by clicks and keys there | `ui.sourceDecorator` | `modules/code-nav` |
| A badge on a thread's row in the sidebar | `ui.threadBadge` | `modules/todos` |
| Another look at some threads, in place of the header and the conversation; the side panel comes beside it only while it has tabs | `ui.threadScreen` | `modules/reviews` |
| A control in the thread header | `ui.threadAction` | `modules/thread-controls`, `modules/lineage`, `modules/open-in-editor` |
| An entry of a thread's right-click menu (a long press on a phone) | `ui.threadMenuItem` | `modules/thread-menu`, `modules/thread-list`, `modules/projects`, `modules/plugin-commands` |
| A button on a project or folder in the sidebar, and an entry of its heading's right-click menu | `ui.groupAction` | `modules/new-thread`, `modules/projects`, `modules/thread-list` |
| Where a link in a plugin's view to a file (and line) of a thread's changes goes; without one it goes to the thread | `ui.changesOpener` | `modules/changes` |
| How a timeline item is drawn (a call that runs a sub-agent also gets its `steps`) | `ui.itemRenderer` | `modules/timeline/items.tsx`, `modules/todos` |
| Another look for some items of a kind that has a renderer: `takes` picks them, `apart` keeps them out of folded runs of steps | `ui.itemViewer` | `modules/browser` (`PageStep`) |
| An entry of the "…" menu under a reply, disabled with a reason when it cannot run; with `button`, also a button beside the menu | `ui.itemMenuItem` | `modules/fork`, `modules/rewind` |
| A line under a settled reply of the agent | `ui.replyFooter` | `modules/turn-summary` |
| A completion list in the composer, opened by a trigger character (`/`, `@`) | `ui.composerCompletion` | `modules/skills`, `modules/mentions` |
| Text put into a thread's composer at the caret of the field last written in (`insertIntoComposer`); kept in the thread's draft while no composer is drawn | `state/composerInput.ts` | `modules/voice-input` |
| A file attached to a thread's next message (`attachToComposer`), and a card on something in a page (`addPageCard`) | `state/composerInput.ts`, `state/threadNotes.ts` | `modules/browser` |
| Something drawn once for the window that must outlive every screen, over them and under menus and dialogs | `ui.layer` | `modules/browser` |
| Where links of a thread's texts go instead of the system browser; also an entry of their right-click menu | `ui.linkTarget` | `modules/browser` |
| A key the module listens for on the window by itself, so that a page inside the window gives it up; commands' shortcuts are known already | `ui.listensFor` | `modules/voice-input` |
| A command (palette, shortcut, sidebar buttons); `keys` names those the module listens for by itself, to be shown with it | `ui.command` | `modules/new-thread`, `modules/projects`, `modules/settings` |
| Keys of the Vim mode's NORMAL, with what they do and where ([below](#vim-mode)) | `ui.modeKey` | `modules/vim`, `modules/timeline`, `modules/thread-list`, `modules/tabs`, `modules/terminal` |
| A line along the bottom of the window, under every screen; without one it takes no room | `ui.statusLine` | `modules/vim` |
| A modal dialog | `ui.showDialog` | `modules/new-thread` |
| A tab of the Settings screen, after Layout (with a negative `order`, after General) | `ui.settingsSection` | `modules/secrets`, `modules/voice-input`, `modules/updates`, `modules/notifications` |
| A notice at the foot of the sidebar, above its buttons, drawn only while it has something to say; its `rail` is the icon-sized face the collapsed sidebar draws, and without one it is left out there | `ui.sidebarFootItem` | `modules/updates`, `modules/thread-list` |
| A button of the collapsed sidebar's rail, above the screens' | `ui.railItem` | `modules/thread-list` |
| The same on a phone, above every screen | `ui.narrowBarItem` | `modules/thread-list` |
| A tab of a project's dialog, after General | `ui.projectSection` | `modules/secrets` |

`openSettings(tab)` from `modules/settings` opens the Settings screen on a tab: a
section's id, or one of `GENERAL_TAB`, `AGENTS_TAB`, `PLUGINS_TAB`, `LAYOUT_TAB` from
`modules/settings/tabs.ts`. The tab chosen last is kept for the session.

A screen is a button in the sidebar, so a block gives an `icon` (a lucide component;
plugin blocks get a generic one) and may give `useBadge`, a count on the button or, on a tab of the
panel, a `dot` (a hook, called while the button is drawn). A `mark` beside the count is a dot in the
button's lower corner with its own line in the tooltip, for what waits behind the screen: the state
of the started reviews on Reviews. Whether a screen's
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
`stoppedTs` in its timeline entry; the group of steps it is folded into counts it as stopped.

What the agent does between two replies is one row, a **group of steps**
(`modules/timeline/StepGroup.tsx`). `state/traceGroups.ts` decides what goes in, what stays apart and
what the row counts; it keeps the groups that did not change, as it runs on every delta.
`state/liveSteps.ts` decides what the group under way says: the current step, and when silence is
worth a word (`COMMAND_SILENCE_MS`, `AGENT_SILENCE_MS`). A turn under way always ends with such a
group, an empty one (`NEXT_STEPS`) when no step has begun. The line of the step has its room even
then, so that nothing moves as steps begin; what the step prints is shown only unfolded. The setting
`expand_steps` changes only what is unfolded by default, never what is in a group.

Threads an agent starts through `qcc thread spawn` are drawn in the timeline as a **Subthreads**
card (`modules/subthreads/SubthreadsTrace.tsx`) instead of the commands. Which threads a step
started comes from the ids the command printed, kept only when the store knows a thread by that id
whose `parent` (or `started_by`) is this thread; the command line only tells a spawn from other
commands and, while it runs, how many threads it is about to create. It is parsed for that
(`state/shell.ts`), as commands often only mention a spawn: `--help`, a `grep`, a script they
write. Spawn steps in a row are one row of the timeline (`groupSpawns`, after `groupSteps`); a
lone one drawn elsewhere (in a group of steps, a sub-agent's log) is a card of its own through the
`command` renderer, which also draws `qcc thread wait` as a "Waiting for subthreads" line. A spawn
that found no thread falls back to the plain command. The message qcc sends a parent when its
children finish (`input/submitted` with `origin.kind === "children_finished"`, kept as `origin` on
the timeline's `user` entry) is drawn as a `ChildReport` card
(`modules/subthreads/ChildReport.tsx`): a compact row per child and the text the agent got,
folded; not as a bubble of the user's. The states, counts and segment colors are pure functions in
`state/subthreads.ts`; the colors are the palette's `--progress-*` variables
(`text-progress-done`, `bg-progress-running-segment`, …). The repository chip is `RepoChip` from
`ui/kit`, shared with the sidebar rows.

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

### Vim mode

`modules/vim` turns the keyboard into commands while `vim_mode` is set for the device. With the
setting off it listens to nothing. What it does is split so that a module can add keys without
knowing the others:

- **Keys** are registered with `ui.modeKey({ id, keys, title, context, order, run })`. `keys` are
  written as Vim writes them (`gg`, `<C-d>`, `<Enter>`), several for one action. `context` is where
  they work: `timeline`, `list`, `panel`, `screen` (a screen other than a thread), or `window` for
  everywhere, which is asked last. `run` gets the count typed in front, or null. The help (`?`) and
  the Keyboard tab draw this same list, so there is no second one to keep up. A key with a `hint`, a
  word or two (or a function that gives null while the key has nothing to do), is also offered by the
  status line (`modules/vim/StatusLine.tsx`) where it works. While its `when` is false a key is not
  there, and the next one of the same name is asked: `i` writes a message, but the terminal module
  has an `i` of its own while a live terminal is on the screen.
- **What scrolls by itself**, not by the browser, tells of itself with `scrollsItself`
  (`state/scrollers.ts`), and `j`, `Ctrl+D` or `G` in its zone go to it.
- **Reading a key** (`state/modeKeys.ts`): `latinKey` (`electron/shared.mts`), which the window's
  shortcuts use too, takes the letter by its place on a layout that has no Latin ones.
- **The mode follows the focus** (`state/keyMode.ts`, `modules/vim/listener.ts`): in a field or a page
  of the browser it is INSERT, elsewhere NORMAL. A field that takes the focus by itself when it is
  drawn asks `keyMode.fieldsMayFocus()` first, or going between threads by keys would end in it.
- **Escape comes last.** The listener is on the window and passes over a key with
  `defaultPrevented`, so whoever handles Escape must call `preventDefault()`. Dialogs, menus and
  listboxes are recognized by their roles and keep all their keys.
- **Zones** are elements with `data-zone` (`list`, `main`, `panel`). The root has `data-key-zone` only
  in NORMAL, and the styles of the zone's line (`ui/zones.ts`) and of the cursor hang on it.
- **The timeline's cursor** (`modules/timeline/useTimelineCursor.tsx`, rules in
  `state/timelineCursor.ts`) is the key of an entry, a block in it and perhaps a sentence, and never
  the DOM focus, as rows out of view do not exist. `CursorMark` in each row reads it from a small
  store and only the one with the cursor measures its block, so moving it draws two marks and no row.
- **Blocks and sentences.** `state/replyBlocks.ts` has the one rule of what a block of an answer is,
  over an abstract tree. A drawn row gives its DOM (`modules/timeline/replyDom.ts`), one out of view
  the tree its Markdown is parsed to, kept per text; so `20k` counts the blocks of rows nobody has
  drawn. A new kind of thing the timeline draws has to be a block of the same number in both.
  `state/sentences.ts` divides text with `Intl.Segmenter` and mends what it tears: file names,
  abbreviations, code.
- **A field a note is written in** has `data-note-editor`: it is INSERT though it stands in a popover,
  and closing it goes back to NORMAL at the cursor. A note's mark in the margin has
  `data-note-margin`, which the cursor's bar steps aside for.
- **Cards.** One that waits for the user has `data-waiting-card`, and one that asks for a permission
  `data-approval`, whose buttons only a fresh press of Enter confirms.

### Open tabs

The conversation always stands in the middle; what is opened beside it is a tab of the side panel: a
**kind** and a **key**, so one kind may have several tabs (files) and asking again for the same key
shows the one that is there. The strip (`shell/PanelStrip.tsx`) has the pinned blocks, then the open
tabs, the "+" menu and the button that expands the panel. A tab is closed by its cross, the middle
button, `Ctrl+W` (`modules/tabs`) or its right-click menu, and dragged to another place; the strip
scrolls sideways, and the pinned part stays in view. A block of the layout opens as a tab of the kind
`block` with its id as the key (`blockTab`); a page of the browser is of the kind `page` with its number
as the key (`pageTab`). A module draws a kind of its own:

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

`useTitle` and `useHint` stand in for `title` and `hint` where they change while the tab is open,
`useBadge` puts a dot or a count on it, `mark` draws something in place of the icon, `hidden` keeps the tab out of the strip while its content stands elsewhere,
and any module opens one without knowing who draws it:
`ui.openTab(thread.id, { kind: "file", params: { path, line } })`. It says whether the
kind is drawn at all, goes to the thread and shows its panel unless `{ select: false }`, and on a key
already open shows that tab with the new `params`; `tab.opened` counts the times it was
asked for, so a view can scroll to `params.line` again. There are no preview tabs:
each open is a tab of its own, deduplicated by key.

Each thread keeps its open tabs, their order, the one shown and the five closed last in
the store (`threadTabs`, pure logic in `state/openTabs.ts`), saved in the window's
storage (`qcc.panel-tabs`), so a thread comes back as it was left, after a
restart too. `params` must therefore be JSON. Tabs of a kind no module draws any more are
dropped at start (`dropUnknownTabKinds`); the tabs of archived threads and of threads the
daemon no longer lists are forgotten. Closing the tab shown shows its right neighbour,
else its left one, else the panel's first page. `migrateTabs` reads what versions before the panel had
tabs kept (`qcc.thread-tabs`, the section shown, the pages); it runs once, when there is no
`qcc.panel-tabs` yet.

The panel shows a tab, a pinned block or, with neither, its first page (`shell/PanelStart.tsx`): what
there is in the thread and what can be opened. `ui/panel.ts` works out what the strip and the menu
hold; `state/panelMenu.ts` gives the letters: a block's own (`menu.letter`) first, then for the others
the first letter of the title if it is free. `menu.tab` says which tab an entry opens, a new one if it likes, and `menu.open` does something else instead (a new terminal). A block with `menu.linked` is reached from elsewhere (Context from the
summary), so the menu offers it only when the user placed it in the panel.

`useGlance` is how the summary and the first page speak of a block without knowing it: a line for the
summary's Work (`WorkLine`) and cards (`GlanceCard`). It is called whenever they are drawn, so it tells
only what the window knows already and never makes a request of its own.

Back and forward (`state/history.ts`, driven by the store) remember a `Place`: the thread or
screen and, in a thread, what its panel showed — a pinned block's id, or an open tab's kind, key and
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
source, pictures from their bytes, [videos, sounds and models](#videos-sounds-and-3d-models)
as the timeline does) and puts the **Files** section in the side panel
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

### Videos, sounds and 3D models

`![…](file)` is a picture unless the file's name says otherwise (`state/media.ts`, the frontend's
copy of `media_mime` in `qcc-domain`); `ui/kit/Pictures.tsx` then draws `FileVideo`, `FileSound` or
`FileModel`. A block has its height before anything is read (`replyMedia` in `state/images.ts`,
`state/scroll.ts`), and reads nothing until it is seen. The daemon reads these files under the rules
of `thread.read_file`, in parts (`thread.read_file_range`, at most 4 MiB a call), and only files of
these names.

A player needs an address it can seek in (`ui/kit/mediaLink.ts`). In the window it is
`qcc-media://file/<id>` (`electron/media.cts`), which takes `Range` and asks the daemon for 1 MiB
at a time as the player takes it. A browser gets `thread.file_link`: a random `/media/<ticket>` of
the gateway (`remote/links.rs`), since a `<video>` cannot send the device's token. A timeline row
with something playing stays drawn out of view (`data-playing`, the virtualizer's `rangeExtractor`
in `modules/timeline`).

Models are three.js in a module worker (`ui/kit/model3d/model.worker.ts`), which only
`ui/kit/LazyModel.tsx` leads to: nothing of it is in what the app loads at start, so import the
model components from there. The window reads the file and hands the bytes over; the worker checks
them (`state/model3d.ts`: the limits, and that a `glb` refers to nothing outside itself), builds the
model and draws on an `OffscreenCanvas`. There is one such worker, so one WebGL context, at a time
(`state/oneAtATime.ts`, `turns.ts`): in a reply it draws a still picture and is ended, in the viewer
(`ModelViewer.tsx`) it draws a frame when the view (`state/orbit.ts`) changes and is ended on close.
Ending the worker is what gives the model's memory and the context back.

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

The side panel stands beside the conversation. Pinned in it is the summary (block `thread.summary` of
`modules/insights`, `SummaryPanel.tsx`): the thread's state, how full its context is, its work (the
`WorkLine`s of all blocks), its MCP servers with their switches, drawn by `ThreadMcp` of `modules/mcp`,
and where it runs (directory, environment, project, session, the parent). Qcc's skills are switched only
for all threads, on the Skills screen. Its links open Activity (turns and
their times, errors, unanswered questions, commands, and from `state/tools.ts` the tools, MCP
calls by server, skills and programs used) and Context. What the composer's chips
show (agent, model, effort, permissions) is not repeated there. Blocks that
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
`modules/changes` adds the Changes section (block `changes`): the changed files by folder
(`state/changedFolders.ts`) and beside them the diff of a thread's worktree, or of
the uncommitted work in its own git checkout,
read again whenever the agent settles an edit or a command, so it keeps up with the agent. Diffs (`ui/kit/DiffView`) are highlighted with shiki by the language the file
name suggests (`state/languages.ts`); a view adds its own rows to a diff through a
`DiffAddon`, which is how `modules/changes/review.tsx` puts comments under lines. `ChangesDiff` takes
them all as `DiffNotes`, and with `select` lets lines be picked by their numbers or text
(`modules/changes/useLineSelect.ts`): the Reviews screen draws its threads so
(`modules/reviews/useThreads.tsx`). `state/reviewThreads.ts` makes one list of `ReviewThread` out of the
findings (`Thread.prereview`), the questions (hidden threads, with the finding or discussion they are about in
`question`), the comments (`Thread.review_comments`) and the discussions of the code host (`review.discussions`,
kept by the daemon and read by `modules/reviews/useDiscussions.ts`); every count, mark and step is taken from it.
A comment the user began alone (its subject is `own`) is a thread of its own, and a question about it joins that
thread. `state/askDrafts.ts` keeps what is typed in the field under picked lines, whoever it is for.
`modules/reviews/ThreadCard.tsx` is the card of a thread, in the diff and on the page **Review**
(`modules/reviews/ReviewPage.tsx`), which lies over the diff; the diff stays mounted under it. Its two tabs are
`modules/reviews/ThreadTabs.tsx`; which one a card opens with is said by `tabFor` in `state/threadTabs.ts`. The name of the
first is that of the source the review came from, never a name in the code. The
`CodePlace` of a thread is found in the diff as it is now by its text (`state/codePlace.ts`,
`state/questionPlaces.ts`). In a panel too narrow
for both, the list folds into a button that opens it over the diff; the section goes by its own width,
not the window's.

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
A renamed file is one file with an `old_path`: the reader asks for the list with `renames` and for such
a diff with `moved`. What was said of it under another name (places, comments, a tab, a link) goes
through `state/renames.ts` first, which finds the file by either path; its two paths are drawn by
`ChangedPath` in the kit.
Where a comment goes once the code has moved is decided in `state/comments.ts`; the
comments themselves live in the store, read with `comment.list` and kept current by
`comments.updated`.

Ctrl+B or the button in the thread header shows and hides the panel. It stands beside the conversation
when the room the list of threads leaves is enough for both (`panelFitsBeside` in `state/layout.ts`,
`hooks/use-room.ts`), else it opens over the thread and Escape puts it away. All tabs share one width:
the user's or, until they drag its edge, half of the room (over the thread, where it need not leave any
room, a fixed one).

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

### In-app browser

`modules/browser` shows the pages beside a thread, each in a `<webview>`. `researches/in-app-browser.md`
(Russian) says why that and not `WebContentsView`, and what was measured.

An element moved in the document loads its page again. So the `<webview>`s stand in a layer of the
window (`PageLayer`, `ui.layer`) and never move; a page's tab draws only the bar and an empty place with
a CSS `anchor-name`, and the layer puts the page shown there with anchor positioning,
in the same frame as the panel's edge moves. An anchor in a portal drawn after the layer would not be
found, so beside the composer the block is a chip that expands the page instead of a popover. The
page's own size is laid out in full and scaled with `transform`. Pages keep their order in the
document as others come and go.

A page is a thread and a number (`PageRef`; the window's maps go by `PageId`, both in one string). The
window gives the numbers out (`nextId` in `pages.ts`) and never one twice, as agents call tabs by them.
The tabs of the kind `page` say which pages a thread has and in what order; what else is kept of each
(address, sizes, scheme, who opened it) is in `qcc.browser-pages`. A page
the agent opens makes the tab without showing it. Closing a tab unloads the page and tells the main
process (`browser_close`): the agent's command that runs on it ends at once with the reason, and its
later ones in the turn are refused until it opens a page or goes to another tab. Where the user has
placed the browser's block in another slot, it stands there and shows one page (`currentPage`); the tabs
are kept but hidden, and the ⋮ menu lists the pages.

An element begins at `about:blank`, whoever opened it. At `did-attach` it cannot name its web contents yet
and `getWebContentsId` throws, as it does once the element is out of the document; `dom-ready` comes at
once for a blank page, however long the real one takes. Then it is bound and led to its address.

**What a page opens** is decided in the main process (`electron/openings.cts`, `Guests.opens`), where one
press of the user or the agent is good for one opening. A link or a plain `window.open` becomes a tab:
the window is asked for one more page. What needs its opener becomes a `BrowserWindow` made of the web
contents Chromium created for it: a `<webview>` cannot take these. It gets the locked preferences and the
session of its opener, is a `Guest` like any other before anything is loaded in it, and has a tab that
stands for it (`apart`), whose panel says where the page is. It closes with its opener or its tab.

Out of view a page has `visibility: hidden` and its last size: it is not laid out anew, costs no
frames, and cannot be captured. To capture one, draw it as `1px` by `1px` with `overflow: hidden`
instead; with `opacity: 0` or outside the window it is not drawn either.

Chromium keeps a scaled page only as sharp as it is on the screen, and `capturePage` stretches that
back. So pictures go through `takePicture` (`capture.ts`), never `pageOf(thread).capture` directly:
for the picture the page gets a transform of the same look whose axes have length 1 (`pageTransform`
with `full`), under a parent with `preserve-3d` and no `overflow`. The switch would make small text
twitch, so a still of the window lies over the page meanwhile. The page is not laid out anew. A
hidden page drawn as `1px` by `1px` needs the same.

| Piece | |
| --- | --- |
| `state/browser.ts` | the rules: addresses, sizes and fitting, which pages stay loaded, what a thread mentioned, where the note stands |
| `modules/browser/pages.ts` | which pages are loaded, where the one shown stands, what is open over it, what is saved |
| `modules/browser/capture.ts` | pictures of a page at its own size, however small the panel draws it |
| `api/browser.ts` | `pageOf(page)`: `load`, `go`, `find`, `inspect`, `capture`, …; nothing else talks to a page, so what stands behind it can be replaced |
| `modules/browser/profiles.tsx`, `BrowserSettings.tsx`, `ImportDialog.tsx` | the profile in the address field, the settings tab, the import; their words are in `state/browserProfiles.ts` |
| `electron/guests.cts` | the other side of it: `Guests.of(page)` has the page's `webContents` |
| `electron/openings.cts` | what a page may open: a tab, a window or nothing |

The main process tells the state of each page (`browser-page`): address, title, history, failure,
problems. When a loopback server refuses the connection, it asks the port every second and
reloads the page when it answers. Keys the window acts on (`windowShortcuts` and the browser's own)
are taken from the page in `before-input-event` and pressed again on its `<webview>` element, from
where they go the way of any other key. Picking draws its marks in the window, over the page:
the page is asked what is at a point in fractions of its viewport, from an isolated world, and gets no
events and no elements of ours. Only `sourceAt` runs in the page's own world, as frameworks leave
their marks there. A color scheme goes through `webContents.debugger`; open developer tools do not
disturb it, nor picking.

#### Files served to pages

`fileServers.cts` is a static server on `127.0.0.1` for a folder, started by "Open in browser"
(`files_serve`, `openFile` in `pages.ts`); what it serves is in
[the user's documentation](../../docs/browser.md#a-page-made-of-the-threads-files).

- A server answers only with its token in `x-qcc-files-token`. `Guests.restrict` adds it in
  `onBeforeSendHeaders` to the requests of the browser's own sessions, so it is in no address,
  cookie or storage. Cookies would not do: they do not tell the ports of one host apart. As the app
  adds it to every request, the server refuses by `Sec-Fetch-Site` what another origin's page asks
  for, except a top-level navigation.
- What git ignores is asked of the daemon (`thread.list_dir` with `include_ignored`), so the rules
  are those of the Files tab. A new exception belongs in `FileServer.serves`, with a test.
- The window says which servers its tabs need (`files_keep`). A server it has never named is not
  closed, as its tab may be on the way; `seen` names one just given.
- A tab keeps `served` (the file and the origin) in `qcc.browser-pages`. `load` starts the server
  again by it, asking for the old port, and `moveServed` rewrites the tabs if the port is another.

#### Browser profiles

A **jar** is one set of cookies and storage, that is, a partition of Electron (`browserPartition` in
`policy.cts`). `cookieJar(profile, project)` in `shared.mts` names it: the project's own for "Separate
for each project" (`EACH_PROJECT`), `own:<id>` for a named profile. A project's jar must go on giving
the partition it always gave: the user's sign-ins are in it.

The main process keeps profiles and choices and tells the window of every change
(`browser-profiles`). An element keeps its partition for good, so `followProfiles` (`pages.ts`) makes the
pages of a thread anew when its jar is another: the one in view at once, the others when they are shown.
The main process does not wait for that: `Guests.at(page, jar)` finds a page only with the session of the jar that is asked for, so no agent's
command reaches the old page in between.

A deleted profile is erased at once; its folder in `Partitions` can only be deleted while no session
holds it, so it is noted (`erase`) and goes at the next start.

#### Importing cookies

`electron/import` reads what other browsers keep. `browsers.cts` finds the profiles, `copy.cts` opens a
copy of a database with `node:sqlite`, `firefox.cts` and `chromium.cts` read it, `keys.cts` gets the key
(`keyring.cts` over `dbus.cts` on Linux), and `importer.cts` puts the cookies into a jar. The formats
are in `researches/in-app-browser.md`.

- Values stay in the main process. Commands return names of sites and numbers, and no error repeats
  what was read; tests look for that.
- Nothing of the other browser is opened but a copy, in a directory of mode 0700 that is removed
  whatever happens. Listing sites decrypts nothing and asks for no key.
- To try it, make profiles of your own under a temporary `HOME`, which is where browsers are looked for,
  and give the app a D-Bus session of its own. `import/fakes.ts` writes such databases.

`tldts` tells which hosts are one site. `electron/build/stage.mjs` copies it beside the main process:
it is the only library there.

#### Agents on a page

`qcc browser` reaches the page through the daemon. On connecting, the main process declares itself the
browser's host (`browser.host`; only over the unix socket). A `browser.request` notification brings a
command with a number, and `browser.answer` returns its outcome by that number; `browser.cancelled` says
that nobody waits any more, `browser.done` that the turn has ended. The daemon knows nothing of what
the commands do.

The main process does the work by itself (`Agents` in `agent.cts`). It asks the window (`browser-ask`,
served by `modules/browser/agent.ts`) only for what only the window can do: make the `<webview>`, draw
a hidden one, take a picture, set the size, and keep the focus where the user has it. It tells the
window who has which page, where the pointer is and what is asked (`browser-agent`), from which
`AgentOverlay`, `SiteQuestion` and the badges are drawn.

- **Tabs.** A thread's `Session` has the tab commands are for (`current`) and a `Tab` for each page the
  agent has had to do with: who has it, its refs, what it wanted to do. `pick` chooses the first one of a
  turn, `goTo` changes it, `done` forgets it. A tab the agent leaves for another within the turn is no
  longer held, so the user can use it, but still watched (`leave`): a window the agent works in could
  lead its opener anywhere. The user's first press or key there ends that. What a click opens is told to
  the holder of the page (`Holder.opens`) and dealt with in `settle`: the site is asked about before
  anything is loaded, and the answer names the tab.

- **Sites.** `permit` is asked before a page is loaded, before it is read or changed, and once more
  before the answer goes out. While the agent has the page, `will-frame-navigate` and `will-redirect`
  stop the page's own way to a site that is not allowed; the command asks the user and then opens the
  address itself, so a form sent there arrives as a plain `GET`. The answer comes from the app's own
  page (`browser_answer_site`); neither the daemon nor its settings know of permissions.
- **Profiles.** A command runs for a `Place`: the thread, its project and the profile at the moment it
  began, as the main process knows it. Permissions are looked up by it. When the user chooses another
  profile, `profilesChanged` cuts the running command, drops the question and gives the page to the
  user; a profile closed to agents, or the switch for all, refuses every command, `status` too.
- **Input.** The mouse goes through `Input.dispatchMouseEvent`. Keys do not: over CDP they land in the
  widget that has the window's focus, which is the message box, so they go through the guest's
  `sendInputEvent` and `insertText`. Both are trusted events. `select` and date fields are set by
  script. A press moves the focus into the page for a few milliseconds; `borrowFocus` hands what the
  user types meanwhile back to where they type, the window or another page. From page to page the focus
  goes back only by way of an element of the window (`focusThroughWindow` in `agent.ts`), and a key
  pressed in that moment is passed on to the page.
- **Refs** belong to DOM nodes (`backendNodeId`), are never given out twice in a thread, so that one of
  another tab is known for what it is, and end with the document.
- **Text of the page** goes in fields of its own (`page`, `element`, `content`); `message` holds only
  our words. The CLI prints the former between marks with a random number the page cannot know.
- A command from outside a turn has no `browser.done`, so the page is let go 10 seconds after it.

#### Security

`will-attach-webview` lets in only our partitions and replaces the element's `webPreferences`:
sandbox and context isolation on, no Node, no preload, no `webviewTag`. Each project and each named
profile has a partition of its own (`persist:qcc-browser-…`). What Electron allows by default is refused for each such session,
as a new session has none of the app's handlers: every permission but `clipboard-sanitized-write`,
navigation to anything but `http`, `https` and `about:blank` (redirects included), tabs and windows
without a press, more than four windows of a thread, downloads without a click. A window a page opens
has the same preferences, session and guards, and nothing it asked for but its size. The schemes `qcc-app` and `qcc-plugin` are
served to the app's session only, and commands are answered only to the app's own page. The rules are
in `policy.cts`, with tests. What a page says of itself (names, text, errors) is cut where it is read
and quoted in the message (`noteMarkdown`), so that it can neither end the quote nor write markdown.

### Terminals

`modules/terminal` draws the terminals of a thread with xterm.js. The shells and their emulator, Ghostty,
live in the daemon (`crates/qcc-terminal`), and the window is one of several viewers:
`researches/terminal.md` (Russian) says why, and has the protocol and what was measured.

`live.ts` follows `terminal.watch` for all threads and keeps a tab for each terminal: one without a tab
would be a program nobody sees. A `Screen` (`screen.ts`) lives only while its tab is shown and is made
from a snapshot each time. xterm.js comes with the first of them (`lazy`), and draws with WebGL where
that works.

What is drawn has to be what the daemon has, so xterm.js is held to it:

- **It never answers a program** (`silence.ts`). The daemon's emulator does; a second answer would be
  typed into the program, and a snapshot would have old questions answered anew.
- **It counts columns as Ghostty does** (`widths.ts`). The table comes from Ghostty itself:
  `QCC_UPDATE_FIXTURES=1 cargo test -p qcc-terminal --test fixtures` writes `ghosttyWidths.json` and
  `ghostty.fixture.json`, with which `widths.test.ts` compares screens. Run it when the vendored Ghostty
  or xterm.js changes; the few differences that stay are listed in the test.
- **Its size changes only where the daemon says so in the stream** (`stream.ts`), with the place of the
  cursor, as the two reflow lines differently. `resize` of xterm.js parses at once what still waits, so
  the stream keeps a queue of its own.
- **It acknowledges what it has parsed** (`terminal.ack`). The daemon sends no more than 512 KiB ahead.

`keys.ts` says which keys stay the window's. `finder.ts` goes around a bug of the search addon. Pasting
from the menu goes through the main process (`paste`), so the page needs no right to read the clipboard.
The colors are the `--ansi-*` tokens of `styles.css` and the theme's own; `look.ts` turns them into what
xterm.js knows and tells the daemon, which answers programs that ask.

The xterm.js packages are one set of betas, pinned: `addon-unicode-graphemes` needs one, and mixed
versions do not work together. Update all of them at once.

### Voice input

`modules/voice-input` is the **Voice input** block (`voice-input`), a `chip` in `thread.composer`
before the agent's chips, and the **Voice** tab of the settings (`VoiceSettings.tsx`).

- **What can be used** is `status.ts`: `voice.status`, asked when the plugins change, on
  `voice.updated` and when the window gets the focus (at most every 10 s, as an agent's sign-in
  changes without qcc knowing). The button is hidden where the page cannot record or no plugin has a
  recognizer, and leads to the settings while the chosen one cannot be used (`voiceOffer`).
- **Sound** is `capture.ts`: an `AudioWorklet` (`capture.worklet.js`, loaded as it is, so plain
  JavaScript) hands over 16 kHz mono PCM, 50 ms at a time. The same graph feeds a `MediaRecorder`
  (webm/opus or mp4, 32 kbit/s) for recognizers that take whole recordings. The microphone can change
  while it records. Which one is `state/microphones.ts`, kept in the window's own storage and not by
  the daemon, as it is the device's.
- **The recording** is `recorder.ts`, one for the window: for a `live` recognizer the sound goes out
  as it comes (`liveSession.ts`: `voice.open`, `voice.audio`, `voice.finish`), for others whole at the
  end (`voice.transcribe`). It keeps the sound of a recording that gave no text, in memory, to try
  again. A recording begun with a live recognizer stays with it, whatever is chosen meanwhile. The
  phases and their moves, the shortcut's keys and the error sentences are `state/voiceInput.ts`.
- **The bar** (`RecordingBar.tsx`, `Wave.tsx`) stands in for the composer's lower row, which stays
  mounted behind it. The loudness changes too often for React: the wave reads it while drawing.
- **The words** are placed by `state/spokenText.ts`: the capital letter, the period and the spaces by
  what stands around the caret. Live and final text both go through it, so that nothing jumps at the
  end. Live text is drawn over the field (`SpokenText.tsx`) and is never in it, so dropping a
  recording leaves the text and its undo history alone. The final text goes in through
  `insertIntoComposer` with `spoken`.

The shortcut (Ctrl+Shift+Space: held, it records until let go; tapped, it toggles) and Escape are
caught on the window in the capture phase while the chip is drawn, which is for the shown thread
only. Leaving the thread mid-recording ends it, and the text lands in that thread's draft.

The shell grants the page the microphone (`electron/main.cts`; nothing else is granted, and
plugins' iframes, of another origin, stay off it). To try it without one, start the app with
`--use-fake-device-for-media-stream`, which records Chromium's fake device (beeps), or a WAV file
with `--use-file-for-fake-audio-capture=<file>` as well. The `provider-echo` plugin with its
`transcribe` setting on (`qcc plugin set provider-echo transcribe true`) has two recognizers that
need no service or model: **Echo whole** turns a recording into `heard <n> bytes of <type>`, **Echo
live** counts the bytes as they come.

## In a browser

`main.tsx` picks the transport: in the app's window (`native` from `src/api/platform.ts`, which
looks for the shell's bridge) the backend's `rpc` command and events, in a browser `WebSocketApi`
(`src/api/web.ts`), which implements the same `Api` against `/ws` of the page's own host. It sends
the device's token as its first message, keeps the daemon state (`connecting`, `connected`,
`disconnected` with a reason) as the backend does, reconnects with a growing pause and at once when
the page becomes visible again, and gives up on a token the gateway refused (close code 4401). The
token comes from `#pair=<token>` in the address, which it removes at once, and lives in local
storage (`qcc.remote-token`). Videos and sounds are played through
[links](#videos-sounds-and-3d-models) of their own.

What needs the backend is the business of the module that uses it, not of the shell: a module
checks `native` and registers less (`open-in-editor`, `updates`, plugin web views
in `plugin-ui`), or draws a control only with it (Browse… buttons), or does it the browser's way
(`ComposerAttachments` picks files with an `<input type="file">` and sends their bytes, `Markdown`
opens links with `window.open`). `modules/remote` is both sides of remote access: the Settings tab
that turns the gateway on and pairs devices in the window, and in a browser the pairing dialog (when
the daemon state says the page is not paired) and the "This device" tab. In tests `native` is
false; a test of desktop behavior mocks `../../api/platform` (see `modules/plugin-ui/index.test.ts`).

### Notifications

`modules/notifications` shows the daemon's `notification.show` as a system notification in the
window; in a browser it has the Settings tab that turns Web Push on. `src/api/push.ts` keeps the browser's
subscription and the daemon's the same: on every connection it subscribes again if either has lost
its own. `src/state/push.ts` says why a browser cannot have notifications.

`public/sw.js` is the service worker, plain JavaScript served as it is. It shows a push, opens its
thread on a click (a message to an open page, else `/#thread=<id>`) and, when the browser replaces
the subscription with no page open, tells the daemon over a WebSocket of its own; the token and the
key for that are in the cache `qcc-push`, as a service worker cannot read local storage. It has no
`fetch` handler on purpose: the app is never cached, so a new build is there on the next load.

`src/state/attention.ts` tells the daemon which thread the user looks at (`attention.set`), in the
window as in a browser, so that nothing is pushed about it.

### On a phone

Below 720px (`NARROW` in `state/layout.ts`; the window's minimum width is larger) the shell shows
one column: the sidebar (never collapsed there), or what was opened from it with a button back. Under the list and the screens (not a thread) `shell/PhoneTabs.tsx` draws the bottom tabs:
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
block (an `app` view becomes a block of the screens, a `threadTab` or a
`threadPanel` a section of the side panel, offered for all threads or only for the plugin's own
providers; the user can move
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
