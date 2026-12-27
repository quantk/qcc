import { SquareIcon } from "lucide-react";

import type { StoppedTask } from "../../api/protocol.gen";
import { taskLabel } from "../../state/stops";
import { kindName } from "../../state/waits";
import { plural } from "../../util/format";
import { AgentReport } from "../timeline/AgentReport";
import { WAIT_ICONS } from "./waitIcons";

/** What qcc told an agent, at the user's word, of the tasks the user had stopped. */
export function StopReport(props: { tasks: readonly StoppedTask[]; text: string }) {
  const { tasks } = props;
  return (
    <AgentReport
      slot="stop-report"
      icon={<SquareIcon aria-hidden className="size-3.5! fill-current" />}
      title={`You stopped ${tasks.length === 1 ? "a task" : plural(tasks.length, "task")} of the agent`}
      text={props.text}
    >
      <ul className="flex flex-col border-t px-1 py-1 text-compact">
        {tasks.map((task) => {
          const Icon = WAIT_ICONS[task.kind];
          return (
            <li key={task.id} className="flex min-w-0 items-center gap-2 px-2 py-1">
              <Icon aria-hidden className="size-3.5 shrink-0 text-muted-foreground" />
              <span className="shrink-0 text-muted-foreground">{kindName(task.kind)}</span>
              <span className="min-w-0 truncate" title={task.label}>
                {taskLabel(task)}
              </span>
            </li>
          );
        })}
      </ul>
    </AgentReport>
  );
}
