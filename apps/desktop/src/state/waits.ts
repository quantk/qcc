import type { AgentWait, Thread, WaitKind } from "../api/protocol.gen";

const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;

/** What brings the agent back when it ends; not a server it merely left running. */
export function waitsOf(thread: Thread): readonly AgentWait[] {
  return (thread.waits ?? []).filter((wait) => !wait.passive);
}

export function showsWaits(thread: Thread): boolean {
  return waitsOf(thread).length > 0;
}

export function kindName(kind: WaitKind): string {
  switch (kind) {
    case "command":
      return "Command";
    case "monitor":
      return "Monitor";
    case "agent":
      return "Sub-agent";
    case "timer":
      return "Timer";
    case "schedule":
      return "Scheduled prompt";
    case "other":
      return "Background task";
  }
}

/** A time to go, short: `42s`, `4m`, `1h 5m`, `2d 3h`. */
export function countdown(ms: number): string {
  const left = Math.max(0, ms);
  if (left < MINUTE) return `${Math.ceil(left / SECOND)}s`;
  if (left < HOUR) return `${Math.floor(left / MINUTE)}m`;
  if (left < 24 * HOUR) {
    const minutes = Math.floor((left % HOUR) / MINUTE);
    return minutes ? `${Math.floor(left / HOUR)}h ${minutes}m` : `${Math.floor(left / HOUR)}h`;
  }
  return `${Math.floor(left / (24 * HOUR))}d ${Math.floor((left % (24 * HOUR)) / HOUR)}h`;
}

function ahead(wait: AgentWait, now: number): wait is AgentWait & { at: number } {
  return wait.at != null && wait.at > now;
}

/** `due`: the time has passed and the agent has not said yet. */
export function whenText(wait: AgentWait, now: number): string {
  const parts: string[] = [];
  if (wait.every) parts.push(wait.every.toLowerCase());
  if (ahead(wait, now)) {
    const verb = wait.kind === "monitor" ? "gives up" : wait.every ? "next" : "fires";
    parts.push(`${verb} in ${countdown(wait.at - now)}`);
  } else if (wait.at != null && wait.kind !== "monitor" && !wait.every) {
    parts.push("due");
  }
  return parts.join(", ");
}

export function nextWait(waits: readonly AgentWait[], now: number): AgentWait | null {
  let next: AgentWait | null = null;
  for (const wait of waits) {
    if (!ahead(wait, now)) continue;
    if (next === null || wait.at < (next.at ?? Infinity)) next = wait;
  }
  return next ?? waits[0] ?? null;
}

export function waitsLine(waits: readonly AgentWait[], now: number): string {
  const next = nextWait(waits, now);
  if (next === null) return "Nothing";
  const when = whenText(next, now);
  const first = `${kindName(next.kind)}${when ? `, ${when}` : ""}`;
  return waits.length > 1 ? `${first} (+${waits.length - 1} more)` : first;
}

export function waitsBadgeText(waits: readonly AgentWait[], now: number): string {
  const next = nextWait(waits, now);
  if (next && ahead(next, now)) return countdown(next.at - now);
  return String(waits.length);
}

/** null: no countdown to keep ticking. */
export function tickMs(waits: readonly AgentWait[], now: number): number | null {
  const left = waits.filter((wait) => ahead(wait, now)).map((wait) => (wait.at ?? 0) - now);
  if (left.length === 0) return null;
  return Math.min(...left) < 2 * MINUTE ? SECOND : 15 * SECOND;
}
