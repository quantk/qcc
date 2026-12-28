// A question and its answer, where the lines it is about are. It is a thread of its own, hidden
// from the lists; its links open beside the review.

import { CheckIcon, ChevronDownIcon, ChevronRightIcon, RotateCcwIcon, Trash2Icon, XIcon } from "lucide-react";
import { useEffect, useMemo } from "react";

import type { CodePlace, Thread } from "../../api/protocol.gen";
import { setFurther, useFurther } from "../../state/askDrafts";
import { linesLabel } from "../../state/codePlace";
import { type Standing, isOutdated } from "../../state/questionPlaces";
import { type Exchange, type QuestionState, exchangesOf, questionLabel, questionState, workLine } from "../../state/reviewQuestions";
import { failureText, threadTitle } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { emptyTimeline } from "../../state/timeline";
import { type TimelineRow, groupSteps } from "../../state/traceGroups";
import { InteractionPrompt, Markdown, Remembered, StopButton } from "../../ui/kit";
import { NoteCard, NoteHead } from "../changes/review";
import { ResumeBar } from "../resume/ResumeViews";
import { ItemView, StepsContext } from "../timeline/ItemView";
import { StepGroupTrace } from "../timeline/StepGroup";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";

export type QuestionProps = {
  question: Thread;
  standing: Standing;
  flashed: boolean;
  /** One the user is done with is folded until it is opened. */
  opened: boolean;
  open: (opened: boolean) => void;
  /** What is unfolded in it, which outlives its row scrolling away. */
  memory: Map<string, unknown>;
};

export function QuestionCard({ question, standing, flashed, opened, open, memory }: QuestionProps) {
  const state = questionState(question);
  const done = question.question?.done ?? false;
  const folded = done && !opened && state === "done";
  const place = question.question?.place;
  const outdated = isOutdated(standing);
  // Under its file, or its lines, the numbers are enough.
  const lines = place && linesLabel(standing.at === "lines" ? standing.lines : place.lines);
  const where = place && standing.at === "lead" ? `${place.path}:${lines}` : lines;
  const asked = question.question?.head;
  const shown = useApp((app) => (question.parent ? app.threads[question.parent]?.review?.head : undefined));
  return (
    <NoteCard id={question.id} settled={folded} flashed={flashed}>
      <NoteHead>
        {done && (
          <Button variant="ghost" size="icon-xs" aria-expanded={!folded} title={folded ? "Show the answer" : "Fold it away"} onClick={() => open(folded)}>
            {folded ? <ChevronRightIcon /> : <ChevronDownIcon />}
          </Button>
        )}
        <StateBadge state={state} />
        {outdated && (
          <Badge variant="outline" title="The change moved on since this was asked: these lines are no longer in it">
            Outdated
          </Badge>
        )}
        {where && (
          <span className="min-w-0 truncate font-mono" title={where}>
            {where}
          </span>
        )}
        {place?.selected && <code className="min-w-0 truncate">{place.selected}</code>}
        {asked && shown && asked !== shown && (
          <span className="flex-none" title="The answer is about this commit; the change has newer ones since">
            at <code>{asked.slice(0, 8)}</code>
          </span>
        )}
        {folded && <span className="min-w-0 truncate text-foreground">{threadTitle(question)}</span>}
        <span className="flex-1" />
        {(state === "working" || state === "waiting") && <StopButton quiet what="answering" onStop={() => void store().stop(question.id)} />}
        {done ? (
          <Button variant="ghost" size="icon-xs" title="Open it again" aria-label="Open it again" onClick={() => void store().setQuestionDone(question.id, false)}>
            <RotateCcwIcon />
          </Button>
        ) : (
          state !== "working" &&
          state !== "waiting" && (
            <Button
              variant="ghost"
              size="xs"
              title="Fold it away: it stays under its lines"
              onClick={() => {
                open(false);
                void store().setQuestionDone(question.id, true);
              }}
            >
              <CheckIcon /> Got it
            </Button>
          )
        )}
        <Button variant="ghost" size="icon-xs" title="Delete the question" aria-label="Delete the question" onClick={() => void store().deleteQuestion(question.id)}>
          <Trash2Icon />
        </Button>
      </NoteHead>
      {!folded && (
        <>
          {place && standing.at !== "lines" && <Quote place={place} />}
          <Conversation question={question} state={state} memory={memory} />
        </>
      )}
    </NoteCard>
  );
}

function StateBadge({ state }: { state: QuestionState }) {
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
      return <Badge variant="outline">Needs your answer</Badge>;
    case "limited":
      return <Badge variant="outline">Waiting for the limit</Badge>;
    case "done":
      return <Badge variant="secondary">{questionLabel[state]}</Badge>;
    default:
      return <Badge variant="outline">{questionLabel[state]}</Badge>;
  }
}

/** The code as it was, where it can no longer be seen above the question. */
function Quote({ place }: { place: CodePlace }) {
  return (
    <pre className="max-h-40 overflow-auto rounded-sm bg-muted px-2 py-1 text-code whitespace-pre">
      {place.lines.map((line) => `${line.new == null ? "−" : line.old == null ? "+" : " "} ${line.text}`).join("\n")}
    </pre>
  );
}

function Conversation({ question, state, memory }: { question: Thread; state: QuestionState; memory: Map<string, unknown> }) {
  useEffect(() => store().hold(question.id), [question.id]);
  const timeline = useApp((app) => app.timelines[question.id]) ?? emptyTimeline;
  const exchanges = useMemo(() => exchangesOf(timeline), [timeline]);
  const current = exchanges.findLast((exchange) => exchange.queueId === undefined);
  return (
    <StepsContext value={timeline.steps}>
      {exchanges.length === 0 && <p className="font-medium whitespace-pre-wrap wrap-anywhere">{threadTitle(question)}</p>}
      {exchanges.map((exchange, index) => (
        <ExchangeView
          key={exchange.key}
          exchange={exchange}
          question={question}
          first={index === 0}
          state={exchange === current ? state : null}
          memory={memory}
        />
      ))}
      {state === "limited" && <ResumeBar thread={question} />}
      <Further question={question} />
    </StepsContext>
  );
}

function ExchangeView(props: {
  exchange: Exchange;
  question: Thread;
  first: boolean;
  /** Of the question the agent is at; null for those before and after it. */
  state: QuestionState | null;
  memory: Map<string, unknown>;
}) {
  const { exchange, question, first, state, memory } = props;
  const { asked, answer, error, queueId, requests, steps } = exchange;
  const working = state === "working";
  // What runs now is said in the line below.
  const rows = useMemo(() => {
    const over = working ? steps.filter(({ item }) => item.status !== "pending") : steps;
    return groupSteps(over, { live: false });
  }, [steps, working]);
  const failed = state === "failed" ? (error ?? failureText(question)) : error;
  return (
    <div className={first ? "flex min-w-0 flex-col gap-1" : "flex min-w-0 flex-col gap-1 border-t pt-1.5"}>
      <div className="flex items-start gap-2">
        <p className="min-w-0 flex-1 font-medium whitespace-pre-wrap wrap-anywhere">{asked}</p>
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
      {rows.map((row) => (
        <Remembered key={row.key} memory={memory} entryKey={`${question.id}/${row.key}`}>
          <StepRow row={row} question={question} />
        </Remembered>
      ))}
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
          {state === "failed" && (
            <Button variant="outline" size="xs" className="text-foreground" onClick={() => void store().send(question.id, asked, "queue")}>
              Try again
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

function StepRow({ row, question }: { row: TimelineRow; question: Thread }) {
  if (row.kind === "steps") return <StepGroupTrace group={row} step={(entry) => <ItemView key={entry.key} entry={entry} thread={question} />} />;
  return row.kind === "item" ? <ItemView entry={row} thread={question} /> : null;
}

function Further({ question }: { question: Thread }) {
  const text = useFurther(question.id);
  const send = async () => {
    const asked = text.trim();
    if (!asked) return;
    setFurther(question.id, "");
    if (question.question?.done) void store().setQuestionDone(question.id, false);
    if (!(await store().send(question.id, asked, "queue"))) setFurther(question.id, asked);
  };
  return (
    <div className="mt-1 flex items-end gap-2">
      <Textarea
        rows={1}
        value={text}
        aria-label="Ask further"
        placeholder="Ask further…"
        className="min-h-8 bg-background py-1"
        onChange={(event) => setFurther(question.id, event.target.value)}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Escape") event.currentTarget.blur();
          if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
          event.preventDefault();
          void send();
        }}
      />
      {text.trim() !== "" && (
        <Button size="sm" onClick={() => void send()}>
          Ask
        </Button>
      )}
    </div>
  );
}
