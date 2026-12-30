// The link to its lines at the end of a comment that cannot stand under them. It is seen before
// it goes out, and it is all that qcc ever adds to a text.

import { LinkIcon, XIcon } from "lucide-react";
import { useEffect, useState } from "react";

import type { CommentLink, ThreadId } from "../../api/protocol.gen";
import { type Destination, type LinesAt, hasLinkTo, linkLabel, linkNote } from "../../state/reviewComments";
import { store } from "../../state/store";
import { baseName } from "../../util/format";
import { Button } from "@/components/ui/button";

/** The address of lines at a commit never changes. */
const urls = new Map<string, Promise<string | null>>();
const known = new Map<string, string | null>();

const keyOf = (review: ThreadId, lines: LinesAt): string => JSON.stringify([review, lines]);

function urlOf(review: ThreadId, lines: LinesAt): Promise<string | null> {
  const key = keyOf(review, lines);
  const asked = urls.get(key);
  if (asked) return asked;
  const asking = store()
    .linesUrl(review, lines)
    .then((url) => {
      known.set(key, url);
      return url;
    })
    // Nothing is lost without it, and the plugin may be there the next time.
    .catch(() => {
      urls.delete(key);
      return null;
    });
  urls.set(key, asking);
  return asking;
}

const linkTo = (lines: LinesAt, url: string | null, text: string): CommentLink | undefined =>
  url && !hasLinkTo(text, lines, url) ? { label: linkLabel(lines), url } : undefined;

/** What goes at the end of a comment that reads so and goes there. */
export async function linkOf(review: ThreadId, { lines, unlinked }: Destination, text: string): Promise<CommentLink | undefined> {
  return lines && !unlinked ? linkTo(lines, await urlOf(review, lines), text) : undefined;
}

/** The same for the screen. `offered`: there would be one had the user not taken it away. */
export function useLink(review: ThreadId, { lines, unlinked = false }: Destination, text: string): { link?: CommentLink; offered: boolean } {
  const key = lines && keyOf(review, lines);
  const [, setAnswered] = useState<string>();
  useEffect(() => {
    if (key === undefined || known.has(key)) return;
    let stale = false;
    const [, asked] = JSON.parse(key) as [ThreadId, LinesAt];
    void urlOf(review, asked).then(() => !stale && setAnswered(key));
    return () => {
      stale = true;
    };
  }, [key, review]);
  const link = lines && linkTo(lines, known.get(key!) ?? null, text);
  return { ...(link && !unlinked ? { link } : {}), offered: link !== undefined && unlinked };
}

/** Where the comment goes if not under its lines, and the link that goes with it. */
export function Whereto({ to, link, remove, bringBack }: { to: Destination; link: CommentLink | undefined; remove?: () => void; bringBack?: () => void }) {
  if (link) {
    const { lines } = to;
    const name = lines ? linkLabel({ ...lines, path: baseName(lines.path) }) : link.label;
    return (
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-compact text-muted-foreground">
        <span className="inline-flex h-7 max-w-full min-w-0 flex-none items-center gap-1.5 rounded-full border pr-1 pl-2 text-foreground" title={`${link.label}\n${link.url}`}>
          <LinkIcon aria-hidden className="size-3 flex-none" />
          <span className="min-w-0 truncate font-mono text-code">{name}</span>
          {remove ? (
            <Button variant="ghost" size="icon-xs" className="touch-hit rounded-full" title="Send it without the link" aria-label="Send it without the link" onMouseDown={(event) => event.preventDefault()} onClick={remove}>
              <XIcon />
            </Button>
          ) : (
            <span aria-hidden className="w-1" />
          )}
        </span>
        <span className="min-w-0 flex-1 basis-48 wrap-anywhere">{linkNote(to)}</span>
      </div>
    );
  }
  if (!to.note) return null;
  return (
    <p className="text-compact wrap-anywhere text-muted-foreground">
      {to.note}
      {bringBack && (
        <>
          {" · "}
          <Button variant="link" className="h-auto p-0 text-compact font-normal text-muted-foreground underline" onMouseDown={(event) => event.preventDefault()} onClick={bringBack}>
            Add a link to the lines
          </Button>
        </>
      )}
    </p>
  );
}
