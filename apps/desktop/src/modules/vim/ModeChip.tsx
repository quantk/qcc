import { focusComposer } from "../../state/composerInput";
import { useKeyMode } from "../../state/keyMode";
import type { ThreadContext } from "../../ui/registry";
import { toNormal } from "./dom";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export function ModeChip({ thread }: ThreadContext) {
  const normal = useKeyMode((state) => state.mode === "normal");
  const pending = useKeyMode((state) => state.pending);
  return (
    <Button
      type="button"
      variant="outline"
      size="xs"
      className={cn(
        "flex-none font-mono text-[11px] tracking-wide",
        normal ? "border-primary/40 bg-primary/12 text-primary hover:bg-primary/20 hover:text-primary" : "bg-card text-muted-foreground",
      )}
      title={normal ? "Letters are commands, ? lists them · i to write" : "Letters are typed · Esc for commands"}
      // The press would take the focus from the field, and the mode with it.
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => (normal ? focusComposer(thread.id) : toNormal())}
    >
      {normal ? "NORMAL" : "INSERT"}
      {pending !== "" && <span className="text-foreground">{pending}</span>}
    </Button>
  );
}
