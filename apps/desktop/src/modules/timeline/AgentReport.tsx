import { MessageSquareTextIcon } from "lucide-react";
import type { ReactNode } from "react";

import { ItemTrace } from "../../ui/kit";

/**
 * A message qcc itself sent the agent, drawn as what it is: a card saying what happened, with
 * the text the agent got folded under it. Not the user's words, so it stands apart from them.
 */
export function AgentReport(props: { icon: ReactNode; title: string; text: string; slot: string; children?: ReactNode }) {
  return (
    <div className="overflow-hidden rounded-lg border bg-card" data-slot={props.slot}>
      <div className="flex min-w-0 items-center gap-3 p-3">
        <span className="flex size-8 flex-none items-center justify-center rounded-md bg-foreground/5 text-muted-foreground [&_svg]:size-[18px]">
          {props.icon}
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-sm font-medium text-foreground">{props.title}</span>
          <span className="truncate text-meta text-muted-foreground">Sent to the agent by qcc, not by you</span>
        </span>
      </div>
      {props.children}
      <div className="border-t px-3 py-1">
        <ItemTrace icon={<MessageSquareTextIcon />} title="What the agent was told" status="completed">
          <p className="text-meta whitespace-pre-wrap text-muted-foreground">{props.text}</p>
        </ItemTrace>
      </div>
    </div>
  );
}
