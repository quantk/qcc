// Every comment that is ready, sent to the author at once, with the approval of the change if the
// user wants it. What is on the screen is what goes, and nothing besides.

import { ChevronRightIcon, LoaderCircleIcon, PencilIcon, XIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useState } from "react";

import type { BegunComment, Finding, ReviewComment, Thread, ThreadReview } from "../../api/protocol.gen";
import { talkDraft, talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import type { Talks } from "../../state/findingTalks";
import { dismissedFindings, plainTitle } from "../../state/prereview";
import type { Destination } from "../../state/reviewComments";
import { isPast, outgoing, sendLabel, sendingNews, targetLabel, unsaidLine, unseenFindings } from "../../state/reviewSending";
import { store, useApp } from "../../state/store";
import { Markdown } from "../../ui/kit";
import { plural, sentence } from "../../util/format";
import { AUTO_MERGE, Warning } from "./ApproveButton";
import { Editor, Trouble, saveText } from "./CommentDraft";
import { SeverityIcon } from "./findings";
import { UpdateButton, shortCommit } from "./parts";
import type { Approval } from "./useApproval";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";

type Props = {
  /** The user opened it, and not what came of the latest try. */
  asked: boolean;
  thread: Thread;
  review: ThreadReview;
  approval: Approval;
  /** Where a comment goes in the change as it is now. */
  to: (comment: ReviewComment) => Destination;
  talks: Talks;
  goToFinding: (finding: Finding) => void;
  close: () => void;
};

export function SendComments({ open, ...props }: Props & { open: boolean }) {
  return (
    <Dialog open={open} onOpenChange={(on) => !on && props.close()}>
      <DialogContent showCloseButton={false} className="flex flex-col gap-3 overflow-hidden sm:max-w-xl" aria-describedby={undefined}>
        <Window {...props} />
      </DialogContent>
    </Dialog>
  );
}

type Begun = { comments: readonly BegunComment[] | null; error: string | null };

/** Read anew each time something was sent, as that takes them along. */
function useBegun(thread: Thread, sending: boolean): Begun & { read: () => void } {
  const [begun, setBegun] = useState<Begun>({ comments: null, error: null });
  const read = useCallback(async () => {
    const answer = await store().reviewBegun(thread.id);
    setBegun("begun" in answer ? { comments: answer.begun, error: null } : { comments: null, error: answer.error });
  }, [thread.id]);
  useEffect(() => {
    if (!sending) void read();
  }, [sending, read]);
  return {
    ...begun,
    read: () => {
      setBegun({ comments: null, error: null });
      void read();
    },
  };
}

/** The text is edited here and in the card alike, but one field at a time has the focus. */
const editKey = (review: Thread, comment: ReviewComment): string => `${talkKey(review.id, comment.id)}/window`;

function Window({ asked, thread, review, approval, to, talks, goToFinding, close }: Props) {
  const threads = useApp((state) => state.threads);
  const source = useApp((state) => state.allPlugins.find(({ id }) => id === review.plugin)?.review_source);
  const service = source?.name ?? review.plugin;
  const { review_submission: submission, review_comments: all } = thread;
  const sending = submission?.state.kind === "sending";
  const { ready, unwritten } = useMemo(() => outgoing(thread, threads), [thread, threads]);
  const going = sending ? submission.comments.flatMap((id) => all?.find((comment) => comment.id === id) ?? []) : ready;
  const begun = useBegun(thread, sending);
  const [wantsApproval, setWantsApproval] = useState(false);
  const [asking, setAsking] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);

  const { now } = approval;
  const canApprove = approval.offered && now !== null && !now.blocked && !now.by_me;
  const approves = sending ? submission.approve === true : canApprove && wantsApproval;
  const news = asked && isPast(thread, ready) ? [] : sendingNews(thread, { label: review.label, service }, now?.by_me === true);
  const moved = now !== null && now.head !== review.head;
  const count = going.length + (begun.comments?.length ?? 0);
  const placed = going.every((comment) => to(comment).target);
  const blocked = sending || asking || begun.comments === null || !placed || moved;

  const send = async () => {
    if (blocked || !begun.comments) return;
    setAsking(true);
    setRefused(null);
    try {
      // What is still in a field is what the user sees.
      for (const comment of ready) {
        const key = editKey(thread, comment);
        if (talkDraft(key).entered) await saveText(key, thread, comment);
        if (talkDraft(key).entered) return;
      }
      const saved = store().getState().threads[thread.id]?.review_comments;
      const comments = ready.flatMap((comment) => {
        const { target } = to(comment);
        const text = saved?.find(({ id }) => id === comment.id)?.text ?? comment.text ?? "";
        return target ? [{ comment: comment.id, text, target }] : [];
      });
      setRefused(await store().submitReview({ thread_id: thread.id, head: review.head, comments, begun: [...begun.comments], approve: approves }));
    } finally {
      setAsking(false);
    }
  };

  return (
    <>
      <div className="flex flex-none items-baseline justify-between gap-3">
        <DialogTitle className="font-semibold">Send comments</DialogTitle>
        <span className="flex-none text-compact text-muted-foreground tabular-nums">
          {review.label} · {shortCommit(review.head)}
        </span>
      </div>
      <div className="-mx-4 flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto overscroll-contain px-4">
        {(news.length > 0 || refused || moved) && (
          <div className="flex flex-col gap-1.5 rounded-control border px-3 py-2" role="alert">
            {refused && <Trouble>{sentence(refused)}</Trouble>}
            {news.map(({ text, tone, update }) => (
              <Trouble key={text} tone={tone === "warning" ? "text-warning" : undefined} action={update && <UpdateButton threadId={thread.id} />}>
                {sentence(text)}
              </Trouble>
            ))}
            {moved && !news.some(({ update }) => update) && (
              <Trouble tone="text-warning" action={<UpdateButton threadId={thread.id} />}>
                {review.label} has newer commits than the one shown, so nothing can be sent before you update.
              </Trouble>
            )}
          </div>
        )}
        {going.length > 0 && (
          <Group title={plural(going.length, "comment")}>
            {going.map((comment) => (
              <Outgoing key={comment.id} thread={thread} comment={comment} to={to(comment)} label={review.label} fixed={sending || asking} />
            ))}
          </Group>
        )}
        {!sending && unwritten.length > 0 && (
          <Group title={`${unwritten.length} not written yet, ${unwritten.length === 1 ? "does" : "do"} not go`}>
            {unwritten.map((comment) => (
              <Unwritten key={comment.id} comment={comment} />
            ))}
          </Group>
        )}
        {begun.error ? (
          <Trouble
            action={
              <Button variant="outline" size="xs" className="text-foreground" onClick={begun.read}>
                Try again
              </Button>
            }
          >
            {`The drafts you may have on the ${service} site would go along, and they could not be read: ${begun.error}`}
          </Trouble>
        ) : begun.comments === null ? (
          <p className="flex items-center gap-2 text-compact text-muted-foreground" role="status">
            <span aria-hidden className="spinner" /> Looking for drafts on the {service} site…
          </p>
        ) : (
          begun.comments.length > 0 && (
            <Group title={`${plural(begun.comments.length, "draft")} from the ${service} site, ${begun.comments.length === 1 ? "goes" : "go"} along`}>
              {begun.comments.map(({ id, text, path, line, note }) => (
                <Card key={id} place={path ? `${path}${line == null ? "" : `:${line}`}` : `${review.label} as a whole`} note={note ? sentence(note) : undefined}>
                  <Markdown text={text} />
                </Card>
              ))}
            </Group>
          )
        )}
        <Unsaid thread={thread} talks={talks} goToFinding={goToFinding} />
      </div>
      {going.length > 0 && approval.offered && now && !now.by_me && (
        <div className="flex flex-none flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <Label className="font-normal">
              <Checkbox checked={approves} disabled={!canApprove || sending || asking} onCheckedChange={setWantsApproval} />
              Approve the {source?.noun ?? "change"}
            </Label>
            {now.blocked ? (
              <span className="text-compact text-muted-foreground">{sentence(now.blocked)}</span>
            ) : (
              now.required != null && <span className="text-compact text-muted-foreground">{`${now.given} of ${now.required} approvals so far`}</span>
            )}
          </div>
          {approves && now.auto_merge && <Warning>{AUTO_MERGE}</Warning>}
        </div>
      )}
      <div className="flex flex-none flex-wrap justify-end gap-2">
        <Button variant="outline" onClick={close}>
          {sending || going.length === 0 ? "Close" : "Cancel"}
        </Button>
        {going.length > 0 && (
          <Button
            disabled={blocked}
            // Leaving a field saves it, and pressing the button does that itself.
            onPointerDown={(event) => event.preventDefault()}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => void send()}
          >
            {(sending || asking) && <LoaderCircleIcon className="animate-spin" />}
            {sending || asking ? "Sending…" : sendLabel(count, approves)}
          </Button>
        )}
      </div>
    </>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-1.5">
      <h3 className="text-compact text-muted-foreground">{title}</h3>
      {children}
    </section>
  );
}

function Card({ place, note, actions, children }: { place: string; note?: string; actions?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5 rounded-control border bg-background px-3 py-2">
      <div className="flex min-h-6 items-center gap-1.5 text-compact text-muted-foreground">
        <span className="min-w-0 flex-1 truncate" title={place}>
          {place}
        </span>
        {actions}
      </div>
      {children}
      {note && <p className="text-compact text-muted-foreground wrap-anywhere">{note}</p>}
    </div>
  );
}

function Outgoing(props: { thread: Thread; comment: ReviewComment; to: Destination; label: string; fixed: boolean }) {
  const { thread, comment, to, label, fixed } = props;
  const key = editKey(thread, comment);
  const editing = useTalkDraft(key).entered === true;
  const { text = "", problem } = comment;
  const edit = () => {
    if (editing) void saveText(key, thread, comment);
    else updateTalkDraft(key, { text, from: text, entered: true, focus: true });
  };
  return (
    <Card
      place={to.target ? targetLabel(to.target, label) : "Looking for its lines…"}
      // One for the whole change from the start needs no reason, and the place says it.
      note={to.target && to.note !== `Goes to ${label} as a whole` ? to.note : undefined}
      actions={
        fixed ? undefined : (
          <>
            <Button
              variant="ghost"
              size="icon-xs"
              className="touch-hit aria-pressed:text-primary"
              title={editing ? "Done" : "Edit the text"}
              aria-label="Edit the text"
              aria-pressed={editing}
              onPointerDown={(event) => event.preventDefault()}
              onMouseDown={(event) => event.preventDefault()}
              onClick={edit}
            >
              <PencilIcon />
            </Button>
            <Button
              variant="ghost"
              size="icon-xs"
              className="touch-hit"
              title="Do not send it. The text is kept"
              aria-label="Do not send it"
              onClick={() => void store().putCommentAside(thread.id, comment.id)}
            >
              <XIcon />
            </Button>
          </>
        )
      }
    >
      {editing ? <Editor draftKey={key} review={thread} comment={comment} /> : <Markdown text={text} />}
      {!fixed && problem && problem.kind !== "unwritten" && problem.kind !== "behind" && problem.kind !== "over" && (
        <Trouble>Not sent: {problem.message}</Trouble>
      )}
    </Card>
  );
}

function Unwritten({ comment }: { comment: ReviewComment }) {
  const { subject, problem, text } = comment;
  const place = subject.kind === "finding" ? subject.finding.place : subject.place;
  return (
    <Card place={subject.kind === "finding" ? plainTitle(subject.finding) : (place?.path ?? "Your question")}>
      {text && <Markdown text={text} />}
      <p className="flex items-center gap-2 text-compact text-muted-foreground">
        {problem ? (
          "The agent wrote no comment"
        ) : (
          <>
            <span aria-hidden className="spinner" /> The agent is writing it…
          </>
        )}
      </p>
    </Card>
  );
}

/** What nothing is said about, so that the user does not forget it here. */
function Unsaid({ thread, talks, goToFinding }: Pick<Props, "thread" | "talks" | "goToFinding">) {
  const line = unsaidLine(thread, talks);
  if (!line) return null;
  const row = (finding: Finding, skipped: boolean) => (
    <Button
      key={finding.id}
      variant="ghost"
      size="sm"
      className="w-full justify-start font-normal"
      title="Show the finding"
      onClick={() => goToFinding(finding)}
    >
      <SeverityIcon severity={finding.severity} className={skipped ? "text-muted-foreground" : undefined} />
      <span className="min-w-0 flex-1 truncate text-left">{plainTitle(finding)}</span>
      {skipped && <span className="flex-none text-meta text-muted-foreground">Skipped</span>}
    </Button>
  );
  return (
    <Collapsible className="flex flex-col gap-1">
      <CollapsibleTrigger render={<Button variant="ghost" size="sm" className="group/unsaid -ml-2 self-start font-normal text-muted-foreground" />}>
        <ChevronRightIcon className="transition-transform group-aria-expanded/unsaid:rotate-90" /> {line}
      </CollapsibleTrigger>
      <CollapsibleContent className="flex flex-col">
        {unseenFindings(thread, talks).map((finding) => row(finding, false))}
        {dismissedFindings(thread.prereview).map((finding) => row(finding, true))}
      </CollapsibleContent>
    </Collapsible>
  );
}
