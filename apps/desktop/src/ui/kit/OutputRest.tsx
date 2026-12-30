// A step's output that came as an excerpt (`Item.cut`) is read whole once it is on the screen.
import { LoaderCircleIcon } from "lucide-react";
import { type ReactNode, useEffect } from "react";

import type { Item, ThreadId } from "../../api/protocol.gen";
import { store, useApp } from "../../state/store";
import { Button } from "@/components/ui/button";

export type OutputSource = { item: Item; thread: ThreadId };

/** What is known of an output while only an excerpt of it is there. */
export type OutputRest = {
  /** Of the whole output. */
  lines: number;
  /** Why it could not be read. */
  error: string | null;
  read: () => Promise<string | null>;
};

/** The whole output, or `excerpt` with what is still to come. */
export function useOutput(excerpt: string, source: OutputSource | undefined): { text: string; rest: OutputRest | null } {
  const cut = source?.item.cut ? source.item : null;
  const whole = useApp((state) => (cut ? state.wholeOutputs[cut.id] : undefined));
  const thread = source?.thread;
  // One that could not be read is asked for again when it is unfolded again.
  useEffect(() => {
    if (cut && thread) void store().readOutput(thread, cut);
  }, [cut, thread]);
  if (!cut?.cut || !thread) return { text: excerpt, rest: null };
  if (whole?.state === "ready") return { text: whole.text, rest: null };
  return {
    text: excerpt,
    rest: {
      lines: cut.cut.lines,
      error: whole?.state === "failed" ? whole.error : null,
      read: () => store().readOutput(thread, cut),
    },
  };
}

/** Beside how long the output is. Shown only once reading takes a while: mostly it is there at once. */
export function OutputState({ rest }: { rest: OutputRest }): ReactNode {
  if (rest.error === null) {
    return (
      <span
        role="status"
        className="flex animate-in items-center gap-1.5 font-sans text-xs fade-in delay-300 fill-mode-backwards"
      >
        <LoaderCircleIcon aria-hidden className="size-3 animate-spin motion-reduce:animate-none" /> Loading the rest…
      </span>
    );
  }
  return (
    <span role="alert" className="flex min-w-0 items-center gap-1 font-sans text-xs">
      <span className="truncate text-destructive" title={rest.error}>
        Could not load the rest: {rest.error}
      </span>
      <Button variant="ghost" size="xs" className="shrink-0 text-muted-foreground" onClick={() => void rest.read()}>
        Try again
      </Button>
    </span>
  );
}
