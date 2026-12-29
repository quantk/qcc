// What the pre-review pointed out: the marks it is known by, and its row under the lines of the diff.

import { CheckIcon, ChevronDownIcon, ChevronRightIcon, CircleHelpIcon, InfoIcon, MessageCircleQuestionIcon, OctagonAlertIcon, TriangleAlertIcon, XIcon } from "lucide-react";

import type { Finding, Severity } from "../../api/protocol.gen";
import { linesLabel } from "../../state/codePlace";
import { kindLabel, plainTitle, severityLabel } from "../../state/prereview";
import { type Standing, isOutdated } from "../../state/questionPlaces";
import { Markdown } from "../../ui/kit";
import { NoteCard, NoteHead } from "../changes/review";
import { Quote } from "./QuestionCard";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const SEVERITY = {
  high: { icon: OctagonAlertIcon, tone: "text-destructive" },
  medium: { icon: TriangleAlertIcon, tone: "text-warning" },
  low: { icon: InfoIcon, tone: "text-muted-foreground" },
} as const;

export function SeverityIcon({ severity, label, className }: { severity: Severity; label: string; className?: string }) {
  const { icon: Icon, tone } = SEVERITY[severity];
  return (
    <span className="flex-none" title={label}>
      <Icon aria-label={label} className={cn("size-3.5", tone, className)} />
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

export function FindingCard(props: {
  finding: Finding;
  standing: Standing;
  flashed: boolean;
  opened: boolean;
  open: (opened: boolean) => void;
  ask: () => void;
  dismiss: () => void;
}) {
  const { finding, standing, flashed, opened, open } = props;
  const { place } = finding;
  const moved = place && standing.at !== "lines";
  const lines = place && linesLabel(place.lines);
  return (
    <NoteCard id={finding.id} flashed={flashed}>
      <NoteHead>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-expanded={opened}
          title={opened ? "Fold the finding" : "Show what the agent says"}
          aria-label={opened ? "Fold the finding" : "Show what the agent says"}
          onClick={() => open(!opened)}
        >
          {opened ? <ChevronDownIcon /> : <ChevronRightIcon />}
        </Button>
        <SeverityBadge severity={finding.severity} />
        {isOutdated(standing) && (
          <Badge variant="outline" title="The change moved on since the pre-review: these lines are no longer in it">
            Outdated
          </Badge>
        )}
        <button
          type="button"
          className="min-w-24 flex-1 cursor-pointer truncate border-0 bg-transparent p-0 text-left text-sm font-medium text-foreground"
          title={plainTitle(finding)}
          onClick={() => open(!opened)}
        >
          {plainTitle(finding)}
        </button>
        <span className="min-w-0 truncate @max-[899px]/review:hidden">
          {["Pre-review", kindLabel(finding), ...(finding.seen ? [] : ["a guess"])].filter(Boolean).join(" · ")}
        </span>
        <Button variant="ghost" size="xs" title="Ask the agent about this finding" onClick={props.ask}>
          <MessageCircleQuestionIcon /> Ask
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          title="Dismiss: it goes from the code, and can be brought back on the Pre-review screen"
          aria-label="Dismiss the finding"
          onClick={props.dismiss}
        >
          <XIcon />
        </Button>
      </NoteHead>
      {opened && (
        <div className="flex min-w-0 flex-col gap-1.5 pb-0.5">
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
        </div>
      )}
    </NoteCard>
  );
}
