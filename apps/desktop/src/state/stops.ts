// Pure: which tasks of the agent the user can stop, which are being stopped, and what is
// said of the stopped ones. The timeline and the bar over the composer read the same thread.

import type { AgentWait, Item, StoppedTask, Thread } from "../api/protocol.gen";
import { commandLabel } from "./shell";

export type TaskStop = {
  /** The agent's id of the task, to stop it by. */
  id: string;
  /** Asked for, and the agent has not said yet that the task ended. */
  stopping: boolean;
};

export function isStopping(thread: Thread, task: string): boolean {
  return (thread.stopping ?? []).some((stopping) => stopping.id === task);
}

/** The task a step runs: named by the step itself, or by the sub-agent it started. */
function taskOf(item: Item): string | undefined {
  return item.task?.id ?? (item.type === "tool" ? (item.subagent?.wait ?? undefined) : undefined);
}

/** `null` where there is nothing to stop: it ended, or its agent has no way to. */
export function stepStop(item: Item, thread: Thread): TaskStop | null {
  const id = taskOf(item);
  if (id === undefined) return null;
  const wait = (thread.waits ?? []).find((known) => known.id === id);
  const running = item.status === "pending" || wait !== undefined;
  if (!running) return null;
  const stopping = isStopping(thread, id);
  const can = wait?.can_stop || (item.status === "pending" && item.task?.can_stop);
  return stopping || can ? { id, stopping } : null;
}

export function waitStop(wait: AgentWait, thread: Thread): TaskStop | null {
  const stopping = isStopping(thread, wait.id);
  return stopping || wait.can_stop ? { id: wait.id, stopping } : null;
}

/** Whether the step is the one that ran a task the user stopped. */
export function ranTask(item: Item, task: StoppedTask): boolean {
  return task.item_id ? item.id === task.item_id : taskOf(item) === task.id;
}

/** The stopped background tasks an agent at rest has not heard of. */
export function untoldStops(thread: Thread): readonly StoppedTask[] {
  if (thread.status === "active") return [];
  return (thread.stopped ?? []).filter((task) => task.background);
}

/** What the agent calls a task, or the command it is. */
export function taskLabel(task: Pick<StoppedTask, "kind" | "label">): string {
  return task.kind === "command" ? commandLabel(task.label) : task.label.trim().split("\n")[0]!;
}

export function stoppedTitle(tasks: readonly StoppedTask[]): string {
  if (tasks.length !== 1) return `Stopped ${tasks.length} background tasks`;
  return `Stopped ${taskLabel(tasks[0]!) || "a background task"}`;
}
