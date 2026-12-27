// "Open in browser" for an HTML file of the thread's folder: the app serves the folder to the pages
// beside the thread, where the page's styles, scripts and files work, unlike in its preview.

import { GlobeIcon } from "lucide-react";
import { useMemo, useState } from "react";

import { placementOf } from "../../state/blocks";
import { isOutsideThread } from "../../state/filePaths";
import { leftOutOfPreview } from "../../state/htmlPreview";
import { store, useApp } from "../../state/store";
import { type FileContext, useUi } from "../../ui/registry";
import { errorMessage } from "../../util/format";
import { BROWSER_BLOCK, openFile } from "./pages";
import { Button } from "@/components/ui/button";

/** Hidden files and those outside the thread's folder are not served. */
export function offersFile({ thread, path }: Pick<FileContext, "thread" | "path">): boolean {
  return (
    !thread.archived && /\.html?$/i.test(path) && !isOutsideThread(path) && !path.split("/").some((name) => name.startsWith(".") && name !== ".")
  );
}

/** Whoever has hidden the browser has nowhere to open it in. */
function useBrowserShown(): boolean {
  const block = useUi((snapshot) => snapshot.blocks.find(({ id }) => id === BROWSER_BLOCK));
  const layout = useApp((app) => app.blockLayout);
  return block !== undefined && placementOf(block, layout).slot !== null;
}

function useOpen({ thread, path }: FileContext) {
  const [opening, setOpening] = useState(false);
  const open = () => {
    setOpening(true);
    openFile(thread.id, path)
      .catch((error: unknown) => store().showError(`Cannot open ${path} in the browser: ${errorMessage(error)}`))
      .finally(() => setOpening(false));
  };
  return { open, opening };
}

export function OpenFileButton(context: FileContext) {
  const { open, opening } = useOpen(context);
  if (!useBrowserShown()) return null;
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      title="Open in browser, with its styles, scripts and files"
      aria-label="Open in browser"
      disabled={opening}
      onClick={open}
    >
      <GlobeIcon />
    </Button>
  );
}

export function PreviewNote({ text, ...context }: FileContext & { text: string }) {
  const { open, opening } = useOpen(context);
  const shown = useBrowserShown();
  const { scripts, styles } = useMemo(() => leftOutOfPreview(text), [text]);
  if (!shown || (!scripts && !styles)) return null;
  const missing = [scripts && "scripts", styles && "linked stylesheets"].filter(Boolean).join(" or ");
  return (
    <div className="flex flex-none items-center gap-item border-b py-1 pr-2 pl-4 text-meta text-muted-foreground">
      <span className="min-w-0 flex-1">No {missing} in the preview.</span>
      <Button variant="outline" size="xs" disabled={opening} onClick={open}>
        <GlobeIcon /> Open in browser
      </Button>
    </div>
  );
}
