import { CodeIcon, Maximize2Icon, NetworkIcon } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { ui } from "../registry";
import { DiagramViewer } from "./DiagramViewer";
import { useDiagram } from "./useDiagram";

export function MermaidDiagram({ source }: { source: string }) {
  const rendered = useDiagram(source);
  const [showSource, setShowSource] = useState(false);

  // The viewer is the app's dialog, not this component's: the timeline drops the rows that
  // scroll out of view, and new output must not close what the user is looking at.
  const expand = () => ui.showDialog(({ close }) => <DiagramViewer source={source} close={close} />);

  const drawn = rendered && "svg" in rendered ? rendered.svg : null;
  return (
    <figure className="my-2 overflow-hidden rounded-lg border">
      <div className="flex items-center justify-between border-b px-3 py-1 text-xs text-muted-foreground">
        <span className="mr-auto">Mermaid diagram</span>
        {drawn && (
          <>
            <Button variant="ghost" size="xs" onClick={() => setShowSource(!showSource)}>
              {showSource ? <NetworkIcon /> : <CodeIcon />} {showSource ? "Diagram" : "Source"}
            </Button>
            <Button variant="ghost" size="icon-xs" onClick={expand} aria-label="Open diagram" title="Open diagram">
              <Maximize2Icon />
            </Button>
          </>
        )}
      </div>
      {drawn && !showSource ? (
        // Rendered by mermaid in strict mode, which sanitises the SVG it returns.
        <div
          className="cursor-zoom-in overflow-x-auto bg-card p-3 [&_svg]:mx-auto [&_svg]:h-auto [&_svg]:max-w-full"
          onClick={(event) => {
            // A diagram's link would take the whole app away from itself.
            event.preventDefault();
            // Selecting a label's text ends in a click too.
            if (window.getSelection()?.isCollapsed ?? true) expand();
          }}
          dangerouslySetInnerHTML={{ __html: drawn }}
        />
      ) : (
        <>
          {rendered && "error" in rendered && (
            <p className="px-3 pt-2 text-xs text-destructive">Cannot draw the diagram: {rendered.error}</p>
          )}
          <pre className="m-0 overflow-x-auto bg-transparent p-3 text-xs">
            <code>{source}</code>
          </pre>
        </>
      )}
    </figure>
  );
}
