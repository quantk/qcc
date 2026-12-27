import type { HTMLAttributes, Ref } from "react";

import { cn } from "@/lib/utils";

/** The look of a card, for what draws its own element (a list, a fold, an `Item`). */
export const cardClass = "rounded-card border bg-card";

export function Card({
  as: Tag = "div",
  ref,
  className,
  ...props
}: HTMLAttributes<HTMLElement> & { as?: "div" | "section" | "article"; ref?: Ref<HTMLElement> }) {
  return <Tag ref={ref as Ref<HTMLDivElement>} className={cn(cardClass, className)} {...props} />;
}
