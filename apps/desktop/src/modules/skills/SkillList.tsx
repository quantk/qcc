import { ChevronDownIcon, ChevronRightIcon, InfoIcon, RefreshCwIcon } from "lucide-react";
import { type ReactNode, memo } from "react";

import type { SkillEntry } from "../../state/skills";
import { withSkillOff } from "../../state/skills";
import type { AgentMark } from "../../state/selectors";
import { store } from "../../state/store";
import { AgentMarkView } from "../../ui/kit/AgentMark";
import { cardClass } from "../../ui/kit/Card";
import { EmptyLine } from "../../ui/kit/EmptyState";
import { sectionLabel } from "../../ui/kit/SectionHeading";
import { plural } from "../../util/format";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";

export function setSkillOn(name: string, on: boolean) {
  void store().changeSettings((settings) => withSkillOff(settings, name, !on));
}

/** A source of skills: qcc's plugins or one agent, folded to its header. */
export function SkillGroup(props: {
  title: string;
  mark?: AgentMark;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** "4 skills", or what the agent answered instead. */
  count: string;
  /** The right of the header on a wide screen: how many are on, or the button to ask again. */
  aside?: ReactNode;
  info?: ReactNode;
  disabled?: boolean;
  children: ReactNode;
}) {
  const Chevron = props.open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <Collapsible
      open={props.open}
      onOpenChange={props.onOpenChange}
      className={cn("overflow-hidden", cardClass)}
      data-slot="skill-group"
    >
      <div className="flex min-h-touch items-center gap-item pr-2">
        <CollapsibleTrigger
          disabled={props.disabled}
          className="flex min-h-11 min-w-0 cursor-pointer items-center gap-2 py-2 pl-3 text-left disabled:cursor-default"
        >
          <Chevron className="size-4 flex-none text-muted-foreground" />
          {props.mark && <AgentMarkView mark={props.mark} className="text-muted-foreground" />}
          <span className="truncate font-semibold">{props.title}</span>
          <span className="flex-none text-meta text-muted-foreground narrow:hidden">{props.count}</span>
        </CollapsibleTrigger>
        {props.info && (
          <Popover>
            <PopoverTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon-xs"
                  className="flex-none text-faint narrow:hidden"
                  aria-label={`About ${props.title}'s skills`}
                />
              }
            >
              <InfoIcon />
            </PopoverTrigger>
            <PopoverContent align="start" className="w-72 text-sm">
              {props.info}
            </PopoverContent>
          </Popover>
        )}
        {/* The rest of the header folds too, without being a second button for a screen reader. */}
        <span
          aria-hidden
          className={cn("min-h-11 flex-1 self-stretch", !props.disabled && "cursor-pointer")}
          onClick={() => !props.disabled && props.onOpenChange(!props.open)}
        />
        <span className="hidden flex-none text-meta text-muted-foreground narrow:inline">{props.count}</span>
        {props.aside && <span className="flex items-center narrow:hidden">{props.aside}</span>}
      </div>
      <CollapsibleContent>{props.children}</CollapsibleContent>
    </Collapsible>
  );
}

export function RefreshButton(props: { name: string; loading: boolean; refresh: () => void }) {
  return (
    <Button
      variant="ghost"
      size="icon-sm"
      className="text-muted-foreground"
      aria-label={`Ask ${props.name} for its skills again`}
      title="Ask the agent again"
      disabled={props.loading}
      onClick={props.refresh}
    >
      <RefreshCwIcon className={props.loading ? "animate-spin" : undefined} />
    </Button>
  );
}

export function SkillRows({ children }: { children: ReactNode }) {
  return <ul className="flex flex-col divide-y border-t">{children}</ul>;
}

/** A part of a group's rows, such as the agent's built-in skills. */
export function RowsHeading({ children }: { children: ReactNode }) {
  return (
    <li role="presentation" className={cn("bg-muted/40 px-3 pt-2 pb-1", sectionLabel)}>
      {children}
    </li>
  );
}

/** A line in a group that is not a skill: asking, failed, none. */
export function GroupNote({ children }: { children: ReactNode }) {
  return <EmptyLine className="border-t px-3 py-3">{children}</EmptyLine>;
}

/** Memoized: a search redraws only the rows that come and go. */
export const SkillRow = memo(function SkillRow(props: {
  entry: SkillEntry;
  selected: boolean;
  open: (entry: SkillEntry) => void;
}) {
  const { entry, selected, open } = props;
  const switchable = entry.plugin !== undefined;
  return (
    <li
      data-slot="skill-row"
      data-selected={selected || undefined}
      className={cn(
        "flex min-h-touch cursor-pointer items-center gap-item pr-2 transition-colors duration-(--motion-fast) hover:bg-muted/50",
        selected && "bg-muted hover:bg-muted",
      )}
      onClick={() => open(entry)}
    >
      <button
        type="button"
        data-slot="skill-row-button"
        className="flex min-w-0 flex-1 cursor-pointer flex-col gap-0.5 py-2 pl-3 text-left focus-visible:outline-none"
        aria-current={selected || undefined}
        aria-label={`${entry.name}: open`}
      >
        <span className="flex min-w-0 items-center gap-1.5">
          <span className={cn("truncate text-sm font-medium", entry.off && "text-muted-foreground")}>{entry.name}</span>
          {entry.plugin && (
            <span className="max-w-40 flex-none truncate rounded-sm border px-1.5 text-meta leading-5 text-muted-foreground narrow:hidden">
              {entry.plugin}
            </span>
          )}
        </span>
        {entry.description && (
          <span className={cn("truncate text-muted-foreground", entry.off && "text-faint")} title={entry.description}>
            {entry.description}
          </span>
        )}
      </button>
      {entry.onRequest && (
        <span className="flex-none text-meta text-faint" title="Only threads that ask for it get it">
          on request
        </span>
      )}
      {switchable && (
        <Switch
          aria-label={`Offer ${entry.name} to agents`}
          title={entry.off ? "Off: no session gets it" : entry.onRequest ? "On for threads that ask for it" : "On: sessions get it"}
          checked={!entry.off}
          onClick={(event) => event.stopPropagation()}
          onCheckedChange={(on) => setSkillOn(entry.name, on)}
        />
      )}
      <ChevronRightIcon className="size-4 flex-none text-faint" aria-hidden />
    </li>
  );
});

export function skillCount(count: number): string {
  return plural(count, "skill");
}
