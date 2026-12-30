// The marks a finding of the pre-review is known by.

import { InfoIcon, OctagonAlertIcon, TriangleAlertIcon } from "lucide-react";

import type { Finding, Severity } from "../../api/protocol.gen";
import { cn } from "@/lib/utils";

const SEVERITY = {
  high: { icon: OctagonAlertIcon, tone: "text-destructive" },
  medium: { icon: TriangleAlertIcon, tone: "text-warning" },
  low: { icon: InfoIcon, tone: "text-muted-foreground" },
} as const;

/** The colour of its word. */
export const severityTone: Record<Severity, string> = { high: SEVERITY.high.tone, medium: SEVERITY.medium.tone, low: "text-foreground" };

/** Without a `label` it is named by what it stands in. */
export function SeverityIcon({ severity, label, className }: { severity: Severity; label?: string; className?: string }) {
  const { icon: Icon, tone } = SEVERITY[severity];
  return (
    <span className="flex-none" title={label}>
      <Icon aria-label={label} aria-hidden={!label} className={cn("size-3.5", tone, className)} />
    </span>
  );
}

export function SeenMark({ finding }: { finding: Finding }) {
  return finding.seen ? (
    <span title="The agent says it saw this in the code">seen in code</span>
  ) : (
    <span className="text-warning" title="The agent did not confirm this in the code">
      a guess, not confirmed
    </span>
  );
}
