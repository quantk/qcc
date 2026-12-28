import { ChevronRightIcon, FolderIcon, FolderInputIcon, GitBranchIcon } from "lucide-react";
import type { ComponentType, ReactNode } from "react";
import { useMemo } from "react";

import type { EnvironmentState, Project, Thread } from "../../api/protocol.gen";
import { guessHome, tildePath } from "../../state/folders";
import { environmentsOf, threadTitle } from "../../state/selectors";
import { threadToneLabel } from "../../state/status";
import { store, useApp } from "../../state/store";
import { CopyButton, ProjectIconView } from "../../ui/kit";
import { ThreadDot } from "../../ui/kit/ThreadDot";
import type { ThreadContext } from "../../ui/registry";
import { ThreadMcp, hasThreadMcp } from "../mcp/ThreadMcp";
import { Section } from "./Facts";
import { cn } from "@/lib/utils";

export const environmentWord: Record<EnvironmentState, string> = {
  pending: "preparing",
  ready: "ready",
  failed: "failed",
  removed: "removed",
};

export const dateTime = (ts: number) =>
  new Date(ts).toLocaleString(undefined, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });

/** The agent, model, effort and permissions are beside the composer, so not here. */
export function ThreadPanel({ thread, provider, parent }: ThreadContext) {
  const project = useProject(thread.project ?? null);
  const settings = useApp((state) => state.settings?.settings);
  const threads = useApp((state) => state.threads);
  const plugins = useApp((state) => state.allPlugins);
  const home = useMemo(() => guessHome(Object.values(threads).map((other) => other.cwd)), [threads]);
  const startedBy = thread.started_by ? threads[thread.started_by] : undefined;
  const environment = thread.environment;
  const environmentName = environment
    ? (environmentsOf(plugins).find((candidate) => candidate.id === environment.id)?.name ?? environment.id)
    : null;

  return (
    <>
      <Section title="Thread info">
        {(project || environment) && (
          <div className="flex min-h-7 flex-wrap items-center justify-between gap-item">
            {project ? (
              <span className="flex max-w-full min-w-0 items-center gap-2 font-semibold">
                <ProjectIconView icon={project.icon ?? null} size={16} />
                <span className="truncate">{project.name}</span>
              </span>
            ) : (
              <span className="text-sm text-muted-foreground">No project</span>
            )}
            {environment && environmentName && (
              <span
                className={cn(
                  "inline-flex flex-none items-center gap-1.5 rounded-control border px-2 py-0.5 text-meta",
                  environment.state === "ready" && "border-success/40 bg-success/10 text-success",
                  environment.state === "failed" && "border-destructive/40 bg-destructive/10 text-destructive",
                  environment.state === "pending" && "border-primary/40 bg-primary/10 text-primary",
                  environment.state === "removed" && "text-muted-foreground",
                )}
                title={`${environmentName}: ${environmentWord[environment.state]}`}
              >
                <GitBranchIcon aria-hidden className="size-3.5" />
                {environmentName} {environmentWord[environment.state]}
              </span>
            )}
          </div>
        )}
        <div className="flex flex-col divide-y rounded-card border bg-card">
          <PathRow icon={FolderIcon} label="Working directory" path={thread.cwd} home={home} />
          {environment && environment.source_dir !== thread.cwd && (
            <PathRow icon={FolderInputIcon} label="Source directory" path={environment.source_dir} home={home} />
          )}
        </div>
        <dl className="flex flex-col">
          <KeyValue label="Thread ID" copy={thread.id}>
            <code className="truncate font-mono text-meta">{thread.id}</code>
          </KeyValue>
          {thread.provider_session && (
            <KeyValue label="Session ID" copy={thread.provider_session}>
              <code className="truncate font-mono text-meta">{thread.provider_session}</code>
            </KeyValue>
          )}
          {environment?.base && (
            <KeyValue label="Base" copy={environment.base}>
              <code className="truncate font-mono text-meta">{environment.base}</code>
            </KeyValue>
          )}
          <KeyValue label="Created">{dateTime(thread.created_at)}</KeyValue>
        </dl>
        {parent && <StartedFrom label="Started from" thread={parent} />}
        {startedBy && startedBy.id !== parent?.id && <StartedFrom label="Started on your behalf by" thread={startedBy} />}
      </Section>
      {hasThreadMcp(thread, settings) && <ThreadMcp thread={thread} provider={provider} />}
    </>
  );
}

/** A long value gets a line of its own and wraps whole: one opens this panel to read it. */
function PathRow(props: { icon: ComponentType<{ className?: string }>; label: string; path: string; home: string | null }) {
  const { icon: Icon, label, path, home } = props;
  return (
    <div className="flex flex-col gap-1 px-3 py-2.5">
      <div className="flex items-center gap-2 text-meta text-muted-foreground">
        <Icon className="size-3.5 flex-none" />
        <span className="flex-1">{label}</span>
        <CopyButton text={path} label={`Copy the ${label.toLowerCase()}`} />
      </div>
      <span className="text-sm break-all" title={path}>
        {tildePath(path, home)}
      </span>
    </div>
  );
}

function KeyValue({ label, copy, children }: { label: string; copy?: string; children: ReactNode }) {
  return (
    <div className="flex min-h-8 items-center gap-3 text-sm narrow:min-h-touch" title={copy}>
      <dt className="flex-none text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 flex-1 items-center justify-end gap-1">
        {children}
        {copy && <CopyButton text={copy} label={`Copy the ${label.toLowerCase().replace(/ id$/, " ID")}`} />}
      </dd>
    </div>
  );
}

function StartedFrom({ label, thread }: { label: string; thread: Thread }) {
  const status = useApp((state) => threadToneLabel(thread, state.seen));
  return (
    <div className="flex flex-col gap-1.5 border-t pt-3">
      <span className="text-meta text-muted-foreground">{label}</span>
      <button
        type="button"
        data-slot="thread-link"
        className="flex min-h-9 w-full cursor-pointer items-center gap-2 rounded-control border bg-card px-3 text-left text-sm transition-colors duration-(--motion-fast) hover:border-muted-foreground/50 hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none active:bg-[color-mix(in_oklab,var(--raised),var(--text)_9%)] narrow:min-h-touch"
        title={`Open ${threadTitle(thread)} · ${status}\n${thread.id}`}
        onClick={() => store().select(thread.id)}
      >
        <ThreadDot thread={thread} />
        <span className="min-w-0 flex-1 truncate">{threadTitle(thread)}</span>
        <ChevronRightIcon aria-hidden className="size-4 flex-none text-faint" />
      </button>
    </div>
  );
}

function useProject(id: string | null): Project | null {
  return useApp((state) => (id ? (state.projects.find((project) => project.id === id) ?? null) : null));
}
