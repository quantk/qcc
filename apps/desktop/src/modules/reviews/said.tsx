// What was said in a thread, on the code host or to the agent.

import type { ReactNode } from "react";

/** One turn of it, beside the name, or under it where there is no room. */
export function Said({ name, aside, asked, target, children }: { name: string; aside?: ReactNode; asked?: string; target?: boolean; children: ReactNode }) {
  return (
    <div data-asked-in={target ? asked : undefined} className="flex min-w-0 scroll-mt-20 gap-x-3 gap-y-0.5 @max-[559px]/review:flex-wrap">
      <span className="w-16 flex-none truncate text-muted-foreground @max-[559px]/review:w-auto @max-[559px]/review:flex-1" title={name}>
        {name}
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-1 @max-[559px]/review:order-last @max-[559px]/review:basis-full">{children}</div>
      {aside && <span className="flex flex-none items-start gap-1 text-meta text-muted-foreground">{aside}</span>}
    </div>
  );
}
