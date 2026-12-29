import { FolderIcon } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef } from "react";

import type { ChangedFile, EnvironmentChanges } from "../../api/protocol.gen";
import { changedFolders } from "../../state/changedFolders";
import { onlyMoved, pathLabel } from "../../state/renames";
import { ChangeKindMark, DiffStat } from "../../ui/kit";
import { cn } from "@/lib/utils";

/** The changed files by folder, with how much changed in each; `current` is the one in view. */
export function ChangedFiles({
  changes,
  current,
  open,
  actions,
}: {
  changes: EnvironmentChanges;
  current: string | null;
  open: (path: string) => void;
  actions?: (path: string, file: ChangedFile) => ReactNode;
}) {
  const folders = useMemo(() => changedFolders(changes.files), [changes.files]);
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    list.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  }, [current]);
  return (
    <ul ref={list} className="changed-files flex flex-col pb-2 text-sm">
      {folders.map(({ folder, files }) => (
        <li key={folder} className="flex flex-col">
          {folders.length > 1 && folder !== "" && (
            <span className="flex items-center gap-1.5 px-3 pt-2 pb-0.5 text-xs text-muted-foreground" title={folder}>
              <FolderIcon className="size-3.5 flex-none" />
              {/* The end of a long path tells more than its start. */}
              <span className="min-w-0 truncate [direction:rtl]">
                <bdi>{folder}</bdi>
              </span>
            </span>
          )}
          <ul>
            {files.map(({ name, file }) => (
              <li
                key={file.path}
                className={cn("group/file relative flex items-center hover:bg-accent", current === file.path && "bg-accent")}
              >
                <button
                  type="button"
                  className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-none border-0 bg-transparent px-3 py-1 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset narrow:min-h-touch"
                  aria-current={current === file.path}
                  title={pathLabel(file)}
                  onClick={() => open(file.path)}
                >
                  <ChangeKindMark kind={file.kind} from={file.old_path} className="w-3 text-meta" />
                  <span className="min-w-0 flex-1 truncate font-mono text-code">{name}</span>
                  {file.additions != null && !onlyMoved(file) && (
                    <span className={cn("flex-none text-xs", actions && "group-hover/file:invisible group-has-[[data-slot=button]:focus-visible]/file:invisible")}>
                      <DiffStat additions={file.additions} deletions={file.deletions ?? 0} />
                    </span>
                  )}
                </button>
                {actions && (
                  <span className="absolute right-1.5 flex items-center opacity-0 group-hover/file:opacity-100 group-has-[[data-slot=button]:focus-visible]/file:opacity-100 narrow:hidden">
                    {actions(file.path, file)}
                  </span>
                )}
              </li>
            ))}
          </ul>
        </li>
      ))}
    </ul>
  );
}
