// Folded, a group's heading tells what its hidden threads need.

import { ChevronRightIcon, FolderClosedIcon, FolderGit2Icon, FolderOpenIcon } from "lucide-react";
import type { CSSProperties, KeyboardEvent, ReactNode } from "react";

import { type GroupSummary, summaryText } from "../state/groups";
import { shownColor } from "../state/projectColor";
import type { ThreadGroup } from "../state/selectors";
import type { StatusTone } from "../state/status";
import { useApp } from "../state/store";
import { groupPlace } from "../state/threadList";
import { iconColorValue, ProjectIconView } from "../ui/kit/ProjectIcon";
import { StatusDot } from "../ui/kit/StatusMark";
import type { GroupAction } from "../ui/registry";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { cn } from "@/lib/utils";

export function GroupSection({
  group,
  folded,
  summary,
  actions,
  connected,
  dropOnTop,
  onFold,
  peek,
  children,
}: {
  group: ThreadGroup;
  folded: boolean;
  summary: GroupSummary | null;
  actions: readonly GroupAction[];
  connected: boolean;
  /** A thread dragged over the heading would become a root thread. */
  dropOnTop: boolean;
  onFold: (fold: boolean, all: boolean) => void;
  /** Stays in sight while folded: the selected thread. */
  peek: ReactNode;
  children: ReactNode;
}) {
  const { name } = groupPlace(group);
  const FolderIcon = group.kind === "repository" ? FolderGit2Icon : folded ? FolderClosedIcon : FolderOpenIcon;
  const applicable = actions.filter((action) => action.when?.(group) ?? true);

  const preview = useApp((state) => state.colorPreview);
  const color = group.kind === "project" ? shownColor(group.project, preview) : null;

  // Tree-view keys: Left folds or goes to the heading, Right unfolds or goes to the first row.
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const section = event.currentTarget;
    const target = event.target as HTMLElement;
    const heading = section.querySelector<HTMLElement>("[data-group-heading]");
    if (target === heading) {
      if (event.key === "ArrowLeft" && !folded) onFold(true, false);
      else if (event.key === "ArrowRight" && folded) onFold(false, false);
      else if (event.key === "ArrowRight") section.querySelector<HTMLElement>(".thread-row")?.focus();
      else return;
    } else if (event.key === "ArrowLeft" && target.classList.contains("thread-row")) {
      heading?.focus();
    } else return;
    event.preventDefault();
  };

  return (
    <Collapsible
      render={<section />}
      open={!folded}
      onOpenChange={(open, details) => onFold(!open, (details.event as MouseEvent | undefined)?.altKey ?? false)}
      data-tinted={color ? true : undefined}
      style={color ? ({ "--group-tint": `color-mix(in srgb, ${iconColorValue(color)} 12%, var(--panel))` } as CSSProperties) : undefined}
      className={cn(
        "group/section",
        color
          ? // Bleeds over the list's side padding, so the fill reaches both edges of the sidebar.
            "-mx-2 bg-(--group-tint) px-2 pt-0.5 pb-1"
          : [
              // A separator only parts two groups without a color.
              "not-first:mt-1 not-first:border-t not-first:border-border/70 not-first:pt-1",
              "[section[data-tinted]+&]:mt-0 [section[data-tinted]+&]:border-t-0 [section[data-tinted]+&]:pt-0.5",
              "[&:has(+section[data-tinted])]:pb-1",
            ],
      )}
      onKeyDown={onKeyDown}
    >
      <div
        data-group-top
        data-group={group.key}
        className={cn(
          "sticky top-0 z-10 flex items-center gap-0.5 pr-1",
          color ? "-mx-2 bg-(--group-tint) pr-3 pl-2" : "rounded-md bg-secondary",
          dropOnTop && (color ? "bg-[color-mix(in_srgb,var(--primary)_15%,var(--group-tint))]" : "bg-primary/15"),
        )}
      >
        <GroupMenu group={group} actions={applicable} connected={connected}>
          <CollapsibleTrigger
            data-group-heading
            className={cn(
              "flex w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 py-1.5 text-left text-compact font-semibold text-foreground",
              "outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
              color ? "hover:bg-foreground/6" : "hover:bg-card/70",
              group.kind !== "project" && "font-medium text-foreground/80",
            )}
            title={`${whereOf(group)}${
              summary ? `\n${summaryText(summary)}` : ""
            }\nAlt+click: fold or unfold every group`}
          >
            <ChevronRightIcon
              aria-hidden
              className={cn(
                "size-3.5 flex-none text-muted-foreground transition-transform duration-150 motion-reduce:transition-none",
                !folded && "rotate-90",
              )}
            />
            {group.kind === "project" ? (
              <ProjectIconView icon={group.project.icon} className="text-muted-foreground" />
            ) : (
              <FolderIcon aria-hidden className="size-3.5 flex-none text-muted-foreground" />
            )}
            <span className="min-w-[4ch] truncate">{name}</span>
            {group.kind === "repository" && group.ambiguous && (
              <span className="min-w-0 shrink-[2] truncate text-meta font-normal text-muted-foreground">{group.server}</span>
            )}
            {summary && <Summary summary={summary} />}
          </CollapsibleTrigger>
        </GroupMenu>
        {applicable.map((action) => {
            const pressed = action.pressed?.(group);
            return (
              <Button
                key={action.id}
                variant="ghost"
                size="icon-xs"
                disabled={!connected}
                // Folded, the summary needs the room: actions show only on hover.
                className={cn(
                  folded
                    ? "hidden group-has-[:focus-visible]/section:inline-flex group-hover/section:inline-flex"
                    : action.onHover && !pressed && "opacity-0 group-hover/section:opacity-100 focus-visible:opacity-100",
                  pressed && "bg-card text-foreground",
                )}
                aria-label={action.label(group)}
                aria-pressed={pressed}
                title={action.title}
                onClick={() => action.run(group)}
              >
                <action.icon />
              </Button>
            );
          })}
      </div>
      <CollapsibleContent
        className={cn(
          "h-(--collapsible-panel-height) overflow-hidden transition-[height] duration-150 ease-out",
          "data-ending-style:h-0 data-starting-style:h-0 motion-reduce:transition-none",
        )}
      >
        <div className="pt-0.5 pl-2">{children}</div>
      </CollapsibleContent>
      {peek && <div className="pl-2">{peek}</div>}
    </Collapsible>
  );
}

function whereOf(group: ThreadGroup): string {
  switch (group.kind) {
    case "project":
      return group.project.folders.join("\n");
    case "folder":
      return `${group.folder}\nNot in a project`;
    case "repository":
      return `${group.repository}\nOn ${group.server}`;
  }
}

/** Waiting comes first and stands out: an agent is stopped until the user answers it. */
function Summary({ summary }: { summary: GroupSummary }) {
  return (
    <span aria-label={summaryText(summary)} className="ml-auto flex flex-none items-center gap-1 pl-1 text-count font-medium tabular-nums">
      {summary.waiting > 0 && (
        <Pill className="bg-info text-background" tone="waiting" count={summary.waiting} inverted />
      )}
      {summary.failed > 0 && <Pill className="bg-destructive/12 text-destructive" tone="failed" count={summary.failed} />}
      {summary.active > 0 && <Pill className="bg-primary/12 text-primary" tone="running" count={summary.active} />}
      {summary.unread > 0 && (
        <Pill className="bg-foreground/10 text-foreground" count={summary.unread} />
      )}
      <span className="min-w-4 text-right text-muted-foreground group-has-[:focus-visible]/section:hidden group-hover/section:hidden">
        {summary.threads}
      </span>
    </span>
  );
}

/** Without a tone, a dot in the text's color: replies not read yet. */
function Pill({
  className,
  tone,
  count,
  inverted = false,
}: {
  className: string;
  tone?: StatusTone;
  count: number;
  inverted?: boolean;
}) {
  return (
    <span aria-hidden className={cn("inline-flex h-4 items-center gap-1 rounded-full px-1.5", className)}>
      {tone && !inverted ? (
        <StatusDot tone={tone} className="size-1.5" />
      ) : (
        <span className="inline-block size-1.5 flex-none rounded-full bg-current" />
      )}
      {count}
    </span>
  );
}

/** The group's actions again, on a right click or (on a phone) a long press on its heading. */
function GroupMenu({
  group,
  actions,
  connected,
  children,
}: {
  group: ThreadGroup;
  actions: readonly GroupAction[];
  connected: boolean;
  children: ReactNode;
}) {
  return (
    <ContextMenu>
      <ContextMenuTrigger render={<h2 className="min-w-0 flex-1 [-webkit-touch-callout:none]" />}>{children}</ContextMenuTrigger>
      {actions.length > 0 && (
        <ContextMenuContent className="min-w-52">
          {actions.map((action) => (
            <ContextMenuItem key={action.id} disabled={!connected} onClick={() => action.run(group)}>
              <action.icon />
              {action.label(group)}
            </ContextMenuItem>
          ))}
        </ContextMenuContent>
      )}
    </ContextMenu>
  );
}
