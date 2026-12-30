// The threads of a review where they stand: in the list and as notes in the diff; going to one and
// from one to the next, and picking lines to ask about.

import { type KeyboardEvent, type ReactNode, type RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { ChangedFile, CodePlace, ReviewComment, Severity, Thread, ThreadId } from "../../api/protocol.gen";
import { askDraft, isTyped, moveAskDraft, talkKey, updateTalkDraft, useAskDraft } from "../../state/askDrafts";
import { type ChangesState, EMPTY, type ThreadChangesReader, shownDiffs } from "../../state/changes";
import { type LineRange, findPlace, placeOf, quotedAt } from "../../state/codePlace";
import type { DiffFile } from "../../state/diff";
import { shownFile } from "../../state/diffRows";
import { type Level, filterOf, passes } from "../../state/findingFilter";
import { type Standing, discussionStanding, noteStanding } from "../../state/questionPlaces";
import { fileNow, placeNow, questionsNow } from "../../state/renames";
import { type Destination, commentMark, destinationOf } from "../../state/reviewComments";
import { questionsOf } from "../../state/reviewQuestions";
import { toClose } from "../../state/reviewTalks";
import { type PlaceFilter, type ReviewThread, isLeft, isShown, levelsOf, opensByItself, ownThread, reviewThreads } from "../../state/reviewThreads";
import { showTab } from "../../state/threadTabs";
import { placeInWhole, standingInView } from "../../state/sinceReview";
import { store, useApp } from "../../state/store";
import { type Gone, type ThreadStop, goneTo, nextLeft, threadStops } from "../../state/threadNav";
import { readsSame } from "../../util/same";
import type { DiffAddon } from "../../ui/kit";
import type { DiffHandle } from "../changes/ChangesDiff";
import type { DiffNotes } from "../changes/review";
import type { LineSelect } from "../changes/useLineSelect";
import { AskField, closeAskField, focusAskField, isSwitchKey, switchAskField } from "./AskField";
import { authorKey } from "./AuthorField";
import { ThreadCard } from "./ThreadCard";
import { useCommentsBlocked, useDiscussions, useService } from "./useDiscussions";

const NO_FILES: readonly ChangedFile[] = [];

const FLASH_MS = 1600;
/** A second press as quick as this was meant for the thread that is closed by then. */
const TWICE_MS = 500;
/** Lines kept in view over a thread gone to, when it is about more of them. */
const LINES_OVER = 8;

/** The two things to look at in a review. */
export type ReviewPane = "review" | "diff";

export type PlacedThread = { thread: ReviewThread; standing: Standing; path: string | null };

/** What of the list the user picked. */
export type ListView = { tab: "open" | "closed"; filter: PlaceFilter };

const START: ListView = { tab: "open", filter: "all" };

/** Coming back to a review finds its list as it was left. */
const views = new Map<ThreadId, ListView>();

export type Threads = {
  /** In the order of the code; those about none of it come first. */
  list: readonly PlacedThread[];
  isShown: (thread: ReviewThread) => boolean;
  /** The severities there are. */
  levels: readonly Level[];
  /** Its card in the list. */
  card: (placed: PlacedThread) => ReactNode;
  view: ListView;
  setView: (view: ListView) => void;
  /** The field with a question or a comment that has no lines in the diff to stand under. */
  asking: ReactNode;
  notes: DiffNotes;
  select: LineSelect;
  go: (id: string) => void;
  /** Where a comment goes in the change as it is now. */
  destination: (comment: ReviewComment) => Destination;
  steps: {
    levels: readonly Level[];
    /** The open threads shown in the diff, in its order. */
    stops: readonly ThreadStop[];
    isSettled: (id: string) => boolean;
    /** How many that wait for the user's word are in the list alone. */
    elsewhere: number;
    /** The one gone to last. */
    gone: Gone | null;
    isOpen: (id: string) => boolean;
    /** `focus`: the card takes the keys once it is there. */
    go: (stop: ThreadStop, focus: boolean) => void;
  };
};

/** Without the files of the change there is only the list. */
type Code = {
  /** The whole change, which everything said of it is about. */
  reader: ThreadChangesReader;
  state: ChangesState;
  diff: RefObject<DiffHandle | null>;
  /** The diff shows only this part of it. */
  since: { reader: ThreadChangesReader; state: ChangesState } | null;
  /** Has the diff show the whole change, and does the rest once it is there. */
  showWhole: (then: () => void) => void;
};

export function useThreads(props: { thread: Thread; code?: Code; pane: ReviewPane; show: (pane: ReviewPane) => void }): Threads {
  const { thread, code, pane, show } = props;
  const { state, reader, diff, since = null } = code ?? { state: EMPTY };
  const files = state.changes?.files ?? NO_FILES;
  const { service } = useService(thread);
  const kept = useDiscussions(thread);
  const blocked = useCommentsBlocked(thread);
  const threads = useApp((app) => app.threads);
  const questions = useMemo(() => questionsNow(files, questionsOf(threads, thread.id)), [threads, thread.id, files]);
  const draft = useAskDraft(thread.id);
  // What the user folded or unfolded; the rest is as it comes.
  const [folds, setFolds] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [memory] = useState(() => new Map<string, unknown>());
  const [view, setShownView] = useState(() => views.get(thread.id) ?? START);
  const setView = useCallback(
    (next: ListView) => {
      views.set(thread.id, next);
      setShownView(next);
    },
    [thread.id],
  );
  const [flashed, setFlashed] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const flash = useCallback((id: string) => {
    clearTimeout(timer.current);
    setFlashed(id);
    timer.current = setTimeout(() => setFlashed(null), FLASH_MS);
  }, []);

  const { prereview } = thread;
  // One gone to is shown even while its level is hidden.
  const [peeked, setPeeked] = useState<string | null>(null);
  const filter = filterOf(prereview);
  const { hidden, off } = filter;
  const filtered = `${hidden} ${off.join(" ")}`;
  useEffect(() => setPeeked(null), [filtered]);
  const [gone, setGone] = useState<Gone | null>(null);
  // Unfolded by going to it, and not touched since.
  const passing = useRef<string | null>(null);
  const focusing = useRef<string | null>(null);

  // They are put together anew with every word from the daemon: one that reads as before stays
  // the same, and its card is not drawn again.
  const latest = useRef(new Map<string, ReviewThread>());
  const all = useMemo(() => {
    const before = latest.current;
    const now = reviewThreads({ review: thread, questions, kept, peeked }).map((one) => {
      const last = before.get(one.id);
      return last && readsSame(last, one) ? last : one;
    });
    latest.current = new Map(now.map((one) => [one.id, one]));
    return now;
  }, [thread, questions, kept, peeked]);
  const byId = useMemo(() => new Map(all.map((one) => [one.id, one])), [all]);
  const isHere = useCallback((one: ReviewThread) => isShown(one, { hidden, off }, peeked), [hidden, off, peeked]);

  // Threads come anew with every word an agent says, and their places do not: each is looked for
  // again only once its file reads otherwise.
  const known = useRef(new Map<string, Placing>());
  const shownHead = thread.review?.head;
  const placed = useMemo(() => {
    const before = known.current;
    known.current = new Map();
    const shown = shownDiffs(state);
    return all.map((one): PlacedThread & { place: Placing["place"] } => {
      const { discussion, finding, asked } = one;
      const own = finding || asked || one.own || one.questions.some(({ question }) => question?.discussion == null);
      const place = placeNow(files, own ? one.place : discussion?.code) ?? discussion?.discussion.place ?? null;
      const now = place && fileNow(files, place);
      const path = now?.path ?? place?.path ?? null;
      const what = JSON.stringify([own ? one.place : discussion?.code, discussion?.discussion.place, discussion && kept.head]);
      const seen = path === null ? [] : [state.changes, shown.get(path), state.wholes.get(path)];
      const last = before.get(one.id);
      const same = last?.what === what && last.seen.length === seen.length && last.seen.every((value, index) => value === seen[index]);
      const standing = same
        ? last.standing
        : discussion && !(own && one.place)
          ? discussionStanding(state, discussion, { shown: shownHead, latest: kept.head })
          : noteStanding(state, one.place && placeNow(files, one.place), finding ?? asked);
      known.current.set(one.id, { what, seen, standing, place });
      return { thread: one, standing, path, place };
    });
  }, [all, files, state, kept.head, shownHead]);

  const paths = useMemo(() => files.map(({ path }) => path), [files]);
  const fileOf = useCallback((path: string) => shownFile(shownDiffs(state).get(path)), [state]);
  const shown = since?.state ?? state;
  const shownFileOf = useCallback((path: string) => shownFile(shownDiffs(shown).get(path)), [shown]);
  const { list, order: wholeOrder } = useMemo(() => {
    const byId = new Map(placed.map((one) => [one.thread.id, one]));
    const order = threadStops(paths, placed.map(({ thread, place, standing }) => ({ id: thread.id, place: place && placeLines(place), standing })), fileOf);
    return { order, list: order.map(({ id }) => byId.get(id)!) };
  }, [placed, paths, fileOf]);
  const reported = prereview?.report;
  /** The commit the numbers of its lines are of, as far as it is known. */
  const headOf = useCallback(
    ({ finding, asked, gone, own, questions, discussion }: ReviewThread): string | undefined => {
      const id = finding?.id ?? asked?.id;
      if (id !== undefined) return !gone && reported?.findings?.some((one) => one.id === id) ? reported.head : undefined;
      if (own?.subject.kind === "own") return own.subject.head;
      return questions.find(({ question }) => question?.place)?.question?.head ?? discussion?.discussion.place?.head ?? undefined;
    },
    [reported],
  );
  /** Those there are in the diff as it is shown, where they stand in that. */
  const there = useMemo(() => {
    if (!since) return list.filter(({ standing }) => standing.at !== "lead");
    return list.flatMap((one): PlacedThread[] => {
      const { thread, path, standing: whole } = one;
      const { scope } = since.state;
      const head = headOf(thread);
      const numbers = head === undefined ? null : head === shownHead ? "now" : scope.kind === "since" && head === scope.revision ? "then" : null;
      const standing = standingInView(since.state, path, placeNow(files, thread.place), whole, numbers);
      return standing ? [{ ...one, standing }] : [];
    });
  }, [since, list, files, headOf, shownHead]);
  const order = useMemo(() => {
    if (!since) return wholeOrder;
    const paths = since.state.changes?.files.map(({ path }) => path) ?? [];
    return threadStops(paths, there.map(({ thread, path, standing }) => ({ id: thread.id, place: thread.place ?? (path === null ? null : { path }), standing })), shownFileOf);
  }, [since, there, wholeOrder, shownFileOf]);
  const inDiff = useMemo(() => there.filter(({ thread }) => isHere(thread)), [there, isHere]);
  const stops = useMemo(() => {
    const open = new Set(inDiff.filter(({ thread }) => thread.status === "open").map(({ thread }) => thread.id));
    return order.filter(({ id }) => open.has(id));
  }, [order, inDiff]);
  const isSettled = useCallback((id: string) => !isLeft(byId.get(id)!), [byId]);
  const elsewhere = useMemo(() => {
    const there = new Set(stops.map(({ id }) => id));
    return all.filter((one) => isLeft(one) && isHere(one) && !there.has(one.id)).length;
  }, [all, stops, isHere]);

  const asking = draft !== null;
  const draftPlace = useMemo(() => placeNow(files, draft?.place), [files, draft?.place]);
  const draftStanding = useMemo(() => (asking ? noteStanding(state, draftPlace) : null), [asking, state, draftPlace]);
  const draftPath = draftPlace?.path ?? null;
  // Lines picked in the part that is shown may read as others do in it, or be nowhere in the whole.
  const [picked, setPicked] = useState<{ place: CodePlace; seen: CodePlace } | null>(null);
  const draftShown = useMemo((): Standing | null => {
    if (!draftStanding || draftPath === null) return null;
    if (!since) return draftStanding.at === "lead" ? null : draftStanding;
    const file = picked && picked.place === draft?.place ? shownFileOf(draftPath) : undefined;
    const range = file && findPlace(file, picked!.seen);
    if (range) return { at: "lines", range, lines: quotedAt(file, range) };
    return standingInView(since.state, draftPath, draftPlace ?? null, draftStanding, "now");
  }, [draftStanding, draftPath, draftPlace, draft?.place, since, picked, shownFileOf]);

  useEffect(() => {
    const folded = [...list.filter(({ thread, path }) => isHere(thread) && (!since || shownFileOf(path ?? ""))), ...(draftStanding ? [{ standing: draftStanding, path: draftPath }] : [])];
    for (const { standing, path } of folded) {
      if (standing.at !== "folded" || path === null) continue;
      if (standing.hidden) reader?.reveal(path, standing.hidden);
      else reader?.wantWhole(path);
    }
  }, [list, isHere, since, shownFileOf, draftStanding, draftPath, reader]);

  // Lines picked in a part of the change are looked up in the whole of it, and threads the other
  // way round.
  useEffect(() => {
    if (!since) return;
    const parts = since.state.changes?.files.map(({ path }) => path) ?? [];
    reader?.want(parts);
    const said = new Set(list.map(({ path }) => path));
    since.reader.want(parts.filter((path) => said.has(path)));
  }, [since, list, reader, state]);

  // The list says where they are now, and where a comment goes, whether the diff got to those
  // files or not.
  const moved = (prereview?.report != null && prereview.report.head !== shownHead) || (prereview?.added?.length ?? 0) > 0;
  useEffect(() => {
    const wanted = ({ thread, standing }: PlacedThread) =>
      standing.at === "unread" && (thread.drafts.length > 0 || (moved && thread.finding !== undefined && thread.status === "open"));
    const unread = list.filter(wanted).flatMap(({ path }) => path ?? []);
    if (unread.length > 0) reader?.want([...new Set(unread)]);
  }, [moved, list, reader]);

  const open = useCallback((id: string, on: boolean) => setFolds((before) => new Map(before).set(id, on)), []);
  const isOpen = useCallback(
    (id: string) => {
      const one = byId.get(id);
      return folds.get(id) ?? (one !== undefined && opensByItself(one));
    },
    [folds, byId],
  );
  /** Of a long card only the head is in sight, stuck; folded, the card would be above the view. */
  const fold = (id: string, on: boolean) => {
    touched(id);
    open(id, on);
    if (!on) bringIntoView(pane, cardSelector(id));
  };
  const touched = (id: string) => {
    if (passing.current === id) passing.current = null;
  };

  const comment = (one: ReviewThread) => {
    const { id } = one;
    if (markOf(one).blocked) return;
    touched(id);
    open(id, true);
    showTab(thread.id, id, "host");
    updateTalkDraft(authorKey(thread.id, id), { focus: true });
  };
  const discard = (one: ReviewThread, draft: string) => {
    const { id } = one;
    touched(id);
    // One on a finding that is no more would take its card with it.
    if (one.gone) setPeeked(id);
    open(id, isOpen(id));
    void store().putCommentAside(thread.id, draft);
  };
  const markOf = (one: ReviewThread) => commentMark(one, service, one.status === "closed" ? "Open the thread again to write there" : blocked);

  const closeQuestions = (questions: readonly Thread[], done: boolean) => {
    for (const { id } of toClose(questions, done)) void store().setQuestionDone(id, done);
  };
  // Closing leads to the next thread, or brings it up under the pointer.
  const closing = useRef({ asked: new Set<string>(), until: 0 });
  const close = async (one: PlacedThread, closed: boolean) => {
    const { id, discussion, finding, asked, questions } = one.thread;
    const { current: guard } = closing;
    if (guard.asked.has(id) || Date.now() < guard.until) return;
    guard.until = Date.now() + TWICE_MS;
    touched(id);
    if (discussion?.discussion.resolution) {
      guard.asked.add(id);
      const done = await store().resolveDiscussion(thread.id, discussion.discussion.id, closed);
      guard.asked.delete(id);
      if (!done) return;
      guard.until = Date.now() + TWICE_MS;
    } else {
      closeQuestions(questions, closed);
      const about = finding?.id ?? asked?.id;
      if (about !== undefined) void store().setFindingDismissed(thread.id, about, closed);
    }
    open(id, !closed);
    if (closed && pane === "diff") goOn(one);
  };
  const rate = ({ id, about }: ReviewThread, severity: Severity | null) => {
    touched(id);
    // It is not to go from under the hand by that.
    if (severity && !passes(filter, severity)) setPeeked(id);
    void store().setSeverity(thread.id, about, severity);
  };
  /** On to the next thread that is left, from the card that was closed. */
  const goOn = ({ thread: { id } }: PlacedThread) => {
    const from = order.find((stop) => stop.id === id);
    const next = from && nextLeft(stops, from, isSettled);
    if (next) stepTo(next, true);
    else bringIntoView(pane, cardSelector(id));
  };

  /** `of`: the thread it would be a draft of, once it is one. */
  const destination = (comment: ReviewComment, of?: ReviewThread): Destination => {
    const one = placed.find(({ thread }) => (of ? thread.id === of.id : thread.drafts.some(({ id }) => id === comment.id)));
    const { subject } = comment;
    const label = thread.review?.label ?? "the change";
    const kept = subject.kind === "finding" ? subject.finding.place : subject.place;
    const place = one ? placeNow(files, one.thread.place) : kept;
    const finding = one?.thread.finding ?? one?.thread.asked;
    const head = one ? headOf(one.thread) : subject.kind === "own" ? subject.head : undefined;
    return destinationOf({
      label,
      state,
      place,
      outside: finding?.outside === true,
      standing: one?.standing ?? noteStanding(state, place),
      fresh: head !== undefined && head === shownHead,
      // One a check has added is of the commit that was checked, which is as a rule the one shown.
      commit: head ?? shownHead,
      comment,
    });
  };
  /** Of what is typed in the thread, or is about to be. */
  const destinationIn = (one: ReviewThread, comment?: ReviewComment): Destination => destination(comment ?? unbegun(one), one);

  const levels = useMemo(() => levelsOf(all), [all]);
  const cardIn = (where: ReviewPane, one: PlacedThread): ReactNode => {
    const { thread: item, standing } = one;
    const { id } = item;
    return (
      <ThreadCard
        key={id}
        review={thread}
        thread={item}
        standing={standing}
        service={service}
        opened={isOpen(id)}
        open={(on) => acts.current.fold(id, on)}
        mark={markOf(item)}
        blocked={blocked}
        comment={() => acts.current.comment(item)}
        discard={(draft) => acts.current.discard(item, draft)}
        rate={(severity) => acts.current.rate(item, severity)}
        to={(comment) => acts.current.destinationIn(item, comment)}
        close={(closed) => void acts.current.close(one, closed)}
        inList={where === "review"}
        show={code && standing.at !== "lead" ? () => acts.current.go(id, "diff") : undefined}
        goneTo={pane === where ? flashed : null}
        focusing={focusing}
        touched={() => acts.current.touched(id)}
        memory={memory}
      />
    );
  };
  const asked = (question: ThreadId) => {
    // Its level may be hidden, and what comes of it is awaited.
    setPeeked(question);
    open(question, true);
  };
  /** The card takes the place of the field, and the keys with it. */
  const begun = (comment: string) => {
    const card = ownThread(comment);
    open(card, true);
    focusing.current = card;
    if (pane === "review") setView(START);
    flash(card);
    bringIntoView(pane, cardSelector(card));
  };
  /** Of what is typed and is no comment yet. */
  const draftTo = (): Destination => {
    const subject = { kind: "own", place: draftPlace, head: shownHead ?? "" } as const;
    const comment: ReviewComment = { id: "", subject, wanted: true, text: draft?.text, state: { kind: "draft" } };
    const label = thread.review?.label ?? "the change";
    return destinationOf({ label, state, place: draftPlace, outside: false, standing: draftStanding ?? { at: "lead", outdated: false }, fresh: true, commit: shownHead, comment });
  };
  const field = draft && (
    <AskField key="ask" thread={thread} draft={draft} blocked={blocked} asked={asked} to={draftTo()} begun={begun} />
  );

  const pick = useCallback(
    (file: DiffFile, range: LineRange, focus: boolean, text?: string) => {
      const seen = placeOf(file, range, text);
      const place = since ? placeInWhole(file, range, fileOf(file.path), text) : seen;
      if (!seen || !place) return;
      setPicked({ place, seen });
      moveAskDraft(thread.id, place, focus);
    },
    [thread.id, since, fileOf],
  );
  const byButton = useCallback((file: DiffFile, index: number) => pick(file, { from: index, to: index }, true), [pick]);

  /** What stands in each file: above its lines, and under which of them. */
  const standing = useMemo(() => {
    const heads = new Map<string, PlacedThread[]>();
    const lines = new Map<string, Map<number, PlacedThread[]>>();
    const marked = new Map<string, Set<number>>();
    for (const one of inDiff) {
      const { standing, path, thread } = one;
      if (path === null) continue;
      if (standing.at === "head" || standing.at === "folded") heads.set(path, [...(heads.get(path) ?? []), one]);
      if (standing.at !== "lines") continue;
      const { from, to } = standing.range;
      const here = lines.get(path) ?? new Map<number, PlacedThread[]>();
      lines.set(path, here.set(to, [...(here.get(to) ?? []), one]));
      if (isOpen(thread.id)) mark(marked, path, from, to);
    }
    const below = new Map([...lines].map(([path, here]) => [path, new Set(here.keys())]));
    const above = new Set(heads.keys());
    if (draftPath !== null && draftShown?.at === "lines") {
      const { from, to } = draftShown.range;
      below.set(draftPath, new Set(below.get(draftPath)).add(to));
      mark(marked, draftPath, from, to);
    } else if (draftPath !== null && (draftShown?.at === "head" || draftShown?.at === "folded")) above.add(draftPath);
    return { heads, lines, above, below, marked };
  }, [inDiff, isOpen, draftShown, draftPath]);

  const locate = useCallback(
    (path: string, id: string) => {
      const standing = inDiff.find((one) => one.path === path && holds(one.thread, id))?.standing;
      switch (standing?.at) {
        case "lines":
          return Math.max(standing.range.from, standing.range.to - LINES_OVER);
        case "head":
          return "head" as const;
        case "folded":
        case "unread":
          return "settling" as const;
        default:
          return null;
      }
    },
    [inDiff],
  );

  const drawn = (here: readonly PlacedThread[] | undefined, asks: boolean): ReactNode =>
    !here && !asks ? null : (
      <div className="flex max-w-5xl flex-col gap-2">
        {here?.map((one) => cardIn("diff", one))}
        {asks && field}
      </div>
    );
  const addon: DiffAddon = {
    pick: byButton,
    canPick: (file, index) => {
      const kind = file.lines[index]?.kind;
      return kind === "add" || kind === "del" || kind === "context";
    },
    head: ({ path }) => drawn(standing.heads.get(path), path === draftPath && (draftShown?.at === "head" || draftShown?.at === "folded")),
    below: ({ path }, index) => drawn(standing.lines.get(path)?.get(index), path === draftPath && draftShown?.at === "lines" && draftShown.range.to === index),
  };

  const select: LineSelect = {
    label: "Ask or comment on this line",
    onSelect: ({ path, from, to, by, text }) => {
      const file = shownFileOf(path);
      if (file) pick(file, { from, to }, by === "numbers", text);
    },
    onClear: () => {
      const now = askDraft(thread.id);
      if (now?.place && !now.text.trim() && !now.sending && !now.error) closeAskField(thread.id);
    },
    onKey: (event: KeyboardEvent<HTMLElement>) => {
      if (event.target !== event.currentTarget || !askDraft(thread.id)) return false;
      if (isSwitchKey(event)) {
        event.preventDefault();
        event.stopPropagation();
        switchAskField(thread.id, blocked);
        return true;
      }
      if (event.ctrlKey || event.metaKey || event.altKey || event.defaultPrevented) return false;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        closeAskField(thread.id);
        return true;
      }
      // Typing goes on in the field, which selecting text leaves without the focus.
      const types = event.key.length === 1 && event.key !== " ";
      if (!types && event.key !== "Enter") return false;
      if (!focusAskField()) return false;
      event.stopPropagation();
      if (!types) event.preventDefault();
      return true;
    },
  };

  /** To its lines, or to the list when the diff has no place for it or `where` says so. */
  const go = (id: string, where: ReviewPane = "diff", unfolded = true) => {
    const one = list.find(({ thread }) => holds(thread, id));
    if (!one) return;
    const card = one.thread.id;
    if (unfolded) open(card, true);
    if (id !== card || one.thread.about.question === id) showTab(thread.id, card, "agent");
    if (!isHere(one.thread)) setPeeked(card);
    focusing.current = card;
    const stop = order.find((stop) => stop.id === card);
    if (stop) setGone(goneTo(stop));
    const { path } = one;
    if (where === "diff" && path !== null) {
      const bring = () => diff?.current?.show(path, card);
      if (there.some(({ thread }) => thread === one.thread)) {
        show("diff");
        return bring();
      }
      if (since && one.standing.at !== "lead") {
        show("diff");
        return code?.showWhole(bring);
      }
    }
    setView({ tab: one.thread.status === "closed" ? "closed" : "open", filter: "all" });
    show("review");
    flash(card);
    bringIntoView("review", cardSelector(card));
  };

  // A card is not drawn anew for them, so it calls those there are by then.
  const acts = useRef({ destinationIn, discard, fold, comment, rate, close, touched, go });
  useLayoutEffect(() => {
    acts.current = { destinationIn, discard, fold, comment, rate, close, touched, go };
  });

  const stepTo = (stop: ThreadStop, focus: boolean) => {
    const { id } = stop;
    const before = passing.current;
    const opened = isOpen(id);
    const talk = before === null ? undefined : byId.get(before)?.questions;
    if (before !== null && before !== id && !talk?.length && !isTyped(talkKey(thread.id, before)) && !isTyped(authorKey(thread.id, before))) open(before, false);
    // What waits for the author is passed as it is, to be taken up again or gone by.
    const unfolds = !opened && !isSettled(id);
    if (before !== id) passing.current = unfolds ? id : null;
    go(id, "diff", unfolds);
    if (!focus) focusing.current = null;
  };

  return {
    list,
    isShown: isHere,
    levels,
    card: (one) => cardIn("review", one),
    view,
    setView,
    asking: draftStanding?.at === "lead" && !draftShown ? field : null,
    notes: { addon, heads: standing.above, below: standing.below, marked: standing.marked, locate, flash },
    select,
    go,
    destination,
    steps: { levels, stops, isSettled, elsewhere, gone, isOpen, go: stepTo },
  };
}

/** Where a thread was found, and what it was looked for in. */
type Placing = { what: string; seen: readonly unknown[]; standing: Standing; place: CodeLike | null };
type CodeLike = NonNullable<ReviewThread["place"]> | NonNullable<NonNullable<ReviewThread["discussion"]>["discussion"]["place"]>;

/** The numbers its lines have, by which it is ordered until they are found in the diff. */
function placeLines(place: CodeLike) {
  if (!place.lines) return { path: place.path };
  return { path: place.path, lines: place.lines.map(({ old, new: now }) => ({ old, new: now, text: "" })) };
}

function mark(marked: Map<string, Set<number>>, path: string, from: number, to: number) {
  const lines = marked.get(path) ?? new Set<number>();
  for (let index = from; index <= to; index++) lines.add(index);
  marked.set(path, lines);
}

const cardSelector = (card: string): string => `[data-comment-id="${CSS.escape(card)}"]`;

/** Once it is measured anew. A card may stand in the list and in the diff, one of them out of sight. */
function bringIntoView(pane: ReviewPane, selector: string): void {
  const root = pane === "review" ? "[data-review-page]" : "[data-changes-view]";
  requestAnimationFrame(() => requestAnimationFrame(() => document.querySelector(`${root} ${selector}`)?.scrollIntoView({ block: "nearest" })));
}

/** As the first comment in the thread would be, to tell where it goes. */
function unbegun({ about, finding, own, place, questions }: ReviewThread): ReviewComment {
  const subject: ReviewComment["subject"] = about.discussion
    ? { kind: "discussion", discussion: about.discussion }
    : own
      ? own.subject
      : finding
        ? { kind: "finding", finding }
        : { kind: "question", thread: about.question ?? questions[0]?.id ?? "", place };
  return { id: "", subject, wanted: true, state: { kind: "draft" } };
}

/** The thread is of that id, or has the question of that id in it. */
const holds = (thread: ReviewThread, id: string): boolean => thread.id === id || thread.questions.some((question) => question.id === id);
