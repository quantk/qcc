// A 3D model of a thread's files: a still picture in the timeline and in the file's tab,
// turned around in a dialog on a click.

import { Rotate3dIcon } from "lucide-react";
import { useEffect, useState } from "react";

import { fileName } from "../../state/attachments";
import { AS_IT_IS_NOW, Absent, modelBox, useSeen } from "./mediaParts";
import { showModel } from "./ModelViewer";
import { aboutModel } from "./model3d/modelFile";
import { type Still, drawStill, keptStill } from "./model3d/stills";

type Props = {
  threadId: string;
  path: string;
  /** A change looks at the file again, which may have been written anew. */
  revision: unknown;
  alt?: string;
  /** Fills the file's tab instead of a box of the reply's height. */
  fill?: boolean;
  onSize?: (size: number) => void;
};

/** In pixels, of the proportions of the box in a reply. */
const REPLY = { width: 640, height: 480 };
const TAB = { width: 1280, height: 960 };

function useStill({ threadId, path, revision, fill, onSize }: Props, wanted: boolean): Still | null {
  const [still, setStill] = useState<Still | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    let cancel = () => {};
    const size = fill ? TAB : REPLY;
    aboutModel(threadId, path).then(
      (about) => {
        if (!current) return;
        onSize?.(about.size);
        const key = `${threadId}\0${path}\0${size.width}`;
        const kept = keptStill(key, about);
        if (kept) return setStill(kept);
        cancel = drawStill(key, { threadId, path, about, ...size }, (drawn) => current && setStill(drawn));
      },
      () => current && setStill({ reason: "the file cannot be read; it may be gone" }),
    );
    return () => {
      current = false;
      cancel();
    };
  }, [threadId, path, revision, wanted, fill]);
  return still;
}

export function FileModel(props: Props) {
  const { threadId, path, fill } = props;
  const [seen, ref] = useSeen();
  const still = useStill(props, seen);
  const hint = `${path}\n${AS_IT_IS_NOW}`;
  if (still && "reason" in still) return <Absent what="Model" reason={still.reason} hint={hint} />;
  const name = props.alt || fileName(path);
  return (
    <span ref={ref} className={modelBox(fill)}>
      {still ? (
        <button
          type="button"
          data-slot="model"
          className="relative block size-full cursor-zoom-in overflow-hidden rounded-md border bg-muted/40 p-0"
          aria-label={`Turn ${name}`}
          title={hint}
          onClick={() => showModel(threadId, path)}
        >
          <img src={still.url} alt={name} draggable={false} className="size-full object-contain" />
          <span className="absolute bottom-1 left-1 flex max-w-[calc(100%-0.5rem)] items-center gap-1 rounded-xs border bg-background/85 px-1.5 py-0.5 text-meta text-muted-foreground">
            <Rotate3dIcon className="size-3 flex-none" />
            <span className="truncate">{fileName(path)}</span>
          </span>
        </button>
      ) : (
        <span className="flex size-full items-center justify-center rounded-md border bg-muted/40 text-meta text-muted-foreground">
          {seen ? "Drawing the model…" : ""}
        </span>
      )}
    </span>
  );
}
