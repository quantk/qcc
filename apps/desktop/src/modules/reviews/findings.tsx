// The marks a finding of the pre-review is known by.

import { CheckIcon, CircleHelpIcon, InfoIcon, OctagonAlertIcon, TriangleAlertIcon } from "lucide-react";

import type { Finding, Severity } from "../../api/protocol.gen";
import { severityLabel } from "../../state/prereview";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";

const SEVERITY = {
  high: { icon: OctagonAlertIcon, tone: "text-destructive" },
  medium: { icon: TriangleAlertIcon, tone: "text-warning" },
  low: { icon: InfoIcon, tone: "text-muted-foreground" },
} as const;

/** Without a `label` it is named by what it stands in. */
export function SeverityIcon({ severity, label, className }: { severity: Severity; label?: string; className?: string }) {
  const { icon: Icon, tone } = SEVERITY[severity];
  return (
    <span className="flex-none" title={label}>
      <Icon aria-label={label} aria-hidden={!label} className={cn("size-3.5", tone, className)} />
    </span>
  );
}

export function SeverityBadge({ severity }: { severity: Severity }) {
  const { icon: Icon, tone } = SEVERITY[severity];
  return (
    <Badge variant="outline" className={cn("flex-none", tone)} title={`Severity: ${severityLabel[severity].toLowerCase()}`}>
      <Icon aria-hidden /> {severityLabel[severity]}
    </Badge>
  );
}

export function SeenMark({ finding }: { finding: Finding }) {
  return finding.seen ? (
    <span className="inline-flex flex-none items-center gap-1 whitespace-nowrap" title="The agent says it saw this in the code">
      <CheckIcon aria-hidden className="size-3.5" /> seen in code
    </span>
  ) : (
    <span className="inline-flex flex-none items-center gap-1 whitespace-nowrap text-warning" title="The agent did not confirm this in the code">
      <CircleHelpIcon aria-hidden className="size-3.5" /> a guess, not confirmed
    </span>
  );
}
