import type { Thread } from "../../api/protocol.gen";
import { threadTone, threadToneLabel } from "../../state/status";
import { useApp } from "../../state/store";
import { StatusDot } from "./StatusMark";

/** The dot of a thread as its row in the sidebar has it, with the same words. */
export function ThreadDot({ thread, className }: { thread: Thread; className?: string }) {
  const seen = useApp((state) => state.seen);
  return <StatusDot tone={threadTone(thread, seen)} title={threadToneLabel(thread, seen)} className={className} />;
}
