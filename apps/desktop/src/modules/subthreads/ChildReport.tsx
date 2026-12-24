import { BellIcon } from "lucide-react";

import type { Thread, ThreadId } from "../../api/protocol.gen";
import { useApp } from "../../state/store";
import { isSettled, subthreadState } from "../../state/subthreads";
import { plural } from "../../util/format";
import { useNow } from "../../util/useNow";
import { AgentReport } from "../timeline/AgentReport";
import { SubthreadRow } from "./SubthreadsTrace";

/** What qcc told an agent when threads it started finished, with a row per thread that opens it. */
export function ChildReport(props: { threads: readonly ThreadId[]; text: string }) {
  const known = useApp((state) => state.threads);
  const threads = props.threads.map((id) => known[id]).filter((thread): thread is Thread => !!thread);
  const running = threads.some((thread) => !isSettled(subthreadState(thread)));
  const now = useNow(running ? 1000 : null);
  return (
    <AgentReport
      slot="child-report"
      icon={<BellIcon aria-hidden />}
      title={props.threads.length === 1 ? "A subthread finished" : `${plural(props.threads.length, "subthread")} finished`}
      text={props.text}
    >
      {threads.length > 0 && (
        <ul className="flex flex-col gap-0.5 border-t px-1 py-1">
          {threads.map((thread) => (
            <li key={thread.id}>
              <SubthreadRow thread={thread} now={now} compact />
            </li>
          ))}
        </ul>
      )}
    </AgentReport>
  );
}
