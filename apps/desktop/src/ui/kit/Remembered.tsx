// A virtualized list unmounts what scrolls out of view; what the user did there, such as
// opening a trace, is kept here and found again when the entry comes back.

import { type ReactNode, createContext, useCallback, useContext, useMemo, useState } from "react";

type Slot = { memory: Map<string, unknown>; key: string };

const RememberedContext = createContext<Slot | null>(null);

export function Remembered(props: { memory: Map<string, unknown>; entryKey: string; children: ReactNode }) {
  const { memory, entryKey } = props;
  const slot = useMemo(() => ({ memory, key: entryKey }), [memory, entryKey]);
  return <RememberedContext value={slot}>{props.children}</RememberedContext>;
}

/** The states of a part of the entry (one step of a sub-agent), kept apart from the entry's own. */
export function RememberedScope(props: { name: string; children: ReactNode }) {
  const outer = useContext(RememberedContext);
  const slot = useMemo(() => outer && { memory: outer.memory, key: `${outer.key}/${props.name}` }, [outer, props.name]);
  return <RememberedContext value={slot}>{props.children}</RememberedContext>;
}

/** `name` tells apart the states of one entry. Outside a `Remembered` it is plain `useState`. */
export function useRemembered<T>(name: string, initial: T): [T, (value: T) => void] {
  const slot = useContext(RememberedContext);
  const id = slot ? `${slot.key}\u0000${name}` : "";
  const [value, setValue] = useState<T>(() => (slot && slot.memory.has(id) ? (slot.memory.get(id) as T) : initial));
  const remember = useCallback(
    (next: T) => {
      if (slot) slot.memory.set(id, next);
      setValue(next);
    },
    [slot, id],
  );
  return [value, remember];
}

const openId = (entryKey: string) => `${entryKey}\u0000trace-open`;

/** Opens a trace that may be scrolled out: it finds the choice here when it comes back. */
export function rememberOpen(memory: Map<string, unknown>, entryKey: string): void {
  memory.set(openId(entryKey), true);
}

/** Whether the user has opened a trace or closed it; null while they have done neither. */
export function remembersOpen(memory: ReadonlyMap<string, unknown>, entryKey: string): boolean | null {
  const open = memory.get(openId(entryKey));
  return typeof open === "boolean" ? open : null;
}
