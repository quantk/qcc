// How serious a thread is: its mark, which is also the button to say so, and the choice in the
// field of a new one. The code host is never told.

import { ChevronDownIcon, CircleHelpIcon, ScanSearchIcon, UserRoundIcon } from "lucide-react";
import type { KeyboardEvent, ReactNode } from "react";

import type { Severity } from "../../api/protocol.gen";
import { SEVERITY_KEYS, severityPressed } from "../../state/cardKeys";
import { severityLabel } from "../../state/prereview";
import type { ReviewThread } from "../../state/reviewThreads";
import { StatusDot } from "../../ui/kit";
import { SeverityIcon, severityTone } from "./findings";
import { useReadOnly } from "./readOnly";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

type Rating = Severity | null;

const NONE = "none";
const nameOf = (severity: Rating): string => (severity ? severityLabel[severity] : "No severity");

/** `agents`: what the agent says of it, which picking the same goes back to. */
function SeverityChoice({ value, agents, keyed, pick }: { value: Rating; agents?: Severity; keyed?: boolean; pick: (severity: Rating) => void }) {
  return (
    <DropdownMenuRadioGroup value={value ?? NONE} onValueChange={(next: Severity | typeof NONE) => pick(next === NONE ? null : next)}>
      {SEVERITY_KEYS.map(({ key, severity }) => (
        <DropdownMenuRadioItem key={key} value={severity ?? NONE} closeOnClick>
          {severity ? <SeverityIcon severity={severity} className="size-4" /> : <span aria-hidden className="size-4 flex-none" />}
          {nameOf(severity)}
          {severity !== null && severity === agents && <span className="text-meta text-muted-foreground">by the agent</span>}
          {keyed && <Kbd className="ml-auto pointer-coarse:hidden">{key}</Kbd>}
        </DropdownMenuRadioItem>
      ))}
    </DropdownMenuRadioGroup>
  );
}

/** What the mark of a thread means, in words. */
function meaningOf({ severity, rated, begun }: ReviewThread): string {
  if (severity) return `${severityLabel[severity]}${rated ? ", set by you" : ""}`;
  switch (begun.by) {
    case "agent":
      return "Found by the pre-review";
    case "question":
      return "Your question";
    case "you":
      return "Your comment";
    case "person":
      return begun.name;
  }
}

function MarkIcon({ thread: { severity, begun } }: { thread: ReviewThread }) {
  if (severity) return <SeverityIcon severity={severity} className="size-4" />;
  if (begun.by === "agent") return <ScanSearchIcon aria-hidden className="size-4 text-muted-foreground" />;
  if (begun.by === "question") return <CircleHelpIcon aria-hidden className="size-4 text-muted-foreground" />;
  if (!begun.name) return <UserRoundIcon aria-hidden className="size-4 text-muted-foreground" />;
  return (
    <span aria-hidden className="grid size-4.5 place-items-center rounded-full bg-foreground/15 text-count leading-none font-semibold text-foreground uppercase">
      {[...begun.name][0]}
    </span>
  );
}

/** What the thread is known by at a glance, and the button to say how serious it is. */
export function ThreadMark({ thread, rate }: { thread: ReviewThread; rate: (severity: Rating) => void }) {
  const readOnly = useReadOnly();
  const { severity, news, agents } = thread;
  const meaning = meaningOf(thread);
  const said = `${meaning}${news ? ". New since you looked" : ""}`;
  const icon = (
    <span className="relative inline-flex">
      <MarkIcon thread={thread} />
      {news && <StatusDot tone="waiting" className="absolute -top-1 -right-1 ring-2 ring-card" />}
    </span>
  );
  if (readOnly) {
    return (
      <span role="img" aria-label={severity ? `Severity: ${said}` : said} title={said} className="inline-flex size-7 flex-none items-center justify-center">
        {icon}
      </span>
    );
  }
  const onKeyDown = (event: KeyboardEvent) => {
    const pressed = severityPressed(event.nativeEvent);
    if (pressed === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    rate(pressed);
  };
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger
          delay={300}
          render={
            <DropdownMenuTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={severity ? `Severity: ${said}. Change it` : `${said}. No severity, set it`}
                  className="flex-none"
                />
              }
            />
          }
        >
          {icon}
        </TooltipTrigger>
        <TooltipContent>{said}</TooltipContent>
      </Tooltip>
      <DropdownMenuContent className="w-auto min-w-48" aria-label="How serious it is" onKeyDown={onKeyDown}>
        <SeverityChoice value={severity ?? null} agents={agents} keyed pick={rate} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** In the field of a question or a comment, for the thread it begins. `focus`: where the keys go then. */
export function SeverityPicker(props: { value: Severity | undefined; disabled: boolean; pick: (severity: Severity | undefined) => void; focus: () => HTMLElement | null }) {
  const { value, disabled, pick, focus } = props;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        disabled={disabled}
        render={
          <Button
            variant={value ? "outline" : "ghost"}
            size="xs"
            title="How serious it is. Only you and your agent see it"
            aria-label={value ? `Severity: ${severityLabel[value].toLowerCase()}` : "Severity: none"}
            className={cn("touch-hit flex-none", value ? severityTone[value] : "text-muted-foreground")}
          />
        }
      >
        {value && <SeverityIcon severity={value} />}
        {value ? severityLabel[value] : "Severity"}
        <ChevronDownIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto min-w-40" finalFocus={focus}>
        <SeverityChoice value={value ?? null} pick={(severity) => pick(severity ?? undefined)} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** How serious it is and by whose word, for the line under an open card. Empty when nobody said. */
export function severityWords({ severity, rated, agents }: ReviewThread): ReactNode[] {
  if (!severity && !rated) return [];
  if (!rated) return [nameOf(severity ?? null)];
  return [`${nameOf(severity ?? null)}, set by you`, ...(agents ? [`the agent said ${severityLabel[agents]}`] : [])];
}
