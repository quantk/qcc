import { SquareIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/**
 * Stops one task of the agent: a square that is there without hovering, so a finger finds it
 * too. `quiet` turns red and says its name only under a pointer; it goes beside what folds a
 * line, never inside it.
 */
export function StopButton(props: { what: string; onStop: () => void; quiet?: boolean; labelled?: boolean; className?: string }) {
  return (
    <Button
      variant={props.quiet ? "ghost" : "destructive"}
      size={props.labelled ? "xs" : "icon-xs"}
      className={cn(
        "touch-hit",
        props.quiet &&
          "group/stop text-muted-foreground hover:bg-destructive/10 hover:text-destructive focus-visible:text-destructive dark:hover:bg-destructive/20",
        props.quiet && props.labelled && "gap-0 px-1.5",
        props.className,
      )}
      title={`Stop ${props.what}`}
      aria-label={`Stop ${props.what}`}
      onClick={props.onStop}
    >
      <SquareIcon aria-hidden className="size-2.5! fill-current" />
      {props.labelled && (
        <span className={cn(props.quiet && "hidden pl-1 group-hover/stop:inline group-focus-visible/stop:inline")}>Stop</span>
      )}
    </Button>
  );
}
