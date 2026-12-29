// A thread opened for a review: what its agent made of the change, if it was asked to, and the
// change in full. The conversation itself is not shown.

import { ArrowLeftIcon, ChevronDownIcon, FolderXIcon, InfoIcon, ListTreeIcon, LoaderCircleIcon, MessageCircleQuestionIcon, ScanSearchIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import type { ChangedFile, Thread, ThreadId, ThreadReview } from "../../api/protocol.gen";
import { moveAskDraft, useAskDraft } from "../../state/askDrafts";
import { arrangeNotes, opensByItself, talkState, talksOf } from "../../state/findingTalks";
import { tabsOf } from "../../state/openTabs";
import { isElsewhere, prereviewStatus } from "../../state/prereview";
import type { Standing } from "../../state/questionPlaces";
import { pathNow, reviewNow } from "../../state/renames";
import { commentIn, isDecided } from "../../state/reviewComments";
import { questionsOf } from "../../state/reviewQuestions";
import { outgoing, sendingNews } from "../../state/reviewSending";
import { NO_DETAIL, reviewKey, viewedCount } from "../../state/reviews";
import { REVIEWS_VIEW } from "../../state/startedReviews";
import { store, useApp } from "../../state/store";
import type { Timeline } from "../../state/timeline";
import { DiffStat, EmptyLine, EmptyState, PanelToggle, SectionHeading, StopButton, useChanges } from "../../ui/kit";
import type { ThreadContext } from "../../ui/registry";
import { ChangesDiff, type DiffHandle } from "../changes/ChangesDiff";
import { FileHeadActions } from "../changes/FileHeadActions";
import { ModelChip } from "../thread-controls/ModelSelect";
import { FindingsBar } from "./FindingsBar";
import { ApproveButton } from "./ApproveButton";
import { Branches, ChecksMark, OpenOutside, UpdateButton, shortCommit } from "./parts";
import { Prereview } from "./Prereview";
import { type CardComment, CommentDraft } from "./CommentDraft";
import { FindingCard } from "./findings";
import { QuestionCard } from "./QuestionCard";
import { ReadOnlyContext } from "./readOnly";
import { ReviewFiles } from "./ReviewFiles";
import { SendComments } from "./SendComments";
import { reviews, useReviews } from "./reader";
import { FindingTalk } from "./talk";
import { type Approval, useApproval } from "./useApproval";
import { type ReviewPane, useNotes } from "./useNotes";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";

/** Coming back to a review finds what was looked at in it. */
const left = new Map<ThreadId, ReviewPane>();

/** Until one is picked: the pre-review, if it was asked for by the time the review opened. */
function usePane(thread: Thread): [ReviewPane, (pane: ReviewPane) => void] {
  const [, redraw] = useReducer((count: number) => count + 1, 0);
  const { id } = thread;
  const pane = left.get(id) ?? (thread.prereview?.run ? "prereview" : "diff");
  const ready = thread.environment?.state === "ready";
  useEffect(() => {
    if (ready) left.set(id, pane);
  }, [ready, id, pane]);
  const show = useCallback(
    (next: ReviewPane) => {
      left.set(id, next);
      redraw();
    },
    [id],
  );
  return [pane, show];
}

export function ReviewScreen(context: ThreadContext) {
  const { thread, timeline } = context;
  const { review, environment } = thread;
  const [pane, show] = usePane(thread);
  const approval = useApproval(thread);
  const [sending, setSending] = useSendWindow(thread);
  if (!review) return null;
  const waits = thread.prereview?.run?.state.kind === "waiting";
  return (
    <div className="@container/review flex min-h-0 flex-1 flex-col">
      <Head context={context} review={review} show={show} approval={approval} send={() => setSending("asked")} />
      {environment?.state === "ready" ? (
        <Change
          key={review.head}
          thread={thread}
          review={review}
          timeline={timeline}
          pane={pane}
          show={show}
          approval={approval}
          sending={sending}
          setSending={setSending}
        />
      ) : environment?.state === "removed" ? (
        <FilesGone thread={thread} review={review} timeline={timeline} />
      ) : environment?.state === "failed" ? (
        <Failed thread={thread} review={review} timeline={timeline} />
      ) : environment?.cloning ? (
        <Cloning thread={thread} review={review} waits={waits} />
      ) : (
        <Middle>
          <p className="flex items-center justify-center gap-2 text-sm text-muted-foreground" role="status">
            <LoaderCircleIcon aria-hidden className="size-4 animate-spin" /> Getting the commits of {review.label}…
          </p>
          {waits && <p className="pt-1 text-center text-compact text-muted-foreground">The pre-review starts once they are there.</p>}
        </Middle>
      )}
    </div>
  );
}

/** Who opened the window that sends the comments: the user, or what came of the sending. */
type SendWindow = "asked" | "news" | null;

/** The window closes once all is sent, and opens again if something else came of it meanwhile. */
function useSendWindow(thread: Thread): [SendWindow, (open: SendWindow) => void] {
  const { id, review_submission: submission } = thread;
  const [open, setOpen] = useState<{ id: ThreadId; by: SendWindow } | null>(null);
  const seen = useRef<{ id: ThreadId; at: number } | null>(null);
  useEffect(() => {
    if (submission?.state.kind === "sending") seen.current = { id, at: submission.at };
    else if (submission && seen.current?.id === id && seen.current.at === submission.at) {
      seen.current = null;
      setOpen(sendingNews(thread, { label: "", service: "" }, false).length > 0 ? { id, by: "news" } : null);
    }
  }, [thread, id, submission]);
  return [open?.id === id ? open.by : null, useCallback((by) => setOpen({ id, by }), [id])];
}

function Cloning({ thread, review, waits }: { thread: Thread; review: ThreadReview; waits: boolean }) {
  return (
    <Middle>
      <div className="flex flex-col items-center gap-3">
        <p className="flex items-center justify-center gap-2 text-sm text-muted-foreground" role="status">
          <LoaderCircleIcon aria-hidden className="size-4 flex-none animate-spin" />
          <span className="min-w-0 wrap-anywhere">Cloning {review.repository}…</span>
          <StopButton labelled what="cloning" onStop={() => void store().stopClone(thread.id)} />
        </p>
        <p className="text-center text-compact text-muted-foreground">
          With its whole history, so a large repository takes a while. The next reviews of it use the same clone.
          {waits && " The pre-review starts once the files are there."}
        </p>
      </div>
    </Middle>
  );
}

/** What was said about a change outlives its files. */
function FilesGone({ thread, review, timeline }: { thread: Thread; review: ThreadReview; timeline: Timeline | undefined }) {
  const threads = useApp((state) => state.threads);
  const questions = useMemo(() => questionsOf(threads, thread.id), [threads, thread.id]);
  const talks = useMemo(() => talksOf(questions), [questions]);
  // Nothing is out of the way here: there is no code to clear.
  const rest = useMemo(
    () =>
      arrangeNotes({
        review: { ...thread, prereview: { ...thread.prereview, dismissed: [], hidden: false, hidden_severities: [], runs: 0 } },
        questions,
        peeked: null,
        asking: false,
      }).flatMap((note) => (note.kind === "question" || (note.kind === "finding" && note.gone) ? [note] : [])),
    [thread, questions],
  );
  const said = (finding: string | undefined, about: readonly Thread[]): CardComment => ({
    comment: commentIn(thread, finding, about),
    press: () => {},
    to: { target: null },
  });
  const kept = useKept();
  const scrolled = useRef(0);
  const { ended } = review;
  const why = ended ? `${review.label} was ${ended.state}, and its worktree was deleted.` : "Its worktree was deleted when the review was archived.";
  return (
    <ReadOnlyContext value={true}>
      <div className="relative min-h-0 flex-1">
        <Prereview
          thread={thread}
          review={review}
          timeline={timeline}
          scrolled={scrolled}
          {...NO_LINKS}
          talks={talks}
          commentOn={(finding) => said(finding.id, [])}
          talkIn={(finding) => {
            const about = talks.get(finding.id) ?? [];
            const { opened, open, memory } = kept(finding.id, about);
            const { comment, to } = said(finding.id, about);
            return about.length > 0 ? (
              <FindingTalk
                review={thread}
                finding={finding}
                questions={about}
                fold={{ opened, news: false, open }}
                comment={comment && isDecided(comment) && <CommentDraft review={thread} comment={comment} to={to} />}
                goneTo={null}
                memory={memory}
              />
            ) : null;
          }}
          lead={
            <p className="flex items-start gap-2 rounded-control border bg-muted/40 px-3 py-2 text-compact text-muted-foreground" role="status">
              <FolderXIcon aria-hidden className="mt-0.5 size-3.5 flex-none" />
              <span className="min-w-0">
                {why} What was found and asked is kept here{ended ? "" : "; to read the code, start the review again from the list"}.
              </span>
            </p>
          }
        >
          <section className="flex flex-col gap-2">
            <SectionHeading count={rest.length > 0 ? rest.length : undefined}>{`Your ${talks.size > 0 ? "other " : ""}questions${rest.some(({ kind }) => kind === "finding") ? " and comments" : ""}`}</SectionHeading>
            {rest.length === 0 && <EmptyLine>{talks.size > 0 ? "What you asked about the findings stands with them." : "You asked none."}</EmptyLine>}
            {rest.map(({ id, ...note }) => {
              const card = { review: thread, standing: nowhere, goneTo: null, skip: () => {}, ...kept(id, note.questions) };
              return note.kind === "question" ? (
                <QuestionCard key={id} {...card} questions={note.questions} gone={note.gone} said={said(note.gone?.id, note.questions)} />
              ) : (
                <FindingCard key={id} {...card} finding={note.finding} questions={note.questions} gone said={said(id, [])} skipped={false} news={false} ask={() => {}} />
              );
            })}
          </section>
        </Prereview>
      </div>
    </ReadOnlyContext>
  );
}

const nowhere: Standing = { at: "lead", outdated: false };
/** There is no diff to go to. */
const NO_LINKS = {
  goToFinding: () => {},
  skip: () => {},
  standingIn: () => nowhere,
  goToTalk: () => {},
  goneTo: null,
  jump: () => {},
};

/** What is unfolded of the conversations. */
function useKept() {
  const [unfolded, setUnfolded] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [memory] = useState(() => new Map<string, unknown>());
  return (id: string, questions: readonly Thread[]) => ({
    opened: unfolded.get(id) ?? opensByItself(talkState(questions)),
    open: (on: boolean) => setUnfolded((before) => new Map(before).set(id, on)),
    memory,
  });
}

function Middle({ children }: { children: ReactNode }) {
  return <div className="mx-auto w-full max-w-2xl px-6 py-10 narrow:px-gutter">{children}</div>;
}

/** What the server says of it now; the change itself stays at its commit until it is updated. */
function useNowOnServer({ plugin, id, head }: ThreadReview) {
  const connected = useApp((state) => state.daemon.status === "connected");
  const asked = useRef<string | null>(null);
  useEffect(() => {
    if (!connected) return;
    // An update looked at the server itself, so what was read before it is out of date.
    const again = asked.current !== null && asked.current !== head;
    asked.current = head;
    void reviews.open({ plugin, id }, null, again);
  }, [connected, plugin, id, head]);
  return (useReviews().details.get(reviewKey({ plugin, id })) ?? NO_DETAIL).result?.review;
}

function Head(props: {
  context: ThreadContext;
  review: ThreadReview;
  show: (pane: ReviewPane) => void;
  approval: Approval;
  /** Opens the window with the comments. */
  send: () => void;
}) {
  const { context, review, show, approval, send } = props;
  const { thread } = context;
  const threadId: ThreadId = thread.id;
  const panel = useApp((state) => (tabsOf(state.threadTabs, threadId).open.length > 0 ? store().panelShown() : null));
  const now = useNowOnServer(review);
  const source = useApp((state) => state.allPlugins.find((info) => info.id === review.plugin)?.review_source);
  const service = source?.name;
  const moved = now && now.state === "open" && now.head !== review.head && thread.environment?.state === "ready";
  return (
    <>
      {/* One line, or two where the buttons would leave the title no room. */}
      <header className="flex min-h-header flex-none items-center gap-x-3 gap-y-1 border-b py-2 pr-3 pl-2 @max-[899px]/review:flex-wrap">
        <Button variant="ghost" size="sm" className="flex-none" onClick={() => store().openView(REVIEWS_VIEW)}>
          <ArrowLeftIcon /> Reviews
        </Button>
        <div className="min-w-0 flex-1 basis-60">
          <h1 className="truncate text-sm font-semibold" title={review.title}>
            {review.title}
          </h1>
          <p className="flex min-w-0 items-center gap-x-1.5 text-meta text-muted-foreground">
            <span className="truncate" title={review.repository}>{[review.label, review.repository, review.author].join(" · ")}</span>
            {now?.summary.checks && (
              <>
                <span aria-hidden>·</span>
                <ChecksMark checks={now.summary.checks} />
              </>
            )}
            {now && now.state !== "open" && <Badge variant="secondary">{now.state}</Badge>}
          </p>
        </div>
        <span className="min-w-0 max-w-2/5 @max-[1279px]/review:hidden">
          <Branches source={review.source_branch} target={review.target_branch} />
        </span>
        <div className="contents @max-[899px]/review:flex @max-[899px]/review:w-full @max-[899px]/review:items-center @max-[899px]/review:gap-2">
          {thread.environment?.state === "ready" && (
            <>
              <span className="flex min-w-0 items-center gap-1 @max-[559px]/review:**:data-[slot=choice-label]:hidden">
                <ModelChip {...context} />
              </span>
              <Button
                variant="outline"
                size="sm"
                className="@max-[899px]/review:ml-auto"
                title="Ask about the whole change"
                onClick={() => {
                  show("diff");
                  moveAskDraft(threadId, null, true);
                }}
              >
                <MessageCircleQuestionIcon />
                <span className="@max-[1279px]/review:sr-only">Ask about the whole change</span>
              </Button>
              <ApproveButton key={review.head} thread={thread} review={review} approval={approval} service={service ?? review.plugin} />
              {source?.submits && <SendButton thread={thread} send={send} />}
            </>
          )}
          <OpenOutside url={review.url} name={service} />
          {panel !== null && <PanelToggle open={panel} />}
        </div>
      </header>
      {moved && <NewCommits key={review.head} threadId={threadId} review={review} />}
    </>
  );
}

/** Nothing while there is nothing to send. */
function SendButton({ thread, send }: { thread: Thread; send: () => void }) {
  const threads = useApp((state) => state.threads);
  const count = outgoing(thread, threads).ready.length;
  const sending = thread.review_submission?.state.kind === "sending";
  if (count === 0 && !sending) return null;
  return (
    <Button size="sm" onClick={send} aria-label={sending ? "Sending the comments" : `Send comments: ${count}`}>
      {sending ? (
        <>
          <LoaderCircleIcon className="animate-spin" /> Sending…
        </>
      ) : (
        <span>
          Send<span className="@max-[559px]/review:hidden"> comments</span> · {count}
        </span>
      )}
    </Button>
  );
}

function NewCommits({ threadId, review }: { threadId: ThreadId; review: ThreadReview }) {
  return (
    <div className="flex flex-none flex-wrap items-center gap-x-2 gap-y-1 border-b bg-muted px-4 py-1.5 text-compact text-muted-foreground" role="status">
      <InfoIcon aria-hidden className="size-3.5 flex-none" />
      <span className="min-w-0">
        {review.label} has newer commits than the one shown, <code>{shortCommit(review.head)}</code>.
      </span>
      <UpdateButton threadId={threadId} />
    </div>
  );
}

/** Without the words of the timeline before it: the title says what failed. */
function failureOf(notice: string): string {
  const text = notice.replace(/^(Environment failed|cannot prepare the working directory): /, "");
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
}

function Failed({ thread, review, timeline }: { thread: Thread; review: ThreadReview; timeline: Timeline | undefined }) {
  const [trying, setTrying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const said = timeline?.entries.findLast((entry) => entry.kind === "notice" && entry.level === "error");
  const [what, ...details] = (error ?? (said?.kind === "notice" ? failureOf(said.text) : "")).split("\n");
  const retry = async () => {
    setTrying(true);
    setError(null);
    const answer = await store().startReview({
      plugin: review.plugin,
      id: review.id,
      provider: thread.provider,
      model: thread.model,
      effort: thread.effort,
      prereview: thread.prereview?.run?.state.kind === "waiting",
    });
    setTrying(false);
    if ("error" in answer) setError(answer.error);
  };
  return (
    <Middle>
      <EmptyState icon={TriangleAlertIcon} title={`${review.label} could not be opened`}>
        <span className="flex flex-col items-center gap-3">
          <span className="wrap-anywhere">{what}</span>
          {details.length > 0 && (
            <span className="flex w-full flex-col gap-1.5 rounded-control bg-muted px-3 py-2 text-left text-compact">
              {details.map((line, index) => (
                <span key={index} className="wrap-anywhere">
                  {line}
                </span>
              ))}
            </span>
          )}
          <Button variant="outline" size="sm" disabled={trying} onClick={() => void retry()}>
            {trying ? "Trying…" : "Try again"}
          </Button>
        </span>
      </EmptyState>
    </Middle>
  );
}

function Change(props: {
  thread: Thread;
  review: ThreadReview;
  timeline: Timeline | undefined;
  pane: ReviewPane;
  show: (pane: ReviewPane) => void;
  approval: Approval;
  sending: SendWindow;
  setSending: (open: SendWindow) => void;
}) {
  const { review, timeline, pane, show, approval, sending, setSending } = props;
  const { reader, state, changes, error, loading, totals } = useChanges(props.thread);
  const thread = useMemo(() => reviewNow(changes?.files ?? [], props.thread), [changes, props.thread]);
  const viewed = useMemo(() => new Set(review.viewed), [review.viewed]);
  const diff = useRef<DiffHandle>(null);
  const [current, setCurrent] = useState<string | null>(null);
  const [listed, setListed] = useState(false);
  const scrolled = useRef(0);
  const { notes, select, lead, questions, standings, go, links, steps, destination } = useNotes({ thread, reader, state, diff, show });
  // The field for the whole change opens over the diff, wherever that was scrolled to.
  const wide = useAskDraft(thread.id)?.place === null;
  useEffect(() => {
    if (wide) diff.current?.top();
  }, [wide]);
  const files = changes?.files ?? [];
  const count = changes?.files.length;
  useEffect(() => {
    if (count !== undefined) store().noteReviewSize(thread.id, { head: review.head, files: count });
  }, [thread.id, review.head, count]);
  const mark = useCallback(
    (path: string, on: boolean) => {
      diff.current?.fold(path, on);
      void store().setViewed(thread.id, path, on);
    },
    [thread.id],
  );
  const actions = (path: string, changed: ChangedFile | undefined) => (
    <>
      <FileHeadActions thread={thread} path={path} changed={changed} diffTab={false} />
      <label className="flex cursor-pointer items-center gap-1.5 px-1.5 text-meta text-muted-foreground select-none">
        <Checkbox checked={viewed.has(path)} onCheckedChange={(on) => mark(path, on)} />
        Viewed
      </label>
    </>
  );

  if (error && !changes) {
    return (
      <Middle>
        <EmptyState icon={TriangleAlertIcon} title="The change could not be read">
          {error}
        </EmptyState>
      </Middle>
    );
  }
  if (!changes) {
    return (
      <Middle>
        <p className="text-center text-sm text-muted-foreground" role="status">
          {loading ? "Reading the change…" : ""}
        </p>
      </Middle>
    );
  }
  const tree = (leave: () => void) => (
    <ReviewFiles
      thread={thread}
      prereview={pane === "prereview"}
      openPrereview={() => {
        leave();
        show("prereview");
      }}
      files={files}
      current={pane === "diff" ? current : null}
      viewed={viewed}
      open={(path) => {
        leave();
        jump(path);
      }}
      questions={questions}
      standings={standings}
      goTo={(question) => {
        leave();
        go(question);
      }}
      goToFinding={(finding) => {
        leave();
        links.goToFinding(finding);
      }}
    />
  );
  const jump = (path: string) => {
    show("diff");
    diff.current?.jump(pathNow(files, path));
  };
  return (
    <div className="flex min-h-0 flex-1">
      <nav aria-label="Changed files" className="hidden w-64 flex-none flex-col border-r bg-muted @min-[760px]/review:flex @min-[1100px]/review:w-72">
        {tree(() => {})}
      </nav>
      <SendComments
        open={sending !== null}
        asked={sending === "asked"}
        close={() => setSending(null)}
        thread={thread}
        review={review}
        approval={approval}
        to={destination}
        talks={links.talks}
        goToFinding={(finding) => {
          setSending(null);
          if (isElsewhere(finding)) show("prereview");
          else links.goToFinding(finding);
        }}
      />
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Beside a narrow diff there is no room for the tree: it opens over it. */}
        <div className="flex flex-none items-center gap-2 border-b px-3 py-1.5 @min-[760px]/review:hidden">
          <Popover open={listed} onOpenChange={setListed}>
            <PopoverTrigger render={<Button variant="outline" size="sm" />}>
              <ListTreeIcon className="text-muted-foreground" />
              {viewedCount(files, viewed)} of {files.length} viewed
              <ChevronDownIcon />
            </PopoverTrigger>
            <PopoverContent align="start" className="flex h-[min(480px,60vh)] w-80 max-w-[calc(100vw-2rem)] flex-col gap-0 p-0">
              {tree(() => setListed(false))}
            </PopoverContent>
          </Popover>
          <span className="text-meta @max-[439px]/review:hidden">
            <DiffStat {...totals} />
          </span>
          <Button
            variant={pane === "prereview" ? "secondary" : "ghost"}
            size="sm"
            className="ml-auto min-w-0 shrink"
            aria-pressed={pane === "prereview"}
            onClick={() => show(pane === "prereview" ? "diff" : "prereview")}
          >
            <ScanSearchIcon className="text-muted-foreground" />
            <span className="truncate">Pre-review · {prereviewStatus(thread)}</span>
          </Button>
        </div>
        <div className="relative flex min-h-0 flex-1 flex-col">
          {/* Hidden, not gone: it keeps what was read, unfolded and scrolled to. */}
          <div className={cn("flex min-h-0 flex-1 flex-col", pane !== "diff" && "invisible")}>
            <ChangesDiff
              thread={thread}
              reader={reader}
              state={state}
              review={notes}
              select={select}
              folded={viewed}
              fileActions={actions}
              inset={12}
              handle={diff}
              onCurrent={setCurrent}
              bar={(_, view) => <FindingsBar thread={thread} {...steps} view={view} openPrereview={() => show("prereview")} />}
              lead={
                <div className="flex max-w-2xl flex-col gap-2 empty:hidden">
                  {files.length === 0 && <p className="hint">This change has no files.</p>}
                  {lead}
                </div>
              }
            />
          </div>
          {pane === "prereview" && <Prereview thread={thread} review={review} timeline={timeline} scrolled={scrolled} jump={jump} {...links} />}
        </div>
      </div>
    </div>
  );
}
