// The same rules as the daemon's (`qcc_domain::fork`), so the timeline can tell before asking
// why a reply cannot be forked from or rewound to.

import type { ForkSupport, ProviderCapabilities, ThreadEvent, TurnId } from "../api/protocol.gen";

export type TurnPoint = {
  turnId: TurnId;
  /** The agent's last message in it, which a fork from it is offered under. */
  replyItem?: string;
  /** Where its session stood after it, in the provider's terms. */
  point?: string;
  session?: string;
  provider: string;
  /** Which of `Turns.started` it is. */
  started: number;
  /** The sequence number of its `turn/completed`. */
  seq: number;
  /** The sequence number of the rewind that took the thread back to before it, unless undone. */
  rewound?: number;
  /** Which conversation of the thread it belongs to (see `Turns.conversation`). */
  conversation: number;
};

export type Turns = {
  /** Oldest first. */
  ended: readonly TurnPoint[];
  /** The session each turn started in, the running one included. */
  started: readonly (string | undefined)[];
  provider: string;
  session?: string;
  /** The agent's latest message in the running turn. */
  reply?: string;
  /** Counts up when the conversation is started afresh or the thread moves into another directory. */
  conversation: number;
  /** A turn is running now. */
  running: boolean;
  /** The ended turns as they were before the latest rewind, for its undoing. */
  beforeRewind?: { seq: number; ended: readonly TurnPoint[] };
};

export const emptyTurns: Turns = { ended: [], started: [], provider: "", conversation: 0, running: false };

export function applyTurns(turns: Turns, event: ThreadEvent): Turns {
  switch (event.type) {
    case "thread/created":
      return { ...turns, provider: event.thread.provider, session: event.thread.provider_session ?? undefined };
    case "session/started":
      return event.provider_session ? { ...turns, session: event.provider_session } : turns;
    case "session/identified":
      return { ...turns, session: event.provider_session };
    case "thread/agent":
      return event.provider === turns.provider ? turns : { ...turns, provider: event.provider, session: undefined };
    case "thread/reset":
    case "environment/attached":
      return { ...turns, session: undefined, conversation: turns.conversation + 1 };
    case "thread/rewound": {
      const ended = turns.ended.map((turn) => {
        const rewound = markRewound(turn.seq, turn.rewound, event.turn_seq, event.seq);
        return rewound === turn.rewound ? turn : { ...turn, rewound };
      });
      return { ...turns, session: event.provider_session, ended, beforeRewind: { seq: event.seq, ended: turns.ended } };
    }
    case "thread/rewind-undone": {
      // Nothing happened to the conversation since the rewind: the turns are as they were before it.
      const before = turns.beforeRewind?.seq === event.rewind_seq ? turns.beforeRewind.ended : turns.ended;
      return { ...turns, session: event.provider_session ?? undefined, ended: before, beforeRewind: undefined };
    }
    case "turn/started":
      return { ...turns, started: [...turns.started, turns.session], reply: undefined, running: true };
    case "item/completed":
      return event.item.type === "agentMessage" ? { ...turns, reply: event.item.id } : turns;
    case "turn/completed": {
      // A turn the journal saw end without starting counts as started now.
      const started =
        turns.started.length === turns.ended.length ? [...turns.started, turns.session] : turns.started;
      const ended: TurnPoint = {
        turnId: event.turn_id,
        replyItem: turns.reply,
        point: event.point ?? undefined,
        session: turns.session,
        provider: turns.provider,
        started: started.length - 1,
        seq: event.seq,
        conversation: turns.conversation,
      };
      return { ...turns, started, ended: [...turns.ended, ended], reply: undefined, running: false };
    }
    default:
      return turns;
  }
}

/**
 * The mark of something at `seq` after the rewind at `rewind` back to the turn that ended at `turn`
 * (`qcc_domain::mark_rewound`): what came after that turn is rewound now, and what came before it and
 * was rewound only after it is in the conversation again.
 */
export function markRewound(seq: number, mark: number | undefined, turn: number, rewind: number): number | undefined {
  if (mark !== undefined && seq <= turn && mark > turn) return undefined;
  if (mark === undefined && seq > turn && seq < rewind) return rewind;
  return mark;
}

/** No turn of the same session started after this one, the running one included. */
export function isLatest(turns: Turns, turn: TurnPoint): boolean {
  return !turns.started.slice(turn.started + 1).includes(turn.session);
}

export type Agent = { name: string; capabilities: ProviderCapabilities };

export function forkBlocker(turns: Turns, turn: TurnPoint, agent: Agent | undefined): string | null {
  if (!agent) return `No plugin provides ${turn.provider} now`;
  const fork: ForkSupport = agent.capabilities.fork ?? "none";
  if (fork === "none" || !agent.capabilities.resume) return `${agent.name} cannot fork a conversation`;
  if (!turn.point || !turn.session) {
    return "This reply has no point to fork from: it came before qcc could fork, or the agent did not say where its session stood";
  }
  if (fork === "latest" && !isLatest(turns, turn)) {
    return `${agent.name} forks a conversation only from its latest reply`;
  }
  return null;
}

/** Why the thread cannot be rewound to `turn`; null when it can. `provider` is the thread's agent now. */
export function rewindBlocker(turns: Turns, turn: TurnPoint, provider: string, agent: Agent | undefined): string | null {
  if (turns.running) return "A turn is running: stop it, or wait for it to end, before rewinding";
  if (turn.conversation !== turns.conversation) {
    return "The conversation was started afresh, or the thread moved into another directory, after this reply: fork from it instead";
  }
  if (turn.provider !== provider) {
    return `The thread works with another agent now; this reply is ${turn.provider}'s: fork from it instead`;
  }
  if (!agent) return `No plugin provides ${turn.provider} now`;
  const fork: ForkSupport = agent.capabilities.fork ?? "none";
  if (fork === "none" || !agent.capabilities.resume) return `${agent.name} cannot go back in a conversation`;
  if (!turn.point || !turn.session) {
    return "This reply has no point to go back to: it came before qcc could fork or rewind, or the agent did not say where its session stood";
  }
  if (fork === "latest" && !isLatest(turns, turn)) return `${agent.name} can go back only to its latest reply`;
  return null;
}

export function turnOfReply(turns: Turns, itemId: string): TurnPoint | undefined {
  return turns.ended.find((turn) => turn.replyItem === itemId);
}
