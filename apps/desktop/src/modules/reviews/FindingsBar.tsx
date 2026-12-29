// Over the diff of a review: which findings are shown in it, and going from one to the next.

import { ChevronDownIcon, ChevronUpIcon, EyeIcon, EyeOffIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef } from "react";

import type { Thread } from "../../api/protocol.gen";
import { type Level, levelsOf, noneShown, withAll, withLevel } from "../../state/findingFilter";
import { type DiffView, type FindingStop, type Gone, positionIn } from "../../state/findingNav";
import { isDismissed, severityLabel } from "../../state/prereview";
import { store } from "../../state/store";
import { plural } from "../../util/format";
import { type Direction, STEP_KEYS, StepButton, useStepKeys } from "../changes/stepKeys";
import { SeverityIcon } from "./findings";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";

/** Of the review on the screen, for the commands. */
let stepNow: ((direction: Direction) => void) | null = null;

export const canStep = (): boolean => stepNow !== null;
export const stepFinding = (direction: Direction): void => stepNow?.(direction);

/** Each level there is, on or off, and all of them at once. */
export function FindingFilterControl({ thread }: { thread: Thread }) {
  const levels = levelsOf(thread.prereview);
  if (levels.length === 0) return null;
  const none = noneShown(levels);
  const label = none ? "Show findings" : "Hide findings";
  return (
    <div role="group" aria-label="Findings shown" className="flex flex-none items-center gap-1">
      <ToggleGroup multiple variant="outline" size="sm" spacing={0} value={levels.flatMap(({ severity, shown }) => (shown ? [severity] : []))}>
        {levels.map((level) => (
          <LevelToggle key={level.severity} thread={thread} level={level} />
        ))}
      </ToggleGroup>
      {levels.length > 1 && (
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={label}
          title={none ? "Show the findings as before" : "Hide all findings but those you asked about"}
          onClick={() => void store().setFindingFilter(thread.id, withAll)}
        >
          {none ? <EyeOffIcon /> : <EyeIcon />}
        </Button>
      )}
    </div>
  );
}

function LevelToggle({ thread, level }: { thread: Thread; level: Level }) {
  const { severity, count, shown } = level;
  const name = severityLabel[severity];
  const what = `${plural(count, "finding")} of ${name.toLowerCase()} severity`;
  return (
    <ToggleGroupItem
      value={severity}
      aria-label={`${name}: ${count}`}
      title={shown ? `Hide ${what}` : `Show ${what}`}
      className="text-muted-foreground tabular-nums hover:text-muted-foreground aria-pressed:text-foreground aria-pressed:hover:text-foreground"
      onClick={() => void store().setFindingFilter(thread.id, (now) => withLevel(now, severity))}
    >
      <SeverityIcon severity={severity} className={shown ? undefined : "text-muted-foreground"} />
      <span className="@max-[559px]/review:hidden">{name}</span>
      {count}
    </ToggleGroupItem>
  );
}

export function FindingsBar(props: {
  thread: Thread;
  stops: readonly FindingStop[];
  /** Skipped or commented on. */
  isSettled: (id: string) => boolean;
  elsewhere: number;
  gone: Gone | null;
  isOpen: (id: string) => boolean;
  view: DiffView;
  /** `focus`: the card gone to takes the keys. */
  go: (stop: FindingStop, focus: boolean) => void;
  openPrereview: () => void;
}): ReactNode {
  const { thread, stops, isSettled, elsewhere, gone, isOpen, view, go, openPrereview } = props;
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
  const shown = (thread.prereview?.report?.findings?.length ?? 0) > 0;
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
  const left = stops.filter(({ finding }) => !isSettled(finding.id)).length;
  const place = current >= 0 ? `${current + 1} of ${stops.length}` : plural(stops.length, "finding");
  return (
    <div ref={bar} role="toolbar" aria-label="Findings" className="flex flex-none items-center gap-2 border-b bg-muted px-3 py-1.5 text-compact">
      <FindingFilterControl thread={thread} />
      <span className="flex min-w-0 flex-1 items-center justify-end gap-x-2">
        {elsewhere > 0 && (
          <Button
            variant="link"
            className="h-auto min-w-0 p-0 text-meta font-normal text-muted-foreground"
            title={`${plural(elsewhere, "finding")} about no lines of this change: read them on the Pre-review page`}
            onClick={openPrereview}
          >
            <span className="truncate">
              +{elsewhere}
              <span className="@max-[559px]/review:sr-only"> on Pre-review</span>
            </span>
          </Button>
        )}
        <span className="flex-none tabular-nums" aria-live="polite">
          {stops.length > 0 ? place : "None in the code"}
          {left < stops.length && (
            <span className="text-muted-foreground" title="Those you skipped or commented on are counted, and passed folded">
              {" · "}
              {left > 0 ? `${left} left` : stops.every(({ finding }) => isDismissed(thread.prereview, finding.id)) ? "all skipped" : "none left"}
            </span>
          )}
        </span>
      </span>
      <span className="flex flex-none items-center">
        <StepButton label="Previous finding" keys={STEP_KEYS.previous} disabled={stops.length === 0} onClick={(event) => step(-1, event.detail > 0)}>
          <ChevronUpIcon />
        </StepButton>
        <StepButton label="Next finding" keys={STEP_KEYS.next} disabled={stops.length === 0} onClick={(event) => step(1, event.detail > 0)}>
          <ChevronDownIcon />
        </StepButton>
      </span>
    </div>
  );
}
