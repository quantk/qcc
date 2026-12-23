import { ChartColumnIcon, CodeIcon, TableIcon } from "lucide-react";
import { useMemo, useState } from "react";

import { parseChart } from "../../state/chart";
import { ChartPlot, ChartTable } from "./ChartPlot";
import { Segmented } from "./HtmlPreview";

type View = "chart" | "table" | "source";

const VIEWS = [
  { id: "chart" as const, label: <><ChartColumnIcon /> Chart</> },
  { id: "table" as const, label: <><TableIcon /> Table</> },
  { id: "source" as const, label: <><CodeIcon /> Source</> },
];

/**
 * A ```chart block of a message. `pending` is a block still being written, whose JSON is
 * cut off: it waits quietly instead of calling that an error.
 */
export function ChartBlock({ source, pending }: { source: string; pending: boolean }) {
  const result = useMemo(() => parseChart(source), [source]);
  const [view, setView] = useState<View>("chart");
  const chart = "chart" in result ? result.chart : null;
  return (
    <figure className="my-2 overflow-hidden rounded-lg border bg-card">
      <div className="flex items-center gap-1.5 border-b px-3 py-1 text-xs text-muted-foreground">
        <span className="min-w-0 truncate">Chart</span>
        <span className="flex-1" />
        {chart && <Segmented label="Show" value={view} options={VIEWS} onChange={setView} />}
      </div>
      {!chart && pending ? (
        <div className="flex h-40 items-center justify-center text-xs text-faint" role="status">
          Drawing the chart…
        </div>
      ) : chart && view === "chart" ? (
        <ChartPlot chart={chart} />
      ) : chart && view === "table" ? (
        <ChartTable chart={chart} />
      ) : (
        <>
          {"error" in result && <p className="px-3 pt-2 text-xs text-destructive">Cannot draw the chart: {result.error}</p>}
          <pre className="m-0 max-h-96 overflow-auto rounded-none border-0 bg-transparent p-3 text-xs">
            <code>{source}</code>
          </pre>
        </>
      )}
    </figure>
  );
}
