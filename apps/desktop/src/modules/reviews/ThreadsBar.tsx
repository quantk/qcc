// Over the diff of a review: which findings are shown in it, and going from thread to thread.

import { ChevronDownIcon, ChevronUpIcon, EyeIcon, EyeOffIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef } from "react";

import type { Thread } from "../../api/protocol.gen";
import { type Level, filterOf, noneShown, passes, withAll, withLevel } from "../../state/findingFilter";
import { type DiffView, type ThreadStop, type Gone, positionIn } from "../../state/threadNav";
import { severityLabel } from "../../state/prereview";
import { store } from "../../state/store";
import { plural } from "../../util/format";
import { type Direction, STEP_KEYS, StepButton, useStepKeys } from "../changes/stepKeys";
import { SeverityIcon } from "./findings";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";

/** Of the review on the screen, for the commands. */
let stepNow: ((direction: Direction) => void) | null = null;

export const canStep = (): boolean => stepNow !== null;
export const stepThread = (direction: Direction): void => stepNow?.(direction);

/** Each level there is, on or off, and all of them at once. `short`: known by their icons. */
export function FindingFilterControl({ thread, levels, short = false }: { thread: Thread; levels: readonly Level[]; short?: boolean }) {
  if (levels.length === 0) return null;
  const filter = filterOf(thread.prereview);
  const none = noneShown(filter, levels);
  const label = none ? "Show them all" : "Hide them all";
  return (
    <div role="group" aria-label="Threads shown, by severity" className="flex flex-none items-center gap-1">
      <ToggleGroup multiple variant="outline" size="sm" spacing={0} value={levels.flatMap(({ severity }) => (passes(filter, severity) ? [severity] : []))}>
        {levels.map((level) => (
          <LevelToggle
            key={level.severity}
            level={level}
            shown={passes(filter, level.severity)}
            short={short}
            toggle={() => void store().setFindingFilter(thread.id, (now) => withLevel(now, levels, level.severity))}
          />
        ))}
      </ToggleGroup>
      {levels.length > 1 && (
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={label}
          title={none ? "Show the threads as before" : "Hide all threads with a severity but those something goes on in"}
          onClick={() => void store().setFindingFilter(thread.id, (now) => withAll(now, levels))}
        >
          {none ? <EyeOffIcon /> : <EyeIcon />}
        </Button>
      )}
    </div>
  );
}

function LevelToggle({ level, shown, short, toggle }: { level: Level; shown: boolean; short: boolean; toggle: () => void }) {
  const { severity, count } = level;
  const name = severityLabel[severity];
  const what = `${plural(count, "thread")} of ${name.toLowerCase()} severity`;
  return (
    <ToggleGroupItem
      value={severity}
      aria-label={`${name}: ${count}`}
      title={shown ? `Hide ${what}` : `Show ${what}`}
      className="text-muted-foreground tabular-nums hover:text-muted-foreground aria-pressed:text-foreground aria-pressed:hover:text-foreground"
      onClick={toggle}
    >
      <SeverityIcon severity={severity} className={shown ? undefined : "text-muted-foreground"} />
      {!short && <span className="@max-[559px]/review:hidden">{name}</span>}
      {count}
    </ToggleGroupItem>
  );
}

export function ThreadsBar(props: {
  thread: Thread;
  levels: readonly Level[];
  stops: readonly ThreadStop[];
  /** Nothing in it waits for the user's word. */
  isSettled: (id: string) => boolean;
  elsewhere: number;
  /** The diff shows only what is new. */
  partial: boolean;
  gone: Gone | null;
  isOpen: (id: string) => boolean;
  view: DiffView;
  /** `focus`: the card gone to takes the keys. */
  go: (stop: ThreadStop, focus: boolean) => void;
  openReview: () => void;
}): ReactNode {
  const { thread, levels, stops, isSettled, elsewhere, partial, gone, isOpen, view, go, openReview } = props;
  const bar = useRef<HTMLDivElement>(null);
  const position = useRef(() => positionIn(stops, view, gone, isOpen));
  position.current = () => positionIn(stops, view, gone, isOpen);
  const { current } = position.current();
  const step = useCallback(
    (direction: Direction, focus = true) => {
      const { previous, next } = position.current();
      const stop = stops[direction === 1 ? next : previous];
      if (stop) go(stop, focus);
    },
    [stops, go],
  );
  const shown = stops.length > 0 || elsewhere > 0 || levels.length > 0;
  useStepKeys(bar, shown, step);
  const steps = shown && stops.length > 0;
  useEffect(() => {
    if (!steps) return;
    stepNow = step;
    return () => {
      if (stepNow === step) stepNow = null;
    };
  }, [steps, step]);

  if (!shown) return null;
  const left = stops.filter(({ id }) => !isSettled(id)).length;
  const place = current >= 0 ? `${current + 1} of ${stops.length}` : plural(stops.length, "open thread");
  return (
    <div ref={bar} role="toolbar" aria-label="Threads" className="flex flex-none items-center gap-2 border-b bg-muted px-3 py-1.5 text-compact">
      <FindingFilterControl thread={thread} levels={levels} />
      <span className="flex min-w-0 flex-1 items-center justify-end gap-x-2">
        {elsewhere > 0 && (
          <Button
            variant="link"
            className="h-auto min-w-0 p-0 text-meta font-normal text-muted-foreground"
            title={`${plural(elsewhere, "thread")} ${partial ? "not in what is new" : "about no lines of this change"}: read them on the Review page`}
            onClick={openReview}
          >
            <span className="truncate">
              +{elsewhere}
              <span className="@max-[559px]/review:sr-only"> on Review</span>
            </span>
          </Button>
        )}
        <span className="flex-none tabular-nums" aria-live="polite">
          {stops.length > 0 ? place : "None in the code"}
          {left < stops.length && (
            <span className="text-muted-foreground" title="The rest wait for the author, or for you to send what you wrote: they are passed folded">
              {" · "}
              {left > 0 ? `${left} left` : "none left"}
            </span>
          )}
        </span>
      </span>
      <span className="flex flex-none items-center">
        <StepButton label="Previous thread" keys={STEP_KEYS.previous} disabled={stops.length === 0} onClick={(event) => step(-1, event.detail > 0)}>
          <ChevronUpIcon />
        </StepButton>
        <StepButton label="Next thread" keys={STEP_KEYS.next} disabled={stops.length === 0} onClick={(event) => step(1, event.detail > 0)}>
          <ChevronDownIcon />
        </StepButton>
      </span>
    </div>
  );
}
