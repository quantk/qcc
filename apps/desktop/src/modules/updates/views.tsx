import { ArrowUpCircleIcon, ExternalLinkIcon, RefreshCwIcon } from "lucide-react";

import type { Release } from "../../state/updates";
import { relativeTime } from "../../util/format";
import { useNow } from "../../util/useNow";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { openExternal } from "../../ui/kit/openExternal";
import { checkForUpdates, useUpdates } from "./checker";

function openRelease(release: Release): void {
  openExternal(release.url);
}

/** At the foot of the sidebar, only while a newer release is out. */
export function UpdateButton() {
  const { update } = useUpdates();
  if (!update) return null;
  return (
    <div className="border-t border-border px-3 py-1.5">
      <Button
        size="sm"
        className="w-full"
        title="Open the release's page to download it"
        onClick={() => openRelease(update)}
      >
        <ArrowUpCircleIcon /> Update to v{update.version}
      </Button>
    </div>
  );
}

export function UpdateRailButton() {
  const { update } = useUpdates();
  if (!update) return null;
  const label = `Update to v${update.version}`;
  return (
    <Tooltip>
      <TooltipTrigger render={<Button size="icon-sm" aria-label={label} onClick={() => openRelease(update)} />}>
        <ArrowUpCircleIcon />
      </TooltipTrigger>
      <TooltipContent side="right">{label}</TooltipContent>
    </Tooltip>
  );
}

export function AboutSettings() {
  const { current, update, checking, checkedAt } = useUpdates();
  const now = useNow(60_000);
  return (
    <section className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 py-2">
      <div className="min-w-60 flex-1">
        <h4 className="text-sm font-semibold">qcc {current ? `v${current}` : ""}</h4>
        <p className="text-compact text-muted-foreground">{status(update, checkedAt, now)}</p>
      </div>
      <div className="flex shrink-0 items-center gap-2">
        <Button variant="outline" size="sm" disabled={checking} onClick={() => void checkForUpdates()}>
          <RefreshCwIcon className={checking ? "animate-spin" : undefined} /> Check now
        </Button>
        {update && (
          <Button size="sm" onClick={() => openRelease(update)}>
            <ExternalLinkIcon /> Open v{update.version}
          </Button>
        )}
      </div>
    </section>
  );
}

function status(update: Release | null, checkedAt: number | null, now: number): string {
  if (checkedAt === null) return "Looks for a newer release on GitHub at start and every hour.";
  const age = relativeTime(checkedAt, now);
  const checked = age === "now" ? "checked just now" : `checked ${age} ago`;
  return update ? `v${update.version} is out (${checked}).` : `The latest release (${checked}).`;
}
