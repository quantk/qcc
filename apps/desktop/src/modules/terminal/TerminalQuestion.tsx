// The agent asks before it types in a terminal the user opened: a root shell or another machine may
// be behind it.

import { ShieldQuestionIcon } from "lucide-react";
import { useState } from "react";

import type { Terminal, TerminalPermission, TerminalQuestion } from "../../api/protocol.gen";
import { store } from "../../state/store";
import { terminalTitle, terminalsOf, wishText } from "../../state/terminals";
import { useAgentName } from "../../ui/kit";
import type { ThreadContext } from "../../ui/registry";
import { fail, showTerminal, useTerminals } from "./live";
import { Button } from "@/components/ui/button";
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "@/components/ui/item";

export function TerminalQuestionCard({ thread }: ThreadContext) {
  const terminal = useTerminals(({ all }) => terminalsOf(all ?? {}, thread.id).find(({ question }) => question));
  if (!terminal?.question) return null;
  return <Question key={terminal.question.id} terminal={terminal} question={terminal.question} />;
}

function Question({ terminal, question }: { terminal: Terminal; question: TerminalQuestion }) {
  const agent = useAgentName(terminal.thread_id);
  const [sent, setSent] = useState(false);
  const { asks, types } = wishText(question.wants);
  const answer = (given: TerminalPermission) => {
    setSent(true);
    store()
      .api.call("terminal.answer", { terminal: terminal.id, question: question.id, answer: given })
      .catch((error: unknown) => {
        setSent(false);
        fail(error);
      });
  };
  return (
    <Item variant="outline" size="sm" className="border-primary bg-card" role="group" aria-label={`${agent} asks to use a terminal`}>
      <ItemMedia variant="icon" className="self-start text-primary">
        <ShieldQuestionIcon />
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle className="wrap-anywhere">
          {agent} {asks} your {terminalTitle(terminal)}
        </ItemTitle>
        {types !== null && (
          <pre className="max-h-40 overflow-auto rounded-control bg-muted px-2 py-1 font-mono text-code break-all whitespace-pre-wrap">{types}</pre>
        )}
        <ItemDescription className="line-clamp-none">It would act there as you, wherever that shell is now.</ItemDescription>
      </ItemContent>
      <ItemActions data-approval className="basis-full flex-wrap pl-6.5">
        <Button type="button" size="sm" disabled={sent} onClick={() => answer("once")}>
          Allow once
        </Button>
        <Button type="button" size="sm" variant="outline" disabled={sent} onClick={() => answer("always")}>
          Allow until it is closed
        </Button>
        <Button type="button" size="sm" variant="ghost" disabled={sent} onClick={() => answer("no")}>
          Deny
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={() => showTerminal(terminal)}>
          Show it
        </Button>
      </ItemActions>
    </Item>
  );
}
