// The questions of a review as notes in its diff: where each stands, and picking lines to ask
// about.

import { type KeyboardEvent, type ReactNode, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { Thread, ThreadId } from "../../api/protocol.gen";
import { askDraft, moveAskDraft, setAskDraft, useAskDraft } from "../../state/askDrafts";
import type { ChangesState, ThreadChangesReader } from "../../state/changes";
import { shownDiffs } from "../../state/changes";
import { type LineRange, placeOf } from "../../state/codePlace";
import type { DiffFile } from "../../state/diff";
import { shownFile } from "../../state/diffRows";
import { type Standing, standingOf } from "../../state/questionPlaces";
import { questionsOf } from "../../state/reviewQuestions";
import { useApp } from "../../state/store";
import type { DiffAddon } from "../../ui/kit";
import type { DiffHandle } from "../changes/ChangesDiff";
import type { DiffNotes } from "../changes/review";
import type { LineSelect } from "../changes/useLineSelect";
import { AskField, focusAskField } from "./AskField";
import { QuestionCard } from "./QuestionCard";

const FLASH_MS = 1600;
/** Lines kept in view over a question gone to, when it is about more of them. */
const LINES_OVER = 8;

/** The field, among the notes of the diff. */
const DRAFT = "draft";

type Note = { id: string; standing: Standing; question: Thread | null };

export type Questions = {
  notes: DiffNotes;
  select: LineSelect;
  /** What is said about the whole change, or about files no longer in it. */
  lead: ReactNode;
  questions: readonly Thread[];
  outdated: ReadonlySet<ThreadId>;
  go: (question: Thread) => void;
};

export function useQuestions(thread: Thread, reader: ThreadChangesReader, state: ChangesState, diff: RefObject<DiffHandle | null>): Questions {
  const threads = useApp((app) => app.threads);
  const questions = useMemo(() => questionsOf(threads, thread.id), [threads, thread.id]);
  const draft = useAskDraft(thread.id);
  const [opened, setOpened] = useState<ReadonlySet<ThreadId>>(new Set());
  const [memory] = useState(() => new Map<string, unknown>());
  const [flashed, setFlashed] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const flash = useCallback((id: string) => {
    clearTimeout(timer.current);
    setFlashed(id);
    timer.current = setTimeout(() => setFlashed(null), FLASH_MS);
  }, []);

  // A question's place never changes, and its thread does with every word of the answer.
  const known = useRef<{ state: ChangesState; standings: Map<string, Standing> }>({ state, standings: new Map() });
  const standings = useMemo(() => {
    if (known.current.state !== state) known.current = { state, standings: new Map() };
    const { standings } = known.current;
    return questions.map((question): Note => {
      let standing = standings.get(question.id);
      if (!standing) standings.set(question.id, (standing = standingOf(state, question.question?.place)));
      return { id: question.id, standing, question };
    });
  }, [questions, state]);
  const draftPlace = draft ? draft.place : undefined;
  const notes = useMemo(
    () => (draftPlace === undefined ? standings : [...standings, { id: DRAFT, standing: standingOf(state, draftPlace), question: null }]),
    [standings, state, draftPlace],
  );
  const pathOf = useCallback(
    (note: Note) => (note.question ? note.question.question?.place?.path : draftPlace?.path) ?? "",
    [draftPlace],
  );

  useEffect(() => {
    for (const note of notes) {
      if (note.standing.at !== "folded") continue;
      if (note.standing.hidden) reader.reveal(pathOf(note), note.standing.hidden);
      else reader.wantWhole(pathOf(note));
    }
  }, [notes, reader, pathOf]);

  const open = useCallback((id: ThreadId, on: boolean) => {
    setOpened((before) => {
      const next = new Set(before);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);

  const drawn = (here: readonly Note[]): ReactNode =>
    here.length === 0 ? null : (
      <div className="flex flex-col gap-2">
        {here.map(({ id, standing, question }) =>
          question ? (
            <QuestionCard
              key={id}
              question={question}
              standing={standing}
              flashed={flashed === id}
              opened={opened.has(id)}
              open={(on) => open(id, on)}
              memory={memory}
            />
          ) : (
            draft && <AskField key={id} thread={thread} draft={draft} />
          ),
        )}
      </div>
    );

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
      if (note.question?.question?.done) continue;
      const lines = into(marked, path);
      for (let index = from; index <= to; index++) lines.add(index);
    }
    return { heads, below, marked };
  }, [notes, pathOf]);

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
    [notes, pathOf],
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

  const go = (question: Thread) => {
    if (question.question?.done) open(question.id, true);
    const standing = notes.find((note) => note.id === question.id)?.standing;
    const path = question.question?.place?.path;
    if (path && standing?.at !== "lead") diff.current?.show(path, question.id);
    else {
      diff.current?.top();
      flash(question.id);
    }
  };

  return {
    notes: { addon, ...placed, locate, flash },
    select,
    lead: drawn(notes.filter(({ standing }) => standing.at === "lead")),
    questions,
    outdated: new Set(notes.flatMap(({ id, standing }) => (outdatedNote(standing) ? [id] : []))),
    go,
  };
}

const outdatedNote = (standing: Standing) =>
  (standing.at === "head" && standing.why === "outdated") || (standing.at === "lead" && standing.outdated);
