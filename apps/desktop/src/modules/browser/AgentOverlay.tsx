// What is seen over a page while an agent uses it: a frame, its pointer, and who has the page. A
// sheet keeps the user's pointer off the page meanwhile, as two hands on one mouse only fight.

import { HandIcon, MousePointer2Icon } from "lucide-react";
import { useState } from "react";

import { type PageAgent, browser } from "../../api/browser";
import { type Fitted, type PageId, pageRef } from "../../state/browser";
import { store } from "../../state/store";
import { useAgentName } from "../../ui/kit";
import { errorMessage } from "../../util/format";
import { handBackNote, leaveHandBackNote, setHandBackNote, threadAgent, usePages } from "./pages";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";

const act = (what: Promise<void>) => void what.catch((error: unknown) => store().showError(errorMessage(error)));

export function AgentSheet({ agent, fitted, onTouch }: { agent: PageAgent; fitted: Fitted; onTouch: () => void }) {
  if (agent.control !== "agent") return null;
  return (
    <div data-slot="agent-sheet" className="absolute inset-0 overflow-hidden" onPointerDown={onTouch}>
      {agent.cursor && <Cursor at={agent.cursor} presses={agent.presses} fitted={fitted} />}
      <div className="absolute inset-0 border-3 border-primary" />
    </div>
  );
}

function Cursor({ at, presses, fitted }: { at: { x: number; y: number }; presses: number; fitted: Fitted }) {
  const left = fitted.left + at.x * fitted.width * fitted.scale;
  const top = fitted.top + at.y * fitted.height * fitted.scale;
  return (
    <div
      aria-hidden
      data-slot="agent-cursor"
      className="absolute top-0 left-0 transition-transform duration-150 ease-out motion-reduce:transition-none"
      style={{ transform: `translate(${left}px, ${top}px)` }}
    >
      {presses > 0 && (
        <span
          key={presses}
          className="absolute -top-3 -left-3 size-6 animate-ping rounded-full bg-primary/50 [animation-iteration-count:1] fill-mode-forwards motion-reduce:hidden"
        />
      )}
      {/* The icon's tip is a little inside its box. */}
      <MousePointer2Icon className="absolute -top-[3px] -left-[3px] size-6 fill-primary stroke-background stroke-[1.5] drop-shadow" />
    </div>
  );
}

/** `touched` goes up when the user tries the page while the agent has it. */
export function AgentPlate({ thread, id, agent, touched }: { thread: string; id: PageId; agent: PageAgent; touched: number }) {
  const name = useAgentName(thread);
  const note = usePages((state) => handBackNote(state, id));
  const question = usePages((state) => threadAgent(state, thread)?.question ?? null);
  const [busy, setBusy] = useState(false);
  const { control } = agent;
  const taken = control === "user";
  const said = taken ? "You have the page" : question ? `${name} waits for your answer` : `${name} is using this page`;
  const press = (what: Promise<void>) => {
    setBusy(true);
    act(what.finally(() => setBusy(false)));
  };
  return (
    <div className="pointer-events-none absolute inset-x-3 bottom-3 @container flex justify-center">
      <form
        data-slot="agent-plate"
        className={cn(
          "pointer-events-auto flex min-w-0 items-center gap-2.5 rounded-full border bg-popover py-1.5 pr-1.5 pl-3.5 text-sm text-popover-foreground shadow-lg",
          taken && "w-full max-w-xl",
        )}
        onSubmit={(event) => {
          event.preventDefault();
          if (!taken || busy) return;
          // A message that could not be sent leaves what was written, whatever was heard meanwhile.
          press(
            browser.handBack(pageRef(id), note).catch((error: unknown) => {
              setHandBackNote(id, note);
              throw error;
            }),
          );
        }}
        onBlur={(event) => {
          // Not for the focus moving to the button, or the whole window losing it.
          const stays = event.currentTarget.contains(event.relatedTarget) || event.currentTarget.contains(document.activeElement);
          if (!stays && !busy) leaveHandBackNote(id);
        }}
      >
        <span aria-hidden className={cn("size-2 flex-none rounded-full", taken ? "border border-muted-foreground" : "bg-primary")} />
        <span role="status" className={cn("min-w-0 truncate", taken && "flex-none @max-md:sr-only")} title={said}>
          {taken ? said : <>{name}<span className="@max-sm:hidden">{said.slice(name.length)}</span></>}
        </span>
        {taken && (
          <Input
            value={note}
            maxLength={2000}
            disabled={busy}
            className="h-7 flex-1 rounded-full"
            placeholder="What you did…"
            aria-label={`Tell ${name} what you did with the page (optional)`}
            onChange={(event) => setHandBackNote(id, event.target.value)}
          />
        )}
        <Button
          // Anew for each touch, to draw the eye again.
          key={touched}
          type={taken ? "submit" : "button"}
          variant="outline"
          size="sm"
          className={cn("flex-none rounded-full", touched > 0 && !taken && "animate-pulse border-primary [animation-iteration-count:2]")}
          disabled={busy}
          title={taken ? `Tell ${name} the page is its again, so that it goes on` : `${name} can still read the page, but no longer change it`}
          onClick={taken ? undefined : () => press(browser.takeOver(pageRef(id)))}
        >
          {!taken && <HandIcon />}
          {taken ? <span>Hand back<span className="@max-lg:sr-only"> to {name}</span></span> : "Take over"}
        </Button>
      </form>
    </div>
  );
}
