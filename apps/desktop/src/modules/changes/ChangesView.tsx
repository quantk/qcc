import { ChevronDownIcon, ListTreeIcon, RefreshCwIcon } from "lucide-react";
import { useMemo, useRef, useState } from "react";

import type { ChangedFile, Thread } from "../../api/protocol.gen";
import { readFiles } from "../../state/changes";
import { plural } from "../../util/format";
import { Button } from "@/components/ui/button";
import { ChangedFiles } from "./ChangedFiles";
import { ChangesDiff, type DiffHandle } from "./ChangesDiff";
import { useChangesFocus } from "./focus";
import { FileHeadActions } from "./FileHeadActions";
import { DeliverButtons } from "./DeliverButtons";
import { CommentsBar, ReviewBar, useReview } from "./review";
import { ScopePicker, nothingChanged, picking } from "./ScopePicker";
import { DiffStat } from "../../ui/kit";
import { useChanges } from "../../ui/kit/useChanges";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";

/** From this width of its own on, the list of files stands beside the diff. */
const WITH_LIST = "@max-[679px]/changes:hidden";
const WITH_LIST_FLEX = "hidden @min-[680px]/changes:flex";
const WITHOUT_LIST = "@min-[680px]/changes:hidden";

export function ChangesView({ thread }: { thread: Thread }) {
  const { reader, state, changes, error, loading, active, totals, reload, setScope } = useChanges(thread);
  const files = useMemo(() => readFiles(state), [state]);
  const order = useMemo(() => changes?.files.map((file) => file.path) ?? [], [changes]);
  const paths = useMemo(() => new Set(order), [order]);
  const review = useReview(thread, files, paths);
  const focus = useChangesFocus(thread.id);

  const diff = useRef<DiffHandle>(null);
  const [current, setCurrent] = useState<string | null>(null);
  const [listed, setListed] = useState(false);
  const actions = (path: string, changed: ChangedFile | undefined) => <FileHeadActions thread={thread} path={path} changed={changed} />;
  const count = changes && (
    <span className="whitespace-nowrap tabular-nums">
      {plural(changes.files.length, "file")}
      {changes.files.length > 0 && (
        <>
          {" "}
          <DiffStat {...totals} />
        </>
      )}
    </span>
  );
  const jump = (path: string) => diff.current?.jump(path);

  return (
    <div className="changes @container/changes">
      <div className="changes-head flex-wrap gap-1.5! px-3!">
        {/* Beside a narrow diff there is no room for the list: it opens over it. */}
        {changes && changes.files.length > 0 && (
          <Popover open={listed} onOpenChange={setListed}>
            <PopoverTrigger render={<Button variant="outline" size="sm" className={WITHOUT_LIST} title="Changed files" />}>
              <ListTreeIcon className="text-muted-foreground" />
              {count}
              <ChevronDownIcon />
            </PopoverTrigger>
            <PopoverContent align="start" className="max-h-[min(480px,60vh)] w-80 max-w-[calc(100vw-2rem)] gap-0 overflow-y-auto p-0 pt-1">
              <ChangedFiles
                changes={changes}
                current={current}
                open={(path) => {
                  setListed(false);
                  jump(path);
                }}
                actions={actions}
              />
            </PopoverContent>
          </Popover>
        )}
        {picking(state) && <ScopePicker scope={state.scope} revisions={state.revisions} pick={setScope} />}
        {changes ? (
          <span className={cn("min-w-0 truncate text-muted-foreground", changes.files.length > 0 && WITH_LIST)}>
            {changes.branch && (
              <>
                on <code title={changes.branch}>{changes.branch}</code>
              </>
            )}
            {changes.base && state.scope.kind === "all" && (
              <>
                {" "}
                since <code title={changes.base}>{changes.base.slice(0, 10)}</code>
              </>
            )}
          </span>
        ) : (
          <span>{loading ? "Reading changes…" : ""}</span>
        )}
        <Button variant="ghost" size="icon-sm" className="text-muted-foreground" title="Read the changes again" aria-label="Refresh" disabled={loading} onClick={reload}>
          <RefreshCwIcon className={loading ? "animate-spin" : undefined} />
        </Button>
        <span className="flex-1" />
        {/* Only work in an environment has somewhere to go back to; someone else's change is not the user's work. */}
        {thread.environment && !thread.review && (
          <DeliverButtons thread={thread} disabled={active || !changes?.files.length} done={reload} />
        )}
      </div>
      {error && <div className="notice error">{error}</div>}
      {changes && (
        <div className="flex min-h-0 flex-1">
          {changes.files.length > 0 && (
            <nav aria-label="Changed files" className={cn("w-60 flex-none flex-col border-r bg-muted @min-[1000px]/changes:w-72", WITH_LIST_FLEX)}>
              <div className="flex-none px-3 py-2 text-sm text-muted-foreground">{count}</div>
              <div className="min-h-0 flex-1 overflow-y-auto">
                <ChangedFiles changes={changes} current={current} open={jump} actions={actions} />
              </div>
            </nav>
          )}
          <div className="flex min-w-0 flex-1 flex-col">
            <ChangesDiff
              key={thread.id}
              thread={thread}
              reader={reader}
              state={state}
              review={review}
              fileActions={actions}
              focus={focus}
              inset={12}
              handle={diff}
              onCurrent={setCurrent}
              bar={(go) => <CommentsBar thread={thread} review={review} paths={order} go={go} />}
              lead={
                <div className="flex flex-col gap-3 empty:hidden">
                  {changes.files.length === 0 && <p className="hint">{nothingChanged(state)}</p>}
                  <ReviewBar thread={thread} review={review} />
                </div>
              }
            />
          </div>
        </div>
      )}
    </div>
  );
}
