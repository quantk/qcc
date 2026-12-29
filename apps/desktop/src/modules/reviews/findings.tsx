// What the pre-review pointed out: the marks it is known by, and its row under the lines of the diff.

import { CheckIcon, CircleHelpIcon, InfoIcon, MessageCircleQuestionIcon, OctagonAlertIcon, RotateCcwIcon, TriangleAlertIcon, XIcon } from "lucide-react";
import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

import { latinKey } from "../../../electron/shared.mjs";
import type { Finding, Severity, Thread } from "../../api/protocol.gen";
import { linesLabel } from "../../state/codePlace";
import { isLive, talkState } from "../../state/findingTalks";
import { kindLabel, plainTitle, severityLabel } from "../../state/prereview";
import { type Standing, isOutdated } from "../../state/questionPlaces";
import { Markdown } from "../../ui/kit";
import { NoteCard, NoteHead } from "../changes/review";
import { Quote } from "./QuestionCard";
import { FindingTalk, FoldButton, StateBadge, settle } from "./talk";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const SEVERITY = {
  high: { icon: OctagonAlertIcon, tone: "text-destructive" },
  medium: { icon: TriangleAlertIcon, tone: "text-warning" },
  low: { icon: InfoIcon, tone: "text-muted-foreground" },
} as const;

/** Without a `label` it is named by what it stands in. */
export function SeverityIcon({ severity, label, className }: { severity: Severity; label?: string; className?: string }) {
  const { icon: Icon, tone } = SEVERITY[severity];
  return (
    <span className="flex-none" title={label}>
      <Icon aria-label={label} aria-hidden={!label} className={cn("size-3.5", tone, className)} />
    </span>
  );
}

export function SeverityBadge({ severity }: { severity: Severity }) {
  const { icon: Icon, tone } = SEVERITY[severity];
  return (
    <Badge variant="outline" className={tone} title={`Severity: ${severityLabel[severity].toLowerCase()}`}>
      <Icon aria-hidden /> {severityLabel[severity]}
    </Badge>
  );
}

export function SeenMark({ finding }: { finding: Finding }) {
  return finding.seen ? (
    <span className="inline-flex flex-none items-center gap-1 whitespace-nowrap" title="The agent says it saw this in the code">
      <CheckIcon aria-hidden className="size-3.5" /> seen in code
    </span>
  ) : (
    <span className="inline-flex flex-none items-center gap-1 whitespace-nowrap text-warning" title="The agent did not confirm this in the code">
      <CircleHelpIcon aria-hidden className="size-3.5" /> a guess, not confirmed
    </span>
  );
}

/** What was found, and under it what the user asked about it: one card, one conversation. */
export function FindingCard(props: {
  review: Thread;
  finding: Finding;
  questions: readonly Thread[];
  standing: Standing;
  dismissed: boolean;
  goneTo: string | null;
  /** The card to take the keys when it is gone to. */
  focusing: RefObject<string | null>;
  touched: () => void;
  opened: boolean;
  open: (opened: boolean) => void;
  ask: () => void;
  dismiss: (dismissed: boolean) => void;
  onDone: () => void;
  memory: Map<string, unknown>;
}) {
  const { review, finding, questions, standing, dismissed, goneTo, focusing, touched, opened, open, ask, dismiss, onDone, memory } = props;
  const { place } = finding;
  const moved = place && standing.at !== "lines";
  const lines = place && linesLabel(place.lines);
  const state = talkState(questions);
  const title = plainTitle(finding);
  const here = goneTo === finding.id || questions.some(({ id }) => id === goneTo);
  const card = useRef<HTMLDivElement>(null);
  const arrived = goneTo === finding.id;
  useEffect(() => {
    if (!arrived) return;
    if (focusing.current === finding.id) {
      focusing.current = null;
      card.current?.focus({ preventScroll: true });
    }
    // At the end of the diff there was no room to bring it higher before it was measured.
    const frame = requestAnimationFrame(() => card.current?.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, [arrived, focusing, finding.id]);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey || dismissed) return;
    switch (latinKey(event.key, event.code, false)) {
      case "a":
        ask();
        break;
      case "e":
        if (state === null || state === "done" || isLive(state)) return;
        onDone();
        settle(questions);
        break;
      case "d":
        // The card goes; the diff around it scrolls on with the keys.
        event.currentTarget.parentElement?.closest<HTMLElement>("[tabindex]")?.focus({ preventScroll: true });
        dismiss(true);
        break;
      default:
        return;
    }
    event.preventDefault();
    event.stopPropagation();
  };
  return (
    <NoteCard ref={card} id={finding.id} settled={!opened && state === "done"} flashed={here} onPointerDown={touched} onKeyDown={onKeyDown}>
      <NoteHead>
        <FoldButton opened={opened} open={open} what="the finding" />
        <SeverityBadge severity={finding.severity} />
        {dismissed && (
          <Badge variant="secondary" title="It stays here until you are done with what you asked about it">
            Dismissed
          </Badge>
        )}
        {isOutdated(standing) && (
          <Badge variant="outline" title="The change moved on since the pre-review: these lines are no longer in it">
            Outdated
          </Badge>
        )}
        {opened ? (
          <span className="min-w-0 flex-1 truncate">{origin(finding)}</span>
        ) : (
          <>
            <button
              type="button"
              className="min-w-0 flex-1 cursor-pointer truncate border-0 bg-transparent p-0 text-left text-sm font-medium text-foreground"
              title={title}
              onClick={() => open(true)}
            >
              {title}
            </button>
            {state ? <StateBadge state={state} /> : <span className="min-w-0 truncate @max-[899px]/review:hidden">{origin(finding)}</span>}
          </>
        )}
        {dismissed ? (
          <Button variant="ghost" size="xs" title="Take the finding back" onClick={() => dismiss(false)}>
            <RotateCcwIcon /> Bring back
          </Button>
        ) : (
          <>
            <Button variant="ghost" size="xs" title="Ask the agent about this finding (A)" onClick={ask}>
              <MessageCircleQuestionIcon /> Ask
            </Button>
            <Button
              variant="ghost"
              size="icon-xs"
              title={
                isLive(state)
                  ? "Dismiss the finding (D): it goes from the code once the conversation about it is over"
                  : "Dismiss the finding (D): it goes from the code, and can be brought back on the Pre-review screen"
              }
              aria-label="Dismiss the finding"
              onClick={() => dismiss(true)}
            >
              <XIcon />
            </Button>
          </>
        )}
      </NoteHead>
      {opened && (
        <div className="flex min-w-0 flex-col gap-1.5">
          <p className="font-medium wrap-anywhere">{title}</p>
          {finding.text && <Markdown text={finding.text} />}
          {place && moved && (
            <>
              <span className="truncate font-mono text-meta text-muted-foreground">{standing.at === "lead" ? `${place.path}:${lines}` : lines}</span>
              <Quote place={place} />
            </>
          )}
          <span className="text-meta text-muted-foreground">
            <SeenMark finding={finding} />
          </span>
          <FindingTalk
            review={review}
            finding={finding}
            questions={questions}
            field
            goneTo={goneTo}
            memory={memory}
            onDone={onDone}
            onDelete={() => open(true)}
          />
        </div>
      )}
    </NoteCard>
  );
}

const origin = (finding: Finding): string =>
  ["Pre-review", kindLabel(finding), ...(finding.seen ? [] : ["a guess"])].filter(Boolean).join(" · ");
