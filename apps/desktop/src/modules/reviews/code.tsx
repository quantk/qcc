// Lines of code in a card, as the diff has them: numbered, coloured, with those added and removed marked.

import { startTransition, useEffect, useMemo, useState } from "react";

import type { CodePlace, QuotedLine } from "../../api/protocol.gen";
import { placeName } from "../../state/codePlace";
import { languageOfPath } from "../../state/languages";
import { CodeText, type CodeToken } from "../../ui/kit/SourceCode";
import { Button } from "@/components/ui/button";
import { type Highlighter, loadHighlighter, loadedHighlighter } from "@/lib/highlighter";
import { cn } from "@/lib/utils";

const isAdded = ({ old }: QuotedLine): boolean => old == null;
const isRemoved = (line: QuotedLine): boolean => line.new == null;

/** Null until the grammar is there, and for a language without one: the code is read without colours then. */
function useHighlighter(path: string): Highlighter | null {
  const language = languageOfPath(path);
  const [loaded, setLoaded] = useState<{ language: string; highlighter: Highlighter } | null>(null);
  useEffect(() => {
    if (!language || loadedHighlighter(language)) return;
    let stale = false;
    loadHighlighter(language)
      .then((highlighter) => {
        if (!stale && highlighter) startTransition(() => setLoaded({ language, highlighter }));
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [language]);
  if (!language) return null;
  return loadedHighlighter(language) ?? (loaded?.language === language ? loaded.highlighter : null);
}

/** Each version by itself, as what was removed would break the syntax of what is there now. */
function useTokens({ path, lines }: CodePlace): (readonly CodeToken[] | undefined)[] {
  const highlighter = useHighlighter(path);
  return useMemo(() => {
    const tokens = new Array<readonly CodeToken[] | undefined>(lines.length);
    if (!highlighter) return tokens;
    for (const removed of [false, true]) {
      const side = lines.flatMap((line, index) => (isRemoved(line) === removed ? [{ text: line.text, index }] : []));
      if (side.length === 0) continue;
      const highlighted = highlighter.tokens(side.map(({ text }) => text).join("\n"));
      for (const [at, { index }] of side.entries()) tokens[index] = highlighted[at];
    }
    return tokens;
  }, [highlighter, lines]);
}

/** `caption`: what these lines are, where there are others beside them. */
export function CodeLines({ place, caption }: { place: CodePlace; caption?: string }) {
  const { path, lines } = place;
  const tokens = useTokens(place);
  const digits = Math.max(...lines.map((line) => String(line.new ?? line.old ?? "").length));
  return (
    <figure className="m-0 flex min-w-0 flex-col gap-1">
      {caption && (
        <figcaption className="truncate text-meta text-muted-foreground" title={path}>
          {caption}
        </figcaption>
      )}
      <div className="max-h-40 overflow-auto rounded-control border bg-background py-1 font-mono text-code" title={placeName(place)} tabIndex={0} role="group" aria-label={`The code of ${placeName(place)}`}>
        <div className="w-max min-w-full">
          {lines.map((line, index) => (
            <div key={index} className={cn("flex gap-2 px-2 whitespace-pre", isAdded(line) && "bg-[var(--green-bg)]", isRemoved(line) && "bg-[var(--red-bg)]")}>
              <span className="flex-none text-right text-faint tabular-nums select-none" style={{ minWidth: `${digits}ch` }}>
                {line.new ?? line.old}
              </span>
              <span aria-hidden className="flex-none text-muted-foreground select-none">
                {isAdded(line) ? "+" : isRemoved(line) ? "−" : " "}
              </span>
              <span>
                <CodeText text={line.text} tokens={tokens[index]} decorations={undefined} />
              </span>
            </div>
          ))}
        </div>
      </div>
    </figure>
  );
}

/** `server.ts:28–36`, which leads to those lines where there is a way. */
export function LinesLink({ place, go }: { place: CodePlace; go?: () => void }) {
  const name = placeName(place);
  const style = "font-mono text-code font-normal text-muted-foreground";
  if (!go) return <span className={style}>{name}</span>;
  return (
    <Button variant="link" className="h-auto min-w-0 p-0 align-baseline" title={`Show the lines: ${place.path}`} onClick={go}>
      <span className={cn(style, "underline")}>{name}</span>
    </Button>
  );
}
