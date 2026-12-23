import { ChevronDownIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import type { Item, Thread } from "../../api/protocol.gen";
import { changesShown } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { type EditedFile, type TurnSummary, turnSummary } from "../../state/turnSummary";
import { ui } from "../../ui/registry";
import { plural, relativePath } from "../../util/format";
import { DiffStat } from "../../ui/kit";
import { DIFF_TAB } from "../changes/FileHeadActions";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";

/** Longer lists are read in the Changes tab. */
const LISTED = 12;

const COUNTED =
  "Counted from the file edits reported in this turn: a change made by a shell command may be missing. " +
  "Lines are summed over every edit, so they can differ from the net diff.";

function openChanges(threadId: string) {
  const app = store();
  app.showTab(threadId, "changes");
  if (app.getState().selected !== threadId) app.select(threadId);
}

function FileList({ thread, files, close }: { thread: Thread; files: readonly EditedFile[]; close: () => void }) {
  const openable = useApp((state) => changesShown(thread, state.allPlugins));
  return (
    <ul className="flex flex-col">
      {files.map((file) => {
        const path = relativePath(file.path, thread.cwd);
        return (
          <li key={file.path}>
            <Button
              variant="ghost"
              size="xs"
              className="w-full justify-between gap-3 font-normal"
              // A diff of changes covers only the thread's own directory.
              disabled={!openable || path.startsWith("/")}
              title={file.path}
              onClick={() => {
                close();
                ui.openTab(thread.id, { kind: DIFF_TAB, params: { path } });
              }}
            >
              <span className="min-w-0 truncate [direction:rtl]">
                <bdi>{path}</bdi>
              </span>
              {file.lines && <DiffStat {...file.lines} />}
            </Button>
          </li>
        );
      })}
    </ul>
  );
}

function Files({ thread, summary }: { thread: Thread; summary: TurnSummary }) {
  const openable = useApp((state) => changesShown(thread, state.allPlugins));
  const [open, setOpen] = useState(false);
  const { files, lines } = summary;
  const label = (
    <>
      {plural(files.length, "file")} edited
      {lines && <DiffStat {...lines} />}
    </>
  );
  const hint = lines ? COUNTED : `${COUNTED} Some edits came without a diff, so no total is shown.`;
  return (
    <span className="inline-flex items-center gap-0.5">
      {openable ? (
        <Button
          variant="link"
          size="xs"
          className="h-auto gap-1.5 px-0 text-xs font-normal text-muted-foreground hover:text-foreground"
          title={`Open Changes. ${hint}`}
          onClick={() => openChanges(thread.id)}
        >
          {label}
        </Button>
      ) : (
        <span className="inline-flex items-center gap-1.5" title={hint}>
          {label}
        </span>
      )}
      {files.length <= LISTED && (
        <Popover open={open} onOpenChange={setOpen}>
          <PopoverTrigger
            render={
              <Button
                variant="ghost"
                size="icon-xs"
                className="size-5 text-muted-foreground hover:text-foreground"
                aria-label="Files edited in this turn"
              />
            }
          >
            <ChevronDownIcon />
          </PopoverTrigger>
          <PopoverContent align="start" className="w-auto max-w-[min(32rem,90vw)] min-w-64 gap-0 p-1">
            <FileList thread={thread} files={files} close={() => setOpen(false)} />
          </PopoverContent>
        </Popover>
      )}
    </span>
  );
}

export function TurnSummaryLine({ item, thread }: { item: Item; thread: Thread }) {
  // The same object until the turn's own items change, so a streaming turn redraws nothing here.
  const summary = useApp((state) => {
    const timeline = state.timelines[thread.id];
    return timeline ? turnSummary(timeline, item.id, thread.cwd) : null;
  });
  if (!summary) return null;
  const { files, commits, tests } = summary;
  const parts: ReactNode[] = [];
  if (files.length > 0) parts.push(<Files key="files" thread={thread} summary={summary} />);
  if (tests) {
    parts.push(
      <span
        key="tests"
        className={tests.outcome === "failed" ? "text-destructive" : undefined}
        title={
          tests.beforeLastEdit
            ? "The last test run of this turn; files were edited after it"
            : "The last test run of this turn"
        }
      >
        tests {tests.outcome}
        {tests.beforeLastEdit && " before the last edit"}
      </span>,
    );
  }
  if (commits.length > 0) {
    parts.push(
      <span key="commits" className="inline-flex flex-wrap items-center gap-1">
        {commits.length === 1 ? "commit" : "commits"}
        {commits.map((commit) => (
          <code key={commit.hash} className="font-mono" title={commit.subject}>
            {commit.hash}
          </code>
        ))}
      </span>,
    );
  }
  return (
    <div
      className="mt-0.5 flex flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground tabular-nums"
      aria-label="Turn summary"
    >
      {parts.map((part, index) => (
        <span key={index} className="inline-flex items-center gap-1.5">
          {index > 0 && <span aria-hidden>·</span>}
          {part}
        </span>
      ))}
    </div>
  );
}
