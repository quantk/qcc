import { CodeIcon, EyeIcon } from "lucide-react";
import { useState } from "react";

import { CopyButton } from "./CopyButton";
import { HtmlPreview, Segmented } from "./HtmlPreview";
import { InteractivePreview } from "./InteractivePreview";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";

type BlockView = "preview" | "code";

const BLOCK_VIEWS = [
  { id: "preview" as const, label: <><EyeIcon /> Preview</> },
  { id: "code" as const, label: <><CodeIcon /> Code</> },
];

function HighlightedHtml({ source }: { source: string }) {
  const lines = useHighlightedCode(source, "html");
  return (
    <pre className="m-0 overflow-x-auto rounded-none border-0 bg-transparent">
      <code>
        {lines.map((line, index) => (
          <span key={index}>
            {line}
            {index < lines.length - 1 && "\n"}
          </span>
        ))}
      </code>
    </pre>
  );
}

/**
 * An ```html block of a message: the page it describes, or its code. The scripts of an
 * `interactive` one run, once it is no longer `pending`: still being written.
 */
export function HtmlBlock(props: { source: string; preview: boolean; interactive: boolean; pending: boolean }) {
  // Until chosen, it follows the text, which may not show it is a page in its first pieces.
  const [chosen, setView] = useState<BlockView | null>(null);
  const view = chosen ?? (props.preview ? "preview" : "code");
  const switcher = (
    <>
      <span className="flex-none">HTML</span>
      <Segmented label="Show" value={view} options={BLOCK_VIEWS} onChange={setView} />
      <CopyButton text={props.source} label="Copy the code" />
    </>
  );
  return (
    <figure className="my-2 overflow-hidden rounded-lg border">
      {view === "preview" && props.interactive ? (
        <InteractivePreview html={props.source} pending={props.pending} start={switcher} />
      ) : view === "preview" ? (
        <HtmlPreview html={props.source} title="HTML preview" follow start={switcher} />
      ) : (
        <>
          <div className="flex items-center gap-1.5 border-b px-3 py-1 text-xs text-muted-foreground">{switcher}</div>
          <HighlightedHtml source={props.source} />
        </>
      )}
    </figure>
  );
}
