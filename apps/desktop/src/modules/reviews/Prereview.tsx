// What the agent made of the change before the user read it: what it does, what to look at, and
// how far the agent looked.

import { ChevronRightIcon, CircleCheckIcon, CircleHelpIcon, CodeIcon, EyeOffIcon, InfoIcon, RotateCwIcon, ScanSearchIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, type RefObject, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { Finding, PrereviewReport, Thread, ThreadReview, Touched } from "../../api/protocol.gen";
import { linesLabel } from "../../state/codePlace";
import { EVERYTHING } from "../../state/findingFilter";
import { isShown, skipMark, talkState } from "../../state/findingTalks";
import {
  type PrereviewPhase,
  type PrereviewWork,
  dismissedFindings,
  emptyVerdict,
  isElsewhere,
  isUnderWay,
  kindLabel,
  leftFindings,
  openFindings,
  plainTitle,
  prereviewPhase,
  prereviewWork,
  severities,
  severityLabel,
} from "../../state/prereview";
import { isOutdated } from "../../state/questionPlaces";
import { commentMark, isDecided, isOut } from "../../state/reviewComments";
import { questionLabel, workLine } from "../../state/reviewQuestions";
import { failureText } from "../../state/selectors";
import { store } from "../../state/store";
import { type Timeline, emptyTimeline } from "../../state/timeline";
import { Card, EmptyLine, EmptyState, InteractionPrompt, Markdown, SectionHeading, StopButton, openFile } from "../../ui/kit";
import { plural, relativeTime, sentence } from "../../util/format";
import { useNow } from "../../util/useNow";
import { ResumeBar } from "../resume/ResumeViews";
import { StepsContext } from "../timeline/ItemView";
import { FindingFilterControl } from "./FindingsBar";
import { CardMenu, CommentButton, SkipButton } from "./cardActions";
import { CommentDraft } from "./CommentDraft";
import { SeenMark, SeverityBadge, SeverityIcon } from "./findings";
import { Quote } from "./QuestionCard";
import { useReadOnly } from "./readOnly";
import { AgentSteps } from "./Steps";
import { AskedIcon } from "./talk";
import type { FindingLinks } from "./useNotes";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { cn } from "@/lib/utils";

type Links = FindingLinks & {
  /** To a file in the diff. */
  jump: (path: string) => void;
};

export function Prereview(
  props: {
    thread: Thread;
    review: ThreadReview;
    timeline: Timeline | undefined;
    /** How far it was scrolled when it was last left. */
    scrolled: RefObject<number>;
    lead?: ReactNode;
    children?: ReactNode;
  } & Links,
) {
  const { thread, review, timeline = emptyTimeline, scrolled, lead, children } = props;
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
      aria-label="Pre-review"
      className="absolute inset-0 z-10 overflow-y-auto bg-background"
      onScroll={(event) => {
        scrolled.current = event.currentTarget.scrollTop;
      }}
    >
      <StepsContext value={timeline.steps}>
        <div className="@container/prereview mx-auto flex w-full max-w-4xl flex-col gap-5 px-6 py-5 narrow:px-gutter">
          {lead}
          {phase === "none" && !report && readOnly ? (
            <EmptyLine>There was no pre-review.</EmptyLine>
          ) : phase === "none" && !report ? (
            <EmptyState icon={ScanSearchIcon} title="No pre-review yet">
              <span className="flex flex-col items-center gap-3">
                <span>
                  The agent reads the whole change before you do and points out what is dangerous, wrong or badly designed. Nothing is sent to the
                  author by itself.
                </span>
                <Button size="sm" disabled={run.starting} onClick={() => run.start()}>
                  <ScanSearchIcon /> Run pre-review
                </Button>
                <RunError error={run.error} />
              </span>
            </EmptyState>
          ) : (
            <>
              <State thread={thread} phase={phase} work={work} run={run} memory={memory} />
              {report && <Report {...props} report={report} moved={report.head !== review.head} settled={phase === "reported"} run={run} />}
              {phase !== "none" && !isUnderWay(phase) && work.steps.length > 0 && <Did thread={thread} work={work} memory={memory} />}
            </>
          )}
          {children}
        </div>
      </StepsContext>
    </div>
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

function Report(props: { thread: Thread; report: PrereviewReport; moved: boolean; settled: boolean; run: Run } & Links) {
  const { thread, report, moved, settled, run, jump } = props;
  const now = useNow(30_000);
  const readOnly = useReadOnly();
  const open = openFindings(thread.prereview);
  // Of an archived review everything is read here alone.
  const shown = readOnly ? open : open.filter((finding) => isShown(thread, finding, props.talks, null));
  const left = leftFindings(thread).length;
  const skipped = dismissedFindings(thread.prereview);
  const { summary, touches = [], fine = [], unchecked = [] } = report;
  const time = relativeTime(report.at, now);
  const about = (
    <>
      {settled ? "" : "The result before · "}commit <code>{report.head.slice(0, 8)}</code> · {time === "now" ? "just now" : `${time} ago`}
    </>
  );
  return (
    <>
      <SectionHeading as="h2" hint={about} actions={settled && <RunAgain run={run} />}>
        Pre-review
      </SectionHeading>
      {moved && (
        <p className="flex items-start gap-2 rounded-control border bg-muted/40 px-3 py-2 text-compact text-muted-foreground" role="status">
          <InfoIcon aria-hidden className="mt-0.5 size-3.5 flex-none" />
          The change has newer commits than the one this is about. Findings moved along with their lines; the new code was not looked at.
        </p>
      )}
      {(summary || touches.length > 0) && (
        <Card as="section" className="flex flex-col gap-3 px-4 py-3 text-sm">
          <h3 className="font-semibold">What it does</h3>
          {summary && <Markdown text={summary} />}
          {touches.length > 0 && <Touches thread={thread} touches={touches} jump={jump} />}
        </Card>
      )}
      <section className="flex flex-col gap-2">
        <SectionHeading
          hint={
            open.length > 0
              ? `${plural(open.length, "finding")}${left < open.length ? ` · ${left > 0 ? left : "none"} left` : ""} · the author sees only the comments you send`
              : undefined
          }
          actions={!readOnly && <FindingFilterControl thread={thread} />}
        >
          Look at these
        </SectionHeading>
        {open.length > 0 ? (
          <Card className="flex flex-col divide-y">
            {shown.length < open.length && <HiddenFindings thread={thread} hidden={open.filter((finding) => !shown.includes(finding))} />}
            {shown.map((finding) => (
              <FindingRow key={finding.id} finding={finding} {...props} />
            ))}
          </Card>
        ) : (
          <EmptyLine>{skipped.length > 0 ? "You skipped every finding." : emptyVerdict(report)}</EmptyLine>
        )}
      </section>
      {(fine.length > 0 || unchecked.length > 0) && (
        <div className="grid gap-5 @min-[600px]/prereview:grid-cols-2">
          <Said icon={<CircleCheckIcon className="text-success" />} title="Looked fine" items={fine} />
          <Said icon={<CircleHelpIcon className="text-muted-foreground" />} title="Not checked" items={unchecked} />
        </div>
      )}
      {skipped.length > 0 && (
        <section className="flex flex-col gap-1">
          <SectionHeading count={skipped.length}>Skipped</SectionHeading>
          <ul className="flex flex-col text-compact text-muted-foreground">
            {skipped.map((finding) => (
              <li key={finding.id} className="flex min-w-0 flex-col gap-1.5 py-0.5">
                <div className="flex min-w-0 items-center gap-2">
                  <SeverityIcon severity={finding.severity} label={`Severity: ${finding.severity}`} />
                  <span className="min-w-0 truncate" title={plainTitle(finding)}>
                    {plainTitle(finding)}
                  </span>
                  <TalkLink finding={finding} {...props} />
                  <SkipButton mark={skipMark(props.talks.get(finding.id) ?? [], true)} skip={(on) => props.skip(finding, on)} named />
                </div>
                {props.talkIn(finding)}
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

function HiddenFindings({ thread, hidden }: { thread: Thread; hidden: readonly Finding[] }) {
  const each = severities.flatMap((severity) => {
    const count = hidden.filter((finding) => finding.severity === severity).length;
    return count > 0 ? [`${count} ${severityLabel[severity].toLowerCase()}`] : [];
  });
  return (
    <div className="flex items-center gap-2 px-4 py-2 text-compact text-muted-foreground" role="status">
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

function Said({ icon, title, items }: { icon: ReactNode; title: string; items: readonly string[] }) {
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

/** That the user asked about the finding, and how it goes; leads to the conversation where that is elsewhere. */
function TalkLink({ finding, talks, goToTalk, talkIn }: { finding: Finding } & Links) {
  const state = talkState(talks.get(finding.id) ?? []);
  if (!state || talkIn(finding)) return null;
  return (
    <Button variant="link" className="h-auto flex-none p-0 text-meta font-normal text-foreground" title="Go to what you asked about it" onClick={() => goToTalk(finding)}>
      <AskedIcon state={state} /> You asked{state === "done" ? "" : `: ${questionLabel[state].toLowerCase()}`}
    </Button>
  );
}

function FindingRow(props: { thread: Thread; finding: Finding } & Links) {
  const { thread, finding, goToFinding, skip, commentOn, standingIn, talks, talkIn, goneTo } = props;
  const { place, outside, said } = finding;
  const readOnly = useReadOnly();
  const standing = standingIn(finding);
  const first = place?.lines.find((line) => line.new != null)?.new;
  const open = () => {
    if (!isElsewhere(finding)) goToFinding(finding);
    else if (place) openFile(thread.id, { path: place.path, line: first ?? undefined, lines: place.lines.length });
  };
  const about = talks.get(finding.id) ?? [];
  const { comment, press, to } = commentOn(finding);
  const here = goneTo !== null && about.some(({ id }) => id === goneTo);
  return (
    <article className={cn("flex flex-col gap-2 px-4 py-3 text-sm ring-primary first:rounded-t-card last:rounded-b-card transition-shadow duration-300 ring-inset", here ? "ring-2" : "ring-0")} aria-label={plainTitle(finding)}>
      <div className="flex flex-wrap items-start gap-x-3 gap-y-2">
        <div className="flex min-w-0 flex-1 basis-80 flex-col gap-1">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <SeverityBadge severity={finding.severity} />
            <h4 className="min-w-0 font-semibold wrap-anywhere">{plainTitle(finding)}</h4>
            <span className="text-muted-foreground">{kindLabel(finding)}</span>
          </div>
          {finding.text && <Markdown text={finding.text} />}
          <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-meta text-muted-foreground">
            {place && readOnly && (
              <span className="min-w-0 truncate font-mono">
                {place.path}:{linesLabel(place.lines)}
              </span>
            )}
            {place && !readOnly && (
              <Button variant="link" className={PATH} title={outside ? "Open the file" : "Show it in the code"} onClick={open}>
                <span className="truncate">
                  {place.path}:{linesLabel(standing.at === "lines" ? standing.lines : place.lines)}
                </span>
              </Button>
            )}
            {isOutdated(standing) && (
              <Badge variant="outline" title="The change moved on since the pre-review: these lines are no longer in it">
                Outdated
              </Badge>
            )}
            {outside && <span>not changed here</span>}
            {!place && said && (
              <span className="min-w-0 wrap-anywhere" title="qcc found no such lines, so the finding is not shown in the code">
                <code>{said}</code>, no such lines
              </span>
            )}
            <SeenMark finding={finding} />
            <TalkLink {...props} />
          </div>
        </div>
        {!readOnly && (
          <div className="flex flex-none items-center gap-1.5">
            {place && (
              <Button variant="outline" size="sm" onClick={open}>
                <CodeIcon /> Open
              </Button>
            )}
            <CommentButton mark={commentMark(comment, talkState(about))} press={press} named />
            {!isOut(comment) && <SkipButton mark={skipMark(about, false)} skip={(on) => skip(finding, on)} named />}
            {!isElsewhere(finding) && <CardMenu questions={about} ofFinding />}
          </div>
        )}
      </div>
      {readOnly && place && place.lines.length > 0 && <Quote place={place} />}
      {talkIn(finding) ?? (comment && isDecided(comment) && <CommentDraft review={thread} comment={comment} to={to} />)}
    </article>
  );
}
