// A question and its answer, where the lines it is about are. One about a finding stands in the
// card of that finding (`findings.tsx`), and here once the pre-review no longer has it.

import type { AskedFinding, CodePlace, Thread } from "../../api/protocol.gen";
import { talkKey } from "../../state/askDrafts";
import { linesLabel } from "../../state/codePlace";
import { talkState } from "../../state/findingTalks";
import { plainTitle } from "../../state/prereview";
import { type Standing, isOutdated } from "../../state/questionPlaces";
import { threadTitle } from "../../state/selectors";
import { NoteCard, NoteHead } from "../changes/review";
import { useReadOnly } from "./readOnly";
import { Conversation, FoldButton, StateBadge, TalkActions, TalkField } from "./talk";
import { Badge } from "@/components/ui/badge";

export function QuestionCard(props: {
  review: Thread;
  /** Several when they were asked apart about the same finding. */
  questions: readonly Thread[];
  /** The finding they were about, which is no more. */
  gone?: AskedFinding;
  standing: Standing;
  goneTo: string | null;
  /** One the user is done with is folded until it is opened. */
  opened: boolean;
  open: (opened: boolean) => void;
  /** What is unfolded in it, which outlives its row scrolling away. */
  memory: Map<string, unknown>;
}) {
  const { review, questions, gone, standing, goneTo, opened, open, memory } = props;
  const readOnly = useReadOnly();
  const first = questions[0]!;
  const latest = questions.at(-1)!;
  const state = talkState(questions)!;
  const done = state === "done";
  const folded = done && !opened;
  const place = first.question?.place;
  // Under its file, or its lines, the numbers are enough.
  const lines = place && linesLabel(standing.at === "lines" ? standing.lines : place.lines);
  const where = place && standing.at === "lead" ? `${place.path}:${lines}` : lines;
  const asked = first.question?.head;
  const shown = review.review?.head;
  const here = questions.some(({ id }) => id === goneTo);
  return (
    <NoteCard id={first.id} settled={folded} flashed={here}>
      <NoteHead>
        {done && <FoldButton opened={opened} open={open} what="the answer" />}
        <StateBadge state={state} />
        {isOutdated(standing) && (
          <Badge variant="outline" title="The change moved on since this was asked: these lines are no longer in it">
            Outdated
          </Badge>
        )}
        {where && (
          <span className="min-w-0 truncate font-mono" title={where}>
            {where}
          </span>
        )}
        {place?.selected && <code className="min-w-0 truncate">{place.selected}</code>}
        {!gone && asked && shown && asked !== shown && (
          <span className="flex-none" title="The answer is about this commit; the change has newer ones since">
            at <code>{asked.slice(0, 8)}</code>
          </span>
        )}
        {folded && <span className="min-w-0 truncate text-foreground">{gone ? plainTitle(gone) : threadTitle(first)}</span>}
        <span className="flex-1" />
        <TalkActions questions={questions} onDone={() => open(false)} />
      </NoteHead>
      {!folded && (
        <>
          {gone && (
            <p className="text-compact text-muted-foreground wrap-anywhere">
              About a finding the pre-review no longer has: <span className="text-foreground">{plainTitle(gone)}</span>
            </p>
          )}
          {place && standing.at !== "lines" && <Quote place={place} />}
          <Conversation review={review} questions={questions} goneTo={here && questions.length > 1 ? goneTo : null} memory={memory} />
          {!readOnly && <TalkField review={review} fieldKey={talkKey(review.id, gone?.id ?? first.id)} latest={latest} />}
        </>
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
