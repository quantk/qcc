// A file that moved is one file of the change with two paths. What is said about it may have been
// said when it was called otherwise, so its place is found by either of them.

import type { ChangedFile, CodePlace, Finding, ReviewComment, Thread } from "../api/protocol.gen";

type Moved = { path: string; old_path?: string | null };

/** Moved and nothing else, so there is no diff to read or show. */
export function onlyMoved(file: Moved & { additions?: number | null; deletions?: number | null }): boolean {
  return Boolean(file.old_path) && file.additions === 0 && file.deletions === 0;
}

const ARROW = " → ";

/** `old → new`, or the only path. */
export function pathLabel({ path, old_path }: Moved): string {
  return old_path ? `${old_path}${ARROW}${path}` : path;
}

/** The folders both paths share are written once, as git does: `src/{a → b}/File.tsx`. */
export function shortPathLabel({ path, old_path }: Moved): string {
  if (!old_path) return path;
  const [from, to] = [old_path.split("/"), path.split("/")];
  const folders = Math.min(from.length, to.length) - 1;
  let start = 0;
  while (start < folders && from[start] === to[start]) start++;
  let end = 0;
  // The part between is never empty on both sides: the paths differ.
  while (end < Math.min(from.length, to.length) - start && from.at(-1 - end) === to.at(-1 - end)) end++;
  if (start === 0 && end === 0) return pathLabel({ path, old_path });
  const middle = (parts: readonly string[]) => parts.slice(start, parts.length - end).join("/");
  const lead = start > 0 ? `${from.slice(0, start).join("/")}/` : "";
  const tail = end > 0 ? `/${from.slice(from.length - end).join("/")}` : "";
  return `${lead}{${middle(from)}${ARROW}${middle(to)}}${tail}`;
}

/** Only the ends of the two paths that tell them apart: `util/csv.ts → shared/csv.ts`, `Old.tsx → New.tsx`. */
export function briefPathLabel({ path, old_path }: Moved): string {
  const [from, to] = [old_path?.split("/") ?? [], path.split("/")];
  let parts = 1;
  while (parts < Math.max(from.length, to.length) && from.slice(-parts).join("/") === to.slice(-parts).join("/")) parts++;
  const end = (all: readonly string[]) => all.slice(-parts).join("/");
  return old_path ? pathLabel({ path: end(to), old_path: end(from) }) : end(to);
}

/** The longest way to write both paths that fits in so many characters, the last one if none does. */
export function pathLabelIn(columns: number, file: Moved): string {
  const labels = [pathLabel(file), shortPathLabel(file), briefPathLabel(file)];
  return labels.find((label) => label.length <= columns) ?? labels.at(-1)!;
}

type Index = { byPath: Map<string, ChangedFile>; byOldPath: Map<string, ChangedFile> };

const indexes = new WeakMap<readonly ChangedFile[], Index>();

function indexOf(files: readonly ChangedFile[]): Index {
  let index = indexes.get(files);
  if (!index) {
    index = {
      byPath: new Map(files.map((file) => [file.path, file])),
      byOldPath: new Map(files.flatMap((file) => (file.old_path ? [[file.old_path, file] as const] : []))),
    };
    indexes.set(files, index);
  }
  return index;
}

/** The changed file that goes by these paths now, whichever of them it had when they were kept. */
export function fileNow(files: readonly ChangedFile[], { path, old_path }: Moved): ChangedFile | undefined {
  const { byPath, byOldPath } = indexOf(files);
  return byPath.get(path) ?? byOldPath.get(path) ?? (old_path ? (byOldPath.get(old_path) ?? byPath.get(old_path)) : undefined);
}

export function pathNow(files: readonly ChangedFile[], path: string): string {
  return fileNow(files, { path })?.path ?? path;
}

/** The same place in the file as it is called now; the same object if that is no news. */
export function placeNow<P extends CodePlace | null | undefined>(files: readonly ChangedFile[], place: P): P {
  if (!place) return place;
  const file = fileNow(files, place);
  if (!file || (file.path === place.path && (file.old_path ?? null) === (place.old_path ?? null))) return place;
  return { ...place, path: file.path, old_path: file.old_path };
}

function mapSame<T>(list: readonly T[], change: (item: T) => T): readonly T[] {
  let changed = false;
  const mapped = list.map((item) => {
    const next = change(item);
    changed ||= next !== item;
    return next;
  });
  return changed ? mapped : list;
}

/** A review with its findings and comments in the files as they are called now. */
export function reviewNow(files: readonly ChangedFile[], thread: Thread): Thread {
  const comments = mapSame(thread.review_comments ?? NO_COMMENTS, (comment) => commentNow(files, comment));
  const moved = comments === (thread.review_comments ?? NO_COMMENTS) ? thread : { ...thread, review_comments: [...comments] };
  return withFindingsNow(files, moved);
}

const NO_COMMENTS: readonly ReviewComment[] = [];
const NO_FINDINGS: readonly Finding[] = [];

function commentNow(files: readonly ChangedFile[], comment: ReviewComment): ReviewComment {
  const { subject } = comment;
  if (subject.kind !== "finding") {
    const place = placeNow(files, subject.place);
    return place === subject.place ? comment : { ...comment, subject: { ...subject, place } };
  }
  const place = placeNow(files, subject.finding.place);
  return place === subject.finding.place ? comment : { ...comment, subject: { ...subject, finding: { ...subject.finding, place } } };
}

function withFindingsNow(files: readonly ChangedFile[], thread: Thread): Thread {
  const { prereview } = thread;
  if (!prereview) return thread;
  const { report, added = NO_FINDINGS } = prereview;
  const was = report?.findings ?? NO_FINDINGS;
  const now = (findings: readonly Finding[]) =>
    mapSame(findings, (finding) => {
      const place = placeNow(files, finding.place);
      return place === finding.place ? finding : { ...finding, place };
    });
  const [found, more] = [now(was), now(added)];
  if (found === was && more === added) return thread;
  return { ...thread, prereview: { ...prereview, report: report && { ...report, findings: [...found] }, added: [...more] } };
}

/** Questions about the files as they are called now. */
export function questionsNow(files: readonly ChangedFile[], questions: readonly Thread[]): readonly Thread[] {
  return mapSame(questions, (thread) => {
    const { question } = thread;
    const place = placeNow(files, question?.place);
    return !question || place === question.place ? thread : { ...thread, question: { ...question, place } };
  });
}
