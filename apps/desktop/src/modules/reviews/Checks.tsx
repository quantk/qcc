// Threads compared with the code by an agent: what it said of one, and the check of them all.

import { InfoIcon, RotateCwIcon, XIcon } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useState } from "react";

import type { CheckRun, CheckVerdict, CodePlace, QuotedLine, Thread, ThreadCheck, ThreadId } from "../../api/protocol.gen";
import { CHECK_KEY } from "../../state/cardKeys";
import { BEFORE_LAST, checkAllPlan, isUnderWay, progressLine, verdictLabel, verdictLine, wholeRun } from "../../state/reviewChecks";
import { exchangesOf, questionState } from "../../state/reviewQuestions";
import { NOTHING_KEPT, type ReviewThread } from "../../state/reviewThreads";
import { store, useApp } from "../../state/store";
import { emptyTimeline } from "../../state/timeline";
import { InteractionPrompt, Markdown, StopButton } from "../../ui/kit";
import { plural, sentence } from "../../util/format";
import { useNow } from "../../util/useNow";
import { ResumeBar } from "../resume/ResumeViews";
import { IconAction } from "./cardActions";
import { Trouble } from "./CommentDraft";
import { Said } from "./layers";
import { ago, shortCommit } from "./parts";
import { useReadOnly } from "./readOnly";
import { StateBadge } from "./talk";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

const TONE: Record<CheckVerdict, string | undefined> = { relevant: "text-warning", looksFixed: "text-success", notRelevant: undefined };

/** What the agent made of the thread, or that it is at it. A closed one says how it was closed, unless it still matters. */
export function CheckLabel({ thread }: { thread: ReviewThread }) {
  const { check, checking, status } = thread;
  if (status !== "closed") return <Verdict thread={thread} />;
  return (
    <>
      {(checking || check?.verdict === "relevant") && <Verdict thread={thread} />}
      <span className="flex-none text-compact whitespace-nowrap">{thread.discussion?.discussion.resolution?.resolved ? "Resolved" : "Skipped"}</span>
    </>
  );
}

function Verdict({ thread }: { thread: ReviewThread }) {
  const { check, checking, stale, run } = thread;
  const readOnly = useReadOnly();
  const agent = useApp((state) => run?.agents?.map((id) => state.threads[id]).find((one) => one !== undefined));
  if (checking && !readOnly) {
    const state = agent && questionState(agent);
    if (state === "waiting" || state === "limited") return <StateBadge state={state} short />;
    return (
      <span className="flex-none text-compact whitespace-nowrap text-muted-foreground" role="status">
        checking…
      </span>
    );
  }
  const verdict = check?.verdict;
  if (!verdict) return null;
  return (
    <Badge
      variant="outline"
      className={cn("flex-none", TONE[verdict], stale && "opacity-50")}
      title={stale ? `${verdictLabel[verdict]} ${BEFORE_LAST}: checked at ${shortCommit(check.head)}` : verdictLine[verdict]}
    >
      {verdictLabel[verdict]}
    </Badge>
  );
}

const ALREADY = "The agent is at it along with the other threads";

/** Compares this thread alone with the code, or stops that. */
export function CheckButton({ review, thread, press, named = false }: { review: ThreadId; thread: ReviewThread; press: () => void; named?: boolean }) {
  const { checking, run, about } = thread;
  if (useReadOnly()) return null;
  if (run && isUnderWay(run)) return <StopButton quiet what="checking this thread" onStop={() => void store().stopCheck(review, about)} />;
  return (
    <IconAction label="Check this thread" keys={CHECK_KEY} blocked={checking ? ALREADY : undefined} tip="Check this thread" name={named ? "Check" : undefined} press={press}>
      <RotateCwIcon className="size-3.5" />
    </IconAction>
  );
}

/** Beside the title of the layer the agent's word is in. `named`: the head of the card has another word for the thread. */
export function CheckedAt({ check, stale, named }: { check: ThreadCheck; stale: boolean; named: boolean }) {
  return (
    <span className="min-w-0 truncate text-meta" title={new Date(check.at).toLocaleString()}>
      {named && check.verdict && `${verdictLabel[check.verdict]}, `}
      checked at <code>{shortCommit(check.head)}</code>
      {stale && `, ${BEFORE_LAST}`}
    </span>
  );
}

/** Why the agent thinks so, and what became of the latest check of the thread. */
export function CheckSaid({ review, thread }: { review: Thread; thread: ReviewThread }) {
  const { check, run, stale, about } = thread;
  const readOnly = useReadOnly();
  const { step } = run ?? {};
  return (
    <>
      {check && (
        <div className={cn(stale && "opacity-70")}>
          <Said name="Agent">
            {check.text ? <Markdown text={check.text} /> : <p className="text-muted-foreground">{check.verdict ? `${verdictLine[check.verdict]}.` : "It could not tell."}</p>}
            {check.place && check.place.lines.length > 0 && <CodeLines place={check.place} />}
          </Said>
        </div>
      )}
      {!readOnly && run && isUnderWay(run) && <Agents run={run} />}
      {!readOnly && step?.kind === "failed" && (
        <Trouble
          action={
            <>
              <Button variant="outline" size="xs" className="text-foreground" onClick={() => void checkThread(review.id, thread)}>
                Try again
              </Button>
              <PutAway press={() => void store().stopCheck(review.id, about)} />
            </>
          }
        >
          The check came to nothing: {sentence(step.message)}
        </Trouble>
      )}
    </>
  );
}

/** Compares that thread with the code; a refusal is told to the user. */
export async function checkThread(review: ThreadId, { about }: ReviewThread): Promise<void> {
  const refused = await store().checkThreads(review, about);
  if (refused) store().showError(refused);
}

function PutAway({ press }: { press: () => void }) {
  return (
    <Button variant="ghost" size="icon-xs" className="touch-hit flex-none text-muted-foreground" title="Put it away" aria-label="Put it away" onClick={press}>
      <XIcon />
    </Button>
  );
}

/** The lines the agent went by, as a diff has them. */
function CodeLines({ place }: { place: CodePlace }) {
  const digits = Math.max(...place.lines.map((line) => String(line.new ?? line.old).length));
  return (
    <div className="max-h-40 overflow-auto rounded-sm border bg-background py-0.5 font-mono text-code" title={place.path}>
      <div className="w-max min-w-full">
        {place.lines.map((line, index) => (
          <div key={index} className={cn("flex gap-2 px-2 whitespace-pre", isAdded(line) && "bg-[var(--green-bg)]", isRemoved(line) && "bg-[var(--red-bg)]")}>
            <span className="flex-none text-right text-muted-foreground tabular-nums select-none" style={{ minWidth: `${digits}ch` }}>
              {line.new ?? line.old}
            </span>
            <span aria-hidden className="flex-none select-none">
              {isAdded(line) ? "+" : isRemoved(line) ? "−" : " "}
            </span>
            <span>{line.text}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

const isAdded = ({ old }: QuotedLine): boolean => old == null;
const isRemoved = (line: QuotedLine): boolean => line.new == null;

/** What the agents of a check need of the user. */
function Agents({ run }: { run: CheckRun }) {
  return (run.agents ?? []).map((id) => <Agent key={id} id={id} />);
}

function Agent({ id }: { id: ThreadId }) {
  const thread = useApp((state) => state.threads[id]);
  useEffect(() => store().hold(id), [id]);
  const timeline = useApp((state) => state.timelines[id]) ?? emptyTimeline;
  const requests = useMemo(() => exchangesOf(timeline).flatMap((exchange) => exchange.requests), [timeline]);
  if (!thread) return null;
  return (
    <>
      {questionState(thread) === "limited" && <ResumeBar thread={thread} />}
      {requests.map(({ id: request, request: asked }) => (
        <InteractionPrompt key={request} threadId={id} id={request} request={asked} />
      ))}
    </>
  );
}

/** The latest check of all threads and the button for the next. `open`: how many there are to check. */
export function CheckAll({ thread, open }: { thread: Thread; open: number }) {
  const kept = useApp((state) => state.discussions[thread.id]) ?? NOTHING_KEPT;
  const readOnly = useReadOnly();
  const now = useNow(30_000);
  const [starting, setStarting] = useState(false);
  const run = wholeRun(kept);
  const { checked } = kept;
  if (!readOnly && run && isUnderWay(run)) {
    return (
      <span className="ml-auto flex min-w-0 items-center gap-2 text-compact text-muted-foreground">
        <span aria-hidden className="spinner" />
        <span className="min-w-0 truncate tabular-nums" role="status">
          {progressLine(run)}
        </span>
        <StopButton labelled what="the check" onStop={() => void store().stopCheck(thread.id)} />
      </span>
    );
  }
  const plan = checkAllPlan({ review: thread, kept, open, latest: kept.head });
  const blocked = "blocked" in plan;
  const start = async () => {
    setStarting(true);
    const refused = await store().checkThreads(thread.id);
    if (refused) store().showError(refused);
    setStarting(false);
  };
  if (readOnly && !checked) return null;
  return (
    <span className="ml-auto flex min-w-0 items-center gap-2">
      {checked && (
        <span className="min-w-0 truncate text-compact text-muted-foreground" title={leftOut(checked)}>
          checked at <code>{shortCommit(checked.head)}</code>, {ago(checked.at, now)}
          {(checked.left ?? 0) > 0 && <span className="text-warning"> · {checked.left} not checked</span>}
        </span>
      )}
      {!readOnly && (
        <Tooltip>
          <TooltipTrigger
            delay={300}
            render={
              <Button
                variant="outline"
                size="sm"
                className="flex-none aria-disabled:cursor-default aria-disabled:opacity-50"
                disabled={blocked || starting}
                focusableWhenDisabled
                aria-description={blocked ? plan.blocked : plan.does}
                onClick={() => void start()}
              />
            }
          >
            <RotateCwIcon /> Check all
          </TooltipTrigger>
          <TooltipContent>{blocked ? plan.blocked : plan.does}</TooltipContent>
        </Tooltip>
      )}
    </span>
  );
}

/** In full, what the latest check of all did not get to. */
function leftOut({ at, left = 0, unchecked = [] }: { at: number; left?: number; unchecked?: readonly string[] }): string {
  const parts = [
    new Date(at).toLocaleString(),
    left > 0 && `${plural(left, "open thread")} without a word on ${left === 1 ? "it" : "them"}: the next check takes ${left === 1 ? "it" : "them"} first`,
    unchecked.length > 0 && `The agent says it did not look at:\n${unchecked.map((what) => `• ${what}`).join("\n")}`,
  ];
  return parts.filter(Boolean).join("\n");
}

/** What the check of all threads needs of the user, or why it came to nothing. */
export function CheckAllNote({ thread }: { thread: Thread }) {
  const kept = useApp((state) => state.discussions[thread.id]) ?? NOTHING_KEPT;
  const readOnly = useReadOnly();
  const run = wholeRun(kept);
  if (readOnly) return null;
  if (!run) {
    const { checked } = kept;
    if (!checked?.unsearched || checked.head !== thread.review?.head) return null;
    return <Strip>The new commits were not looked through for problems: {sentence(checked.unsearched)}</Strip>;
  }
  const { step, problem } = run;
  const away = <PutAway press={() => void store().stopCheck(thread.id)} />;
  if (step.kind === "stopped") return <Strip actions={away}>The check was stopped. What the agent had said by then is kept.</Strip>;
  if (step.kind === "failed") {
    return (
      <Strip actions={away} alert>
        The check did not get to its end: {sentence(step.message)} What the agent had said by then is kept.
      </Strip>
    );
  }
  return (
    <>
      <Agents run={run} />
      {problem && <Strip>One of the agents came to nothing, and the others go on: {sentence(problem)}</Strip>}
    </>
  );
}

function Strip({ children, actions, alert = false }: { children: ReactNode; actions?: ReactNode; alert?: boolean }) {
  return (
    <div className="flex items-center gap-2 rounded-control border bg-muted/40 px-3 py-2 text-compact text-muted-foreground" role={alert ? "alert" : "status"}>
      <InfoIcon aria-hidden className="size-3.5 flex-none" />
      <span className="min-w-0 flex-1 whitespace-pre-line wrap-anywhere">{children}</span>
      {actions}
    </div>
  );
}
