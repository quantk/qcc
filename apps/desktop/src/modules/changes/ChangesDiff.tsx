// A virtualized diff of a thread's changes: each file is read when it comes into
// view and highlighted line by line in a worker; the whole diff scrolls sideways as one.

import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ChevronDownIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  ChevronsUpDownIcon,
  FoldVerticalIcon,
  MessageSquarePlusIcon,
  UnfoldVerticalIcon,
} from "lucide-react";
import {
  type CSSProperties,
  type ReactNode,
  type Ref,
  memo,
  useCallback,
  useEffect,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import type { ChangedFile, Thread } from "../../api/protocol.gen";
import { type ChangesState, type ThreadChangesReader, isBinary, shownDiffs } from "../../state/changes";
import type { CommentStop } from "../../state/commentNav";
import type { DiffFile, DiffLine } from "../../state/diff";
import { EXPAND_STEP, type ExpandHow, type Gap, gapActions } from "../../state/diffGaps";
import {
  type SearchHit,
  hitMarks,
  hitRow,
  keepCurrent,
  markedPieces,
  searchChanges,
  stepHit,
} from "../../state/diffSearch";
import type { DiffView } from "../../state/threadNav";
import { type ChangesFocus, focusRow } from "../../state/focus";
import { onlyMoved, pathLabel, pathNow } from "../../state/renames";
import {
  type DiffRow,
  type FileNote,
  LINE_HEIGHT,
  diffExtent,
  diffRows,
  estimateRowHeight,
  firstChange,
  shownFile,
  wantedPaths,
} from "../../state/diffRows";
import type { Token } from "@/lib/highlightProtocol";
import { type InView, diffHighlights } from "@/lib/diffHighlights";
import { ChangedPath, DiffStat, diffDocument } from "../../ui/kit";
import {
  CodeText,
  SEARCH_CURRENT_CLASS,
  SEARCH_HIT_CLASS,
  SourceStatusList,
  clickSource,
  hoverSource,
  keySource,
  leaveSource,
} from "../../ui/kit/SourceCode";
import { useSourceSurface } from "../../ui/kit/sourceSessions";
import type { LineSpan } from "../../state/sourceText";
import { type LineSelect, useLineSelect } from "./useLineSelect";
import { type SourceDecoration, type SourceDocument, type SourceStatus, matchesShortcut } from "../../ui/registry";
import { Button } from "@/components/ui/button";
import { ChangesSearch } from "./ChangesSearch";
import type { DiffNotes } from "./review";
import { cn } from "@/lib/utils";

const READ_AHEAD = 80;

const NO_FILES: ChangedFile[] = [];

const statusTag: Record<ChangedFile["kind"], string> = { added: "new", untracked: "new", deleted: "deleted", modified: "" };

/** Context lines kept above the first change when a file opens whole. */
const LEAD_LINES = 4;

/** As `estimateRowHeight` guesses it. */
const FILE_HEADER = 31;

/** Where the head of a long note is stuck: under the header of its file. */
const NOTE_TOP = { "--note-top": `${FILE_HEADER}px` } as CSSProperties;

/** Clearance for the file header stuck over the view: a header plus a line. */
const UNDER_HEADER = FILE_HEADER + LINE_HEIGHT;
/** How long the cards may take to fold and unfold after one was gone to. */
const SETTLES_MS = 400;

export type FileActions = (path: string, changed: ChangedFile | undefined) => ReactNode;

/** `jump` brings a file into view, `show` a note on one, `top` what is before them; `fold` folds or unfolds a file. */
export type DiffHandle = {
  jump: (path: string) => void;
  show: (path: string, id: string) => void;
  top: () => void;
  fold: (path: string, folded: boolean) => void;
};

type Anchor = { key: string; offset: number; header: string; headerOffset: number };

export function ChangesDiff({
  thread,
  reader,
  state,
  review,
  select,
  lead,
  bar,
  inset,
  focus,
  fileActions,
  handle,
  onCurrent,
  folded,
}: {
  thread: Thread;
  reader: ThreadChangesReader;
  state: ChangesState;
  review: DiffNotes;
  /** Lets lines be picked by their numbers, and by selecting their text. */
  select?: LineSelect;
  /** Content before the diff. */
  lead: ReactNode;
  /** Stays above the diff as it scrolls; `go` brings a comment into view, `view` is the part that is read. */
  bar?: (go: (stop: CommentStop) => void, view: DiffView) => ReactNode;
  inset: number;
  focus?: ChangesFocus | null;
  fileActions?: FileActions;
  handle?: Ref<DiffHandle>;
  /** Told of the file at the top of the view as it changes. */
  onCurrent?: (path: string | null) => void;
  /** Files that stay folded until the user opens them. */
  folded?: ReadonlySet<string>;
}) {
  const owner = useId();
  const scrollRef = useRef<HTMLDivElement>(null);
  const [toggled, setOpened] = useState<ReadonlyMap<string, boolean>>(new Map());
  const opened = useMemo(
    () => (folded ? new Map([...[...folded].map((path) => [path, false] as const), ...toggled]) : toggled),
    [folded, toggled],
  );
  const files = state.changes?.files ?? NO_FILES;
  const changed = useMemo(() => new Map(files.map((file) => [file.path, file])), [files]);
  const diffs = shownDiffs(state);
  const rows = useMemo(
    () => diffRows({ files, diffs, opened, heads: review.heads, below: review.below }),
    [files, diffs, opened, review.heads, review.below],
  );
  const fileOf = useCallback((path: string) => shownFile(diffs.get(path)), [diffs]);
  const expand = useCallback((path: string, gap: number, how: ExpandHow) => reader.expand(path, gap, how), [reader]);

  const [find, setFind] = useState<{ open: boolean; query: string }>({ open: false, query: "" });
  const searchInput = useRef<HTMLInputElement>(null);
  const query = find.open ? find.query : "";
  const searching = query !== "";
  const allPaths = useMemo(() => files.map((file) => file.path), [files]);
  const result = useMemo(() => searchChanges(query, files, diffs), [query, files, diffs]);
  // The hit gone to, kept by what it is, so it stays as more files are read or lines expanded.
  const [hit, setHit] = useState<SearchHit | null>(null);
  const current = useMemo(() => keepCurrent(hit, result.hits, allPaths), [hit, result.hits, allPaths]);
  const marks = useMemo(() => hitMarks(result.hits, current), [result.hits, current]);
  const extent = useMemo(() => diffExtent(rows, fileOf), [rows, fileOf]);
  const viewWidth = useWidth(scrollRef);

  const virtualizer = useVirtualizer({
    count: rows.length + 1,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) => (index === 0 ? 120 : estimateRowHeight(rows[index - 1]!)),
    getItemKey: (index) => (index === 0 ? "lead" : rows[index - 1]!.key),
    overscan: 30,
  });
  const items = virtualizer.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items.at(-1)?.index ?? 0;

  // Keeps the top row in place when rows above it come or go (a diff read in, a file
  // folded, a comment drawn).
  const anchor = useRef<Anchor | null>(null);
  const rowsRef = useRef(rows);
  rowsRef.current = rows;
  const remember = useCallback(() => {
    const element = scrollRef.current;
    if (!element) return;
    const top = element.scrollTop;
    // The items drawn may be a frame behind the scroll; the measurements are not.
    const measured = virtualizer.measurementsCache;
    let low = 1;
    let high = measured.length - 1;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (measured[middle]!.end > top) high = middle;
      else low = middle + 1;
    }
    const shown = measured[low];
    const row = shown && rowsRef.current[low - 1];
    if (!shown || !row || top === 0) {
      anchor.current = null;
      return;
    }
    const header = `f:${row.path}`;
    const headerAt = rowsRef.current.findIndex((other) => other.key === header);
    const headerStart = measured[headerAt + 1]?.start ?? shown.start;
    anchor.current = { key: row.key, offset: shown.start - top, header, headerOffset: headerStart - top };
  }, [virtualizer]);
  useLayoutEffect(() => {
    const element = scrollRef.current;
    const held = anchor.current;
    if (!element || !held || element.scrollTop === 0) return;
    let at = rows.findIndex((row) => row.key === held.key);
    let offset = held.offset;
    if (at < 0) {
      at = rows.findIndex((row) => row.key === held.header);
      offset = held.headerOffset;
    }
    const start = at >= 0 ? virtualizer.measurementsCache[at + 1]?.start : undefined;
    if (start === undefined) return;
    if (Math.abs(start - offset - element.scrollTop) >= 1) element.scrollTop = start - offset;
  }, [rows, virtualizer]);

  useEffect(() => {
    // Searching reads every file, after those in view, so matches in folded files are found too.
    const inView = wantedPaths(rows, first - 1, last - 1 + READ_AHEAD);
    reader.want(searching ? [...inView, ...allPaths] : inView);
  }, [reader, rows, first, last, state, searching, allPaths]);

  useEffect(() => {
    const inView = new Map<DiffFile, InView>();
    for (let index = Math.max(1, first); index <= last; index++) {
      const row = rows[index - 1];
      if (row?.kind !== "line") continue;
      const file = fileOf(row.path);
      if (!file) continue;
      const seen = inView.get(file);
      if (seen) seen.to = row.index;
      else inView.set(file, { file, from: row.index, to: row.index });
    }
    diffHighlights.show(owner, [...inView.values()]);
  }, [owner, rows, first, last, fileOf]);
  useEffect(() => () => diffHighlights.show(owner, []), [owner]);
  useSyncExternalStore(diffHighlights.subscribe, diffHighlights.getVersion);

  // Open, read files are source documents by path, so clicks and keys here reach the source decorators.
  const documents = useMemo(() => {
    const open: SourceDocument[] = [];
    for (const row of rows) {
      if (row.kind !== "file" || !row.open) continue;
      const file = fileOf(row.path);
      if (file && !file.binary) open.push(diffDocument(thread, file, row.path));
    }
    return open;
  }, [rows, fileOf, thread]);
  const surface = useSourceSurface(documents);
  const { sessions } = surface;
  useEffect(() => {
    sessions.reveal = (path, line) => {
      const element = scrollRef.current;
      const key = `l:${path}:${line - 1}`;
      const at = rowsRef.current.findIndex((row) => row.key === key);
      const start = virtualizer.measurementsCache[at + 1]?.start;
      if (!element || at < 0 || start === undefined) return;
      const top = element.scrollTop;
      // In sight is under the file's header stuck over the top of the view.
      if (start >= top + UNDER_HEADER - LINE_HEIGHT && start + LINE_HEIGHT <= top + element.clientHeight) return;
      const offset = Math.round(element.clientHeight / 2);
      anchor.current = { key, offset, header: `f:${path}`, headerOffset: 0 };
      element.scrollTop = start - offset;
    };
    return () => {
      sessions.reveal = null;
    };
  }, [sessions, virtualizer]);

  // The last files are too short to reach the top of the view: one jumped to is the current one
  // until the view is scrolled further.
  const landed = useRef<{ path: string; top: number } | null>(null);
  const [, setJumps] = useState(0);
  const jump = useCallback(
    (path: string) => {
      const element = scrollRef.current;
      const key = `f:${path}`;
      const at = rowsRef.current.findIndex((row) => row.key === key);
      const start = virtualizer.measurementsCache[at + 1]?.start;
      if (!element || at < 0 || start === undefined) return;
      // Anchored to its header from now on, as diffs above and below it are read in.
      anchor.current = { key, offset: 0, header: key, headerOffset: 0 };
      element.scrollTop = start;
      landed.current = { path, top: element.scrollTop };
      setJumps((count) => count + 1);
    },
    [virtualizer],
  );
  const toggle = useCallback((path: string, open: boolean) => {
    setOpened((current) => new Map(current).set(path, open));
  }, []);

  // A file opened whole is scrolled to its first change once read; otherwise the
  // lines before it push the change out of sight.
  const seek = useRef<string | null>(null);
  const showWhole = useCallback(
    (path: string, on: boolean) => {
      seek.current = on ? path : null;
      if (on) toggle(path, true);
      reader.setFull(path, on);
    },
    [reader, toggle],
  );
  useLayoutEffect(() => {
    const path = seek.current;
    const element = scrollRef.current;
    if (!path || !element) return;
    const diff = state.diffs.get(path);
    if (!state.full.has(path)) {
      seek.current = null;
      return;
    }
    if (diff?.state !== "read" || !diff.full) {
      if (diff?.state === "failed") seek.current = null;
      return;
    }
    seek.current = null;
    const index = firstChange(diff.file);
    if (index === null) return;
    const key = `l:${path}:${Math.max(0, index - LEAD_LINES)}`;
    const at = rows.findIndex((row) => row.key === key);
    const start = virtualizer.measurementsCache[at + 1]?.start;
    if (at < 0 || start === undefined) return;
    anchor.current = { key, offset: UNDER_HEADER, header: `f:${path}`, headerOffset: 0 };
    element.scrollTop = start - UNDER_HEADER;
  }, [rows, state, virtualizer]);

  const focusing = useRef<ChangesFocus | null>(null);
  const focusSeen = useRef(0);
  useEffect(() => {
    if (!focus || focus.seq === focusSeen.current) return;
    focusSeen.current = focus.seq;
    focusing.current = focus;
    toggle(focus.path, true);
  }, [focus, toggle]);
  useLayoutEffect(() => {
    const asked = focusing.current;
    const element = scrollRef.current;
    if (!asked || !element) return;
    const want = { ...asked, path: pathNow(files, asked.path) };
    if (want.path !== asked.path) {
      focusing.current = want;
      toggle(want.path, true);
    }
    const failed = state.diffs.get(want.path)?.state === "failed";
    const found = focusRow(want, fileOf(want.path));
    const key = found ?? `f:${want.path}`;
    const at = rows.findIndex((row) => row.key === key);
    const start = virtualizer.measurementsCache[at + 1]?.start;
    if (at < 0 || start === undefined) return;
    const room = found !== null && found !== `f:${want.path}` ? UNDER_HEADER : 0;
    anchor.current = { key, offset: room, header: `f:${want.path}`, headerOffset: 0 };
    element.scrollTop = start - room;
    if (found !== null || failed) focusing.current = null;
  }, [rows, state, virtualizer, fileOf, files, toggle]);

  // A comment stepped to from the bar: open and read its file, then scroll the line under
  // the stuck header.
  const seeking = useRef<{ id: string; path: string } | null>(null);
  const [seekSeq, setSeekSeq] = useState(0);
  const settling = useRef<{ key: string; room: number; top: number; until: number } | null>(null);
  const show = useCallback(
    (path: string, id: string) => {
      seeking.current = { id, path };
      toggle(path, true);
      setSeekSeq((seq) => seq + 1);
    },
    [toggle],
  );
  const goToComment = useCallback((stop: CommentStop) => show(stop.path, stop.comment.id), [show]);
  const toTop = useCallback(() => {
    seeking.current = null;
    anchor.current = null;
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
  }, []);
  useImperativeHandle(
    handle,
    () => ({ jump, show, top: toTop, fold: (path, folded) => toggle(path, !folded) }),
    [jump, show, toTop, toggle],
  );
  useLayoutEffect(() => {
    const want = seeking.current;
    const element = scrollRef.current;
    if (!want || !element) return;
    const header = `f:${want.path}`;
    const failed = state.diffs.get(want.path)?.state === "failed";
    const read = fileOf(want.path) !== undefined;
    let key = header;
    let room = 0;
    const place = read ? review.locate(want.path, want.id) : null;
    if (place === "head") {
      key = `h:${want.path}`;
      room = UNDER_HEADER - LINE_HEIGHT;
    } else if (typeof place === "number") {
      key = `l:${want.path}:${place}`;
      room = UNDER_HEADER;
    }
    const at = rows.findIndex((row) => row.key === key);
    const start = virtualizer.measurementsCache[at + 1]?.start;
    if (at < 0 || start === undefined) return;
    anchor.current = { key, offset: room, header, headerOffset: 0 };
    element.scrollTop = start - room;
    settling.current = { key, room, top: element.scrollTop, until: performance.now() + SETTLES_MS };
    if ((read && place !== "settling") || failed) {
      seeking.current = null;
      if (read) review.flash(want.id);
    }
  }, [rows, state, virtualizer, fileOf, review, seekSeq]);
  // The card left behind folds as this one is gone to, which is measured only after the scroll.
  const height = virtualizer.getTotalSize();
  useLayoutEffect(() => {
    const element = scrollRef.current;
    const landing = settling.current;
    if (!element || !landing) return;
    // Scrolled since by the user.
    if (performance.now() > landing.until || Math.abs(element.scrollTop - landing.top) >= 1) {
      settling.current = null;
      return;
    }
    const at = rowsRef.current.findIndex((row) => row.key === landing.key);
    const start = virtualizer.measurementsCache[at + 1]?.start;
    if (at < 0 || start === undefined) return;
    element.scrollTop = start - landing.room;
    landing.top = element.scrollTop;
  }, [height, virtualizer]);

  // Going to a hit: open its file, then scroll its row into view and its text into sight sideways.
  const seekingHit = useRef<SearchHit | null>(null);
  const [hitSeq, setHitSeq] = useState(0);
  const goToHit = useCallback(
    (target: SearchHit | undefined) => {
      setHit(target ?? null);
      if (!target) return;
      seekingHit.current = target;
      toggle(target.path, true);
      setHitSeq((seq) => seq + 1);
    },
    [toggle],
  );
  // A new query goes to its first hit as soon as there is one.
  const toFirst = useRef(false);
  const typed = useCallback((text: string) => {
    toFirst.current = true;
    setHit(null);
    setFind((now) => ({ ...now, query: text }));
  }, []);
  useEffect(() => {
    if (!toFirst.current || result.hits.length === 0) return;
    toFirst.current = false;
    goToHit(result.hits[0]);
  }, [result.hits, goToHit]);
  const stepFind = useCallback(
    (by: 1 | -1) => goToHit(result.hits[stepHit(current, result.hits.length, by)]),
    [goToHit, result.hits, current],
  );
  const openFind = useCallback(() => {
    setFind((now) => ({ ...now, open: true }));
    // Already open: take the focus back to it, the query selected to type over.
    requestAnimationFrame(() => {
      searchInput.current?.focus();
      searchInput.current?.select();
    });
  }, []);
  const closeFind = useCallback(() => {
    setFind((now) => ({ ...now, open: false }));
    seekingHit.current = null;
    toFirst.current = false;
    scrollRef.current?.focus();
  }, []);
  useLayoutEffect(() => {
    const want = seekingHit.current;
    const element = scrollRef.current;
    if (!want || !element) return;
    const key = hitRow(want);
    const at = rows.findIndex((row) => row.key === key);
    const start = virtualizer.measurementsCache[at + 1]?.start;
    if (at < 0 || start === undefined) {
      if (state.diffs.get(want.path)?.state === "failed") seekingHit.current = null;
      return;
    }
    seekingHit.current = null;
    const top = element.scrollTop;
    const room = want.index === null ? 0 : UNDER_HEADER - LINE_HEIGHT;
    if (start < top + room || start + LINE_HEIGHT > top + element.clientHeight) {
      const offset = want.index === null ? 0 : Math.round(element.clientHeight / 2);
      anchor.current = { key, offset, header: `f:${want.path}`, headerOffset: 0 };
      element.scrollTop = start - offset;
    }
    if (want.index === null) return;
    const line = want.index + 1;
    // The line is drawn on the next frame, once the virtualizer sees the new scroll.
    requestAnimationFrame(() => {
      const code = element.querySelector<HTMLElement>(
        `[data-source-doc="${CSS.escape(want.path)}"][data-source-line="${line}"] [data-source-code]`,
      );
      if (code) revealSideways(element, code, want, inset);
    });
  }, [rows, state, virtualizer, hitSeq, inset]);

  // Rows are positioned absolutely, out of their file's flow, so the current file's header
  // is drawn again over them instead of being `position: sticky`.
  const fileSpans = useMemo(() => {
    const spans = new Map<string, { header: number; end: number }>();
    rows.forEach((row, index) => {
      if (row.kind === "file") spans.set(row.path, { header: index, end: index });
      else if (row.kind === "end") spans.get(row.path)!.end = index;
    });
    return spans;
  }, [rows]);
  const picking = useLineSelect(scrollRef, select);
  const top = virtualizer.scrollOffset ?? 0;
  const currentPath =
    landed.current && Math.abs(landed.current.top - top) < 1 ? landed.current.path : (rowAt(rows, virtualizer.measurementsCache, top)?.path ?? null);
  useEffect(() => onCurrent?.(currentPath), [onCurrent, currentPath]);
  const rowOf = useMemo(() => {
    let at: Map<string, number> | null = null;
    return (key: string) => (at ??= new Map(rows.map((row, index) => [row.key, index]))).get(key);
  }, [rows]);
  const reading = (): DiffView => {
    const measured = virtualizer.measurementsCache;
    const height = virtualizer.scrollRect?.height ?? 0;
    const bottom = rowIndexAt(measured, top + height);
    // At the end nothing more comes up to the middle.
    const ended = top + height >= virtualizer.getTotalSize() - 1;
    return {
      rowOf,
      top: top < (measured[0]?.end ?? 0) ? -1 : rowIndexAt(measured, top + FILE_HEADER),
      middle: ended ? bottom : rowIndexAt(measured, top + height / 2),
      bottom,
      seeking: seeking.current?.id ?? null,
    };
  };
  const stuck = stuckHeader(rows, fileSpans, virtualizer.measurementsCache, top);

  const gutter = `calc(${extent.digits}ch + 12px)`;
  const width = `max(100%, calc(${2 * inset + 2}px + 2 * ${gutter} + ${extent.columns + 3}ch + 12px))`;
  const pinned: CSSProperties = { width: viewWidth || "100%", paddingLeft: inset, paddingRight: inset };

  const stuckRow = stuck && rows[stuck.index];
  return (
    <div
      data-changes-view
      className="flex min-h-0 flex-1 flex-col"
      onKeyDown={(event) => {
        if (matchesShortcut(event.nativeEvent, "Ctrl+F")) {
          event.preventDefault();
          openFind();
        } else if (event.key === "Escape" && find.open && event.target === scrollRef.current) {
          event.preventDefault();
          closeFind();
        }
      }}
    >
      {find.open && (
        <ChangesSearch
          input={searchInput}
          query={find.query}
          setQuery={typed}
          result={result}
          current={current}
          step={stepFind}
          close={closeFind}
        />
      )}
      {bar?.(goToComment, reading())}
      <div
        ref={scrollRef}
        tabIndex={0}
        // The background makes the scrolled layer opaque, so Chromium scrolls it off the main thread.
        className="min-h-0 flex-1 overflow-auto bg-background outline-none [overflow-anchor:none]"
        style={NOTE_TOP}
        onScroll={remember}
        onPointerDown={picking.onPointerDown}
        onMouseDown={picking.onMouseDown}
        onClick={(event) => {
          if (!picking.onClick(event)) clickSource(event, sessions);
        }}
        onMouseMove={(event) => hoverSource(event, sessions)}
        onMouseLeave={() => leaveSource(sessions)}
        onKeyDown={(event) => {
          if (!select?.onKey?.(event)) keySource(event, sessions);
        }}
      >
        {stuck && stuckRow?.kind === "file" && (
          // Zero height so the rows under it keep their places.
          <div className="pointer-events-none sticky top-0 left-0 z-10 h-0" style={{ width: viewWidth || "100%" }}>
            <div
              className="pointer-events-auto bg-background font-sans leading-normal"
              style={{ ...pinned, width: "100%", transform: `translateY(${stuck.shift}px)` }}
            >
              <PinnedRow
                row={stuckRow}
                stuck
                changed={changed.get(stuckRow.path)}
                file={fileOf(stuckRow.path)}
                state={state}
                review={review}
                toggle={toggle}
                showWhole={showWhole}
                fileActions={fileActions}
                status={surface.status(stuckRow.path)}
                pathMarks={marks.paths.get(stuckRow.path)}
              />
            </div>
          </div>
        )}
        <div
          className="relative font-[family-name:var(--mono)] text-code"
          style={{ height: virtualizer.getTotalSize(), width, lineHeight: `${LINE_HEIGHT}px` }}
        >
          {items.map((item) => {
            const place: CSSProperties = { transform: `translateY(${item.start}px)` };
            if (item.index === 0) {
              return (
                <div key={item.key} data-index={0} ref={virtualizer.measureElement} className="absolute top-0 left-0 w-full" style={place}>
                  <div className="sticky left-0 py-1.5 font-sans text-sm leading-normal [--note-top:0px]" style={pinned}>
                    {lead}
                  </div>
                </div>
              );
            }
            const row = rows[item.index - 1]!;
            if (row.kind === "line") {
              const file = fileOf(row.path);
              const line = file?.lines[row.index];
              if (!file || !line) return null;
              return (
                <LineRow
                  key={item.key}
                  file={file}
                  index={row.index}
                  line={line}
                  tokens={diffHighlights.tokens(file, row.index)}
                  decorations={withHits(surface.byLine(row.path).get(row.index + 1), marks.lines.get(row.path)?.get(row.index), row.index + 1)}
                  gutter={gutter}
                  inset={inset}
                  viewWidth={viewWidth}
                  start={item.start}
                  pick={review.addon.pick && (review.addon.canPick?.(file, row.index) ?? true) ? review.addon.pick : undefined}
                  pickLabel={select?.label}
                  marked={picking.holds(row.path, row.index) || (review.marked?.get(row.path)?.has(row.index) ?? false)}
                  numbered={select !== undefined}
                  gap={file.gaps?.get(row.index)}
                  gapReading={state.wholes.get(row.path)?.state === "reading"}
                  gapError={wholeError(state, row.path)}
                  expand={expand}
                />
              );
            }
            return (
              <div
                key={item.key}
                data-index={item.index}
                ref={virtualizer.measureElement}
                className="absolute top-0 left-0 w-full font-sans leading-normal"
                // What is stuck inside a note reckons with its `top`, and knows nothing of a transform.
                style={row.kind === "head" || row.kind === "below" ? { top: item.start } : place}
              >
                <div className="sticky left-0" style={pinned}>
                  <PinnedRow
                    row={row}
                    changed={changed.get(row.path)}
                    file={fileOf(row.path)}
                    state={state}
                    review={review}
                    toggle={toggle}
                    showWhole={showWhole}
                    fileActions={fileActions}
                    status={row.kind === "file" ? surface.status(row.path) : undefined}
                    pathMarks={row.kind === "file" ? marks.paths.get(row.path) : undefined}
                  />
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

/** `measured[i + 1]` is `rows[i]`: the first item is the lead. */
function rowIndexAt(measured: readonly { end: number }[], top: number): number {
  let low = 1;
  let high = measured.length - 1;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (measured[middle]!.end > top) high = middle;
    else low = middle + 1;
  }
  return low - 1;
}

const rowAt = (rows: readonly DiffRow[], measured: readonly { end: number }[], top: number): DiffRow | undefined => rows[rowIndexAt(measured, top)];

/**
 * The file header to draw stuck at `top` and how far the next file pushes it up; none
 * while the lead is in view.
 */
function stuckHeader(
  rows: readonly DiffRow[],
  spans: ReadonlyMap<string, { header: number; end: number }>,
  measured: readonly { start: number; end: number; size: number }[],
  top: number,
): { index: number; shift: number } | null {
  if (top <= 0 || measured.length < 2) return null;
  const row = rowAt(rows, measured, top);
  const span = row && spans.get(row.path);
  const header = span && measured[span.header + 1];
  const end = span && measured[span.end + 1];
  if (!span || !header || !end || header.start >= top) return null;
  // The file's box closes at the top of its end row and a pixel of border.
  const shift = Math.min(0, end.start + 1 - top - header.size);
  return shift <= -header.size ? null : { index: span.header, shift };
}

function withHits(
  decorations: readonly SourceDecoration[] | undefined,
  hits: readonly (LineSpan & { current: boolean })[] | undefined,
  line: number,
): readonly SourceDecoration[] | undefined {
  if (!hits) return decorations;
  const marks: SourceDecoration[] = hits.map((hit) => ({
    line,
    start: hit.start,
    end: hit.end,
    kind: hit.current ? "search-current" : "search",
  }));
  return decorations ? [...decorations, ...marks] : marks;
}

/** Scrolls sideways so the hit's text is in sight, unless it already is. */
function revealSideways(view: HTMLElement, code: HTMLElement, hit: LineSpan, inset: number) {
  const range = textRange(code, hit.start, hit.end);
  if (!range) return;
  const box = range.getBoundingClientRect();
  const frame = view.getBoundingClientRect();
  const left = box.left - frame.left;
  const right = box.right - frame.left;
  const width = view.clientWidth - inset;
  if (left >= inset && right <= width) return;
  // Where the code starts with nothing scrolled: left of it are the line numbers.
  const codeStart = code.getBoundingClientRect().left - frame.left + view.scrollLeft;
  const target = left + view.scrollLeft;
  view.scrollLeft = target + (right - left) <= width ? 0 : Math.max(0, target - Math.max(codeStart, width / 3));
}

function textRange(root: HTMLElement, start: number, end: number): Range | null {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  let offset = 0;
  let started = false;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const length = node.textContent?.length ?? 0;
    if (!started && start <= offset + length) {
      range.setStart(node, start - offset);
      started = true;
    }
    if (started && end <= offset + length) {
      range.setEnd(node, end - offset);
      return range;
    }
    offset += length;
  }
  return null;
}

function MarkedText({ text, marks }: { text: string; marks: readonly (LineSpan & { current: boolean })[] }) {
  return markedPieces(text, marks).map((piece, index) =>
    piece.mark ? (
      <span key={index} className={piece.mark === "current" ? SEARCH_CURRENT_CLASS : SEARCH_HIT_CLASS}>
        {piece.text}
      </span>
    ) : (
      piece.text
    ),
  );
}

function useWidth(ref: React.RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    setWidth(element.clientWidth);
    const observer = new ResizeObserver(() => setWidth(element.clientWidth));
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}

const signOf = { add: "+", del: "−", context: " " } as const;

const lineTone: Record<DiffLine["kind"], string> = {
  add: "bg-[var(--green-bg)]",
  del: "bg-[var(--red-bg)]",
  context: "",
  hunk: "bg-[var(--panel)] text-muted-foreground",
  note: "bg-[var(--panel)] text-muted-foreground",
};

const LineRow = memo(function LineRow({
  file,
  index,
  line,
  tokens,
  decorations,
  gutter,
  inset,
  viewWidth,
  start,
  pick,
  pickLabel = "Comment on this line",
  marked,
  numbered,
  gap,
  gapReading,
  gapError,
  expand,
}: {
  file: DiffFile;
  index: number;
  line: DiffLine;
  tokens: Token[] | undefined;
  decorations: readonly SourceDecoration[] | undefined;
  gutter: string;
  inset: number;
  /** The file's box takes the view's width, whatever the line's. */
  viewWidth: number;
  start: number;
  pick?: (file: DiffFile, index: number) => void;
  pickLabel?: string;
  marked: boolean;
  /** Lines are picked by their numbers. */
  numbered: boolean;
  /** Unchanged lines hidden here, which the gutter offers to show. */
  gap?: Gap;
  gapReading?: boolean;
  gapError?: string;
  expand: (path: string, gap: number, how: ExpandHow) => void;
}) {
  const number = cn(
    "flex-none pr-1.5 text-right text-muted-foreground select-none",
    marked ? "text-foreground" : "opacity-70",
    numbered && "cursor-pointer hover:text-foreground hover:opacity-100",
  );
  return (
    <div
      className="absolute top-0 left-0 flex w-full"
      style={{ height: LINE_HEIGHT, transform: `translateY(${start}px)` }}
      data-source-doc={file.path}
      data-source-line={index + 1}
    >
      {/* The box is as wide as the view while lines may be wider and scroll under it:
          its sides are drawn stuck over the line and its margins hide what scrolls past,
          so a long line stays inside the box. */}
      <div
        aria-hidden
        className="pointer-events-none sticky left-0 z-[1] flex h-full flex-none"
        style={viewWidth ? { width: viewWidth, marginRight: -viewWidth } : { width: "100%", marginRight: "-100%" }}
      >
        <div className="h-full flex-none bg-background" style={{ width: inset }} />
        <div className="h-full min-w-0 flex-1 border-x" />
        <div className="h-full flex-none bg-background" style={{ width: inset }} />
      </div>
      <div
        className={cn(
          "group/line flex h-full min-w-0 flex-1 border-x border-transparent whitespace-pre",
          lineTone[line.kind],
          marked && "bg-(--brand-bg)",
        )}
        style={{ marginLeft: inset, marginRight: inset }}
      >
        {line.kind === "hunk" || line.kind === "note" ? (
          <>
            <span className="flex flex-none items-center justify-end gap-0.5 pr-1" style={{ width: `calc(2 * ${gutter})` }}>
              {gap && (
                <GapButtons
                  gap={gap}
                  reading={gapReading}
                  error={gapError}
                  expand={(how) => expand(file.path, gap.id, how)}
                />
              )}
            </span>
            <span className="px-1.5">{line.text || (gap && gapText(gap))}</span>
          </>
        ) : (
          <>
            <span className={cn("relative", number)} style={{ width: gutter }} data-line-number="">
              {pick && (
                <Button
                  variant="ghost"
                  size="icon-xs"
                  data-touch-hit="off"
                  className="absolute top-0 left-0.5 size-[1.45em] bg-muted opacity-0 group-hover/line:opacity-100 focus-visible:opacity-100"
                  title={pickLabel}
                  aria-label={pickLabel}
                  onClick={() => pick(file, index)}
                >
                  <MessageSquarePlusIcon />
                </Button>
              )}
              {line.oldNo}
            </span>
            <span className={number} style={{ width: gutter }} data-line-number="">
              {line.newNo}
            </span>
            <span className="flex-1 px-1.5">
              <span className="inline-block w-[1.4ch] text-muted-foreground select-none">{signOf[line.kind]}</span>
              <span data-source-code="">
                <CodeText
                  text={line.text}
                  tokens={tokens?.map(([content, style]) => ({ content, style: style as CSSProperties }))}
                  decorations={decorations}
                />
              </span>
            </span>
          </>
        )}
      </div>
    </div>
  );
});

const gapIcons = { up: ChevronUpIcon, down: ChevronDownIcon, all: ChevronsUpDownIcon } as const;

function gapLabel(how: ExpandHow, gap: Gap): string {
  switch (how) {
    case "up":
      return `Show ${EXPAND_STEP} lines above`;
    case "down":
      return `Show ${EXPAND_STEP} lines below`;
    case "all":
      return gap.hidden === null ? "Show the rest of the file" : `Show all ${gap.hidden.toLocaleString()} hidden lines`;
  }
}

function gapText(gap: Gap): string {
  return gap.hidden === null ? "" : `${gap.hidden.toLocaleString()} unchanged ${gap.hidden === 1 ? "line" : "lines"}`;
}

function GapButtons({
  gap,
  reading,
  error,
  expand,
}: {
  gap: Gap;
  reading?: boolean;
  error?: string;
  expand: (how: ExpandHow) => void;
}) {
  return gapActions(gap).map((how) => {
    const Icon = gapIcons[how];
    const label = error ? `${gapLabel(how, gap)} (the file could not be read: ${error})` : gapLabel(how, gap);
    return (
      <Button
        key={how}
        variant="ghost"
        size="icon-xs"
        className="size-[16px] text-muted-foreground hover:text-foreground"
        title={label}
        aria-label={label}
        disabled={reading}
        onClick={() => expand(how)}
      >
        <Icon />
      </Button>
    );
  });
}

function wholeError(state: ChangesState, path: string): string | undefined {
  const whole = state.wholes.get(path);
  return whole?.state === "failed" ? whole.error : undefined;
}

function PinnedRow({
  row,
  stuck = false,
  changed,
  file,
  state,
  review,
  toggle,
  showWhole,
  fileActions,
  status,
  pathMarks,
}: {
  row: Exclude<DiffRow, { kind: "line" }>;
  /** Drawn over the top of the view as the file scrolls under it. */
  stuck?: boolean;
  changed: ChangedFile | undefined;
  file: DiffFile | undefined;
  state: ChangesState;
  review: DiffNotes;
  toggle: (path: string, open: boolean) => void;
  showWhole: (path: string, on: boolean) => void;
  fileActions?: FileActions;
  status?: readonly SourceStatus[];
  pathMarks?: readonly (LineSpan & { current: boolean })[];
}) {
  switch (row.kind) {
    case "file": {
      const additions = changed?.additions ?? file?.additions;
      const deletions = changed?.deletions ?? file?.deletions ?? 0;
      const tag = changed && isBinary(changed) ? "binary" : changed ? statusTag[changed.kind] : "";
      const onlyRenamed = changed !== undefined && onlyMoved(changed);
      const unfolds = !onlyRenamed || review.heads.has(row.path);
      const path = changed ?? { path: row.path };
      const label = pathLabel(path);
      // A new or deleted file is shown whole anyway; a binary one not at all.
      const canShowWhole = changed?.kind === "modified" && !isBinary(changed) && !file?.binary && !onlyRenamed;
      const whole = state.full.has(row.path);
      const wholeLabel = whole ? "Show only the changes" : "Show the whole file";
      return (
        <div
          className={`@container/file flex overflow-hidden border bg-[var(--panel)] ${stuck ? "rounded-b-lg shadow-sm" : "rounded-t-lg border-b-0"}`}
        >
          <Button
            variant="ghost"
            className="h-auto min-w-0 flex-1 justify-start gap-2 rounded-none bg-[var(--panel)] px-2.5 py-[5px] text-left font-normal group"
            data-panel-open={row.open ? "" : undefined}
            aria-expanded={unfolds ? row.open : undefined}
            title={label}
            onClick={() => toggle(row.path, !row.open)}
          >
            <ChevronRightIcon
              className={cn("size-3.5 flex-none text-muted-foreground transition-transform group-data-[panel-open]:rotate-90", !unfolds && "invisible")}
            />
            <ChangedPath file={path}>{pathMarks && <MarkedText text={label} marks={pathMarks} />}</ChangedPath>
            {changed?.old_path && <span className="tag @max-[639px]/file:hidden">renamed</span>}
            {tag && <span className="tag">{tag}</span>}
            {!onlyRenamed && additions !== undefined && additions !== null && <DiffStat additions={additions} deletions={deletions} />}
          </Button>
          {status && <SourceStatusList status={status} className="my-auto mr-1.5" />}
          {fileActions && <span className="my-auto mr-1 flex flex-none items-center">{fileActions(row.path, changed)}</span>}
          {canShowWhole && (
            <Button
              variant="ghost"
              size="icon-xs"
              className="my-auto mr-1.5 flex-none text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground"
              aria-pressed={whole}
              title={wholeLabel}
              aria-label={wholeLabel}
              onClick={() => showWhole(row.path, !whole)}
            >
              {whole ? <FoldVerticalIcon /> : <UnfoldVerticalIcon />}
            </Button>
          )}
        </div>
      );
    }
    case "note":
      return (
        <div className="flex items-center gap-2 border-x border-t px-3 py-1 text-xs text-muted-foreground">
          <NoteText note={row.note} changed={changed} error={noteError(state, row.path)} />
          {row.note === "folded" && (
            <Button variant="outline" size="xs" onClick={() => toggle(row.path, true)}>
              Show the diff
            </Button>
          )}
        </div>
      );
    case "end":
      return <div className="mb-3 h-px rounded-b-lg border-x border-b" />;
    case "head":
    case "below": {
      const content = file && (row.kind === "head" ? review.addon.head?.(file) : review.addon.below?.(file, row.index));
      return (
        <div className="border-x border-y bg-background p-2 text-sm whitespace-normal">
          <div className="max-w-2xl">{content}</div>
        </div>
      );
    }
  }
}

function noteError(state: ChangesState, path: string): string | undefined {
  const diff = state.diffs.get(path);
  return diff?.state === "failed" ? diff.error : undefined;
}

function NoteText({ note, changed, error }: { note: FileNote; changed: ChangedFile | undefined; error?: string }) {
  switch (note) {
    case "folded": {
      const lines = changed ? (changed.additions ?? 0) + (changed.deletions ?? 0) : 0;
      return <span className="flex-1">{lines > 0 ? `${lines.toLocaleString()} changed lines, folded` : "Folded"}</span>;
    }
    case "reading":
      return <span className="flex-1">Reading the diff…</span>;
    case "binary":
      return <span className="flex-1">Binary file, not shown</span>;
    case "empty":
      return <span className="flex-1">No changes to the text (a mode or an empty file)</span>;
    case "truncated":
      return <span className="flex-1">The diff of this file is too large to show in full; it is cut short.</span>;
    case "failed":
      return <span className="flex-1 text-destructive">Cannot read the diff: {error}</span>;
  }
}
