import { GlobeIcon, ShieldQuestionIcon } from "lucide-react";

import type { Thread } from "../../api/protocol.gen";
import { pageId, siteName } from "../../state/browser";
import { ONLY_PAGE, type TabParams } from "../../state/openTabs";
import { useApp } from "../../state/store";
import { useAgentName } from "../../ui/kit";
import type { ViewBadge } from "../../ui/registry";
import { agentOf, threadAgent, usePages } from "./pages";

/** In the sidebar: the agent of a thread is at its page, or asks for a site. */
export function PageBadge({ thread }: { thread: Thread }) {
  const agent = usePages((state) => threadAgent(state, thread.id));
  const name = useAgentName(thread.id);
  if (agent?.question) {
    const title = `${name} asks to use ${siteName(agent.question.site)}`;
    return <ShieldQuestionIcon role="img" aria-label={title} className="size-3.5 text-(--blue)" />;
  }
  if (!agent?.pages.some(({ control }) => control === "agent")) return null;
  return <GlobeIcon role="img" aria-label={`${name} is using a page`} className="size-3 text-muted-foreground" />;
}

/** On the tab of a page: the agent is there, or the user in its place. */
export function usePageMark({ page = ONLY_PAGE }: TabParams, thread: string): ViewBadge | null {
  const control = usePages((state) => agentOf(state, pageId({ thread, page: String(page) }))?.control);
  const question = usePages((state) => threadAgent(state, thread)?.question);
  const name = useAgentName(thread);
  if (question?.page === page) return { count: 1, tone: "attention", label: `${name} asks to use ${siteName(question.site)}` };
  if (!control) return null;
  return { count: 0, dot: control === "agent" || "hollow", label: control === "agent" ? `${name} is using this page` : "You have this page in place of the agent" };
}

/** On the browser where it stands by itself, for the thread shown. */
export function useBrowserMark(): ViewBadge | null {
  const selected = useApp((state) => state.selected) ?? "";
  const agent = usePages((state) => threadAgent(state, selected));
  const name = useAgentName(selected);
  if (agent?.question) return { count: 1, tone: "attention", label: `${name} asks to use ${siteName(agent.question.site)}` };
  if (!agent) return null;
  const at = agent.pages.some(({ control }) => control === "agent");
  return { count: 0, dot: at || "hollow", label: at ? `${name} is using a page` : "You have a page in place of the agent" };
}
