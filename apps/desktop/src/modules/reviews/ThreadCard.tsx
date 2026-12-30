// A thread of a review: the same card in the list of threads and under the lines it is about.

import { ChevronDownIcon, ChevronRightIcon, LockIcon, MessageSquareTextIcon, PencilIcon } from "lucide-react";
import { Fragment, type ReactNode, type RefObject, memo, useEffect, useRef, useState } from "react";

import type { CodePlace, ReviewComment, Severity, Thread, ThreadCheck } from "../../api/protocol.gen";
import { talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { isSameCode, linesLabel, placeName } from "../../state/codePlace";
import { kindLabel } from "../../state/prereview";
import { type Standing, isNewer, isOutdated } from "../../state/questionPlaces";
import type { CommentMark, Destination } from "../../state/reviewComments";
import { talkState } from "../../state/reviewTalks";
import { type ReviewThread, type ThreadTab, closingOf, lastSaid, messagesHere, messagesThere } from "../../state/reviewThreads";
import { store } from "../../state/store";
import { showTab, useThreadTab } from "../../state/threadTabs";
import { Markdown } from "../../ui/kit";
import { baseName, sentence } from "../../util/format";
import { useNow } from "../../util/useNow";
import { NoteCard, NoteHead } from "../changes/review";
import { CheckButton, CheckLabel, CheckSaid, checkThread } from "./Checks";
import { CloseButton, CommentButton } from "./cardActions";
import { authorKey } from "./AuthorField";
import { CommentBadge } from "./CommentDraft";
import { ThreadTabs } from "./ThreadTabs";
import { CodeLines } from "./code";
import { SeenMark } from "./findings";
import { ago, shortCommit } from "./parts";
import { useReadOnly } from "./readOnly";
import { ThreadMark, severityWords } from "./severity";
import { StateBadge } from "./talk";
import { useCard } from "./useCard";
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
  /** Why nothing can be said to the author now. */
  blocked: string | undefined;
  /** Opens the field to the author. */
  comment: () => void;
  /** Takes back the wish to send a draft. */
  discard: (comment: string) => void;
  /** The user says how serious it is; null: that it is not. */
  rate: (severity: Severity | null) => void;
  /** Where a draft goes, or what is not a draft yet. */
  to: (comment: ReviewComment | undefined) => Destination;
  close: (closed: boolean) => void;
  /** In the list of threads, and not under its lines in the diff. */
  inList: boolean;
  /** To its lines in the diff. */
  show?: () => void;
  /** What was gone to a moment ago. */
  goneTo: string | null;
  /** The card to take the keys when it is gone to. */
  focusing?: RefObject<string | null>;
  touched?: () => void;
  /** What is unfolded in it, which outlives its row scrolling away. */
  memory: Map<string, unknown>;
};

const isAt = ({ goneTo, thread }: CardProps) => goneTo !== null && (goneTo === thread.id || thread.questions.some(({ id }) => id === goneTo));

/** There may be hundreds, and what is done with one leaves the others as they are. */
export const ThreadCard = memo(DrawnCard, (before, now) => {
  const same = (key: keyof CardProps) => before[key] === now[key];
  const isAsBefore = (["review", "thread", "standing", "service", "blocked", "opened", "memory"] as const).every(same);
  const isMarked = before.mark.label === now.mark.label && before.mark.chosen === now.mark.chosen && before.mark.blocked === now.mark.blocked;
  // Where a draft goes is said in an open card alone. The other functions do the same as before.
  return isAsBefore && isMarked && isAt(before) === isAt(now) && !before.show === !now.show && (!now.opened || (same("to") && same("goneTo")));
});

function DrawnCard(props: CardProps) {
  const { review, thread, standing, service, opened, open, mark, comment, rate, close, goneTo, focusing, touched } = props;
  const typed = useTalkDraft(authorKey(review.id, thread.id)).text.trim() !== "";
  const tab = useThreadTab(review.id, thread, opened, typed);
  const { id, questions, drafts, status, since, title, author, check } = thread;
  const readOnly = useReadOnly();
  const closing = closingOf(thread);
  const here = goneTo === id || questions.some((question) => question.id === goneTo);
  const ask = () => {
    open(true);
    showTab(review.id, id, "agent");
    if (status !== "closed") updateTalkDraft(talkKey(review.id, id), { focus: true });
  };
  const checkIt = () => void checkThread(review.id, thread);
  const { card, onKeyDown } = useCard({ id, here, focusing, closing, close, comment, commentMark: mark, ask, rate, check: thread.checking ? undefined : checkIt });
  useSeen(review, thread, opened, tab);
  const arrived = goneTo === id;
  useEffect(() => {
    if (!arrived) return;
    // At the end of the diff there was no room to bring it higher before it was measured.
    const frame = requestAnimationFrame(() => card.current?.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, [arrived, card]);
  const closed = status === "closed";
  // One called by its text has that in full below.
  const whole = opened && !thread.own;
  const name = author ? `${author}: ${title}` : title;
  const Chevron = opened ? ChevronDownIcon : ChevronRightIcon;
  return (
    <NoteCard ref={card} id={id} settled={!opened && closed && since.length === 0 && check?.verdict !== "relevant"} flashed={here} onPointerDown={touched} onKeyDown={readOnly ? undefined : onKeyDown}>
      <NoteHead sticks={opened}>
        <div className="flex min-w-0 flex-1 items-start gap-x-0.5 @max-[639px]/review:flex-wrap @max-[639px]/review:items-center">
          <Button variant="ghost" size="icon-xs" className="mt-2 flex-none narrow:mr-4.5 narrow:-ml-1.5 @max-[639px]/review:mt-0" aria-expanded={opened} title={opened ? "Fold the thread" : "Show the thread"} aria-label={opened ? "Fold the thread" : "Show the thread"} onClick={() => open(!opened)}>
            <Chevron />
          </Button>
          <span className="mt-1.5 flex flex-none @max-[639px]/review:mt-0">
            <ThreadMark thread={thread} rate={rate} />
          </span>
          <div className="flex min-w-0 flex-1 flex-col pl-1">
            <button
              type="button"
              className={cn(
                "min-w-0 cursor-pointer border-0 bg-transparent p-0 text-left text-sm/5 font-medium text-foreground",
                whole ? "wrap-anywhere" : "truncate @max-[639px]/review:line-clamp-3 @max-[639px]/review:wrap-anywhere @max-[639px]/review:whitespace-normal",
              )}
              title={whole ? undefined : name}
              onClick={() => open(!opened)}
            >
              {name}
            </button>
            <div className="flex min-w-0 gap-x-3 leading-5 @max-[639px]/review:flex-wrap">
              <span className="flex min-w-0 items-center gap-x-3">
                <WhereLabel thread={thread} service={service} />
                <LastSaid thread={thread} />
                <PlaceName {...props} />
              </span>
              <Marks thread={thread} standing={standing} />
            </div>
          </div>
          <div className="flex h-10 flex-none items-center justify-end gap-x-2 pl-2 @max-[639px]/review:h-auto @max-[639px]/review:min-h-9 @max-[639px]/review:basis-full @max-[639px]/review:pl-18">
            <span className="flex min-w-0 items-center gap-x-2 empty:hidden @max-[639px]/review:flex-1 @max-[639px]/review:flex-row-reverse @max-[639px]/review:flex-wrap @max-[639px]/review:justify-end @max-[639px]/review:gap-y-1">
              <StateBadge state={talkState(questions)} short />
              {(!opened || tab === "agent") && drafts.map((draft) => <CommentBadge key={draft.id} comment={draft} />)}
              <CheckLabel thread={thread} />
            </span>
            {!readOnly && (
              <span className="flex flex-none items-center gap-x-0.5 @max-[639px]/review:ml-auto">
                <Slot>
                  <CheckButton review={review.id} thread={thread} press={checkIt} named={opened} />
                </Slot>
                <Slot>{!closed && <CommentButton mark={mark} press={comment} named={opened} />}</Slot>
                <Slot>
                  <CloseButton closing={closing} close={close} service={service} named={opened} />
                </Slot>
              </span>
            )}
          </div>
        </div>
      </NoteHead>
      {opened && <Opened {...props} tab={tab} />}
    </NoteCard>
  );
}

/** The place of one button, which stays where it is when there is none for this thread. */
function Slot({ children }: { children: ReactNode }) {
  return <span className="flex w-6 flex-none justify-center pointer-coarse:w-13 narrow:w-13">{children}</span>;
}

/** Tells the daemon that the user looks at the thread, and at which part of it, once there is something to tell. */
function useSeen(review: Thread, { about, unmarked }: ReviewThread, opened: boolean, tab: ThreadTab) {
  const [visible, setVisible] = useState(() => document.visibilityState === "visible");
  useEffect(() => {
    const look = () => setVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", look);
    return () => document.removeEventListener("visibilitychange", look);
  }, []);
  const looks = opened && visible && unmarked[tab];
  const what = JSON.stringify(about);
  useEffect(() => {
    if (looks) void store().seeReviewThread(review.id, JSON.parse(what), tab);
  }, [looks, what, review.id, tab]);
}

/** Who can read it. */
function WhereLabel({ thread, service }: { thread: ReviewThread; service: string }) {
  const { where, questions } = thread;
  const count = where === "host" ? messagesThere(thread) : where === "here" ? messagesHere(questions) : 0;
  const Icon = where === "host" ? MessageSquareTextIcon : where === "draft" ? PencilIcon : LockIcon;
  const words = where === "host" ? service : where === "draft" ? "Draft" : "Only here";
  const said = { host: `Everyone sees it in ${service}`, draft: "Not sent yet: only you see it", here: "Only you and the agent see it" }[where];
  return (
    <span className={cn("flex flex-none items-center gap-1.5 whitespace-nowrap", where === "host" && "text-foreground", where === "draft" && "text-primary")} title={said}>
      <Icon aria-hidden className="size-3.5 flex-none" />
      <span className="tabular-nums">
        {words}
        {count > 0 && ` · ${count}`}
      </span>
    </span>
  );
}

function LastSaid({ thread }: { thread: ReviewThread }) {
  const last = lastSaid(thread);
  const now = useNow(last && 60_000);
  if (!last) return null;
  return (
    <span className="flex-none whitespace-nowrap" title={`${last.name ?? "You"} spoke last, ${new Date(last.at).toLocaleString()}`}>
      {last.name ?? "you"}, {ago(last.at, now)}
    </span>
  );
}

/** What became of its lines and of the thread, in words. */
function Marks({ thread, standing }: Pick<CardProps, "thread" | "standing">) {
  const readOnly = useReadOnly();
  const { since, gone, run } = thread;
  const marks = [
    gone && { text: "Earlier", title: "The latest pre-review does not have it. It is kept for what you or others said of it" },
    isOutdated(standing) && !since.includes("changed") && { text: "Outdated", title: "The change moved on: these lines are no longer in it" },
    isNewer(standing) && { text: "On newer commits", title: "Said of a commit newer than the one shown: update the review to see it at its lines" },
    since.includes("changed") && { text: "Code changed since", title: "Its lines changed after it was closed", tone: "text-warning" },
    since.includes("replied") && { text: "New reply", title: "Somebody answered after it was closed", tone: "text-warning" },
    run?.step.kind === "failed" && !readOnly && { text: "check failed", title: `The check came to nothing: ${sentence(run.step.message)}`, tone: "text-destructive" },
  ].filter((mark) => mark !== false);
  if (marks.length === 0) return null;
  return (
    <span className="flex flex-none flex-wrap items-center gap-x-3 @max-[639px]/review:flex-initial">
      {marks.map(({ text, title, tone }) => (
        <span key={text} className={cn("whitespace-nowrap", tone)} title={title}>
          {text}
        </span>
      ))}
    </span>
  );
}

/** `file.ts:31`, by the numbers the lines have now. The first to give way where there is no room. */
function PlaceName({ thread: { place, discussion }, standing, show, inList }: Pick<CardProps, "thread" | "standing" | "show" | "inList">) {
  const at = place ?? discussion?.discussion.place;
  if (!at) return null;
  const last = discussion?.discussion.place?.lines?.[1];
  const lines = standing.at === "lines" ? linesLabel(standing.lines) : place ? linesLabel(place.lines) : String(last?.new ?? last?.old ?? "");
  const name = `${baseName(at.path)}${lines && `:${lines}`}`;
  const full = `${at.path}${lines && `:${lines}`}`;
  const style = "min-w-0 truncate font-mono text-code font-normal text-muted-foreground";
  return show && inList ? (
    <Button variant="link" className="h-auto min-w-0 shrink p-0 leading-5" title={`Show it in the code: ${full}`} onClick={show}>
      <span className={style}>{name}</span>
    </Button>
  ) : (
    <span className={style} title={full}>
      {name}
    </span>
  );
}

function Opened(props: CardProps & { tab: ThreadTab }) {
  const { review, thread, standing, inList, show, service, blocked, to, discard, goneTo, memory, tab } = props;
  const { finding, place, asked, check } = thread;
  const quote = useRef<HTMLDivElement>(null);
  // Under its lines in the diff they are in sight already.
  const now = place && (standing.at === "lines" ? { ...place, lines: standing.lines } : place);
  const quoted = now && now.lines.length > 0 && (inList || standing.at !== "lines") ? now : null;
  const checked = check?.place?.lines.length ? check.place : null;
  const same = checked !== null && now !== null && isSameCode(now, checked);
  const other = checked !== null && !same ? checked : null;
  const [was, is] = captions(standing, now, other, check);
  const toQuote = () => quote.current?.scrollIntoView({ block: "center" });
  return (
    <div className="flex min-w-0 flex-col gap-2 pt-1 pb-1 pl-15 pointer-coarse:pt-2 @min-[640px]/review:narrow:pl-18 @max-[639px]/review:pl-1.5">
      {finding?.text && <Markdown text={finding.text} />}
      <Facts thread={thread} />
      {asked && !finding && <p className="text-compact text-muted-foreground">The pre-review no longer has this finding.</p>}
      {quoted && (
        <div ref={quote} className="min-w-0 scroll-mt-20">
          <CodeLines place={quoted} caption={other ? was : undefined} />
        </div>
      )}
      <CheckSaid review={review} thread={thread} same={same} go={show ?? (quoted ? toQuote : undefined)} />
      {other && <CodeLines place={other} caption={is} />}
      <ThreadTabs review={review} thread={thread} service={service} tab={tab} blocked={blocked} to={to} discard={discard} goneTo={goneTo} memory={memory} />
    </div>
  );
}

/** What each of two pieces of code is: the one the thread is about, and the one the agent went by when it checked. */
function captions(standing: Standing, about: CodePlace | null, other: CodePlace | null, check: ThreadCheck | undefined): [string, string] {
  if (!other || !check) return ["", ""];
  const at = `${placeName(other)} at ${shortCommit(check.head)}`;
  const isElsewhere = standing.at === "lines" || about === null || (other.path !== about.path && other.old_path !== about.path);
  return isElsewhere ? ["What the thread is about", `What the agent went by: ${at}`] : [`Before: ${placeName(about)}`, `Now: ${at}`];
}

/** How serious it is and what the agent said of the finding besides. */
function Facts({ thread }: { thread: ReviewThread }) {
  const { finding } = thread;
  const facts: ReactNode[] = [
    ...severityWords(thread),
    finding?.kind && kindLabel(finding),
    finding && <SeenMark finding={finding} />,
    finding?.outside && "not changed here",
    finding && !finding.place && finding.said && (
      <span title="qcc found no such lines, so the finding is not shown in the code">
        <code>{finding.said}</code>, no such lines
      </span>
    ),
  ].filter(Boolean);
  if (facts.length === 0) return null;
  return (
    <p className="-mt-1 text-meta wrap-anywhere text-muted-foreground first:mt-0">
      {facts.map((fact, index) => (
        <Fragment key={index}>
          {index > 0 && " · "}
          {fact}
        </Fragment>
      ))}
    </p>
  );
}
