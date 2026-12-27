// The line along the bottom of the window: the mode, where the keys go and what of a command is
// typed; at the right a few keys that work there and the cursor's place in the timeline.

import { useCallback, useSyncExternalStore } from "react";

import { type Zone, useKeyMode } from "../../state/keyMode";
import { type KeyContext, NOTHING_PENDING, bindingsIn, keysLabel, press, reachable } from "../../state/modeKeys";
import { useApp } from "../../state/store";
import { cursorPlace } from "../../state/timelineCursor";
import { type ModeKey, useUi } from "../../ui/registry";
import { toNormal } from "./dom";
import { cn } from "@/lib/utils";

const ZONE_NAMES: Readonly<Record<Zone, string>> = { list: "Threads", main: "Timeline", panel: "Side panel" };

/** Draws again as a key comes to be there or not. */
function useConditions(bindings: readonly ModeKey[]): void {
  const subscribe = useCallback(
    (listener: () => void) => {
      const stops = bindings.flatMap(({ when }) => (when ? [when.subscribe(listener)] : []));
      return () => stops.forEach((stop) => stop());
    },
    [bindings],
  );
  useSyncExternalStore(subscribe, () => bindings.map(({ when }) => (when?.get() === false ? 0 : 1)).join(""));
}

export function StatusLine() {
  const normal = useKeyMode((state) => state.mode === "normal");
  const zone = useKeyMode((state) => state.zone);
  const pending = useKeyMode((state) => state.pending);
  const selected = useApp((state) => state.selected);
  const view = useApp((state) => state.view);
  const screen = useUi((snapshot) => snapshot.blocks).find((block) => block.id === view)?.title;
  const place = useSyncExternalStore(cursorPlace.subscribe, cursorPlace.get);
  const bindings = useUi((snapshot) => snapshot.modeKeys);

  const context: KeyContext = zone !== "main" ? zone : place ? "timeline" : "screen";
  useConditions(bindings);
  const there = bindingsIn(bindings, context);
  const hints = !normal
    ? []
    : reachable(there).flatMap(({ id, keys, hint }) => {
        const said = typeof hint === "function" ? hint() : hint;
        return said ? [{ id, said, keys: keysLabel(keys[0]!) }] : [];
      });

  return (
    <div className="@container flex h-6 items-stretch overflow-hidden border-t bg-card font-mono text-xs text-muted-foreground" aria-label="Status line" role="group">
      <button
        type="button"
        data-slot="status-mode"
        tabIndex={-1}
        className={cn("flex-none px-2.5 font-semibold tracking-wide outline-none", normal ? "bg-primary text-primary-foreground" : "bg-muted text-muted-foreground")}
        title={normal ? "Letters are commands, ? lists them · i to type" : "Letters are typed · Esc for commands"}
        // The press would take the focus from the field, and the mode with it.
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => {
          if (!normal) return toNormal();
          const insert = press(NOTHING_PENDING, "i", there);
          if (insert.type === "run") insert.binding.run(null);
        }}
      >
        {normal ? "NORMAL" : "INSERT"}
      </button>
      {normal && (
        <span className="hidden flex-none items-center pl-3 @min-[22rem]:flex">
          {zone === "main" && selected === null ? (screen ?? "Screen") : ZONE_NAMES[zone]}
        </span>
      )}
      <span className="flex flex-none items-center pl-3 font-semibold text-foreground">{pending}</span>
      {/* What does not fit goes to a second line, which is out of sight. */}
      <span className="flex min-w-0 flex-1 flex-wrap justify-end gap-x-3 overflow-hidden px-3 leading-[23px]">
        {hints.map(({ id, said, keys }) => (
          <span key={id} className="whitespace-nowrap">
            <span className="text-foreground">{keys}</span> {said}
          </span>
        ))}
      </span>
      {place && (
        <span className="hidden flex-none items-center pr-3 tabular-nums @min-[22rem]:flex" title="Where the cursor is among the messages and steps">
          {place.at}/{place.of}
        </span>
      )}
    </div>
  );
}
