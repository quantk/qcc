import type { ComponentProps } from "react";

import { cn } from "@/lib/utils";

/** From the ray that is lit, against the way it goes round. */
const RAYS = [1, 0.8, 0.62, 0.47, 0.35, 0.26, 0.2, 0.16];

/**
 * Something is going on: rays lit in turn. The light goes from ray to ray, so ten steps a second are
 * how it is meant to look, while a ring that turns by them jerks. Sized as an icon and drawn in the
 * color of the text; hidden from screen readers unless it has an `aria-label`.
 */
export function Spinner({ className, ...props }: ComponentProps<"svg">) {
  const label = props["aria-label"];
  return (
    <svg
      viewBox="0 0 24 24"
      width={16}
      height={16}
      fill="none"
      stroke="currentColor"
      strokeWidth={2.5}
      strokeLinecap="round"
      role={label ? "img" : undefined}
      aria-hidden={label ? undefined : true}
      className={cn("inline-block flex-none animate-rays motion-reduce:animate-none", className)}
      {...props}
    >
      {RAYS.map((opacity, index) => (
        <path key={opacity} d="M12 2.5v4.5" opacity={opacity} transform={`rotate(${index * -45} 12 12)`} />
      ))}
    </svg>
  );
}
