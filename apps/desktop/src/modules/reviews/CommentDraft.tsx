// What the user is about to say on the code host, in the card of its thread: the first comment,
// which the agent or the user wrote, or an answer, which the user begins.

import { LoaderCircleIcon, PencilIcon, SendIcon, Undo2Icon } from "lucide-react";
import { type ComponentProps, type ReactNode, type SyntheticEvent, useEffect, useMemo, useRef, useState } from "react";

import type { CommentState, ReviewComment, Thread, ThreadId } from "../../api/protocol.gen";
import { talkDraft, talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { type Destination, isAnswer, isOwn, writingState } from "../../state/reviewComments";
import { type QuestionState, exchangesOf, workLine } from "../../state/reviewQuestions";
import { failureText } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { emptyTimeline } from "../../state/timeline";
import { InteractionPrompt, Markdown, StopButton } from "../../ui/kit";
import { openExternal } from "../../ui/kit/openExternal";
import { sentence } from "../../util/format";
import { ResumeBar } from "../resume/ResumeViews";
import { DraftMenu } from "./cardActions";
import { UpdateButton } from "./parts";
import { useReadOnly } from "./readOnly";
import { sendDraft, useSendState } from "./sendDraft";
import { StateBadge } from "./talk";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";

/** Sent to the agent as they read. */
const CHANGES = ["Shorter", "Softer", "As a question"] as const;

const useWriter = (comment: ReviewComment | undefined): Thread | undefined =>
  useApp((state) => (comment?.writer ? state.threads[comment.writer] : undefined));

/** How the comment goes, for a card that is folded over it. */
export function CommentBadge({ comment }: { comment: ReviewComment | undefined }) {
  const writer = useWriter(comment);
  if (useReadOnly() || !comment) return null;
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

/** Where what is typed in place of its text is kept. */
export const draftTextKey = (review: ThreadId, comment: string): string => `${talkKey(review, comment)}/text`;

export type DraftProps = {
  review: Thread;
  comment: ReviewComment;
  to: Destination;
  /** Whom an answer is to. */
  answers?: string;
};

export function CommentDraft({ review, comment, to, answers }: DraftProps) {
  const readOnly = useReadOnly();
  const { state } = comment;
  const name = !isAnswer(comment) ? "Comment to the author" : answers ? `Reply to ${answers}` : "Reply";
  return (
    <section
      data-comment-draft={comment.id}
      aria-label={name}
      className={cn("flex min-w-0 scroll-my-20 flex-col gap-1.5 rounded-control border px-2.5 py-2 text-sm", isAnswer(comment) ? "bg-card" : "bg-background")}
    >
      {state.kind === "sending" || state.kind === "unsure" ? (
        <Out review={review} comment={comment} state={state} name={name} />
      ) : readOnly ? (
        <>
          <Head>{name} · not sent</Head>
          {comment.text ? <Markdown text={comment.text} /> : <p className="text-compact text-muted-foreground">It was not written.</p>}
        </>
      ) : (
        <Draft review={review} comment={comment} to={to} name={name} />
      )}
    </section>
  );
}

function Head({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex min-h-6 flex-wrap items-center gap-1.5 text-compact text-muted-foreground">
      <span className="min-w-0 flex-1 basis-40 truncate">{children}</span>
      {actions}
    </div>
  );
}

export function Trouble({ children, tone = "text-destructive", action }: { children: ReactNode; tone?: string; action?: ReactNode }) {
  return (
    <div className={cn("flex flex-wrap items-start gap-2 text-compact", tone)} role="alert">
      <span className="min-w-0 flex-1 basis-48 whitespace-pre-wrap wrap-anywhere">{children}</span>
      {action}
    </div>
  );
}

function Draft({ review, comment, to, name }: DraftProps & { name: string }) {
  const writer = useWriter(comment);
  const writing = writingState(comment, writer);
  const key = draftTextKey(review.id, comment.id);
  const editing = useTalkDraft(key).entered === true;
  const { text = "", earlier = [], problem } = comment;
  const busy = writing !== null && writing !== "failed";
  const sending = useSending(review, comment, to);
  // One the user wrote has no agent at it unless they call one, so it can go right away.
  const own = isOwn(comment);
  if (isAnswer(comment) && !text && !busy) return <Blank review={review} comment={comment} sending={sending} name={name} draftKey={key} />;
  const edit = () => {
    if (editing) void saveText(key, review, comment);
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
            {own && text && !busy && (
              <SendNow size="xs" disabled={sending.sending || !to.target} {...STAY} onClick={() => void sending.send(editing ? key : undefined)} />
            )}
            {own && <DraftMenu review={review.id} comment={comment} />}
          </>
        }
      >
        {name}
        {(text || editing) && " · draft"}
      </Head>
      {editing ? <Editor draftKey={key} review={review} comment={comment} /> : text && <Markdown text={text} />}
      {writing && <Writing review={review} comment={comment} writer={writer} state={writing} />}
      {!editing && problem && problem.kind !== "unwritten" && <NotSent review={review} problem={problem} />}
      {text && !busy && to.note && (own || !editing) && <p className="text-compact text-muted-foreground wrap-anywhere">{to.note}</p>}
      {!editing && text && !busy && (!own || comment.writer) && <Changing key={text} review={review} comment={comment} to={to} leaving={sending} />}
      {own && sending.refused && <Trouble>{sending.refused}</Trouble>}
    </>
  );
}

/** The field would be left by the press, which saves the text and may take the button away. */
const STAY = {
  onPointerDown: (event: SyntheticEvent) => event.preventDefault(),
  onMouseDown: (event: SyntheticEvent) => event.preventDefault(),
};

function SendNow(props: Pick<ComponentProps<typeof Button>, "size" | "className" | "disabled" | "onClick" | "onPointerDown" | "onMouseDown">) {
  return (
    <Button variant="outline" {...props} className={cn("text-foreground", props.className)}>
      <SendIcon /> Send now
    </Button>
  );
}

/** An answer nothing is written for yet. */
function Blank(props: { review: Thread; comment: ReviewComment; sending: Sending; name: string; draftKey: string }) {
  const { review, comment, name, draftKey } = props;
  const { text, sending: saving = false } = useTalkDraft(draftKey);
  const { sending, refused, send } = props.sending;
  const [asking, setAsking] = useState(false);
  const typed = text.trim() !== "";
  const { problem } = comment;
  const letWrite = async () => {
    setAsking(true);
    if (typed) await saveText(draftKey, review, comment);
    // What the agent writes is to be read, not a field with nothing typed.
    else updateTalkDraft(draftKey, { text: "", entered: false });
    const refused = talkDraft(draftKey).error ? null : await store().rewriteComment(review.id, comment.id);
    if (refused) store().showError(refused);
    setAsking(false);
  };
  return (
    <>
      <Head
        actions={
          <>
            <Button
              variant="outline"
              size="xs"
              className="text-foreground"
              title={typed ? "The agent writes it out from your words" : "The agent writes it from the discussion and what you asked"}
              disabled={asking || saving || sending}
              {...STAY}
              onClick={() => void letWrite()}
            >
              Let the agent write
            </Button>
            <SendNow size="xs" disabled={!typed || asking || saving || sending} {...STAY} onClick={() => void send(draftKey)} />
          </>
        }
      >
        {name} · draft
      </Head>
      <Editor short draftKey={draftKey} review={review} comment={comment} />
      {problem && <NotSent review={review} problem={problem} />}
      {refused && <Trouble>{refused}</Trouble>}
    </>
  );
}

type Sending = { sending: boolean; refused: string | undefined; send: (field?: string) => Promise<void> };

/** Sends the comment as it reads on the screen. */
function useSending(review: Thread, comment: ReviewComment, to: Destination): Sending {
  /** `field`: the one the text is still in. */
  const send = async (field?: string) => {
    if (!to.target) return;
    const save = async (key: string) => {
      await saveText(key, review, comment);
      return !talkDraft(key).error;
    };
    await sendDraft(review, comment.id, to.target, field ? () => save(field) : undefined);
  };
  return { ...useSendState(review.id, comment.id), send };
}

const saves = new Map<string, Promise<void>>();

/** What is typed under `key` becomes the text of the comment. Where it does not, the field stays open and says why. */
export function saveText(key: string, review: Thread, comment: ReviewComment): Promise<void> {
  const saving = saves.get(key) ?? save(key, review, comment).finally(() => saves.delete(key));
  saves.set(key, saving);
  return saving;
}

async function save(key: string, review: Thread, comment: ReviewComment) {
  const { text, from } = talkDraft(key);
  const next = text.trim();
  let error: string | null = null;
  // The agent may have changed it meanwhile, and nothing typed is nothing to put in place of that.
  if (next && next !== from) {
    updateTalkDraft(key, { sending: true, error: undefined });
    error = await store().editComment(review.id, comment.id, next);
  }
  updateTalkDraft(key, error ? { sending: false, error } : { text: "", from: undefined, entered: false, sending: false, error: undefined });
}

export function Editor(props: { draftKey: string; review: Thread; comment: ReviewComment; short?: boolean }) {
  const { draftKey, review, comment, short = false } = props;
  const { text, focus, sending, error } = useTalkDraft(draftKey);
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!focus || !field.current) return;
    field.current.focus({ preventScroll: true });
    field.current.setSelectionRange(field.current.value.length, field.current.value.length);
    updateTalkDraft(draftKey, { focus: false });
  }, [focus, draftKey]);
  const done = () => void saveText(draftKey, review, comment);
  return (
    <>
      <Textarea
        ref={field}
        value={text}
        readOnly={sending}
        aria-label="The comment, in Markdown"
        title="Markdown. Saved once you leave the field"
        rows={short ? 1 : undefined}
        className={cn("bg-background", short ? "min-h-8 py-1" : "min-h-16")}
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
  const moved = problem.kind === "behind" || problem.kind === "over";
  return (
    <Trouble tone={moved ? "text-warning" : undefined} action={moved && <UpdateButton threadId={review.id} />}>
      {sentence(problem.message)}
    </Trouble>
  );
}

function Changing({ review, comment, to, leaving: { sending: leaving, refused, send } }: DraftProps & { leaving: Sending }) {
  const key = `${talkKey(review.id, comment.id)}/how`;
  const { text: how, sending: asking = false, error } = useTalkDraft(key);
  const sending = asking || leaving;
  const own = isOwn(comment);
  const rewrite = async (wish: string, typed: boolean) => {
    if (!wish.trim() || talkDraft(key).sending) return;
    updateTalkDraft(key, { sending: true, error: undefined });
    const failed = await store().rewriteComment(review.id, comment.id, wish.trim());
    updateTalkDraft(key, { sending: false, error: failed ?? undefined, ...(typed && !failed ? { text: "" } : {}) });
  };
  return (
    <>
      <Textarea
        rows={1}
        value={how}
        aria-label="How to change it"
        placeholder="How to change it…"
        className="min-h-8 bg-background py-1"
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
        {!own && <SendNow size="sm" className="ml-auto" disabled={sending || !to.target} onClick={() => void send()} />}
      </div>
      {(error ?? (own ? undefined : refused)) && <Trouble>{error ?? refused}</Trouble>}
    </>
  );
}

/** It left: there is nothing to change any more. */
function Out(props: { review: Thread; comment: ReviewComment; state: Extract<CommentState, { kind: "sending" | "unsure" }>; name: string }) {
  const { review, comment, state, name } = props;
  const readOnly = useReadOnly();
  const [checking, setChecking] = useState(false);
  const plugin = review.review?.plugin;
  const service = useApp((app) => app.allPlugins.find(({ id }) => id === plugin)?.review_source?.name) ?? "the author";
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
          <Head actions={review.review && <OutsideLink url={review.review.url} label={`Open ${review.review.label}`} />}>{name} · may not have arrived</Head>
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
  }
}

export function OutsideLink({ url, label }: { url: string; label: string }) {
  return (
    <Button variant="link" className="h-auto flex-none p-0 text-compact font-normal text-muted-foreground underline" onClick={() => openExternal(url)}>
      {label}
    </Button>
  );
}
