import { ChevronRightIcon, MessageSquarePlusIcon } from "lucide-react";
import { Fragment, type ReactNode, memo, startTransition, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { Thread } from "../../api/protocol.gen";
import { type DiffFile, highlightRuns } from "../../state/diff";
import { languageOfPath } from "../../state/languages";
import { diffLines } from "../../state/sourceLines";
import { wordChars } from "../../state/sourceText";
import type { SourceDocument } from "../registry";
import { CodeText, type CodeToken, SourceStatusList, clickSource, hoverSource, keySource, leaveSource } from "./SourceCode";
import { type SourceSurface, useSourceSurface } from "./sourceSessions";
import { type Highlighter, loadHighlighter, loadedHighlighter } from "@/lib/highlighter";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";

/** Files longer than this start folded: a huge diff must not freeze the window. */
const FOLD_ABOVE = 400;

/** Past this many lines a file is shown plain: highlighting it would stall the window. */
const HIGHLIGHT_UP_TO = 3000;

/** What a view adds to a diff of its own, such as comments; the diff itself knows nothing about them. */
export type DiffAddon = {
  head?(file: DiffFile): ReactNode;
  below?(file: DiffFile, index: number): ReactNode;
  /** Offered on the lines `canPick` allows. */
  pick?(file: DiffFile, index: number): void;
  canPick?(file: DiffFile, index: number): boolean;
};

const statusLabel = { added: "new", deleted: "deleted", modified: "" } as const;

export function DiffStat({ additions, deletions }: { additions: number; deletions: number }) {
  return (
    <span className="diff-stat">
      <span className="add">+{additions}</span> <span className="del">−{deletions}</span>
    </span>
  );
}

export function diffDocumentId(file: DiffFile, index: number): string {
  return `${index}:${file.path}`;
}

export function diffDocument(thread: Thread, file: DiffFile, id: string): SourceDocument {
  const language = languageOfPath(file.path);
  return { id, view: "diff", thread, path: file.path, language, ...diffLines(file), wordChars: wordChars(language) };
}

/**
 * Null until the highlighter is loaded, and for a language it does not know. Only an open
 * file is highlighted, so folded ones cost nothing.
 */
function useHighlightedLines(file: DiffFile, open: boolean): (CodeToken[] | undefined)[] | null {
  const language = file.binary || file.lines.length > HIGHLIGHT_UP_TO ? null : languageOfPath(file.path);
  const wanted = open ? language : null;
  const [loaded, setLoaded] = useState<{ language: string; highlighter: Highlighter } | null>(() => {
    const highlighter = wanted === null ? null : loadedHighlighter(wanted);
    return wanted !== null && highlighter && highlightRuns(file).every((run) => highlighter.remembers(run.text))
      ? { language: wanted, highlighter }
      : null;
  });

  useEffect(() => {
    if (!wanted) return;
    let stale = false;
    loadHighlighter(wanted)
      .then((highlighter) => {
        if (stale || !highlighter) return;
        // Colors can wait for a frame of scrolling: a transition gives way to it.
        startTransition(() =>
          setLoaded((now) => (now?.language === wanted && now.highlighter === highlighter ? now : { language: wanted, highlighter })),
        );
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [wanted]);

  const highlighter = loaded && loaded.language === wanted ? loaded.highlighter : null;
  return useMemo(() => {
    if (!highlighter) return null;
    const lines: (CodeToken[] | undefined)[] = new Array(file.lines.length);
    for (const run of highlightRuns(file)) {
      const highlighted = highlighter.tokens(run.text);
      run.indices.forEach((index, at) => {
        lines[index] = highlighted[at];
      });
    }
    return lines;
  }, [file, highlighter]);
}

/** Stays in view when the code scrolls sideways. */
function HeadRow({ children }: { children: ReactNode }) {
  return children ? <AddonRow>{children}</AddonRow> : null;
}

function AddonRow({ children }: { children: ReactNode }) {
  return (
    <tr className="diff-addon">
      <td colSpan={3} className="border-y bg-background p-0 font-sans whitespace-normal">
        <div className="sticky left-0 max-w-2xl p-2">{children}</div>
      </td>
    </tr>
  );
}

const DiffFileView = memo(function DiffFileView({
  file,
  id,
  bare,
  open,
  fold,
  addon,
  surface,
}: {
  file: DiffFile;
  id: string;
  bare: boolean;
  open: boolean;
  fold: (id: string, open: boolean) => void;
  addon?: DiffAddon;
  surface: SourceSurface;
}) {
  const highlighted = useHighlightedLines(file, open);
  const decorations = surface.byLine(id);
  const status = bare ? [] : surface.status(id);
  return (
    <Collapsible
      render={<section />}
      className="diff-file"
      data-diff-path={bare ? undefined : file.path}
      open={open}
      onOpenChange={(next) => fold(id, next)}
    >
      {!bare && (
        <CollapsibleTrigger className="diff-file-head group cursor-pointer">
          <ChevronRightIcon className="size-3.5 flex-none text-muted-foreground transition-transform group-data-[panel-open]:rotate-90" />
          <span className="diff-path">{file.path}</span>
          {statusLabel[file.status] && <span className="tag">{statusLabel[file.status]}</span>}
          <DiffStat additions={file.additions} deletions={file.deletions} />
          {status.length > 0 && (
            <span className="ml-auto flex items-center gap-1.5">
              <SourceStatusList status={status} />
            </span>
          )}
        </CollapsibleTrigger>
      )}
      <CollapsibleContent>
        <table className="diff-lines">
          <tbody>
            {addon?.head && <HeadRow>{addon.head(file)}</HeadRow>}
            {file.lines.map((line, index) => {
              const below = addon?.below?.(file, index);
              const pickable = addon?.pick && (addon.canPick?.(file, index) ?? true);
              return (
                <Fragment key={index}>
                  {line.kind === "hunk" || line.kind === "note" ? (
                    <tr className={line.kind} data-source-doc={id} data-source-line={index + 1}>
                      <td className="no" colSpan={2} />
                      <td className="code">{line.text}</td>
                    </tr>
                  ) : (
                    <tr className={`${line.kind} group/line`} data-source-doc={id} data-source-line={index + 1}>
                      <td className="no relative">
                        {pickable && (
                          <Button
                            variant="ghost"
                            size="icon-xs"
                            data-touch-hit="off"
                            className="absolute top-0 left-0.5 size-[1.45em] bg-muted opacity-0 group-hover/line:opacity-100 focus-visible:opacity-100"
                            title="Comment on this line"
                            aria-label="Comment on this line"
                            onClick={() => addon.pick!(file, index)}
                          >
                            <MessageSquarePlusIcon />
                          </Button>
                        )}
                        {line.oldNo}
                      </td>
                      <td className="no">{line.newNo}</td>
                      <td className="code">
                        <span className="sign">{line.kind === "add" ? "+" : line.kind === "del" ? "−" : " "}</span>
                        <span data-source-code="">
                          <CodeText text={line.text} tokens={highlighted?.[index]} decorations={decorations.get(index + 1)} />
                        </span>
                      </td>
                    </tr>
                  )}
                  {below ? <AddonRow>{below}</AddonRow> : null}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </CollapsibleContent>
    </Collapsible>
  );
});

const NO_DOCUMENTS: readonly SourceDocument[] = [];

/**
 * `bare` drops the per-file headers. Clicks and keys in the open files go to the source
 * decorators; a view that shows their status itself (a diff tab's header) passes its own
 * `surface` over the same documents.
 */
export function DiffView({
  files,
  thread,
  bare = false,
  addon,
  surface: given,
}: {
  files: DiffFile[];
  thread: Thread;
  bare?: boolean;
  addon?: DiffAddon;
  surface?: SourceSurface;
}) {
  // What the user folded or opened, over each file's default.
  const [opened, setOpened] = useState<ReadonlyMap<string, boolean>>(new Map());
  const fold = useCallback((id: string, open: boolean) => setOpened((current) => new Map(current).set(id, open)), []);
  const isOpen = (file: DiffFile, id: string) => bare || (opened.get(id) ?? file.lines.length <= FOLD_ABOVE);
  const documents = useMemo(
    () =>
      given
        ? NO_DOCUMENTS
        : files.flatMap((file, index) => {
            const id = diffDocumentId(file, index);
            return isOpen(file, id) && !file.binary ? [diffDocument(thread, file, id)] : [];
          }),
    // `isOpen` reads only `bare` and `opened`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [given, files, thread, bare, opened],
  );
  const own = useSourceSurface(documents);
  const surface = given ?? own;
  const { sessions } = surface;
  const container = useRef<HTMLDivElement>(null);
  useEffect(() => {
    sessions.reveal = (id, line) => {
      const row = container.current?.querySelector(
        `[data-source-doc="${CSS.escape(id)}"][data-source-line="${line}"]`,
      );
      row?.scrollIntoView({ block: "nearest" });
    };
    return () => {
      sessions.reveal = null;
    };
  }, [sessions]);

  return (
    <div
      ref={container}
      className="diff outline-none"
      tabIndex={0}
      onClick={(event) => clickSource(event, sessions)}
      onMouseMove={(event) => hoverSource(event, sessions)}
      onMouseLeave={() => leaveSource(sessions)}
      onKeyDown={(event) => keySource(event, sessions)}
    >
      {files.map((file, index) => {
        const id = diffDocumentId(file, index);
        return (
          <DiffFileView
            key={id}
            file={file}
            id={id}
            bare={bare}
            open={isOpen(file, id)}
            fold={fold}
            addon={addon}
            surface={surface}
          />
        );
      })}
    </div>
  );
}
