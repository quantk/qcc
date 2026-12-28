// What the pictures, players and models of the timeline have in common.

import { ImageOffIcon } from "lucide-react";
import { useEffect, useState } from "react";

/** True from the first time the element is on screen. */
export function useSeen(): [boolean, (element: Element | null) => void] {
  const [element, setElement] = useState<Element | null>(null);
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    if (!element || seen) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) setSeen(true);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [element, seen]);
  return [seen, setElement];
}

/** The line in place of what is not shown. `reason` finishes "… not shown: ". */
export function Absent(props: { what: "Picture" | "Video" | "Sound" | "Model"; reason: string; hint: string; compact?: boolean }) {
  const text = `${props.what} not shown: ${props.reason}.`;
  if (props.compact) {
    return (
      <span
        className="flex h-14 w-20 items-center justify-center rounded-md border bg-muted/40 text-muted-foreground"
        role="img"
        aria-label={text}
        title={`${props.hint}\n${text}`}
      >
        <ImageOffIcon className="size-4" />
      </span>
    );
  }
  return (
    <span className="block text-xs text-muted-foreground" title={props.hint}>
      {text}
    </span>
  );
}

export const AS_IT_IS_NOW = "The file as it is now, which may differ from what the agent saw.";

/** The box of a model, the same before and after it is drawn. */
export function modelBox(fill: boolean | undefined): string {
  return fill ? "block aspect-4/3 max-h-full w-full max-w-3xl" : "block h-60 w-80 max-w-full";
}
