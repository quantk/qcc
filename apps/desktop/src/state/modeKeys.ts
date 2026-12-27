// Keys of the Vim mode as text, as Vim writes them: `j`, `gg`, `<C-d>`, `<Enter>`. What is pressed
// is read as the same tokens, and a sequence of them with a count in front finds its binding.

import { latinKey } from "../../electron/shared.mjs";

const NAMED: Readonly<Record<string, string>> = {
  Enter: "<Enter>",
  " ": "<Space>",
  Escape: "<Esc>",
  ArrowLeft: "<Left>",
  ArrowRight: "<Right>",
  ArrowUp: "<Up>",
  ArrowDown: "<Down>",
};

type Pressed = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"> &
  Partial<Pick<KeyboardEvent, "getModifierState" | "isComposing">>;

/** Null for what no binding can name: a modifier alone, a key with Alt or Cmd, a letter being composed. */
export function pressedToken(event: Pressed): string | null {
  if (event.isComposing) return null;
  // AltGr types a sign on many layouts, and Windows reports it as Ctrl with Alt.
  const signs = event.getModifierState?.("AltGraph") ?? false;
  const control = event.ctrlKey && !signs;
  if (event.metaKey || (event.altKey && !signs)) return null;
  const name = NAMED[event.key];
  if (name) return control || event.shiftKey ? null : name;
  if ([...event.key].length !== 1) return null;
  // Cyrillic layouts have a comma, a sign and not a letter, where a US keyboard has "?".
  const key =
    event.key === "," && event.code === "Slash" && event.shiftKey ? "?" : latinKey(event.key, event.code, event.shiftKey);
  return control ? `<C-${key.toLowerCase()}>` : key;
}

/** `gg` is two keys, `<C-d>` one. */
export function tokensOf(keys: string): string[] {
  return keys.match(/<[^<>\s]+>|./gsu) ?? [];
}

const LABELS: Readonly<Record<string, string>> = { "<Left>": "←", "<Right>": "→", "<Up>": "↑", "<Down>": "↓" };

/** As the help shows it: `<C-d>` is `Ctrl+D`. */
export function keysLabel(keys: string): string {
  return tokensOf(keys)
    .map((token) => LABELS[token] ?? token.replace(/^<C-(.+)>$/, (_, key: string) => `Ctrl+${key.toUpperCase()}`).replace(/^<(.+)>$/, "$1"))
    .join("");
}

export type Pending = { count: string; keys: readonly string[] };

export const NOTHING_PENDING: Pending = { count: "", keys: [] };

export const pendingText = ({ count, keys }: Pending): string => count + keysLabel(keys.join(""));

export type Bound = { keys: readonly string[] };

export type Press<B> =
  /** Nobody's key: whoever else wants it may have it. */
  | { type: "none" }
  | { type: "pending"; pending: Pending }
  /** It ends a sequence that means nothing, as in Vim. */
  | { type: "dropped" }
  | { type: "run"; binding: B; count: number | null };

/** More would be a slip of the finger, and moves are done one by one. */
const MAX_COUNT = 999;

/** `bindings` in the order they are asked: the first to have the sequence gets it. */
export function press<B extends Bound>(pending: Pending, token: string, bindings: readonly B[]): Press<B> {
  if (pending.keys.length === 0 && (/^[1-9]$/.test(token) || (token === "0" && pending.count !== ""))) {
    return { type: "pending", pending: { count: pending.count + token, keys: [] } };
  }
  const keys = [...pending.keys, token];
  const starts = (sequence: string) => {
    const tokens = tokensOf(sequence);
    return tokens.length >= keys.length && keys.every((key, index) => key === tokens[index]) ? tokens.length : 0;
  };
  let longer = false;
  for (const binding of bindings) {
    for (const sequence of binding.keys) {
      const length = starts(sequence);
      if (length === keys.length) {
        const count = pending.count === "" ? null : Math.min(MAX_COUNT, Number(pending.count));
        return { type: "run", binding, count };
      }
      if (length > 0) longer = true;
    }
  }
  if (longer) return { type: "pending", pending: { count: pending.count, keys } };
  return pending.keys.length > 0 || pending.count !== "" ? { type: "dropped" } : { type: "none" };
}

/** Where keys mean what they do: in the zone that has them, or in every one. */
export type KeyContext = "window" | "list" | "timeline" | "panel" | "screen";

export const KEY_CONTEXTS: readonly { context: KeyContext; title: string }[] = [
  { context: "window", title: "Everywhere" },
  { context: "timeline", title: "Timeline" },
  { context: "list", title: "Thread list" },
  { context: "panel", title: "Side panel" },
  { context: "screen", title: "Other screens" },
];

/** Something that may change while nothing else does, as `useSyncExternalStore` takes it. */
export type Condition = { get(): boolean; subscribe(listener: () => void): () => void };

type Placed = Bound & { context: KeyContext | readonly KeyContext[]; when?: Condition };

const isOf = (binding: Placed, context: KeyContext) =>
  typeof binding.context === "string" ? binding.context === context : binding.context.includes(context);

/** What is asked for a key pressed in `context`: its own bindings, then those of the whole window. */
export function bindingsIn<B extends Placed>(bindings: readonly B[], context: KeyContext): B[] {
  const there = bindings.filter(({ when }) => when === undefined || when.get());
  return [...there.filter((binding) => isOf(binding, context)), ...there.filter((binding) => isOf(binding, "window"))];
}

/** Without those whose first key, the one a hint shows, goes to a binding asked before them. */
export function reachable<B extends Bound>(bindings: readonly B[]): B[] {
  const taken = new Set<string>();
  return bindings.filter(({ keys }) => {
    const free = !taken.has(keys[0]!);
    for (const each of keys) taken.add(each);
    return free;
  });
}

/** For the help, under headings: what works in two places alike is told once. */
export function bindingsByContext<B extends Placed>(bindings: readonly B[]): { title: string; bindings: B[] }[] {
  const groups = new Map<string, B[]>();
  for (const binding of bindings) {
    const titles = KEY_CONTEXTS.filter(({ context }) => isOf(binding, context)).map(({ title }) => title);
    const title = titles.map((each, index) => (index === 0 ? each : each.toLowerCase())).join(", ");
    groups.set(title, [...(groups.get(title) ?? []), binding]);
  }
  const place = (title: string) => KEY_CONTEXTS.findIndex((each) => title.startsWith(each.title));
  return [...groups].map(([title, bindings]) => ({ title, bindings })).sort((a, b) => place(a.title) - place(b.title));
}
