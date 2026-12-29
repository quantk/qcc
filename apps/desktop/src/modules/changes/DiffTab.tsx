import { FoldVerticalIcon, RefreshCwIcon, UnfoldVerticalIcon } from "lucide-react";
import { useEffect, useMemo } from "react";

import { isBinary } from "../../state/changes";
import { fileNow, onlyMoved, pathLabel } from "../../state/renames";
import type { TabProps } from "../../ui/registry";
import { ChangedPath, DiffStat, DiffView, diffDocument, diffDocumentId } from "../../ui/kit";
import { SourceStatusList } from "../../ui/kit/SourceCode";
import { useSourceSurface } from "../../ui/kit/sourceSessions";
import { Button } from "@/components/ui/button";
import { FileHeadActions } from "./FileHeadActions";
import { useChanges } from "../../ui/kit/useChanges";

export type DiffTabParams = { path: string };

/** Uses the Changes tab's reader, so it keeps up as the agent goes on editing the file. */
export function DiffTab({ thread, params }: TabProps<DiffTabParams>) {
  const { reader, state, changes, error, loading, reload } = useChanges(thread);
  // The file may have moved since the tab was opened.
  const changed = changes ? fileNow(changes.files, params) : undefined;
  const path = changed?.path ?? params.path;
  const onlyRenamed = changed !== undefined && onlyMoved(changed);
  const diff = state.diffs.get(path);
  const file = diff && (diff.state === "read" || diff.state === "reading") ? diff.file : undefined;
  const whole = state.full.has(path);
  const canShowWhole = changed?.kind === "modified" && !isBinary(changed) && !file?.binary && !onlyRenamed;
  // Its code is a source document here, so the decorators' status stands in this header.
  const id = file && diffDocumentId(file, 0);
  const documents = useMemo(() => (file && id && !file.binary ? [diffDocument(thread, file, id)] : []), [thread, file, id]);
  const surface = useSourceSurface(documents);

  // The reader reads the file when it is new or stale.
  useEffect(() => reader.want([path]), [reader, state, path]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-none items-center gap-2 border-b bg-muted py-1.5 pr-2 pl-4 text-sm">
        <span className="flex min-w-0 truncate" title={pathLabel(changed ?? { path })}>
          <ChangedPath file={changed ?? { path }} />
        </span>
        {!onlyRenamed && changed?.additions !== undefined && changed.additions !== null && (
          <DiffStat additions={changed.additions} deletions={changed.deletions ?? 0} />
        )}
        <span className="flex-1" />
        {id && <SourceStatusList status={surface.status(id)} />}
        <FileHeadActions thread={thread} path={path} changed={changed} diffTab={false} />
        {canShowWhole && (
          <Button
            variant="ghost"
            size="icon-xs"
            aria-pressed={whole}
            className="aria-pressed:bg-background"
            title={whole ? "Show only the changes" : "Show the whole file"}
            onClick={() => reader.setFull(path, !whole)}
          >
            {whole ? <FoldVerticalIcon /> : <UnfoldVerticalIcon />}
          </Button>
        )}
        <Button variant="ghost" size="icon-xs" disabled={loading} title="Read the changes again" onClick={reload}>
          <RefreshCwIcon className={loading ? "animate-spin" : undefined} />
        </Button>
      </div>
      {error && <div className="notice error m-3">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto p-3">
        {!changes ? (
          <p className="text-sm text-muted-foreground">{loading ? "Reading changes…" : ""}</p>
        ) : !changed ? (
          <p className="text-sm text-muted-foreground">This file has no changes now.</p>
        ) : isBinary(changed) ? (
          <p className="text-sm text-muted-foreground">A binary file: there is no diff to show.</p>
        ) : onlyRenamed ? (
          <p className="text-sm text-muted-foreground">Renamed without changes.</p>
        ) : diff?.state === "failed" ? (
          <div className="notice error">{diff.error}</div>
        ) : file ? (
          file.lines.length === 0 ? (
            <p className="text-sm text-muted-foreground">No change in the text (its mode, perhaps).</p>
          ) : (
            <DiffView files={[file]} thread={thread} bare surface={surface} />
          )
        ) : (
          <p className="text-sm text-muted-foreground">Reading the diff…</p>
        )}
      </div>
    </div>
  );
}
