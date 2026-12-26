import { cn } from "@/lib/utils";

/** A card's number, on the card and on the passage it quotes. */
export function NumberBadge({ number, className }: { number: number; className?: string }) {
  return (
    <span
      className={cn(
        "grid h-[17px] min-w-[17px] flex-none place-items-center rounded-full bg-primary px-1 text-[11px] leading-none font-semibold text-primary-foreground tabular-nums",
        className,
      )}
    >
      {number}
    </span>
  );
}
