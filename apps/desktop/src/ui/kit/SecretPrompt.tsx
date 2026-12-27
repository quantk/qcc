// An agent's request for a secret: a hidden field whose value goes straight to the
// daemon's store. The value is dropped from this component as soon as it is sent.
import { KeyRoundIcon } from "lucide-react";
import { useState } from "react";

import type { InteractionId, InteractionRequest, ThreadId } from "../../api/protocol.gen";
import { scopeLabel } from "../../state/secrets";
import { store, useApp } from "../../state/store";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Item, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "@/components/ui/item";

type SecretRequest = Extract<InteractionRequest, { type: "secret" }>;

export function SecretPrompt(props: { threadId: ThreadId; id: InteractionId; request: SecretRequest }) {
  const { threadId, id, request } = props;
  const projects = useApp((state) => state.projects);
  const [value, setValue] = useState("");
  const [sent, setSent] = useState(false);

  const answer = (given: string | null) => {
    setSent(true);
    setValue("");
    void store()
      .answerSecret(threadId, id, given)
      .then((done) => {
        if (!done) setSent(false);
      });
  };

  return (
    <Item
      variant="outline"
      size="sm"
      className="border-(--blue) bg-card"
      data-waiting-card
      role="group"
      aria-label="The agent is waiting for a secret"
      onClick={(event) => event.stopPropagation()}
    >
      <ItemMedia variant="icon" className="self-start">
        <KeyRoundIcon />
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle className="wrap-anywhere">The agent asks for the secret {request.name}</ItemTitle>
        {request.prompt && <ItemDescription className="line-clamp-none wrap-anywhere">{request.prompt}</ItemDescription>}
        <ItemDescription className="line-clamp-none">
          Kept in qcc's secret store for {scopeLabel(request.scope, projects)}. The agent uses it through{" "}
          <code>qcc secret exec</code> and never sees it.
        </ItemDescription>
      </ItemContent>
      <form
        className="flex basis-full gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (value) answer(value);
        }}
      >
        <Input
          type="password"
          autoComplete="off"
          spellCheck={false}
          aria-label={`Value of ${request.name}`}
          placeholder="Value"
          value={value}
          disabled={sent}
          onChange={(event) => setValue(event.target.value)}
        />
        <Button size="sm" type="submit" disabled={sent || !value}>
          Save
        </Button>
        <Button size="sm" type="button" variant="outline" disabled={sent} onClick={() => answer(null)}>
          Decline
        </Button>
      </form>
    </Item>
  );
}
