// What is said about a change under review: the findings of the pre-review and the user's questions,
// as notes in its diff, and picking lines to ask about.

import { type KeyboardEvent, type ReactNode, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { CodePlace, Finding, Thread, ThreadId } from "../../api/protocol.gen";
import { askDraft, moveAskDraft, setAskDraft, useAskDraft } from "../../state/askDrafts";
import type { ChangesState, ThreadChangesReader } from "../../state/changes";
import { shownDiffs } from "../../state/changes";
import { type LineRange, placeOf } from "../../state/codePlace";
import type { DiffFile } from "../../state/diff";
import { shownFile } from "../../state/diffRows";
import { type Noted, arrangeNotes, askedOf, findingsInDiff, isDismissed, isElsewhere, openFindings, plainTitle } from "../../state/prereview";
import { type Standing, noteStanding } from "../../state/questionPlaces";
import { questionsOf } from "../../state/reviewQuestions";
import { store, useApp } from "../../state/store";
import type { DiffAddon } from "../../ui/kit";
import type { DiffHandle } from "../changes/ChangesDiff";
import type { DiffNotes } from "../changes/review";
import type { LineSelect } from "../changes/useLineSelect";
import { AskField, focusAskField } from "./AskField";
import { FindingCard } from "./findings";
import { QuestionCard } from "./QuestionCard";

const FLASH_MS = 1600;
/** Lines kept in view over a question gone to, when it is about more of them. */
const LINES_OVER = 8;

const pathOf = (note: Note): string => note.place?.path ?? "";

/** The field, among the notes of the diff. */
const DRAFT = "draft";

type Note = Noted & { id: string; standing: Standing; place: CodePlace | null | undefined };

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
  goToFinding: (finding: Finding) => void;
  askAbout: (finding: Finding) => void;
  /** Where the finding is in the change as it is now. */
  standingIn: (finding: Finding) => Standing;
  /** Questions about a finding that has no place in the diff, and their field. */
  under: (finding: Finding) => ReactNode;
  /** The question gone to on the Pre-review screen, anew each time. */
  target: { id: string } | null;
};

export function useNotes(props: {
  thread: Thread;
  reader: ThreadChangesReader;
  state: ChangesState;
  diff: RefObject<DiffHandle | null>;
  show: (pane: ReviewPane) => void;
}): Notes {
  const { thread, reader, state, diff, show } = props;
  const threads = useApp((app) => app.threads);
  const questions = useMemo(() => questionsOf(threads, thread.id), [threads, thread.id]);
  const draft = useAskDraft(thread.id);
  const [opened, setOpened] = useState<ReadonlySet<string>>(new Set());
  const [target, setTarget] = useState<{ id: string } | null>(null);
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
  // One gone to is shown even while the findings are hidden.
  const [peeked, setPeeked] = useState<string | null>(null);
  const hidden = prereview?.hidden ?? false;
  useEffect(() => setPeeked(null), [hidden]);
  const inDiff = useMemo(() => {
    if (!hidden) return findingsInDiff(prereview);
    return openFindings(prereview).filter((finding) => finding.id === peeked && !isElsewhere(finding));
  }, [prereview, hidden, peeked]);
  const elsewhere = useMemo(() => new Set(openFindings(prereview).filter(isElsewhere).map(({ id }) => id)), [prereview]);

  // A place never changes for a question, or for a finding of one result; their threads do with
  // every word an agent says.
  const known = useRef<{ state: ChangesState; standings: Map<string, Standing> }>({ state, standings: new Map() });
  const found = prereview?.report?.at;
  const asking = draft !== null;
  const { place: draftPlace, finding: draftFinding } = draft ?? {};
  const all = useMemo(() => {
    if (known.current.state !== state) known.current = { state, standings: new Map() };
    const { standings } = known.current;
    const once = (key: string, find: () => Standing) => {
      const standing = standings.get(key) ?? find();
      standings.set(key, standing);
      return standing;
    };
    return arrangeNotes(inDiff, questions, asking ? { finding: draftFinding?.id } : null).map((noted): Note => {
      switch (noted.kind) {
        case "finding": {
          const { id, place } = noted.finding;
          return { ...noted, id, place, standing: once(`${id} ${found}`, () => noteStanding(state, place)) };
        }
        case "question": {
          const { id, question } = noted.question;
          return { ...noted, id, place: question?.place, standing: once(id, () => noteStanding(state, question?.place, question?.finding)) };
        }
        case "draft":
          return { ...noted, id: DRAFT, place: draftPlace, standing: noteStanding(state, draftPlace, draftFinding) };
      }
    });
  }, [inDiff, questions, state, found, asking, draftPlace, draftFinding]);
  const aboutOf = useCallback((note: Note) => aboutFinding(note, draftFinding?.id), [draftFinding]);
  const notes = useMemo(() => all.filter((note) => !elsewhere.has(aboutOf(note) ?? "")), [all, elsewhere, aboutOf]);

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

  const open = useCallback((id: string, on: boolean) => {
    setOpened((before) => {
      const next = new Set(before);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);

  const askAbout = (finding: Finding) => {
    moveAskDraft(thread.id, finding.place ?? null, true, askedOf(finding));
    if (!isElsewhere(finding)) goToFinding(finding, false);
  };

  const one = (note: Note): ReactNode => {
    const { id, standing } = note;
    const shared = { standing, flashed: flashed === id, opened: opened.has(id), open: (on: boolean) => open(id, on) };
    switch (note.kind) {
      case "finding":
        return (
          <FindingCard
            key={id}
            {...shared}
            finding={note.finding}
            ask={() => moveAskDraft(thread.id, note.finding.place ?? null, true, askedOf(note.finding))}
            dismiss={() => void store().setFindingDismissed(thread.id, id, true)}
          />
        );
      case "question": {
        const asked = note.question.question?.finding;
        const above = asked && (elsewhere.has(asked.id) || inDiff.some((finding) => finding.id === asked.id));
        const about = asked && !above ? `${plainTitle(asked)}${isDismissed(prereview, asked.id) ? " (dismissed)" : ""}` : undefined;
        return <QuestionCard key={id} {...shared} question={note.question} about={about} memory={memory} />;
      }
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
      if (note.kind === "question" && note.question.question?.done) continue;
      if (note.kind === "finding" && !opened.has(note.id)) continue;
      const lines = into(marked, path);
      for (let index = from; index <= to; index++) lines.add(index);
    }
    return { heads, below, marked };
  }, [notes, opened]);

  const locate = useCallback(
    (path: string, id: string) => {
      const standing = notes.find((note) => note.id === id && pathOf(note) === path)?.standing;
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
    if (question.question?.done) open(question.id, true);
    if (elsewhere.has(question.question?.finding?.id ?? "")) {
      show("prereview");
      setTarget({ id: question.id });
      return flash(question.id);
    }
    goTo(question.id, question.question?.place?.path, notes.find((note) => note.id === question.id)?.standing);
  };
  function goToFinding(finding: Finding, unfold = true) {
    if (unfold) open(finding.id, true);
    if (hidden) setPeeked(finding.id);
    goTo(finding.id, finding.place?.path, noteStanding(state, finding.place));
  }

  return {
    notes: { addon, ...placed, locate, flash },
    select,
    lead: drawn(notes.filter(({ standing }) => standing.at === "lead")),
    questions,
    standings: new Map(all.flatMap(({ kind, id, standing }) => (kind === "question" ? [[id, standing] as const] : []))),
    go,
    goToFinding,
    askAbout,
    standingIn: (finding) => noteStanding(state, finding.place, askedOf(finding)),
    under: (finding) => drawn(all.filter((note) => note.kind !== "finding" && aboutOf(note) === finding.id)),
    target,
  };
}

/** Of a question, or of the field one is typed in. */
function aboutFinding(note: Note, asked: string | undefined): string | undefined {
  if (note.kind === "question") return note.question.question?.finding?.id;
  return note.kind === "draft" ? asked : undefined;
}
