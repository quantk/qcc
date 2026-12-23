import { useMemo } from "react";

import { useDiagram } from "./useDiagram";
import { type Drawing, ZoomViewer } from "./ZoomViewer";

function diagram(holder: HTMLElement): Drawing | null {
  const element = holder.querySelector("svg");
  if (!element) return null;
  const { width, height } = element.viewBox.baseVal;
  return { element, size: { width, height } };
}

export function DiagramViewer({ source, close }: { source: string; close: () => void }) {
  const rendered = useDiagram(source, 0);
  const svg = rendered && "svg" in rendered ? rendered.svg : null;
  // React writes the SVG anew whenever this object changes, losing the size set on it.
  const html = useMemo(() => ({ __html: svg ?? "" }), [svg]);
  return (
    <ZoomViewer
      title="Mermaid diagram"
      revision={html}
      drawing={diagram}
      close={close}
      problem={
        rendered && "error" in rendered && (
          <p className="p-3 text-xs text-destructive">Cannot draw the diagram: {rendered.error}</p>
        )
      }
    >
      {/* Rendered by mermaid in strict mode, which sanitises the SVG it returns. */}
      <div className="[&_svg]:block" dangerouslySetInnerHTML={html} />
    </ZoomViewer>
  );
}
