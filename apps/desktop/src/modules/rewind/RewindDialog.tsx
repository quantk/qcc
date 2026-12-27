import { TriangleAlertIcon } from "lucide-react";
import { useEffect, useState } from "react";

import type { ChangeKind, ChangedFile, RewindPreview, Thread, TurnId } from "../../api/protocol.gen";
import { store, useApp } from "../../state/store";
import { foldSharing } from "./sharing";
import { ChangeKindMark } from "../../ui/kit/ChangeKindMark";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";

/** What happens to a file, from the files as they are now. */
const FATE: Record<ChangeKind, string> = {
  added: "comes back",
  modified: "is overwritten",
  deleted: "is deleted",
  untracked: "is overwritten",
};

function FileList({ files }: { files: readonly ChangedFile[] }) {
  return (
    <ul className="max-h-48 overflow-y-auto rounded-md border border-border py-1 text-compact" aria-label="Files that change">
      {files.map((file) => (
        <li key={file.path} className="flex items-center gap-2 px-2.5 py-0.5">
          <ChangeKindMark kind={file.kind} />
          <span className="min-w-0 flex-1 truncate font-mono" title={file.path}>
            {file.path}
          </span>
          <span className="flex-none text-muted-foreground">{FATE[file.kind]}</span>
        </li>
      ))}
    </ul>
  );
}

function plural(count: number, one: string, many = `${one}s`): string {
  return `${count} ${count === 1 ? one : many}`;
}

/** The files part of the dialog: the list, and what is and is not touched. */
function FilesPart(props: { preview: RewindPreview; undo: boolean }) {
  const { preview, undo } = props;
  if (preview.files_blocker) return <p className="text-compact text-muted-foreground">{preview.files_blocker}</p>;
  const checkpoint = preview.checkpoint?.slice(0, 12);
  return (
    <div className="grid gap-2 text-compact text-muted-foreground">
      {preview.files.length === 0 ? (
        <p>The files in {preview.cwd} are already as they were then: nothing changes.</p>
      ) : (
        <>
          <p>
            {plural(preview.files.length, "file")} in {preview.cwd} {preview.files.length === 1 ? "changes" : "change"}, from
            checkpoint {checkpoint}:
          </p>
          <FileList files={preview.files} />
        </>
      )}
      <p>
        {undo
          ? "The files as they are now are saved as a checkpoint first. "
          : "The files as they are now, your own edits since this reply included, are saved as a checkpoint first: Undo on the rewind mark puts them back. "}
        Files git ignores and anything outside the git checkout are left alone, and so are your branches, commits and
        staged changes.
      </p>
    </div>
  );
}

/**
 * Confirms a rewind to `turnId`, or with `undo`, the undoing of the latest rewind; shows which
 * files change before anything does.
 */
export function RewindDialog(props: { thread: Thread; turnId?: TurnId; undo?: boolean; close: () => void }) {
  const { thread, turnId, close } = props;
  const undo = props.undo ?? false;
  const threads = useApp((state) => state.threads);
  const [preview, setPreview] = useState<RewindPreview | null>(null);
  const [files, setFiles] = useState(true);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    // Asked with the files, so the list is there whichever way the box is ticked.
    void store()
      .rewindPreview({ thread_id: thread.id, turn_id: turnId ?? null, files: !undo, undo })
      .then((found) => {
        if (!current) return;
        setPreview(found);
        if (found.files_blocker) setFiles(false);
      });
    return () => {
      current = false;
    };
  }, [thread.id, turnId, undo]);
  const canFiles = preview !== null && !preview.files_blocker && preview.checkpoint != null;
  // Undoing puts the files back exactly when the rewind did.
  const withFiles = undo ? canFiles : files && canFiles;
  const rewind = async () => {
    setWorking(true);
    setError(null);
    const result = await store().rewind({ thread_id: thread.id, turn_id: turnId ?? null, files: withFiles, undo });
    setWorking(false);
    if ("error" in result) setError(result.error);
    else close();
  };
  const blocked = preview?.blocker ?? null;
  const later = preview?.later_turns ?? 0;
  const { shown: sharing, more: sharingMore } = foldSharing(preview?.sharing ?? []);
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{undo ? "Undo the rewind" : "Rewind the thread to here"}</DialogTitle>
          <DialogDescription>
            {undo
              ? `The agent knows again ${later === 1 ? "the turn" : `the ${later} turns`} the rewind to turn ${preview?.number ?? "…"} took away, and goes on from where it was.`
              : `The agent of this thread goes on from this reply: it forgets ${later === 1 ? "the turn" : `the ${later} turns`} after it, which ${later === 1 ? "stays" : "stay"} in the timeline, folded and marked as rewound. What the agent did outside its files — commands, commits, pushes, messages — stays done.`}
          </DialogDescription>
        </DialogHeader>
        {preview === null ? (
          <p className="text-compact text-muted-foreground">Looking at the files…</p>
        ) : blocked ? (
          <p className="text-sm text-destructive">{blocked}</p>
        ) : undo ? (
          canFiles || preview.files_blocker ? <FilesPart preview={preview} undo /> : null
        ) : (
          <label className="flex items-start gap-2.5 text-sm">
            <Checkbox
              checked={withFiles}
              disabled={!canFiles}
              onCheckedChange={(checked) => setFiles(checked)}
              className="mt-0.5"
              aria-label="Put the files back too"
            />
            <span className="grid min-w-0 flex-1 gap-1.5">
              Put the files back too, as they were after this reply
              <FilesPart preview={preview} undo={false} />
            </span>
          </label>
        )}
        {withFiles && sharing.length > 0 && (
          <div className="flex items-start gap-2 text-compact text-(--yellow)">
            <TriangleAlertIcon className="mt-0.5 size-3.5 flex-none" />
            <div className="grid min-w-0 gap-0.5">
              <p>Also in this checkout; their agents will find the files changed:</p>
              <ul className="grid gap-0.5" aria-label="Threads in the same checkout">
                {sharing.map((id) => (
                  <li key={id} className="min-w-0">
                    <button
                      type="button"
                      className="block max-w-full truncate text-left underline decoration-dotted underline-offset-2 hover:decoration-solid"
                      title={threads[id]?.title ?? id}
                      onClick={() => {
                        store().select(id);
                        close();
                      }}
                    >
                      {threads[id]?.title ?? id}
                    </button>
                  </li>
                ))}
                {sharingMore > 0 && <li>and {sharingMore} more</li>}
              </ul>
            </div>
          </div>
        )}
        {error && <p className="text-sm text-destructive">{error}</p>}
        <DialogFooter>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button
            variant={withFiles && (preview?.files.length ?? 0) > 0 ? "destructive" : "default"}
            disabled={working || preview === null || blocked !== null}
            onClick={() => void rewind()}
          >
            {working
              ? undo
                ? "Undoing…"
                : "Rewinding…"
              : undo
                ? withFiles
                  ? "Undo, with the files"
                  : "Undo"
                : withFiles
                  ? "Rewind, with the files"
                  : "Rewind the conversation"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
