// A thread of a review: the same card in the list of threads and under the lines it is about.

import { ChevronDownIcon, ChevronRightIcon, LockIcon, MessageSquareTextIcon, PencilIcon } from "lucide-react";
import { type RefObject, useEffect, useState } from "react";

import type { CodePlace, ReviewComment, Thread } from "../../api/protocol.gen";
import { talkKey, updateTalkDraft } from "../../state/askDrafts";
import { linesLabel } from "../../state/codePlace";
import { kindLabel } from "../../state/prereview";
import { type Standing, isNewer, isOutdated } from "../../state/questionPlaces";
import { type CommentMark, type Destination, isOwn } from "../../state/reviewComments";
import { talkState } from "../../state/reviewTalks";
import { type ReviewThread, answersTo, closingOf, messagesHere, messagesThere } from "../../state/reviewThreads";
import { store } from "../../state/store";
import { Markdown, StatusDot } from "../../ui/kit";
import { baseName, relativeTime } from "../../util/format";
import { useNow } from "../../util/useNow";
import { NoteCard, NoteHead } from "../changes/review";
import { CheckButton, CheckLabel, CheckSaid, CheckedAt, checkThread } from "./Checks";
import { CloseButton, CommentButton, DraftMenu, TalkMenu } from "./cardActions";
import { CommentBadge, CommentDraft, OutsideLink } from "./CommentDraft";
import { SeenMark, SeverityBadge } from "./findings";
import { Layer, Said } from "./layers";
import { useReadOnly } from "./readOnly";
import { Conversation, StateBadge, StopTalk, TalkField } from "./talk";
import { useCard } from "./useCard";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export type CardProps = {
  review: Thread;
  thread: ReviewThread;
  standing: Standing;
  /** The code host, as the user knows it. */
  service: string;
  opened: boolean;
  open: (opened: boolean) => void;
  mark: CommentMark;
  /** Begins a draft, or puts it aside. */
  comment: () => void;
  /** Where a draft goes. */
  to: (comment: ReviewComment) => Destination;
  close: (closed: boolean) => void;
  /** To its lines in the diff. */
  show?: () => void;
  /** What was gone to a moment ago. */
  goneTo: string | null;
  /** The card to take the keys when it is gone to. */
  focusing?: RefObject<string | null>;
  touched?: () => void;
  /** Among the other threads rather than under its lines: it names its place, and its folded rows line up. */
  listed?: boolean;
  /** Some of the listed have a label, so the others leave the room for it. */
  labelled?: boolean;
  /** What is unfolded in it, which outlives its row scrolling away. */
  memory: Map<string, unknown>;
};

export function ThreadCard(props: CardProps) {
  const { review, thread, standing, service, opened, open, mark, comment, close, show, goneTo, focusing, touched, listed = false, labelled = false } = props;
  const { id, finding, questions, drafts, status, since, news, title, author, check } = thread;
  const readOnly = useReadOnly();
  const closing = closingOf(thread);
  const here = goneTo === id || questions.some((question) => question.id === goneTo);
  const ask = () => {
    open(true);
    updateTalkDraft(talkKey(review.id, id), { focus: true });
  };
  const checkIt = () => void checkThread(review.id, thread);
  const { card, onKeyDown } = useCard({ id, here, focusing, closing, close, comment, commentMark: mark, ask, check: thread.checking ? undefined : checkIt });
  useSeen(review, thread, opened);
  const arrived = goneTo === id;
  useEffect(() => {
    if (!arrived) return;
    // At the end of the diff there was no room to bring it higher before it was measured.
    const frame = requestAnimationFrame(() => card.current?.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, [arrived, card]);
  const closed = status === "closed";
  const ownDraft = drafts.find(isOwn);
  // One called by its text has that in full below.
  const whole = opened && !thread.own;
  const name = author ? `${author}: ${title}` : title;
  const Chevron = opened ? ChevronDownIcon : ChevronRightIcon;
  const closeButton = (opened || !listed || closed) && <CloseButton key="close" closing={closing} close={close} service={service} named={opened} />;
  const commentButton = (opened || !listed) && !closed && <CommentButton key="comment" mark={mark} press={comment} named={opened} />;
  const checkButton = <CheckButton key="check" review={review.id} thread={thread} press={checkIt} named={opened} />;
  return (
    <NoteCard ref={card} id={id} settled={!opened && closed && since.length === 0 && check?.verdict !== "relevant"} flashed={here} onPointerDown={touched} onKeyDown={readOnly ? undefined : onKeyDown}>
      <NoteHead sticks={opened}>
        <div className={cn("flex min-w-0 flex-1 items-center gap-2 @max-[759px]/review:flex-wrap", listed && "min-h-8", opened && "flex-wrap")}>
          <Button variant="ghost" size="icon-xs" className="flex-none" aria-expanded={opened} title={opened ? "Fold the thread" : "Show the thread"} aria-label={opened ? "Fold the thread" : "Show the thread"} onClick={() => open(!opened)}>
            <Chevron />
          </Button>
          <WhereLabel thread={thread} service={service} className={listed && !opened ? "@min-[760px]/review:w-32" : undefined} />
          {finding && <SeverityBadge severity={finding.severity} />}
          <span className={cn("flex min-w-0 flex-1 items-center gap-2 text-sm text-foreground @max-[759px]/review:order-last @max-[759px]/review:basis-full", opened && "basis-80")}>
            {news && <StatusDot tone="waiting" title="New since you looked" />}
            <button
              type="button"
              className={cn("min-w-0 flex-1 cursor-pointer border-0 bg-transparent p-0 text-left font-medium", whole ? "wrap-anywhere" : "truncate")}
              title={whole ? undefined : name}
              onClick={() => open(!opened)}
            >
              {name}
            </button>
          </span>
          <span className={cn("flex min-w-0 flex-none items-center gap-2 @max-[759px]/review:ml-auto", opened && "ml-auto max-w-full flex-wrap justify-end")}>
            <StateBadge state={talkState(questions)} short />
            {!opened && drafts.map((draft) => <CommentBadge key={draft.id} comment={draft} />)}
            <PlaceMarks {...props} />
            {listed && <PlaceName thread={thread} standing={standing} show={show} />}
            <span className={cn("flex flex-none items-center justify-end gap-2 empty:hidden", labelled && listed && !opened && !closed && "@min-[760px]/review:min-w-24 @min-[760px]/review:empty:flex")}>
              <CheckLabel thread={thread} />
            </span>
            {since.map((what) => (
              <Badge key={what} variant="outline" className="text-warning">
                {what === "changed" ? "Code changed since" : "New reply"}
              </Badge>
            ))}
            {closed && <span className="flex-none">{thread.discussion?.discussion.resolution?.resolved ? "Resolved" : "Skipped"}</span>}
            {!closed && checkButton}
            {closing?.how === "resolve" ? [closeButton, commentButton] : [commentButton, closeButton]}
            {closed && checkButton}
            {opened && ownDraft && <DraftMenu review={review.id} comment={ownDraft} />}
          </span>
        </div>
      </NoteHead>
      {opened && <Opened {...props} />}
    </NoteCard>
  );
}

/** Tells the daemon that the user looks at the thread, once there is something to tell. */
function useSeen(review: Thread, { about, unmarked }: ReviewThread, opened: boolean) {
  const [visible, setVisible] = useState(() => document.visibilityState === "visible");
  useEffect(() => {
    const look = () => setVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", look);
    return () => document.removeEventListener("visibilitychange", look);
  }, []);
  const looks = opened && visible && unmarked;
  const what = JSON.stringify(about);
  useEffect(() => {
    if (looks) void store().seeReviewThread(review.id, JSON.parse(what));
  }, [looks, what, review.id]);
}

function WhereLabel({ thread, service, className }: { thread: ReviewThread; service: string; className?: string }) {
  const { where, questions } = thread;
  const count = where === "host" ? messagesThere(thread) : where === "here" ? messagesHere(questions) : 0;
  const Icon = where === "host" ? MessageSquareTextIcon : where === "draft" ? PencilIcon : LockIcon;
  const words = where === "host" ? service : where === "draft" ? "Draft" : "Only here";
  const said = { host: `Everyone sees it in ${service}`, draft: "Not sent yet: only you see it", here: "Only you and the agent see it" }[where];
  return (
    <span
      className={cn("flex flex-none items-center gap-1.5 text-compact whitespace-nowrap", where === "host" && "text-foreground", where === "draft" && "text-primary", className)}
      title={said}
    >
      <Icon aria-hidden className="size-3.5 flex-none" />
      <span className="tabular-nums">
        {words}
        {count > 0 && ` · ${count}`}
      </span>
    </span>
  );
}

function PlaceMarks({ thread, standing }: CardProps) {
  return (
    <>
      {isOutdated(standing) && !thread.since.includes("changed") && (
        <Badge variant="outline" title="The change moved on: these lines are no longer in it">
          Outdated
        </Badge>
      )}
      {isNewer(standing) && (
        <Badge variant="outline" title="Said of a commit newer than the one shown: update the review to see it at its lines">
          On newer commits
        </Badge>
      )}
      {thread.gone && (
        <Badge variant="outline" title="The latest pre-review does not have it. It is kept for what was said about it">
          Earlier
        </Badge>
      )}
    </>
  );
}

/** `file.ts:31`, by the numbers the lines have now. */
function PlaceName({ thread: { place, discussion }, standing, show }: Pick<CardProps, "thread" | "standing" | "show">) {
  const at = place ?? discussion?.discussion.place;
  if (!at) return null;
  const last = discussion?.discussion.place?.lines?.[1];
  const lines = standing.at === "lines" ? linesLabel(standing.lines) : place ? linesLabel(place.lines) : String(last?.new ?? last?.old ?? "");
  const name = `${baseName(at.path)}${lines && `:${lines}`}`;
  const full = `${at.path}${lines && `:${lines}`}`;
  const style = "min-w-0 max-w-60 flex-none truncate font-mono text-code font-normal text-muted-foreground";
  return show ? (
    <Button variant="link" className="h-auto min-w-0 flex-none p-0" title={`Show it in the code: ${full}`} onClick={show}>
      <span className={style}>{name}</span>
    </Button>
  ) : (
    <span className={style} title={full}>
      {name}
    </span>
  );
}

function Opened(props: CardProps) {
  const { review, thread, standing, goneTo, memory } = props;
  const { finding, questions, place, where, drafts, discussion, asked, own, gone, check, run, stale } = thread;
  const readOnly = useReadOnly();
  const mayAsk = !readOnly && (questions.length > 0 || !gone || discussion !== undefined);
  const about = discussion ? { discussion: discussion.discussion.id } : own ? { comment: own.id } : { finding: finding?.id };
  return (
    <div className="flex min-w-0 flex-col gap-2 pt-1.5 pb-0.5">
      {finding && (
        <div className="flex min-w-0 flex-col gap-1">
          {finding.text && <Markdown text={finding.text} />}
          <span className="flex min-w-0 flex-wrap items-center gap-x-3 text-meta text-muted-foreground">
            {finding.kind && <span>{kindLabel(finding)}</span>}
            <SeenMark finding={finding} />
            {finding.outside && <span>not changed here</span>}
            {!finding.place && finding.said && (
              <span className="min-w-0 wrap-anywhere" title="qcc found no such lines, so the finding is not shown in the code">
                <code>{finding.said}</code>, no such lines
              </span>
            )}
          </span>
        </div>
      )}
      {asked && !finding && <p className="text-compact text-muted-foreground">The pre-review no longer has this finding.</p>}
      {place && place.lines.length > 0 && standing.at !== "lines" && <Quote place={place} />}
      {where === "host" ? <Everyone {...props} /> : drafts.map((draft) => <CommentDraft key={draft.id} review={review} comment={draft} to={props.to(draft)} />)}
      {(questions.length > 0 || mayAsk || check || run) && (
        <Layer
          icon={<LockIcon aria-hidden />}
          title="Only here: you and the agent"
          actions={
            <>
              {check && <CheckedAt check={check} stale={stale} />}
              <StopTalk questions={questions} />
              <TalkMenu questions={questions} />
            </>
          }
        >
          <Conversation review={review} questions={questions} goneTo={goneTo} memory={memory} />
          <CheckSaid review={review} thread={thread} />
          {mayAsk && <TalkField review={review} fieldKey={talkKey(review.id, thread.id)} about={about} place={place} latest={questions.at(-1)} />}
        </Layer>
      )}
    </div>
  );
}

/** What is on the code host, and what is about to be. */
function Everyone({ review, thread, service, to }: CardProps) {
  const now = useNow(30_000);
  const { discussion, sent, drafts } = thread;
  const notes = discussion?.discussion.notes ?? [];
  const posted = sent[0]?.state.kind === "sent" ? sent[0].state.posted.url : undefined;
  const url = notes[0]?.url || posted || review.review?.url;
  const time = (at: number) => <time title={new Date(at).toLocaleString()}>{relativeTime(at, now)}</time>;
  return (
    <Layer everybody icon={<MessageSquareTextIcon aria-hidden />} title={`${service}: everyone sees it`} actions={url && <OutsideLink url={url} label="Open" />}>
      {notes.map((note) => (
        <Said key={note.id} name={note.mine ? "You" : note.author} aside={time(note.at)}>
          <Markdown text={note.text} />
        </Said>
      ))}
      {sent.map(({ id, text, state }) => (
        <Said key={id} name="You" aside={state.kind === "sent" && time(state.at)}>
          <Markdown text={text ?? ""} />
        </Said>
      ))}
      {drafts.map((draft) => (
        <CommentDraft key={draft.id} review={review} comment={draft} to={to(draft)} answers={answersTo(thread)} />
      ))}
    </Layer>
  );
}

/** The code as it was, where it can no longer be seen above what is said of it. */
function Quote({ place }: { place: CodePlace }) {
  return (
    <pre className="max-h-40 overflow-auto rounded-sm bg-muted px-2 py-1 text-code whitespace-pre">
      {place.lines.map((line) => `${line.new == null ? "−" : line.old == null ? "+" : " "} ${line.text}`).join("\n")}
    </pre>
  );
}
