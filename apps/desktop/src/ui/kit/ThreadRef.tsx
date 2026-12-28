import { ChevronRight } from "lucide-react";
import type { MouseEvent, ReactNode } from "react";

import { mapThreadIds } from "../../state/threadRefs";
import { threadTitle } from "../../state/selectors";
import { threadToneLabel } from "../../state/status";
import { store, useApp } from "../../state/store";
import { ThreadDot } from "./ThreadDot";

/**
 * A thread id an agent wrote, as a link to that thread. Only a thread this window knows
 * becomes one: an id of another daemon's thread, a deleted one or one from an example would
 * lead nowhere, so it stays the text it was.
 *
 * In flowing text it is a chip with the thread's status and title, which say more than 32 hex
 * digits; the id is in its tooltip. In code and a command's output the id stays as written,
 * character for character, so the columns around it do not move.
 */
export function ThreadRef({
  id,
  variant,
  unknown = id,
}: {
  id: string;
  variant: "chip" | "code";
  /** What stands in for an id this window does not know. */
  unknown?: ReactNode;
}) {
  const thread = useApp((state) => state.threads[id]);
  const shown = useApp((state) => state.selected === id);
  const status = useApp((state) => (thread ? threadToneLabel(thread, state.seen) : ""));
  if (!thread) return unknown;
  const title = threadTitle(thread);
  const label = `${title} · ${status}`;
  const open = (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    store().select(id);
  };
  if (variant === "code") {
    return (
      <a
        href={`#${id}`}
        title={`Open ${label}\n${id}`}
        aria-label={`Open thread ${label}`}
        className="cursor-pointer rounded-sm text-inherit underline decoration-dotted underline-offset-2 hover:bg-muted hover:decoration-solid"
        onClick={open}
      >
        {id}
      </a>
    );
  }
  return (
    <a
      href={`#${id}`}
      title={`Open ${label}\n${id}`}
      aria-label={`Open thread ${label}`}
      aria-current={shown || undefined}
      data-open={shown || undefined}
      className={CHIP}
      onClick={open}
    >
      <ThreadDot thread={thread} className="self-center" />
      <span className="min-w-0 truncate">{title}</span>
      <ChevronRight aria-hidden className="size-3.5 shrink-0 self-center text-muted-foreground" />
    </a>
  );
}

// The chip stays a little shorter than the line it sits in, so a mention never makes the line
// taller; pressing darkens the panel color in both themes, where `--bg` is lighter in one.
const CHIP = [
  "group/ref inline-flex max-w-[min(100%,22rem)] min-w-0 cursor-pointer items-baseline gap-1.5 align-baseline",
  "rounded-lg border border-border bg-muted py-px pr-1 pl-2 text-[0.92em] leading-[1.3] font-medium text-foreground no-underline",
  "transition-colors hover:border-muted-foreground/50 hover:bg-accent",
  "active:bg-[color-mix(in_oklab,var(--muted),black_8%)]",
  "focus-visible:border-primary focus-visible:ring-2 focus-visible:ring-primary/60 focus-visible:outline-none",
  "data-open:border-primary/70 data-open:bg-primary/12 data-open:hover:bg-primary/18",
].join(" ");

/** The strings anywhere in `node` (highlighted lines are spans of text) with their ids linked. */
export function linkThreadIds(node: ReactNode): ReactNode {
  return mapThreadIds(node, (id, key) => <ThreadRef key={key} id={id} variant="code" />);
}
