import { GitBranchIcon } from "lucide-react";

import type { Thread } from "../../api/protocol.gen";
import { threadProject } from "../../state/selectors";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/** Neutral for every repository: a color per repository would compete with the status dots. */
export function RepoChip({ thread, className }: { thread: Thread; className?: string }) {
  const project = threadProject(thread);
  // Until it is ready, a worktree thread still works in the checkout itself.
  const worktree = thread.environment?.state === "ready" && thread.cwd !== project.path;
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <span
            className={cn(
              "inline-flex h-5 max-w-[45%] min-w-0 flex-none items-center gap-1 rounded-sm border border-foreground/15",
              "bg-foreground/5 px-1.5 text-meta leading-none text-muted-foreground",
              className,
            )}
          />
        }
      >
        {thread.environment && <GitBranchIcon aria-label="In a worktree" className="size-3 flex-none" />}
        <span className="min-w-0 truncate">{project.name}</span>
      </TooltipTrigger>
      <TooltipContent side="right" className="flex-col items-start gap-0.5 break-all">
        <span>{project.path}</span>
        {thread.environment && (
          <span className="opacity-70">{worktree ? `In a worktree: ${thread.cwd}` : "In a worktree"}</span>
        )}
      </TooltipContent>
    </Tooltip>
  );
}
