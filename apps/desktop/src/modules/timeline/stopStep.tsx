import type { ReactNode } from "react";

import type { Item, Thread } from "../../api/protocol.gen";
import { stepStop } from "../../state/stops";
import { store } from "../../state/store";
import { StopButton, type StopState } from "../../ui/kit";

/** What a step's line needs so that the user can stop the task it runs, and see that they did. */
export function stopStep(props: { item: Item; thread: Thread; stoppedAt?: number; what: string }): {
  stop?: StopState;
  button: ReactNode;
} {
  const { item, thread } = props;
  if (props.stoppedAt !== undefined) return { stop: "stopped", button: null };
  const task = stepStop(item, thread);
  if (!task) return { button: null };
  if (task.stopping) return { stop: "stopping", button: null };
  return { button: <StopButton quiet labelled className="-my-1" what={props.what} onStop={() => void store().stopTask(thread.id, task.id, props.what)} /> };
}
