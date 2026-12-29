// What is said about a change under review: the findings of the pre-review and the user's questions,
// as notes in its diff, and picking lines to ask about.

import { type KeyboardEvent, type ReactNode, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { ChangedFile, CodePlace, Finding, ReviewComment, ReviewCommentAbout, Thread, ThreadId } from "../../api/protocol.gen";
import { askDraft, isTyped, moveAskDraft, setAskDraft, talkKey, updateTalkDraft, useAskDraft } from "../../state/askDrafts";
import type { ChangesState, ThreadChangesReader } from "../../state/changes";
import { shownDiffs } from "../../state/changes";
import { type LineRange, placeOf } from "../../state/codePlace";
import type { DiffFile } from "../../state/diff";
import { shownFile } from "../../state/diffRows";
import { filterOf } from "../../state/findingFilter";
import { type FindingStop, type Gone, findingStops, goneTo, nextLeft, spotOf } from "../../state/findingNav";
import { type Fold, type Noted, type Talks, arrangeNotes, foldOf, hasNews, isShown, opensByItself, pressingQuestion, talkState, talksOf, toClose } from "../../state/findingTalks";
import { isDismissed, isElsewhere, leftFindings } from "../../state/prereview";
import { type Standing, noteStanding } from "../../state/questionPlaces";
import { placeNow, questionsNow } from "../../state/renames";
import { type Destination, commentIn, commentMark, destinationOf, isCommented, isDecided, isOnMind, needsUser } from "../../state/reviewComments";
import { questionsOf } from "../../state/reviewQuestions";
import { store, useApp } from "../../state/store";
import type { DiffAddon } from "../../ui/kit";
import type { DiffHandle } from "../changes/ChangesDiff";
import type { DiffNotes } from "../changes/review";
import type { LineSelect } from "../changes/useLineSelect";
import { AskField, focusAskField } from "./AskField";
import { type CardComment, CommentDraft, draftSelector } from "./CommentDraft";
import { FindingCard } from "./findings";
import { QuestionCard } from "./QuestionCard";
import { FindingTalk } from "./talk";

const NO_FILES: readonly ChangedFile[] = [];

const FLASH_MS = 1600;
/** Lines kept in view over a question gone to, when it is about more of them. */
const LINES_OVER = 8;

const pathOf = (note: Note): string => note.place?.path ?? "";

type Note = Noted & { standing: Standing; place: CodePlace | null | undefined };

/** The two things to look at in a review. */
export type ReviewPane = "prereview" | "diff";

export type Notes = {
  notes: DiffNotes;
  select: LineSelect;
  /** What is said about the whole change, or about files no longer in it. */
  lead: ReactNode;
  questions: readonly Thread[];
  standings: ReadonlyMap<ThreadId, Standing>;
  go: (question: Thread) => void;
  links: FindingLinks;
  /** Where a comment goes in the change as it is now. */
  destination: (comment: ReviewComment) => Destination;
  steps: {
    /** The findings shown in the diff, in its order. */
    stops: readonly FindingStop[];
    /** Skipped or commented on. */
    isSettled: (id: string) => boolean;
    /** How many are shown on the Pre-review screen alone. */
    elsewhere: number;
    /** The one gone to last. */
    gone: Gone | null;
    isOpen: (id: string) => boolean;
    /** `focus`: the card takes the keys once it is there. */
    go: (stop: FindingStop, focus: boolean) => void;
  };
};

/** What the Pre-review screen does with a finding. */
export type FindingLinks = {
  /** Shows the finding under its lines in the diff. */
  goToFinding: (finding: Finding) => void;
  skip: (finding: Finding, skipped: boolean) => void;
  /** The comment on the finding to its author. */
  commentOn: (finding: Finding) => CardComment;
  /** Where the finding is in the change as it is now. */
  standingIn: (finding: Finding) => Standing;
  /** What the user asked about each. */
  talks: Talks;
  /** To the conversation about the finding, wherever it stands. */
  goToTalk: (finding: Finding) => void;
  /** The conversation itself, of a finding the diff has no place for. */
  talkIn: (finding: Finding) => ReactNode;
  /** The finding or question gone to a moment ago. */
  goneTo: string | null;
};

export function useNotes(props: {
  thread: Thread;
  reader: ThreadChangesReader;
  state: ChangesState;
  diff: RefObject<DiffHandle | null>;
  show: (pane: ReviewPane) => void;
}): Notes {
  const { thread, reader, state, diff, show } = props;
  const files = state.changes?.files ?? NO_FILES;
  const threads = useApp((app) => app.threads);
  const questions = useMemo(() => questionsNow(files, questionsOf(threads, thread.id)), [threads, thread.id, files]);
  const draft = useAskDraft(thread.id);
  // What the user folded or unfolded; the rest is as it comes.
  const [folds, setFolds] = useState<ReadonlyMap<string, Fold>>(new Map());
  const [memory] = useState(() => new Map<string, unknown>());
  const [flashed, setFlashed] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const flash = useCallback((id: string) => {
    clearTimeout(timer.current);
    setFlashed(id);
    timer.current = setTimeout(() => setFlashed(null), FLASH_MS);
  }, []);

  const { prereview, review_comments: comments } = thread;
  // One gone to is shown even while its level is hidden.
  const [peeked, setPeeked] = useState<string | null>(null);
  const { hidden, off } = filterOf(prereview);
  const filter = `${hidden} ${off.join(" ")}`;
  useEffect(() => setPeeked(null), [filter]);
  const [gone, setGone] = useState<Gone | null>(null);
  // Unfolded by going to it, and not touched since.
  const passing = useRef<string | null>(null);
  const focusing = useRef<string | null>(null);
  const talks = useMemo(() => talksOf(questions), [questions]);
  const reported = useMemo(() => new Map(prereview?.report?.findings?.map((finding) => [finding.id, finding])), [prereview]);

  // A place never changes for a question, or for a finding of one result; their threads do with
  // every word an agent says.
  const known = useRef<{ state: ChangesState; standings: Map<string, Standing> }>({ state, standings: new Map() });
  const found = prereview?.report?.at;
  const asking = draft !== null;
  const draftPlace = useMemo(() => placeNow(files, draft?.place), [files, draft?.place]);
  const { notes, standings } = useMemo(() => {
    if (known.current.state !== state) known.current = { state, standings: new Map() };
    const once = (key: string, find: () => Standing) => {
      const standing = known.current.standings.get(key) ?? find();
      known.current.standings.set(key, standing);
      return standing;
    };
    const ofFinding = (finding: Finding, gone = false) => once(`${finding.id} ${gone ? "gone" : found}`, () => noteStanding(state, finding.place, finding));
    const ofQuestion = ({ id, question }: Thread) => {
      const about = question?.finding && reported.get(question.finding.id);
      return about ? ofFinding(about) : once(id, () => noteStanding(state, question?.place, question?.finding));
    };
    const notes = arrangeNotes({ review: { prereview, review_comments: comments }, questions, peeked, asking }).map((noted): Note => {
      switch (noted.kind) {
        case "finding":
          return { ...noted, place: noted.finding.place, standing: ofFinding(noted.finding, noted.gone) };
        case "question": {
          const first = noted.questions[0]!;
          return { ...noted, place: first.question?.place, standing: ofQuestion(first) };
        }
        case "draft":
          return { ...noted, place: draftPlace, standing: noteStanding(state, draftPlace) };
      }
    });
    return { notes, standings: new Map(questions.map((question) => [question.id, ofQuestion(question)] as const)) };
  }, [prereview, comments, reported, questions, peeked, state, found, asking, draftPlace]);

  useEffect(() => {
    for (const note of notes) {
      if (note.standing.at !== "folded") continue;
      if (note.standing.hidden) reader.reveal(pathOf(note), note.standing.hidden);
      else reader.wantWhole(pathOf(note));
    }
  }, [notes, reader]);

  // The Pre-review screen says where they are now, and where a comment goes, whether the diff got
  // to those files or not.
  const moved = prereview?.report != null && prereview.report.head !== thread.review?.head;
  useEffect(() => {
    const wanted = (note: Note) =>
      note.standing.at === "unread" && note.kind !== "draft" && (moved ? note.kind === "finding" : isOnMind(commentOf({ review_comments: comments }, note)));
    const unread = notes.filter(wanted);
    if (unread.length > 0) reader.want([...new Set(unread.map(pathOf))]);
  }, [moved, notes, comments, reader]);

  const paths = useMemo(() => files.map(({ path }) => path), [files]);
  const fileOf = useCallback((path: string) => shownFile(shownDiffs(state).get(path)), [state]);
  const stops = useMemo(() => {
    return findingStops(paths, notes.flatMap((note) => (note.kind === "finding" && !note.gone ? [note] : [])), fileOf);
  }, [notes, paths, fileOf]);
  const isSkipped = useCallback((id: string) => isDismissed(prereview, id), [prereview]);
  const isSettled = useCallback((id: string) => isSkipped(id) || isCommented({ review_comments: comments }, id), [isSkipped, comments]);

  const elsewhere = useMemo(
    () => leftFindings(thread).filter((finding) => isElsewhere(finding) && isShown(thread, finding, talks, null)).length,
    [thread, talks],
  );

  /** Of the card with that id. */
  const questionsIn = (id: string): readonly Thread[] => {
    const note = notes.find((note) => note.id === id);
    return note && note.kind !== "draft" ? note.questions : (talks.get(id) ?? []);
  };
  const open = (id: string, on: boolean) => setFolds((before) => new Map(before).set(id, foldOf(questionsIn(id), on)));
  const isOpen = useCallback(
    (id: string, about: readonly Thread[]) => {
      const kept = folds.get(id)?.opened;
      if (kept !== undefined) return kept;
      const comment = commentIn({ review_comments: comments }, about[0]?.question?.finding?.id ?? id, about);
      return isDecided(comment) ? needsUser(comment) : !isSkipped(id) && opensByItself(talkState(about));
    },
    [folds, isSkipped, comments],
  );
  /** Of a long card only the head is in sight, stuck; folded, the card would be above the view. */
  const fold = (id: string, on: boolean) => {
    open(id, on);
    if (!on) bringIntoView(cardSelector(id));
  };

  const touched = (id: string) => {
    if (passing.current === id) passing.current = null;
  };
  const askAbout = (finding: Finding) => {
    touched(finding.id);
    focusing.current = null;
    open(finding.id, true);
    updateTalkDraft(talkKey(thread.id, finding.id), { focus: true });
  };
  const close = (questions: readonly Thread[], done: boolean) => {
    for (const { id } of toClose(questions, done)) void store().setQuestionDone(id, done);
  };
  /** What was asked about a finding is closed, and opened again, with it. */
  const skip = (finding: Finding, skipped: boolean) => {
    touched(finding.id);
    open(finding.id, !skipped);
    close(talks.get(finding.id) ?? [], skipped);
    void store().setFindingDismissed(thread.id, finding.id, skipped);
  };
  const cardComment = (id: string, about: ReviewCommentAbout, card: Pick<Note, "place" | "standing"> & { questions: readonly Thread[]; finding?: Finding; head?: string }): CardComment => {
    const { questions: talk, finding, place, standing } = card;
    const comment = commentIn(thread, finding?.id ?? talk[0]?.question?.finding?.id, talk);
    const label = thread.review?.label ?? "the change";
    const fresh = card.head === thread.review?.head;
    return {
      comment,
      to: comment ? destinationOf({ label, state, place, outside: isOutside(finding, talk), standing, fresh, comment }) : { target: null },
      press: () => {
        const { chosen, blocked } = commentMark(comment, talkState(talk));
        if (blocked) return;
        touched(id);
        if (chosen && comment) {
          // One on a finding that is no more would take its card with it.
          if (comment.subject.kind === "finding" && !reported.has(comment.subject.finding.id)) setPeeked(comment.subject.finding.id);
          open(id, isOpen(id, talk));
          return void store().putCommentAside(thread.id, comment.id);
        }
        open(id, true);
        if (finding && isSkipped(finding.id)) close(talk, false);
        void store()
          .draftComment(thread.id, about)
          .then((now) => {
            const drafted = now && commentIn(now, finding?.id ?? talk[0]?.question?.finding?.id, talk);
            if (drafted) bringIntoView(draftSelector(drafted.id));
          });
      },
    };
  };
  const commentOn = (finding: Finding, gone = false): CardComment =>
    cardComment(finding.id, { finding: finding.id }, {
      questions: talks.get(finding.id) ?? [],
      finding,
      place: finding.place,
      standing: noteStanding(state, finding.place, finding),
      head: gone ? undefined : prereview?.report?.head,
    });
  const destination = (comment: ReviewComment): Destination => {
    const { subject } = comment;
    if (subject.kind === "finding") {
      const now = reported.get(subject.finding.id);
      return commentOn(now ?? subject.finding, !now).to;
    }
    const asked = questions.find(({ id }) => id === subject.thread);
    const note = notes.find((note) => holds(note, subject.thread));
    const { place, standing } = note ?? { place: subject.place, standing: noteStanding(state, subject.place) };
    const outside = isOutside(undefined, asked ? [asked] : []);
    const fresh = asked?.question?.head === thread.review?.head;
    return destinationOf({ label: thread.review?.label ?? "the change", state, place, outside, standing, fresh, comment });
  };
  /** On to the next finding that is left, from the card that was skipped. */
  const goOn = ({ id, place, standing }: Pick<Note, "id" | "place" | "standing">) => {
    const fileAt = new Map(paths.map((path, index) => [path, index]));
    const next = nextLeft(stops, { id, ...spotOf(fileAt, place, standing, fileOf) }, isSettled);
    if (next) stepTo(next, true);
    else bringIntoView(cardSelector(id));
  };

  const one = (note: Note): ReactNode => {
    const { id, standing } = note;
    switch (note.kind) {
      case "finding": {
        const { finding } = note;
        return (
          <FindingCard
            key={id}
            review={thread}
            finding={finding}
            questions={note.questions}
            standing={standing}
            gone={note.gone}
            said={commentOn(finding, note.gone)}
            skipped={isSkipped(id)}
            goneTo={flashed}
            focusing={focusing}
            touched={() => touched(id)}
            opened={isOpen(id, note.questions)}
            news={hasNews(note.questions, folds.get(id))}
            open={(on) => fold(id, on)}
            ask={() => askAbout(finding)}
            skip={(skipped) => {
              skip(finding, skipped);
              if (skipped) goOn(note);
            }}
            memory={memory}
          />
        );
      }
      case "question":
        return (
          <QuestionCard
            key={id}
            review={thread}
            questions={note.questions}
            gone={note.gone}
            standing={standing}
            said={cardComment(id, { question: id }, { ...note, head: note.questions[0]?.question?.head })}
            goneTo={flashed}
            focusing={focusing}
            opened={isOpen(id, note.questions)}
            news={hasNews(note.questions, folds.get(id))}
            open={(on) => fold(id, on)}
            skip={(skipped) => {
              open(id, !skipped);
              close(note.questions, skipped);
              const about = commentIn(thread, note.gone?.id, note.questions)?.subject;
              if (skipped && about?.kind === "finding") void store().setFindingDismissed(thread.id, about.finding.id, true);
              if (skipped) goOn(note);
            }}
            memory={memory}
          />
        );
      case "draft":
        return draft && <AskField key={id} thread={thread} draft={draft} />;
    }
  };
  const drawn = (here: readonly Note[]): ReactNode => (here.length === 0 ? null : <div className="flex flex-col gap-2">{here.map(one)}</div>);

  const pick = useCallback(
    (file: DiffFile, range: LineRange, focus: boolean, text?: string) => {
      const place = placeOf(file, range, text);
      if (place) moveAskDraft(thread.id, place, focus);
    },
    [thread.id],
  );
  const byButton = useCallback((file: DiffFile, index: number) => pick(file, { from: index, to: index }, true), [pick]);

  const placed = useMemo(() => {
    const heads = new Set<string>();
    const below = new Map<string, Set<number>>();
    const marked = new Map<string, Set<number>>();
    const into = (map: Map<string, Set<number>>, path: string) => {
      const found = map.get(path) ?? new Set<number>();
      map.set(path, found);
      return found;
    };
    for (const note of notes) {
      const path = pathOf(note);
      if (note.standing.at === "head" || note.standing.at === "folded") heads.add(path);
      if (note.standing.at !== "lines") continue;
      const { from, to } = note.standing.range;
      into(below, path).add(to);
      if (note.kind !== "draft" && !isOpen(note.id, note.questions)) continue;
      const lines = into(marked, path);
      for (let index = from; index <= to; index++) lines.add(index);
    }
    return { heads, below, marked };
  }, [notes, isOpen]);

  const locate = useCallback(
    (path: string, id: string) => {
      const standing = notes.find((note) => holds(note, id) && pathOf(note) === path)?.standing;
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
    [notes],
  );

  const inFile = (path: string, wanted: (standing: Standing) => boolean) =>
    notes.filter((note) => pathOf(note) === path && wanted(note.standing));
  const addon: DiffAddon = {
    pick: byButton,
    canPick: (file, index) => {
      const kind = file.lines[index]?.kind;
      return kind === "add" || kind === "del" || kind === "context";
    },
    head: (file) => drawn(inFile(file.path, ({ at }) => at === "head" || at === "folded")),
    below: (file, index) => drawn(inFile(file.path, (standing) => standing.at === "lines" && standing.range.to === index)),
  };

  const select: LineSelect = {
    label: "Ask about this line",
    onSelect: ({ path, from, to, by, text }) => {
      const file = shownFile(shownDiffs(state).get(path));
      if (file) pick(file, { from, to }, by === "numbers", text);
    },
    onClear: () => {
      const now = askDraft(thread.id);
      if (now?.place && !now.text.trim() && !now.sending && !now.error) setAskDraft(thread.id, null);
    },
    onKey: (event: KeyboardEvent<HTMLElement>) => {
      if (event.target !== event.currentTarget || !askDraft(thread.id)) return false;
      if (event.ctrlKey || event.metaKey || event.altKey || event.defaultPrevented) return false;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setAskDraft(thread.id, null);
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

  const goTo = (id: string, path: string | undefined, standing: Standing | undefined) => {
    show("diff");
    if (path && standing?.at !== "lead") diff.current?.show(path, id);
    else {
      diff.current?.top();
      flash(id);
    }
  };
  const go = (question: Thread) => {
    const { finding: asked, place } = question.question ?? {};
    const finding = asked && reported.get(asked.id);
    if (asked && !(finding && isShown(thread, finding, talks, null))) setPeeked(asked.id);
    if (finding) {
      open(finding.id, true);
      if (isElsewhere(finding)) {
        show("prereview");
        return flash(question.id);
      }
      focusing.current = finding.id;
      return goTo(question.id, finding.place?.path, standings.get(question.id));
    }
    const card = notes.find((note) => holds(note, question.id));
    const id = card?.id ?? talks.get(asked?.id ?? "")?.[0]?.id ?? question.id;
    open(id, true);
    focusing.current = id;
    goTo(question.id, place?.path, standings.get(question.id));
  };
  const goToFinding = (finding: Finding, unfolded = true) => {
    const { id, place } = finding;
    if (unfolded) open(id, true);
    if (!isShown(thread, finding, talks, null)) setPeeked(id);
    const standing = noteStanding(state, place, finding);
    const [stop] = findingStops(paths, [{ finding, standing }], fileOf);
    if (stop) setGone(goneTo(stop));
    goTo(id, place?.path, standing);
  };
  const stepTo = (stop: FindingStop, focus: boolean) => {
    const { id } = stop.finding;
    const before = passing.current;
    const opened = isOpen(id, talks.get(id) ?? []);
    if (before !== null && before !== id && !talks.has(before) && !isTyped(talkKey(thread.id, before))) open(before, false);
    // What was skipped or commented on is passed as it is, to be taken up again or gone by.
    const unfolds = !opened && !isSettled(id);
    if (before !== id) passing.current = unfolds ? id : null;
    focusing.current = focus ? id : null;
    goToFinding(stop.finding, unfolds);
  };

  return {
    notes: { addon, ...placed, locate, flash },
    select,
    lead: drawn(notes.filter(({ standing }) => standing.at === "lead")),
    questions,
    standings,
    go,
    destination,
    steps: { stops, isSettled, elsewhere, gone, isOpen: (id) => isOpen(id, talks.get(id) ?? []), go: stepTo },
    links: {
      goToFinding: (finding) => {
        focusing.current = finding.id;
        goToFinding(finding);
      },
      skip,
      commentOn,
      standingIn: (finding) => noteStanding(state, finding.place, finding),
      talks,
      goToTalk: (finding) => {
        const question = pressingQuestion(talks.get(finding.id) ?? []);
        if (question) go(question);
      },
      talkIn: (finding) => {
        const about = talks.get(finding.id) ?? [];
        const skipped = isSkipped(finding.id);
        if (!isElsewhere(finding) || (skipped && about.length === 0)) return null;
        const { comment, to } = commentOn(finding);
        return (
          <FindingTalk
            review={thread}
            finding={finding}
            questions={about}
            fold={{ opened: isOpen(finding.id, about), news: hasNews(about, folds.get(finding.id)), open: (on) => open(finding.id, on) }}
            field={!skipped}
            comment={isDecided(comment) && comment && <CommentDraft review={thread} comment={comment} to={to} />}
            goneTo={flashed}
            memory={memory}
          />
        );
      },
      goneTo: flashed,
    },
  };
}

const cardSelector = (card: string): string => `[data-comment-id="${CSS.escape(card)}"]`;

/** Once it is measured anew. */
function bringIntoView(selector: string): void {
  requestAnimationFrame(() => requestAnimationFrame(() => document.querySelector(selector)?.scrollIntoView({ block: "nearest" })));
}

const commentOf = (review: Pick<Thread, "review_comments">, note: Exclude<Note, { kind: "draft" }>) =>
  commentIn(review, note.kind === "finding" ? note.id : note.gone?.id, note.questions);

const isOutside = (finding: Finding | undefined, talk: readonly Thread[]): boolean =>
  Boolean(finding ? finding.outside : talk[0]?.question?.finding?.outside);

/** The note is of that id, or has the question of that id in it. */
const holds = (note: Note, id: string): boolean => note.id === id || (note.kind !== "draft" && note.questions.some((question) => question.id === id));
