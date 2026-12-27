import { createCn } from "cn/config";

/**
 * The one `cn` of the app. It has to be told the sizes and corners `theme.css` adds: an
 * unknown `text-*` passes for a color, and the next text color drops it without a word.
 * The package's own `cn` must not be imported anywhere else; `scripts/check-design.mjs` sees to it.
 */
export const cn = createCn({
  extend: {
    theme: {
      text: ["meta", "compact", "code", "count"],
      radius: ["control", "card", "sheet"],
    },
  },
});
