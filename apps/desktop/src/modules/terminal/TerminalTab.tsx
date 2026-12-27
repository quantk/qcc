import {
  ClipboardPasteIcon,
  CopyIcon,
  MessageSquareQuoteIcon,
  PowerIcon,
  SearchIcon,
  SquareTerminalIcon,
  TextSelectIcon,
  XIcon,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { Terminal, Thread } from "../../api/protocol.gen";
import { keyMode } from "../../state/keyMode";
import { openTabId } from "../../state/openTabs";
import { store } from "../../state/store";
import { TERMINAL_TAB, exitText, terminalName } from "../../state/terminals";
import { EmptyState, useAgentName } from "../../ui/kit";
import type { TabProps } from "../../ui/registry";
import { FindBar } from "./FindBar";
import { COPY_KEY, FIND_KEY, PASTE_KEY, TERMINAL_KEY } from "./keys";
import { closeTerminal, fail, idOf, openTerminal, takesFocus, useTerminals } from "./live";
import { Screen } from "./screen";
import { Button } from "@/components/ui/button";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import "@xterm/xterm/css/xterm.css";

export function TerminalTab({ thread, params }: TabProps) {
  const id = idOf(params);
  const terminal = useTerminals(({ all }) => all?.[id] ?? null);
  const connection = useTerminals(({ connection }) => connection);
  const told = useTerminals(({ all }) => all !== null);
  if (terminal) return <OpenTerminal key={`${id} ${connection}`} thread={thread} terminal={terminal} />;
  if (!told) return <p className="p-3 text-compact text-muted-foreground">Waiting for qccd…</p>;
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center p-4">
      <EmptyState icon={SquareTerminalIcon} title="This terminal is no more">
        Shells live in qccd and end with it.
        <Button size="sm" className="mx-auto mt-3" onClick={() => replace(thread.id, id)}>
          Open a new one
        </Button>
      </EmptyState>
    </div>
  );
}

function replace(thread: string, id: string): void {
  void openTerminal(thread).then(() => store().dropTabs(thread, [openTabId(TERMINAL_TAB, id)]));
}

function OpenTerminal({ thread, terminal }: { thread: Thread; terminal: Terminal }) {
  const host = useRef<HTMLDivElement>(null);
  const [screen, setScreen] = useState<Screen | null>(null);
  const [selected, setSelected] = useState(false);
  const [finding, setFinding] = useState(0);
  const [found, setFound] = useState({ active: 0, total: 0 });
  const [address, setAddress] = useState<string | null>(null);
  const { id } = terminal;
  const ended = Boolean(terminal.exited);
  const shownThread = useRef(thread);
  shownThread.current = thread;

  useEffect(() => {
    const made = new Screen(host.current!, id, {
      thread: () => shownThread.current,
      selected: setSelected,
      find: () => setFinding((times) => times + 1),
      found: setFound,
      pointed: setAddress,
    });
    setScreen(made);
    if (takesFocus(id) || (clickedTab() && keyMode.fieldsMayFocus())) made.focus();
    return () => made.dispose();
  }, [id]);
  useEffect(() => {
    if (ended) screen?.end();
  }, [screen, ended]);

  const name = terminalName(terminal);
  const quote = () => screen?.quote(name);
  return (
    <div className="flex min-h-0 flex-1 flex-col bg-card">
      <div className="flex h-9 flex-none items-center gap-1 border-b px-2 text-meta text-muted-foreground">
        <Whose terminal={terminal} />
        <span className="flex-1" />
        {selected && (
          <Button variant="ghost" size="xs" title="Add the selected text to the message" onClick={quote}>
            <MessageSquareQuoteIcon /> Add to message
          </Button>
        )}
        <Button variant="ghost" size="icon-xs" title={`Find (${FIND_KEY})`} onClick={() => setFinding((times) => times + 1)}>
          <SearchIcon />
        </Button>
      </div>
      <div className="relative flex min-h-0 flex-1 flex-col">
        <ContextMenu>
          <ContextMenuTrigger
            render={
              <div
                ref={host}
                data-terminal={id}
                title={address === null ? undefined : `${address}\nCtrl+click to open`}
                className="min-h-0 flex-1 overflow-hidden px-2 pt-1 font-mono text-compact"
              />
            }
          />
          <ContextMenuContent className="min-w-56">
            <ContextMenuItem disabled={!selected} onClick={() => screen?.copy()}>
              <CopyIcon /> Copy <ContextMenuShortcut>{COPY_KEY}</ContextMenuShortcut>
            </ContextMenuItem>
            <ContextMenuItem disabled={ended} onClick={() => setTimeout(() => screen?.paste(), AFTER_MENU_MS)}>
              <ClipboardPasteIcon /> Paste <ContextMenuShortcut>{PASTE_KEY}</ContextMenuShortcut>
            </ContextMenuItem>
            <ContextMenuItem disabled={!selected} onClick={() => setTimeout(quote, AFTER_MENU_MS)}>
              <MessageSquareQuoteIcon /> Add to message
            </ContextMenuItem>
            <ContextMenuItem onClick={() => screen?.selectAll()}>
              <TextSelectIcon /> Select all
            </ContextMenuItem>
            <ContextMenuItem onClick={() => setTimeout(() => setFinding((times) => times + 1), AFTER_MENU_MS)}>
              <SearchIcon /> Find <ContextMenuShortcut>{FIND_KEY}</ContextMenuShortcut>
            </ContextMenuItem>
            <ContextMenuSeparator />
            <ContextMenuItem onClick={() => store().closeTabs(thread.id, [openTabId(TERMINAL_TAB, id)])}>
              <PowerIcon /> Close the terminal
            </ContextMenuItem>
          </ContextMenuContent>
        </ContextMenu>
        {finding > 0 && screen && (
          <FindBar
            asked={finding}
            found={found}
            find={(text, options) => screen.findNext(text, options)}
            close={() => {
              screen.stopFinding();
              setFinding(0);
              screen.focus();
            }}
          />
        )}
      </div>
      {terminal.exited && (
        <div className="flex flex-none flex-wrap items-center gap-2 border-t px-3 py-2 text-compact" role="status">
          <span className="flex-1 text-muted-foreground">{exitText(terminal.exited)}. What it wrote stays until you close it.</span>
          <Button size="sm" onClick={() => void openTerminal(thread.id).then(() => closeTerminal(id))}>
            New terminal
          </Button>
          <Button size="sm" variant="outline" onClick={() => closeTerminal(id)}>
            Close
          </Button>
        </div>
      )}
    </div>
  );
}

/** A menu gives the focus back as it closes, after its item was chosen. */
const AFTER_MENU_MS = 50;

/** Whether the tab was pressed with the mouse, by one who then means to type. */
function clickedTab(): boolean {
  const { activeElement } = document;
  return activeElement?.closest("[data-tab-id]") !== null && activeElement !== null && !activeElement.matches(":focus-visible");
}

/** Who opened it, and what the agent does or may do there. */
function Whose({ terminal }: { terminal: Terminal }) {
  const agent = useAgentName(terminal.thread_id);
  const own = terminal.opened_by === "agent";
  const revoke = () => store().api.call("terminal.set_shared", { terminal: terminal.id, shared: false }).catch(fail);
  return (
    <span className="flex min-w-0 items-center gap-2" title={`${terminal.shell} in ${terminal.cwd}\n${TERMINAL_KEY} leaves the terminal and comes back`}>
      <span className="truncate">{own ? `Opened by ${agent}` : "Opened by you"}</span>
      {terminal.agent_active && (
        <span className="flex flex-none items-center gap-1.5 text-primary">
          <span aria-hidden className="size-2 animate-pulse rounded-full bg-primary motion-reduce:animate-none" />
          {agent} is working here
        </span>
      )}
      {!own && terminal.shared && (
        <span className="flex flex-none items-center gap-0.5">
          {agent} may type here
          <Button variant="ghost" size="icon-xs" title="Let it ask again" onClick={revoke}>
            <XIcon />
          </Button>
        </span>
      )}
    </span>
  );
}
