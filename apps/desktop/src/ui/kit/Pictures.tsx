// Pictures in the timeline and in markdown: thumbnails in boxes of a fixed height, so
// that reading them moves nothing, loaded once they come into view.

import { ImageOffIcon } from "lucide-react";
import { createContext, useContext, useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { fileName } from "../../state/attachments";
import { toThreadPath } from "../../state/filePaths";
import { type ImageSource, imageSource, isImagePath, stripPictures } from "../../state/images";
import { useFileScope } from "./FileLinks";
import { openExternal } from "./openExternal";
import { showFilePicture, showPicture } from "./PictureViewer";
import { useRemembered } from "./Remembered";
import { usePicture } from "./usePicture";

/** The daemon's time of the entry whose pictures are drawn: a later one reads a file again. */
export const PictureStamp = createContext(0);

const AS_IT_IS_NOW = "The file as it is now, which may differ from what the agent saw.";

/** `read` and `reply` set the height of the box; `strip` is a tile of a fixed size. */
type Size = "read" | "reply" | "strip";

const BOX: Record<Size, string> = { read: "h-40", reply: "h-60", strip: "h-14 w-20" };
const PICTURE: Record<Size, string> = {
  read: "max-h-40 max-w-full",
  reply: "max-h-60 max-w-full",
  strip: "size-full",
};

/** True from the first time the element is on screen. */
function useSeen(): [boolean, (element: Element | null) => void] {
  const [element, setElement] = useState<Element | null>(null);
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    if (!element || seen) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) setSeen(true);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [element, seen]);
  return [seen, setElement];
}

function Absent({ size, reason, hint }: { size: Size; reason: string; hint: string }) {
  const text = `Picture not shown: ${reason}.`;
  if (size === "strip") {
    return (
      <span
        className="flex h-14 w-20 items-center justify-center rounded-md border bg-muted/40 text-muted-foreground"
        role="img"
        aria-label={text}
        title={`${hint}\n${text}`}
      >
        <ImageOffIcon className="size-4" />
      </span>
    );
  }
  return (
    <span className="block text-xs text-muted-foreground" title={hint}>
      {text}
    </span>
  );
}

/** `url` null: not read yet. Without `open` a click is left to what is around. */
function Frame(props: {
  size: Size;
  url: string | null;
  alt: string;
  hint: string;
  /** As tall as the picture: for one that is there at once. */
  fit?: boolean;
  open?: () => void;
}) {
  const { size, url, open } = props;
  const [broken, setBroken] = useState<string | null>(null);
  if (url !== null && broken === url) return <Absent size={size} reason="it cannot be drawn" hint={props.hint} />;
  const image = url !== null && (
    <img
      src={url}
      alt={props.alt}
      draggable={false}
      className={cn("rounded-md border object-contain", PICTURE[size])}
      onError={() => setBroken(url)}
    />
  );
  return (
    <span className={cn("flex items-start", !props.fit && BOX[size])} title={props.hint}>
      {url === null ? (
        <span className={cn("block rounded-md border bg-muted/40", size === "strip" ? "size-full" : "h-full w-56")} />
      ) : open ? (
        <button
          type="button"
          data-slot="picture"
          className={cn("flex max-w-full cursor-zoom-in p-0", size === "strip" && "size-full")}
          aria-label={`Show ${props.alt}`}
          onClick={open}
        >
          {image}
        </button>
      ) : (
        image
      )}
    </span>
  );
}

/** A picture of a file; `path` as the daemon takes it. `ready` false only holds its place. */
export function FilePicture(props: {
  threadId: string;
  path: string;
  stamp: number;
  size: Size;
  alt?: string;
  ready?: boolean;
  inert?: boolean;
}) {
  const { threadId, path, stamp, size } = props;
  const ready = props.ready ?? true;
  const [seen, ref] = useSeen();
  const picture = usePicture(threadId, path, stamp, seen && ready);
  const hint = `${path}\n${AS_IT_IS_NOW}`;
  // While the agent is still at it, a copy kept from before is not this read's.
  const shown = ready ? picture : null;
  return (
    <span ref={ref} className="block min-w-0">
      {shown?.state === "absent" ? (
        <Absent size={size} reason={shown.reason} hint={hint} />
      ) : (
        <Frame
          size={size}
          url={shown?.url ?? null}
          alt={props.alt || fileName(path)}
          hint={hint}
          open={props.inert ? undefined : () => showFilePicture(threadId, path, stamp)}
        />
      )}
    </span>
  );
}

/** The picture under a line that says the agent read a file, when the file is one. */
export function ReadPicture({ path, stamp, ready }: { path: string; stamp: number; ready: boolean }) {
  const scope = useFileScope();
  const file = scope && isImagePath(path) ? toThreadPath(path, scope.roots) : null;
  if (!scope || file === null) return null;
  return (
    <span className="mt-1 block pl-6">
      <FilePicture key={file} threadId={scope.threadId} path={file} stamp={stamp} size="read" ready={ready} />
    </span>
  );
}

/** How many tiles a folded run of steps shows before it is asked for the rest. */
const STRIP = 5;

/** The pictures read by steps folded into one line, one tile per file. */
export function PictureStrip({ reads }: { reads: readonly { path: string; stamp: number }[] }) {
  const scope = useFileScope();
  const [all, setAll] = useRemembered("pictures-all", false);
  if (!scope) return null;
  const files = stripPictures(reads, scope.roots);
  if (files.length === 0) return null;
  // The last read are the ones the agent went on from.
  const shown = all ? files : files.slice(-STRIP);
  return (
    <div className="mt-1 flex flex-wrap items-center gap-2 pl-6" aria-label="Pictures read">
      {shown.length < files.length && (
        <Button variant="ghost" size="xs" onClick={() => setAll(true)}>
          +{files.length - shown.length} earlier
        </Button>
      )}
      {shown.map(({ path, stamp }) => (
        <FilePicture key={path} threadId={scope.threadId} path={path} stamp={stamp} size="strip" />
      ))}
    </div>
  );
}

function ExternalImage(props: { source: Extract<ImageSource, { kind: "external" }>; alt: string; inLink: boolean }) {
  const { href } = props.source;
  const label = `[image: ${props.alt || href || "not shown"}]`;
  if (props.inLink || !href) return <span className="md-image">{label}</span>;
  return (
    <span className="md-image">
      {label}{" "}
      <a
        href={href}
        title={href}
        onClick={(event) => {
          event.preventDefault();
          openExternal(href);
        }}
      >
        {href.length > 80 ? `${href.slice(0, 80)}…` : href}
      </a>
    </span>
  );
}

/** A picture of markdown. Inside a link it is only drawn: the click is the link's. */
export function MarkdownImage({ src, alt, inLink }: { src: string; alt: string; inLink: boolean }) {
  const scope = useFileScope();
  const stamp = useContext(PictureStamp);
  const source = imageSource(src);
  switch (source.kind) {
    case "external":
      return <ExternalImage source={source} alt={alt} inLink={inLink} />;
    case "data":
      return (
        <span className="block">
          <Frame
            size="reply"
            fit
            url={source.url}
            alt={alt || "picture"}
            hint={alt}
            open={inLink ? undefined : () => showPicture(alt || "Picture", source.url)}
          />
        </span>
      );
    case "local": {
      if (!scope) return <span className="md-image">[image: {alt || src}]</span>;
      const path = toThreadPath(source.path, scope.roots);
      if (path === null) return <Absent size="reply" reason="the path names no file" hint={source.path} />;
      return (
        <FilePicture key={path} threadId={scope.threadId} path={path} stamp={stamp} size="reply" alt={alt} inert={inLink} />
      );
    }
  }
}
