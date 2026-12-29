// The extension points of the window. Everything beyond the bare shell is a contribution:
// built-in views register here exactly as a plugin's panel does, so nothing built in has a
// private way in. Blocks give a default placement; which slot shows them is the layout's call.

import { type ComponentType, type ReactNode, useEffect, useLayoutEffect, useRef, useSyncExternalStore } from "react";

import { pressesShortcut } from "../../electron/shared.mjs";
import type { Item, Project, ProviderInfo, Thread } from "../api/protocol.gen";
import type { Placement } from "../state/blocks";
import type { Bound, Condition, KeyContext } from "../state/modeKeys";
import type { Found, Word, WordChars } from "../state/sourceText";
import type { ClosedTab, OpenTab, TabParams } from "../state/openTabs";
import { store } from "../state/store";
import type { Timing } from "../state/durations";
import type { ThreadGroup } from "../state/selectors";
import type { StatusTone } from "../state/status";
import type { ItemEntry, Timeline } from "../state/timeline";

export type ThreadContext = {
  thread: Thread;
  /** Absent until the thread's events are read. */
  timeline: Timeline | undefined;
  provider: ProviderInfo | undefined;
  parent: Thread | undefined;
  /** Oldest first. */
  children: readonly Thread[];
};

/**
 * A unit of UI that can stand in any slot whose context it fits. `placement` is only the
 * default: the user's layout (`state/blocks.ts`) may move, reorder or hide it.
 */
type BlockBase = {
  /** The layout remembers places by it. */
  id: string;
  title: string;
  /** A null slot: offered, but not shown. */
  placement: Placement;
  /** Tells it apart in the layout settings. */
  hint?: string;
  /**
   * Drawn where the block is a button or a tab of the side panel, with the title as its tooltip;
   * without one the title is shown instead.
   */
  icon?: ComponentType<{ className?: string }>;
  /** Called as a React hook while the button is drawn, so it may read the store. */
  useBadge?: () => ViewBadge | null;
};

export type AppBlock = BlockBase & {
  scope: "app";
  render: ComponentType;
  summary?: ComponentType;
};

export type ThreadBlock = BlockBase & {
  scope: "thread";
  when?: (context: ThreadContext) => boolean;
  render: ComponentType<ThreadContext>;
  /**
   * Its face as a chip beside the composer; a click shows `render` in a popover. An element
   * marked `data-attention` tints the chip, for something that waits for the user.
   */
  summary?: ComponentType<ThreadContext>;
  /** Beside the composer, drawn instead of the chip and popover made from `summary` and `render`. */
  chip?: ComponentType<ThreadContext>;
  /** What stays of it under a side panel expanded over the whole thread (`store().expandPanel`). */
  whenCovered?: ComponentType<ThreadContext>;
  /** How the side panel's "+" menu offers it. */
  menu?: BlockMenuEntry;
  /** Called as a React hook where the thread is told of in short. Null: nothing worth telling. */
  useGlance?: (context: ThreadContext) => Glance | null;
};

export type BlockMenuEntry = {
  /** Instead of the block's own title. */
  title?: string;
  /** The key that opens it while the menu is open, a capital Latin letter. Without one the block
   *  gets the first letter of its title if nothing else has it. */
  letter?: string;
  /** Beside the title, from what the app knows already: a menu reads nothing. Called as a React hook. */
  useBrief?: (context: ThreadContext) => string | null;
  /** The tab it opens, a new one if it likes; by default one that shows the block. Asked only when it is to be opened. */
  tab?: (threadId: string) => ClosedTab;
  /** Instead of `tab`: opens it itself, for one that is there only after a while. */
  open?: (threadId: string) => void;
  /** Left out of the menu, as something else in the panel links to it, unless the user has placed it there. */
  linked?: boolean;
};

export type Glance = {
  /** A line of the thread's summary. */
  work?: WorkLine;
  /** What a side panel without tabs offers to open. */
  cards?: readonly GlanceCard[];
};

/** `value` links to the block, `note` stands after it. `order` among the other lines. */
export type WorkLine = { label: string; value: string; note?: ReactNode; tone?: GlanceTone; order: number };

export type GlanceTone = "success" | "warning" | "danger";

export const GLANCE_TONE: Record<GlanceTone, string> = { success: "text-(--green)", warning: "text-(--orange)", danger: "text-(--red)" };

export type GlanceCard = {
  key: string;
  title: string;
  text?: ReactNode;
  tone?: GlanceTone;
  /** Instead of showing the block. */
  open?: () => void;
};

export type Block = AppBlock | ThreadBlock;

export function blockApplies(block: Block, context: ThreadContext): boolean {
  return block.scope === "app" || (block.when?.(context) ?? true);
}

export type TabProps<P extends TabParams = TabParams> = ThreadContext & {
  params: P;
  /** `opened` counts the times it was asked for: a view may scroll again to `params.line`. */
  tab: OpenTab;
};

export type TabMarkProps<P extends TabParams = TabParams> = { params: P; threadId: string; className?: string };

/**
 * A kind of tab the user opens by an action, as many as they like. Unlike a block it is not
 * placed by the layout; any module may open one with `ui.openTab` without knowing who draws it.
 */
export type TabKind<P extends TabParams = TabParams> = {
  /** Saved with each open tab. */
  kind: string;
  /** Opening a tab whose key is already open shows that one. */
  key: (params: P) => string;
  title: (params: P) => string;
  hint?: (params: P) => string;
  icon?: ComponentType<{ className?: string }>;
  /** Instead of `title`, for one that changes while the tab is open. Called as a React hook. */
  useTitle?: (params: P, threadId: string) => string;
  /** Instead of `hint`, for one that changes too. Called as a React hook. */
  useHint?: (params: P, threadId: string) => string;
  /** Instead of `icon`, for a kind whose tabs are told apart by it. */
  mark?: ComponentType<TabMarkProps<P>>;
  /** Called as a React hook. */
  useBadge?: (params: P, threadId: string) => ViewBadge | null;
  /** Its content stands somewhere else for now, so the tab is not shown. */
  hidden?: () => boolean;
  render: ComponentType<TabProps<P>>;
};

export type ViewBadge = {
  count: number;
  /** Something goes on there, with nothing to count: a dot marks it while `count` is 0. Hollow: it waits. */
  dot?: boolean | "hollow";
  tone?: "default" | "attention";
  /** Added to the tooltip. */
  label: string;
  /** Something besides what is counted: a dot of its own in the other corner, told of on a line of its own. */
  mark?: { tone: StatusTone; label: string };
};

/** Shown on a thread's row in the sidebar; keep it small. */
export type ThreadBadge = {
  id: string;
  order: number;
  when?: (thread: Thread) => boolean;
  render: ComponentType<{ thread: Thread }>;
};

/**
 * Fills the thread's place instead of its header and conversation, for threads that are looked at
 * another way; the first in `order` that is for the thread. The side panel comes beside it only
 * while it has a tab to show.
 */
export type ThreadScreen = {
  id: string;
  order: number;
  when: (thread: Thread) => boolean;
  render: ComponentType<ThreadContext>;
};

export type ThreadAction = {
  id: string;
  order: number;
  when?: (context: ThreadContext) => boolean;
  render: ComponentType<ThreadContext>;
};

/** `path` is relative to the thread's directory. */
export type FileContext = {
  thread: Thread;
  path: string;
  line?: number;
  /** Once the file is read and shown as source. */
  document?: SourceDocument;
};

export type FileAction = {
  id: string;
  order: number;
  when?: (context: FileContext) => boolean;
  render: ComponentType<FileContext>;
  /** A line over the preview of an HTML file, for what the action does that the preview does not. */
  previewNote?: ComponentType<FileContext & { text: string }>;
};

/**
 * In a file viewer a line has only `newLine`; in a diff an added line has only `newLine`, a
 * deleted one only `oldLine`, a context line both.
 */
export type SourceLine = {
  change?: "add" | "del" | "context";
  oldLine?: number;
  newLine?: number;
};

/**
 * Code drawn with line numbers that decorators work on: a file in the viewer or one file's
 * diff. A diff's lines are those drawn, in order, hunk headers among them as empty non-code lines.
 */
export type SourceDocument = {
  /** Unique among the documents of one view. */
  id: string;
  view: "file" | "diff";
  thread: Thread;
  /** Relative to the thread's directory, absolute for a file outside it. */
  path: string;
  /** The highlighter's name for its language (`state/languages.ts`), null when not known. */
  language: string | null;
  /** Its lines without their ends; line `n` of the document is `lines[n - 1]`. */
  lines: readonly string[];
  /** Where line `n` stands in the file; null for a line that is not code (a hunk header). */
  origin(line: number): SourceLine | null;
  wordChars: WordChars;
};

/** `line` from 1, `column` a UTF-16 offset into it. */
export type SourcePosition = { line: number; column: number };

/** A click on the text of a line: not on its number, not while text is being selected. */
export type SourceClick = {
  document: SourceDocument;
  position: SourcePosition;
  /** Null on a hunk header. */
  origin: SourceLine | null;
  /** Null on space, punctuation or past the line's end. */
  word: Word | null;
  event: MouseEvent;
};

/** Where the mouse is over the text while Ctrl (Cmd on macOS) is held: what a click would be. */
export type SourceHover = {
  document: SourceDocument;
  position: SourcePosition;
  word: Word | null;
};

/**
 * The views own the look (theme colors), so decorations of different modules agree; a new
 * look is a new kind here. `occurrence-current` is the one gone to; `link` is a word a
 * Ctrl+click would follow, under the mouse; `search` and `search-current` are what a view's
 * own find marks.
 */
export type SourceDecorationKind = "occurrence" | "occurrence-current" | "link" | "search" | "search-current";

/** It cuts through the highlighter's tokens. */
export type SourceDecoration = Found & {
  kind: SourceDecorationKind;
  /** Also a tick on the scrollbar's track, at its line. */
  ruler?: boolean;
};

export type SourceStatus = string | { text: string; title?: string; run: () => void };

export type SourceView = {
  /** It changes when the file or the diff is read again. */
  readonly document: SourceDocument;
  /** Centered when it has to scroll. */
  reveal(line: number): void;
  /** The viewer asks for `decorations` and `status` again. */
  changed(): void;
};

/**
 * One decorator's state for one document. Keys come only while the view has focus and this
 * document was the last clicked.
 */
export type SourceSession = {
  /** The view draws those of the lines in sight. */
  decorations?(): readonly SourceDecoration[];
  status?(): SourceStatus | null;
  click?(click: SourceClick): void;
  /** Null once the mouse left the text or the key was released (as far as a move shows). */
  hover?(hover: SourceHover | null): void;
  /** True: handled, and neither the other sessions nor the window see the key. */
  key?(event: KeyboardEvent): boolean;
  documentChanged?(): void;
  /** Closed, folded, or no longer changed. */
  dispose?(): void;
};

/** Marks spans of code the window draws. Each document gets its own session; asked in `order`. */
export type SourceDecorator = {
  id: string;
  order: number;
  when?: (document: SourceDocument) => boolean;
  attach(view: SourceView): SourceSession;
};

export type ItemRendererProps = {
  item: Item;
  thread: Thread;
  /** Absent where the timeline does not know. */
  timing?: Timing;
  /** For the last reply of an ended turn: the whole turn's timing. */
  turn?: Timing;
  /** When the task it ran was stopped at the user's word. */
  stoppedAt?: number;
  /** For a call that runs a sub-agent: the sub-agent's steps so far. */
  steps?: readonly ItemEntry[];
};

export type ItemContext = { item: Item; thread: Thread; timeline: Timeline | undefined };

/** An entry of the "…" menu under a timeline item; the menu shows only where some entry is offered. */
export type ItemMenuItem = {
  id: string;
  title: string;
  order: number;
  when?: (context: ItemContext) => boolean;
  /** Why it cannot run now, shown in the entry; null: it can. */
  blocker?: (context: ItemContext) => string | null;
  run: (context: ItemContext) => void;
  /** Also shown as a button beside the menu, for what should be found without opening it. */
  button?: { icon: ReactNode; label: string };
};

export type ItemRenderer = ComponentType<ItemRendererProps>;

/**
 * Another look for some items of a kind that has a renderer: steps a module can tell in words of
 * its own. The first that `takes` an item draws it, in `order`; the kind's renderer the rest.
 */
export type ItemViewer = {
  id: string;
  order: number;
  /** Asked often, and must answer the same for the same item. */
  takes: (item: Item) => boolean;
  /** Kept out of the line that long runs of steps fold into, for what is to be seen at once. */
  apart?: (item: Item) => boolean;
  render: ItemRenderer;
};

/** Drawn under a settled reply of the agent, in `order`; renders nothing where it has nothing to say. */
export type ReplyFooter = {
  id: string;
  order: number;
  render: ComponentType<{ item: Item; thread: Thread }>;
};

export type Command = {
  id: string;
  title: string;
  /**
   * `Ctrl+N`, `Ctrl+Shift+P`: modifiers then one key. Ctrl also matches Cmd. `Plus`
   * and `Minus` name those keys, with or without Shift.
   */
  shortcut?: string;
  /** Keys the module listens for by itself, where they mean the command: `N`, `Alt+↓`. */
  keys?: readonly string[];
  enabled?: () => boolean;
  run: () => void;
};

/** An entry of a thread's context menu. Entries with the same `group` stand together. */
export type ThreadMenuItem = {
  id: string;
  title: string | ((thread: Thread) => string);
  order: number;
  group?: string;
  /** Items with the same title here share one submenu, so a long contribution does not outgrow the window. */
  submenu?: string;
  destructive?: boolean;
  when?: (thread: Thread) => boolean;
  run: (thread: Thread) => void;
};

export type GroupAction = {
  id: string;
  order: number;
  when?: (group: ThreadGroup) => boolean;
  /** For screen readers. */
  label: (group: ThreadGroup) => string;
  title: string;
  icon: ComponentType;
  /** Shown only while the pointer is over the group. */
  onHover?: boolean;
  /** Makes it a toggle; a pressed one is always shown, unless the group is folded. */
  pressed?: (group: ThreadGroup) => boolean;
  run: (group: ThreadGroup) => void;
};

export type CompletionItem = {
  /** Unique within its list. */
  key: string;
  label: string;
  /** Where in `label` the query matched, to stress those characters. */
  positions?: readonly number[];
  detail?: string;
  badge?: string;
  icon?: ComponentType<{ className?: string }>;
  /** Replaces the typed token, trigger included: `/plan `, `@src/lib.rs `. */
  insert: string;
  /** What Tab inserts instead, leaving the list open (a folder without the trailing space). Absent: as Enter. */
  descend?: string;
};

export type CompletionContext = { thread: Thread; provider: ProviderInfo | undefined };

/**
 * Offered while a word starting with `trigger` is typed at the start of the message or after
 * whitespace. Several sources of one trigger are shown one after another, in `order`.
 */
export type ComposerCompletion = {
  id: string;
  trigger: string;
  order: number;
  title: string;
  when?: (context: CompletionContext) => boolean;
  /** Best first. Called as the user types; an answer that comes after a newer query is dropped. */
  complete: (query: string, context: CompletionContext) => readonly CompletionItem[] | Promise<readonly CompletionItem[]>;
  /** Called once each time the list opens for a new word: the moment to refresh in the background. */
  opened?: (context: CompletionContext) => void;
  /** Entries changed while the list is open; the list then calls `complete` again. */
  subscribe?: (listener: () => void) => () => void;
};

export type DialogRenderer = ComponentType<{ close: () => void }>;

/**
 * A part of the settings screen, ordered by `order` after the built-in ones; below zero, right
 * after General, where a phone's strip of tabs shows it without scrolling.
 */
export type SettingsSection = {
  id: string;
  order: number;
  title: string;
  hint?: string;
  render: ComponentType;
};

/**
 * Drawn at the foot of the sidebar, above its buttons, in `order`: something the user should
 * notice without it taking a section of its own. Renders nothing while it has nothing to say.
 */
export type SidebarFootItem = {
  id: string;
  order: number;
  render: ComponentType;
  /**
   * The same in the collapsed sidebar's rail: an icon button with a tooltip to its right.
   * Without one the item is left out there.
   */
  rail?: ComponentType;
};

/**
 * A button of the collapsed sidebar's rail, above the screens', in `order`: what stands for
 * something the expanded sidebar shows. Draws an icon button with a tooltip to its right.
 */
export type RailItem = {
  id: string;
  order: number;
  render: ComponentType;
};

/**
 * Drawn on a phone above whatever fills the screen, the thread list included, in `order`:
 * something to reach from anywhere, as the sidebar's foot is on a wide screen. Renders
 * nothing while it has nothing to say.
 */
export type NarrowBarItem = {
  id: string;
  order: number;
  render: ComponentType;
};

/**
 * Drawn once for the window and never taken out, whatever screen or thread is shown: for what
 * must not be made anew when it moves (a page of the browser). It lies over the screens and
 * under menus, popovers and dialogs, and places itself.
 */
export type WindowLayer = {
  id: string;
  order: number;
  render: ComponentType;
};

/** Another place than the system browser for links of a thread's texts. */
export type LinkTarget = {
  id: string;
  order: number;
  /** In a link's right-click menu. */
  title: string;
  icon?: ComponentType;
  /** Whether a plain click on the address goes here. */
  takes: (url: string) => boolean;
  open: (threadId: string, url: string) => void;
};

/** A tab of an existing project's dialog, after the built-in "General", ordered by `order`. */
export type ProjectSection = {
  id: string;
  order: number;
  title: string;
  render: ComponentType<{ project: Project }>;
};

/**
 * Keys of the Vim mode's NORMAL, where letters are commands (`docs/keyboard.md`, "Vim mode").
 * `keys` are written as Vim does (`gg`, `<C-d>`, `<Enter>`), each on its own. The help lists what
 * is registered here, so `title` says what it does.
 */
export type ModeKey = Bound & {
  id: string;
  title: string;
  /** Asked before a `window` key of the same name. */
  context: KeyContext | readonly KeyContext[];
  order: number;
  /** While it is false the key is not there, and a later one of the same name is asked. The help lists it all the same. */
  when?: Condition;
  /**
   * In a word or two, for the status line, which has room for a few: `copy`. Null while the key has
   * nothing to do where the cursor is.
   */
  hint?: string | (() => string | null);
  /** Enter and Space belong to a focused button unless this is set. */
  onControls?: boolean;
  /** `count` was typed in front (`5j`). False leaves the key to whoever else wants it. */
  run: (count: number | null) => void | boolean;
};

/** A line along the bottom of the window, under every screen; it takes no room until there is one. */
export type StatusLine = {
  id: string;
  order: number;
  render: ComponentType;
};

export type UiModule = {
  id: string;
  /** Whatever it returns undoes what it registered. */
  activate(ui: UiRegistry): void | (() => void);
};

export function itemKey(item: Item): string {
  return item.type === "extension" ? `extension:${item.kind}` : item.type;
}

/** `line` is in the file as it is now; null opens the file itself. */
export type ChangesOpener = (threadId: string, path: string, line: number | null) => void;

/** Shows a plugin's own settings. */
export type PluginSettingsOpener = (plugin: string) => void;

type Snapshot = {
  blocks: readonly Block[];
  actions: readonly ThreadAction[];
  badges: readonly ThreadBadge[];
  screens: readonly ThreadScreen[];
  commands: readonly Command[];
  menu: readonly ThreadMenuItem[];
  itemMenu: readonly ItemMenuItem[];
  itemViewers: readonly ItemViewer[];
  replyFooters: readonly ReplyFooter[];
  groupActions: readonly GroupAction[];
  completions: readonly ComposerCompletion[];
  items: ReadonlyMap<string, ItemRenderer>;
  tabKinds: ReadonlyMap<string, TabKind>;
  fileActions: readonly FileAction[];
  sourceDecorators: readonly SourceDecorator[];
  settingsSections: readonly SettingsSection[];
  sidebarFoot: readonly SidebarFootItem[];
  rail: readonly RailItem[];
  narrowBar: readonly NarrowBarItem[];
  statusLines: readonly StatusLine[];
  projectSections: readonly ProjectSection[];
  layers: readonly WindowLayer[];
  linkTargets: readonly LinkTarget[];
  /** Keys the window listens for besides the commands'. */
  keys: readonly string[];
  modeKeys: readonly ModeKey[];
  paletteShown: boolean;
  dialog: DialogRenderer | null;
  changesOpener: ChangesOpener | null;
  pluginSettingsOpener: PluginSettingsOpener | null;
};

const byOrder = <T extends { order: number; id: string }>(a: T, b: T) =>
  a.order - b.order || a.id.localeCompare(b.id);

export class UiRegistry {
  private snapshot: Snapshot = {
    blocks: [],
    actions: [],
    badges: [],
    screens: [],
    commands: [],
    menu: [],
    itemMenu: [],
    itemViewers: [],
    replyFooters: [],
    groupActions: [],
    completions: [],
    items: new Map(),
    tabKinds: new Map(),
    fileActions: [],
    sourceDecorators: [],
    settingsSections: [],
    sidebarFoot: [],
    rail: [],
    narrowBar: [],
    statusLines: [],
    projectSections: [],
    layers: [],
    linkTargets: [],
    keys: [],
    modeKeys: [],
    paletteShown: false,
    dialog: null,
    changesOpener: null,
    pluginSettingsOpener: null,
  };
  private listeners = new Set<() => void>();
  private active = new Map<string, () => void>();
  private collecting: (() => void)[] | null = null;

  getSnapshot = (): Snapshot => this.snapshot;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private update(patch: Partial<Snapshot>) {
    this.snapshot = { ...this.snapshot, ...patch };
    for (const listener of this.listeners) listener();
  }

  /** Activating an id again replaces what it registered before. */
  activate(module: UiModule): void {
    this.deactivate(module.id);
    // Everything registered while the module activates is remembered, so it can be taken out whole.
    const undo: (() => void)[] = [];
    this.collecting = undo;
    try {
      const cleanup = module.activate(this);
      if (cleanup) undo.push(cleanup);
    } finally {
      this.collecting = null;
    }
    this.active.set(module.id, () => undo.forEach((remove) => remove()));
  }

  private track(remove: () => void): () => void {
    this.collecting?.push(remove);
    return remove;
  }

  deactivate(id: string): void {
    this.active.get(id)?.();
    this.active.delete(id);
  }

  activeModules(): string[] {
    return [...this.active.keys()];
  }

  block(block: Block): () => void {
    this.update({ blocks: [...this.snapshot.blocks.filter((other) => other.id !== block.id), block] });
    return this.track(() => this.update({ blocks: this.snapshot.blocks.filter((other) => other !== block) }));
  }

  threadMenuItem(item: ThreadMenuItem): () => void {
    this.update({ menu: [...this.snapshot.menu.filter((other) => other.id !== item.id), item].sort(byOrder) });
    return this.track(() => this.update({ menu: this.snapshot.menu.filter((other) => other !== item) }));
  }

  itemMenuItem(item: ItemMenuItem): () => void {
    this.update({
      itemMenu: [...this.snapshot.itemMenu.filter((other) => other.id !== item.id), item].sort(byOrder),
    });
    return this.track(() => this.update({ itemMenu: this.snapshot.itemMenu.filter((other) => other !== item) }));
  }

  itemViewer(viewer: ItemViewer): () => void {
    this.update({
      itemViewers: [...this.snapshot.itemViewers.filter((other) => other.id !== viewer.id), viewer].sort(byOrder),
    });
    return this.track(() =>
      this.update({ itemViewers: this.snapshot.itemViewers.filter((other) => other !== viewer) }),
    );
  }

  replyFooter(footer: ReplyFooter): () => void {
    this.update({
      replyFooters: [...this.snapshot.replyFooters.filter((other) => other.id !== footer.id), footer].sort(byOrder),
    });
    return this.track(() =>
      this.update({ replyFooters: this.snapshot.replyFooters.filter((other) => other !== footer) }),
    );
  }

  groupAction(action: GroupAction): () => void {
    this.update({
      groupActions: [...this.snapshot.groupActions.filter((other) => other.id !== action.id), action].sort(byOrder),
    });
    return this.track(() =>
      this.update({ groupActions: this.snapshot.groupActions.filter((other) => other !== action) }),
    );
  }

  threadAction(action: ThreadAction): () => void {
    this.update({
      actions: [...this.snapshot.actions.filter((other) => other.id !== action.id), action].sort(byOrder),
    });
    return this.track(() => this.update({ actions: this.snapshot.actions.filter((other) => other !== action) }));
  }

  threadBadge(badge: ThreadBadge): () => void {
    this.update({
      badges: [...this.snapshot.badges.filter((other) => other.id !== badge.id), badge].sort(byOrder),
    });
    return this.track(() => this.update({ badges: this.snapshot.badges.filter((other) => other !== badge) }));
  }

  threadScreen(screen: ThreadScreen): () => void {
    this.update({
      screens: [...this.snapshot.screens.filter((other) => other.id !== screen.id), screen].sort(byOrder),
    });
    return this.track(() => this.update({ screens: this.snapshot.screens.filter((other) => other !== screen) }));
  }

  fileAction(action: FileAction): () => void {
    this.update({
      fileActions: [...this.snapshot.fileActions.filter((other) => other.id !== action.id), action].sort(byOrder),
    });
    return this.track(() =>
      this.update({ fileActions: this.snapshot.fileActions.filter((other) => other !== action) }),
    );
  }

  sourceDecorator(decorator: SourceDecorator): () => void {
    this.update({
      sourceDecorators: [
        ...this.snapshot.sourceDecorators.filter((other) => other.id !== decorator.id),
        decorator,
      ].sort(byOrder),
    });
    return this.track(() =>
      this.update({ sourceDecorators: this.snapshot.sourceDecorators.filter((other) => other !== decorator) }),
    );
  }

  composerCompletion(source: ComposerCompletion): () => void {
    this.update({
      completions: [...this.snapshot.completions.filter((other) => other.id !== source.id), source].sort(byOrder),
    });
    return this.track(() =>
      this.update({ completions: this.snapshot.completions.filter((other) => other !== source) }),
    );
  }

  settingsSection(section: SettingsSection): () => void {
    this.update({
      settingsSections: [...this.snapshot.settingsSections.filter((other) => other.id !== section.id), section].sort(byOrder),
    });
    return this.track(() =>
      this.update({ settingsSections: this.snapshot.settingsSections.filter((other) => other !== section) }),
    );
  }

  sidebarFootItem(item: SidebarFootItem): () => void {
    this.update({
      sidebarFoot: [...this.snapshot.sidebarFoot.filter((other) => other.id !== item.id), item].sort(byOrder),
    });
    return this.track(() => this.update({ sidebarFoot: this.snapshot.sidebarFoot.filter((other) => other !== item) }));
  }

  railItem(item: RailItem): () => void {
    this.update({ rail: [...this.snapshot.rail.filter((other) => other.id !== item.id), item].sort(byOrder) });
    return this.track(() => this.update({ rail: this.snapshot.rail.filter((other) => other !== item) }));
  }

  narrowBarItem(item: NarrowBarItem): () => void {
    this.update({
      narrowBar: [...this.snapshot.narrowBar.filter((other) => other.id !== item.id), item].sort(byOrder),
    });
    return this.track(() => this.update({ narrowBar: this.snapshot.narrowBar.filter((other) => other !== item) }));
  }

  statusLine(line: StatusLine): () => void {
    this.update({ statusLines: [...this.snapshot.statusLines.filter((other) => other.id !== line.id), line].sort(byOrder) });
    return this.track(() => this.update({ statusLines: this.snapshot.statusLines.filter((other) => other !== line) }));
  }

  projectSection(section: ProjectSection): () => void {
    this.update({
      projectSections: [...this.snapshot.projectSections.filter((other) => other.id !== section.id), section].sort(byOrder),
    });
    return this.track(() =>
      this.update({ projectSections: this.snapshot.projectSections.filter((other) => other !== section) }),
    );
  }

  layer(layer: WindowLayer): () => void {
    this.update({ layers: [...this.snapshot.layers.filter((other) => other.id !== layer.id), layer].sort(byOrder) });
    return this.track(() => this.update({ layers: this.snapshot.layers.filter((other) => other !== layer) }));
  }

  linkTarget(target: LinkTarget): () => void {
    this.update({
      linkTargets: [...this.snapshot.linkTargets.filter((other) => other.id !== target.id), target].sort(byOrder),
    });
    return this.track(() =>
      this.update({ linkTargets: this.snapshot.linkTargets.filter((other) => other !== target) }),
    );
  }

  /**
   * Names a shortcut a module listens for on the window by itself. Commands' are known already;
   * a page inside the window gives up both.
   */
  listensFor(shortcut: string): () => void {
    this.update({ keys: [...this.snapshot.keys, shortcut] });
    return this.track(() => {
      const at = this.snapshot.keys.indexOf(shortcut);
      this.update({ keys: this.snapshot.keys.filter((_, index) => index !== at) });
    });
  }

  modeKey(key: ModeKey): () => void {
    this.update({ modeKeys: [...this.snapshot.modeKeys.filter((other) => other.id !== key.id), key].sort(byOrder) });
    return this.track(() => this.update({ modeKeys: this.snapshot.modeKeys.filter((other) => other !== key) }));
  }

  command(command: Command): () => void {
    this.update({ commands: [...this.snapshot.commands.filter((other) => other.id !== command.id), command] });
    return this.track(() => this.update({ commands: this.snapshot.commands.filter((other) => other !== command) }));
  }

  /** `key`: a built-in item type (`command`) or `extension:<plugin-id>/<name>`. The last registration wins. */
  itemRenderer(key: string, renderer: ItemRenderer): () => void {
    const previous = this.snapshot.items.get(key);
    this.update({ items: new Map(this.snapshot.items).set(key, renderer) });
    return this.track(() => {
      if (this.snapshot.items.get(key) !== renderer) return;
      const items = new Map(this.snapshot.items);
      if (previous) items.set(key, previous);
      else items.delete(key);
      this.update({ items });
    });
  }

  /** The last registration wins. */
  changesOpener(open: ChangesOpener): () => void {
    const previous = this.snapshot.changesOpener;
    this.update({ changesOpener: open });
    return this.track(() => {
      if (this.snapshot.changesOpener === open) this.update({ changesOpener: previous });
    });
  }

  /** The last registration wins. */
  pluginSettingsOpener(open: PluginSettingsOpener): () => void {
    const previous = this.snapshot.pluginSettingsOpener;
    this.update({ pluginSettingsOpener: open });
    return this.track(() => {
      if (this.snapshot.pluginSettingsOpener === open) this.update({ pluginSettingsOpener: previous });
    });
  }

  tabKind<P extends TabParams>(kind: TabKind<P>): () => void {
    const entry = kind as unknown as TabKind;
    this.update({ tabKinds: new Map(this.snapshot.tabKinds).set(kind.kind, entry) });
    return this.track(() => {
      if (this.snapshot.tabKinds.get(kind.kind) !== entry) return;
      const tabKinds = new Map(this.snapshot.tabKinds);
      tabKinds.delete(kind.kind);
      this.update({ tabKinds });
    });
  }

  hasTabKind = (kind: string): boolean => this.snapshot.tabKinds.has(kind);

  /**
   * Goes to the thread unless `select: false`; a tab with the same key is shown instead of a
   * second. It is a place for back and forward unless `record: false`, which changes the tab in
   * place. Returns whether anyone draws the kind.
   */
  openTab(
    threadId: string,
    tab: { kind: string; params: TabParams },
    options: { select?: boolean; record?: boolean } = {},
  ): boolean {
    const kind = this.snapshot.tabKinds.get(tab.kind);
    if (!kind) return false;
    store().openTab(
      threadId,
      { kind: tab.kind, key: kind.key(tab.params), params: tab.params },
      { select: options.select ?? true, record: options.record ?? true },
    );
    return true;
  }

  /** The list of commands to search and run. */
  showPalette = (paletteShown = true): void => {
    this.update({ paletteShown });
  };

  showDialog(dialog: DialogRenderer): void {
    this.update({ dialog });
  }

  closeDialog = (): void => {
    this.update({ dialog: null });
  };
}

/**
 * Tells back and forward where an open tab is within itself: `read` gives the params that
 * reopen it at that spot. Asked the moment before the user goes elsewhere.
 */
export function useTabPosition(props: Pick<TabProps, "thread" | "tab">, read: () => TabParams | null): void {
  const reader = useRef(read);
  useLayoutEffect(() => {
    reader.current = read;
  });
  const threadId = props.thread.id;
  const tabId = props.tab.id;
  useEffect(() => store().trackTabPosition(threadId, tabId, () => reader.current()), [threadId, tabId]);
}

export const ui = new UiRegistry();

/** Every key combination the window acts on, whatever has the focus. */
export function windowShortcuts(snapshot: Snapshot): string[] {
  return [...new Set([...snapshot.keys, ...snapshot.commands.flatMap(({ shortcut }) => shortcut ?? [])])];
}

export function useUi<T>(select: (snapshot: Snapshot) => T): T {
  return useSyncExternalStore(ui.subscribe, () => select(ui.getSnapshot()));
}

export function matchesShortcut(event: KeyboardEvent, shortcut: string): boolean {
  const { key, code, ctrlKey, metaKey, shiftKey, altKey } = event;
  return pressesShortcut({ key, code, control: ctrlKey, meta: metaKey, shift: shiftKey, alt: altKey }, shortcut);
}
