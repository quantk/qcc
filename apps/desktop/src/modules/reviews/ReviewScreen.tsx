// A thread opened for a review: the change in full, with no conversation. Its agent does not run.

import { ArrowLeftIcon, ChevronDownIcon, FolderXIcon, InfoIcon, ListTreeIcon, LoaderCircleIcon, MessageCircleQuestionIcon, RefreshCwIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { ChangedFile, Thread, ThreadId, ThreadReview } from "../../api/protocol.gen";
import { moveAskDraft, useAskDraft } from "../../state/askDrafts";
import { tabsOf } from "../../state/openTabs";
import { NO_DETAIL, reviewKey, viewedCount } from "../../state/reviews";
import { store, useApp } from "../../state/store";
import type { Timeline } from "../../state/timeline";
import { DiffStat, EmptyState, PanelToggle, useChanges } from "../../ui/kit";
import type { ThreadContext } from "../../ui/registry";
import { ChangesDiff, type DiffHandle } from "../changes/ChangesDiff";
import { FileHeadActions } from "../changes/FileHeadActions";
import { ModelChip } from "../thread-controls/ModelSelect";
import { Branches, ChecksMark, OpenOutside } from "./parts";
import { ReviewFiles } from "./ReviewFiles";
import { agentParams, reviewAgent, reviews, useReviews } from "./reader";
import { useQuestions } from "./useQuestions";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";

export const REVIEWS_VIEW = "reviews";

export function ReviewScreen(context: ThreadContext) {
  const { thread, timeline } = context;
  const { review, environment } = thread;
  if (!review) return null;
  return (
    <div className="@container/review flex min-h-0 flex-1 flex-col">
      <Head context={context} review={review} />
      {environment?.state === "ready" ? (
        <Change key={review.head} thread={thread} review={review} />
      ) : environment?.state === "removed" ? (
        <Middle>
          <EmptyState icon={FolderXIcon} title="The files of this review are gone">
            Its directory was removed with the thread. Start the review again from the list to read it.
          </EmptyState>
        </Middle>
      ) : environment?.state === "failed" ? (
        <Failed thread={thread} review={review} timeline={timeline} />
      ) : (
        <Middle>
          <p className="flex items-center justify-center gap-2 text-sm text-muted-foreground" role="status">
            <LoaderCircleIcon aria-hidden className="size-4 animate-spin" /> Getting the commits of {review.label}…
          </p>
        </Middle>
      )}
    </div>
  );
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

function Head({ context, review }: { context: ThreadContext; review: ThreadReview }) {
  const { thread } = context;
  const threadId: ThreadId = thread.id;
  const panel = useApp((state) => (tabsOf(state.threadTabs, threadId).open.length > 0 ? store().panelShown() : null));
  const now = useNowOnServer(review);
  const service = useApp((state) => state.allPlugins.find((info) => info.id === review.plugin)?.review_source?.name);
  const moved = now && now.state === "open" && now.head !== review.head && thread.environment?.state === "ready";
  return (
    <>
      <header className="flex min-h-header flex-none flex-wrap items-center gap-x-3 gap-y-1 border-b py-2 pr-3 pl-2">
        <Button variant="ghost" size="sm" onClick={() => store().openView(REVIEWS_VIEW)}>
          <ArrowLeftIcon /> Reviews
        </Button>
        <div className="min-w-0 flex-1 basis-60">
          <h1 className="truncate text-sm font-semibold" title={review.title}>
            {review.title}
          </h1>
          <p className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-meta text-muted-foreground">
            <span className="truncate">{[review.label, review.repository, review.author].join(" · ")}</span>
            {now?.summary.checks && (
              <>
                <span aria-hidden>·</span>
                <ChecksMark checks={now.summary.checks} />
              </>
            )}
            {now && now.state !== "open" && <Badge variant="secondary">{now.state}</Badge>}
          </p>
        </div>
        <span className="min-w-0 max-w-full @max-[899px]/review:hidden @min-[900px]/review:max-w-2/5">
          <Branches source={review.source_branch} target={review.target_branch} />
        </span>
        {thread.environment?.state === "ready" && (
          <>
            <span className="flex min-w-0 items-center gap-1">
              <ModelChip {...context} />
            </span>
            <Button variant="outline" size="sm" title="Ask about the whole change" onClick={() => moveAskDraft(threadId, null, true)}>
              <MessageCircleQuestionIcon />
              <span className="@max-[1099px]/review:sr-only">Ask about the whole change</span>
            </Button>
          </>
        )}
        <OpenOutside url={review.url} name={service} />
        {panel !== null && <PanelToggle open={panel} />}
      </header>
      {moved && <NewCommits key={review.head} threadId={threadId} review={review} />}
    </>
  );
}

function NewCommits({ threadId, review }: { threadId: ThreadId; review: ThreadReview }) {
  const [updating, setUpdating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const update = async () => {
    setUpdating(true);
    setError(null);
    setError(await store().updateReview(threadId));
    setUpdating(false);
  };
  return (
    <div className="flex flex-none flex-col gap-1 border-b bg-muted px-4 py-1.5 text-compact text-muted-foreground" role="status">
      <div className="flex items-center gap-2">
        <InfoIcon aria-hidden className="size-3.5 flex-none" />
        <span className="min-w-0">
          {review.label} has newer commits than the one shown, <code>{review.head.slice(0, 8)}</code>.
        </span>
        <Button
          variant="outline"
          size="xs"
          className="text-foreground"
          title="Fetch them and show the change as it is now. Files that did not change stay viewed"
          disabled={updating}
          onClick={() => void update()}
        >
          {updating ? <LoaderCircleIcon className="animate-spin" /> : <RefreshCwIcon />}
          {updating ? "Updating…" : "Update"}
        </Button>
      </div>
      {error && (
        <p className="pl-5.5 whitespace-pre-line text-destructive wrap-anywhere" role="alert">
          Not updated: {error}
        </p>
      )}
    </div>
  );
}

function Failed({ thread, review, timeline }: { thread: Thread; review: ThreadReview; timeline: Timeline | undefined }) {
  const [trying, setTrying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const agent = useApp(reviewAgent);
  const said = timeline?.entries.findLast((entry) => entry.kind === "notice" && entry.level === "error");
  const retry = async () => {
    setTrying(true);
    setError(null);
    const answer = await store().startReview({
      plugin: review.plugin,
      id: review.id,
      ...agentParams(store().getState(), agent ?? thread.provider),
    });
    setTrying(false);
    if ("error" in answer) setError(answer.error);
  };
  return (
    <Middle>
      <EmptyState icon={TriangleAlertIcon} title={`${review.label} could not be opened`}>
        <span className="flex flex-col items-center gap-3">
          <span className="wrap-anywhere whitespace-pre-line">{error ?? (said?.kind === "notice" ? said.text : null)}</span>
          <Button variant="outline" size="sm" disabled={trying} onClick={() => void retry()}>
            {trying ? "Trying…" : "Try again"}
          </Button>
        </span>
      </EmptyState>
    </Middle>
  );
}

function Change({ thread, review }: { thread: Thread; review: ThreadReview }) {
  const { reader, state, changes, error, loading, totals } = useChanges(thread);
  const viewed = useMemo(() => new Set(review.viewed), [review.viewed]);
  const diff = useRef<DiffHandle>(null);
  const [current, setCurrent] = useState<string | null>(null);
  const [listed, setListed] = useState(false);
  const { notes, select, lead, questions, standings, go } = useQuestions(thread, reader, state, diff);
  // The field for the whole change opens over the diff, wherever that was scrolled to.
  const wide = useAskDraft(thread.id)?.place === null;
  useEffect(() => {
    if (wide) diff.current?.top();
  }, [wide]);
  const files = changes?.files ?? [];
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
      files={files}
      current={current}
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
    />
  );
  const jump = (path: string) => diff.current?.jump(path);
  return (
    <div className="flex min-h-0 flex-1">
      <nav aria-label="Changed files" className="hidden w-64 flex-none flex-col border-r bg-muted @min-[760px]/review:flex @min-[1100px]/review:w-72">
        {tree(() => {})}
      </nav>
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
          <span className="text-meta">
            <DiffStat {...totals} />
          </span>
        </div>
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
          lead={
            <div className="flex max-w-2xl flex-col gap-2 empty:hidden">
              {files.length === 0 && <p className="hint">This change has no files.</p>}
              {lead}
            </div>
          }
        />
      </div>
    </div>
  );
}
