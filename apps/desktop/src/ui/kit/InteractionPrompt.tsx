// The Confirmation pattern of AI Elements: once answered, a request becomes one line of the trace.
import {
  CircleCheckIcon,
  CircleSlashIcon,
  CircleXIcon,
  KeyRoundIcon,
  MessageCircleQuestionIcon,
  ShieldQuestionIcon,
} from "lucide-react";
import { useState } from "react";

import type {
  InteractionId,
  InteractionOption,
  InteractionRequest,
  InteractionResolution,
  ThreadId,
} from "../../api/protocol.gen";
import { answersSummary } from "../../state/questions";
import { store } from "../../state/store";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "@/components/ui/item";
import { Trace, TraceDescription, TraceIcon, TraceLine, TraceTitle } from "@/components/ui/trace";
import { QuestionsPrompt } from "./QuestionsPrompt";
import { SecretPrompt } from "./SecretPrompt";
import { cn } from "@/lib/utils";

function optionVariant(option: InteractionOption) {
  return option.kind === "allow" ? "default" : option.kind === "deny" ? "destructive" : "outline";
}

function requestTitle(request: InteractionRequest): string {
  switch (request.type) {
    case "approval":
      return request.title;
    case "question":
      return request.question;
    case "questions":
      return request.questions.length === 1
        ? (request.questions[0]?.question ?? "")
        : `${request.questions.length} questions`;
    case "secret":
      return `The agent asks for the secret ${request.name}`;
  }
}

type Props = { threadId: ThreadId; id: InteractionId; request: InteractionRequest };

export function InteractionPrompt(props: Props) {
  const { request } = props;
  if (request.type === "secret") return <SecretPrompt threadId={props.threadId} id={props.id} request={request} />;
  if (request.type === "questions")
    return <QuestionsPrompt threadId={props.threadId} id={props.id} questions={request.questions} />;
  return <QuestionPrompt {...props} request={request} />;
}

/** An approval, or a single question as older journals hold it. */
function QuestionPrompt(props: Props & { request: Extract<InteractionRequest, { type: "approval" | "question" }> }) {
  const { threadId, id, request } = props;
  const [text, setText] = useState("");
  const [sent, setSent] = useState(false);
  const options = request.options ?? [];

  const answer = (resolution: InteractionResolution) => {
    setSent(true);
    void store()
      .resolve(threadId, id, resolution)
      .then((result) => {
        if (result === null) setSent(false);
      });
  };

  // The blue border is the sidebar's color for "waiting for you".
  return (
    <Item
      variant="outline"
      size="sm"
      className="border-(--blue) bg-card"
      data-waiting-card
      data-approval={request.type === "approval" ? "" : undefined}
      role="group"
      aria-label="The agent is waiting for your answer"
      onClick={(event) => event.stopPropagation()}
    >
      <ItemMedia variant="icon" className="self-start">
        {request.type === "approval" ? <ShieldQuestionIcon /> : <MessageCircleQuestionIcon />}
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle className="wrap-anywhere">{requestTitle(request)}</ItemTitle>
        {request.type === "approval" && request.detail && (
          <ItemDescription className="line-clamp-none">
            <pre className="max-h-48 overflow-auto font-mono text-xs whitespace-pre-wrap wrap-anywhere">{request.detail}</pre>
          </ItemDescription>
        )}
      </ItemContent>
      {options.length > 0 && (
        <ItemActions className="flex-wrap">
          {options.map((option) => (
            <Button
              key={option.id}
              size="sm"
              variant={optionVariant(option)}
              disabled={sent}
              onClick={() => answer({ type: "selected", option_id: option.id })}
            >
              {option.label}
            </Button>
          ))}
        </ItemActions>
      )}
      {request.type === "question" && request.allow_text && (
        <form
          className="flex basis-full gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (text.trim()) answer({ type: "text", text });
          }}
        >
          <Input value={text} onChange={(event) => setText(event.target.value)} placeholder="Type an answer" />
          <Button size="sm" type="submit" disabled={sent || !text.trim()}>
            Answer
          </Button>
        </form>
      )}
    </Item>
  );
}

export function InteractionOutcome(props: { request: InteractionRequest; resolution: InteractionResolution }) {
  const { request, resolution } = props;
  if (request.type === "secret") return <SecretOutcome request={request} resolution={resolution} />;
  const options = request.type === "questions" ? [] : (request.options ?? []);
  const option =
    resolution.type === "selected" ? options.find((candidate) => candidate.id === resolution.option_id) : undefined;
  const answer =
    resolution.type === "selected"
      ? (option?.label ?? resolution.option_id)
      : resolution.type === "text"
        ? resolution.text
        : resolution.type === "answers" && request.type === "questions"
          ? answersSummary(request.questions, resolution.answers)
          : "not answered";
  const denied = option?.kind === "deny";
  const icon =
    resolution.type === "cancelled" ? <CircleSlashIcon /> : denied ? <CircleXIcon /> : <CircleCheckIcon />;
  return (
    <Trace>
      <TraceLine status={denied ? "error" : undefined}>
        <TraceIcon>{icon}</TraceIcon>
        <TraceTitle title={requestTitle(request)}>{requestTitle(request)}</TraceTitle>
        <TraceDescription className={cn("truncate", request.type === "questions" ? "max-w-3/4" : "max-w-1/2")} title={answer}>
          {answer}
        </TraceDescription>
      </TraceLine>
    </Trace>
  );
}

function SecretOutcome(props: { request: Extract<InteractionRequest, { type: "secret" }>; resolution: InteractionResolution }) {
  const { request, resolution } = props;
  const stored = resolution.type === "selected" && resolution.option_id === "stored";
  const answer = stored ? "stored" : resolution.type === "cancelled" ? "not answered" : "declined";
  return (
    <Trace>
      <TraceLine status={stored ? undefined : "error"}>
        <TraceIcon>
          <KeyRoundIcon />
        </TraceIcon>
        <TraceTitle title={request.prompt}>Secret {request.name}</TraceTitle>
        <TraceDescription>{answer}</TraceDescription>
      </TraceLine>
    </Trace>
  );
}
