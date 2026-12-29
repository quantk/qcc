// A question and its answer, where the lines it is about are. One about a finding stands in the
// card of that finding (`findings.tsx`), and here once the pre-review no longer has it.

import type { RefObject } from "react";

import type { AskedFinding, CodePlace, Thread } from "../../api/protocol.gen";
import { talkKey, updateTalkDraft } from "../../state/askDrafts";
import { linesLabel, placeName } from "../../state/codePlace";
import { skipMark, talkState } from "../../state/findingTalks";
import { plainTitle } from "../../state/prereview";
import { type Standing, isOutdated } from "../../state/questionPlaces";
import { commentMark, isDecided, isOut } from "../../state/reviewComments";
import { threadTitle } from "../../state/selectors";
import { NoteCard, NoteHead } from "../changes/review";
import { CardMenu, CommentButton, SkipButton } from "./cardActions";
import { type CardComment, CommentBadge, CommentDraft } from "./CommentDraft";
import { useReadOnly } from "./readOnly";
import { Conversation, FoldButton, StateBadge, StopTalk, TalkField } from "./talk";
import { useCard } from "./useCard";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";

export function QuestionCard(props: {
  review: Thread;
  /** Several when they were asked apart about the same finding. */
  questions: readonly Thread[];
  /** The finding they were about, which is no more. */
  gone?: AskedFinding;
  standing: Standing;
  said: CardComment;
  goneTo: string | null;
  /** The card to take the keys when it is gone to. */
  focusing?: RefObject<string | null>;
  opened: boolean;
  /** It was answered while it is folded. */
  news?: boolean;
  open: (opened: boolean) => void;
  skip: (skipped: boolean) => void;
  /** What is unfolded in it, which outlives its row scrolling away. */
  memory: Map<string, unknown>;
}) {
  const { review, questions, gone, standing, said, goneTo, focusing, opened, news, open, skip, memory } = props;
  const readOnly = useReadOnly();
  const first = questions[0]!;
  const latest = questions.at(-1)!;
  const { comment } = said;
  const toAuthor = commentMark(comment, talkState(questions));
  const mark = skipMark(questions);
  const place = first.question?.place;
  // Under its file the numbers are enough.
  const lines = place && linesLabel(standing.at === "lines" ? standing.lines : place.lines);
  const where = place && (standing.at === "lead" ? `${place.path}:${lines}` : `${place.lines.length > 1 ? "Lines" : "Line"} ${lines}`);
  const asked = first.question?.head;
  const shown = review.review?.head;
  const here = questions.some(({ id }) => id === goneTo);
  const title = gone ? plainTitle(gone) : threadTitle(first);
  const fieldKey = talkKey(review.id, gone?.id ?? first.id);
  const ask = () => {
    open(true);
    updateTalkDraft(fieldKey, { focus: true });
  };
  const { card, onKeyDown } = useCard({ id: first.id, here, focusing, mark: isOut(comment) ? { ...mark, blocked: toAuthor.blocked } : mark, skip, comment: said.press, commentMark: toAuthor, ask });
  return (
    <NoteCard ref={card} id={first.id} settled={!opened && (mark.skipped || isDecided(comment))} flashed={here} onKeyDown={readOnly ? undefined : onKeyDown}>
      <NoteHead sticks={opened}>
        <FoldButton opened={opened} open={open} what="the answer" />
        {isOutdated(standing) && (
          <Badge variant="outline" title="The change moved on since this was asked: these lines are no longer in it">
            Outdated
          </Badge>
        )}
        {!place && !gone && opened && <span className="min-w-0 truncate">{placeName(null)}</span>}
        {where && (
          <span className={cn("min-w-0 truncate", standing.at === "lead" && "font-mono")} title={where}>
            {where}
          </span>
        )}
        {place?.selected && <code className="min-w-0 truncate">{place.selected}</code>}
        {!gone && asked && shown && asked !== shown && (
          <span className="flex-none" title="The answer is about this commit; the change has newer ones since">
            at <code>{asked.slice(0, 8)}</code>
          </span>
        )}
        {opened ? (
          <span className="flex-1" />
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
        <CardMenu questions={questions} />
      </NoteHead>
      {opened && (
        <div className="flex min-w-0 flex-col gap-1 pt-1.5">
          {gone && (
            <p className="text-compact text-muted-foreground wrap-anywhere">
              About a finding the pre-review no longer has: <span className="text-foreground">{plainTitle(gone)}</span>
            </p>
          )}
          {place && standing.at !== "lines" && <Quote place={place} />}
          <Conversation review={review} questions={questions} goneTo={here && questions.length > 1 ? goneTo : null} memory={memory} />
          {comment && <CommentDraft review={review} comment={comment} to={said.to} />}
          {!readOnly && <TalkField review={review} fieldKey={fieldKey} latest={latest} />}
        </div>
      )}
    </NoteCard>
  );
}

/** The code as it was, where it can no longer be seen above what is said of it. */
export function Quote({ place }: { place: CodePlace }) {
  return (
    <pre className="max-h-40 overflow-auto rounded-sm bg-muted px-2 py-1 text-code whitespace-pre">
      {place.lines.map((line) => `${line.new == null ? "−" : line.old == null ? "+" : " "} ${line.text}`).join("\n")}
    </pre>
  );
}
