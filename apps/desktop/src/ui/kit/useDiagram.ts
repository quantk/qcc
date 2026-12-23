import { useEffect, useId, useState } from "react";

import { useMediaQuery } from "@/hooks/use-media-query";
import { errorMessage } from "../../util/format";

export type Rendered = { svg: string } | { error: string } | null;

/** Text keeps arriving while an agent streams; wait for it to settle before drawing. */
const SETTLE_MS = 400;

let loading: Promise<typeof import("mermaid").default> | null = null;
let queue: Promise<unknown> = Promise.resolve();
let renders = 0;

/**
 * Mermaid is large; it is loaded the first time a diagram is on screen. Its configuration is
 * global, so renders go one at a time, each after setting the theme it wants.
 */
function render(prefix: string, source: string, dark: boolean): Promise<string> {
  loading ??= import("mermaid").then((module) => module.default);
  const library = loading;
  const drawn = queue.then(async () => {
    const mermaid = await library;
    mermaid.initialize({
      startOnLoad: false,
      // Agent output is untrusted: no HTML in labels, no scripts, no click handlers. `secure`
      // keeps a diagram's own init directive from turning any of that back on.
      securityLevel: "strict",
      htmlLabels: false,
      flowchart: { htmlLabels: false },
      secure: ["secure", "securityLevel", "startOnLoad", "maxTextSize", "suppressErrorRendering", "maxEdges", "htmlLabels"],
      theme: dark ? "dark" : "default",
      fontFamily: "inherit",
    });
    // Mermaid removes any element that has the id it is given, the one on screen included.
    const id = `${prefix}-${++renders}`;
    try {
      return (await mermaid.render(id, source)).svg;
    } catch (error) {
      // A failed render leaves its scratch element behind.
      document.getElementById(`d${id}`)?.remove();
      throw error;
    }
  });
  queue = drawn.catch(() => undefined);
  return drawn;
}

/**
 * The diagram drawn as SVG in the color scheme of the app. Each caller gets its own ids, so the
 * same diagram can be in the document twice without its styles and markers colliding.
 */
export function useDiagram(source: string, settle = SETTLE_MS): Rendered {
  const prefix = `mermaid-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  // The same query the palette in styles.css follows.
  const dark = useMediaQuery("(prefers-color-scheme: dark)");
  const [rendered, setRendered] = useState<Rendered>(null);

  useEffect(() => {
    let stale = false;
    const timer = setTimeout(() => {
      render(prefix, source, dark)
        .then((svg) => !stale && setRendered({ svg }))
        .catch((error: unknown) => !stale && setRendered({ error: errorMessage(error) }));
    }, settle);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [prefix, source, dark, settle]);

  return rendered;
}
