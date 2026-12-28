// Asking an agent for its skills and commands means running it (Claude Code, Codex) or reading its
// folders (opencode), so answers are kept and revalidated in the background (stale-while-revalidate),
// at most once per few seconds per thread.

import type { AgentCommand, AgentSkill, ProviderId, ThreadId } from "../api/protocol.gen";

export type AgentCatalog = { skills: readonly AgentSkill[]; commands: readonly AgentCommand[] };

/** What one look found: `null` for a list whose request failed. */
export type CatalogAnswer = { [list in keyof AgentCatalog]: AgentCatalog[list] | null };

/** `refresh` makes the daemon ask the agent instead of using what it kept. */
export type CatalogFetch = (provider: ProviderId, thread: ThreadId, refresh: boolean) => Promise<CatalogAnswer>;

const NOTHING: CatalogAnswer = { skills: null, commands: null };

const shown = (known: CatalogAnswer): AgentCatalog => ({ skills: known.skills ?? [], commands: known.commands ?? [] });

type Entry = {
  /** A list is `null` until a request for it succeeds; a later failure does not take it away. */
  known: CatalogAnswer;
  pending: Promise<CatalogAnswer> | null;
  /** Whether the first look is over, whatever it found. */
  looked: boolean;
  /** When the agent was last asked, in ms. */
  asked: number;
};

export class AgentCatalogs {
  private entries = new Map<string, Entry>();
  private listeners = new Set<() => void>();

  constructor(
    private readonly fetch: CatalogFetch,
    /** The least time between two looks for one thread, in ms. */
    private readonly interval = 3000,
    private readonly now: () => number = Date.now,
  ) {}

  /**
   * Only the first look at a thread is waited for: the list of completions asks on every keystroke. Later
   * calls answer with what is known, and a list whose request failed is asked for again in the background.
   */
  get(provider: ProviderId, thread: ThreadId): Promise<AgentCatalog> {
    const key = `${provider}\n${thread}`;
    let entry = this.entries.get(key);
    if (!entry) {
      entry = { known: NOTHING, pending: null, looked: false, asked: -Infinity };
      this.entries.set(key, entry);
      return this.ask(key, entry, provider, thread, false).then(shown);
    }
    if (!entry.looked && entry.pending) return entry.pending.then(shown);
    const failed = !entry.known.skills || !entry.known.commands;
    if (failed && this.now() - entry.asked >= this.interval) void this.ask(key, entry, provider, thread, false);
    return Promise.resolve(shown(entry.known));
  }

  /** Listeners hear only of an answer that differs from what was known. */
  revalidate(provider: ProviderId, thread: ThreadId): void {
    const key = `${provider}\n${thread}`;
    const entry = this.entries.get(key);
    if (!entry) {
      // What the daemon kept may be old: once it is shown, the agent is asked.
      void this.get(provider, thread).then(() => {
        const fresh = this.entries.get(key);
        if (fresh) fresh.asked = -Infinity;
        this.revalidate(provider, thread);
      });
      return;
    }
    if (entry.pending || this.now() - entry.asked < this.interval) return;
    void this.ask(key, entry, provider, thread, true);
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** The daemon went away and may come back with other agents. */
  clear(): void {
    this.entries.clear();
  }

  private ask(key: string, entry: Entry, provider: ProviderId, thread: ThreadId, refresh: boolean): Promise<CatalogAnswer> {
    if (entry.pending) return entry.pending;
    entry.asked = this.now();
    entry.pending = this.fetch(provider, thread, refresh)
      .catch(() => NOTHING)
      .then((got) => {
        const before = shown(entry.known);
        entry.known = { skills: got.skills ?? entry.known.skills, commands: got.commands ?? entry.known.commands };
        entry.pending = null;
        // The callers of the first look wait for it, so there is nobody else to tell.
        const news = entry.looked && !sameCatalog(before, shown(entry.known));
        entry.looked = true;
        if (news && this.entries.get(key) === entry) this.listeners.forEach((listener) => listener());
        return entry.known;
      });
    return entry.pending;
  }
}

function sameCatalog(a: AgentCatalog, b: AgentCatalog): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
