// The field to the author of the change, under what is said on the code host. What is typed in it
// is a draft of the review, shown and changed right there. The agent writes only when it is asked to.

import { EyeIcon, PencilLineIcon, SendIcon, SparklesIcon, Trash2Icon, Undo2Icon, XIcon } from "lucide-react";
import { type SyntheticEvent, useEffect, useMemo, useState } from "react";

import type { ReviewComment, Thread, ThreadId } from "../../api/protocol.gen";
import { talkDraft, talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { type Destination, aboutOf, writeBlocked, writingState } from "../../state/reviewComments";
import { type QuestionState, exchangesOf, workLine } from "../../state/reviewQuestions";
import { talkState } from "../../state/reviewTalks";
import type { ReviewThread } from "../../state/reviewThreads";
import { failureText } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { emptyTimeline } from "../../state/timeline";
import { InteractionPrompt, Markdown, Spinner } from "../../ui/kit";
import { ResumeBar } from "../resume/ResumeViews";
import { useAskMode } from "./AskField";
import { NotSent, Trouble, type Typed, leaves, saveText, useFocus, useWriter } from "./CommentDraft";
import { Whereto, useLink } from "./link";
import { sendDraft, useSendState } from "./sendDraft";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/** Sent to the agent as they read. */
const CHANGES = ["Shorter", "Softer", "As a question"] as const;
/** Longer than this it is worth to see how the Markdown comes out. */
const LONG = 280;

/** Where what is typed to the author in a thread is kept until it is saved. */
export const authorKey = (review: ThreadId, thread: string): string => `${talkKey(review, thread)}/author`;

/** The field would be left by the press, which saves the text and may take the button away. */
export const STAY = {
  onPointerDown: (event: SyntheticEvent) => event.preventDefault(),
  onMouseDown: (event: SyntheticEvent) => event.preventDefault(),
};

/** Has the agent write the comment, or better what is typed, from the corner of the field. */
export function Sparkles(props: { typed: boolean; busy?: boolean; blocked?: string | null; press: () => void }) {
  const { typed, busy = false, blocked, press } = props;
  if (busy) {
    return (
      <span className="absolute top-1 right-1 flex size-6 items-center justify-center">
        <Spinner className="size-3 text-primary" />
      </span>
    );
  }
  const does = typed ? "Improve what you wrote" : "Let the agent write it";
  return (
    <span className="absolute top-1 right-1 flex">
      <Tooltip>
        <TooltipTrigger
          delay={300}
          render={
            <Button
              variant="ghost"
              size="icon-xs"
              className="touch-hit text-primary hover:bg-primary/15 hover:text-primary aria-disabled:opacity-50"
              // One that is only disabled would not say why.
              disabled={Boolean(blocked)}
              focusableWhenDisabled
              aria-label={does}
              aria-description={blocked ?? undefined}
              {...STAY}
              onClick={press}
            />
          }
        >
          <SparklesIcon />
        </TooltipTrigger>
        <TooltipContent>{blocked ?? does}</TooltipContent>
      </Tooltip>
    </span>
  );
}

export type AuthorFieldProps = {
  review: Thread;
  thread: ReviewThread;
  /** The draft in it. Without one the first words typed begin it. */
  comment: ReviewComment | undefined;
  /** One the user discarded, which can come back. */
  aside?: ReviewComment;
  to: Destination;
  service: string;
  /** Whom an answer is to. */
  answers?: string;
  /** Where what is typed is kept. */
  fieldKey: string;
  discard: (comment: string) => void;
};

export function AuthorField(props: AuthorFieldProps) {
  const { review, thread, comment, aside, to, service, answers, fieldKey, discard } = props;
  const { text: typed, entered = false, sending: saving = false, error } = useTalkDraft(fieldKey);
  const field = useFocus(fieldKey);
  const writer = useWriter(comment);
  const mode = useAskMode(review);
  const { sending, refused } = useSendState(review.id, comment?.id);
  const [starting, setStarting] = useState(false);
  const [previewed, setPreviewed] = useState(false);

  const saved = comment?.text ?? "";
  const text = entered ? typed : saved;
  const has = text.trim() !== "";
  const writing = comment ? writingState(comment, writer) : null;
  const busy = starting || (writing !== null && writing !== "failed");
  const { link, offered } = useLink(review.id, to, text);
  const about = comment ? aboutOf(comment) : thread.about;
  const whose: Typed = { review: review.id, comment, about };
  const save = () => saveText(fieldKey, whose, discard);
  const preview = previewed && !entered && has && !busy;
  const isLong = text.length > LONG || /```|^\s*([-*]|\d+\.) /m.test(text);
  const name = answers ? `Reply to ${answers}` : thread.discussion ? "Reply" : "Comment to the author";

  const write = async () => {
    setStarting(true);
    // Unsaved words go along: they are kept whatever comes of it.
    const words = entered ? typed.trim() : "";
    const refused = await store().draftComment({ thread_id: review.id, about, text: words, write: true });
    updateTalkDraft(fieldKey, refused ? { error: refused } : { text: "", from: undefined, entered: false, error: undefined });
    setStarting(false);
  };
  /** The draft there is once what is typed is saved. */
  const drafted = async (): Promise<string | undefined> => {
    if (entered) await save();
    if (talkDraft(fieldKey).error) return undefined;
    if (comment) return comment.id;
    const what = JSON.stringify(about);
    const all = store().getState().threads[review.id]?.review_comments;
    return all?.findLast((one) => one.wanted && one.state.kind === "draft" && JSON.stringify(aboutOf(one)) === what)?.id;
  };
  const send = async () => {
    const id = await drafted();
    if (id) await sendDraft(review, id, to);
  };
  const setLinked = async (linked: boolean) => {
    const id = await drafted();
    if (id) await store().linkComment(review.id, id, linked);
  };
  const { written = false, yours, earlier = [], problem } = comment ?? {};
  const back = yours != null && yours !== saved ? "yours" : earlier.length > 0 ? "earlier" : null;
  const isWritten = written && !entered && has;

  return (
    <div data-author-field className="flex min-w-0 scroll-my-20 flex-col gap-1.5">
      {preview ? (
        <div className="relative rounded-control border bg-card px-2.5 py-1.5 pr-9 text-sm">
          <Markdown text={text} />
        </div>
      ) : (
        <div className="relative flex min-w-0">
          <Textarea
            ref={field}
            rows={1}
            value={text}
            readOnly={saving}
            aria-label={`${name}, in Markdown`}
            aria-busy={busy}
            placeholder={`${name}…`}
            title={has ? "Markdown. Saved once you leave the field" : undefined}
            className={cn("max-h-96 min-h-8 resize-none bg-card py-1 pr-9 wrap-anywhere dark:bg-card", busy && !entered && "text-muted-foreground opacity-60")}
            onChange={(event) => updateTalkDraft(fieldKey, entered ? { text: event.target.value } : { text: event.target.value, from: saved, entered: true })}
            // Another window took the focus, not another part of this one.
            onBlur={(event) => event.currentTarget !== document.activeElement && entered && void save()}
            onKeyDown={(event) => leaves(event, () => void save())}
          />
          <Sparkles typed={has} busy={busy} blocked={mode.problem ?? (has ? undefined : writeBlocked(talkState(thread.questions)))} press={() => void write()} />
        </div>
      )}
      {error && <Trouble>{error}</Trouble>}
      {comment && writing && <Writing review={review} comment={comment} writer={writer} state={writing} />}
      {!busy && (
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          {isWritten ? (
            <Changing review={review} comment={comment!} />
          ) : (
            <span className="min-w-0 flex-1 basis-52 text-compact text-muted-foreground">
              {has ? `Draft. Everyone in ${service} will see it once you send it` : `Everyone in ${service} will see it once you send it`}
            </span>
          )}
          <span className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
            {has && isLong && (
              <Button variant="ghost" size="icon-xs" className="touch-hit text-muted-foreground" title={preview ? "Change the text" : "See how it will look"} aria-label={preview ? "Change the text" : "See how it will look"} onClick={() => setPreviewed(!preview)}>
                {preview ? <PencilLineIcon /> : <EyeIcon />}
              </Button>
            )}
            {has && comment && (
              <Button variant="ghost" size="icon-xs" className="touch-hit text-muted-foreground" title="Discard the draft" aria-label="Discard the draft" {...STAY} onClick={() => discardAll(fieldKey, comment.id, discard)}>
                <Trash2Icon />
              </Button>
            )}
            {!has && aside && (
              <Button variant="ghost" size="xs" title={aside.text} onClick={() => void bringBack(review.id, aside)}>
                <Undo2Icon /> Bring back your draft
              </Button>
            )}
            {has && comment && back && !entered && (
              <Button variant={back === "yours" ? "outline" : "ghost"} size="xs" className="touch-hit" title={back === "yours" ? "The text as you typed it" : "The text before this one"} onClick={() => void store().restoreComment(review.id, comment.id, back === "yours")}>
                <Undo2Icon /> {back === "yours" ? "Back to yours" : "Earlier text"}
              </Button>
            )}
            <Button variant="outline" size="xs" className="touch-hit" title={`Everyone in ${service} will see it`} disabled={!has || saving || sending || !to.target} {...STAY} onClick={() => void send()}>
              <SendIcon /> {sending ? "Sending…" : "Send now"}
            </Button>
          </span>
        </div>
      )}
      {has && <Whereto to={to} link={link} remove={() => void setLinked(false)} bringBack={offered ? () => void setLinked(true) : undefined} />}
      {!entered && problem && problem.kind !== "unwritten" && <NotSent review={review} problem={problem} />}
      {refused && <Trouble>{refused}</Trouble>}
    </div>
  );
}

function discardAll(key: string, comment: string, discard: (comment: string) => void) {
  updateTalkDraft(key, { text: "", from: undefined, entered: false, error: undefined });
  discard(comment);
}

async function bringBack(review: ThreadId, comment: ReviewComment) {
  const refused = await store().draftComment({ thread_id: review, about: aboutOf(comment) });
  if (refused) store().showError(refused);
}

/** The agent at the text, or why it stays as it was. */
function Writing(props: { review: Thread; comment: ReviewComment; writer: Thread | undefined; state: QuestionState }) {
  const { review, comment, writer, state } = props;
  const id = writer?.id;
  useEffect(() => (id ? store().hold(id) : undefined), [id]);
  const timeline = useApp((app) => (id ? app.timelines[id] : undefined)) ?? emptyTimeline;
  const { steps, answer, requests, error } = useMemo(() => exchangesOf(timeline).findLast(({ queueId }) => queueId === undefined), [timeline]) ?? {
    steps: [],
    answer: "",
    requests: [],
  };
  const stop = () => void store().stopComment(review.id, comment.id);
  if (state === "failed") {
    const { how, answer: from } = comment.writing ?? {};
    const retry = async () => {
      const refused = await store().rewriteComment({ thread_id: review.id, comment: comment.id, how, answer: from });
      if (refused) store().showError(refused);
    };
    const said = comment.problem?.message ?? error ?? (writer ? failureText(writer) : "");
    return (
      <Trouble
        action={
          <>
            <Button variant="outline" size="xs" className="text-foreground" onClick={() => void retry()}>
              Try again
            </Button>
            <Button variant="ghost" size="icon-xs" className="touch-hit flex-none text-muted-foreground" title="Put it away" aria-label="Put it away" onClick={stop}>
              <XIcon />
            </Button>
          </>
        }
      >
        {comment.text ? "The agent left the text as it is" : "The agent wrote no comment"}
        {said && `: ${said}`}
      </Trouble>
    );
  }
  const doing =
    state === "waiting"
      ? "The agent waits for your answer"
      : (!answer && writer && workLine(steps, writer.cwd)) || (writer?.status === "active" ? "Writing…" : "Starting the agent…");
  return (
    <>
      {requests.map((request) => (
        <InteractionPrompt key={request.id} threadId={writer!.id} id={request.id} request={request.request} />
      ))}
      {state === "limited" && writer && <ResumeBar thread={writer} />}
      <div className="flex min-w-0 items-center gap-2 text-compact text-muted-foreground">
        <span className="min-w-0 flex-1 truncate" role="status">
          {comment.writing?.how && <span className="text-foreground">{comment.writing.how} · </span>}
          {state !== "limited" && doing}
        </span>
        <Button variant="outline" size="xs" className="text-foreground" aria-label="Stop writing" title="Stop the agent. The text stays as it was" onClick={stop}>
          Stop
        </Button>
      </div>
    </>
  );
}

/** Another way to put what the agent wrote. */
function Changing({ review, comment }: { review: Thread; comment: ReviewComment }) {
  const key = `${talkKey(review.id, comment.id)}/how`;
  const { text: how, entered = false, sending: asking = false, error } = useTalkDraft(key);
  const field = useFocus(key);
  const close = () => updateTalkDraft(key, { text: "", entered: false, error: undefined });
  const rewrite = async (wish: string) => {
    if (!wish.trim() || talkDraft(key).sending) return;
    updateTalkDraft(key, { sending: true, error: undefined });
    const failed = await store().rewriteComment({ thread_id: review.id, comment: comment.id, how: wish.trim() });
    updateTalkDraft(key, failed ? { sending: false, error: failed } : { text: "", entered: false, sending: false });
  };
  if (entered) {
    return (
      <span className="flex min-w-0 basis-full flex-col gap-1.5">
        <Textarea
          ref={field}
          rows={1}
          value={how}
          aria-label="How to change it"
          placeholder="How to change it…"
          className="min-h-8 bg-card py-1 dark:bg-card"
          onChange={(event) => updateTalkDraft(key, { text: event.target.value })}
          onBlur={() => !how.trim() && !asking && close()}
          onKeyDown={(event) => {
            event.stopPropagation();
            if (event.nativeEvent.isComposing) return;
            if (event.key === "Escape") {
              event.preventDefault();
              close();
            } else if (event.key === "Enter" && !event.shiftKey) {
              event.preventDefault();
              void rewrite(how);
            }
          }}
        />
        {error && <Trouble>{error}</Trouble>}
      </span>
    );
  }
  return (
    <>
      {CHANGES.map((wish) => (
        <Button key={wish} variant="outline" size="xs" disabled={asking} onClick={() => void rewrite(wish)}>
          {wish}
        </Button>
      ))}
      <Button variant="ghost" size="xs" className="text-muted-foreground" disabled={asking} onClick={() => updateTalkDraft(key, { text: "", entered: true, focus: true })}>
        How to change it…
      </Button>
      {error && <Trouble>{error}</Trouble>}
    </>
  );
}
