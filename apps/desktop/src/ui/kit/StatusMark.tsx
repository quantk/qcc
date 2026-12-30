import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

import type { ItemStatus } from "../../api/protocol.gen";
import type { StatusTone } from "../../state/status";
import { Spinner } from "./Spinner";

export function StatusMark({ status }: { status: ItemStatus }) {
  if (status === "completed") return null;
  if (status === "pending") return <Spinner className="size-3 text-primary" aria-label="running" />;
  return <span className={`tag ${status}`}>{status}</span>;
}

const dotTones: Record<StatusTone, string> = {
  running: "border-primary bg-primary animate-[pulse_1.4s_ease-in-out_infinite] motion-reduce:animate-none",
  ready: "border-success bg-success",
  failed: "border-destructive bg-destructive",
  waiting: "border-info bg-info",
  muted: "border-faint",
};

/** The dot of a status alone, where a label would not fit; give it a `title` to name it. */
export function StatusDot({ tone, className, title }: { tone: StatusTone; className?: string; title?: string }) {
  return (
    <span
      aria-hidden={title ? undefined : true}
      role={title ? "img" : undefined}
      aria-label={title}
      title={title}
      className={cn("inline-block size-2 flex-none rounded-full border-[1.5px]", dotTones[tone], className)}
    />
  );
}

/** A status as a dot and its name: `<StatusBadge tone="failed">Failed</StatusBadge>`. */
export function StatusBadge({
  tone,
  children,
  className,
  title,
}: {
  tone: StatusTone;
  children: ReactNode;
  className?: string;
  title?: string;
}) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 text-meta whitespace-nowrap",
        tone === "muted" && "text-muted-foreground",
        className,
      )}
      title={title}
    >
      <StatusDot tone={tone} />
      {children}
    </span>
  );
}
