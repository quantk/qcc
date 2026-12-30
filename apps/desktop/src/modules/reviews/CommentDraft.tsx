// What the user is about to say on the code host: how it goes, its text while it is typed, and
// what is on its way there.

import { LoaderCircleIcon } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";

import type { CommentState, ReviewComment, ReviewCommentAbout, Thread, ThreadId } from "../../api/protocol.gen";
import { talkDraft, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { aboutOf, sentText, writingState } from "../../state/reviewComments";
import { store, useApp } from "../../state/store";
import { Markdown } from "../../ui/kit";
import { openExternal } from "../../ui/kit/openExternal";
import { sentence } from "../../util/format";
import { UpdateButton } from "./parts";
import { useReadOnly } from "./readOnly";
import { StateBadge } from "./talk";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";

export const useWriter = (comment: ReviewComment | undefined): Thread | undefined =>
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

const saves = new Map<string, Promise<void>>();

/** Whose text is typed: a comment there is, or the one that begins with it. */
export type Typed = { review: ThreadId; comment: ReviewComment | undefined; about: ReviewCommentAbout };

/**
 * What is typed under `key` becomes the text of the comment. Where it does not, it stays typed and
 * the field says why. `emptied`: what a field with nothing left in it means; without it the text
 * there was is back.
 */
export function saveText(key: string, typed: Typed, emptied?: (comment: string) => void): Promise<void> {
  const saving = saves.get(key) ?? save(key, typed, emptied).finally(() => saves.delete(key));
  saves.set(key, saving);
  return saving;
}

async function save(key: string, { review, comment, about }: Typed, emptied?: (comment: string) => void) {
  const { text, from = "" } = talkDraft(key);
  const next = text.trim();
  let error: string | null = null;
  // The agent may have changed it meanwhile, and what was not touched is not to take the place of that.
  if (next && next !== from) {
    updateTalkDraft(key, { sending: true, error: undefined });
    error = comment ? await store().editComment(review, comment.id, next) : await store().draftComment({ thread_id: review, about, text: next });
  } else if (!next && from && comment) emptied?.(comment.id);
  updateTalkDraft(key, error ? { sending: false, error } : { text: "", from: undefined, entered: false, sending: false, error: undefined });
}

/** The text in a field of its own, in the window that sends several. */
export function Editor({ draftKey, review, comment }: { draftKey: string; review: Thread; comment: ReviewComment }) {
  const { text, sending, error } = useTalkDraft(draftKey);
  const field = useFocus(draftKey);
  const done = () => void saveText(draftKey, { review: review.id, comment, about: aboutOf(comment) });
  return (
    <>
      <Textarea
        ref={field}
        value={text}
        readOnly={sending}
        aria-label="The comment, in Markdown"
        title="Markdown. Saved once you leave the field"
        className="min-h-16 bg-background"
        onChange={(event) => updateTalkDraft(draftKey, { text: event.target.value })}
        onBlur={(event) => event.currentTarget !== document.activeElement && done()}
        onKeyDown={(event) => leaves(event, done)}
      />
      {error && <Trouble>{error}</Trouble>}
    </>
  );
}

/** The field takes the keys, at the end of what is in it, once that is asked for under `key`. */
export function useFocus(key: string) {
  const { focus = false } = useTalkDraft(key);
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!focus || !field.current) return;
    field.current.focus({ preventScroll: true });
    field.current.setSelectionRange(field.current.value.length, field.current.value.length);
    updateTalkDraft(key, { focus: false });
    // The card takes its place in the diff a frame after it is measured.
    requestAnimationFrame(() => field.current?.scrollIntoView({ block: "nearest" }));
  }, [focus, key]);
  return field;
}

/** Esc and Ctrl+Enter are through with the field. The diff around takes the other keys for scrolling and search. */
export function leaves(event: KeyboardEvent<HTMLTextAreaElement>, done: () => void): void {
  event.stopPropagation();
  const saves = event.key === "Enter" && (event.ctrlKey || event.metaKey);
  if ((event.key !== "Escape" && !saves) || event.nativeEvent.isComposing) return;
  event.preventDefault();
  if (event.key === "Escape") event.currentTarget.blur();
  else done();
}

export function NotSent({ review, problem }: { review: Thread; problem: NonNullable<ReviewComment["problem"]> }) {
  const moved = problem.kind === "behind" || problem.kind === "over";
  return (
    <Trouble tone={moved ? "text-warning" : undefined} action={moved && <UpdateButton threadId={review.id} />}>
      {sentence(problem.message)}
    </Trouble>
  );
}

/** It left: there is nothing to change any more. */
export function Out(props: { review: Thread; comment: ReviewComment; state: Extract<CommentState, { kind: "sending" | "unsure" }>; name: string }) {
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
          <Markdown text={sentText(comment)} />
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
          <Markdown text={sentText(comment)} />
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
