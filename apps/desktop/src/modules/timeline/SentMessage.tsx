import { ArrowUpRightIcon } from "lucide-react";

import type { QuotedMessage } from "../../state/sentMessage";
import { revealEntry } from "./threadNotes";

/** Where the last word starts; the end for one too long to hold together. */
function lastWord(quote: string): number {
  const start = quote.search(/\S+$/);
  return start === -1 || quote.length - start > 24 ? quote.length : start;
}

/** A message of quotes and answers, as pairs; what was typed besides them goes under a rule. */
export function SentPairs(props: { threadId: string; entryKey: string; message: QuotedMessage }) {
  const { threadId, entryKey, message } = props;
  return (
    <div className="flex min-w-0 flex-col gap-3">
      {message.pairs.map((pair, index) => (
        <div key={index} className="flex min-w-0 flex-col">
          <button
            type="button"
            data-slot="sent-quote"
            className="border-l-[3px] border-primary pl-2 text-left text-xs whitespace-pre-wrap text-muted-foreground select-text hover:text-foreground"
            title="Show where this is in the reply"
            onClick={() => {
              if (window.getSelection()?.isCollapsed === false) return;
              revealEntry(threadId, "", { quoted: { quote: pair.quote, before: entryKey } });
            }}
          >
            {pair.quote.slice(0, lastWord(pair.quote))}
            {/* The arrow must not wrap onto a line of its own. */}
            <span className="whitespace-nowrap">
              {pair.quote.slice(lastWord(pair.quote))}
              <ArrowUpRightIcon className="ml-1 inline size-3 align-[-1px]" aria-hidden />
            </span>
          </button>
          {pair.answer !== "" && <div className="pl-[11px] whitespace-pre-wrap">{pair.answer}</div>}
        </div>
      ))}
      {message.tail !== "" && <div className="border-t pt-3 whitespace-pre-wrap">{message.tail}</div>}
    </div>
  );
}
