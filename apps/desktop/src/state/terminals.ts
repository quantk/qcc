// Terminals of threads as the daemon tells of them, in words of the window. The shells and their
// screens live in the daemon; `modules/terminal` draws them.

import type { Terminal, TerminalExit, TerminalKeys, TerminalWish } from "../api/protocol.gen";
import type { ClosedTab } from "./openTabs";

export const TERMINAL_TAB = "terminal";

export const terminalTab = (id: string): ClosedTab => ({ kind: TERMINAL_TAB, key: id, params: { terminal: id } });

export type TerminalsById = Readonly<Record<string, Terminal>>;

/** Of a thread, in the order they were opened. */
export function terminalsOf(all: TerminalsById, thread: string): Terminal[] {
  return Object.values(all)
    .filter((terminal) => terminal.thread_id === thread)
    .sort((a, b) => a.number - b.number);
}

export const terminalName = ({ name, number }: Terminal): string => name ?? `Terminal ${number}`;

export const terminalTitle = (terminal: Terminal): string =>
  terminal.running ? `${terminalName(terminal)}: ${terminal.running}` : terminalName(terminal);

export type RunningPrograms = { thread: string; programs: string[] };

/** What would be ended with the terminals of the threads, for each that has something. */
export function runningIn(all: TerminalsById, threads: readonly string[]): RunningPrograms[] {
  return threads.flatMap((thread) => {
    const programs = terminalsOf(all, thread).flatMap(({ running }) => running ?? []);
    return programs.length > 0 ? [{ thread, programs }] : [];
  });
}

export function exitText({ code, signal }: TerminalExit): string {
  if (signal) return `The shell was ended by signal ${signal}`;
  return code ? `The shell ended with code ${code}` : "The shell has ended";
}

const typed = (keys: TerminalKeys): string => (keys.key !== undefined ? `⟨${keys.key}⟩` : keys.text);

/** What the agent wants to do, as a title of the question, and what exactly it would type. */
export function wishText(wish: TerminalWish): { asks: string; types: string | null } {
  switch (wish.to) {
    case "run":
      return { asks: "wants to run a command in", types: wish.command };
    case "send":
      return { asks: "wants to type in", types: wish.input.map(typed).join("") };
    case "close":
      return { asks: "wants to close", types: null };
  }
}

/** The selection of a terminal as a part of a message: fenced, whatever is in it. */
export function quotedOutput(name: string, selection: string): string {
  const lines = selection.replace(/\r\n?/g, "\n").split("\n").map((line) => line.trimEnd());
  while (lines[0] === "") lines.shift();
  while (lines.at(-1) === "") lines.pop();
  if (lines.length === 0) return "";
  const longest = Math.max(2, ...lines.flatMap((line) => [...line.matchAll(/`+/g)].map(([ticks]) => ticks.length)));
  const fence = "`".repeat(longest + 1);
  return `${name}:\n${fence}\n${lines.join("\n")}\n${fence}\n`;
}
