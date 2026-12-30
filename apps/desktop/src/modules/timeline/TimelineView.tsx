import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDownIcon, GitForkIcon } from "lucide-react";
import { type ReactNode, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { Thread } from "../../api/protocol.gen";
import { type Timing, turnTimings } from "../../state/durations";
import { rowThread } from "../../state/rowThread";
import { estimateEntryHeight, newTurnKey, turnRoom } from "../../state/scroll";
import { store, useApp } from "../../state/store";
import {
  type Entry,
  type ItemEntry,
  type Timeline,
  conversationStart,
  earlierConversations,
  forkedEntries,
  rewoundEntries,
} from "../../state/timeline";
import { RewindMark } from "../rewind/RewindMark";
import type { Spot } from "../../state/timelineCursor";
import { type SpawnGroup, groupSpawns } from "../../state/subthreads";
import { AGENT_SILENCE_MS, AWAITED_MS } from "../../state/liveSteps";
import { type TimelineRow, groupSteps, rowIndexOf, stepKey, unfoldedSince } from "../../state/traceGroups";
import {
  InteractionOutcome,
  InteractionPrompt,
  KeepInPlace,
  MessageAttachments,
  type Place,
  Remembered,
  rememberOpen,
  remembersOpen,
} from "../../ui/kit";
import { ItemView, StepsContext } from "./ItemView";
import { deferScrollWrites } from "./deferScrollWrites";
import { keepViewOnResize } from "./keepViewOnResize";
import { findQuote } from "../../state/noteAnchor";
import { excerpt } from "../../state/notes";
import { parseQuoted, quotedPassage, replyQuoting } from "../../state/sentMessage";
import { SentPairs } from "./SentMessage";
import { useUi } from "../../ui/registry";
import { type RevealOptions, listenReveal, setEntryOrder, useNotedKeys, useSentNotes } from "../../state/threadNotes";
import { EntryNotes, NoteTargetProvider } from "./Notes";
import { QuoteSelection } from "./QuoteSelection";
import { StepGroupTrace } from "./StepGroup";
import { useSilenceClock } from "./useSilenceClock";
import { CursorMark, CursorMarks } from "./CursorMark";
import { useTimelineCursor } from "./useTimelineCursor";
import { SpawnGroupView } from "./SpawnGroup";
import { StopReport } from "../activity/StopReport";
import { ChildReport } from "../subthreads/ChildReport";
import { Bubble, BubbleContent } from "@/components/ui/bubble";
import { Button } from "@/components/ui/button";
import { Message, MessageContent, MessageFooter } from "@/components/ui/message";
import { cn } from "@/lib/utils";

function InteractionView({ thread, entry }: { thread: Thread; entry: Extract<Entry, { kind: "interaction" }> }) {
  const { request, resolution } = entry;
  if (!resolution) return <InteractionPrompt threadId={thread.id} id={entry.id} request={request} />;
  return <InteractionOutcome request={request} resolution={resolution} />;
}

const EntryView = memo(function EntryView({ thread, entry, turn }: { thread: Thread; entry: Entry; turn?: Timing }) {
  switch (entry.kind) {
    case "user":
      if (entry.origin?.kind === "children_finished")
        return <ChildReport threads={entry.origin.threads} text={entry.text} />;
      if (entry.origin?.kind === "tasks_stopped") return <StopReport tasks={entry.origin.tasks} text={entry.text} />;
      const quoted = parseQuoted(entry.text);
      return (
        <Message align="end">
          <MessageContent className="gap-1">
            {entry.text.trim() !== "" && (
              <Bubble
                align="end"
                variant="muted"
                className="*:data-[slot=bubble-content]:bg-accent"
              >
                <BubbleContent className={quoted ? undefined : "whitespace-pre-wrap"}>
                  {quoted ? <SentPairs threadId={thread.id} entryKey={entry.key} message={quoted} /> : entry.text}
                </BubbleContent>
              </Bubble>
            )}
            <MessageAttachments threadId={thread.id} attachments={entry.attachments} />
            {entry.notes.map((note, index) => (
              <MessageFooter
                key={index}
                className="block whitespace-pre-wrap"
                title="What qcc told the agent along with this message"
              >
                qcc: {note}
              </MessageFooter>
            ))}
            {entry.steered && <MessageFooter>steered into the running turn</MessageFooter>}
          </MessageContent>
        </Message>
      );
    case "item":
      return <ItemView entry={entry} thread={thread} turn={turn} />;
    case "interaction":
      return <InteractionView thread={thread} entry={entry} />;
    case "notice":
      return <div className={`notice ${entry.level}`}>{entry.text}</div>;
    case "conversation":
      return (
        <div className="flex items-center gap-3 py-2 text-xs text-muted-foreground" role="separator">
          <span className="h-px flex-1 bg-border" />
          A new conversation
          <span className="h-px flex-1 bg-border" />
        </div>
      );
    case "rewind":
      // Drawn by the timeline, which knows what it folds.
      return null;
  }
});

function rewoundTurns(timeline: Timeline, rewind: number): number {
  return timeline.turns.ended.filter((turn) => turn.rewound === rewind).length;
}

/**
 * `source` is set on entries of the thread a fork came from, shown before the fork; `rewound` on
 * entries a rewind took out of the conversation, shown dimmed.
 */
type Row =
  | { key: string; entry: TimelineRow | SpawnGroup; source?: Thread; rewound?: boolean }
  | { key: "earlier"; entry: null }
  | { key: "forked"; entry: null };

type Origin = { source: Thread; timeline: Timeline };

function useForkOrigin(thread: Thread, wanted: boolean): Origin | null {
  const [origin, setOrigin] = useState<{ fork: string; origin: Origin } | null>(null);
  const read = wanted && thread.forked_from !== undefined && thread.forked_from !== null && origin?.fork !== thread.id;
  useEffect(() => {
    if (!read) return;
    let current = true;
    void store()
      .forkOrigin(thread)
      .then((found) => current && found && setOrigin({ fork: thread.id, origin: found }));
    return () => {
      current = false;
    };
  }, [read, thread]);
  // Kept current while shown, for the menus under its replies.
  const source = origin?.fork === thread.id ? origin.origin.source.id : null;
  useEffect(() => (wanted && source ? store().hold(source) : undefined), [wanted, source]);
  return origin?.fork === thread.id ? origin.origin : null;
}

function ForkedFrom(props: { thread: Thread; origin: Origin | null; shown: boolean; toggle: () => void }) {
  const { thread, origin, shown } = props;
  const from = thread.forked_from;
  const listed = useApp((state) => (from ? state.threads[from.thread] : undefined));
  const title = origin?.source.title ?? listed?.title ?? "another thread";
  return (
    <div className="flex min-w-0 items-center gap-2 py-1 text-xs text-muted-foreground" role="separator">
      <span className="h-px min-w-6 flex-1 bg-border" />
      <GitForkIcon className="size-3.5 shrink-0" />
      <span className="shrink-0">Forked from</span>
      <Button
        variant="link"
        size="xs"
        className="h-auto min-w-0 shrink px-0 text-xs text-muted-foreground hover:text-foreground"
        title={title}
        onClick={() => from && store().select(from.thread)}
      >
        <span className="truncate">{title}</span>
      </Button>
      <span aria-hidden>·</span>
      <Button variant="ghost" size="xs" className="shrink-0" onClick={props.toggle}>
        {shown ? "Hide the conversation before" : "Show the conversation before"}
      </Button>
      <span className="h-px min-w-6 flex-1 bg-border" />
    </div>
  );
}

const FLASH = "ring-2 ring-primary/50 ring-offset-4 ring-offset-background";

/** A step of an unfolded group. Memoized: the group is drawn anew with each word of its thinking. */
const StepRow = memo(function StepRow(props: {
  threadId: string;
  /** As it would be keyed on a row of its own. */
  entryKey: string;
  entry: ItemEntry;
  thread: Thread;
  flash: boolean;
  memory: Map<string, unknown>;
}) {
  const { threadId, entryKey, memory } = props;
  return (
    <Remembered memory={memory} entryKey={entryKey}>
      <NoteTargetProvider threadId={threadId} entryKey={entryKey}>
        <div
          data-entry-key={entryKey}
          // The margin is room for the ring, which what unfolds would cut off.
          className={cn("relative mr-1.5 flex min-w-0 flex-col rounded-md transition-shadow duration-500", props.flash && FLASH)}
        >
          <CursorMark at={entryKey} step />
          <EntryView thread={props.thread} entry={props.entry} />
          <EntryNotes threadId={threadId} entryKey={entryKey} />
        </div>
      </NoteTargetProvider>
    </Remembered>
  );
});

/**
 * What a row draws. Memoized, as the timeline renders each time a row comes into view, and the
 * rows already there must not cost anything then.
 */
const EntryRow = memo(function EntryRow(props: {
  /** The thread shown, whose notes these are, whichever thread an entry is of. */
  threadId: string;
  entryKey: string;
  entry: TimelineRow | SpawnGroup;
  /** The thread the entry is of. */
  thread: Thread;
  ofOrigin: boolean;
  rewound: boolean;
  /** The key of what a jump led to, the row itself or a step in it. */
  flash: string | null;
  turn?: Timing;
  rewind: ReactNode;
  memory: Map<string, unknown>;
  place: Place;
}) {
  const { threadId, entryKey, entry, thread, memory } = props;
  return (
    <Remembered memory={memory} entryKey={entryKey}>
      <KeepInPlace place={props.place}>
        <NoteTargetProvider threadId={threadId} entryKey={entryKey}>
          <div
            className={cn(
              "flex min-w-0 flex-col rounded-md transition-shadow duration-500",
              props.flash === entryKey && FLASH,
            )}
          >
            <div
              className={cn(
                "flex min-w-0 flex-col",
                props.ofOrigin && "opacity-75",
                props.rewound && "opacity-50",
              )}
              title={props.rewound ? "Rewound: the agent no longer knows this" : undefined}
            >
              {entry.kind === "rewind" ? (
                props.rewind
              ) : entry.kind === "subthreads" ? (
                <SpawnGroupView group={entry} thread={thread} />
              ) : entry.kind === "steps" ? (
                <StepGroupTrace
                  group={entry}
                  thread={thread}
                  step={(step) => {
                    const key = stepKey(entryKey, step.key);
                    return (
                      <StepRow
                        key={key}
                        threadId={threadId}
                        entryKey={key}
                        entry={step}
                        thread={thread}
                        flash={props.flash === key}
                        memory={memory}
                      />
                    );
                  }}
                />
              ) : (
                <EntryView thread={thread} entry={entry} turn={props.turn} />
              )}
            </div>
            <EntryNotes threadId={threadId} entryKey={entryKey} />
          </div>
        </NoteTargetProvider>
      </KeepInPlace>
    </Remembered>
  );
});

/** The range of a passage in an entry drawn in `viewport`, and how far below the entry's top it is. */
function passageIn(
  viewport: HTMLElement,
  key: string,
  passage: { quote: string; at?: number },
): { range: Range; top: number } | null {
  const entry = viewport.querySelector(`[data-entry-key="${CSS.escape(key)}"]`);
  if (!entry) return null;
  const walker = document.createTreeWalker(entry.querySelector("[data-note-text]") ?? entry, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) nodes.push(node as Text);
  const anchor = findQuote(
    nodes.map((node) => node.data),
    quotedPassage(passage.quote),
    passage.at,
  );
  if (!anchor) return null;
  const range = document.createRange();
  range.setStart(nodes[anchor.start.piece]!, anchor.start.offset);
  range.setEnd(nodes[anchor.end.piece]!, anchor.end.offset);
  return { range, top: range.getBoundingClientRect().top - entry.getBoundingClientRect().top };
}

/** How far below the top of its group a step is; 0 while it is not drawn. */
function stepOffset(viewport: HTMLElement, group: string, step: string): number {
  const row = viewport.querySelector(`[data-row="${CSS.escape(group)}"]`);
  const element = row?.querySelector(`[data-entry-key="${CSS.escape(step)}"]`);
  return row && element ? element.getBoundingClientRect().top - row.getBoundingClientRect().top : 0;
}

function markRevealed(current: { current: Range | null }, range: Range | null) {
  if (typeof Highlight === "undefined" || !("highlights" in CSS)) return;
  current.current = range;
  if (range) CSS.highlights.set("qcc-reveal", new Highlight(range));
  else CSS.highlights.delete("qcc-reveal");
}

/** The key of the entry a sent quote was taken from. */
function quotedSource(
  quoted: { quote: string; before: string },
  timeline: Timeline,
  origin: Origin | null,
  sent: readonly { entryKey: string; quote: string }[],
): string | null {
  // What this window sent is known exactly.
  const known = sent.findLast((note) => note.entryKey !== "" && excerpt(note.quote) === quoted.quote);
  if (known) return known.entryKey;
  const end = timeline.entries.findIndex((entry) => entry.key === quoted.before);
  const replies = [
    ...(origin ? forkedEntries(origin.timeline).map((entry) => ({ ...entry, key: `origin:${entry.key}` })) : []),
    ...timeline.entries.slice(0, end === -1 ? undefined : end),
  ].flatMap((entry) =>
    entry.kind === "item" && entry.item.type === "agentMessage" ? [{ key: entry.key, text: entry.item.text }] : [],
  );
  return replyQuoting(replies, quoted.quote);
}

const PADDING_START = 20;
const GAP = 10;
const PADDING_END = 28;
/** How much of the entry above a new turn's message stays in view. */
const PEEK = 64;
/** A touchpad scrolls a few pixels at a time; with a larger threshold the next
 *  streamed text took back its first steps up. */
const END_THRESHOLD = 1;
/** For how long rows are measured anew after a change of width. */
const REWRAP_MS = 300;
const SCROLL_KEYS = new Set(["ArrowDown", "ArrowUp", "End", "Home", "PageDown", "PageUp", " "]);

/**
 * Only rows in view (plus overscan) are drawn, so long threads stream as cheaply as
 * short ones. Follows the end while the reader is there, keeps their place when they
 * scroll up, and brings each new user message near the top with the answer below it.
 */
export function TimelineView({ thread: current, timeline }: { thread: Thread; timeline: Timeline }) {
  const seen = useRef<Thread | null>(null);
  const thread = (seen.current = rowThread(seen.current, current));
  // Keyed by thread so the choice does not carry over to the next thread shown here.
  const [shownFor, setShownFor] = useState<string | null>(null);
  const start = shownFor === thread.id ? 0 : conversationStart(timeline.entries);
  const earlier = earlierConversations(timeline.entries);
  // What rewinds took out of the conversation is folded under their marks until shown.
  const rewound = useMemo(() => rewoundEntries(timeline), [timeline]);
  const [shownRewinds, setShownRewinds] = useState<{ thread: string; keys: ReadonlySet<string> }>({
    thread: thread.id,
    keys: new Set(),
  });
  const shown = shownRewinds.thread === thread.id ? shownRewinds.keys : new Set<string>();
  const toggleRewind = useCallback(
    (key: string) =>
      setShownRewinds((current) => {
        const keys = new Set(current.thread === thread.id ? current.keys : []);
        if (keys.has(key)) keys.delete(key);
        else keys.add(key);
        return { thread: thread.id, keys };
      }),
    [thread.id],
  );
  // Queued messages are shown above the composer instead.
  const entries = useMemo(
    () =>
      timeline.entries.slice(start).filter((entry) => {
        if (entry.kind === "user" && entry.queued) return false;
        const by = rewound.get(entry.key);
        return by === undefined || shown.has(by);
      }),
    [timeline.entries, start, rewound, shown],
  );
  const [originFor, setOriginFor] = useState<string | null>(null);
  const originShown = originFor === thread.id;
  const origin = useForkOrigin(thread, originShown);
  // An entry with notes stays out of groups, so a card in the composer can lead to it.
  const notedKeys = useNotedKeys(thread.id);
  const noted = useMemo(() => new Set(notedKeys.split("\n")), [notedKeys]);
  const sent = useSentNotes(thread.id);
  // In a layout effect, so cards are not seen out of order first.
  useLayoutEffect(() => {
    setEntryOrder(thread.id, [
      ...(origin ? forkedEntries(origin.timeline).map((entry) => `origin:${entry.key}`) : []),
      ...timeline.entries.map((entry) => entry.key),
    ]);
  }, [thread.id, origin, timeline.entries]);
  const viewers = useUi((snapshot) => snapshot.itemViewers);
  // Expansion state of entries that scrolled out, for when they come back.
  const [memory] = useState(() => new Map<string, unknown>());
  const expand = useApp((state) => state.desktop.expand_steps ?? false);
  const { heardAt, awaited } = timeline;
  const live = timeline.turnOpen || (awaited !== undefined && Date.now() - awaited < AWAITED_MS);
  const now = useSilenceClock(live && heardAt !== undefined ? { of: "agent", since: heardAt, limit: AGENT_SILENCE_MS } : null);
  const stalled = live && heardAt !== undefined && now - heardAt >= AGENT_SILENCE_MS;
  const rows = useMemo<Row[]>(() => {
    const seenAtOnce = (entry: Entry) =>
      entry.kind === "item" && viewers.some((viewer) => viewer.apart?.(entry.item) && viewer.takes(entry.item));
    const list: Row[] = groupSpawns(
      groupSteps(entries, {
        live,
        stalled,
        apart: (entry) => noted.has(entry.key) || seenAtOnce(entry),
      }),
    ).map((entry) => ({ key: entry.key, entry, rewound: rewound.has(entry.key) || undefined }));
    const own: Row[] = start > 0 ? [{ key: "earlier", entry: null }, ...list] : list;
    if (!thread.forked_from) return own;
    const before: Row[] =
      originShown && origin
        ? groupSpawns(
            groupSteps(forkedEntries(origin.timeline), {
              live: false,
              apart: (entry) => noted.has(`origin:${entry.key}`) || seenAtOnce(entry),
            }),
          ).map((entry) => ({ key: `origin:${entry.key}`, entry, source: origin.source }))
        : [];
    return [{ key: "forked", entry: null }, ...before, ...own];
  }, [entries, live, stalled, noted, viewers, start, thread.forked_from, originShown, origin, rewound]);
  // Before the rows are drawn, as a group takes the choice from memory when it is first.
  const known = useRef<readonly Row[]>([]);
  if (known.current !== rows) {
    for (const key of unfoldedSince(known.current, rows, (key) => remembersOpen(memory, key))) rememberOpen(memory, key);
    known.current = rows;
  }
  // The fork's origin has its own turns.
  const { turns, stats } = timeline;
  const turnsHere = useMemo(() => turnTimings(turns, stats.turns), [turns, stats.turns]);
  const turnsThere = useMemo(
    () => (origin ? turnTimings(origin.timeline.turns, origin.timeline.stats.turns) : null),
    [origin],
  );

  const viewportRef = useRef<HTMLDivElement>(null);
  const frameRef = useRef<HTMLDivElement>(null);
  // Holds one entry `offset` px below the top while what is around it is measured,
  // until the reader scrolls: used for a new turn's message and for showing earlier
  // conversations without moving what was in view.
  const hold = useRef<{ key: string; offset: number; passage?: RevealOptions["passage"] } | null>(null);
  // The passage a reveal brought into view, highlighted for a moment.
  const revealed = useRef<Range | null>(null);
  // The user's message that starts the turn under way, while it has room below it.
  const turn = useRef<string | null>(null);
  // The reader opened or closed something in view: keep still around it instead of
  // following the end (which moved what they clicked by all it unfolded), until
  // they scroll or send the next message.
  const pinned = useRef(false);
  const cursorAt = useRef<Spot | null>(null);
  const [, setPinnedAt] = useState(0);
  const previousEntries = useRef(entries);
  if (previousEntries.current !== entries) {
    const key = newTurnKey(previousEntries.current, entries);
    if (key !== null) {
      turn.current = key;
      hold.current = { key, offset: PEEK };
      pinned.current = false;
      cursorAt.current = null;
    }
    previousEntries.current = entries;
  }
  // Room below the content that lets the turn's message reach the top; computed after
  // each render from measurements and drawn on the next.
  const [room, setRoom] = useState(0);

  // A new function makes the virtualizer lay out every row again, so it is new only with the rows.
  const getItemKey = useCallback((index: number) => rows[index]!.key, [rows]);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => viewportRef.current,
    estimateSize: (index) => {
      const row = rows[index]!;
      return row.entry ? estimateEntryHeight(row.entry) : 32;
    },
    getItemKey,
    // Open at the end, so what is drawn first is what stays in view.
    initialOffset: () => rows.reduce((sum, row) => sum + (row.entry ? estimateEntryHeight(row.entry) : 32) + GAP, 0),
    paddingStart: PADDING_START,
    paddingEnd: PADDING_END,
    gap: GAP,
    overscan: 6,
    anchorTo: room > 0 || pinned.current ? "start" : "end",
    followOnAppend: true,
    scrollEndThreshold: END_THRESHOLD,
    // A question the agent waits on keeps what was typed into it while out of view, and
    // what plays goes on playing.
    rangeExtractor: (range) => {
      const indexes = new Set<number>();
      for (let index = Math.max(0, range.startIndex - range.overscan); index <= Math.min(range.count - 1, range.endIndex + range.overscan); index++) {
        indexes.add(index);
      }
      rows.forEach((row, index) => {
        if (row.entry?.kind === "interaction" && !row.entry.resolution) indexes.add(index);
      });
      for (const media of viewportRef.current?.querySelectorAll("[data-playing], :fullscreen") ?? []) {
        const key = media.closest<HTMLElement>("[data-row]")?.dataset.row;
        const index = key === undefined ? -1 : rows.findIndex((row) => row.key === key);
        if (index >= 0) indexes.add(index);
      }
      return [...indexes].sort((a, b) => a - b);
    },
  });

  const contentEnd = virtualizer.getTotalSize();
  const viewportHeight = virtualizer.scrollRect?.height ?? 0;
  const startOf = (key: string): number | undefined =>
    virtualizer.measurementsCache[rows.findIndex((row) => row.key === key)]?.start;
  const anchorStart = turn.current === null ? undefined : startOf(turn.current);
  const nextRoom =
    anchorStart === undefined || viewportHeight === 0
      ? 0
      : turnRoom({ anchorStart, peek: PEEK, contentEnd, viewportHeight });

  useLayoutEffect(() => {
    virtualizer.scrollToEnd();
  }, [virtualizer]);

  useLayoutEffect(() => {
    if (nextRoom !== room) setRoom(nextRoom);
    const viewport = viewportRef.current;
    if (!viewport) return;
    if (turn.current !== null && nextRoom === 0) {
      // The answer fills the view: from here on it is followed like any other.
      if (hold.current?.key === turn.current) {
        hold.current = null;
        if (anchorStart !== undefined) virtualizer.scrollToEnd();
      }
      turn.current = null;
    }
    if (!hold.current || nextRoom !== room) return;
    const held = hold.current.key;
    const row = rows[rowIndexOf(rows, held)];
    let start = row && startOf(row.key);
    if (row === undefined || start === undefined) {
      hold.current = null;
      return;
    }
    if (row.key !== held) start += stepOffset(viewport, row.key, held);
    // Written straight to the element: the virtualizer's own scrolling would keep
    // to the offset it was given and undo how it makes up for the guessed heights
    // of entries above as they are measured.
    const passage = hold.current.passage && passageIn(viewport, hold.current.key, hold.current.passage);
    let offset = hold.current.offset;
    if (passage) {
      offset -= passage.top;
      markRevealed(revealed, passage.range);
    }
    const top = Math.max(0, start - offset);
    if (Math.abs(viewport.scrollTop - top) > 0.5) viewport.scrollTop = top;
  });

  const [below, setBelow] = useState(false);
  const atEnd = useRef(true);
  const width = useRef(0);
  const rewrapUntil = useRef(0);
  const measureBelow = useCallback(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const distance = contentEnd - viewport.clientHeight - viewport.scrollTop;
    const isBelow = distance > Math.max(END_THRESHOLD, 8);
    atEnd.current = !isBelow;
    setBelow(isBelow);
  }, [contentEnd]);
  // Another width wraps the text anew, and the rows are measured over the next frames: a reader
  // at the end (who opened the side panel, say) stays there meanwhile.
  useLayoutEffect(() => {
    const now = performance.now();
    const current = viewportRef.current?.clientWidth ?? 0;
    if (current !== width.current && atEnd.current) rewrapUntil.current = now + REWRAP_MS;
    width.current = current;
    if (now < rewrapUntil.current && !hold.current && !pinned.current) virtualizer.scrollToEnd();
    measureBelow();
  });

  // Earlier conversations go above; the first entry in view stays where it was on screen.
  const showEarlier = () => {
    const after = rows.findIndex((row) => row.key === "earlier") + 1;
    const first = rows[after];
    const viewport = viewportRef.current;
    const firstStart = virtualizer.measurementsCache[after]?.start;
    hold.current =
      first && viewport && firstStart !== undefined ? { key: first.key, offset: firstStart - viewport.scrollTop } : null;
    setShownFor(thread.id);
  };

  // From the reader's first wheel step, key or touch until the scrolling it set off
  // stops. Their scrolling ends any hold, and the virtualizer leaves the position to them.
  const gesture = useRef({ on: false, at: 0 });
  const unpin = useCallback(() => {
    if (!pinned.current) return;
    pinned.current = false;
    setPinnedAt(performance.now());
  }, []);
  const scrolling = useCallback(() => {
    hold.current = null;
    rewrapUntil.current = 0;
    unpin();
    gesture.current = { on: true, at: performance.now() };
  }, [unpin]);
  const place = useMemo<Place>(
    () => ({
      viewport: () => viewportRef.current,
      pin: () => {
        hold.current = null;
        if (pinned.current) return;
        pinned.current = true;
        setPinnedAt(performance.now());
      },
    }),
    [],
  );
  useLayoutEffect(() => {
    keepViewOnResize(virtualizer);
    deferScrollWrites(virtualizer, () => {
      const current = gesture.current;
      // The first scroll event comes a little after the wheel event.
      if (current.on && !virtualizer.isScrolling && performance.now() - current.at > 100) current.on = false;
      return current.on;
    });
  }, [virtualizer]);

  const toEnd = () => {
    hold.current = null;
    unpin();
    const viewport = viewportRef.current;
    const far = viewport ? contentEnd - viewport.scrollTop > 3 * viewport.clientHeight : true;
    // A long way down smooth scrolling would walk through guessed heights; jump.
    virtualizer.scrollToEnd({ behavior: far ? "auto" : "smooth" });
  };

  // A note above the composer leads to its entry: held near the top while its
  // surroundings are measured, and flashed.
  const [flash, setFlash] = useState<string | null>(null);
  // Rows whose trace was opened by a reveal are drawn anew, to take the choice from memory.
  const [opened, setOpened] = useState<{ row: string; at: number } | null>(null);
  const [wanted, setWanted] = useState<{ key: string; options?: RevealOptions } | null>(null);
  const earlierShown = shownFor === thread.id;
  useEffect(() => listenReveal(thread.id, (key, options) => setWanted({ key, options })), [thread.id]);
  useEffect(() => {
    if (!wanted) return;
    const quoted = wanted.options?.quoted;
    if (quoted) {
      const found = quotedSource(quoted, timeline, origin, sent);
      if (found === null) store().notify("The quoted text is not found in the replies of this thread");
      setWanted(
        found === null ? null : { key: found, options: { passage: { quote: quotedPassage(quoted.quote) } } },
      );
      return;
    }
    const row = rows[rowIndexOf(rows, wanted.key)];
    if (!row) {
      // Before the conversation shown: show the earlier ones, and look again with the rows.
      if (!earlierShown && timeline.entries.some((entry) => entry.key === wanted.key)) setShownFor(thread.id);
      else setWanted(null);
      return;
    }
    setWanted(null);
    const inGroup = row.key !== wanted.key;
    if (wanted.options?.open) rememberOpen(memory, wanted.key);
    if (inGroup) rememberOpen(memory, row.key);
    if (inGroup || wanted.options?.open) setOpened({ row: row.key, at: performance.now() });
    place.pin();
    hold.current = { key: wanted.key, offset: PEEK, passage: wanted.options?.passage };
    markRevealed(revealed, null);
    setFlash(wanted.key);
    setPinnedAt(performance.now());
  }, [wanted, rows, earlierShown, timeline, origin, sent, thread.id, memory, place]);
  useEffect(() => {
    if (flash === null) return;
    const timer = setTimeout(() => {
      setFlash(null);
      markRevealed(revealed, null);
    }, 1500);
    return () => clearTimeout(timer);
  }, [flash]);

  const { mark, pressed } = useTimelineCursor(cursorAt, {
    threadId: thread.id,
    archived: thread.archived ?? false,
    rows,
    memory,
    expand,
    viewport: viewportRef,
    virtualizer,
    pin: place.pin,
    hold: (key, offset) => {
      place.pin();
      hold.current = { key, offset };
      setPinnedAt(performance.now());
    },
    follow: () => {
      unpin();
      hold.current = turn.current !== null && room > 0 ? { key: turn.current, offset: PEEK } : null;
      if (hold.current) setPinnedAt(performance.now());
      else virtualizer.scrollToEnd({ behavior: "auto" });
    },
    press: (row) => {
      if (row.key === "earlier") {
        const next = rows[rows.findIndex((each) => each.key === "earlier") + 1];
        cursorAt.current = next ? { key: next.key, block: 0, sentence: null } : null;
        showEarlier();
      } else if (row.key === "forked") setOriginFor(originShown ? null : thread.id);
      else if (row.entry?.kind === "rewind") {
        if (row.entry.undone || rewoundTurns(timeline, row.entry.seq) === 0) return false;
        toggleRewind(row.key);
      } else return false;
      return true;
    },
    peek: PEEK,
  });

  // Item ids are unique across threads, so a fork's origin can lend its sub-agents' steps.
  const originSteps = origin?.timeline.steps;
  const steps = useMemo(
    () => (originSteps ? { ...originSteps, ...timeline.steps } : timeline.steps),
    [originSteps, timeline.steps],
  );

  const items = virtualizer.getVirtualItems();
  return (
    <StepsContext value={steps}>
    <CursorMarks value={mark}>
    <div ref={frameRef} className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
      <div
        ref={viewportRef}
        role="region"
        aria-label="Timeline"
        tabIndex={0}
        className="timeline-text size-full min-h-0 min-w-0 scrollbar-thin scrollbar-gutter-stable overflow-y-auto overscroll-contain contain-content"
        onScroll={measureBelow}
        onWheel={scrolling}
        onTouchMove={scrolling}
        onKeyDown={(event) => SCROLL_KEYS.has(event.key) && scrolling()}
        // Dragging the scrollbar: the press lands on the viewport itself.
        onPointerDown={(event) => {
          if (event.target === event.currentTarget) scrolling();
          else pressed(event.target);
        }}
      >
        {/* Opaque under all of the content, so that the compositor scrolls it as a layer. The viewport's own
            background does not count: with a stable scrollbar gutter it is painted outside the content. */}
        <div className="min-h-full bg-background">
          {rows.length === 0 ? (
            <div className="mx-auto w-full max-w-[860px] px-6 pt-5">
              <p className="hint">Nothing here yet. Send the first message below.</p>
            </div>
          ) : (
            <div className="mx-auto w-full max-w-[860px] px-6">
              <div role="log" aria-relevant="additions" className="relative w-full" style={{ height: contentEnd }}>
                {items.map((virtual) => {
                  const row = rows[virtual.index]!;
                  return (
                    <div
                      key={virtual.key}
                      data-index={virtual.index}
                      data-row={row.key}
                      data-entry-key={row.entry && row.entry.kind !== "steps" && row.entry.kind !== "subthreads" ? row.key : undefined}
                      ref={virtualizer.measureElement}
                      className="absolute top-0 left-0 flex w-full min-w-0 flex-col"
                      style={{ transform: `translateY(${virtual.start}px)` }}
                    >
                      <CursorMark at={row.key} heading={row.entry?.kind === "steps"} />
                      {row.entry ? (
                        <EntryRow
                          key={opened?.row === row.key ? opened.at : undefined}
                          threadId={thread.id}
                          entryKey={row.key}
                          entry={row.entry}
                          thread={row.source ?? thread}
                          ofOrigin={row.source !== undefined}
                          rewound={row.rewound === true}
                          flash={flash !== null && (flash === row.key || row.entry.kind === "steps") ? flash : null}
                          turn={
                            row.entry.kind === "item"
                              ? (row.source ? turnsThere : turnsHere)?.get(row.entry.item.id)
                              : undefined
                          }
                          rewind={
                            row.entry.kind === "rewind" ? (
                              <RewindMark
                                thread={thread}
                                entry={row.entry}
                                turns={rewoundTurns(timeline, row.entry.seq)}
                                shown={shown.has(row.entry.key)}
                                toggle={() => toggleRewind(row.key)}
                                undoable={!row.source && timeline.undoableRewind === row.entry.seq}
                              />
                            ) : null
                          }
                          memory={memory}
                          place={place}
                        />
                      ) : row.key === "forked" ? (
                        <ForkedFrom
                          thread={thread}
                          origin={origin}
                          shown={originShown}
                          toggle={() => setOriginFor(originShown ? null : thread.id)}
                        />
                      ) : (
                        <Button variant="ghost" size="sm" className="self-center" onClick={showEarlier}>
                          Show {earlier === 1 ? "the earlier conversation" : `${earlier} earlier conversations`}
                        </Button>
                      )}
                    </div>
                  );
                })}
              </div>
              {room > 0 && <div aria-hidden style={{ height: room }} />}
            </div>
          )}
        </div>
      </div>
      <Button
        variant="secondary"
        size="icon-sm"
        className={cn(
          "absolute bottom-4 left-1/2 -translate-x-1/2 border-border bg-background text-foreground transition-[translate,scale,opacity] duration-200 hover:bg-muted hover:text-foreground",
          below ? "translate-y-0 scale-100 opacity-100" : "pointer-events-none translate-y-full scale-95 opacity-0",
        )}
        tabIndex={below ? 0 : -1}
        aria-hidden={!below}
        onClick={toEnd}
      >
        <ArrowDownIcon />
        <span className="sr-only">Scroll to end</span>
      </Button>
      <QuoteSelection threadId={thread.id} viewport={viewportRef} frame={frameRef} />
    </div>
    </CursorMarks>
    </StepsContext>
  );
}
