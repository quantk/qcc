import { useEffect } from "react";

import { pressedLetter } from "../state/panelMenu";
import { showThreadBlock } from "../ui/blocks";
import { SectionHeading } from "../ui/kit/SectionHeading";
import type { Panel } from "../ui/panel";
import { GLANCE_TONE, type Glance, type GlanceCard, type ThreadBlock, type ThreadContext } from "../ui/registry";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { cn } from "@/lib/utils";

/** The first page of a side panel: what the thread has to show, and all that can be opened. */
export function PanelStart({ context, panel }: { context: ThreadContext; panel: Panel }) {
  const threadId = context.thread.id;
  const { offered, blocks } = panel;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.repeat || writes(event.target) || document.querySelector(OVERLAY)) return;
      const letter = pressedLetter(event);
      const asked = offered.find((entry) => letter !== null && entry.letter === letter);
      if (!asked) return;
      event.preventDefault();
      showThreadBlock(asked.block.id, threadId);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [offered, threadId]);
  return (
    <div className="mx-auto my-auto flex w-full max-w-120 flex-col gap-6 p-5">
      <section className="hidden flex-col gap-2 has-data-[slot=glance]:flex">
        <SectionHeading>In this thread</SectionHeading>
        {blocks.map(({ id, useGlance, icon }) => useGlance && <Cards key={id} id={id} icon={icon} useGlance={useGlance} context={context} />)}
      </section>
      {offered.length > 0 && (
        <section className="flex flex-col gap-2">
          <SectionHeading>Open</SectionHeading>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-2">
            {offered.map(({ block, title, letter }) => (
              <Button
                key={block.id}
                variant="outline"
                className="h-10 min-w-0 justify-start gap-2.5 bg-card px-3 font-normal narrow:h-11"
                title={block.hint}
                onClick={() => showThreadBlock(block.id, threadId)}
              >
                {block.icon && <block.icon className="text-muted-foreground" />}
                <span className="min-w-0 flex-1 truncate text-left">{title}</span>
                {letter && <Kbd className="narrow:hidden">{letter}</Kbd>}
              </Button>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}

/** What has the keys to itself while it is open. */
const OVERLAY = "[role=dialog], [role=alertdialog], [role=menu], [role=listbox]";

function writes(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && (target.isContentEditable || target.matches("input, textarea, select, webview"));
}

function Cards(props: {
  id: string;
  icon: ThreadBlock["icon"];
  useGlance: (context: ThreadContext) => Glance | null;
  context: ThreadContext;
}) {
  const { id, icon, useGlance, context } = props;
  const show = () => showThreadBlock(id, context.thread.id);
  return useGlance(context)?.cards?.map((card) => <Card key={card.key} card={card} icon={icon} show={card.open ?? show} />);
}

function Card({ card, icon: Icon, show }: { card: GlanceCard; icon: ThreadBlock["icon"]; show: () => void }) {
  const { title, text, tone } = card;
  return (
    <Button data-slot="glance" variant="outline" className="h-auto w-full min-w-0 justify-start gap-3 bg-card px-3 py-2.5 font-normal" onClick={show}>
      {Icon && <Icon className={cn("size-4.5 flex-none text-muted-foreground", tone && GLANCE_TONE[tone])} />}
      <span className="flex min-w-0 flex-1 flex-col items-start">
        <span className="max-w-full truncate">{title}</span>
        {text && <span className="max-w-full truncate text-xs text-muted-foreground tabular-nums">{text}</span>}
      </span>
    </Button>
  );
}
