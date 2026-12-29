// What the user asked and what the agent said to it: the conversation, how it stands, what can be
// done with it and the field it goes on in. A question is a thread of its own, hidden from the
// lists; its links open beside the review.

import { CheckIcon, ChevronDownIcon, ChevronRightIcon, ClockIcon, MessageCircleQuestionIcon, RotateCcwIcon, SquareIcon, Trash2Icon, XIcon } from "lucide-react";
import { useEffect, useMemo, useRef } from "react";

import type { Finding, Thread } from "../../api/protocol.gen";
import { talkDraft, talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { placeProblem } from "../../state/codePlace";
import { isLive, settledQuestions, talkState } from "../../state/findingTalks";
import { type Exchange, type QuestionState, exchangesOf, questionLabel, questionState, workLine } from "../../state/reviewQuestions";
import { failureText, threadTitle } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { emptyTimeline } from "../../state/timeline";
import { InteractionPrompt, Markdown, StopButton } from "../../ui/kit";
import { NoteHead } from "../changes/review";
import { ResumeBar } from "../resume/ResumeViews";
import { StepsContext } from "../timeline/ItemView";
import { AskTerms, Presets, useAskMode } from "./AskField";
import { useReadOnly } from "./readOnly";
import { AgentSteps } from "./Steps";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";

export function StateBadge({ state }: { state: QuestionState }) {
  switch (state) {
    case "working":
      return (
        <Badge variant="outline">
          <span aria-hidden className="spinner" /> Working
        </Badge>
      );
    case "failed":
      return <Badge variant="destructive">Failed</Badge>;
    case "waiting":
      return (
        <Badge variant="outline" className="text-info">
          <MessageCircleQuestionIcon aria-hidden /> Needs your answer
        </Badge>
      );
    case "limited":
      return (
        <Badge variant="outline" className="text-info">
          <ClockIcon aria-hidden /> Waiting for the limit
        </Badge>
      );
    case "answered":
      return (
        <Badge variant="outline" className="text-success">
          <CheckIcon aria-hidden /> {questionLabel[state]}
        </Badge>
      );
    case "done":
      return <Badge variant="secondary">{questionLabel[state]}</Badge>;
    default:
      return (
        <Badge variant="outline">
          <SquareIcon aria-hidden /> {questionLabel[state]}
        </Badge>
      );
  }
}

const STATE_TONE: Partial<Record<QuestionState, string>> = {
  waiting: "text-info",
  limited: "text-info",
  failed: "text-destructive",
  working: "text-primary",
};

/** That something was asked here, by the color of how it goes. */
export function AskedIcon({ state, className }: { state: QuestionState; className?: string }) {
  return <MessageCircleQuestionIcon aria-hidden className={cn("size-3.5", STATE_TONE[state] ?? "text-muted-foreground", className)} />;
}

export function FoldButton({ opened, open, what }: { opened: boolean; open: (opened: boolean) => void; what: string }) {
  const title = opened ? `Fold ${what}` : `Show ${what}`;
  return (
    <Button variant="ghost" size="icon-xs" aria-expanded={opened} title={title} aria-label={title} onClick={() => open(!opened)}>
      {opened ? <ChevronDownIcon /> : <ChevronRightIcon />}
    </Button>
  );
}

const setDone = (these: readonly Thread[], done: boolean) => {
  for (const { id } of these) void store().setQuestionDone(id, done);
};

/** The user is done with what is answered. */
export const settle = (questions: readonly Thread[]): void => setDone(settledQuestions(questions), true);

/** What can be done with a conversation, one or several questions long. */
export function TalkActions(props: {
  questions: readonly Thread[];
  /** It is about a finding, which outlives it. */
  ofFinding?: boolean;
  /** The user is done with it. */
  onDone: () => void;
  onDelete?: () => void;
}) {
  const { questions, ofFinding = false, onDone, onDelete } = props;
  const state = talkState(questions);
  if (useReadOnly() || state === null) return null;
  const what = questions.length > 1 ? "the questions" : "the question";
  const remove = ofFinding ? "Delete the conversation; the finding stays" : `Delete ${what}`;
  const stoppable = questions.filter((question) => ["working", "waiting"].includes(questionState(question)));
  return (
    <>
      {stoppable.length > 0 && (
        <StopButton
          quiet
          what="answering"
          onStop={() => {
            for (const { id } of stoppable) void store().stop(id);
          }}
        />
      )}
      {state === "done" ? (
        <Button variant="ghost" size="icon-xs" title="Open it again" aria-label="Open it again" onClick={() => setDone(questions, false)}>
          <RotateCcwIcon />
        </Button>
      ) : (
        !isLive(state) && (
          <Button
            variant="ghost"
            size="xs"
            title={ofFinding ? "You are done with this conversation (E): the card folds and stays under its lines" : "Fold it away: it stays under its lines"}
            onClick={() => {
              onDone();
              settle(questions);
            }}
          >
            <CheckIcon /> Got it
          </Button>
        )
      )}
      <Button
        variant="ghost"
        size="icon-xs"
        title={remove}
        aria-label={remove}
        onClick={() => {
          onDelete?.();
          for (const { id } of questions) void store().deleteQuestion(id);
        }}
      >
        <Trash2Icon />
      </Button>
    </>
  );
}

/** The conversation about a finding and the field for the next question, in the card of the finding. */
export function FindingTalk(props: {
  review: Thread;
  finding: Finding;
  questions: readonly Thread[];
  /** Folds by itself, where the finding does not fold with it. */
  fold?: { opened: boolean; open: (opened: boolean) => void };
  /** The field is there before anything is asked. */
  field?: boolean;
  goneTo: string | null;
  memory: Map<string, unknown>;
  onDone: () => void;
  onDelete?: () => void;
}) {
  const { review, finding, questions, fold, field = false, goneTo, memory, onDone, onDelete } = props;
  const readOnly = useReadOnly();
  const key = talkKey(review.id, finding.id);
  const { text, focus, entered, sending } = useTalkDraft(key);
  const state = talkState(questions);
  const typing = Boolean(text || focus || entered || sending);
  if (!state && (readOnly || !(field || typing))) return null;
  const opened = !state || !fold || fold.opened;
  return (
    <div className="flex min-w-0 flex-col gap-1.5 border-t pt-1.5 text-sm">
      {state && (
        <NoteHead>
          {fold && <FoldButton {...fold} what="the conversation" />}
          <StateBadge state={state} />
          <span className="flex-1" />
          <TalkActions questions={questions} ofFinding onDone={onDone} onDelete={onDelete} />
        </NoteHead>
      )}
      {state && opened && <Conversation review={review} questions={questions} goneTo={goneTo} memory={memory} />}
      {opened && !readOnly && <TalkField review={review} fieldKey={key} finding={finding} latest={questions.at(-1)} />}
    </div>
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
}) {
  const { review, questions, goneTo, memory } = props;
  const loaded = useApp((app) => questions.filter(({ id }) => app.timelines[id]).length);
  const root = useGoneTo(goneTo, loaded);
  return (
    <div ref={root} className="flex min-w-0 flex-col gap-1.5">
      {questions.map((question, index) => (
        <Exchanges
          key={question.id}
          question={question}
          first={index === 0}
          before={questions.length > 1 || question.question?.finding ? review.review?.head : undefined}
          memory={memory}
        />
      ))}
    </div>
  );
}

function Exchanges(props: {
  question: Thread;
  first: boolean;
  /** The commit under review, to tell of an answer about one before it. */
  before: string | undefined;
  memory: Map<string, unknown>;
}) {
  const { question, first, before, memory } = props;
  useEffect(() => store().hold(question.id), [question.id]);
  const timeline = useApp((app) => app.timelines[question.id]) ?? emptyTimeline;
  const readOnly = useReadOnly();
  const state = questionState(question);
  const exchanges = useMemo(() => exchangesOf(timeline), [timeline]);
  const current = exchanges.findLast((exchange) => exchange.queueId === undefined);
  // Its last answer is the news; one the user is done with is read from the start.
  const wanted = state === "done" ? exchanges[0] : current;
  const head = question.question?.head;
  const at = before && head && head !== before ? head : undefined;
  return (
    <StepsContext value={timeline.steps}>
      {exchanges.length === 0 && (
        <p data-asked-in={question.id} className={cn("scroll-mt-20 font-medium whitespace-pre-wrap wrap-anywhere", !first && "border-t pt-1.5")}>
          {threadTitle(question)}
        </p>
      )}
      {exchanges.map((exchange, index) => (
        <ExchangeView
          key={exchange.key}
          exchange={exchange}
          question={question}
          first={first && index === 0}
          at={index === 0 ? at : undefined}
          state={exchange === current ? state : null}
          target={exchange === wanted}
          memory={memory}
        />
      ))}
      {!readOnly && state === "limited" && <ResumeBar thread={question} />}
    </StepsContext>
  );
}

function ExchangeView(props: {
  exchange: Exchange;
  question: Thread;
  first: boolean;
  /** The answer is about this commit, which is not the one under review. */
  at?: string;
  /** Of the question the agent is at; null for those before and after it. */
  state: QuestionState | null;
  /** Going to the question comes here. */
  target: boolean;
  memory: Map<string, unknown>;
}) {
  const { exchange, question, first, at, state, target, memory } = props;
  const { asked, answer, error, queueId, requests, steps } = exchange;
  const working = state === "working";
  const readOnly = useReadOnly();
  const failed = state === "failed" ? (error ?? failureText(question)) : error;
  return (
    <div className={first ? "flex min-w-0 flex-col gap-1" : "flex min-w-0 flex-col gap-1 border-t pt-1.5"}>
      <div data-asked-in={target ? question.id : undefined} className="flex scroll-mt-20 items-start gap-2">
        <p className="min-w-0 flex-1 font-medium whitespace-pre-wrap wrap-anywhere">{asked}</p>
        {at && (
          <span className="flex-none text-meta text-muted-foreground" title="The answer is about this commit; the change has newer ones since">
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
      </div>
      <AgentSteps steps={steps} thread={question} working={working} memory={memory} />
      {answer && <Markdown text={answer} streaming={working} />}
      {requests.map((request) => (
        <InteractionPrompt key={request.id} threadId={question.id} id={request.id} request={request.request} />
      ))}
      {working && !answer && (
        <p className="flex min-w-0 items-center gap-2 text-compact text-muted-foreground" role="status">
          <span aria-hidden className="spinner" />
          <span className="min-w-0 truncate">{workLine(steps, question.cwd) || (question.status === "active" ? "Thinking…" : "Starting the agent…")}</span>
        </p>
      )}
      {state === "stopped" && !answer && <p className="text-compact text-muted-foreground">Stopped before it answered.</p>}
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
    </div>
  );
}

/** One field for the whole conversation: the first question begins it, the next ones go on with the latest. */
export function TalkField(props: {
  review: Thread;
  /** Where what is typed is kept. */
  fieldKey: string;
  /** What the first question is about. */
  finding?: Finding;
  /** The question to go on with. */
  latest: Thread | undefined;
}) {
  const { review, fieldKey, finding, latest } = props;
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
  const problem = latest ? undefined : ((finding?.place && placeProblem(finding.place)) ?? mode.problem);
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
      const answer = await store().ask({ thread_id: review.id, text: asked, finding: finding?.id });
      if ("error" in answer) failed = answer.error;
    }
    // What was typed when a ready question was picked instead is still to be asked.
    const over = sent && !failed && talkDraft(fieldKey).text.trim() === asked;
    update({ sending: false, error: failed, ...(over ? { text: "" } : {}), ...(sent && !failed ? { entered: false } : {}) });
  };
  const label = latest ? "Ask further" : "Ask about this finding";
  return (
    <div ref={box} className="flex min-w-0 scroll-my-20 flex-col gap-1.5 pb-0.5">
      <div className="flex items-end gap-2">
        <Textarea
          ref={field}
          rows={1}
          value={text}
          aria-label={label}
          placeholder={`${label}…`}
          className="min-h-8 bg-background py-1"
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
      {!latest && (entered || error) && (
        <>
          <Presets place={Boolean(finding?.place)} disabled={blocked} ask={(preset) => void send(preset)} />
          <AskTerms mode={mode} error={problem ?? error} />
        </>
      )}
    </div>
  );
}
