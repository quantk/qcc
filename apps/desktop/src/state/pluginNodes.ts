// What the plugin UI nodes that lay a view out need besides drawing: days of a
// timeline in the user's time zone, the lines a `diff` changed, the open detail of
// a `split`.

export type DiffLine = { kind: "same" | "removed" | "added"; text: string };

/**
 * The lines of `before` and `after` with what changed between them marked: the lines both
 * start and end with stay, the rest of `before` is removed and the rest of `after` added.
 * An edit of memory or a setting changes a few lines in one place, which this shows as well
 * as a full line diff would.
 */
export function diffLines(before: string, after: string): DiffLine[] {
  const old = before === "" ? [] : before.split("\n");
  const now = after === "" ? [] : after.split("\n");
  let start = 0;
  while (start < old.length && start < now.length && old[start] === now[start]) start++;
  let end = 0;
  while (end < old.length - start && end < now.length - start && old[old.length - 1 - end] === now[now.length - 1 - end]) end++;
  const same = (text: string): DiffLine => ({ kind: "same", text });
  return [
    ...old.slice(0, start).map(same),
    ...old.slice(start, old.length - end).map((text): DiffLine => ({ kind: "removed", text })),
    ...now.slice(start, now.length - end).map((text): DiffLine => ({ kind: "added", text })),
    ...old.slice(old.length - end).map(same),
  ];
}

function startOfDay(ms: number): number {
  const date = new Date(ms);
  date.setHours(0, 0, 0, 0);
  return date.getTime();
}

/** The local day of `ms`, as a key that tells days apart. */
export function dayKey(ms: number): number {
  return startOfDay(ms);
}

/** "Today", "Yesterday", "Dec 11", or "Dec 11, 2025" for another year. */
export function dayLabel(ms: number, now: number): string {
  const day = startOfDay(ms);
  const today = startOfDay(now);
  if (day === today) return "Today";
  if (day === startOfDay(today - 1)) return "Yesterday";
  const sameYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", ...(sameYear ? {} : { year: "numeric" }) });
}

/** The heading over a day of a timeline: "Today · December 13", "December 11". */
export function dayHeading(ms: number, now: number): string {
  const sameYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
  const date = new Date(ms).toLocaleDateString(undefined, { month: "long", day: "numeric", ...(sameYear ? {} : { year: "numeric" }) });
  const day = startOfDay(ms);
  const today = startOfDay(now);
  if (day === today) return `Today · ${date}`;
  if (day === startOfDay(today - 1)) return `Yesterday · ${date}`;
  return date;
}

/** "11:15", in the user's own clock format. */
export function timeOfDay(ms: number): string {
  return new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

/** A time in milliseconds a node carries, or null for anything else. */
export function timeOf(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 ? value : null;
}

/** Items in order, cut where the day of `at` changes; items without a time stay in the day before them. */
export function byDay<T>(items: readonly T[], at: (item: T) => number | null): { day: number | null; items: T[] }[] {
  const days: { day: number | null; items: T[] }[] = [];
  for (const item of items) {
    const ms = at(item);
    const day = ms === null ? (days.at(-1)?.day ?? null) : dayKey(ms);
    const last = days.at(-1);
    if (last && last.day === day) last.items.push(item);
    else days.push({ day, items: [item] });
  }
  return days;
}

type Fields = Record<string, unknown>;

const isNode = (value: unknown): value is Fields => typeof value === "object" && value !== null && !Array.isArray(value);

/**
 * The first `split` in a tree that has a detail open, searched no deeper than `maxDepth`:
 * on a narrow screen that detail is drawn instead of the whole view.
 */
export function openSplit(node: unknown, maxDepth: number, depth = 0): Fields | null {
  if (!isNode(node) || depth > maxDepth) return null;
  if (node.type === "split") {
    if (isNode(node.detail)) return node;
    return openSplit(node.master, maxDepth, depth + 1);
  }
  if (!Array.isArray(node.children)) return null;
  for (const child of node.children) {
    const found = openSplit(child, maxDepth, depth + 1);
    if (found) return found;
  }
  return null;
}

type Tree = Record<string, unknown>;

const nodeOf = (value: unknown): Tree | null =>
  typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Tree) : null;

const childrenOfNode = (value: unknown): unknown[] => {
  const children = nodeOf(value)?.children;
  return Array.isArray(children) ? children : [];
};

const titles = (value: unknown) => {
  const node = nodeOf(value);
  return node?.type === "heading" && typeof node.description === "string" ? node : null;
};

export type ScreenHead = {
  title: string;
  description: string;
  /** The nodes beside the heading. */
  actions: unknown[];
  /** The tree without its head. */
  body: unknown;
};

/**
 * The head of a plugin's screen: a `stack` or `column` that opens with a heading that has a
 * description, alone or first in a `row` with what can be done there.
 */
export function screenHead(tree: unknown): ScreenHead | null {
  const root = nodeOf(tree);
  if (root?.type !== "stack" && root?.type !== "column") return null;
  const [first, ...rest] = childrenOfNode(root);
  const row = nodeOf(first)?.type === "row" ? childrenOfNode(first) : [first];
  const heading = titles(row[0]);
  if (!heading) return null;
  return {
    title: typeof heading.text === "string" ? heading.text : "",
    description: heading.description as string,
    actions: row.slice(1).filter((node) => nodeOf(node)?.type !== "spacer"),
    body: { ...root, children: rest },
  };
}

/** A row of nothing but buttons right after a `form` holds the form's other actions. */
export function formActions(next: unknown): unknown[] | null {
  if (nodeOf(next)?.type !== "row") return null;
  const children = childrenOfNode(next);
  return children.length > 0 && children.every((child) => nodeOf(child)?.type === "button") ? children : null;
}
