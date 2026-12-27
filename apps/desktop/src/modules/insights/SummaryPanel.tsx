import { type ReactNode, useMemo } from "react";

import type { Project, Thread } from "../../api/protocol.gen";
import { type ContextView, type Group, contextLines, contextOf, percentText, share } from "../../state/context";
import { guessHome, tildePath } from "../../state/folders";
import { attentionLabel, attentionOf, environmentsOf, threadTitle } from "../../state/selectors";
import { activityOf, turnSummary } from "../../state/stats";
import { attentionTone } from "../../state/status";
import { store, useApp } from "../../state/store";
import { openThreadBlock } from "../../ui/blocks";
import { CopyButton, ProjectIconView, StatusDot } from "../../ui/kit";
import { GLANCE_TONE, type Glance, type ThreadBlock, type ThreadContext, blockApplies, useUi } from "../../ui/registry";
import { compactNumber, elapsed, exactNumber } from "../../util/format";
import { useNow } from "../../util/useNow";
import { ThreadMcp, hasThreadMcp } from "../mcp/ThreadMcp";
import { ShareBar } from "../metrics/parts";
import { duration, statusWord } from "./ActivityPanel";
import { Quiet, QuietSections, Section } from "./Facts";
import { dateTime, environmentWord } from "./ThreadPanel";
import { cn } from "@/lib/utils";

/** The thread on one page: what it does now, how full its context is, its work and its place. */
export function SummaryPanel(context: ThreadContext) {
  const { thread, provider } = context;
  const settings = useApp((state) => state.settings?.settings);
  return (
    <QuietSections value>
      <Now {...context} />
      <ContextShort {...context} />
      <Work context={context} />
      {hasThreadMcp(thread, settings) && <ThreadMcp thread={thread} provider={provider} />}
      <Place {...context} />
    </QuietSections>
  );
}

/** Underlined with dots, as links are in the timeline. */
function Link({ children, title, onClick }: { children: ReactNode; title?: string; onClick: () => void }) {
  return (
    <button
      type="button"
      className="min-w-0 cursor-pointer truncate rounded-sm border-0 bg-transparent p-0 text-left text-(--blue) underline decoration-dotted underline-offset-4 outline-none hover:decoration-solid focus-visible:ring-2 focus-visible:ring-ring/50"
      title={title}
      onClick={onClick}
    >
      {children}
    </button>
  );
}

function Now({ thread, timeline }: ThreadContext) {
  const turns = useMemo(() => turnSummary(timeline?.stats.turns ?? []), [timeline?.stats.turns]);
  const now = useNow(turns.running !== null ? 1000 : 60_000);
  const last = timeline?.stats.turns.at(-1);
  const attention = attentionOf(thread);
  const took = last && (turns.running !== null ? elapsed(Math.max(0, now - turns.running)) : duration(Math.max(0, (last.endedAt ?? last.startedAt) - last.startedAt)));
  return (
    <Section title="Now">
      <p className="flex items-center gap-2 text-sm">
        <StatusDot tone={attentionTone[attention]} />
        <span className="font-semibold" title={attentionLabel[attention]}>
          {statusWord[attention]}
        </span>
        {last && (
          <span className="text-muted-foreground tabular-nums">
            {turns.running !== null ? `turn ${turns.count} · ${took}` : `turn ${turns.count} took ${took}`}
          </span>
        )}
      </p>
    </Section>
  );
}

const FILL: Record<Group, string> = {
  messages: "bg-chart-1",
  system: "bg-chart-2",
  mcp: "bg-chart-3",
  memory: "bg-chart-4",
  other: "bg-muted-foreground/45",
};

function contextTitle(view: ContextView): ReactNode {
  const used = `${view.estimated ? "about " : ""}${compactNumber(view.used)}`;
  return (
    <>
      Context{" "}
      <span className="font-normal tracking-normal normal-case tabular-nums" title={`${exactNumber(view.used)} tokens`}>
        · {used} {view.window ? `of ${compactNumber(view.window)} ` : ""}tokens
      </span>
    </>
  );
}

function ContextShort({ thread, timeline }: ThreadContext) {
  const view = contextOf(thread, timeline?.stats);
  if (!view) {
    return (
      <Section title="Context">
        <Quiet>{timeline ? "The agent has not said how full its context is yet." : "Loading…"}</Quiet>
      </Section>
    );
  }
  const whole = view.window ?? view.used;
  return (
    <Section title={contextTitle(view)}>
      <div className="flex flex-col gap-1.5">
        {contextLines(view).map(({ label, group, tokens }) => (
          <div key={label} className="flex items-center gap-3 text-sm" title={`${label}: ${exactNumber(tokens)} tokens`}>
            <span className={LABEL}>{label}</span>
            <ShareBar share={tokens / whole} fill={FILL[group]} className="min-w-0 flex-1 bg-border" />
            <span className="w-11 flex-none text-right text-muted-foreground tabular-nums">{percentText(share(tokens, whole) ?? 0)}%</span>
          </div>
        ))}
      </div>
      <span className="text-sm">
        <Link onClick={() => openThreadBlock("context.window", thread.id)}>What is in it, request by request</Link>
      </span>
    </Section>
  );
}

const LABEL = "w-[clamp(6.5rem,30%,8rem)] flex-none truncate text-muted-foreground";

function Row({ label, order, children }: { label: string; order?: number; children: ReactNode }) {
  return (
    <div className="flex min-h-7 items-center gap-3 text-sm narrow:min-h-9" style={{ order }}>
      <dt className={LABEL}>{label}</dt>
      <dd className="flex min-w-0 flex-1 items-center gap-1.5 tabular-nums">{children}</dd>
    </div>
  );
}

function Work({ context }: { context: ThreadContext }) {
  const { thread, timeline } = context;
  const blocks = useUi((snapshot) => snapshot.blocks);
  const activity = useMemo(() => activityOf(timeline?.entries ?? []), [timeline?.entries]);
  const telling = blocks.filter((block): block is ThreadBlock => block.scope === "thread" && block.useGlance !== undefined && blockApplies(block, context));
  return (
    <Section title="Work">
      <dl className="flex flex-col">
        {telling.map((block) => (
          <WorkRow key={block.id} id={block.id} useGlance={block.useGlance!} context={context} />
        ))}
        <Row label="Commands" order={30}>
          <span>{activity.commands}</span>
          {activity.failedCommands > 0 && <span className="text-destructive">{activity.failedCommands} failed</span>}
          <Link onClick={() => openThreadBlock("insights.activity", thread.id)}>All activity</Link>
        </Row>
      </dl>
    </Section>
  );
}

function WorkRow(props: { id: string; useGlance: (context: ThreadContext) => Glance | null; context: ThreadContext }) {
  const { id, useGlance, context } = props;
  const work = useGlance(context)?.work;
  if (!work) return null;
  return (
    <Row label={work.label} order={work.order}>
      <Link onClick={() => openThreadBlock(id, context.thread.id)}>{work.value}</Link>
      {work.note && <span className={cn("min-w-0 truncate", work.tone && GLANCE_TONE[work.tone])}>{work.note}</span>}
    </Row>
  );
}

/** Where the thread lives and what names it. */
function Place({ thread, parent }: ThreadContext) {
  const project = useApp((state): Project | null => state.projects.find(({ id }) => id === thread.project) ?? null);
  const threads = useApp((state) => state.threads);
  const plugins = useApp((state) => state.allPlugins);
  const home = useMemo(() => guessHome(Object.values(threads).map((other) => other.cwd)), [threads]);
  const { environment } = thread;
  const startedBy = thread.started_by ? threads[thread.started_by] : undefined;
  const kind = environment && (environmentsOf(plugins).find(({ id }) => id === environment.id)?.name ?? environment.id);
  return (
    <Section title="Thread">
      <dl className="flex flex-col">
        {project && (
          <Row label="Project">
            <ProjectIconView icon={project.icon ?? null} size={16} />
            <span className="truncate">{project.name}</span>
          </Row>
        )}
        <Row label="Folder">
          <Path path={thread.cwd} home={home} label="folder" />
        </Row>
        {environment && environment.source_dir !== thread.cwd && (
          <Row label="Made from">
            <Path path={environment.source_dir} home={home} label="source folder" />
          </Row>
        )}
        {environment && (
          <Row label={kind!}>
            <span className={cn(environment.state === "failed" && "text-destructive")}>{environmentWord[environment.state]}</span>
          </Row>
        )}
        {environment?.base && <Id label="Base" value={environment.base} />}
        <Id label="Thread ID" value={thread.id} />
        {thread.provider_session && <Id label="Session ID" value={thread.provider_session} />}
        <Row label="Created">{dateTime(thread.created_at)}</Row>
        {parent && <From label="Started from" thread={parent} />}
        {startedBy && startedBy.id !== parent?.id && <From label="Started by" thread={startedBy} />}
      </dl>
    </Section>
  );
}

/** Whole, on as many lines as it takes: one opens this to read it. */
function Path({ path, home, label }: { path: string; home: string | null; label: string }) {
  return (
    <>
      <code className="min-w-0 py-1 font-mono text-code break-all" title={path}>
        {tildePath(path, home)}
      </code>
      <CopyButton text={path} label={`Copy the ${label}`} />
    </>
  );
}

function Id({ label, value }: { label: string; value: string }) {
  return (
    <Row label={label}>
      <code className="truncate font-mono text-code" title={value}>
        {value}
      </code>
      <CopyButton text={value} label={`Copy the ${label === "Base" ? "base" : label}`} />
    </Row>
  );
}

function From({ label, thread }: { label: string; thread: Thread }) {
  const attention = attentionOf(thread);
  return (
    <Row label={label}>
      <span className={`dot ${attention} flex-none`} title={attentionLabel[attention]} />
      <Link title={thread.id} onClick={() => store().select(thread.id)}>
        {threadTitle(thread)}
      </Link>
    </Row>
  );
}
