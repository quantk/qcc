// Pure: which files a reply shows as a player or a model, by their names.

export type MediaKind = "video" | "audio" | "model";

const KINDS: readonly (readonly [RegExp, MediaKind])[] = [
  [/\.(mp4|m4v|webm|mov|ogv)$/i, "video"],
  [/\.(mp3|wav|ogg|opus|m4a|flac)$/i, "audio"],
  [/\.(stl|glb)$/i, "model"],
];

/** Null for a file that is neither: a picture or any other. */
export function mediaKind(path: string): MediaKind | null {
  return KINDS.find(([extension]) => extension.test(path))?.[1] ?? null;
}
