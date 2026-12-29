// The page of a review: every thread of it, open and closed, and what else the agent made of the
// change before the user read it.

import { ChevronRightIcon, CircleCheckIcon, CircleHelpIcon, EyeOffIcon, InfoIcon, RotateCwIcon, ScanSearchIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, type RefObject, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { KeptDiscussions, PrereviewReport, Thread, ThreadReview, Touched } from "../../api/protocol.gen";
import { EVERYTHING } from "../../state/findingFilter";
import {
  type PrereviewPhase,
  type PrereviewWork,
  isUnderWay,
  prereviewPhase,
  prereviewWork,
  severities,
  severityLabel,
} from "../../state/prereview";
import { workLine } from "../../state/reviewQuestions";
import { type PlaceFilter, NOTHING_KEPT, firstLine, isIn } from "../../state/reviewThreads";
import { failureText } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { type Timeline, emptyTimeline } from "../../state/timeline";
import { Card, EmptyLine, InteractionPrompt, Markdown, SectionHeading, StatusDot, StopButton, openFile } from "../../ui/kit";
import { plural, relativeTime, sentence } from "../../util/format";
import { useNow } from "../../util/useNow";
import { ResumeBar } from "../resume/ResumeViews";
import { StepsContext } from "../timeline/ItemView";
import { useReadOnly } from "./readOnly";
import { AgentSteps } from "./Steps";
import { FindingFilterControl } from "./ThreadsBar";
import { useService } from "./useDiscussions";
import type { PlacedThread, Threads } from "./useThreads";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";

type ListProps = Pick<Threads, "list" | "isShown" | "card" | "view" | "setView" | "asking">;

export function ReviewPage(
  props: {
    thread: Thread;
    review: ThreadReview;
    timeline: Timeline | undefined;
    /** How far it was scrolled when it was last left. */
    scrolled: RefObject<number>;
    lead?: ReactNode;
    /** To a file in the diff. */
    jump: (path: string) => void;
  } & ListProps,
) {
  const { thread, review, timeline = emptyTimeline, scrolled, lead, jump, view, asking } = props;
  const readOnly = useReadOnly();
  const phase = prereviewPhase(thread);
  const work = useMemo(() => prereviewWork(timeline), [timeline]);
  const [memory] = useState(() => new Map<string, unknown>());
  const run = useRun(thread);
  const report = thread.prereview?.report;

  const panel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (panel.current) panel.current.scrollTop = scrolled.current;
  }, [scrolled]);

  return (
    <div
      ref={panel}
      role="region"
      aria-label="Review"
      data-review-page
      className="absolute inset-0 z-10 overflow-y-auto bg-background"
      onScroll={(event) => {
        scrolled.current = event.currentTarget.scrollTop;
      }}
    >
      <StepsContext value={timeline.steps}>
        <div className="mx-auto flex w-full max-w-6xl flex-col gap-3 px-6 py-5 narrow:px-gutter">
          {lead}
          {view.tab === "open" && (
            <>
              {phase === "none" && !report ? !readOnly && <NotRun run={run} /> : <State thread={thread} phase={phase} work={work} run={run} memory={memory} />}
              {report && report.head !== review.head && <Moved run={run} idle={!isUnderWay(phase)} />}
              {report && <About thread={thread} report={report} settled={phase === "reported"} run={run} jump={jump} work={work} memory={memory} />}
              {!report && phase !== "none" && !isUnderWay(phase) && work.steps.length > 0 && <Did thread={thread} work={work} memory={memory} />}
            </>
          )}
          <Bar {...props} />
          <DiscussionsNote thread={thread} />
          {asking}
          <List {...props} />
        </div>
      </StepsContext>
    </div>
  );
}

function NotRun({ run }: { run: Run }) {
  return (
    <Card as="section" className="flex flex-wrap items-center gap-x-3 gap-y-2 px-4 py-3">
      <ScanSearchIcon aria-hidden className="size-4 flex-none text-muted-foreground" />
      <p className="min-w-0 flex-1 basis-60 text-compact text-muted-foreground">
        No pre-review yet. In one the agent reads the whole change before you do and points out what is dangerous, wrong or badly designed. Nothing is
        sent to the author by itself.
      </p>
      <Button variant="outline" size="sm" disabled={run.starting} onClick={() => run.start()}>
        <ScanSearchIcon /> Run pre-review
      </Button>
      <RunError error={run.error} />
    </Card>
  );
}

function Moved({ run, idle }: { run: Run; idle: boolean }) {
  return (
    <div className="flex flex-wrap items-center gap-2 rounded-control border bg-muted/40 px-3 py-2 text-compact text-muted-foreground" role="status">
      <InfoIcon aria-hidden className="size-3.5 flex-none" />
      <span className="min-w-0 flex-1 basis-60">
        The change has newer commits than the one the pre-review is about. Findings moved along with their lines; the new code was not looked at.
      </span>
      {idle && <RunAgain run={run} />}
    </div>
  );
}

/** Which threads the list shows. */
function Bar({ thread, list, view, setView }: { thread: Thread } & ListProps) {
  const { service, discusses } = useService(thread);
  const readOnly = useReadOnly();
  const { tab, filter } = view;
  const open = list.filter(({ thread }) => thread.status === "open");
  const closed = list.filter(({ thread }) => thread.status === "closed");
  const here = tab === "open" ? open : closed;
  const count = (place: PlaceFilter) => here.filter(({ thread }) => isIn(place, thread)).length;
  const isThere = discusses || list.some(({ thread }) => thread.where === "host");
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Choices
        label="Open or closed"
        value={tab}
        choices={[
          { value: "open", label: "Open", count: open.length },
          {
            value: "closed",
            label: "Closed",
            count: closed.length,
            news: closed.some(({ thread }) => thread.unlooked) ? "Something came of closed threads since you looked" : undefined,
          },
        ]}
        pick={(tab) => setView({ ...view, tab })}
      />
      {isThere && (
        <Choices
          label="Who can read them"
          value={filter}
          choices={[
            { value: "all", label: "All" },
            { value: "host", label: `In ${service}`, count: count("host") },
            { value: "here", label: "Only here", count: count("here") },
          ]}
          pick={(filter) => setView({ ...view, filter })}
        />
      )}
      {!readOnly && (
        <span className="ml-auto">
          <FindingFilterControl thread={thread} />
        </span>
      )}
    </div>
  );
}

type Choice<T extends string> = { value: T; label: string; count?: number; /** What the dot beside it says. */ news?: string };

function Choices<T extends string>(props: { label: string; value: T; choices: readonly Choice<T>[]; pick: (value: T) => void }) {
  const { label, value, choices, pick } = props;
  return (
    <ToggleGroup variant="outline" size="sm" spacing={0} aria-label={label} value={[value]} onValueChange={([next]) => next && pick(next as T)}>
      {choices.map((choice) => (
        <ToggleGroupItem key={choice.value} value={choice.value} className="gap-1.5 text-muted-foreground tabular-nums aria-pressed:bg-accent aria-pressed:text-foreground">
          {choice.label}
          {choice.count !== undefined && ` ${choice.count}`}
          {choice.news && <StatusDot tone="waiting" title={choice.news} />}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}

/** That the code host did not answer, and how old what is shown is. */
function DiscussionsNote({ thread }: { thread: Thread }) {
  const { service } = useService(thread);
  const readOnly = useReadOnly();
  const kept: KeptDiscussions = useApp((state) => state.discussions[thread.id]) ?? NOTHING_KEPT;
  const now = useNow(30_000);
  const [reading, setReading] = useState(false);
  const { problem, read_at: readAt, cut } = kept;
  if (readOnly || (!problem && !cut)) return null;
  const again = async () => {
    setReading(true);
    await store().readDiscussions(thread.id, true);
    setReading(false);
  };
  return (
    <div className="flex flex-wrap items-center gap-2 rounded-control border bg-muted/40 px-3 py-2 text-compact text-muted-foreground" role="status">
      <InfoIcon aria-hidden className="size-3.5 flex-none" />
      <span className="min-w-0 flex-1 basis-60 wrap-anywhere">
        {problem
          ? `${readAt == null ? `What is said in ${service} could not be read` : `What is said in ${service} is shown as it was at ${new Date(readAt).toLocaleString()}, ${ago(readAt, now)}`}: ${sentence(problem)}`
          : `There is more said in ${service} than is shown here: only the first discussions are read.`}
      </span>
      {problem && (
        <Button variant="outline" size="xs" className="text-foreground" disabled={reading} onClick={() => void again()}>
          {reading ? "Trying…" : "Try again"}
        </Button>
      )}
    </div>
  );
}

function ago(at: number, now: number): string {
  const time = relativeTime(at, now);
  return time === "now" ? "just now" : /^\d+[mhd]$/.test(time) ? `${time} ago` : time;
}

function List({ thread, list, isShown, card, view }: { thread: Thread } & ListProps) {
  const { service } = useService(thread);
  const readOnly = useReadOnly();
  const { tab, filter } = view;
  const picked = list.filter(({ thread }) => isIn(filter, thread));
  const here = picked.filter(({ thread }) => thread.status === tab);
  // Of an archived review everything is read here alone.
  const shown = readOnly ? here : here.filter(({ thread }) => isShown(thread));
  const notes = tab === "open" ? picked.filter(({ thread }) => thread.status === "note") : [];
  return (
    <>
      {shown.length < here.length && <HiddenFindings thread={thread} hidden={here.filter((one) => !shown.includes(one))} />}
      {shown.length > 0 && <div className="flex flex-col gap-2">{shown.map(card)}</div>}
      {here.length === 0 && <EmptyLine>{nothing(thread, view, list.length > 0)}</EmptyLine>}
      {notes.length > 0 && (
        <section className="flex flex-col gap-2 pt-2">
          <SectionHeading count={notes.length} hint={`Plain comments in ${service}: nobody can resolve them`}>
            Nothing to resolve
          </SectionHeading>
          {notes.map(card)}
        </section>
      )}
    </>
  );
}

/** Said in place of an empty list. */
function nothing(thread: Thread, { tab, filter }: Threads["view"], some: boolean): string {
  if (tab === "closed") return filter === "all" ? "Nothing is closed yet." : "None of the closed threads is there.";
  if (filter !== "all") return "None of the open threads is there.";
  const report = thread.prereview?.report;
  if (!some && report) {
    return report.unchecked?.length
      ? "The agent found nothing to point out in what it checked, and nobody said anything."
      : "The agent found nothing to point out, and nobody said anything. The agent did not say what it left unchecked.";
  }
  return some ? "Nothing is open." : "Nothing is said about the change yet. Ask about lines in the code, or about the whole change.";
}

/** What else the pre-review tells: folded, in a line. */
function About(props: { thread: Thread; report: PrereviewReport; settled: boolean; run: Run; jump: (path: string) => void; work: PrereviewWork; memory: Map<string, unknown> }) {
  const { thread, report, settled, run, jump, work, memory } = props;
  const now = useNow(30_000);
  const { summary = "", touches = [], fine = [], unchecked = [] } = report;
  const checked = `${fine.length} looked fine, ${unchecked.length} not checked`;
  return (
    <Collapsible render={<Card as="section" className="flex flex-col text-sm" />}>
      <CollapsibleTrigger className="group/about flex min-w-0 cursor-pointer flex-wrap items-center gap-x-2 gap-y-1 rounded-card px-2.5 py-3 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50">
        <ChevronRightIcon aria-hidden className="mx-[5px] size-3.5 flex-none transition-transform group-aria-expanded/about:rotate-90" />
        <span className="flex-none text-compact text-muted-foreground @min-[760px]/review:w-32">What it does</span>
        <span className="min-w-0 flex-1 truncate group-aria-expanded/about:invisible @max-[559px]/review:order-last @max-[559px]/review:basis-full">{firstLine(summary)}</span>
        <span className="flex-none text-compact text-muted-foreground @max-[559px]/review:ml-auto">{checked}</span>
      </CollapsibleTrigger>
      <CollapsibleContent className="flex flex-col gap-4 px-4 pb-3">
        {summary && <Markdown text={summary} />}
        {touches.length > 0 && <Touches thread={thread} touches={touches} jump={jump} />}
        <div className="grid gap-4 @min-[760px]/review:grid-cols-2">
          <Items icon={<CircleCheckIcon className="text-success" />} title="Looked fine" items={fine} />
          <Items icon={<CircleHelpIcon className="text-muted-foreground" />} title="Not checked" items={unchecked} />
        </div>
        {settled && work.steps.length > 0 && <Did thread={thread} work={work} memory={memory} />}
        <div className="flex flex-wrap items-center gap-2 text-compact text-muted-foreground">
          <span className="min-w-0 flex-1">
            {settled ? "Pre-review" : "The pre-review before"} of <code>{report.head.slice(0, 8)}</code>, {ago(report.at, now)}
          </span>
          {settled && <RunAgain run={run} />}
        </div>
      </CollapsibleContent>
    </Collapsible>
  );
}

type Run = { start: (reformat?: boolean) => void; starting: boolean; error: string | null };

function useRun(thread: Thread): Run {
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const start = async (reformat = false) => {
    setStarting(true);
    setError(null);
    setError(await store().runPrereview(thread.id, reformat));
    setStarting(false);
  };
  return { start: (reformat) => void start(reformat), starting, error };
}

function RunError({ error }: { error: string | null }) {
  if (!error) return null;
  return (
    <span className="text-compact whitespace-pre-line text-destructive wrap-anywhere" role="alert">
      {error}
    </span>
  );
}

function RunAgain({ run, label = "Run again" }: { run: Run; label?: string }) {
  if (useReadOnly()) return null;
  return (
    <Button variant="outline" size="sm" disabled={run.starting} title="Look through the change anew. What you skipped stays skipped" onClick={() => run.start()}>
      <RotateCwIcon /> {label}
    </Button>
  );
}

/** How the run goes, or why there is no result of it. */
function State(props: { thread: Thread; phase: PrereviewPhase; work: PrereviewWork; run: Run; memory: Map<string, unknown> }) {
  const { thread, phase, work, run, memory } = props;
  const state = thread.prereview?.run?.state;
  switch (phase) {
    case "getting":
    case "working":
    case "waiting": {
      const doing =
        phase === "waiting"
          ? "The agent waits for your answer"
          : work.writing
            ? "Writing down what it found…"
            : workLine(work.steps, thread.cwd) || (thread.status === "active" ? "Reading the change…" : "Starting the agent…");
      return (
        <Card as="section" className="flex flex-col gap-2 px-4 py-3" aria-label="The pre-review is under way">
          <div className="flex min-w-0 items-center gap-2">
            {phase !== "waiting" && <span aria-hidden className="spinner" />}
            <p className="min-w-0 flex-1 truncate text-sm font-medium" role="status" title={doing}>
              {doing}
            </p>
            <StopButton labelled what="the pre-review" onStop={() => void store().stop(thread.id)} />
          </div>
          {phase !== "waiting" && <EmptyLine>You can read the change meanwhile and ask about it: your questions do not wait for this.</EmptyLine>}
          <div className="flex flex-col gap-1 empty:hidden">
            <AgentSteps steps={work.steps} thread={thread} working memory={memory} />
          </div>
          {work.requests.map((request) => (
            <InteractionPrompt key={request.id} threadId={thread.id} id={request.id} request={request.request} />
          ))}
        </Card>
      );
    }
    case "limited":
      return <ResumeBar thread={thread} />;
    case "failed":
      return <Trouble title="The pre-review failed" text={work.error ?? failureText(thread)} run={run} />;
    case "stopped":
      return <Trouble title="The pre-review was stopped" text="There is no result of it." run={run} />;
    case "refused":
      return <Trouble title="The pre-review did not start" text={state?.kind === "refused" ? state.message : ""} run={run} />;
    case "unread":
      return state?.kind === "unread" ? <Unread problem={state.problem} answer={state.answer} run={run} /> : null;
    default:
      return <RunError error={run.error} />;
  }
}

function Trouble({ title, text, run, children }: { title: string; text: string; run: Run; children?: ReactNode }) {
  return (
    <Card as="section" className="flex flex-col gap-2 px-4 py-3">
      <div className="flex flex-wrap items-start gap-x-3 gap-y-2">
        <TriangleAlertIcon aria-hidden className="mt-0.5 size-4 flex-none text-warning" />
        <div className="min-w-0 flex-1 basis-60">
          <p className="text-sm font-medium">{title}</p>
          <p className="text-compact whitespace-pre-line text-muted-foreground wrap-anywhere">{text}</p>
        </div>
        {children}
        <RunAgain run={run} />
      </div>
      <RunError error={run.error} />
    </Card>
  );
}

function Unread({ problem, answer, run }: { problem: string; answer: string; run: Run }) {
  const readOnly = useReadOnly();
  return (
    <>
      <Trouble title="qcc could not read the agent's answer as a report" text={sentence(problem)} run={run}>
        {!readOnly && (
          <Button size="sm" disabled={run.starting} title="The agent keeps what it found and only writes it down again" onClick={() => run.start(true)}>
            Ask for the report again
          </Button>
        )}
      </Trouble>
      {answer.trim() && (
        <section className="flex flex-col gap-2">
          <SectionHeading>What it answered</SectionHeading>
          <Card className="min-w-0 px-4 py-3 text-sm">
            <Markdown text={answer} />
          </Card>
        </section>
      )}
    </>
  );
}

function Did({ thread, work, memory }: { thread: Thread; work: PrereviewWork; memory: Map<string, unknown> }) {
  return (
    <Collapsible>
      <CollapsibleTrigger className="group/did flex items-center gap-1.5 text-compact text-muted-foreground">
        <ChevronRightIcon className="size-3.5 transition-transform group-data-[panel-open]/did:rotate-90" /> What the agent did
      </CollapsibleTrigger>
      <CollapsibleContent className="flex flex-col gap-1 pt-2">
        <AgentSteps steps={work.steps} thread={thread} working={false} memory={memory} />
      </CollapsibleContent>
    </Collapsible>
  );
}

function HiddenFindings({ thread, hidden }: { thread: Thread; hidden: readonly PlacedThread[] }) {
  const each = severities.flatMap((severity) => {
    const count = hidden.filter(({ thread }) => thread.finding?.severity === severity).length;
    return count > 0 ? [`${count} ${severityLabel[severity].toLowerCase()}`] : [];
  });
  return (
    <div className="flex items-center gap-2 rounded-control border px-3 py-2 text-compact text-muted-foreground" role="status">
      <EyeOffIcon aria-hidden className="size-3.5 flex-none" />
      <span className="min-w-0 flex-1">
        {plural(hidden.length, "finding")} hidden here and in the code: {each.join(", ")}
      </span>
      <Button variant="outline" size="xs" className="text-foreground" onClick={() => void store().setFindingFilter(thread.id, () => EVERYTHING)}>
        {hidden.length === 1 ? "Show it" : "Show them"}
      </Button>
    </div>
  );
}

function Items({ icon, title, items }: { icon: ReactNode; title: string; items: readonly string[] }) {
  return (
    <section className="flex min-w-0 flex-col gap-1 text-sm">
      <h3 className="flex items-center gap-1.5 font-semibold [&>svg]:size-4">
        {icon} {title}
      </h3>
      {items.length > 0 ? (
        items.map((item, index) => (
          <div key={index} className="min-w-0 text-muted-foreground">
            <Markdown text={item} />
          </div>
        ))
      ) : (
        <EmptyLine>The agent did not say.</EmptyLine>
      )}
    </section>
  );
}

const PATH = "h-auto max-w-full min-w-0 justify-start p-0 font-mono text-meta font-normal text-info";

function Touches({ thread, touches, jump }: { thread: Thread; touches: readonly Touched[]; jump: (path: string) => void }) {
  const readOnly = useReadOnly();
  return (
    <div className="flex flex-col gap-1">
      <h4 className="text-meta text-muted-foreground">What it touches</h4>
      <ul className="flex flex-col gap-1">
        {touches.map(({ path, what, changed, found }) => (
          <li key={path} className="flex min-w-0 flex-wrap items-baseline gap-x-2">
            {!readOnly && (changed || found) ? (
              <Button
                variant="link"
                className={PATH}
                title={changed ? `Go to ${path} in the diff` : `Open ${path}`}
                onClick={() => (changed ? jump(path) : openFile(thread.id, { path }))}
              >
                <span className="truncate">{path}</span>
              </Button>
            ) : (
              <span className="min-w-0 truncate font-mono text-code">{path}</span>
            )}
            {!changed && found && (
              <Badge variant="outline" className="text-muted-foreground" title="The change leaves this file as it is">
                not changed
              </Badge>
            )}
            {what && (
              <div className="min-w-0 text-muted-foreground">
                <Markdown text={what} />
              </div>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
