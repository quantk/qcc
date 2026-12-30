// The two layers of a thread, each in a box of its own that says who reads it.

import type { ReactNode } from "react";

import { cn } from "@/lib/utils";

export function Layer(props: { icon: ReactNode; title: ReactNode; actions?: ReactNode; everybody?: boolean; children: ReactNode }) {
  const { icon, title, actions, everybody = false, children } = props;
  return (
    <section className={cn("flex min-w-0 flex-col gap-2 rounded-control border px-3 py-2", everybody && "bg-background")}>
      <div className="flex min-h-6 min-w-0 items-center gap-1.5 text-compact @max-[559px]/review:flex-wrap text-muted-foreground [&>svg]:size-3.5 [&>svg]:flex-none">
        {icon}
        <h4 className="min-w-0 flex-1 truncate font-normal @max-[559px]/review:basis-48">{title}</h4>
        {actions}
      </div>
      {children}
    </section>
  );
}

/** What one of them said, beside the name, or under it where there is no room. */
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
