// The comment to the author, in the card of what it is about: the agent writes it, the user
// changes it and sends it.

import { LoaderCircleIcon, PencilIcon, RefreshCwIcon, SendIcon, Undo2Icon } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import type { CommentState, ReviewComment, Thread } from "../../api/protocol.gen";
import { talkDraft, talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { type Destination, isDecided, writingState } from "../../state/reviewComments";
import { type QuestionState, exchangesOf, workLine } from "../../state/reviewQuestions";
import { failureText } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { emptyTimeline } from "../../state/timeline";
import { InteractionPrompt, Markdown, StopButton } from "../../ui/kit";
import { openExternal } from "../../ui/kit/openExternal";
import { relativeTime, sentence } from "../../util/format";
import { useNow } from "../../util/useNow";
import { ResumeBar } from "../resume/ResumeViews";
import { useReadOnly } from "./readOnly";
import { StateBadge } from "./talk";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";

/** What a card has to do with the comment on what it is about. */
export type CardComment = {
  comment: ReviewComment | undefined;
  /** Has it written, or puts it aside. */
  press: () => void;
  to: Destination;
};

/** Sent to the agent as they read. */
const CHANGES = ["Shorter", "Softer", "As a question"] as const;

const useWriter = (comment: ReviewComment | undefined): Thread | undefined =>
  useApp((state) => (comment?.writer ? state.threads[comment.writer] : undefined));

/** How the comment goes, for a card that is folded over it. */
export function CommentBadge({ comment }: { comment: ReviewComment | undefined }) {
  const writer = useWriter(comment);
  if (useReadOnly() || !comment || !isDecided(comment)) return null;
  const { state, problem } = comment;
  const writing = writingState(comment, writer);
  if (state.kind === "sending" || writing === "working") {
    return (
      <Badge variant="outline">
        <span aria-hidden className="spinner" /> <span className="@max-[559px]/review:sr-only">{writing ? "Writing" : "Sending"}</span>
      </Badge>
    );
  }
  if (state.kind === "unsure") return <Badge variant="outline">May not have arrived</Badge>;
  if (problem) return <Badge variant="destructive">{writing ? "Not written" : "Not sent"}</Badge>;
  return <StateBadge state={writing} short />;
}

/** Brought into view by this once it is there. */
export const draftSelector = (comment: string): string => `[data-comment-draft="${CSS.escape(comment)}"]`;

/** Nothing while the user does not want the comment. */
export function CommentDraft({ review, comment, to }: { review: Thread; comment: ReviewComment; to: Destination }) {
  const readOnly = useReadOnly();
  if (!isDecided(comment)) return null;
  const { state } = comment;
  return (
    <section
      data-comment-draft={comment.id}
      aria-label="Comment to the author"
      className="flex min-w-0 scroll-my-20 flex-col gap-1.5 rounded-control border bg-background px-2.5 py-2 text-sm"
    >
      {state.kind !== "draft" ? (
        <Out review={review} comment={comment} state={state} />
      ) : readOnly ? (
        <>
          <Head>Comment to the author · not sent</Head>
          {comment.text ? <Markdown text={comment.text} /> : <p className="text-compact text-muted-foreground">It was not written.</p>}
        </>
      ) : (
        <Draft review={review} comment={comment} to={to} />
      )}
    </section>
  );
}

function Head({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex min-h-6 items-center gap-1.5 text-compact text-muted-foreground">
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {actions}
    </div>
  );
}

function Trouble({ children, tone = "text-destructive", action }: { children: ReactNode; tone?: string; action?: ReactNode }) {
  return (
    <div className={cn("flex flex-wrap items-start gap-2 text-compact", tone)} role="alert">
      <span className="min-w-0 flex-1 basis-48 whitespace-pre-wrap wrap-anywhere">{children}</span>
      {action}
    </div>
  );
}

function Draft({ review, comment, to }: { review: Thread; comment: ReviewComment; to: Destination }) {
  const writer = useWriter(comment);
  const writing = writingState(comment, writer);
  const key = `${talkKey(review.id, comment.id)}/text`;
  const editing = useTalkDraft(key).entered === true;
  const { text = "", earlier = [], problem } = comment;
  const busy = writing !== null && writing !== "failed";
  const edit = () => {
    if (editing) void save(key, review, comment);
    else updateTalkDraft(key, { text, from: text, entered: true, focus: true });
  };
  return (
    <>
      <Head
        actions={
          <>
            {earlier.length > 0 && !busy && !editing && (
              <Button
                variant="ghost"
                size="icon-xs"
                className="touch-hit"
                title="Bring back the text before this one"
                aria-label="Bring back the text before this one"
                onClick={() => void store().restoreComment(review.id, comment.id)}
              >
                <Undo2Icon />
              </Button>
            )}
            <Button
              variant="ghost"
              size="icon-xs"
              className="touch-hit aria-pressed:text-primary"
              title={editing ? "Done" : "Edit the text"}
              aria-label="Edit the text"
              aria-pressed={editing}
              // The field would be left by the press, and opened again by the click.
              onPointerDown={(event) => event.preventDefault()}
              onMouseDown={(event) => event.preventDefault()}
              onClick={edit}
            >
              <PencilIcon />
            </Button>
          </>
        }
      >
        Comment to the author{(text || editing) && " · draft"}
      </Head>
      {editing ? <Editor draftKey={key} review={review} comment={comment} /> : text && <Markdown text={text} />}
      {writing && <Writing review={review} comment={comment} writer={writer} state={writing} />}
      {!editing && problem && problem.kind !== "unwritten" && <NotSent review={review} problem={problem} />}
      {!editing && text && !busy && <Changing key={text} review={review} comment={comment} to={to} />}
    </>
  );
}

async function save(key: string, review: Thread, comment: ReviewComment) {
  const { text, from, sending } = talkDraft(key);
  if (sending) return;
  const next = text.trim();
  let error: string | null = null;
  // The agent may have changed it meanwhile, and nothing typed is nothing to put in place of that.
  if (next && next !== from) {
    updateTalkDraft(key, { sending: true, error: undefined });
    error = await store().editComment(review.id, comment.id, next);
  }
  updateTalkDraft(key, error ? { sending: false, error } : { text: "", from: undefined, entered: false, sending: false, error: undefined });
}

function Editor({ draftKey, review, comment }: { draftKey: string; review: Thread; comment: ReviewComment }) {
  const { text, focus, sending, error } = useTalkDraft(draftKey);
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!focus || !field.current) return;
    field.current.focus({ preventScroll: true });
    field.current.setSelectionRange(field.current.value.length, field.current.value.length);
    updateTalkDraft(draftKey, { focus: false });
  }, [focus, draftKey]);
  const done = () => void save(draftKey, review, comment);
  return (
    <>
      <Textarea
        ref={field}
        value={text}
        readOnly={sending}
        aria-label="The comment, in Markdown"
        title="Markdown. Saved once you leave the field"
        className="min-h-16 border-primary bg-background"
        onChange={(event) => updateTalkDraft(draftKey, { text: event.target.value })}
        // Another window took the focus, not another part of this one.
        onBlur={(event) => event.currentTarget !== document.activeElement && done()}
        // The diff around takes keys for scrolling and search.
        onKeyDown={(event) => {
          event.stopPropagation();
          const sends = event.key === "Enter" && (event.ctrlKey || event.metaKey);
          if ((event.key !== "Escape" && !sends) || event.nativeEvent.isComposing) return;
          event.preventDefault();
          done();
        }}
      />
      {error && <Trouble>{error}</Trouble>}
    </>
  );
}

/** The agent at the text, or why there is none. */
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
  if (state === "limited" && writer) return <ResumeBar thread={writer} />;
  if (state === "failed") {
    const retry = async () => {
      const refused = await store().rewriteComment(review.id, comment.id);
      if (refused) store().showError(refused);
    };
    const said = comment.problem?.message ?? error ?? (writer ? failureText(writer) : "");
    return (
      <Trouble
        action={
          <Button variant="outline" size="xs" className="text-foreground" onClick={() => void retry()}>
            Try again
          </Button>
        }
      >
        {comment.text ? "The agent did not change it" : "The agent wrote no comment"}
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
      <div className="flex min-w-0 items-center gap-2 text-compact text-muted-foreground">
        {state !== "waiting" && <span aria-hidden className="spinner" />}
        <span className="min-w-0 flex-1 truncate" role="status">
          {comment.writing?.how && <span className="text-foreground">{comment.writing.how} · </span>}
          {doing}
        </span>
        <StopButton quiet labelled what="writing" onStop={() => void store().stopComment(review.id, comment.id)} />
      </div>
    </>
  );
}

function NotSent({ review, problem }: { review: Thread; problem: NonNullable<ReviewComment["problem"]> }) {
  const [updating, setUpdating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const update = async () => {
    setUpdating(true);
    setError(null);
    setError(await store().updateReview(review.id));
    setUpdating(false);
  };
  const moved = problem.kind === "behind" || problem.kind === "over";
  return (
    <>
      <Trouble
        tone={moved ? "text-warning" : undefined}
        action={
          moved && (
            <Button variant="outline" size="xs" className="text-foreground" disabled={updating} onClick={() => void update()}>
              {updating ? <LoaderCircleIcon className="animate-spin" /> : <RefreshCwIcon />}
              {updating ? "Updating…" : "Update"}
            </Button>
          )
        }
      >
        {sentence(problem.message)}
      </Trouble>
      {error && <Trouble>Not updated: {error}</Trouble>}
    </>
  );
}

function Changing({ review, comment, to }: { review: Thread; comment: ReviewComment; to: Destination }) {
  const key = `${talkKey(review.id, comment.id)}/how`;
  const { text: how, sending = false, error } = useTalkDraft(key);
  const [refused, setRefused] = useState<string | null>(null);
  const rewrite = async (wish: string, typed: boolean) => {
    if (!wish.trim() || talkDraft(key).sending) return;
    updateTalkDraft(key, { sending: true, error: undefined });
    const failed = await store().rewriteComment(review.id, comment.id, wish.trim());
    updateTalkDraft(key, { sending: false, error: failed ?? undefined, ...(typed && !failed ? { text: "" } : {}) });
  };
  const send = async () => {
    const head = review.review?.head;
    if (sending || !to.target || !head) return;
    updateTalkDraft(key, { sending: true, error: undefined });
    setRefused(await store().sendComment({ thread_id: review.id, comment: comment.id, head, text: comment.text ?? "", target: to.target }));
    updateTalkDraft(key, { sending: false });
  };
  return (
    <>
      {to.note && <p className="text-compact text-muted-foreground wrap-anywhere">{to.note}</p>}
      <Textarea
        rows={1}
        value={how}
        aria-label="How to change it"
        placeholder="How to change it…"
        className="min-h-8 bg-card py-1"
        onChange={(event) => updateTalkDraft(key, { text: event.target.value })}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Escape") {
            event.preventDefault();
            event.currentTarget.blur();
          }
          if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
          event.preventDefault();
          void rewrite(how, true);
        }}
      />
      <div className="flex flex-wrap items-center gap-1.5">
        {CHANGES.map((wish) => (
          <Button key={wish} variant="outline" size="xs" disabled={sending} onClick={() => void rewrite(wish, false)}>
            {wish}
          </Button>
        ))}
        <Button variant="outline" size="sm" className="ml-auto" disabled={sending || !to.target} onClick={() => void send()}>
          <SendIcon /> Send now
        </Button>
      </div>
      {(error ?? refused) && <Trouble>{error ?? refused}</Trouble>}
    </>
  );
}

/** It left: there is nothing to change any more. */
function Out({ review, comment, state }: { review: Thread; comment: ReviewComment; state: Exclude<CommentState, { kind: "draft" }> }) {
  const readOnly = useReadOnly();
  const now = useNow(state.kind === "sent" ? 30_000 : null);
  const [checking, setChecking] = useState(false);
  const plugin = review.review?.plugin;
  const service = useApp((app) => app.allPlugins.find(({ id }) => id === plugin)?.review_source?.name) ?? "the author";
  const link = (url: string, label: string) => (
    <Button variant="link" className="h-auto flex-none p-0 text-compact font-normal text-muted-foreground underline" onClick={() => openExternal(url)}>
      {label}
    </Button>
  );
  const where = state.target.kind === "lines" ? "" : ` · to ${state.target.kind === "file" ? "the file" : review.review?.label} as a whole`;
  switch (state.kind) {
    case "sending":
      return (
        <>
          <Head>
            <span className="flex items-center gap-2" role="status">
              <span aria-hidden className="spinner" /> Sending to {service}…
            </span>
          </Head>
          <Markdown text={comment.text ?? ""} />
        </>
      );
    case "unsure": {
      const check = async () => {
        setChecking(true);
        await store().checkComment(review.id, comment.id);
        setChecking(false);
      };
      return (
        <>
          <Head actions={review.review && link(review.review.url, `Open ${review.review.label}`)}>Comment to the author · may not have arrived</Head>
          <Markdown text={comment.text ?? ""} />
          <Trouble
            tone="text-warning"
            action={
              !readOnly && (
                <Button variant="outline" size="xs" className="text-foreground" disabled={checking} onClick={() => void check()}>
                  {checking && <LoaderCircleIcon className="animate-spin" />} Look for it again
                </Button>
              )
            }
          >
            {sentence(state.message)} qcc looks for it in {review.review?.label ?? "the change"} and does not send it twice.
          </Trouble>
        </>
      );
    }
    case "sent":
      return (
        <>
          <Head actions={link(state.posted.url, `Open in ${service}`)}>
            <span className="text-success">Sent to {service}</span> · {ago(state.at, now)}
            {where}
          </Head>
          <Markdown text={comment.text ?? ""} />
        </>
      );
  }
}

function ago(at: number, now: number): string {
  const time = relativeTime(at, now);
  if (time === "now") return "just now";
  return /^\d+[mhd]$/.test(time) ? `${time} ago` : time;
}
