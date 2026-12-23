// The window's one cache of the pictures shown from files.

import { PictureCache } from "../../state/pictureCache";
import { store } from "../../state/store";

export const pictures = new PictureCache(
  (threadId, path) => store().api.call("thread.read_file", { thread_id: threadId, path }),
  {
    make(mime, data) {
      // An SVG stays a `data:` URL: an object URL opened as a page is the app's own origin.
      if (mime === "image/svg+xml") return { url: `data:${mime};base64,${data}` };
      const bytes = Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
      const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
      return { url, release: () => URL.revokeObjectURL(url) };
    },
  },
);
