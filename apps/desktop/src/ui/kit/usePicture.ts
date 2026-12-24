import { useCallback, useSyncExternalStore } from "react";

import type { Picture } from "../../state/pictureCache";
import { pictures } from "./pictureStore";

/** Null until read. Nothing is asked for while `wanted` is false. */
export function usePicture(threadId: string, path: string, stamp: number, wanted: boolean): Picture | null {
  const subscribe = useCallback(
    (listener: () => void) => (wanted ? pictures.want(threadId, path, stamp, listener) : () => {}),
    [threadId, path, stamp, wanted],
  );
  return useSyncExternalStore(subscribe, () => pictures.peek(threadId, path));
}
