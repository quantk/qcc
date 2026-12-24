import { describe, expect, it } from "vitest";

import type { AgentWait, Thread } from "../api/protocol.gen";
import { countdown, nextWait, showsWaits, tickMs, waitsBadgeText, waitsLine, whenText } from "./waits";

const NOW = 1_000_000;

function wait(id: string, extra: Partial<AgentWait> = {}): AgentWait {
  return { id, kind: "command", label: `wait ${id}`, ...extra };
}

describe("waits", () => {
  it("are shown only when the agent waits on something", () => {
    expect(showsWaits({ waits: [] } as unknown as Thread)).toBe(false);
    expect(showsWaits({} as Thread)).toBe(false);
    expect(showsWaits({ waits: [wait("a")] } as unknown as Thread)).toBe(true);
    // A server it left running does not bring it back.
    expect(showsWaits({ waits: [wait("a", { passive: true })] } as unknown as Thread)).toBe(false);
  });

  it("count down in a few characters", () => {
    expect(countdown(42_000)).toBe("42s");
    expect(countdown(500)).toBe("1s");
    expect(countdown(4 * 60_000 + 59_000)).toBe("4m");
    expect(countdown(65 * 60_000)).toBe("1h 5m");
    expect(countdown(2 * 3_600_000)).toBe("2h");
    expect(countdown(51 * 3_600_000)).toBe("2d 3h");
  });

  it("say when they fire, in the words of their kind", () => {
    expect(whenText(wait("t", { kind: "timer", at: NOW + 240_000 }), NOW)).toBe("fires in 4m");
    expect(whenText(wait("m", { kind: "monitor", at: NOW + 300_000 }), NOW)).toBe("gives up in 5m");
    expect(whenText(wait("c", { kind: "schedule", at: NOW + 30_000, every: "Every minute" }), NOW)).toBe(
      "every minute, next in 30s",
    );
    // A recurring one whose next run the agent did not say.
    expect(whenText(wait("c", { kind: "schedule", every: "Every minute" }), NOW)).toBe("every minute");
    // Past its time, the agent has yet to say it fired.
    expect(whenText(wait("t", { kind: "timer", at: NOW - 1 }), NOW)).toBe("due");
    // A monitor past its end has simply not been reported gone yet.
    expect(whenText(wait("m", { kind: "monitor", at: NOW - 1 }), NOW)).toBe("");
    expect(whenText(wait("b"), NOW)).toBe("");
  });

  it("put the soonest first", () => {
    const waits = [
      wait("b"),
      wait("late", { kind: "timer", at: NOW + 600_000 }),
      wait("soon", { kind: "monitor", at: NOW + 60_000 }),
      wait("past", { kind: "timer", at: NOW - 5 }),
    ];
    expect(nextWait(waits, NOW)?.id).toBe("soon");
    expect(waitsLine(waits, NOW)).toBe("Monitor, gives up in 1m (+3 more)");
    expect(waitsBadgeText(waits, NOW)).toBe("1m");
    // With no time ahead, the first one stands for all.
    expect(nextWait([wait("b"), wait("a", { kind: "agent" })], NOW)?.id).toBe("b");
    expect(waitsLine([wait("a", { kind: "agent" })], NOW)).toBe("Sub-agent");
    expect(waitsBadgeText([wait("a"), wait("b")], NOW)).toBe("2");
    expect(waitsLine([], NOW)).toBe("Nothing");
  });

  it("tick as often as the soonest countdown needs", () => {
    expect(tickMs([wait("b")], NOW)).toBeNull();
    expect(tickMs([wait("t", { kind: "timer", at: NOW + 90_000 })], NOW)).toBe(1000);
    expect(tickMs([wait("t", { kind: "timer", at: NOW + 600_000 })], NOW)).toBe(15_000);
  });
});
