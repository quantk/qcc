// A thread opened for a review: what its agent made of the change, if it was asked to, and the
// change in full. The conversation itself is not shown.

import { ArrowLeftIcon, ChevronDownIcon, FolderXIcon, InfoIcon, ListTreeIcon, LoaderCircleIcon, MessageCircleQuestionIcon, SquareStackIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import type { ChangedFile, Thread, ThreadId, ThreadReview } from "../../api/protocol.gen";
import { moveAskDraft } from "../../state/askDrafts";
import { tabsOf } from "../../state/openTabs";
import { type ChangesState, totals as totalsOf } from "../../state/changes";
import { pathNow, reviewNow } from "../../state/renames";
import { NO_DETAIL, reviewKey, viewedCount } from "../../state/reviews";
import { outgoing, sendingNews } from "../../state/reviewSending";
import { reviewStatus } from "../../state/reviewThreads";
import { newLine, reviewedAt } from "../../state/sinceReview";
import { REVIEWS_VIEW } from "../../state/startedReviews";
import { store, useApp } from "../../state/store";
import type { Timeline } from "../../state/timeline";
import { DiffStat, EmptyState, PanelToggle, StopButton, useChanges, useChangesSince } from "../../ui/kit";
import type { ThreadContext } from "../../ui/registry";
import { sentence } from "../../util/format";
import { ChangesDiff, type DiffHandle } from "../changes/ChangesDiff";
import { FileHeadActions } from "../changes/FileHeadActions";
import { ModelChip } from "../thread-controls/ModelSelect";
import { ApproveButton } from "./ApproveButton";
import { Branches, ChecksMark, Choices, OpenOutside, UpdateButton, shortCommit } from "./parts";
import { ReadOnlyContext } from "./readOnly";
import { reviews, useReviews } from "./reader";
import { ReviewFiles } from "./ReviewFiles";
import { ReviewPage } from "./ReviewPage";
import { SendComments } from "./SendComments";
import { ThreadsBar } from "./ThreadsBar";
import { type Approval, useApproval } from "./useApproval";
import { type ReviewPane, useThreads } from "./useThreads";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";

/** Coming back to a review finds what was looked at in it. */
const left = new Map<ThreadId, ReviewPane>();

function usePane({ id }: Thread): [ReviewPane, (pane: ReviewPane) => void] {
  const [, redraw] = useReducer((count: number) => count + 1, 0);
  const show = useCallback(
    (next: ReviewPane) => {
      left.set(id, next);
      redraw();
    },
    [id],
  );
  return [left.get(id) ?? "review", show];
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
  const threads = useThreads({ thread, pane: "review", show: () => {} });
  const scrolled = useRef(0);
  const { ended } = review;
  const why = ended ? `${review.label} was ${ended.state}, and its worktree was deleted.` : "Its worktree was deleted when the review was archived.";
  return (
    <ReadOnlyContext value={true}>
      <div className="relative min-h-0 flex-1">
        <ReviewPage
          thread={thread}
          review={review}
          timeline={timeline}
          scrolled={scrolled}
          jump={() => {}}
          {...threads}
          lead={
            <p className="flex items-start gap-2 rounded-control border bg-muted/40 px-3 py-2 text-compact text-muted-foreground" role="status">
              <FolderXIcon aria-hidden className="mt-0.5 size-3.5 flex-none" />
              <span className="min-w-0">
                {why} What was said is kept here as it was then{ended ? "" : "; to read the code, start the review again from the list"}.
              </span>
            </p>
          }
        />
      </div>
    </ReadOnlyContext>
  );
}

function Middle({ children }: { children: ReactNode }) {
  return <div className="mx-auto w-full max-w-2xl px-6 py-10 narrow:px-gutter">{children}</div>;
}

/** What the server says of it now; the change itself stays at its commit until it is updated. */
function useNowOnServer(threadId: ThreadId, { plugin, id, head }: ThreadReview) {
  const connected = useApp((state) => state.daemon.status === "connected");
  const asked = useRef<string | null>(null);
  useEffect(() => {
    if (!connected) return;
    // An update looked at the server itself, so what was read before it is out of date.
    const again = asked.current !== null && asked.current !== head;
    asked.current = head;
    void reviews.open({ plugin, id }, null, again);
  }, [connected, plugin, id, head]);
  const now = (useReviews().details.get(reviewKey({ plugin, id })) ?? NO_DETAIL).result?.review;
  // The discussions are read more often than this, and tell when there are new commits.
  const latest = useApp((state) => state.discussions[threadId]?.head);
  const told = useRef<string | null>(null);
  useEffect(() => {
    if (!connected || !latest || !now || latest === now.head || latest === told.current) return;
    told.current = latest;
    void reviews.open({ plugin, id }, null, true);
  }, [connected, plugin, id, latest, now]);
  return now;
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
  const now = useNowOnServer(threadId, review);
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
                title="Ask the agent about the whole change, or comment on it to the author"
                onClick={() => {
                  show("review");
                  moveAskDraft(threadId, null, true);
                }}
              >
                <MessageCircleQuestionIcon />
                <span className="@max-[1279px]/review:sr-only">Ask or comment</span>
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

/** What the diff shows of a review at that commit, and since when things are new there. */
type Part = { head: string; at: ReturnType<typeof reviewedAt>; since: boolean };

/** Kept until new commits come: a comment sent meanwhile is no reason to take the diff away from under it. */
const parts = new Map<ThreadId, Part>();

function partOf({ id }: Thread, review: ThreadReview): Part {
  const known = parts.get(id);
  if (known?.head === review.head) return known;
  const part = { head: review.head, at: reviewedAt(review), since: false };
  parts.set(id, part);
  return part;
}

/** Over the diff: only what is new since the user last reviewed it, or all of it. */
function PartBar(props: { at: NonNullable<Part["at"]>; state: ChangesState; review: ThreadReview; since: boolean; pick: (since: boolean) => void }) {
  const { at, state, review, since, pick } = props;
  const { changes, error } = state;
  const commit = shortCommit(at.commit);
  if (!changes) {
    if (!error) return null;
    return (
      <p className="flex-none border-b px-3 py-1.5 text-compact text-muted-foreground wrap-anywhere" role="status">
        What is new since your review at <code>{commit}</code> cannot be shown: {sentence(error)}
      </p>
    );
  }
  if (changes.files.length === 0) return null;
  const { mixed = [] } = changes;
  return (
    <div className="flex flex-none flex-wrap items-center gap-x-3 gap-y-1 border-b px-3 py-1.5">
      <Choices
        label="Which changes"
        value={since ? "since" : "all"}
        choices={[
          {
            value: "since",
            label: "Since your review",
            tip: `What the author changed since ${commit}, ${at.how === "said" ? "where you last commented or approved" : "where you began the review"}. What came from ${review.target_branch} is left out`,
          },
          { value: "all", label: "All changes" },
        ]}
        pick={(part) => pick(part === "since")}
      />
      <span className="min-w-0 text-compact text-muted-foreground">
        {newLine(changes)}
        {mixed.length > 0 && (
          <span className="text-warning" title={mixed.join("\n")}>
            {" · "}
            {mixed.length === changes.files.length ? "all" : mixed.length} may show changes from {review.target_branch} too
          </span>
        )}
      </span>
    </div>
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
  const part = partOf(thread, review);
  const [wantsNew, setWantsNew] = useState(part.since);
  const news = useChangesSince(props.thread, part.at?.commit ?? null);
  const since = wantsNew && news?.state.changes?.files.length ? news : null;
  const pickPart = useCallback(
    (since: boolean) => {
      part.since = since;
      setWantsNew(since);
    },
    [part],
  );
  // To be done once the diff has the whole change.
  const then = useRef<(() => void) | null>(null);
  const showWhole = useCallback(
    (next: () => void) => {
      then.current = next;
      pickPart(false);
    },
    [pickPart],
  );
  useEffect(() => {
    if (since) return;
    then.current?.();
    then.current = null;
  }, [since]);
  const code = useMemo(() => ({ reader, state, diff, since, showWhole }), [reader, state, since, showWhole]);
  const threads = useThreads({ thread, code, pane, show });
  const { list, notes, select, go, steps, destination } = threads;
  const files = since?.state.changes?.files ?? changes?.files ?? [];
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
      onPage={pane === "review"}
      openPage={() => {
        leave();
        show("review");
      }}
      files={files}
      current={pane === "diff" ? current : null}
      viewed={viewed}
      open={(path) => {
        leave();
        jump(path);
      }}
      threads={list}
      isShown={threads.isShown}
      goTo={(id) => {
        leave();
        go(id);
      }}
    />
  );
  const jump = (path: string) => {
    show("diff");
    const go = () => diff.current?.jump(pathNow(changes.files, path));
    if (since && !files.some((file) => file.path === pathNow(changes.files, path))) showWhole(go);
    else go();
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
        threads={list.map((one) => one.thread)}
        goTo={(id) => {
          setSending(null);
          go(id);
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
            <DiffStat {...(since ? totalsOf(since.state.changes) : totals)} />
          </span>
          <Button
            variant={pane === "review" ? "secondary" : "ghost"}
            size="sm"
            className="ml-auto min-w-0 shrink"
            aria-pressed={pane === "review"}
            onClick={() => show(pane === "review" ? "diff" : "review")}
          >
            <SquareStackIcon className="text-muted-foreground" />
            <span className="truncate">{["Review", reviewStatus(thread, list.map((one) => one.thread))].filter(Boolean).join(" · ")}</span>
          </Button>
        </div>
        <div className="relative flex min-h-0 flex-1 flex-col">
          {/* Hidden, not gone: it keeps what was read, unfolded and scrolled to. */}
          <div className={cn("flex min-h-0 flex-1 flex-col", pane !== "diff" && "invisible")}>
            <ChangesDiff
              key={since ? "since" : "all"}
              thread={thread}
              reader={since?.reader ?? reader}
              state={since?.state ?? state}
              review={notes}
              select={select}
              folded={viewed}
              fileActions={actions}
              inset={12}
              handle={diff}
              onCurrent={setCurrent}
              bar={(_, view) => (
                <>
                  {part.at && news && <PartBar at={part.at} state={news.state} review={review} since={since !== null} pick={pickPart} />}
                  <ThreadsBar thread={thread} {...steps} view={view} partial={since !== null} openReview={() => show("review")} />
                </>
              )}
              lead={files.length === 0 && <p className="hint">This change has no files.</p>}
            />
          </div>
          {pane === "review" && <ReviewPage thread={thread} review={review} timeline={timeline} scrolled={scrolled} jump={jump} {...threads} />}
        </div>
      </div>
    </div>
  );
}
