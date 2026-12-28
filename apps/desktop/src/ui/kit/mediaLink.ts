// Where a <video> or <audio> takes a file of a thread from: the app's own scheme in its
// window, a link of the gateway in a browser. Neither reads the file whole.

import type { MediaLink } from "../../../electron/bridge.cjs";
import { backend } from "../../api/backend";
import { store } from "../../state/store";

export async function mediaLink(threadId: string, path: string): Promise<MediaLink> {
  const link = backend
    ? await backend.invoke<MediaLink>("media_link", { thread: threadId, path })
    : await store().api.call("thread.file_link", { thread_id: threadId, path });
  // A file written anew must not be played from what the browser kept of the old one.
  return { ...link, url: `${link.url}?v=${link.modified}.${link.size}` };
}
