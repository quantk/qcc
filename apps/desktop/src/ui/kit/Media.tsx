// Videos and sounds of a thread's files, played by the engine's own players. Nothing is
// read before they are on screen, only what describes them before the user plays them, and
// nothing starts by itself.

import { Music2Icon } from "lucide-react";
import { type SyntheticEvent, useEffect, useState } from "react";

import { cn } from "@/lib/utils";
import { fileName } from "../../state/attachments";
import { mediaLink } from "./mediaLink";
import { AS_IT_IS_NOW, Absent, useSeen } from "./mediaParts";

type Props = {
  threadId: string;
  path: string;
  /** A change looks at the file again, which may have been written anew. */
  revision: unknown;
  alt?: string;
  /** Fills the file's tab instead of a box of the reply's height. */
  fill?: boolean;
  /** Told the size of the file once it is known. */
  onSize?: (size: number) => void;
};

type Source = {
  url: string | null;
  problem: string | null;
  fail: (event: SyntheticEvent<HTMLMediaElement>) => void;
  refuse: (reason: string) => void;
};

const UNPLAYABLE = "this format cannot be played here";

function useSource({ threadId, path, revision, onSize }: Props, wanted: boolean): Source {
  const [url, setUrl] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);
  const [broken, setBroken] = useState<{ url: string; reason: string } | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    mediaLink(threadId, path).then(
      (link) => {
        if (!current) return;
        setMissing(false);
        setUrl(link.url);
        onSize?.(link.size);
      },
      () => current && setMissing(true),
    );
    return () => {
      current = false;
    };
  }, [threadId, path, revision, wanted]);
  const refuse = (reason: string) => url && setBroken({ url, reason });
  return {
    url,
    refuse,
    problem: missing ? "the file cannot be read; it may be gone" : broken?.url === url ? (broken?.reason ?? null) : null,
    fail: (event) => {
      const network = event.currentTarget.error?.code === MediaError.MEDIA_ERR_NETWORK;
      refuse(network ? "the file could not be read to the end" : UNPLAYABLE);
    },
  };
}

/**
 * A timeline row that plays stays drawn out of view (`data-playing`), or scrolling would
 * stop it.
 */
const playing = {
  onPlay: (event: SyntheticEvent<HTMLMediaElement>) => event.currentTarget.setAttribute("data-playing", ""),
  onPause: (event: SyntheticEvent<HTMLMediaElement>) => event.currentTarget.removeAttribute("data-playing"),
};

export function FileVideo(props: Props) {
  const { path, fill } = props;
  const [seen, ref] = useSeen();
  const source = useSource(props, seen);
  const hint = `${path}\n${AS_IT_IS_NOW}`;
  if (source.problem) return <Absent what="Video" reason={source.problem} hint={hint} />;
  return (
    <span ref={ref} className={cn("block w-full", fill ? "h-full min-h-0" : "h-60 max-w-[26.75rem]")}>
      {source.url ? (
        <video
          src={source.url}
          controls
          preload="metadata"
          playsInline
          controlsList="nodownload noremoteplayback"
          disablePictureInPicture
          aria-label={props.alt || fileName(path)}
          title={hint}
          className="size-full rounded-md border bg-muted object-contain"
          onError={source.fail}
          // A codec the engine lacks may leave the sound playing under an empty frame.
          onLoadedMetadata={(event) => event.currentTarget.videoWidth === 0 && source.refuse(UNPLAYABLE)}
          {...playing}
        />
      ) : (
        <span className="block size-full rounded-md border bg-muted/40" />
      )}
    </span>
  );
}

export function FileSound(props: Props) {
  const { path } = props;
  const [seen, ref] = useSeen();
  const source = useSource(props, seen);
  const hint = `${path}\n${AS_IT_IS_NOW}`;
  if (source.problem) return <Absent what="Sound" reason={source.problem} hint={hint} />;
  return (
    <span ref={ref} className="flex h-10 w-full max-w-xl items-center gap-2 rounded-md border bg-muted/40 pr-1 pl-3">
      <Music2Icon className="size-4 flex-none text-muted-foreground" />
      <span className="min-w-0 flex-1 truncate text-compact" title={props.alt ? `${props.alt}\n${hint}` : hint}>
        {fileName(path)}
      </span>
      {source.url && (
        <audio
          src={source.url}
          controls
          preload="metadata"
          controlsList="nodownload noremoteplayback"
          aria-label={props.alt || fileName(path)}
          className="h-8 w-80 max-w-[70%] flex-none"
          onError={source.fail}
          {...playing}
        />
      )}
    </span>
  );
}
