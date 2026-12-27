// How terminals are told of outside of them: their tabs, the thread's row, the panel's first page.

import { ShieldQuestionIcon, SquareTerminalIcon } from "lucide-react";
import { useMemo } from "react";

import type { Terminal, Thread } from "../../api/protocol.gen";
import type { TabParams } from "../../state/openTabs";
import { agentMark } from "../../state/selectors";
import { useApp } from "../../state/store";
import { terminalName, terminalTitle, terminalsOf } from "../../state/terminals";
import { AgentMarkView, useAgentName } from "../../ui/kit";
import type { Glance, TabMarkProps, ThreadContext, ViewBadge } from "../../ui/registry";
import { idOf, showTerminal, useTerminals } from "./live";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const useTerminal = (params: TabParams): Terminal | undefined => useTerminals(({ all }) => all?.[idOf(params)]);

const NONE = {};

function useTerminalsOf(thread: string): Terminal[] {
  const all = useTerminals((state) => state.all ?? NONE);
  return useMemo(() => terminalsOf(all, thread), [all, thread]);
}

/** Whose it is: the agent's have its mark. */
export function TerminalMark({ params, threadId, className }: TabMarkProps) {
  const terminal = useTerminal(params);
  const plugins = useApp((state) => state.allPlugins);
  const provider = useApp((state) => state.threads[threadId]?.provider);
  if (terminal?.opened_by !== "agent" || !provider) return <SquareTerminalIcon className={className} />;
  return <AgentMarkView mark={agentMark(plugins, provider)} className={cn(className, "text-primary")} />;
}

export function useTerminalTitle(params: TabParams): string {
  const terminal = useTerminal(params);
  return terminal ? terminalTitle(terminal) : "Terminal";
}

export function useTerminalHint(params: TabParams, thread: string): string {
  const terminal = useTerminal(params);
  const agent = useAgentName(thread);
  if (!terminal) return "Terminal";
  const opened = terminal.opened_by === "agent" ? `opened by ${agent}` : "opened by you";
  return [`${terminalName(terminal)}, ${opened}`, terminal.title, terminal.exited ? "The shell has ended" : terminal.running].filter(Boolean).join("\n");
}

export function useTerminalBadge(params: TabParams, thread: string): ViewBadge | null {
  const terminal = useTerminal(params);
  const agent = useAgentName(thread);
  if (terminal?.question) return { count: 1, tone: "attention", label: `${agent} asks to use this terminal` };
  return terminal?.agent_active ? { count: 0, dot: true, label: `${agent} is working in it` } : null;
}

/** In the sidebar: the agent of a thread waits to be let into a terminal. */
export function TerminalBadge({ thread }: { thread: Thread }) {
  const asks = useTerminalsOf(thread.id).some(({ question }) => question);
  const agent = useAgentName(thread.id);
  return asks && <ShieldQuestionIcon role="img" aria-label={`${agent} asks to use a terminal`} className="size-3.5 text-(--blue)" />;
}

/** What runs in the terminals of a thread. */
export function useTerminalsGlance({ thread }: ThreadContext): Glance | null {
  const running = useTerminalsOf(thread.id).filter((terminal) => terminal.running);
  if (running.length === 0) return null;
  return {
    cards: running.map((terminal) => ({
      key: terminal.id,
      title: terminalTitle(terminal),
      text: "Running in a terminal",
      open: () => showTerminal(terminal),
    })),
  };
}

/** Where the user has pinned the terminals as one: the list of them. */
export function TerminalList({ thread, open }: { thread: Thread; open: (thread: string) => void }) {
  const terminals = useTerminalsOf(thread.id);
  return (
    <div className="flex flex-col gap-1 p-3">
      {terminals.map((terminal) => (
        <Button key={terminal.id} variant="ghost" className="justify-start font-normal" onClick={() => showTerminal(terminal)}>
          <TerminalMark params={{ terminal: terminal.id }} threadId={thread.id} />
          <span className="min-w-0 truncate">{terminalTitle(terminal)}</span>
        </Button>
      ))}
      <Button variant="outline" className="self-start" onClick={() => open(thread.id)}>
        New terminal
      </Button>
    </div>
  );
}
