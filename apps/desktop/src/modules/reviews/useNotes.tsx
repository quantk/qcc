// What is said about a change under review: the findings of the pre-review and the user's questions,
// as notes in its diff, and picking lines to ask about.

import { type KeyboardEvent, type ReactNode, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { ChangedFile, CodePlace, Finding, Thread, ThreadId } from "../../api/protocol.gen";
import { askDraft, isTyped, moveAskDraft, setAskDraft, talkKey, updateTalkDraft, useAskDraft } from "../../state/askDrafts";
import type { ChangesState, ThreadChangesReader } from "../../state/changes";
import { shownDiffs } from "../../state/changes";
import { type LineRange, placeOf } from "../../state/codePlace";
import type { DiffFile } from "../../state/diff";
import { shownFile } from "../../state/diffRows";
import { filterOf } from "../../state/findingFilter";
import { type FindingStop, type Gone, findingStops, goneTo } from "../../state/findingNav";
import { type Noted, type Talks, arrangeNotes, isShown, opensByItself, pressingQuestion, settledQuestions, talkState, talksOf } from "../../state/findingTalks";
import { isDismissed, isElsewhere, openFindings } from "../../state/prereview";
import { type Standing, noteStanding } from "../../state/questionPlaces";
import { placeNow, questionsNow } from "../../state/renames";
import { questionsOf } from "../../state/reviewQuestions";
import { store, useApp } from "../../state/store";
import type { DiffAddon } from "../../ui/kit";
import type { DiffHandle } from "../changes/ChangesDiff";
import type { DiffNotes } from "../changes/review";
import type { LineSelect } from "../changes/useLineSelect";
import { AskField, focusAskField } from "./AskField";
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
  steps: {
    /** The findings shown in the diff, in its order. */
    stops: readonly FindingStop[];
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
  askAbout: (finding: Finding) => void;
  dismiss: (finding: Finding, dismissed: boolean) => void;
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
  const [unfolded, setUnfolded] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [memory] = useState(() => new Map<string, unknown>());
  const [flashed, setFlashed] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const flash = useCallback((id: string) => {
    clearTimeout(timer.current);
    setFlashed(id);
    timer.current = setTimeout(() => setFlashed(null), FLASH_MS);
  }, []);

  const { prereview } = thread;
  // One gone to is shown even while its level is hidden, or after it was dismissed.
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
    const ofFinding = (finding: Finding) => once(`${finding.id} ${found}`, () => noteStanding(state, finding.place, finding));
    const ofQuestion = ({ id, question }: Thread) => {
      const about = question?.finding && reported.get(question.finding.id);
      return about ? ofFinding(about) : once(id, () => noteStanding(state, question?.place, question?.finding));
    };
    const notes = arrangeNotes({ prereview, questions, peeked, asking }).map((noted): Note => {
      switch (noted.kind) {
        case "finding":
          return { ...noted, place: noted.finding.place, standing: ofFinding(noted.finding) };
        case "question": {
          const first = noted.questions[0]!;
          return { ...noted, place: first.question?.place, standing: ofQuestion(first) };
        }
        case "draft":
          return { ...noted, place: draftPlace, standing: noteStanding(state, draftPlace) };
      }
    });
    return { notes, standings: new Map(questions.map((question) => [question.id, ofQuestion(question)] as const)) };
  }, [prereview, reported, questions, peeked, state, found, asking, draftPlace]);

  useEffect(() => {
    for (const note of notes) {
      if (note.standing.at !== "folded") continue;
      if (note.standing.hidden) reader.reveal(pathOf(note), note.standing.hidden);
      else reader.wantWhole(pathOf(note));
    }
  }, [notes, reader]);

  // The Pre-review screen says where they are now, whether the diff got to those files or not.
  const moved = prereview?.report != null && prereview.report.head !== thread.review?.head;
  useEffect(() => {
    if (!moved) return;
    const unread = notes.filter((note) => note.kind === "finding" && note.standing.at === "unread");
    if (unread.length > 0) reader.want([...new Set(unread.map(pathOf))]);
  }, [moved, notes, reader]);

  const paths = useMemo(() => files.map(({ path }) => path), [files]);
  const fileOf = useCallback((path: string) => shownFile(shownDiffs(state).get(path)), [state]);
  const stops = useMemo(() => {
    const shown = notes.flatMap((note) => (note.kind === "finding" && !isDismissed(prereview, note.id) ? [note] : []));
    return findingStops(paths, shown, fileOf);
  }, [notes, prereview, paths, fileOf]);

  const elsewhere = useMemo(
    () => openFindings(prereview).filter((finding) => isElsewhere(finding) && isShown(prereview, finding, talks, null)).length,
    [prereview, talks],
  );

  const open = useCallback((id: string, on: boolean) => setUnfolded((before) => new Map(before).set(id, on)), []);
  const isOpen = useCallback((id: string, about: readonly Thread[]) => unfolded.get(id) ?? opensByItself(talkState(about)), [unfolded]);

  const touched = (id: string) => {
    if (passing.current === id) passing.current = null;
  };
  const askAbout = (finding: Finding) => {
    touched(finding.id);
    focusing.current = null;
    open(finding.id, true);
    updateTalkDraft(talkKey(thread.id, finding.id), { focus: true });
  };
  const leave = (finding: Finding) => {
    open(finding.id, false);
    setPeeked((before) => (before === finding.id ? null : before));
  };
  const dismiss = async (finding: Finding, dismissed: boolean) => {
    if (dismissed) {
      leave(finding);
      // Whoever puts the finding aside has read what was said about it.
      await Promise.all(settledQuestions(talks.get(finding.id) ?? []).map(({ id }) => store().setQuestionDone(id, true)));
    }
    await store().setFindingDismissed(thread.id, finding.id, dismissed);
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
            dismissed={isDismissed(prereview, id)}
            goneTo={flashed}
            focusing={focusing}
            touched={() => touched(id)}
            opened={isOpen(id, note.questions)}
            open={(on) => open(id, on)}
            ask={() => askAbout(finding)}
            dismiss={(dismissed) => void dismiss(finding, dismissed)}
            onDone={() => leave(finding)}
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
            goneTo={flashed}
            opened={isOpen(id, note.questions)}
            open={(on) => open(id, on)}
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
    if (asked && !(finding && isShown(prereview, finding, talks, null))) setPeeked(asked.id);
    if (finding) {
      open(finding.id, true);
      if (isElsewhere(finding)) {
        show("prereview");
        return flash(question.id);
      }
      return goTo(question.id, finding.place?.path, standings.get(question.id));
    }
    const card = notes.find((note) => holds(note, question.id));
    open(card?.id ?? talks.get(asked?.id ?? "")?.[0]?.id ?? question.id, true);
    goTo(question.id, place?.path, standings.get(question.id));
  };
  const goToFinding = (finding: Finding) => {
    const { id, place } = finding;
    open(id, true);
    if (!isShown(prereview, finding, talks, null)) setPeeked(id);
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
    if (before !== id) passing.current = opened ? null : id;
    focusing.current = focus ? id : null;
    goToFinding(stop.finding);
  };

  return {
    notes: { addon, ...placed, locate, flash },
    select,
    lead: drawn(notes.filter(({ standing }) => standing.at === "lead")),
    questions,
    standings,
    go,
    steps: { stops, elsewhere, gone, isOpen: (id) => isOpen(id, talks.get(id) ?? []), go: stepTo },
    links: {
      goToFinding: (finding) => {
        focusing.current = finding.id;
        goToFinding(finding);
      },
      askAbout: (finding) => {
        askAbout(finding);
        if (!isElsewhere(finding)) goToFinding(finding);
      },
      dismiss: (finding, dismissed) => void dismiss(finding, dismissed),
      standingIn: (finding) => noteStanding(state, finding.place, finding),
      talks,
      goToTalk: (finding) => {
        const question = pressingQuestion(talks.get(finding.id) ?? []);
        if (question) go(question);
      },
      talkIn: (finding) => {
        const about = talks.get(finding.id) ?? [];
        if (!isElsewhere(finding) || (isDismissed(prereview, finding.id) && !isShown(prereview, finding, talks, peeked))) return null;
        return (
          <FindingTalk
            review={thread}
            finding={finding}
            questions={about}
            fold={{ opened: isOpen(finding.id, about), open: (on) => open(finding.id, on) }}
            goneTo={flashed}
            memory={memory}
            onDone={() => leave(finding)}
          />
        );
      },
      goneTo: flashed,
    },
  };
}

/** The note is of that id, or has the question of that id in it. */
const holds = (note: Note, id: string): boolean => note.id === id || (note.kind !== "draft" && note.questions.some((question) => question.id === id));
