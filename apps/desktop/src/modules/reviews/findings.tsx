// What the pre-review pointed out: the marks it is known by, and its row under the lines of the diff.

import { CheckIcon, CircleHelpIcon, InfoIcon, OctagonAlertIcon, TriangleAlertIcon } from "lucide-react";
import { type RefObject, useEffect } from "react";

import type { Finding, Severity, Thread } from "../../api/protocol.gen";
import { linesLabel } from "../../state/codePlace";
import { skipMark, talkState } from "../../state/findingTalks";
import { kindLabel, plainTitle, severityLabel } from "../../state/prereview";
import { type Standing, isOutdated } from "../../state/questionPlaces";
import { commentMark, isDecided, isOut } from "../../state/reviewComments";
import { Markdown } from "../../ui/kit";
import { NoteCard, NoteHead } from "../changes/review";
import { CardMenu, CommentButton, SkipButton } from "./cardActions";
import { type CardComment, CommentBadge, CommentDraft } from "./CommentDraft";
import { Quote } from "./QuestionCard";
import { useReadOnly } from "./readOnly";
import { FindingTalk, FoldButton, StateBadge, StopTalk } from "./talk";
import { useCard } from "./useCard";
import { Badge } from "@/components/ui/badge";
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
  /** The pre-review no longer has it. */
  gone?: boolean;
  said: CardComment;
  skipped: boolean;
  goneTo: string | null;
  /** The card to take the keys when it is gone to. */
  focusing?: RefObject<string | null>;
  touched?: () => void;
  opened: boolean;
  /** It was answered while it is folded. */
  news: boolean;
  open: (opened: boolean) => void;
  ask: () => void;
  skip: (skipped: boolean) => void;
  memory: Map<string, unknown>;
}) {
  const { review, finding, questions, standing, gone = false, said, skipped, goneTo, focusing, touched, opened, news, open, ask, skip, memory } = props;
  const { place } = finding;
  const moved = place && standing.at !== "lines";
  const lines = place && linesLabel(place.lines);
  const title = plainTitle(finding);
  const readOnly = useReadOnly();
  const { comment } = said;
  const mark = skipMark(questions, skipped);
  const toAuthor = commentMark(comment, talkState(questions));
  const here = goneTo === finding.id || questions.some(({ id }) => id === goneTo);
  const { card, onKeyDown } = useCard({ id: finding.id, here, focusing, mark: isOut(comment) ? { skipped, blocked: toAuthor.blocked } : mark, skip, comment: said.press, commentMark: toAuthor, ask });
  const arrived = goneTo === finding.id;
  useEffect(() => {
    if (!arrived) return;
    // At the end of the diff there was no room to bring it higher before it was measured.
    const frame = requestAnimationFrame(() => card.current?.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, [arrived, card]);
  return (
    <NoteCard ref={card} id={finding.id} settled={!opened && (skipped || isDecided(comment))} flashed={here} onPointerDown={touched} onKeyDown={readOnly ? undefined : onKeyDown}>
      <NoteHead sticks={opened}>
        <FoldButton opened={opened} open={open} what="the finding" />
        <SeverityBadge severity={finding.severity} />
        {isOutdated(standing) && (
          <Badge variant="outline" title="The change moved on since the pre-review: these lines are no longer in it">
            Outdated
          </Badge>
        )}
        {gone && (
          <Badge variant="outline" title="The latest pre-review does not have it. It is kept for the comment on it">
            Earlier
          </Badge>
        )}
        {opened ? (
          <span className="min-w-0 flex-1 truncate">{origin(finding)}</span>
        ) : (
          <button
            type="button"
            className="min-w-0 flex-1 cursor-pointer truncate border-0 bg-transparent p-0 text-left text-sm font-medium text-foreground"
            title={title}
            onClick={() => open(true)}
          >
            {title}
          </button>
        )}
        <StateBadge state={talkState(questions)} news={news} short />
        {!opened && <CommentBadge comment={comment} />}
        {opened && <StopTalk questions={questions} />}
        <CommentButton mark={toAuthor} press={said.press} keyed named={opened} />
        {!isOut(comment) && <SkipButton mark={mark} skip={skip} keyed named={opened} />}
        <CardMenu questions={questions} ofFinding onDelete={() => open(true)} />
      </NoteHead>
      {opened && (
        <div className="flex min-w-0 flex-col gap-1.5 pt-1.5">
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
          <FindingTalk review={review} finding={finding} questions={questions} field comment={comment && isDecided(comment) && <CommentDraft review={review} comment={comment} to={said.to} />} goneTo={goneTo} memory={memory} />
        </div>
      )}
    </NoteCard>
  );
}

const origin = (finding: Finding): string =>
  ["Pre-review", kindLabel(finding), ...(finding.seen ? [] : ["a guess"])].filter(Boolean).join(" · ");
