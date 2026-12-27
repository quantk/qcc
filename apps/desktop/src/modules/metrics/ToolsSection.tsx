import { useMemo, useState } from "react";

import type { ToolBucket } from "../../api/protocol.gen";
import { useMediaQuery } from "../../hooks/use-media-query";
import { NARROW } from "../../state/layout";
import type { Group, Row } from "../../state/metrics";
import {
  type KindFilter,
  type ToolRow,
  byServer,
  failureShare,
  kindLabel,
  ofKind,
  rowLabel,
  toolsOfBuckets,
} from "../../state/tools";
import { SectionHeading } from "../../ui/kit/SectionHeading";
import { compactNumber, elapsed, percent } from "../../util/format";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";

const KINDS: { value: KindFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "tools", label: "Tools" },
  { value: "mcp", label: "MCP" },
  { value: "skills", label: "Skills" },
  { value: "commands", label: "Programs" },
];

const LISTED = 25;
const ALL = "all";

/** "0s" would read as nothing. */
const duration = (ms: number) => (ms <= 0 ? "—" : ms < 1000 ? "<1s" : elapsed(ms));

export function ToolsSection({
  buckets,
  groups,
  groupOf,
  dimension,
}: {
  /** Already cut to the range shown. */
  buckets: readonly ToolBucket[];
  /** To narrow the counts to one group. */
  groups: readonly Row[];
  groupOf: (threadId: string) => Group;
  dimension: string;
}) {
  const narrow = useMediaQuery(NARROW);
  const [kind, setKind] = useState<KindFilter>("all");
  const [group, setGroup] = useState<string>(ALL);
  // A group from another dimension, or one gone from the range, means all of them.
  const scope = groups.some((row) => row.key === group) ? group : ALL;
  const rows = useMemo(
    () => toolsOfBuckets(buckets, scope === ALL ? undefined : (threadId) => groupOf(threadId).key === scope),
    [buckets, scope, groupOf],
  );
  const shown = ofKind(rows, kind);
  const servers = kind === "mcp" ? byServer(rows) : [];
  const items = [{ value: ALL, label: `Every ${dimension}` }, ...groups.map((row) => ({ value: row.key, label: row.label }))];

  return (
    <section className="flex flex-col gap-2" aria-label="Tools used">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <SectionHeading as="h2">What agents used</SectionHeading>
        <span className="flex-1" />
        <ToggleGroup
          size="sm"
          variant="outline"
          spacing={0}
          aria-label="Kind"
          className="narrow:w-full"
          value={[kind]}
          onValueChange={(values: unknown[]) => {
            const picked = KINDS.find((option) => option.value === values[0]);
            if (picked) setKind(picked.value);
          }}
        >
          {KINDS.map((option) => (
            <ToggleGroupItem
              key={option.value}
              value={option.value}
              className="data-pressed:bg-accent data-pressed:text-foreground narrow:h-9 narrow:flex-1"
            >
              {option.label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <Select items={items} value={scope} onValueChange={(value) => setGroup(String(value ?? ALL))}>
          <SelectTrigger size="sm" className="min-w-40 narrow:w-full" aria-label={`Narrow to one ${dimension}`}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {items.map((item) => (
              <SelectItem key={item.value} value={item.value}>
                {item.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      {servers.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {servers.map((server) => (
            <div key={server.server} className="rounded-card border bg-card px-3 py-2 text-sm">
              <div className="text-meta text-muted-foreground">{server.server}</div>
              <div className="tabular-nums">
                <span className="font-semibold">{compactNumber(server.calls)}</span> {server.calls === 1 ? "call" : "calls"} ·{" "}
                {server.tools} {server.tools === 1 ? "tool" : "tools"}
                {server.failed > 0 && ` · ${server.failed} failed`}
              </div>
            </div>
          ))}
        </div>
      )}
      {shown.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nothing of this kind was used in this range.</p>
      ) : narrow ? (
        <ToolList rows={shown} />
      ) : (
        <ToolTable rows={shown} />
      )}
    </section>
  );
}

function ToolTable({ rows }: { rows: readonly ToolRow[] }) {
  return (
    <div className="overflow-x-auto rounded-card border">
      <table className="w-full text-sm tabular-nums">
        <thead className="bg-muted text-meta text-muted-foreground">
          <tr className="[&>th]:px-3 [&>th]:py-1.5 [&>th]:text-right [&>th]:font-medium">
            <th className="text-left!">Name</th>
            <th className="text-left!">Kind</th>
            <th>Uses</th>
            <th>Threads</th>
            <th title="Failed, a command's non-zero exit included">Failed</th>
            <th title="Refused by the user when asked">Declined</th>
            <th>Average</th>
            <th>Longest</th>
          </tr>
        </thead>
        <tbody>
          {rows.slice(0, LISTED).map((row) => (
            <tr key={row.key} className="border-t [&>td]:px-3 [&>td]:py-1.5 [&>td]:text-right">
              <td className="max-w-80 truncate text-left!" title={row.name || undefined}>
                {rowLabel(row)}
              </td>
              <td className="text-left! text-muted-foreground">{kindLabel(row.kind)}</td>
              <td>{row.calls.toLocaleString("en")}</td>
              <td>{row.threads}</td>
              <td title={`${row.failed} failed, ${row.interrupted} interrupted`}>{percent(failureShare(row))}</td>
              <td>{row.declined || "—"}</td>
              <td>{duration(row.calls > 0 ? row.durationMs / row.calls : 0)}</td>
              <td>{duration(row.longestMs)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {rows.length > LISTED && (
        <More count={rows.length - LISTED} />
      )}
    </div>
  );
}

const More = ({ count }: { count: number }) => (
  <p className="border-t px-3 py-1.5 text-meta text-muted-foreground">and {count} more</p>
);

/** The table's columns as one line of facts under each name, for a phone's width. */
function ToolList({ rows }: { rows: readonly ToolRow[] }) {
  return (
    <div className="overflow-hidden rounded-card border">
      <ul className="flex flex-col">
        {rows.slice(0, LISTED).map((row) => {
          const facts = [
            `${row.threads} ${row.threads === 1 ? "thread" : "threads"}`,
            `${percent(failureShare(row))} failed`,
            row.declined ? `${row.declined} declined` : null,
            `avg ${duration(row.calls > 0 ? row.durationMs / row.calls : 0)}`,
            `longest ${duration(row.longestMs)}`,
          ].filter(Boolean);
          return (
            <li key={row.key} className="flex min-h-touch flex-col justify-center gap-0.5 border-t px-3 py-2 first:border-t-0">
              <span className="flex items-baseline gap-2 text-sm">
                <span className="min-w-0 flex-1 truncate" title={row.name || undefined}>
                  {rowLabel(row)}
                </span>
                <span className="font-medium tabular-nums">{row.calls.toLocaleString("en")}</span>
              </span>
              <span className="truncate text-meta text-muted-foreground tabular-nums">
                {kindLabel(row.kind)} · {facts.join(" · ")}
              </span>
            </li>
          );
        })}
      </ul>
      {rows.length > LISTED && <More count={rows.length - LISTED} />}
    </div>
  );
}
