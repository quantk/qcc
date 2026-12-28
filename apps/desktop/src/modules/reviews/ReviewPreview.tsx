import { ArrowLeftIcon, CircleCheckIcon, GitMergeConflictIcon, LoaderCircleIcon, MessageSquareIcon, ThumbsUpIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import type { ReviewDetail, ReviewRef } from "../../api/protocol.gen";
import { NO_DETAIL, type ReviewEntry, reviewKey, sizeOf, startBlocker, threadOf } from "../../state/reviews";
import { store, useApp } from "../../state/store";
import { Card, ChangeKindMark, DiffStat, EmptyLine, EmptyState, Markdown, SectionHeading } from "../../ui/kit";
import { plural } from "../../util/format";
import { Branches, ChecksMark, OpenOutside } from "./parts";
import { agentParams, reviewAgent, reviews, useReviews } from "./reader";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";

/** All there is to know of a review before it is opened. `entry` is absent for one found by its link. */
export function ReviewPreview({ at, entry, back }: { at: ReviewRef; entry: ReviewEntry | undefined; back: (() => void) | null }) {
  const { plugin, id } = at;
  const { result, error, loading } = useReviews().details.get(reviewKey(at)) ?? NO_DETAIL;
  const connected = useApp((state) => state.daemon.status === "connected");
  const service = useApp((state) => state.allPlugins.find((info) => info.id === plugin)?.review_source?.name);
  const seen = entry?.review.updated_at ?? null;
  useEffect(() => {
    if (connected) void reviews.open({ plugin, id }, seen);
  }, [connected, plugin, id, seen]);
  const detail = result?.review;
  const summary = detail?.summary ?? entry?.review;

  return (
    <>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-5 py-4 narrow:px-gutter">
        {back && (
          <Button variant="ghost" size="sm" className="-ml-2 self-start @min-[900px]/reviews:hidden" onClick={back}>
            <ArrowLeftIcon /> All reviews
          </Button>
        )}
        {summary && (
          <header className="flex flex-col gap-2">
            <div className="flex items-start gap-2">
              <div className="min-w-0 flex-1">
                <h2 className="text-base font-semibold wrap-anywhere">{summary.title}</h2>
                <p className="text-meta text-muted-foreground">
                  {[summary.label, summary.repository, summary.author].join(" · ")}
                </p>
              </div>
              {detail && detail.state !== "open" && <Badge variant="secondary">{detail.state}</Badge>}
              {summary.draft && <Badge variant="outline">draft</Badge>}
              <OpenOutside url={summary.url} name={service} />
            </div>
            {detail && <Branches source={detail.source_branch} target={detail.target_branch} />}
          </header>
        )}
        {error && (
          <EmptyState icon={TriangleAlertIcon} title="It could not be read">
            <span className="flex flex-col items-center gap-3">
              <span className="wrap-anywhere">{error}</span>
              <Button variant="outline" size="sm" disabled={loading} onClick={() => void reviews.open(at, seen, true)}>
                Try again
              </Button>
            </span>
          </EmptyState>
        )}
        {!detail && !error && (
          <EmptyLine className="flex items-center gap-2">
            <LoaderCircleIcon aria-hidden className="size-4 animate-spin" /> Reading it…
          </EmptyLine>
        )}
        {detail && <Details detail={detail} />}
      </div>
      {result && <Start at={{ plugin, id: result.review.summary.id }} result={result} />}
    </>
  );
}

function Details({ detail }: { detail: ReviewDetail }) {
  const { summary, conflicts, approvals, open_discussions: open, files, files_cut: cut } = detail;
  const size = sizeOf(detail);
  return (
    <>
      <Card className="flex flex-none flex-col divide-y text-compact">
        {summary.checks && (
          <Fact>
            <ChecksMark checks={summary.checks} full />
          </Fact>
        )}
        {conflicts != null && (
          <Fact icon={conflicts ? <GitMergeConflictIcon className="text-destructive" /> : <CircleCheckIcon className="text-success" />}>
            {conflicts ? `Conflicts with ${detail.target_branch}` : "No conflicts"}
          </Fact>
        )}
        {approvals && (
          <Fact icon={<ThumbsUpIcon />}>
            {approvals.required != null
              ? `${approvals.given} of ${plural(approvals.required, "approval")}`
              : plural(approvals.given, "approval")}
          </Fact>
        )}
        {open != null && <Fact icon={<MessageSquareIcon />}>{plural(open, "open discussion")}</Fact>}
      </Card>
      <section className="flex flex-col gap-2">
        <SectionHeading>Description</SectionHeading>
        {detail.description.trim() ? <Markdown text={detail.description} /> : <EmptyLine>None given.</EmptyLine>}
      </section>
      <section className="flex flex-col gap-2">
        <div className="flex items-baseline gap-2">
          <SectionHeading count={cut ? `${files.length}+` : files.length}>Files</SectionHeading>
          {size && files.length > 0 && (
            <span className="text-meta">
              <DiffStat {...size} />
            </span>
          )}
        </div>
        <ul className="flex flex-col text-compact">
          {files.map((file) => (
            <li key={file.path} className="flex min-w-0 items-center gap-2 py-0.5">
              <ChangeKindMark kind={file.kind} className="w-3 flex-none text-meta" />
              {/* The end of a long path tells more than its start. */}
              <span className="min-w-0 flex-1 truncate text-left font-mono text-code [direction:rtl]" title={file.old_path ? `${file.old_path} → ${file.path}` : file.path}>
                <bdi>{file.path}</bdi>
              </span>
              {file.additions != null && (
                <span className="flex-none text-meta">
                  <DiffStat additions={file.additions} deletions={file.deletions ?? 0} />
                </span>
              )}
            </li>
          ))}
        </ul>
        {files.length === 0 && !cut && <EmptyLine>No files changed.</EmptyLine>}
        {cut && <EmptyLine>The server did not list all of them; the review itself has every file.</EmptyLine>}
      </section>
    </>
  );
}

function Fact({ icon, children }: { icon?: ReactNode; children: ReactNode }) {
  return (
    <span className="flex items-center gap-2 px-3 py-1.5 text-muted-foreground [&>svg]:size-3.5 [&>svg]:flex-none">
      {icon}
      {children}
    </span>
  );
}

function Start({ at, result }: { at: ReviewRef; result: Parameters<typeof startBlocker>[0] }) {
  const thread = useApp((state) => threadOf(state.threads, at));
  const agent = useApp(reviewAgent);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const blocker = thread ? null : startBlocker(result, agent !== undefined);
  const start = async () => {
    if (thread) return store().select(thread.id);
    if (!agent) return;
    setStarting(true);
    setError(null);
    const answer = await store().startReview({ ...at, ...agentParams(store().getState(), agent) });
    setStarting(false);
    if ("error" in answer) setError(answer.error);
  };
  return (
    <footer className="flex flex-none flex-wrap items-center justify-end gap-3 border-t px-5 py-3 narrow:px-gutter">
      {(error ?? blocker) && (
        <p className={error ? "min-w-0 flex-1 text-compact wrap-anywhere text-destructive" : "min-w-0 flex-1 text-compact wrap-anywhere text-muted-foreground"} role="status">
          {error ?? blocker}
        </p>
      )}
      <Button disabled={blocker !== null || starting} onClick={() => void start()}>
        {thread ? "Open review" : starting ? "Starting…" : "Start review"}
      </Button>
    </footer>
  );
}
