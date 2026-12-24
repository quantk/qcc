// The kit knows neither who draws files nor which thread it is in: the thread's view says
// that with `ThreadFiles`, and a link opens a `file` tab through the registry, whoever draws
// it. Outside a thread, or with no module drawing files, paths stay plain text.

import { FileTextIcon } from "lucide-react";
import { type ReactNode, createContext, useContext, useEffect, useMemo, useSyncExternalStore } from "react";

import type { Thread } from "../../api/protocol.gen";
import { type Existence, FileExistence } from "../../state/fileExistence";
import {
  type FileRef,
  type FileRoots,
  isOutsideThread,
  placeLabel,
  resolveFileRef,
  toThreadPath,
} from "../../state/filePaths";
import { store } from "../../state/store";
import { ui, useUi } from "../registry";
import { pictures } from "./pictureStore";
import { Button } from "@/components/ui/button";

export const FILE_TAB = "file";

type Scope = { threadId: string; roots: FileRoots };

const FileScope = createContext<Scope | null>(null);

/** One cache for the window, asked in batches. */
const existence = new FileExistence((threadId, paths) =>
  store()
    .api.call("thread.stat", { thread_id: threadId, paths: [...paths] })
    .then((result) => result.found),
);

/** What was missing is looked for again when the agent ends a turn: it may have made the file. */
export function ThreadFiles({ thread, children }: { thread: Thread; children: ReactNode }) {
  const source = thread.environment?.source_dir ?? null;
  const scope = useMemo<Scope>(
    () => ({ threadId: thread.id, roots: { cwd: thread.cwd, source } }),
    [thread.id, thread.cwd, source],
  );
  // Once the agent stops; a turn too quick to be seen working still moves `last_seq`.
  const settled = thread.status === "active" ? null : thread.last_seq;
  useEffect(() => {
    if (settled === null) return;
    existence.forget(thread.id);
    pictures.settle(thread.id, settled);
  }, [settled, thread.id]);
  return <FileScope.Provider value={scope}>{children}</FileScope.Provider>;
}

/** The thread whose files are named here, and its folders; null outside a thread. */
export function useFileScope(): Scope | null {
  return useContext(FileScope);
}

/** Relative paths drawn under this count from `dir`, a folder of the thread (a markdown file's links). */
export function FileBase({ dir, children }: { dir: string; children: ReactNode }) {
  const outer = useContext(FileScope);
  const scope = useMemo<Scope | null>(
    () => (outer ? { ...outer, roots: { ...outer.roots, base: dir } } : null),
    [outer, dir],
  );
  return <FileScope.Provider value={scope}>{children}</FileScope.Provider>;
}

function useFilesDrawn(): boolean {
  return useUi((snapshot) => snapshot.tabKinds.has(FILE_TAB));
}

/** Says whether anyone draws files. */
export function openFile(threadId: string, ref: FileRef): boolean {
  const params: { path: string; line?: number; column?: number; lines?: number } = { path: ref.path };
  if (ref.line !== undefined) params.line = ref.line;
  if (ref.line !== undefined && ref.column !== undefined) params.column = ref.column;
  if (ref.line !== undefined && ref.lines !== undefined && ref.lines > 1) params.lines = ref.lines;
  return ui.openTab(threadId, { kind: FILE_TAB, params });
}

function useExistence(threadId: string | undefined, path: string | undefined): Existence {
  useSyncExternalStore(existence.subscribe, existence.getVersion);
  useEffect(() => {
    if (threadId && path) existence.want(threadId, path);
  });
  return threadId && path ? existence.get(threadId, path) : undefined;
}

/**
 * `text` as written (`src/a.rs:12`, an absolute path). Null outside a thread or when the
 * text is no path to a file. `exists`: only a file known to be there.
 */
export function useFileRef(text: string, exists: boolean): FileRef | null {
  const scope = useContext(FileScope);
  const drawn = useFilesDrawn();
  const ref = useMemo(() => (scope && drawn ? resolveFileRef(text, scope.roots) : null), [scope, drawn, text]);
  const known = useExistence(exists && ref ? scope?.threadId : undefined, ref?.path);
  if (!ref) return null;
  if (exists && known !== "file") return null;
  return ref;
}

/**
 * A path an agent used, as the file viewer takes it (`toThreadPath`), or null outside a
 * thread or with no module drawing files.
 */
export function useThreadFile(path: string): string | null {
  const scope = useContext(FileScope);
  const drawn = useFilesDrawn();
  return scope && drawn ? toThreadPath(path, scope.roots) : null;
}

export function FileLink({ target, children, className }: { target: FileRef; children: ReactNode; className?: string }) {
  const scope = useContext(FileScope);
  const where = `${target.path}${placeLabel(target)}`;
  return (
    <a
      href={`#${where}`}
      title={`Open ${where}`}
      className={className}
      onClick={(event) => {
        event.preventDefault();
        event.stopPropagation();
        if (scope) openFile(scope.threadId, target);
      }}
    >
      {children}
    </a>
  );
}

/** Nothing when the path names no file the viewer takes or no module draws files. */
export function OpenFileButton({ path, line, lines }: { path: string; line?: number; lines?: number }) {
  const scope = useContext(FileScope);
  const file = useThreadFile(path);
  // A tool's `path` outside the project is often a folder to search or list.
  const asked = file !== null && isOutsideThread(file) ? file : undefined;
  const known = useExistence(asked ? scope?.threadId : undefined, asked);
  if (!scope || file === null || known === "dir") return null;
  const target: FileRef = { path: file, ...(line ? { line } : {}), ...(line && lines ? { lines } : {}) };
  const where = `${file}${placeLabel(target)}`;
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className="flex-none text-muted-foreground"
      title={`Open ${where}`}
      aria-label={`Open ${where}`}
      onClick={(event) => {
        event.stopPropagation();
        openFile(scope.threadId, target);
      }}
    >
      <FileTextIcon />
    </Button>
  );
}
