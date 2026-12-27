import { ChevronDownIcon } from "lucide-react";
import { useState } from "react";

import { useMediaQuery } from "../../hooks/use-media-query";
import { NARROW } from "../../state/layout";
import {
  type Dimension,
  type Row,
  type Totals,
  averageTurn,
  failureRate,
  shareOf,
  tokensOf,
  turnsEnded,
} from "../../state/metrics";
import { compactNumber, elapsed, exactNumber, percent } from "../../util/format";
import { SeriesMark, ShareBar, slotFill } from "./parts";
import { SectionHeading } from "../../ui/kit/SectionHeading";
import { Button } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";

export const DIMENSIONS: { value: Dimension; label: string; one: string }[] = [
  { value: "project", label: "Projects", one: "Project" },
  { value: "agent", label: "Agents", one: "Agent" },
  { value: "model", label: "Models", one: "Model" },
];

export const averageText = (totals: Totals) => {
  const average = averageTurn(totals);
  return average === null ? "—" : elapsed(average);
};

type Props = {
  rows: readonly Row[];
  slots: ReadonlyMap<string, number>;
  dimension: Dimension;
  choose: (dimension: Dimension) => void;
  total: number;
};

/**
 * Spending by project, agent or model, the largest first, each with its part of the whole:
 * a table on a wide screen, a list whose rows open to the details on a phone's. Also how to
 * read the chart without color.
 */
export function Ranking({ rows, slots, dimension, choose, total }: Props) {
  const narrow = useMediaQuery(NARROW);
  return (
    <section className="flex flex-col gap-item" aria-label="Spending by group">
      <div className="flex flex-wrap items-center justify-between gap-item">
        <SectionHeading as="h2">Where tokens went</SectionHeading>
        <Tabs value={dimension} onValueChange={(value) => choose(value as Dimension)} className="narrow:w-full">
          <TabsList className="narrow:w-full">
            {DIMENSIONS.map((option) => (
              <TabsTrigger key={option.value} value={option.value} className="px-3">
                {option.label}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
      </div>
      {narrow ? (
        <RankingList rows={rows} slots={slots} total={total} />
      ) : (
        <RankingTable rows={rows} slots={slots} total={total} dimension={dimension} />
      )}
    </section>
  );
}

function RankingTable({ rows, slots, total, dimension }: Omit<Props, "choose">) {
  const one = DIMENSIONS.find((option) => option.value === dimension)!.one;
  return (
    <div className="overflow-x-auto rounded-card border">
      <table className="w-full text-sm tabular-nums">
        <thead className="bg-muted text-meta text-muted-foreground">
          <tr className="[&>th]:px-3 [&>th]:py-1.5 [&>th]:text-right [&>th]:font-medium">
            <th className="text-left!">{one}</th>
            <th className="w-40 text-left!">Share of tokens</th>
            <th title="As the agent counts it; for some agents cached input is part of it">Input</th>
            <th>Cached</th>
            <th>Output</th>
            <th>Turns</th>
            <th>Failed</th>
            <th>Average turn</th>
            <th>Working</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            const fill = slotFill(slots.get(row.key));
            const share = shareOf(tokensOf(row.totals), total);
            return (
              <tr key={row.key} className="border-t [&>td]:px-3 [&>td]:py-2 [&>td]:text-right">
                <td className="max-w-64 text-left!">
                  <span className="flex items-center gap-2">
                    <SeriesMark fill={fill} />
                    <span className="truncate" title={row.label}>
                      {row.label}
                    </span>
                  </span>
                </td>
                <td className="text-left!" title={`${exactNumber(tokensOf(row.totals))} tokens in + out`}>
                  <span className="flex items-center gap-2">
                    <ShareBar share={share} fill={fill} className="flex-1" />
                    <span className="w-9 text-right text-meta text-muted-foreground">{percent(share)}</span>
                  </span>
                </td>
                <td title={exactNumber(row.totals.input)}>{compactNumber(row.totals.input)}</td>
                <td title={exactNumber(row.totals.cached)}>{compactNumber(row.totals.cached)}</td>
                <td title={exactNumber(row.totals.output)}>{compactNumber(row.totals.output)}</td>
                <td>{turnsEnded(row.totals)}</td>
                <td title={`${row.totals.turnsFailed} failed, ${row.totals.turnsInterrupted} interrupted`}>
                  {percent(failureRate(row.totals))}
                </td>
                <td>{averageText(row.totals)}</td>
                <td>{elapsed(row.totals.workingMs)}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function RankingList({ rows, slots, total }: Omit<Props, "choose" | "dimension">) {
  const [open, setOpen] = useState<string | null>(null);
  return (
    <ul className="flex flex-col overflow-hidden rounded-card border">
      {rows.map((row) => {
        const fill = slotFill(slots.get(row.key));
        const share = shareOf(tokensOf(row.totals), total);
        const expanded = open === row.key;
        const details = `metrics-row-${row.key}`;
        return (
          <li key={row.key} className="border-t first:border-t-0">
            <Button
              variant="ghost"
              aria-expanded={expanded}
              aria-controls={details}
              onClick={() => setOpen(expanded ? null : row.key)}
              className="h-auto min-h-touch w-full flex-col items-stretch justify-center gap-1.5 rounded-none px-3 py-2.5 text-left font-normal"
            >
              <span className="flex w-full items-center gap-2 text-sm">
                <SeriesMark fill={fill} />
                <span className="min-w-0 flex-1 truncate">{row.label}</span>
                <span className="font-medium tabular-nums">{compactNumber(tokensOf(row.totals))}</span>
                <span className="w-9 text-right text-meta text-muted-foreground tabular-nums">{percent(share)}</span>
                <ChevronDownIcon
                  aria-hidden
                  className={cn(
                    "size-4 flex-none text-faint transition-transform duration-(--motion-fast) ease-standard",
                    expanded && "rotate-180",
                  )}
                />
              </span>
              <ShareBar share={share} fill={fill} className="w-full" />
            </Button>
            {expanded && (
              <dl id={details} className="grid grid-cols-2 gap-x-4 gap-y-2 px-3 pt-1 pb-3 text-sm tabular-nums">
                <Detail label="Input" value={compactNumber(row.totals.input)} title={exactNumber(row.totals.input)} />
                <Detail label="Cached" value={compactNumber(row.totals.cached)} title={exactNumber(row.totals.cached)} />
                <Detail label="Output" value={compactNumber(row.totals.output)} title={exactNumber(row.totals.output)} />
                <Detail label="Turns" value={exactNumber(turnsEnded(row.totals))} />
                <Detail
                  label="Failed"
                  value={percent(failureRate(row.totals))}
                  title={`${row.totals.turnsFailed} failed, ${row.totals.turnsInterrupted} interrupted`}
                />
                <Detail label="Average turn" value={averageText(row.totals)} />
                <Detail label="Working" value={elapsed(row.totals.workingMs)} />
              </dl>
            )}
          </li>
        );
      })}
    </ul>
  );
}

function Detail({ label, value, title }: { label: string; value: string; title?: string }) {
  return (
    <div className="flex items-baseline justify-between gap-2 border-b border-dashed pb-1" title={title}>
      <dt className="text-meta text-muted-foreground">{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}
