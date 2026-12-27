import { HourglassIcon } from "lucide-react";

import type { Thread } from "../../api/protocol.gen";
import { Button } from "@/components/ui/button";
import { clockText, resumeLine } from "../../state/resume";
import { store } from "../../state/store";

export function ResumeBadge({ thread }: { thread: Thread }) {
  const at = thread.pending_resume?.at;
  return (
    <span
      className="inline-flex items-center gap-0.5 text-xs tabular-nums text-muted-foreground"
      title={resumeLine(thread)}
    >
      <HourglassIcon className="size-3" />
      {at ? clockText(at) : null}
    </span>
  );
}

/** Over the composer while the thread waits, with the way to call the wait off. */
export function ResumeBar({ thread }: { thread: Thread }) {
  return (
    <div className="flex items-center gap-2 rounded-md border bg-muted/40 px-2.5 py-1 text-compact text-muted-foreground">
      <HourglassIcon className="size-3.5 shrink-0" />
      <span className="min-w-0 flex-1 truncate" title={resumeLine(thread)}>
        {resumeLine(thread)}
      </span>
      <Button size="sm" variant="outline" className="h-6" onClick={() => void store().cancelResume(thread.id)}>
        Cancel
      </Button>
    </div>
  );
}
