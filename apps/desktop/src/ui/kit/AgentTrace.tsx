// The patterns of shadcn AI Elements (Terminal, Tool, Reasoning, …), fed by timeline items
// instead of AI SDK message parts.
import { BracesIcon, BrainIcon, TerminalIcon } from "lucide-react";
import { type MouseEvent, type ReactNode, useMemo, useRef } from "react";

import type { ItemStatus } from "../../api/protocol.gen";
import { type Timing, durationLabel, timingHint } from "../../state/durations";
import type { Printed } from "../../state/liveOutput";
import { lastThought } from "../../state/liveSteps";
import { previewText } from "../../state/preview";
import { hasThreadId } from "../../state/threadRefs";
import { Duration } from "./Duration";
import { useKeepInPlace } from "./KeepInPlace";
import { Markdown } from "./Markdown";
import { Glimpse, LastLine, OutputBlock } from "./OutputBlock";
import { type OutputRest, type OutputSource, OutputState, useOutput } from "./OutputRest";
import { useRemembered } from "./Remembered";
import { linkThreadIds } from "./ThreadRef";
import { Button } from "@/components/ui/button";
import { CodeBlock, CodeBlockContent, CodeBlockFooter, CodeBlockLine } from "@/components/ui/code-block";
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCode,
  TraceCollapsibleTrigger,
  TraceDescription,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";

type LineStatus = "running" | "error" | undefined;

function lineStatus(status: ItemStatus, failed = false): LineStatus {
  if (status === "pending") return "running";
  if (status === "failed" || status === "declined" || failed) return "error";
  return undefined;
}

function outcome(status: ItemStatus): string | null {
  return status === "declined" || status === "interrupted" ? status : null;
}

/** The user had what the item runs stopped; `stopping` until the agent confirms it. */
export type StopState = "stopping" | "stopped";

function stopText(stop: StopState): ReactNode {
  return stop === "stopping" ? "stopping…" : <span className="text-destructive">stopped by you</span>;
}

function hasContent(children: ReactNode): boolean {
  return children !== undefined && children !== null && children !== false;
}

/** Until the user opens or closes it, it is open exactly while `open` holds. */
export function ItemTrace(props: {
  icon: ReactNode;
  title: ReactNode;
  hint?: string;
  status: ItemStatus;
  /** Marks the item failed even when its status does not, as a non-zero exit does. */
  failed?: boolean;
  description?: ReactNode;
  /** Said instead of the description and of how the item ended. */
  stop?: StopState;
  timing?: Timing;
  open?: boolean;
  titleClassName?: string;
  /** Outside what folds the line. */
  actions?: ReactNode;
  /** Under the line while it is folded. */
  glimpse?: ReactNode;
  children?: ReactNode;
}) {
  // Kept while the item is scrolled out of the timeline.
  const [chosen, setChosen] = useRemembered<boolean | null>("trace-open", null);
  // The line opens downwards, so it stays put on its own, unless the list follows
  // its end; keeping it in place also stops that.
  const keep = useKeepInPlace();
  const trigger = useRef<HTMLButtonElement>(null);
  const stopped = props.stop === "stopped";
  const end = stopped ? null : outcome(props.status);
  const description = props.stop ? stopText(props.stop) : props.description;
  const line = (
    <TraceLine status={stopped ? undefined : lineStatus(props.status, props.failed)}>
      <TraceIcon>{props.icon}</TraceIcon>
      <TraceTitle className={props.titleClassName} title={props.hint}>
        {props.title}
      </TraceTitle>
      {description && <TraceDescription>{description}</TraceDescription>}
      <Duration
        timing={props.stop === "stopping" ? undefined : props.timing}
        running={props.status === "pending"}
        prefix={description ? "· " : undefined}
        as={DurationSlot}
      />
      {end && <TraceDescription>{end}</TraceDescription>}
    </TraceLine>
  );
  const withActions = (head: ReactNode) =>
    props.actions ? (
      <div className="flex w-fit max-w-full min-w-0 items-center gap-1">
        {head}
        {props.actions}
      </div>
    ) : (
      head
    );
  if (!hasContent(props.children)) {
    return (
      <Trace>
        {withActions(line)}
        {props.glimpse}
      </Trace>
    );
  }
  const open = chosen ?? props.open ?? false;
  return (
    <Trace>
      <TraceCollapsible
        open={open}
        onOpenChange={(open) => {
          keep(trigger.current);
          setChosen(open);
        }}
      >
        {withActions(<TraceCollapsibleTrigger ref={trigger}>{line}</TraceCollapsibleTrigger>)}
        <TraceCollapsibleContent>{props.children}</TraceCollapsibleContent>
      </TraceCollapsible>
      {!open && props.glimpse}
    </Trace>
  );
}

function DurationSlot(props: { title: string; children: ReactNode }) {
  return <TraceDescription title={props.title}>{props.children}</TraceDescription>;
}

/**
 * No scrolling of its own: a box that scrolls inside the timeline took the wheel from it, so
 * the timeline stopped under the pointer. `OutputBlock` does scroll, and takes care of that.
 */
const PREVIEW = { lines: 12, chars: 1600 };

function Code(props: { text: string; language: string; failed?: boolean; name: string; rest?: OutputRest | null }) {
  const { rest } = props;
  const [all, setAll] = useRemembered(`code-all:${props.name}`, false);
  const preview = useMemo(() => previewText(props.text, PREVIEW, rest?.lines), [props.text, rest?.lines]);
  const highlighted = useHighlightedCode(all || !preview.clipped ? props.text : preview.text, props.language);
  const mentions = useMemo(() => hasThreadId(props.text), [props.text]);
  const lines = useMemo(() => (mentions ? highlighted.map(linkThreadIds) : highlighted), [mentions, highlighted]);
  const keep = useKeepInPlace();
  const block = useRef<HTMLDivElement>(null);
  const toggle = (event: MouseEvent<HTMLButtonElement>) => {
    // More grows below what is being read, so the block stays; less takes away what
    // is above the button, so the button stays.
    keep(all ? event.currentTarget : block.current);
    setAll(!all);
  };
  return (
    <CodeBlock ref={block} size="sm" variant={props.failed ? "destructive" : "default"}>
      <CodeBlockContent wrap>
        {lines.map((line, index) => (
          <CodeBlockLine key={index}>{line}</CodeBlockLine>
        ))}
      </CodeBlockContent>
      {preview.clipped && (
        <CodeBlockFooter className="-mt-1.5">
          <Button variant="ghost" size="xs" className="-ml-2 text-muted-foreground" onClick={toggle}>
            {all ? "Show less" : preview.lines > 1 ? `Show all ${preview.lines} lines` : "Show all"}
          </Button>
          {rest && <OutputState rest={rest} />}
        </CodeBlockFooter>
      )}
    </CodeBlock>
  );
}

/** What a command printed: so far, or all of it. One block, so that it does not start anew as the command ends. */
function CommandOutput(props: { live?: Printed; text: string; source?: OutputSource; running: boolean; failed?: boolean }) {
  const { live } = props;
  const { text, rest } = useOutput(props.text, props.source);
  const printed = useMemo(() => live ?? { text, skipped: 0 }, [live, text]);
  return <OutputBlock output={printed} live={props.running} failed={props.failed} rest={rest} />;
}

function ToolOutput({ text, source, failed }: { text: string; source?: OutputSource; failed?: boolean }) {
  const output = useOutput(text, source);
  return <Code name="output" text={output.text} language="ansi" failed={failed} rest={output.rest} />;
}

export function CommandTrace(props: {
  command: string;
  output?: string | null;
  /** Reads the rest of an output that came cut. */
  source?: OutputSource;
  /** What it printed so far, while it runs. */
  live?: Printed;
  /** The agent went on without waiting for it. */
  background?: boolean;
  exitCode?: number | null;
  status: ItemStatus;
  stop?: StopState;
  timing?: Timing;
  actions?: ReactNode;
  open?: boolean;
  /** What the command did, shown under its output: the files it changed. */
  children?: ReactNode;
}) {
  // The code of a killed command says nothing: the user stopped it.
  const failed = props.stop !== "stopped" && props.exitCode !== undefined && props.exitCode !== null && props.exitCode !== 0;
  const running = props.status === "pending";
  const verb = running ? "Running" : "Ran";
  const { live, output } = props;
  const last = live?.text ?? output;
  return (
    <ItemTrace
      icon={<TerminalIcon />}
      title={
        failed ? (
          <>
            <TraceCode>{props.command}</TraceCode> exited with code {props.exitCode}
          </>
        ) : (
          <>
            {verb} <TraceCode>{props.command}</TraceCode>
          </>
        )
      }
      hint={props.command}
      status={props.status}
      failed={failed}
      timing={props.timing}
      description={running && props.background && "in the background"}
      stop={props.stop}
      actions={props.actions}
      open={props.open}
      glimpse={running && last && <LastLine text={last} />}
    >
      {live || output || props.children ? (
        <div className="flex min-w-0 flex-col gap-2">
          {(live || output) && (
            <CommandOutput live={live} text={output ?? ""} source={props.source} running={running} failed={failed} />
          )}
          {props.children}
        </div>
      ) : null}
    </ItemTrace>
  );
}

export function ToolTrace(props: {
  icon: ReactNode;
  title: ReactNode;
  hint?: string;
  status: ItemStatus;
  input?: unknown;
  output?: string | null;
  /** Reads the rest of an output that came cut. */
  source?: OutputSource;
  /** What it printed so far, while it runs. */
  live?: Printed;
  /** It runs a task of its own, so its output reads as a command's: from the end. */
  task?: boolean;
  /** Said beside how long it has run. */
  description?: string;
  stop?: StopState;
  timing?: Timing;
  actions?: ReactNode;
}) {
  const running = props.status === "pending";
  const { live, output, source } = props;
  const printed = live || (props.task && output);
  const last = live?.text ?? output;
  const failed = props.status === "failed";
  // An empty object says nothing a reader needs to unfold.
  const hasInput =
    props.input !== undefined &&
    props.input !== null &&
    !(typeof props.input === "object" && Object.keys(props.input).length === 0);
  return (
    <ItemTrace
      icon={props.icon}
      title={props.title}
      hint={props.hint}
      status={props.status}
      timing={props.timing}
      description={props.description}
      stop={props.stop}
      actions={props.actions}
      glimpse={running && printed && last && <LastLine text={last} />}
    >
      {hasInput || printed || output ? (
        <div className="flex flex-col gap-2">
          {hasInput && <Code name="input" text={JSON.stringify(props.input, null, 2)} language="json" />}
          {printed ? (
            <CommandOutput live={live} text={output ?? ""} source={source} running={running} failed={failed && props.stop !== "stopped"} />
          ) : output ? (
            <ToolOutput text={output} source={source} failed={failed} />
          ) : null}
        </div>
      ) : null}
    </ItemTrace>
  );
}

/** `follow`: the text shows as it comes, and folds away once the thinking is over. */
export function ReasoningTrace(props: { text: string; status: ItemStatus; timing?: Timing; follow?: boolean }) {
  const thinking = props.status === "pending";
  // Once done, how long it took is part of the title; while it streams, a live count follows.
  const took = thinking ? null : durationLabel(props.timing, false, 0);
  return (
    <ItemTrace
      icon={<BrainIcon />}
      title={took ? `Thought for ${took}` : thinking ? "Thinking" : "Thought"}
      hint={took && props.timing ? timingHint(props.timing) : undefined}
      status={props.status}
      timing={thinking ? props.timing : undefined}
      open={thinking && props.follow}
      glimpse={thinking && <Glimpse words={lastThought(props.text)} />}
    >
      {/* The step's size, not the answer's: thinking is part of the work, not what it says. */}
      {props.text ? (
        <div className="text-(length:--timeline-step-text)">
          <Markdown text={props.text} />
        </div>
      ) : null}
    </ItemTrace>
  );
}

export function DataTrace(props: {
  title: string;
  status: ItemStatus;
  value: unknown;
  description?: ReactNode;
  timing?: Timing;
}) {
  return (
    <ItemTrace
      icon={<BracesIcon />}
      title={props.title}
      status={props.status}
      description={props.description}
      timing={props.timing}
    >
      <Code name="value" text={JSON.stringify(props.value, null, 2)} language="json" />
    </ItemTrace>
  );
}
