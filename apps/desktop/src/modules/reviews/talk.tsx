// What the user asked and what the agent said to it: the conversation, how it stands and the field
// it goes on in. A question is a thread of its own, hidden from the
// lists; its links open beside the review.

import { ClockIcon, MessageCircleQuestionIcon, XIcon } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef } from "react";

import type { CodePlace, ReviewAskParams, Thread } from "../../api/protocol.gen";
import { talkDraft, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { placeProblem } from "../../state/codePlace";
import { type Exchange, type QuestionState, exchangesOf, questionLabel, questionState, workLine } from "../../state/reviewQuestions";
import { failureText, threadTitle } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { emptyTimeline } from "../../state/timeline";
import { InteractionPrompt, Markdown, Spinner, StopButton } from "../../ui/kit";
import { ResumeBar } from "../resume/ResumeViews";
import { StepsContext } from "../timeline/ItemView";
import { AskTerms, Presets, useAskMode } from "./AskField";
import { Said } from "./said";
import { useReadOnly } from "./readOnly";
import { AgentSteps } from "./Steps";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";

/** What goes on with the agent, and nothing once it answered. `short`: beside a title, which needs the room on a phone. */
export function StateBadge({ state, short = false }: { state: QuestionState | null; short?: boolean }) {
  const word = short ? "@max-[559px]/review:sr-only" : undefined;
  switch (state) {
    case "working":
      return (
        <Badge variant="outline">
          <Spinner className="size-3 text-primary" /> <span className={word}>Working</span>
        </Badge>
      );
    case "failed":
      return <Badge variant="destructive">Failed</Badge>;
    case "waiting":
      return (
        <Badge variant="outline" className="text-info">
          <MessageCircleQuestionIcon aria-hidden /> <span className={word}>Needs your answer</span>
        </Badge>
      );
    case "limited":
      return (
        <Badge variant="outline" className="text-info">
          <ClockIcon aria-hidden /> <span className={word}>Waiting for the limit</span>
        </Badge>
      );
    case "stopped":
      return <Badge variant="outline">{questionLabel[state]}</Badge>;
    default:
      return null;
  }
}

/** Stops whatever of the conversation the agent is at. */
export function StopTalk({ questions }: { questions: readonly Thread[] }) {
  const stoppable = questions.filter((question) => ["working", "waiting"].includes(questionState(question)));
  if (useReadOnly() || stoppable.length === 0) return null;
  return (
    <StopButton
      quiet
      what="answering"
      onStop={() => {
        for (const { id } of stoppable) void store().stop(id);
      }}
    />
  );
}

/** Of a tall card, what was gone to may be far below the lines it stands under. */
function useGoneTo(goneTo: string | null, loaded: number) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (goneTo === null) return;
    // The card takes its place in the diff a frame after it is measured.
    const frame = requestAnimationFrame(() => {
      const row = root.current?.querySelector(`[data-asked-in="${CSS.escape(goneTo)}"]`);
      const box = row?.getBoundingClientRect();
      if (box && (box.top < 120 || box.bottom > window.innerHeight - 200)) row?.scrollIntoView({ block: "start" });
    });
    return () => cancelAnimationFrame(frame);
  }, [goneTo, loaded]);
  return root;
}

export function Conversation(props: {
  review: Thread;
  questions: readonly Thread[];
  /** The question to bring into view. */
  goneTo: string | null;
  memory: Map<string, unknown>;
  /** What can be done with the last answer. */
  pass?: ReactNode;
}) {
  const { review, questions, goneTo, memory, pass } = props;
  const loaded = useApp((app) => questions.filter(({ id }) => app.timelines[id]).length);
  const root = useGoneTo(goneTo, loaded);
  return (
    <div ref={root} className="flex min-w-0 flex-col gap-2 empty:hidden">
      {questions.map((question) => (
        <Exchanges key={question.id} question={question} before={review.review?.head} memory={memory} pass={question === questions.at(-1) && pass} />
      ))}
    </div>
  );
}

function Exchanges(props: {
  question: Thread;
  /** The commit under review, to tell of an answer about one before it. */
  before: string | undefined;
  memory: Map<string, unknown>;
  pass?: ReactNode;
}) {
  const { question, before, memory, pass } = props;
  useEffect(() => store().hold(question.id), [question.id]);
  const timeline = useApp((app) => app.timelines[question.id]) ?? emptyTimeline;
  const readOnly = useReadOnly();
  const state = questionState(question);
  const exchanges = useMemo(() => exchangesOf(timeline), [timeline]);
  const current = exchanges.findLast((exchange) => exchange.queueId === undefined);
  // Its last answer is the news; one that was skipped is read from the start.
  const wanted = state === "done" ? exchanges[0] : current;
  const head = question.question?.head;
  const at = before && head && head !== before ? head : undefined;
  return (
    <StepsContext value={timeline.steps}>
      {exchanges.length === 0 && (
        <Said name="You" asked={question.id} target>
          <p className="whitespace-pre-wrap wrap-anywhere">{threadTitle(question)}</p>
        </Said>
      )}
      {exchanges.map((exchange, index) => (
        <ExchangeView
          key={exchange.key}
          exchange={exchange}
          question={question}
          at={index === 0 ? at : undefined}
          state={exchange === current ? state : null}
          target={exchange === wanted}
          memory={memory}
          pass={exchange === current && pass}
        />
      ))}
      {!readOnly && state === "limited" && <ResumeBar thread={question} />}
    </StepsContext>
  );
}

function ExchangeView(props: {
  exchange: Exchange;
  question: Thread;
  /** The answer is about this commit, which is not the one under review. */
  at?: string;
  /** Of the question the agent is at; null for those before and after it. */
  state: QuestionState | null;
  /** Going to the question comes here. */
  target: boolean;
  memory: Map<string, unknown>;
  pass?: ReactNode;
}) {
  const { exchange, question, at, state, target, memory, pass } = props;
  const { asked, answer, error, queueId, requests, steps } = exchange;
  const working = state === "working";
  const readOnly = useReadOnly();
  const failed = state === "failed" ? (error ?? failureText(question)) : error;
  const stopped = state === "stopped" && !answer;
  const aside = (at || queueId !== undefined) && (
    <>
      {at && (
        <span title="The answer is about this commit; the change has newer ones since">
          at <code>{at.slice(0, 8)}</code>
        </span>
      )}
      {queueId !== undefined && (
        <>
          <Badge variant="outline" title="Asked once the answer before it is there">
            Queued
          </Badge>
          <Button variant="ghost" size="icon-xs" title="Take it back" aria-label="Take it back" onClick={() => void store().unqueue(question.id, queueId)}>
            <XIcon />
          </Button>
        </>
      )}
    </>
  );
  return (
    <>
      <Said name="You" asked={question.id} target={target} aside={aside}>
        <p className="whitespace-pre-wrap wrap-anywhere">{asked}</p>
      </Said>
      {(steps.length > 0 || answer || requests.length > 0 || working || stopped || failed) && (
        <Said name="Agent">
          <AgentSteps steps={steps} thread={question} working={working} memory={memory} />
          {answer && <Markdown text={answer} streaming={working} />}
          {answer && !working && pass}
          {requests.map((request) => (
            <InteractionPrompt key={request.id} threadId={question.id} id={request.id} request={request.request} />
          ))}
          {working && !answer && (
            <p className="flex min-w-0 items-center gap-2 text-compact text-muted-foreground" role="status">
              <Spinner className="size-3 text-primary" />
              <span className="min-w-0 truncate">{workLine(steps, question.cwd) || (question.status === "active" ? "Thinking…" : "Starting…")}</span>
            </p>
          )}
          {stopped && <p className="text-compact text-muted-foreground">Stopped before it answered.</p>}
          {failed && (
            <div className="flex items-start gap-2 text-compact text-destructive" role="alert">
              <span className="min-w-0 flex-1 whitespace-pre-wrap wrap-anywhere">{failed}</span>
              {state === "failed" && !readOnly && (
                <Button variant="outline" size="xs" className="text-foreground" onClick={() => void store().send(question.id, asked, "queue")}>
                  Try again
                </Button>
              )}
            </div>
          )}
        </Said>
      )}
    </>
  );
}

/** One field for the whole conversation: the first question begins it, the next ones go on with the latest. */
export function TalkField(props: {
  review: Thread;
  /** Where what is typed is kept. */
  fieldKey: string;
  /** What the first question is about: a finding, what people say of the change, or what the user wrote to its author. */
  about?: Pick<ReviewAskParams, "finding" | "discussion" | "comment">;
  place: CodePlace | null;
  /** The question to go on with. */
  latest: Thread | undefined;
}) {
  const { review, fieldKey, about, place, latest } = props;
  const { text, focus = false, entered = false, sending = false, error } = useTalkDraft(fieldKey);
  const field = useRef<HTMLTextAreaElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const update = (change: Parameters<typeof updateTalkDraft>[1]) => updateTalkDraft(fieldKey, change);
  useEffect(() => {
    if (!focus) return;
    field.current?.focus({ preventScroll: true });
    updateTalkDraft(fieldKey, { focus: false });
    // Not taken back with the effect, which the line above ends. The card takes its place in
    // the diff a frame after it is measured.
    requestAnimationFrame(() => box.current?.scrollIntoView({ block: "nearest" }));
  }, [focus, fieldKey]);

  const mode = useAskMode(review);
  const problem = latest ? undefined : ((place && placeProblem(place)) ?? mode.problem);
  const blocked = sending || Boolean(problem);
  const send = async (typed: string) => {
    const asked = typed.trim();
    if (!asked || blocked || talkDraft(fieldKey).sending) return;
    update({ sending: true, error: undefined });
    let failed: string | undefined;
    let sent = true;
    if (latest) {
      if (latest.question?.done) void store().setQuestionDone(latest.id, false);
      sent = await store().send(latest.id, asked, "queue");
    } else {
      const answer = await store().ask({ thread_id: review.id, text: asked, ...about });
      if ("error" in answer) failed = answer.error;
    }
    // What was typed when a ready question was picked instead is still to be asked.
    const over = sent && !failed && talkDraft(fieldKey).text.trim() === asked;
    update({ sending: false, error: failed, ...(over ? { text: "" } : {}), ...(sent && !failed ? { entered: false } : {}) });
  };
  return (
    <div ref={box} className="flex min-w-0 scroll-my-20 flex-col gap-1.5 pb-0.5">
      <div className="flex items-end gap-2">
        <Textarea
          ref={field}
          rows={1}
          value={text}
          aria-label="Ask the agent"
          placeholder="Ask the agent…"
          className="max-h-96 min-h-8 bg-background py-1"
          onFocus={() => !latest && update({ entered: true })}
          onChange={(event) => update({ text: event.target.value })}
          // The diff around takes keys for scrolling and search.
          onKeyDown={(event) => {
            event.stopPropagation();
            if (event.key === "Escape") {
              event.preventDefault();
              event.currentTarget.blur();
              if (!sending) update({ entered: false, error: undefined });
            }
            if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
            event.preventDefault();
            void send(text);
          }}
        />
        {(text.trim() !== "" || sending) && (
          <Button size="sm" disabled={blocked} onClick={() => void send(text)}>
            {sending ? "Asking…" : "Ask"}
          </Button>
        )}
      </div>
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1.5">
        {!latest && (entered || error) ? <AskTerms mode={mode} error={problem ?? error} /> : <span className="min-w-0 flex-1 basis-32 text-compact text-muted-foreground">Only you see this</span>}
        {!latest && <Presets place={place !== null} disabled={blocked} ask={(preset) => void send(preset)} />}
      </div>
      {latest && error && (
        <p className="text-compact wrap-anywhere text-destructive" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
