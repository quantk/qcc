import { ChevronRightIcon, InfoIcon, LayersIcon } from "lucide-react";
import { useState } from "react";

import { type ContextView, type Group, type Part, contextOf, percentText, requestChart, share } from "../../state/context";
import { type ThreadStats, type UsagePoint, threadTotal } from "../../state/stats";
import type { ThreadContext } from "../../ui/registry";
import { compactNumber, exactNumber, plural } from "../../util/format";
import { Fact, Quiet, Section } from "../insights/Facts";
import { Badge } from "@/components/ui/badge";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/**
 * A group keeps its color whatever else the window holds; the parts after the first in a group
 * are lighter shades of it. Written out whole, as Tailwind finds classes by their text.
 */
const FILL: Record<Group, readonly string[]> = {
  messages: ["bg-chart-1", "bg-chart-1/60", "bg-chart-1/35"],
  system: ["bg-chart-2", "bg-chart-2/60", "bg-chart-2/35"],
  mcp: ["bg-chart-3", "bg-chart-3/60", "bg-chart-3/35"],
  memory: ["bg-chart-4", "bg-chart-4/60", "bg-chart-4/35"],
  other: ["bg-muted-foreground/45", "bg-muted-foreground/30", "bg-muted-foreground/20"],
};

const fillOf = (part: Part) => {
  const shades = FILL[part.group];
  return shades[Math.min(part.shade, shades.length - 1)]!;
};

/** Room that is neither used nor free, kept for compacting. */
const HATCH = "repeating-linear-gradient(135deg, var(--color-muted-foreground) 0 1px, transparent 1px 4px)";

const time = (ts: number) => new Date(ts).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });

/** `177.9k`: one decimal, as the requests of a conversation differ by little. */
const requestSize = (tokens: number) =>
  tokens < 1000 ? String(tokens) : tokens < 1_000_000 ? `${(tokens / 1000).toFixed(1)}k` : `${(tokens / 1_000_000).toFixed(2)}M`;

export function ContextPanel({ thread, timeline, provider }: ThreadContext) {
  const view = contextOf(thread, timeline?.stats);
  const stats = timeline?.stats;
  const breaksDown = provider?.capabilities.context_usage ?? false;
  return (
    <>
      {view ? (
        <>
          <Headline view={view} breaksDown={breaksDown} />
          <Breakdown view={view} />
        </>
      ) : (
        <Section title="Context window">
          <Quiet>{timeline ? "The agent has not said how full its context is yet." : "Loading…"}</Quiet>
        </Section>
      )}
      {stats && stats.usage.length > 1 && (
        <RequestHistory
          points={stats.usage}
          window={view?.window ?? stats.usage.at(-1)!.usage.model_context_window ?? null}
          buffer={view?.buffer ?? 0}
        />
      )}
      {stats && stats.compactions.length > 0 && <Compactions compactions={stats.compactions} />}
      {stats && <Spent stats={stats} />}
    </>
  );
}

const estimateNote = (breaksDown: boolean) =>
  breaksDown
    ? "The agent has not broken its context down yet; until it does, the parts are reckoned from its token usage."
    : "This agent does not break its context down. The parts are reckoned from its token usage: the smallest request of the conversation is taken as what it starts with.";

function Headline({ view, breaksDown }: { view: ContextView; breaksDown: boolean }) {
  const percent = share(view.used, view.window);
  const aside = (
    <>
      {view.estimated && (
        <Tooltip>
          <TooltipTrigger delay={300} render={<Badge variant="outline" />}>
            estimate
          </TooltipTrigger>
          <TooltipContent className="max-w-64">{estimateNote(breaksDown)}</TooltipContent>
        </Tooltip>
      )}
      <Tooltip>
        <TooltipTrigger
          delay={300}
          render={<span tabIndex={0} aria-label="About the context window" className="flex text-faint hover:text-foreground" />}
        >
          <InfoIcon className="size-3.5" />
        </TooltipTrigger>
        <TooltipContent className="max-w-64">
          What the agent's next request carries: its system prompt, tools, memory and the conversation so far. Reserved
          room is kept back for compacting the conversation when it grows too long.
        </TooltipContent>
      </Tooltip>
    </>
  );
  return (
    <Section title="Context window" aside={aside}>
      <div className="flex items-end justify-between gap-3">
        <div className="flex min-w-0 flex-col">
          <span className="text-4xl leading-none font-semibold tracking-tight tabular-nums">
            {percent !== null ? (
              <>
                {percentText(percent)}
                <span className="ml-0.5 text-lg font-medium text-muted-foreground">%</span>
              </>
            ) : (
              compactNumber(view.used)
            )}
          </span>
          <span className="mt-1 text-meta text-muted-foreground">{percent !== null ? "Context used" : "Tokens used"}</span>
        </div>
        <div className="flex min-w-0 flex-col items-end text-right">
          <span className="text-sm font-semibold tabular-nums" title={`${exactNumber(view.used)} tokens`}>
            {view.window ? `${compactNumber(view.used)} / ${compactNumber(view.window)}` : "window unknown"}
          </span>
          {view.free !== null && (
            <span className="text-meta text-muted-foreground tabular-nums" title={`${exactNumber(view.free)} tokens`}>
              {compactNumber(view.free)} available
            </span>
          )}
        </div>
      </div>
      {view.window !== null && <WindowBar view={view} window={view.window} />}
    </Section>
  );
}

/** Used, reserved and free, in proportion to the window. */
function WindowBar({ view, window }: { view: ContextView; window: number }) {
  const width = (tokens: number) => `${Math.min(100, (tokens / window) * 100)}%`;
  return (
    <div className="flex flex-col gap-2">
      <div
        className="flex h-2.5 w-full overflow-hidden rounded-full bg-border"
        role="img"
        aria-label={`${exactNumber(view.used)} of ${exactNumber(window)} tokens used, ${exactNumber(view.buffer)} reserved`}
      >
        <div className="h-full min-w-1 bg-primary" style={{ width: width(view.used) }} />
        {view.buffer > 0 && <div className="h-full opacity-60" style={{ width: width(view.buffer), background: HATCH }} />}
      </div>
      <ul className="flex flex-wrap gap-x-4 gap-y-1 text-meta text-muted-foreground">
        <li className="flex items-center gap-1.5">
          <span aria-hidden className="size-2 rounded-full bg-primary" />
          Used
        </li>
        {view.buffer > 0 && (
          <li className="flex items-center gap-1.5" title={`Kept for compacting: ${exactNumber(view.buffer)} tokens`}>
            <span aria-hidden className="size-2 rounded-full border border-muted-foreground/60" style={{ background: HATCH }} />
            Reserved <span className="tabular-nums">{compactNumber(view.buffer)}</span>
          </li>
        )}
        <li className="flex items-center gap-1.5">
          <span aria-hidden className="size-2 rounded-full bg-border" />
          Free
        </li>
      </ul>
    </div>
  );
}

function Breakdown({ view }: { view: ContextView }) {
  const [hovered, setHovered] = useState<string | null>(null);
  const total = view.usedParts.reduce((sum, part) => sum + part.tokens, 0);
  const deferred = view.deferred.reduce((sum, part) => sum + part.tokens, 0);
  if (total === 0 && deferred === 0) return null;
  return (
    <Section title="Context breakdown" aside={total > 0 ? `${exactNumber(total)} tokens` : undefined}>
      {total > 0 && (
        <>
          <div
            className="flex h-2 w-full gap-[3px]"
            role="img"
            aria-label={`Context: ${view.usedParts.map((part) => `${part.name} ${exactNumber(part.tokens)}`).join(", ")}`}
            onMouseLeave={() => setHovered(null)}
          >
            {view.usedParts.map((part) => (
              <div
                key={part.id}
                className={cn(
                  "h-full min-w-1 rounded-full transition-opacity duration-(--motion-fast)",
                  fillOf(part),
                  hovered && hovered !== part.id && "opacity-40",
                )}
                style={{ flexGrow: part.tokens, flexBasis: 0 }}
                title={`${part.name}: ${exactNumber(part.tokens)} tokens`}
                onMouseEnter={() => setHovered(part.id)}
              />
            ))}
          </div>
          <div className="flex flex-col gap-0.5" onMouseLeave={() => setHovered(null)}>
            {view.usedParts.map((part) => (
              <PartRow key={part.id} part={part} total={total} onHover={setHovered} />
            ))}
          </div>
          <p className="text-meta text-faint">Shares of the context in use.</p>
        </>
      )}
      {view.deferred.map((part) => (
        <DeferredRow key={part.id} part={part} />
      ))}
    </Section>
  );
}

const ROW = "flex min-h-8 w-full items-center gap-2 rounded-control px-1 text-left text-sm narrow:min-h-touch";

function PartRow({ part, total, onHover }: { part: Part; total: number; onHover: (id: string) => void }) {
  const percent = total > 0 ? (part.tokens / total) * 100 : 0;
  const body = (
    <>
      <span aria-hidden className={cn("size-2 flex-none rounded-full", fillOf(part))} />
      <span className="flex min-w-0 flex-1 items-center gap-0.5">
        <span className="truncate">{part.name}</span>
        {part.entries.length > 0 && (
          <ChevronRightIcon className="size-3.5 flex-none text-faint transition-transform duration-(--motion-fast) group-data-[panel-open]:rotate-90" />
        )}
      </span>
      <span className="flex-none tabular-nums">{exactNumber(part.tokens)}</span>
      <span className="w-9 flex-none text-right text-meta text-muted-foreground tabular-nums">
        {percent > 0 && percent < 1 ? "<1" : Math.round(percent)}%
      </span>
    </>
  );
  if (part.entries.length === 0) {
    return (
      <div className={ROW} onMouseEnter={() => onHover(part.id)}>
        {body}
      </div>
    );
  }
  return (
    <Collapsible>
      <CollapsibleTrigger
        className={cn(ROW, "group cursor-pointer transition-colors hover:bg-card focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none")}
        onMouseEnter={() => onHover(part.id)}
      >
        {body}
      </CollapsibleTrigger>
      <CollapsibleContent>
        <Entries part={part} />
      </CollapsibleContent>
    </Collapsible>
  );
}

function Entries({ part }: { part: Part }) {
  return (
    <ul className="mt-0.5 mb-1.5 ml-[13px] flex flex-col gap-0.5 border-l pl-3 text-meta text-muted-foreground">
      {part.entries.map((entry) => (
        <li key={entry.name} className="flex justify-between gap-3" title={entry.name}>
          <span className="min-w-0 truncate">{entry.name}</span>
          <span className="flex-none tabular-nums">{exactNumber(entry.tokens)}</span>
        </li>
      ))}
    </ul>
  );
}

/** Loaded only when the agent needs them, so not part of the window. */
function DeferredRow({ part }: { part: Part }) {
  const open = part.entries.length > 0;
  const body = (
    <>
      <LayersIcon aria-hidden className="size-4 flex-none self-start text-muted-foreground" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate">{part.name}</span>
        <span className="text-meta text-muted-foreground">Loaded on demand · Outside context</span>
      </span>
      <span className="flex-none self-start tabular-nums" title={`${exactNumber(part.tokens)} tokens`}>
        {compactNumber(part.tokens)}
      </span>
      {open && (
        <ChevronRightIcon className="size-4 flex-none self-start text-faint transition-transform duration-(--motion-fast) group-data-[panel-open]:rotate-90" />
      )}
    </>
  );
  const className = "flex w-full items-start gap-2.5 rounded-control border-t px-1 pt-3 text-left text-sm";
  if (!open) return <div className={className}>{body}</div>;
  return (
    <Collapsible>
      <CollapsibleTrigger className={cn(className, "group cursor-pointer pb-1 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none")}>
        {body}
      </CollapsibleTrigger>
      <CollapsibleContent>
        <Entries part={part} />
      </CollapsibleContent>
    </Collapsible>
  );
}

function RequestHistory({ points, window, buffer }: { points: readonly UsagePoint[]; window: number | null; buffer: number }) {
  const [hovered, setHovered] = useState<number | null>(null);
  const chart = requestChart(points, window, buffer);
  const { values, first, scale, guide } = chart;
  const latest = values.length - 1;
  const focus = hovered ?? latest;
  const shown = points.slice(-values.length);
  const number = first + focus;
  return (
    <Section title="Request history" aside={plural(points.length, "request")}>
      <div className="flex items-end justify-between gap-3">
        <div className="flex min-w-0 flex-col">
          <span className="text-2xl leading-tight font-semibold tabular-nums" title={`${exactNumber(values[focus]!)} tokens`}>
            {requestSize(values[focus]!)}
          </span>
          <span
            className="text-meta text-muted-foreground tabular-nums"
            title={window ? `${percentText((values[focus]! / window) * 100)}% of the window` : undefined}
          >
            {focus === latest ? "Latest request" : "Request"} · #{number}
          </span>
        </div>
        <span className="flex-none text-meta text-muted-foreground tabular-nums">{time(shown[focus]!.ts)}</span>
      </div>
      <div
        className="relative flex h-28 items-end gap-[2px]"
        role="img"
        aria-label={`Context per request, the latest ${compactNumber(values[latest]!)} tokens`}
        onMouseLeave={() => setHovered(null)}
      >
        {guide && (
          <div
            aria-hidden
            className="pointer-events-none absolute inset-x-0 border-t border-dashed border-muted-foreground/50"
            style={{ bottom: `${(guide.value / scale) * 100}%` }}
            title={`${guide.label} ${compactNumber(guide.value)}`}
          />
        )}
        {values.map((value, index) => (
          <div key={first + index} className="flex h-full min-w-0 flex-1 items-end" onMouseEnter={() => setHovered(index)}>
            <div
              className={cn(
                "w-full rounded-t-xs transition-colors duration-(--motion-fast)",
                index === focus ? "bg-primary" : index === latest ? "bg-primary/80" : "bg-primary/35",
              )}
              style={{ height: `${Math.max(2, (value / scale) * 100)}%` }}
            />
          </div>
        ))}
      </div>
      <div className="flex justify-between gap-2 text-meta text-faint tabular-nums">
        <span>#{first}</span>
        {guide && (
          <span className="flex min-w-0 items-center gap-1.5">
            <span aria-hidden className="w-3 flex-none border-t border-dashed border-muted-foreground/60" />
            <span className="truncate">
              {guide.label} {compactNumber(guide.value)}
            </span>
          </span>
        )}
        <span>#{first + latest}</span>
      </div>
    </Section>
  );
}

function Compactions({ compactions }: { compactions: ThreadStats["compactions"] }) {
  return (
    <Section title="Compactions" aside={plural(compactions.length, "time")}>
      {compactions
        .slice(-3)
        .reverse()
        .map(({ ts, compaction }) => (
          <Fact key={ts} label={`${time(ts)}${compaction.automatic ? " · auto" : ""}`}>
            {compaction.tokens_before != null && compaction.tokens_after != null
              ? `${compactNumber(compaction.tokens_before)} → ${compactNumber(compaction.tokens_after)}`
              : "—"}
          </Fact>
        ))}
    </Section>
  );
}

function Spent({ stats }: { stats: ThreadStats }) {
  const total = threadTotal(stats);
  const tokens = total.input_tokens + total.output_tokens + (total.cached_input_tokens ?? 0);
  if (tokens === 0) return null;
  return (
    <Section title="Spent in this thread">
      <Fact label="All sessions" title={`${exactNumber(tokens)} tokens`}>
        {compactNumber(tokens)} tokens
      </Fact>
    </Section>
  );
}
