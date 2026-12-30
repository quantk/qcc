import { ChartColumnIcon, CircleAlertIcon, CoinsIcon, type LucideIcon, RefreshCwIcon, RepeatIcon, TimerIcon } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";

import type { UsageHistoryResult, UsageToolsResult } from "../../api/protocol.gen";
import {
  type Dimension,
  OTHER,
  type Range,
  type Row,
  type Totals,
  addBucket,
  byDay,
  byGroup,
  cachedShare,
  emptyTotals,
  failureRate,
  groupOf,
  inRange,
  seriesSlots,
  shareOf,
  tokensOf,
  topThreads,
  turnsEnded,
} from "../../state/metrics";
import { threadTitle } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { EmptyLine, EmptyState, ScreenHeader, SectionHeading, cardClass } from "../../ui/kit";
import { compactNumber, elapsed, errorMessage, exactNumber, percent } from "../../util/format";
import { Ranking, averageText } from "./Ranking";
import { TokenChart, dayLabel } from "./TokenChart";
import { ToolsSection } from "./ToolsSection";
import { OTHER_FILL, SLOT_FILL, type Series, SeriesMark, slotFill } from "./parts";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { cn } from "@/lib/utils";

const RANGES: { value: Range; label: string; long: string }[] = [
  { value: 7, label: "7d", long: "Last 7 days" },
  { value: 30, label: "30d", long: "Last 30 days" },
  { value: 90, label: "90d", long: "Last 90 days" },
  { value: "all", label: "All", long: "All time" },
];

const TOP_THREADS = 8;

export function MetricsView() {
  const [history, setHistory] = useState<UsageHistoryResult | null>(null);
  const [tools, setTools] = useState<UsageToolsResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [range, setRange] = useState<Range>(30);
  const [dimension, setDimension] = useState<Dimension>("project");
  const threads = useApp((state) => state.threads);
  // Spending is filed by thread, so without the archived ones it would read as deleted.
  const pending = useApp((state) => state.archivePending);
  const projects = useApp((state) => state.projects);
  const plugins = useApp((state) => state.allPlugins);
  const connected = useApp((state) => state.daemon.status === "connected");

  const load = useCallback(() => {
    setLoading(true);
    const { api } = store();
    Promise.all([api.call("usage.history", {}), api.call("usage.tools", {})])
      .then(([history, tools]) => {
        setHistory(history);
        setTools(tools);
        setError(null);
      })
      .catch((failure: unknown) => setError(errorMessage(failure)))
      .finally(() => setLoading(false));
  }, []);

  // Read on opening, and again when the daemon comes back.
  useEffect(() => {
    if (connected) load();
  }, [connected, load]);

  const view = useMemo(() => {
    const buckets = history?.buckets ?? [];
    const now = Date.now();
    const known = { threads, projects, plugins };
    const keyOf = groupOf(dimension, known);
    const slots = seriesSlots(byGroup(buckets, keyOf));
    const shown = inRange(buckets, range, now);
    const rows = byGroup(shown, keyOf);
    const totals = emptyTotals();
    for (const bucket of shown) addBucket(totals, bucket);
    // Slot order, so the stack and the legend read the same way every time.
    const named = rows.filter((row) => slots.has(row.key)).sort((a, b) => slots.get(a.key)! - slots.get(b.key)!);
    const series: Series[] = named.map((row) => ({ key: row.key, label: row.label, fill: SLOT_FILL[slots.get(row.key)!]! }));
    if (rows.some((row) => !slots.has(row.key))) series.push({ key: OTHER, label: "Other", fill: OTHER_FILL });
    const keyed = (threadId: string) => {
      const group = keyOf(threadId);
      return slots.has(group.key) ? group : { key: OTHER, label: "Other" };
    };
    const agentOf = groupOf("agent", known);
    const days = byDay(shown, keyed, range, now);
    return {
      keyOf,
      tools: inRange(tools?.buckets ?? [], range, now),
      rows,
      series,
      totals,
      slots,
      days,
      agents: { rows: byGroup(shown, agentOf), slots: seriesSlots(byGroup(buckets, agentOf)) },
      top: topThreads(shown, TOP_THREADS),
    };
  }, [history, tools, range, dimension, threads, projects, plugins]);

  const first = view.days[0];
  const period =
    range === "all" && first ? `Since ${dayLabel(first.day)}` : RANGES.find((option) => option.value === range)!.long;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ScreenHeader
        title="Metrics"
        className="gap-x-6 narrow:gap-x-item"
        actions={
          <>
            <RangePicker value={range} choose={setRange} />
            <Button variant="outline" size="sm" disabled={loading || !connected} onClick={load} aria-label="Refresh">
              <RefreshCwIcon className={loading ? "animate-spin" : undefined} />
              <span className="narrow:hidden">Refresh</span>
            </Button>
          </>
        }
      />
      <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-6 py-5 narrow:gap-5 narrow:px-gutter narrow:py-4">
        {error && <div className="notice error">{error}</div>}
        {!history || pending ? (
          <EmptyLine>{loading || pending ? "Reading the journal…" : ""}</EmptyLine>
        ) : history.buckets.length === 0 ? (
          <EmptyState icon={ChartColumnIcon} title="No agent has reported spending yet." />
        ) : (
          <>
            <Summary totals={view.totals} />
            <TokenChart days={view.days} series={view.series} period={period} />
            <Ranking
              rows={view.rows}
              slots={view.slots}
              dimension={dimension}
              choose={setDimension}
              total={tokensOf(view.totals)}
            />
            <Mix totals={view.totals} agents={view.agents.rows} agentSlots={view.agents.slots} />
            <TopThreads top={view.top} />
            <ToolsSection buckets={view.tools} groups={view.rows} groupOf={view.keyOf} dimension={dimension} />
          </>
        )}
      </div>
    </div>
  );
}

/** Below the title on a phone, across the screen, so the four fit a thumb each. */
function RangePicker({ value, choose }: { value: Range; choose: (range: Range) => void }) {
  return (
    <ToggleGroup
      size="sm"
      variant="outline"
      spacing={0}
      aria-label="Range"
      className="narrow:order-last narrow:w-full"
      value={[String(value)]}
      onValueChange={(values: unknown[]) => {
        const picked = RANGES.find((option) => String(option.value) === values[0]);
        if (picked) choose(picked.value);
      }}
    >
      {RANGES.map((option) => (
        <ToggleGroupItem
          key={String(option.value)}
          value={String(option.value)}
          title={option.long}
          className="min-w-11 data-pressed:bg-accent data-pressed:text-foreground narrow:h-9 narrow:flex-1"
        >
          {option.label}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}

/** A share under 1% that is not nothing reads `<1%`, not a reassuring `0%`. */
const failedText = (totals: Totals) => {
  const rate = failureRate(totals);
  return rate !== null && rate > 0 && rate < 0.005 ? "<1%" : percent(rate);
};

type Tile = { label: string; value: string; note: string; title?: string; icon: LucideIcon; tone?: string };

function Summary({ totals }: { totals: Totals }) {
  const cached = cachedShare(totals);
  const tiles: Tile[] = [
    {
      label: "Tokens in + out",
      value: compactNumber(tokensOf(totals)),
      title: exactNumber(tokensOf(totals)),
      note: cached === null ? "no input yet" : `+${compactNumber(totals.cached)} cached`,
      icon: CoinsIcon,
    },
    {
      label: "Turns",
      value: exactNumber(turnsEnded(totals)),
      note: totals.turnsInterrupted ? `${exactNumber(totals.turnsInterrupted)} interrupted` : "none interrupted",
      icon: RepeatIcon,
    },
    {
      label: "Failed turns",
      value: failedText(totals),
      note: `${exactNumber(totals.turnsFailed)} failed`,
      icon: CircleAlertIcon,
      tone: turnsEnded(totals) > 0 && totals.turnsFailed === 0 ? "text-success" : undefined,
    },
    {
      label: "Agent time",
      value: elapsed(totals.workingMs),
      note: `${averageText(totals)} a turn`,
      icon: TimerIcon,
    },
  ];
  return (
    <div className="grid grid-cols-4 gap-group narrow:grid-cols-2">
      {tiles.map((tile) => (
        <div key={tile.label} className={cn("flex min-w-0 gap-2 px-4 py-3 narrow:px-3", cardClass)} title={tile.title}>
          <div className="flex min-w-0 flex-1 flex-col">
            <div className="truncate text-meta text-muted-foreground">{tile.label}</div>
            <div className={cn("text-2xl font-semibold tabular-nums narrow:text-xl", tile.tone)}>{tile.value}</div>
            <div className="truncate text-meta text-faint tabular-nums">{tile.note}</div>
          </div>
          <tile.icon aria-hidden className={cn("size-4 flex-none text-faint", tile.tone)} />
        </div>
      ))}
    </div>
  );
}

/**
 * How input splits into fresh and cached reads, and how spending splits among the agents,
 * each as one bar of parts with its legend.
 */
function Mix({ totals, agents, agentSlots }: { totals: Totals; agents: readonly Row[]; agentSlots: ReadonlyMap<string, number> }) {
  const read = totals.input + totals.cached + totals.output;
  const tokenParts = [
    { key: "input", label: "Input", value: totals.input, fill: "bg-chart-1" },
    { key: "cached", label: "Cached input", value: totals.cached, fill: OTHER_FILL },
    { key: "output", label: "Output", value: totals.output, fill: "bg-chart-2" },
  ];
  const all = tokensOf(totals);
  const agentParts = agents.map((row) => ({
    key: row.key,
    label: row.label,
    value: tokensOf(row.totals),
    fill: slotFill(agentSlots.get(row.key)),
  }));
  return (
    <div className="grid grid-cols-2 gap-group narrow:grid-cols-1">
      <PartsCard
        title="Tokens read and written"
        note="Some agents count cached input inside input; cached reads cost a fraction of fresh ones."
        parts={tokenParts}
        total={read}
      />
      <PartsCard title="Tokens by agent" note="In + out, under each thread's current agent." parts={agentParts} total={all} />
    </div>
  );
}

type Part = { key: string; label: string; value: number; fill: string };

function PartsCard({ title, note, parts, total }: { title: string; note: string; parts: readonly Part[]; total: number }) {
  const shown = parts.filter((part) => part.value > 0);
  return (
    <section className={cn("flex flex-col gap-item px-4 py-3 narrow:px-3", cardClass)} aria-label={title}>
      <SectionHeading as="h2">{title}</SectionHeading>
      <div className="flex h-2.5 gap-[2px] overflow-hidden rounded-full bg-muted" role="img" aria-label={describeParts(shown, total)}>
        {shown.map((part) => (
          <span key={part.key} className={cn("h-full min-w-[2px]", part.fill)} style={{ flexGrow: part.value, flexBasis: 0 }} />
        ))}
      </div>
      <ul className="flex flex-col gap-1 text-sm tabular-nums">
        {shown.map((part) => (
          <li key={part.key} className="flex items-center gap-2" title={exactNumber(part.value)}>
            <SeriesMark fill={part.fill} />
            <span className="min-w-0 flex-1 truncate">{part.label}</span>
            <span>{compactNumber(part.value)}</span>
            <span className="w-9 text-right text-meta text-muted-foreground">{percent(shareOf(part.value, total))}</span>
          </li>
        ))}
      </ul>
      <p className="text-meta text-faint">{note}</p>
    </section>
  );
}

const describeParts = (parts: readonly Part[], total: number) =>
  parts.map((part) => `${part.label} ${percent(shareOf(part.value, total))}`).join(", ");

function TopThreads({ top }: { top: readonly { threadId: string; totals: Totals }[] }) {
  const threads = useApp((state) => state.threads);
  if (top.length === 0) return null;
  const most = tokensOf(top[0]!.totals);
  return (
    <section className="flex flex-col gap-item">
      <SectionHeading as="h2">Threads that spent most</SectionHeading>
      <ul className="flex flex-col">
        {top.map(({ threadId, totals }) => {
          const thread = threads[threadId];
          return (
            <li key={threadId}>
              <Button
                variant="ghost"
                className="h-auto w-full justify-start gap-3 py-1.5 font-normal narrow:min-h-touch narrow:px-1"
                disabled={!thread}
                onClick={() => store().select(threadId)}
              >
                <span className="w-40 min-w-0 flex-none truncate text-left narrow:w-32">
                  {thread ? threadTitle(thread) : "Deleted thread"}
                </span>
                <span className="h-2 min-w-0 flex-1">
                  <span className="block h-full rounded-r-sm bg-chart-1" style={{ width: `${(tokensOf(totals) / most) * 100}%` }} />
                </span>
                <span className="w-14 flex-none text-right text-muted-foreground tabular-nums">
                  {compactNumber(tokensOf(totals))}
                </span>
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
