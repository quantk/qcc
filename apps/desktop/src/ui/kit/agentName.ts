import { agentMark } from "../../state/selectors";
import { useApp } from "../../state/store";

/** As the user knows the agent of a thread: by its provider. */
export function useAgentName(threadId: string): string {
  return useApp((state) => {
    const thread = state.threads[threadId];
    return thread ? agentMark(state.allPlugins, thread.provider).name : "The agent";
  });
}
