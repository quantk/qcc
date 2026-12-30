// The two conversations of a thread, one in sight at a time: what is said on the code host, which
// everybody reads, and the one with the agent, which only the user does. What goes on in the other
// one is told on its tab.

import { BotIcon, CircleAlertIcon, MessageCircleQuestionIcon, MessageSquareTextIcon, PencilIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import type { ReviewComment, Thread } from "../../api/protocol.gen";
import { talkDraft, talkKey, useTalkDraft } from "../../state/askDrafts";
import { type Destination, aboutOf, sentText, wentTo, writingState } from "../../state/reviewComments";
import { questionState } from "../../state/reviewQuestions";
import { talkState } from "../../state/reviewTalks";
import { type ReviewThread, type ThreadTab, answersTo, messagesHere, messagesThere } from "../../state/reviewThreads";
import { store, useApp } from "../../state/store";
import { showTab } from "../../state/threadTabs";
import { Markdown, Spinner, StatusDot } from "../../ui/kit";
import { relativeTime } from "../../util/format";
import { useNow } from "../../util/useNow";
import { useAskMode } from "./AskField";
import { AuthorField, STAY, authorKey } from "./AuthorField";
import { Out, OutsideLink, saveText } from "./CommentDraft";
import { TalkMenu } from "./cardActions";
import { Said } from "./said";
import { useReadOnly } from "./readOnly";
import { Conversation, StopTalk, TalkField } from "./talk";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsSegment, TabsSegments } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";

type Props = {
  review: Thread;
  thread: ReviewThread;
  /** The code host, as the user knows it. */
  service: string;
  tab: ThreadTab;
  /** Why nothing can be said there now. */
  blocked: string | undefined;
  to: (comment: ReviewComment | undefined) => Destination;
  discard: (comment: string) => void;
  goneTo: string | null;
  memory: Map<string, unknown>;
};

export function ThreadTabs(props: Props) {
  const { review, thread, service, tab } = props;
  const { discussion, sent, questions } = thread;
  const posted = sent[0]?.state.kind === "sent" ? sent[0].state.posted.url : undefined;
  const url = discussion?.discussion.notes[0]?.url || posted;
  return (
    <Tabs value={tab} onValueChange={(next: ThreadTab) => showTab(review.id, thread.id, next)} className="min-w-0 gap-2">
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
        <TabsSegments activateOnFocus aria-label="Who the conversation is with">
          <HostTab review={review} thread={thread} service={service} />
          <AgentTab review={review} thread={thread} />
        </TabsSegments>
        <span className="ml-auto flex items-center gap-1.5">
          {tab === "host" ? (
            url && <OutsideLink url={url} label="Open" />
          ) : (
            <>
              <StopTalk questions={questions} />
              <TalkMenu questions={questions} />
            </>
          )}
        </span>
      </div>
      <TabsContent value="host" className="flex min-w-0 flex-col gap-2 rounded-control border bg-background px-3 py-2">
        <Host {...props} />
      </TabsContent>
      <TabsContent value="agent" className="flex min-w-0 flex-col gap-2 rounded-control border px-3 py-2">
        <Agent {...props} />
      </TabsContent>
    </Tabs>
  );
}

const icon = "size-3.5 flex-none";

function Sign({ says, children }: { says: string; children: ReactNode }) {
  return (
    <span role="img" aria-label={says} title={says} className="inline-flex flex-none items-center">
      {children}
    </span>
  );
}

const Working = ({ says }: { says: string }) => (
  <Sign says={says}>
    <Spinner className="size-3 text-primary" />
  </Sign>
);
const Asks = () => (
  <Sign says="The agent waits for your answer">
    <MessageCircleQuestionIcon aria-hidden className={cn(icon, "text-info")} />
  </Sign>
);
const Trouble = ({ says, unsure = false }: { says: string; unsure?: boolean }) => (
  <Sign says={says}>
    <CircleAlertIcon aria-hidden className={cn(icon, unsure ? "text-warning" : "text-destructive")} />
  </Sign>
);
const Unsent = ({ says }: { says: string }) => (
  <Sign says={says}>
    <PencilIcon aria-hidden className={cn(icon, "text-primary")} />
  </Sign>
);

const isTypedIn = ({ text, entered }: { text: string; entered?: boolean }): boolean => entered === true && text.trim() !== "";

function HostTab({ review, thread, service }: Pick<Props, "review" | "thread" | "service">) {
  const { drafts, newsIn } = thread;
  const agents = useApp((state) => state.threads);
  const typed = isTypedIn(useTalkDraft(authorKey(review.id, thread.id)));
  const count = messagesThere(thread);
  const readOnly = useReadOnly();
  return (
    <TabsSegment value="host" title={`Everyone sees it in ${service}`}>
      <MessageSquareTextIcon aria-hidden />
      {service}
      {count > 0 && <span className="tabular-nums">{count}</span>}
      {(typed || drafts.some(({ text, state }) => text && state.kind === "draft")) && <Unsent says="A draft that is not sent" />}
      {!readOnly && drafts.map((draft) => <DraftSign key={draft.id} draft={draft} writer={draft.writer ? agents[draft.writer] : undefined} />)}
      {newsIn.host && <StatusDot tone="waiting" title="Something new since you looked" />}
    </TabsSegment>
  );
}

function DraftSign({ draft, writer }: { draft: ReviewComment; writer: Thread | undefined }) {
  const { state, problem } = draft;
  if (state.kind === "sending") return <Working says="It is being sent" />;
  if (state.kind === "unsure") return <Trouble unsure says="The comment may not have arrived" />;
  switch (writingState(draft, writer)) {
    case "waiting":
      return <Asks />;
    case "failed":
      return <Trouble says="The agent did not write it" />;
    case null:
      return problem ? <Trouble says="The comment was not sent" /> : null;
    default:
      return <Working says="The agent is writing" />;
  }
}

function AgentTab({ review, thread }: Pick<Props, "review" | "thread">) {
  const { questions, newsIn } = thread;
  const { text } = useTalkDraft(talkKey(review.id, thread.id));
  const count = messagesHere(questions);
  const readOnly = useReadOnly();
  const state = readOnly ? null : talkState(questions);
  return (
    <TabsSegment value="agent" title="Only you and the agent see it">
      <BotIcon aria-hidden />
      Agent
      {count > 0 && <span className="tabular-nums">{count}</span>}
      {text.trim() !== "" && <Unsent says="A question that is not asked yet" />}
      {(state === "working" || state === "limited") && <Working says={state === "limited" ? "The agent waits for the usage limit to reset" : "The agent is working"} />}
      {state === "waiting" && <Asks />}
      {state === "failed" && <Trouble says="The agent failed" />}
      {newsIn.agent && <StatusDot tone="waiting" title="Something new since you looked" />}
    </TabsSegment>
  );
}

const Quiet = ({ children }: { children: ReactNode }) => <p className="text-compact text-muted-foreground">{children}</p>;

/** What is on the code host, and what is about to be. */
function Host({ review, thread, service, blocked, to, discard }: Props) {
  const now = useNow(30_000);
  const readOnly = useReadOnly();
  const { discussion, sent, drafts, status } = thread;
  const notes = discussion?.discussion.notes ?? [];
  const label = review.review?.label ?? "the change";
  const all = review.review_comments ?? [];
  const isHere = ({ state }: ReviewComment) => state.kind === "sent" && state.posted.discussion != null && state.posted.discussion === discussion?.discussion.id;
  const went = [...sent, ...all.filter(isHere)].map((comment) => wentTo(comment, label)).find((note) => note !== null);
  const time = (at: number) => <time title={new Date(at).toLocaleString()}>{relativeTime(at, now)}</time>;
  const answers = answersTo(thread);
  const name = answers ? `Reply to ${answers}` : discussion ? "Reply" : "Comment to the author";
  const closed = status === "closed";
  const mayWrite = !readOnly && !closed && !blocked;
  const out = drafts.filter(({ state }) => state.kind !== "draft");
  const unsent = drafts.filter(({ state }) => state.kind === "draft");
  const isDone = sent.length > 0 && !discussion;
  const mayReply = discussion?.discussion.may_reply !== false;
  const aside = all.findLast((one) => !one.wanted && one.state.kind === "draft" && one.text && isAbout(one, thread));
  // The first is typed over, whether it is kept yet or not, so its field stays as it becomes a draft.
  const [first, ...rest] = unsent;
  const fields = first || (out.length === 0 && !isDone && mayReply) ? [first, ...rest] : [];
  const nothing = notes.length === 0 && sent.length === 0 && drafts.length === 0;
  const why = readOnly || closed ? undefined : (blocked ?? (mayReply || first ? undefined : `${service} takes no answer here from you`));
  return (
    <>
      {notes.map((note) => (
        <Said key={note.id} name={note.mine ? "You" : note.author} aside={time(note.at)}>
          <Markdown text={note.text} />
        </Said>
      ))}
      {sent.map((comment) => (
        <Said key={comment.id} name="You" aside={comment.state.kind === "sent" && time(comment.state.at)}>
          <Markdown text={sentText(comment)} />
        </Said>
      ))}
      {went && <Quiet>{went}</Quiet>}
      {out.map((comment) =>
        comment.state.kind === "sending" || comment.state.kind === "unsure" ? (
          <section key={comment.id} aria-label={name} className="flex min-w-0 flex-col gap-1.5 rounded-control border bg-card px-2.5 py-2 text-sm">
            <Out review={review} comment={comment} state={comment.state} name={name} />
          </section>
        ) : null,
      )}
      {mayWrite
        ? fields.map((comment, index) => (
            <AuthorField
              key={index}
              review={review}
              thread={thread}
              comment={comment}
              aside={comment ? undefined : aside}
              to={to(comment)}
              service={service}
              answers={answers}
              fieldKey={index === 0 ? authorKey(review.id, thread.id) : authorKey(review.id, comment!.id)}
              discard={discard}
            />
          ))
        : unsent.map((comment) => (
            <section key={comment.id} aria-label={name} className="flex min-w-0 flex-col gap-1 rounded-control border bg-card px-2.5 py-2 text-sm">
              <Quiet>
                {name} · draft, not sent{closed && !readOnly && ". Open the thread again to change it"}
              </Quiet>
              {comment.text && <Markdown text={comment.text} />}
              {!readOnly && (
                <Button variant="ghost" size="xs" className="-ml-2 self-start text-muted-foreground" onClick={() => discard(comment.id)}>
                  Discard the draft
                </Button>
              )}
            </section>
          ))}
      {why && <Quiet>{why}</Quiet>}
      {nothing && !mayWrite && !why && <Quiet>Nothing was said in {service}.</Quiet>}
    </>
  );
}

const isAbout = (comment: ReviewComment, { about }: ReviewThread): boolean => JSON.stringify(aboutOf(comment)) === JSON.stringify(about);

/** The conversation with the agent, and what the next word in it is about. */
function Agent({ review, thread, blocked, goneTo, memory }: Props) {
  const readOnly = useReadOnly();
  // The questions of an archived review are archived threads.
  const pending = useApp((state) => state.archivePending && readOnly);
  const { finding, questions, place, discussion, own, status } = thread;
  const about = discussion ? { discussion: discussion.discussion.id } : own ? { comment: own.id } : { finding: finding?.id };
  const mayAsk = !readOnly && status !== "closed";
  const mayPass = mayAsk && !blocked && (discussion ? discussion.discussion.may_reply : thread.sent.length === 0);
  return (
    <>
      <Conversation review={review} questions={questions} goneTo={goneTo} memory={memory} pass={mayPass && <PassOn review={review} thread={thread} />} />
      {questions.length === 0 && !mayAsk && <Quiet>{pending ? "Loading archived threads…" : "Nothing was asked here."}</Quiet>}
      {mayAsk && <TalkField review={review} fieldKey={talkKey(review.id, thread.id)} about={about} place={place} latest={questions.at(-1)} />}
    </>
  );
}

/** Has the agent make a draft for the author of its last answer. */
function PassOn({ review, thread }: Pick<Props, "review" | "thread">) {
  const { questions, drafts, discussion, about } = thread;
  const [passing, setPassing] = useState(false);
  const draft = drafts[0];
  const writer = useApp((state) => (draft?.writer ? state.threads[draft.writer] : undefined));
  const { problem } = useAskMode(review);
  const last = questions.at(-1);
  if (!last || questionState(last) !== "answered" || problem) return null;
  const writing = draft ? writingState(draft, writer) : null;
  const busy = (writing !== null && writing !== "failed") || (draft !== undefined && draft.state.kind !== "draft");
  const answers = answersTo(thread);
  const name = answers ? `Reply to ${answers} with this` : discussion ? "Reply with this" : "Comment to the author with this";
  const pass = async () => {
    setPassing(true);
    const key = authorKey(review.id, thread.id);
    const of = draft ? aboutOf(draft) : about;
    // What is typed there is kept too, to be taken back.
    if (talkDraft(key).entered) await saveText(key, { review: review.id, comment: draft, about: of });
    const refused = talkDraft(key).error ?? (await store().draftComment({ thread_id: review.id, about: of, answer: last.id }));
    if (refused) store().showError(refused);
    else showTab(review.id, thread.id, "host");
    setPassing(false);
  };
  return (
    <Button variant="outline" size="xs" className="touch-hit mt-0.5 self-start" title={busy ? "The comment is being written or sent" : "The agent makes a draft of it. Nothing is sent"} disabled={busy || passing} {...STAY} onClick={() => void pass()}>
      <MessageSquareTextIcon /> {name}
    </Button>
  );
}
