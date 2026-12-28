// Pure: which pictures the timeline shows, and where from. Agent output is untrusted: a
// picture comes from the disk through the daemon or from the text itself, never the network.

import { type FileRoots, toThreadPath } from "./filePaths";
import { type MediaKind, mediaKind } from "./media";

const EXTENSIONS = /\.(png|jpe?g|gif|webp|svg)$/i;

/** A longer `data:` URL is not drawn: replies are not where big files belong. */
export const MAX_DATA_URL = 256 * 1024;

export function isImagePath(path: string): boolean {
  return EXTENSIONS.test(path);
}

export type ImageSource =
  | { kind: "local"; path: string }
  | { kind: "data"; url: string }
  /** `href` is what the system browser may be given, if anything. */
  | { kind: "external"; href: string | null };

const DATA_PICTURE = /^data:image\/(png|jpeg|gif|webp|svg\+xml)[;,]/i;

function decoded(path: string): string {
  try {
    return decodeURIComponent(path);
  } catch {
    // A lone `%` is part of the name.
    return path;
  }
}

/** A query or fragment after the extension is not part of a file's name. */
function withoutSuffix(path: string): string {
  const bare = path.replace(/[?#].*$/, "");
  return isImagePath(bare) || mediaKind(bare) ? bare : path;
}

/** What the `src` of a markdown picture stands for. */
export function imageSource(src: string): ImageSource {
  const value = src.trim();
  const nothing: ImageSource = { kind: "external", href: null };
  if (value === "") return nothing;
  if (/^data:/i.test(value)) {
    return DATA_PICTURE.test(value) && value.length <= MAX_DATA_URL ? { kind: "data", url: value } : nothing;
  }
  // Browsers read `\\host` as `//host`.
  if (/^[\\/]{2}/.test(value)) return { kind: "external", href: `https:${value.replace(/\\/g, "/")}` };
  let path = value;
  const file = /^file:(\/\/([^/]*))?/i.exec(value);
  if (file) {
    const host = file[2] ?? "";
    if (host !== "" && host.toLowerCase() !== "localhost") return nothing;
    path = value.slice(file[0].length);
  } else if (/^[a-z][a-z0-9+.-]*:/i.test(value)) {
    return { kind: "external", href: /^https?:\/\//i.test(value) ? value : null };
  }
  path = decoded(withoutSuffix(path));
  return path === "" || path.includes("\0") ? nothing : { kind: "local", path };
}

/**
 * What a reply names with the syntax of pictures, for guessing its height before it is
 * drawn.
 */
export function replyMedia(markdown: string): (MediaKind | "image")[] {
  return [...markdown.matchAll(/!\[[^\]\n]*\]\((<[^>\n]*>|[^)\n]*)/g)].map(([, written = ""]) => {
    const src = written.startsWith("<") ? written.slice(1, -1) : written.replace(/\s+["'].*$/, "").trim();
    const source = imageSource(src);
    return (source.kind === "local" && mediaKind(source.path)) || "image";
  });
}

/**
 * The picture files among `reads`, one per file as the daemon names it, in the order of
 * their last read, with that read's time.
 */
export function stripPictures(
  reads: readonly { path: string; stamp: number }[],
  roots: FileRoots,
): { path: string; stamp: number }[] {
  const files = new Map<string, number>();
  for (const read of reads) {
    const path = isImagePath(read.path) ? toThreadPath(read.path, roots) : null;
    if (path === null) continue;
    const stamp = Math.max(read.stamp, files.get(path) ?? 0);
    files.delete(path);
    files.set(path, stamp);
  }
  return [...files].map(([path, stamp]) => ({ path, stamp }));
}
