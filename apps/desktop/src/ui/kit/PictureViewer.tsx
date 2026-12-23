import { FileTextIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import { Button } from "@/components/ui/button";
import { fileName } from "../../state/attachments";
import { ui, useUi } from "../registry";
import { FILE_TAB, openFile } from "./FileLinks";
import { usePicture } from "./usePicture";
import { type Drawing, ZoomViewer } from "./ZoomViewer";

function picture(holder: HTMLElement): Drawing | null {
  const element = holder.querySelector("img");
  if (!element || !element.complete) return null;
  // An SVG may have no size of its own.
  const size = { width: element.naturalWidth || 800, height: element.naturalHeight || 600 };
  return { element, size };
}

function PictureViewer(props: {
  title: string;
  url: string | null;
  note?: string;
  actions?: ReactNode;
  problem?: string | null;
  close: () => void;
}) {
  const [loaded, setLoaded] = useState<string | null>(null);
  return (
    <ZoomViewer
      title={props.title}
      note={props.note}
      actions={props.actions}
      problem={props.problem && <p className="p-3 text-xs text-muted-foreground">{props.problem}</p>}
      revision={loaded}
      drawing={picture}
      close={props.close}
    >
      {props.url && (
        <img
          src={props.url}
          alt={props.title}
          className="block"
          draggable={false}
          onLoad={() => setLoaded(props.url)}
        />
      )}
    </ZoomViewer>
  );
}

function FilePictureViewer(props: { threadId: string; path: string; stamp: number; close: () => void }) {
  const { threadId, path, close } = props;
  const read = usePicture(threadId, path, props.stamp, true);
  const openable = useUi((snapshot) => snapshot.tabKinds.has(FILE_TAB));
  return (
    <PictureViewer
      title={fileName(path)}
      note="The file as it is now"
      url={read?.state === "shown" ? read.url : null}
      problem={read?.state === "absent" ? `Picture not shown: ${read.reason}.` : null}
      close={close}
      actions={
        openable && (
          <Button
            variant="ghost"
            size="sm"
            title={`Open ${path}`}
            onClick={() => {
              close();
              openFile(threadId, { path });
            }}
          >
            <FileTextIcon /> Open file
          </Button>
        )
      }
    />
  );
}

/** The viewer is the app's dialog: the timeline drops the rows that scroll out of view. */
export function showPicture(title: string, url: string): void {
  ui.showDialog(({ close }) => <PictureViewer title={title} url={url} close={close} />);
}

export function showFilePicture(threadId: string, path: string, stamp: number): void {
  ui.showDialog(({ close }) => <FilePictureViewer threadId={threadId} path={path} stamp={stamp} close={close} />);
}
