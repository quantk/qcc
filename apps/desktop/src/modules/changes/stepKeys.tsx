// Going from note to note in a diff with the keys and the two buttons over it.

import { type MouseEvent, type ReactElement, type RefObject, useEffect, useRef } from "react";

import { latinKey } from "../../../electron/shared.mjs";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

export type Direction = 1 | -1;

export const STEP_KEYS: Record<"previous" | "next", readonly string[]> = { previous: ["P", "Alt+↑"], next: ["N", "Alt+↓"] };

/** The bar that owns the keys: the one used last (the main tab and the side panel may both show one). */
let keysOwner: object | null = null;

/** Steps with `p`/`n` and `Alt+↑`/`Alt+↓` while the bar in `bar` is drawn, wherever in the window the focus is. */
export function useStepKeys(bar: RefObject<HTMLElement | null>, shown: boolean, step: (direction: Direction) => void): void {
  const stepRef = useRef(step);
  stepRef.current = step;
  useEffect(() => {
    const element = bar.current;
    const view = element?.closest("[data-changes-view]") ?? element;
    if (!element || !view) return;
    const token = {};
    keysOwner = token;
    const claim = () => (keysOwner = token);
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (keysOwner !== token || event.defaultPrevented || event.ctrlKey || event.metaKey || takesKeys(event.target)) return;
      // A tab not drawn (behind another) keeps its bar but gives up the keys.
      if (element.getClientRects().length === 0) return;
      const direction = stepKey(event);
      if (!direction) return;
      event.preventDefault();
      stepRef.current(direction);
    };
    view.addEventListener("pointerdown", claim, true);
    view.addEventListener("focusin", claim, true);
    window.addEventListener("keydown", onKey);
    return () => {
      view.removeEventListener("pointerdown", claim, true);
      view.removeEventListener("focusin", claim, true);
      window.removeEventListener("keydown", onKey);
      if (keysOwner === token) keysOwner = null;
    };
  }, [bar, shown]);
}

export function StepButton(props: {
  label: string;
  keys: readonly string[];
  disabled: boolean;
  onClick: (event: MouseEvent) => void;
  children: ReactElement;
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        delay={300}
        render={
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label={props.label}
            aria-keyshortcuts={props.keys.join(" ")}
            disabled={props.disabled}
            onClick={props.onClick}
          />
        }
      >
        {props.children}
      </TooltipTrigger>
      <TooltipContent>
        {props.label}
        {props.keys.map((key) => (
          <Kbd key={key}>{key}</Kbd>
        ))}
      </TooltipContent>
    </Tooltip>
  );
}

function stepKey(event: globalThis.KeyboardEvent): Direction | null {
  if (event.altKey) {
    if (event.key === "ArrowDown") return 1;
    if (event.key === "ArrowUp") return -1;
    return null;
  }
  if (event.shiftKey) return null;
  const key = latinKey(event.key, event.code, false);
  if (key === "n") return 1;
  if (key === "p") return -1;
  return null;
}

/** Something is typed there, or an open menu or a list goes by letters. */
function takesKeys(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const own = "input, textarea, select, [contenteditable], [role=menu], [role=listbox], [role=combobox], [role=dialog], [role=alertdialog]";
  return target.isContentEditable || target.closest(own) !== null;
}
