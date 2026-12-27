// An agent asks for a site, the user answers, and what they allowed for good can be taken back.
// The answer goes from here to the main process and nowhere else: no agent can give it.

import { ShieldQuestionIcon, XIcon } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import { type SiteAnswer, type SitePermission, type SiteQuestion, browser } from "../../api/browser";
import type { Thread } from "../../api/protocol.gen";
import { EACH_PROJECT, projectKey, siteName } from "../../state/browser";
import { profileName, projectName } from "../../state/browserProfiles";
import { store, useApp } from "../../state/store";
import { useAgentName } from "../../ui/kit";
import type { ThreadContext } from "../../ui/registry";
import { openSettings } from "../settings/tabs";
import { errorMessage } from "../../util/format";
import { threadAgent, usePages } from "./pages";
import { BROWSER_SETTINGS, useProfile } from "./profiles";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "@/components/ui/item";

/** The project, or the folder, whose threads share what is always allowed. */
function useProjectName(thread: Thread): string {
  return useApp((state) => projectName(state.projects, projectKey(thread, state.threads)));
}

const TITLES: Record<SiteQuestion["reason"], (agent: string, site: string) => string> = {
  open: (agent, site) => `${agent} wants to open ${site}`,
  led: (agent, site) => `${agent} was led to ${site}`,
  opened: (agent, site) => `${agent} followed a link to ${site}`,
  read: (agent, site) => `${agent} wants to use the page of ${site}`,
};

/** Over the message box, as an agent's other questions: nothing until there is one. */
export function SiteQuestionCard({ thread }: ThreadContext) {
  const question = usePages((state) => threadAgent(state, thread.id)?.question ?? null);
  return question && <Question key={question.id} thread={thread} question={question} />;
}

function Question({ thread, question }: { thread: Thread; question: SiteQuestion }) {
  const agent = useAgentName(thread.id);
  const project = useProjectName(thread);
  const own = usePages((state) => (question.profile === EACH_PROJECT ? null : profileName(state.profiles, question.profile)));
  const cookies = own ? `The profile ${own}` : "This project's browser";
  const [sent, setSent] = useState(false);
  const site = siteName(question.site);
  const answer = (given: SiteAnswer) => {
    setSent(true);
    browser.answerSite(thread.id, question.id, given).catch((error: unknown) => {
      setSent(false);
      store().showError(errorMessage(error));
    });
  };
  return (
    <Item variant="outline" size="sm" className="border-primary bg-card" role="group" aria-label={`${agent} asks to use a site`}>
      <ItemMedia variant="icon" className="self-start text-primary">
        <ShieldQuestionIcon />
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle className="wrap-anywhere">{TITLES[question.reason](agent, site)}</ItemTitle>
        <ItemDescription className="line-clamp-none">
          {question.reason === "led" && question.from && <>A page of {question.from} goes on there. </>}
          {question.reason === "opened" && question.from && <>A page of {question.from} opens it in a new tab. </>}
          {question.cookies
            ? `${cookies} keeps cookies of this site: if you are signed in there, the agent would act as you.`
            : `${cookies} has no cookies of this site: the agent would come as a visitor who is not signed in.`}
        </ItemDescription>
      </ItemContent>
      <ItemActions className="basis-full flex-wrap pl-6.5">
        <Button type="button" size="sm" disabled={sent} onClick={() => answer("thread")}>
          Allow in this thread
        </Button>
        <Button type="button" size="sm" variant="outline" disabled={sent} className="min-w-0 max-w-full" onClick={() => answer("always")}>
          <span className="truncate">
            Always in {project}
            {own && ` with ${own}`}
          </span>
        </Button>
        <Button type="button" size="sm" variant="ghost" disabled={sent} onClick={() => answer("deny")}>
          Deny
        </Button>
      </ItemActions>
    </Item>
  );
}

export function AllowedSites({ thread, close }: { thread: Thread; close: () => void }) {
  const [sites, setSites] = useState<readonly SitePermission[] | null>(null);
  const project = useApp((state) => projectKey(thread, state.threads));
  const name = useProjectName(thread);
  const { name: profile, own } = useProfile(thread);
  const closed = usePages(({ profiles }) =>
    !profiles.agents ? "the browser" : profiles.named.some(({ name, agents }) => own && name === profile && agents === "never") ? `the profile ${profile}` : null,
  );
  const read = useCallback(
    () => browser.sites(thread.id, project).then(setSites, (error: unknown) => store().showError(errorMessage(error))),
    [thread.id, project, profile],
  );
  useEffect(() => void read(), [read]);
  const remove = (site: SitePermission) =>
    void browser.revokeSite(thread.id, project, site).then(read, (error: unknown) => store().showError(errorMessage(error)));
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Sites agents may use</DialogTitle>
          <DialogDescription>
            {closed
              ? `None now: you have closed ${closed} to agents, for pages of this computer too. What is listed here holds again once you open it.`
              : `Pages of this computer are always allowed. For any other site an agent asks first, and may then read it and act on it with your sign-ins in ${
                  own ? `the profile ${profile}, which this thread's pages have now` : "this project's browser"
                }.`}
          </DialogDescription>
        </DialogHeader>
        {sites?.length === 0 && <p className="text-sm text-muted-foreground">None allowed yet.</p>}
        {sites && sites.length > 0 && (
          <ul className="max-h-80 overflow-y-auto rounded-lg border">
            {sites.map((each) => (
              <li key={`${each.scope} ${each.site}`} className="flex items-center gap-2 border-b px-3 py-1.5 text-sm last:border-b-0">
                <span className="min-w-0 flex-1 wrap-anywhere">{siteName(each.site)}</span>
                <span className="max-w-1/2 flex-none truncate text-xs text-muted-foreground">
                  {each.scope === "always" ? `Always in ${name}${own ? ` with ${profile}` : ""}` : "In this thread, until qcc closes"}
                </span>
                <Button variant="ghost" size="icon-xs" title={`Stop allowing ${siteName(each.site)}`} onClick={() => remove(each)}>
                  <XIcon />
                </Button>
              </li>
            ))}
          </ul>
        )}
        <Button
          variant="link"
          className="h-auto justify-self-start p-0"
          onClick={() => {
            close();
            openSettings(BROWSER_SETTINGS);
          }}
        >
          All profiles and projects are in Settings
        </Button>
      </DialogContent>
    </Dialog>
  );
}
