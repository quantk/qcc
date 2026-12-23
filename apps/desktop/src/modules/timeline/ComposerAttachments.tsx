// Composer attachments survive switching threads until sent, like the text.

import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState } from "react";

import { native } from "../../api/platform";
import type { Attachment, NewAttachment } from "../../api/protocol.gen";
import {
  type DraftAttachment,
  dataUrl,
  fromAttachment,
  fromFile,
  filePaths,
  fromPath,
  isPicture,
  problem,
  toNewAttachment,
} from "../../state/attachments";
import { AttachmentTile, showPicture } from "../../ui/kit";

const drafts = new Map<string, readonly DraftAttachment[]>();
/** Guards against a second click opening another file dialog. */
let picking = false;
/**
 * The browser's own file picker, for a page without the app's backend: the files are read
 * here and sent as their bytes. Null when nothing was picked.
 */
function pickInBrowser(): Promise<File[] | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = true;
    input.addEventListener("change", () => resolve(input.files ? Array.from(input.files) : null));
    input.addEventListener("cancel", () => resolve(null));
    input.click();
  });
}

/**
 * The fields listening for files dropped on the window, the last mounted on top: a dialog's
 * field above the composer takes a drop alone.
 */
const dropTargets: symbol[] = [];

/** Kept while the app runs. */
const previews = new Map<string, string | null>();

async function preview(draft: DraftAttachment): Promise<string | null> {
  if (!isPicture(draft.mime)) return null;
  if ("data" in draft.source) return dataUrl(draft.mime, draft.source.data);
  try {
    const data = await invoke<string | null>("attachment_preview", { path: draft.source.path });
    return data ? dataUrl(draft.mime, data) : null;
  } catch {
    return null;
  }
}

export type ComposerAttachments = {
  attachments: readonly DraftAttachment[];
  /** Missing while one is read. */
  previews: ReadonlyMap<string, string | null>;
  dragging: boolean;
  ready: boolean;
  pick: () => Promise<void>;
  /** True if the paste had files and is handled. */
  paste: (data: DataTransfer) => boolean;
  remove: (key: string) => void;
  restore: (attachments: readonly Attachment[]) => void;
  /** Also forgets them, once the message is taken. */
  outgoing: () => NewAttachment[];
  clear: () => void;
};

export function useComposerAttachments(threadId: string): ComposerAttachments {
  const [attachments, setAttachments] = useState<readonly DraftAttachment[]>(() => drafts.get(threadId) ?? []);
  const [shownPreviews, setPreviews] = useState<ReadonlyMap<string, string | null>>(() => new Map(previews));
  const [dragging, setDragging] = useState(false);

  // The composer stays mounted across threads.
  useEffect(() => setAttachments(drafts.get(threadId) ?? []), [threadId]);

  const add = useCallback(
    (added: readonly DraftAttachment[]) => {
      if (added.length === 0) return;
      setAttachments((current) => {
        const next = [...current, ...added];
        drafts.set(threadId, next);
        return next;
      });
      for (const draft of added) {
        void preview(draft).then((url) => {
          previews.set(draft.key, url);
          setPreviews(new Map(previews));
        });
      }
    },
    [threadId],
  );

  useEffect(() => {
    if (!native) return;
    let stop: (() => void) | undefined;
    let live = true;
    const me = Symbol();
    dropTargets.push(me);
    try {
      void getCurrentWebview()
        .onDragDropEvent(({ payload }) => {
          if (dropTargets.at(-1) !== me) return;
          if (payload.type === "enter" || payload.type === "over") setDragging(true);
          else setDragging(false);
          if (payload.type === "drop") add(payload.paths.map(fromPath));
        })
        .then((unlisten) => {
          if (live) stop = unlisten;
          else unlisten();
        })
        .catch(() => {});
    } catch {
      // Outside the app's window there is nothing to drop on.
    }
    return () => {
      live = false;
      stop?.();
      dropTargets.splice(dropTargets.indexOf(me), 1);
    };
  }, [add]);

  const set = (next: readonly DraftAttachment[]) => {
    drafts.set(threadId, next);
    setAttachments(next);
  };

  return {
    attachments,
    previews: shownPreviews,
    dragging,
    ready: attachments.every((draft) => problem(draft) === null),
    pick: async () => {
      if (picking) return;
      picking = true;
      try {
        if (native) {
          const picked = await open({ multiple: true, directory: false, title: "Attach files" });
          if (picked !== null) add((Array.isArray(picked) ? picked : [picked]).map(fromPath));
        } else {
          const files = await pickInBrowser();
          if (files) add(await Promise.all(files.map(fromFile)));
        }
      } finally {
        picking = false;
      }
    },
    paste: (data) => {
      const files = Array.from(data.files);
      if (files.length > 0) {
        void Promise.all(files.map(fromFile)).then(add);
        return true;
      }
      const paths = filePaths(data.getData("text/uri-list"));
      if (paths.length > 0) {
        add(paths.map(fromPath));
        return true;
      }
      return false;
    },
    remove: (key) => set(attachments.filter((draft) => draft.key !== key)),
    restore: (restored) => add(restored.map(fromAttachment)),
    outgoing: () => attachments.map(toNewAttachment),
    clear: () => set([]),
  };
}

export function ComposerAttachmentList({ state }: { state: ComposerAttachments }) {
  return (
    <div className="flex w-full flex-wrap gap-2" aria-label="Attachments">
      {state.attachments.map((draft) => {
        const url = state.previews.get(draft.key);
        return (
          <AttachmentTile
            key={draft.key}
            name={draft.name}
            mime={draft.mime}
            size={draft.size}
            path={"path" in draft.source ? draft.source.path : undefined}
            url={isPicture(draft.mime) && url ? url : undefined}
            problem={problem(draft)}
            onOpen={url ? () => showPicture(draft.name || "Pasted image", url) : undefined}
            onRemove={() => state.remove(draft.key)}
          />
        );
      })}
    </div>
  );
}
