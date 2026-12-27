import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { useState } from "react";

import { BlockContent, BlockMenu, useSlot } from "../ui/blocks";
import { sectionLabel } from "../ui/kit/SectionHeading";
import type { AppBlock } from "../ui/registry";
import { isAppBlock } from "../ui/views";
import { readJson, saveJson } from "../util/storage";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { cn } from "@/lib/utils";

const OPENED = "qcc.sidebar-blocks-open";

/** By block id; a block not in it is open, unless it has a summary to stand for it folded. */
function readOpened(): Record<string, boolean> {
  const saved = readJson(OPENED);
  return saved && typeof saved === "object" && !Array.isArray(saved) ? (saved as Record<string, boolean>) : {};
}

/** Each block folds under its title and keeps to a part of the height, so the thread list stays usable. */
export function SidebarBlocks() {
  const blocks = useSlot("sidebar").filter(isAppBlock);
  if (blocks.length === 0) return null;
  return (
    <div className="flex max-h-[55%] min-h-0 flex-none flex-col overflow-y-auto border-t">
      {blocks.map((block) => (
        <SidebarBlock key={block.id} block={block} />
      ))}
    </div>
  );
}

/** Folded, a block with a `summary` shows it in one line in place of its title. */
function SidebarBlock({ block }: { block: AppBlock }) {
  const [open, setOpen] = useState(() => readOpened()[block.id] ?? !block.summary);
  const change = (next: boolean) => {
    setOpen(next);
    saveJson(OPENED, { ...readOpened(), [block.id]: next });
  };
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  const Summary = !open ? block.summary : undefined;
  return (
    <Collapsible open={open} onOpenChange={change} className="flex min-h-0 flex-col border-b last:border-b-0">
      <BlockMenu
        block={block}
        render={
          <CollapsibleTrigger
            aria-label={Summary ? `${block.title}: show in full` : undefined}
            className={cn("flex w-full items-center gap-1 px-3 py-1.5 text-left hover:text-foreground narrow:min-h-touch narrow:px-gutter", sectionLabel)}
          />
        }
      >
        <Chevron className="size-3.5 flex-none" />
        {Summary ? (
          <span className="min-w-0 flex-1 font-normal tracking-normal normal-case">
            <Summary />
          </span>
        ) : (
          block.title
        )}
      </BlockMenu>
      <CollapsibleContent className="flex max-h-80 min-h-0 flex-col overflow-y-auto">
        <BlockContent block={block} />
      </CollapsibleContent>
    </Collapsible>
  );
}
