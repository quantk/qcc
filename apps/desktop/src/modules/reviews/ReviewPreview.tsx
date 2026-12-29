import { ArrowLeftIcon, CircleCheckIcon, FolderGit2Icon, GitMergeConflictIcon, LoaderCircleIcon, MessageSquareIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import type { ReviewDetail, ReviewRef } from "../../api/protocol.gen";
import { guessHome, tildePath } from "../../state/folders";
import { usesProjects } from "../../state/reviewClones";
import { onlyMoved, pathLabel, shortPathLabel } from "../../state/renames";
import { NO_DETAIL, type ReviewEntry, placeMayChange, reviewKey, sizeOf, stampOf, startBlocker, startPlace, threadOf } from "../../state/reviews";
import { store, useApp } from "../../state/store";
import { Card, ChangeKindMark, DiffStat, EmptyLine, EmptyState, Markdown, SectionHeading } from "../../ui/kit";
import { plural } from "../../util/format";
import { REVIEWS_TAB, openSettings } from "../settings/tabs";
import { AgentChip } from "../thread-controls/ModelSelect";
import { ApprovalsMark, Branches, ChecksMark, OpenOutside } from "./parts";
import { reviews, useReviewAgent, useReviews } from "./reader";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/** All there is to know of a review before it is opened. `entry` is absent for one found by its link. */
export function ReviewPreview({ at, entry, back }: { at: ReviewRef; entry: ReviewEntry | undefined; back: (() => void) | null }) {
  const { plugin, id } = at;
  const { result, error, loading } = useReviews().details.get(reviewKey(at)) ?? NO_DETAIL;
  const connected = useApp((state) => state.daemon.status === "connected");
  const service = useApp((state) => state.allPlugins.find((info) => info.id === plugin)?.review_source?.name);
  const seen = entry ? stampOf(entry.review) : null;
  const useProjects = useApp((state) => usesProjects(state.settings?.settings));
  useEffect(() => {
    if (!connected) return;
    const known = reviews.getState().details.get(reviewKey({ plugin, id }))?.result;
    void reviews.open({ plugin, id }, seen, known ? placeMayChange(known, useProjects) : false);
  }, [connected, plugin, id, seen, useProjects]);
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
  const { summary, conflicts, open_discussions: open, files, files_cut: cut } = detail;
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
        {summary.approvals && (
          <Fact>
            <ApprovalsMark approvals={summary.approvals} full />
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
              <ChangeKindMark kind={file.kind} from={file.old_path} className="w-3 flex-none text-meta" />
              {/* The end of a long path tells more than its start. */}
              <span className="min-w-0 flex-1 truncate text-left font-mono text-code [direction:rtl]" title={pathLabel(file)}>
                <bdi>{shortPathLabel(file)}</bdi>
              </span>
              {file.additions != null && !onlyMoved(file) && (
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
  const { agent: picked, problem, pick, confirm, started } = useReviewAgent(at);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const blocker = thread ? null : startBlocker(result, picked !== undefined);
  const start = async (prereview: boolean) => {
    setStarting(true);
    setError(null);
    // Not with another agent than the one shown: what changed is told first.
    const agent = await confirm();
    const answer = agent && (await store().startReview({ ...at, ...agent, prereview }));
    setStarting(false);
    if (!answer) return;
    if ("error" in answer) setError(answer.error);
    else started();
  };
  const place = thread || blocker ? null : startPlace(result);
  return (
    <footer className="flex flex-none flex-wrap items-center justify-end gap-x-3 gap-y-2 border-t px-5 py-3 narrow:px-gutter">
      {place && <Place {...place} />}
      {problem && !thread && !blocker && <AgentProblem text={problem} />}
      {(error ?? blocker) && (
        <p className={cn("min-w-0 flex-1 basis-60 text-compact wrap-anywhere", error ? "text-destructive" : "text-muted-foreground")} role="status">
          {error ?? blocker}
        </p>
      )}
      {thread ? (
        <Button onClick={() => store().select(thread.id)}>Open review</Button>
      ) : (
        <>
          {picked && (
            <span className="mr-auto flex min-w-0 items-center gap-1">
              <AgentChip
                chosen={picked}
                apply={async ({ provider, model, effort }) => {
                  pick({ provider, model, effort });
                  return true;
                }}
              />
            </span>
          )}
          <span className="flex flex-wrap items-center justify-end gap-2">
            <Button variant="ghost" disabled={blocker !== null || starting} title="Only open the change. No agent runs until you ask it" onClick={() => void start(false)}>
              Open without pre-review
            </Button>
            <Button
              disabled={blocker !== null || starting}
              title="Open the change and have the agent look through it first. Nothing is sent to the author"
              onClick={() => void start(true)}
            >
              {starting ? "Starting…" : "Start review"}
            </Button>
          </span>
        </>
      )}
    </footer>
  );
}

function AgentProblem({ text }: { text: string }) {
  return (
    <p className="flex basis-full items-start gap-1.5 text-compact text-muted-foreground" role="status">
      <TriangleAlertIcon aria-hidden className="mt-0.5 size-3.5 flex-none text-warning" />
      <span className="min-w-0 wrap-anywhere">
        {text}{" "}
        <Button variant="link" className="h-auto p-0 text-compact" onClick={() => openSettings(REVIEWS_TAB)}>
          Settings
        </Button>
      </span>
    </p>
  );
}

/** What a start makes, and where. */
function Place({ text, path }: { text: string; path: string }) {
  const home = useApp((state) => guessHome([path, ...Object.values(state.threads).map((thread) => thread.cwd)]));
  return (
    <p className="flex basis-full items-start gap-1.5 text-compact text-muted-foreground">
      <FolderGit2Icon aria-hidden className="mt-0.5 size-3.5 flex-none" />
      <span className="min-w-0 wrap-anywhere">
        {text}{" "}
        <code title={path}>{tildePath(path, home)}</code>
      </span>
    </p>
  );
}
