// A click on a usage opens the file there, with the word marked as if clicked in it.

import { CaseSensitiveIcon, ChevronRightIcon, RefreshCwIcon, SearchIcon, WholeWordIcon } from "lucide-react";
import { memo, useEffect, useMemo, useState } from "react";

import type { Thread, ThreadSearchResult } from "../../api/protocol.gen";
import { languageOfPath } from "../../state/languages";
import { settledEdits } from "../../state/stats";
import { store, useApp } from "../../state/store";
import { FILE_TAB } from "../../ui/kit";
import { CodeText, type CodeToken } from "../../ui/kit/SourceCode";
import { type SourceDecoration, type TabProps, ui } from "../../ui/registry";
import { errorMessage } from "../../util/format";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { loadHighlighter } from "@/lib/highlighter";
import {
  FIRST_LIMIT,
  type UsageFile,
  type UsageLine,
  type UsagesTabParams,
  USAGES_TAB,
  groupUsages,
  moreLimit,
  usagesSummary,
} from "./usages";

/** Larger files' rows are shown plain: highlighting would stall the window. */
const HIGHLIGHT_UP_TO = 1000;

type Search =
  | { state: "searching"; previous?: ThreadSearchResult }
  | { state: "failed"; error: string }
  | { state: "found"; result: ThreadSearchResult };

/** Re-run when the agent settles an edit or ends a turn, and on `again`; old results stay meanwhile. */
function useSearch(thread: Thread, params: UsagesTabParams) {
  const { word, wholeWord = true, caseSensitive = true, limit = FIRST_LIMIT } = params;
  const [search, setSearch] = useState<Search>({ state: "searching" });
  const [asked, setAsked] = useState(0);
  const entries = useApp((app) => app.timelines[thread.id]?.entries);
  const edits = useMemo(() => settledEdits(entries ?? []), [entries]);
  const moment = thread.status === "active" ? `working:${edits}` : `still:${thread.last_seq}`;

  useEffect(() => {
    let current = true;
    setSearch((before) => ({
      state: "searching",
      previous: before.state === "found" ? before.result : before.state === "searching" ? before.previous : undefined,
    }));
    store()
      .api.call("thread.search", {
        thread_id: thread.id,
        query: word,
        whole_word: wholeWord,
        case_sensitive: caseSensitive,
        limit,
      })
      .then(
        (result) => current && setSearch({ state: "found", result }),
        (error: unknown) => current && setSearch({ state: "failed", error: errorMessage(error) }),
      );
    return () => {
      current = false;
    };
  }, [thread.id, word, wholeWord, caseSensitive, limit, moment, asked]);

  return { search, again: () => setAsked((count) => count + 1) };
}

export function usagesTitle({ word }: UsagesTabParams): string {
  return `Usages: ${word}`;
}

export function UsagesTab({ thread, params }: TabProps<UsagesTabParams>) {
  const { word, from, wholeWord = true, caseSensitive = true, limit = FIRST_LIMIT } = params;
  const { search, again } = useSearch(thread, params);
  const result = search.state === "found" ? search.result : search.state === "searching" ? search.previous : undefined;
  const files = useMemo(() => (result ? groupUsages(result.matches, from) : []), [result, from]);
  const incomplete = result?.incomplete ?? false;
  const more = moreLimit(limit);
  // The switches live in the tab's params, so the tab comes back as it was left.
  const set = (patch: Partial<UsagesTabParams>) =>
    ui.openTab(thread.id, { kind: USAGES_TAB, params: { ...params, ...patch } }, { record: false });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-none items-center gap-1.5 border-b bg-muted py-1 pr-2 pl-4 text-sm">
        <SearchIcon className="size-3.5 flex-none text-muted-foreground" />
        <span className="min-w-0 truncate font-[family-name:var(--mono)]" title={word}>
          {word}
        </span>
        {result && (
          <span className="flex-none text-xs text-muted-foreground tabular-nums">
            {usagesSummary(result.matches.length, files.length, incomplete)}
          </span>
        )}
        <span className="flex-1" />
        <Button
          variant="ghost"
          size="icon-xs"
          aria-pressed={wholeWord}
          className="text-muted-foreground aria-pressed:bg-background aria-pressed:text-foreground"
          title="Whole word"
          aria-label="Whole word"
          onClick={() => set({ wholeWord: !wholeWord, limit: undefined })}
        >
          <WholeWordIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-pressed={caseSensitive}
          className="text-muted-foreground aria-pressed:bg-background aria-pressed:text-foreground"
          title="Match case"
          aria-label="Match case"
          onClick={() => set({ caseSensitive: !caseSensitive, limit: undefined })}
        >
          <CaseSensitiveIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          disabled={search.state === "searching"}
          title="Search again"
          onClick={again}
        >
          <RefreshCwIcon className={search.state === "searching" ? "animate-spin" : undefined} />
        </Button>
      </div>
      {search.state === "failed" ? (
        <div className="notice error m-3">{search.error}</div>
      ) : !result ? (
        <p className="p-4 text-sm text-muted-foreground">Searching…</p>
      ) : (
        <div className="min-h-0 flex-1 overflow-auto p-3">
          {files.length === 0 ? (
            <p className="text-sm text-muted-foreground">“{word}” stands nowhere in the thread's files.</p>
          ) : (
            files.map((file) => <UsageFileView key={file.path} thread={thread} file={file} current={file.path === from} />)
          )}
          {incomplete && (
            <div className="mt-2 flex items-center gap-2 text-sm text-muted-foreground">
              <span>
                The search stopped early: there are more than {result.matches.length}.
                {more === null && " That is the most one search shows."}
              </span>
              {more !== null && (
                <Button variant="outline" size="xs" onClick={() => set({ limit: more })}>
                  Search for more
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** One line at a time: the lines are apart in the file, and some are cut. */
function useLineTokens(lines: readonly UsageLine[], language: string | null): CodeToken[][] | null {
  const wanted = lines.length > HIGHLIGHT_UP_TO ? null : language;
  const [highlighter, setHighlighter] = useState<{ language: string; value: Highlighter } | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let stale = false;
    loadHighlighter(wanted)
      .then((value) => {
        if (!stale && value) setHighlighter({ language: wanted, value });
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [wanted]);
  const loaded = highlighter && highlighter.language === wanted ? highlighter.value : null;
  return useMemo(
    () => (loaded ? lines.map((line) => loaded.tokens(line.text)[0] ?? []) : null),
    [loaded, lines],
  );
}

type Highlighter = NonNullable<Awaited<ReturnType<typeof loadHighlighter>>>;

const UsageFileView = memo(function UsageFileView({
  thread,
  file,
  current,
}: {
  thread: Thread;
  file: UsageFile;
  current: boolean;
}) {
  const [open, setOpen] = useState(true);
  const tokens = useLineTokens(file.lines, open ? languageOfPath(file.path) : null);
  const width = String(file.lines[file.lines.length - 1]?.line ?? 0).length;
  const go = (line: UsageLine) =>
    ui.openTab(thread.id, { kind: FILE_TAB, params: { path: file.path, line: line.line, column: line.column } });

  return (
    <Collapsible open={open} onOpenChange={setOpen} className="mb-2 overflow-hidden rounded-lg border">
      <CollapsibleTrigger className="group flex w-full cursor-pointer items-center gap-2 bg-[var(--panel)] px-2.5 py-[5px] text-left text-sm">
        <ChevronRightIcon className="size-3.5 flex-none text-muted-foreground transition-transform group-data-[panel-open]:rotate-90" />
        <span className="diff-path min-w-0 truncate" title={file.path}>
          {file.path}
        </span>
        {current && <span className="tag">this file</span>}
        <span className="ml-auto flex-none text-xs text-muted-foreground tabular-nums">{file.count}</span>
      </CollapsibleTrigger>
      <CollapsibleContent>
        <div className="border-t font-[family-name:var(--mono)] text-code">
          {file.lines.map((line, index) => (
            <Button
              key={`${line.line}:${line.column}`}
              variant="ghost"
              title={`Open ${file.path}:${line.line}:${line.column}`}
              className="flex h-5 w-full justify-start gap-0 rounded-none p-0 text-left font-[family-name:var(--mono)] text-code leading-5 font-normal whitespace-pre focus-visible:bg-muted focus-visible:ring-0 active:not-aria-[haspopup]:translate-y-0"
              onClick={() => go(line)}
            >
              <span
                className="flex-none pr-3 pl-3 text-right text-faint select-none"
                style={{ width: `${width + 3}ch` }}
              >
                {line.line}
              </span>
              <span className="min-w-0 overflow-hidden pr-6 text-ellipsis">
                <CodeText text={line.text} tokens={tokens?.[index]} decorations={marks(line)} />
              </span>
            </Button>
          ))}
        </div>
      </CollapsibleContent>
    </Collapsible>
  );
});

function marks(line: UsageLine): SourceDecoration[] {
  return line.spans.map((span) => ({ ...span, line: line.line, kind: "occurrence" }));
}
