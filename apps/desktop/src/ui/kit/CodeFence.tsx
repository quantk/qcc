// A fenced code block of a message or a markdown file: highlighted when it names a language
// the highlighter knows, with a button that copies its source.

import { type ReactNode, memo } from "react";

import { fenceSource, smallEnoughToHighlight } from "../../state/codeBlocks";
import { CopyButton } from "./CopyButton";
import { linkThreadIds } from "./ThreadRef";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";
import { getLanguage } from "@/lib/shiki";

/**
 * `text` is the block's text as parsed, with its final line break; `children` draw it plain.
 * The button has a column of its own, so it never covers the code, long lines scrolled
 * included. The language name is generated content: text there would be read by a selection
 * and by the search for a note's passage.
 */
export function CodeFence({ language, text, children }: { language: string | null; text: string; children: ReactNode }) {
  const source = fenceSource(text);
  const highlight = language !== null && getLanguage(language) !== null && smallEnoughToHighlight(source);
  return (
    <div
      data-language={language ?? undefined}
      className="group/code relative my-[0.55em] flex rounded-md border bg-muted [.markdown>&:first-child]:mt-0 [.markdown>&:last-child]:mb-0 data-language:before:pointer-events-none data-language:before:absolute data-language:before:top-0 data-language:before:right-8 data-language:before:max-w-1/2 data-language:before:-translate-y-1/2 data-language:before:truncate data-language:before:rounded-sm data-language:before:bg-muted data-language:before:px-1 data-language:before:text-[10px] data-language:before:leading-3 data-language:before:text-muted-foreground data-language:before:select-none data-language:before:content-[attr(data-language)]"
    >
      <pre className="m-0 min-w-0 flex-1 rounded-none border-0 bg-transparent">
        {highlight ? <Highlighted language={language} text={text} /> : children}
      </pre>
      <div className="flex-none py-1 pr-1 select-none">
        <CopyButton
          text={source}
          label="Copy the code"
          className="opacity-0 transition-opacity group-hover/code:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100"
        />
      </div>
    </div>
  );
}

/** Draws the very characters of `text`, so nothing moves or changes size once the colors come. */
function Highlighted({ language, text }: { language: string; text: string }) {
  const lines = useHighlightedCode(text, language);
  const ended = text.endsWith("\n");
  return (
    <code>
      {lines.map((line, index) => (
        <Line key={index} line={line} broken={ended || index < lines.length - 1} />
      ))}
    </code>
  );
}

// Memoized: while a reply streams, the lines already written stay the same objects.
const Line = memo(function Line({ line, broken }: { line: ReactNode; broken: boolean }) {
  return (
    <>
      {linkThreadIds(line)}
      {broken && "\n"}
    </>
  );
});
