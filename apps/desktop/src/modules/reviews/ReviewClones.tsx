// What the reviews take on the disk, what will become of it, and deleting now what is no longer needed.

import { BrushCleaningIcon, FolderGit2Icon, GitPullRequestArrowIcon, LoaderCircleIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useState } from "react";

import type { CleanupFate, EndedReview, ReviewClone, ReviewClonesResult, ReviewCleanupResult } from "../../api/protocol.gen";
import { cleanupText, fateText, openReviewsText, usedText } from "../../state/reviewClones";
import { type AppState, store, useApp } from "../../state/store";
import { Card, EmptyLine, SectionHeading } from "../../ui/kit";
import { errorMessage, formatSize } from "../../util/format";
import { useNow } from "../../util/useNow";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/** Changes when the reviews do in a way that changes what is on the disk. */
const onDisk = (threads: AppState["threads"]): string =>
  Object.values(threads)
    .flatMap(({ id, review, environment, archived }) => (review ? [`${id}${environment?.state}${environment?.cloning}${archived}${review.ended?.kept}`] : []))
    .join(" ");

function useClones() {
  const connected = useApp((state) => state.daemon.status === "connected");
  const saved = useApp((state) => state.settings);
  const disk = useApp((state) => onDisk(state.threads));
  const [known, setKnown] = useState<{ result: ReviewClonesResult | null; error: string | null }>({ result: null, error: null });
  const read = useCallback(async () => {
    try {
      setKnown({ result: await store().api.call("review.clones", {}), error: null });
    } catch (error) {
      setKnown((before) => ({ ...before, error: errorMessage(error) }));
    }
  }, []);
  useEffect(() => {
    if (connected) void read();
  }, [connected, saved, disk, read]);
  return { ...known, read };
}

export function ReviewClones() {
  const { result, error, read } = useClones();
  const now = useNow(60_000);
  const [cleaning, setCleaning] = useState(false);
  const [done, setDone] = useState<ReviewCleanupResult | string | null>(null);
  const clean = async () => {
    setCleaning(true);
    setDone(null);
    try {
      setDone(await store().api.call("review.cleanup", {}));
    } catch (error) {
      setDone(errorMessage(error));
    }
    setCleaning(false);
    await read();
  };
  const { clones = [], ended = [], bytes = 0, frees = 0 } = result ?? {};
  return (
    <>
      <SectionHeading
        className="pt-6 pb-2"
        hint={bytes > 0 ? formatSize(bytes) : undefined}
        actions={
          <Button
            variant="outline"
            size="sm"
            disabled={cleaning || !result}
            title="Asks the servers which changes are merged or closed, and deletes the worktrees of those and the clones out of use for long enough"
            onClick={() => void clean()}
          >
            {cleaning ? <LoaderCircleIcon className="animate-spin" /> : <BrushCleaningIcon />}
            {cleaning ? "Cleaning up…" : frees > 0 ? `Clean up now · frees ${formatSize(frees)}` : "Clean up now"}
          </Button>
        }
      >
        Cloned for reviews
      </SectionHeading>
      {error && <p className="text-compact text-destructive wrap-anywhere">{error}</p>}
      {clones.length > 0 ? (
        <Rows label="Clones made for reviews">
          {clones.map((clone) => (
            <CloneRow key={clone.id} clone={clone} now={now} ambiguous={clones.some((other) => other !== clone && other.repository === clone.repository)} />
          ))}
        </Rows>
      ) : (
        <EmptyLine>{result ? "Nothing is cloned. A repository is, once you start a review of it and it is in no project." : error ? "" : "Looking…"}</EmptyLine>
      )}
      {ended.length > 0 && (
        <>
          <SectionHeading className="pt-5 pb-2">Merged or closed</SectionHeading>
          <Rows label="Reviews whose change is merged or closed">
            {ended.map((review) => (
              <EndedRow key={review.thread_id} review={review} now={now} />
            ))}
          </Rows>
        </>
      )}
      {done && <Outcome done={done} />}
    </>
  );
}

function Outcome({ done }: { done: ReviewCleanupResult | string }) {
  if (typeof done === "string") {
    return (
      <p className="pt-2 text-compact text-destructive wrap-anywhere" role="alert">
        {done}
      </p>
    );
  }
  const { summary, notes } = cleanupText(done);
  return (
    <div className="flex flex-col gap-0.5 pt-2 text-compact text-muted-foreground" role="status">
      <p className="text-foreground">{summary}</p>
      {notes.map((note) => (
        <p key={note} className="whitespace-pre-line wrap-anywhere">
          {note}
        </p>
      ))}
    </div>
  );
}

function Rows({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Card className="@container text-compact">
      <ul aria-label={label} className="divide-y">
        {children}
      </ul>
    </Card>
  );
}

function CloneRow({ clone, now, ambiguous }: { clone: ReviewClone; now: number; ambiguous: boolean }) {
  const { fate, open_reviews: open } = clone;
  return (
    <Row
      icon={fate.kind === "cloning" ? <LoaderCircleIcon aria-hidden className="animate-spin" /> : <FolderGit2Icon aria-hidden />}
      name={clone.repository}
      also={ambiguous ? clone.host : undefined}
      title={clone.dir}
      facts={[openReviewsText(clone), usedText(clone.used_at, now)]}
      bytes={clone.bytes}
      fate={fate}
      // A review made from it is reason enough, and stands in the row.
      why={fate.kind === "kept" && open === 0 ? fate.reason : null}
      now={now}
    />
  );
}

function EndedRow({ review, now }: { review: EndedReview; now: number }) {
  const { fate } = review;
  return (
    <Row
      icon={<GitPullRequestArrowIcon aria-hidden />}
      name={
        <button
          type="button"
          className="min-w-0 cursor-pointer truncate border-0 bg-transparent p-0 text-left text-foreground hover:underline"
          title={`Open ${review.label}: ${review.title}`}
          onClick={() => store().select(review.thread_id)}
        >
          {review.label} {review.title}
        </button>
      }
      facts={[review.repository, review.state]}
      bytes={review.bytes}
      fate={fate}
      why={fate.kind === "kept" ? fate.reason : null}
      now={now}
    />
  );
}

/** In a narrow pane the facts go under the name. */
function Row(props: {
  icon: ReactNode;
  name: ReactNode;
  also?: string;
  title?: string;
  facts: readonly [string, string];
  bytes: number;
  fate: CleanupFate;
  /** Why it is kept. */
  why: string | null;
  now: number;
}) {
  const { icon, name, also, title, facts, bytes, fate, why, now } = props;
  const { text, going } = fateText(fate, now);
  const cell = "min-w-0 truncate text-muted-foreground";
  return (
    <li className="grid grid-cols-[minmax(0,1fr)_auto] items-baseline gap-x-4 gap-y-0.5 px-4 py-2.5 @min-[620px]:grid-cols-[minmax(0,1fr)_7.5rem_8rem_4.5rem_8rem]">
      <span className="flex min-w-0 items-center gap-2 [&>svg]:size-4 [&>svg]:flex-none [&>svg]:text-muted-foreground" title={title}>
        {icon}
        <span className="flex min-w-0 items-baseline gap-1.5">
          {typeof name === "string" ? <span className="truncate">{name}</span> : name}
          {also && <span className="min-w-0 shrink-[2] truncate text-meta text-muted-foreground">{also}</span>}
        </span>
      </span>
      <span className="order-3 col-span-2 flex min-w-0 flex-wrap gap-x-3 pl-6 @min-[620px]:order-none @min-[620px]:contents">
        <span className={cell} title={facts[0]}>
          {facts[0]}
        </span>
        <span className={cell}>{facts[1]}</span>
        <span className={cn(cell, "tabular-nums @min-[620px]:text-right")}>{formatSize(bytes)}</span>
      </span>
      <span className={cn("text-right whitespace-nowrap", going ? "text-primary" : "text-muted-foreground")}>{text}</span>
      {why && <span className="order-4 col-span-full min-w-0 pl-6 text-meta whitespace-pre-line text-muted-foreground wrap-anywhere">{sentence(why)}</span>}
    </li>
  );
}

const sentence = (text: string) => `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
