import { ArrowLeftIcon } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { DaemonState } from "../api/api";
import { useMediaQuery } from "../hooks/use-media-query";
import { NARROW } from "../state/layout";
import { type PhoneScreen, type TabPress, activeTab, phoneTabs, showsTabs } from "../state/phoneTabs";
import { sidebarColumn } from "../state/sidebar";
import { store, useApp } from "../state/store";
import { useSlot } from "../ui/blocks";
import { matchesShortcut, ui, useUi } from "../ui/registry";
import { leaveReviews, useSidebarMode } from "../ui/sidebarMode";
import { isAppBlock } from "../ui/views";
import { ZONE_FRAME } from "../ui/zones";
import { CommandPalette } from "./CommandPalette";
import { PhoneTabs } from "./PhoneTabs";
import { Rail } from "./Rail";
import { Sidebar } from "./Sidebar";
import { ThreadView } from "./ThreadView";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const PALETTE_SHORTCUT = "Ctrl+K";

function ConnectionBanner({ daemon }: { daemon: DaemonState }) {
  if (daemon.status === "connected") return null;
  return (
    <div className={`banner ${daemon.status}`} role="status">
      {daemon.status === "connecting" ? (
        <>Connecting to qccd…</>
      ) : (
        <>
          <strong>Not connected to qccd.</strong> {daemon.error}. Retrying…
        </>
      )}
    </div>
  );
}

export function App() {
  const daemon = useApp((state) => state.daemon);
  const selected = useApp((state) => state.selected);
  const error = useApp((state) => state.error);
  const notice = useApp((state) => state.notice);
  const noticeUndo = useApp((state) => state.noticeUndo);
  const commands = useUi((snapshot) => snapshot.commands);
  const Dialog = useUi((snapshot) => snapshot.dialog);
  const narrowBar = useUi((snapshot) => snapshot.narrowBar);
  const layers = useUi((snapshot) => snapshot.layers);
  const statusLines = useUi((snapshot) => snapshot.statusLines);
  const views = useSlot("views");
  const foot = useSlot("views.foot");
  const blocks = useUi((snapshot) => snapshot.blocks);
  const viewId = useApp((state) => state.view);
  // A screen opened by name (a command, a link) shows even when the user moved its block
  // out of the screens' list; only blocks that need nothing can fill the window.
  const shownView = blocks.filter(isAppBlock).find((block) => block.id === viewId) ?? views.find(isAppBlock) ?? foot.find(isAppBlock);
  const View = shownView?.render;
  const palette = useUi((snapshot) => snapshot.paletteShown);
  const sidebarWidth = useApp((state) => state.sidebarWidth);
  const sidebarCollapsed = useApp((state) => state.sidebarCollapsed);
  const narrow = useMediaQuery(NARROW);
  const listShown = useListShown(selected === null);
  const inReviews = useSidebarMode() === "reviews";
  const footViews = useMemo(() => foot.filter(isAppBlock), [foot]);
  const tabs = useMemo(() => phoneTabs(footViews.map((view) => view.id)), [footViews]);
  const screen: PhoneScreen = listShown.shown
    ? { kind: "list", reviews: inReviews }
    : selected
      ? { kind: "thread", id: selected }
      : { kind: "view", id: shownView?.id ?? "" };
  // Pressing the tab of the screen shown draws it afresh: out of what it opened inside, at its top.
  const [resets, setResets] = useState(0);
  useBackToList(narrow && screen.kind === "thread", listShown.show);
  const pressTab = (press: TabPress) => {
    if (press.kind === "list") {
      if (inReviews) leaveReviews();
      else listShown.show();
    }
    else if (press.kind === "list-top") document.querySelector(".thread-list")?.scrollTo({ top: 0, behavior: "smooth" });
    else if (press.kind === "open") store().openView(press.id);
    else if (press.kind === "reset") setResets((count) => count + 1);
  };

  useEffect(() => ui.listensFor(PALETTE_SHORTCUT), []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (matchesShortcut(event, PALETTE_SHORTCUT)) {
        event.preventDefault();
        ui.showPalette();
        return;
      }
      const command = commands.find((candidate) => candidate.shortcut && matchesShortcut(event, candidate.shortcut));
      if (!command) return;
      event.preventDefault();
      if (command.enabled?.() ?? true) command.run();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [commands]);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(store().dismissNotice, 8000);
    return () => clearTimeout(timer);
  }, [notice]);

  const content = selected ? (
    <ThreadView key={selected} threadId={selected} />
  ) : View ? (
    <View key={narrow ? `${shownView?.id}:${resets}` : undefined} />
  ) : (
    <div className="empty">Pick a thread on the left.</div>
  );

  return (
    <div
      className="app"
      style={{
        gridTemplateColumns: narrow
          ? "minmax(0, 1fr)"
          : `${sidebarColumn(sidebarCollapsed, sidebarWidth)}px minmax(0, 1fr)`,
        ...(statusLines.length > 0 && { gridTemplateRows: "minmax(0, 1fr) auto" }),
      }}
    >
      {narrow ? (
        // One column on a phone: the list, or what was opened from it with a way back. Fields
        // smaller than 16px make mobile Safari zoom in on focus.
        <main className="main [&_input]:text-base [&_textarea]:text-base">
          <ConnectionBanner daemon={daemon} />
          {narrowBar.map((item) => (
            <item.render key={item.id} />
          ))}
          {screen.kind === "list" ? (
            <div className="flex min-h-0 flex-1 flex-col *:flex-1 *:border-r-0">
              <Sidebar />
            </div>
          ) : screen.kind === "thread" ? (
            <>
              <div className="flex items-center border-b px-1 py-1">
                <Button variant="ghost" size="sm" onClick={leaveThread(listShown.show)}>
                  <ArrowLeftIcon /> {inReviews ? "Started reviews" : "Threads"}
                </Button>
              </div>
              {content}
            </>
          ) : (
            <div className="flex min-h-0 flex-1 flex-col">{content}</div>
          )}
          {showsTabs(screen) && (
            <PhoneTabs views={footViews} tabs={tabs} active={activeTab(screen, tabs)} onPress={pressTab} />
          )}
        </main>
      ) : (
        <>
          {sidebarCollapsed ? <Rail /> : <Sidebar />}
          <main data-zone="main" className={cn("main", selected === null && ZONE_FRAME.main)}>
            <ConnectionBanner daemon={daemon} />
            {content}
          </main>
        </>
      )}
      {statusLines.length > 0 && (
        <footer className="col-span-full min-w-0">
          {statusLines.map((line) => (
            <line.render key={line.id} />
          ))}
        </footer>
      )}
      {layers.map((layer) => (
        <layer.render key={layer.id} />
      ))}
      {Dialog && <Dialog close={ui.closeDialog} />}
      {palette && <CommandPalette commands={commands} close={() => ui.showPalette(false)} />}
      {notice && !error && (
        <div className={cn("toast notice", statusLines.length > 0 && "mb-6")} role="status">
          <span>{notice}</span>
          {noticeUndo && (
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                store().dismissNotice();
                noticeUndo();
              }}
            >
              Undo
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={store().dismissNotice}>
            Dismiss
          </Button>
        </div>
      )}
      {error && (
        <div className={cn("toast", statusLines.length > 0 && "mb-6")} role="alert">
          <span>{error}</span>
          <Button variant="outline" size="sm" onClick={store().dismissError}>
            Dismiss
          </Button>
        </div>
      )}
    </div>
  );
}

/**
 * On a narrow screen: whether the thread list fills it. Going anywhere (a thread, a
 * screen, back and forward) shows where it went; the back button, or what asks for the list,
 * shows the list again.
 */
function useListShown(initially: boolean): { shown: boolean; show: () => void } {
  const visits = useApp((state) => state.visits);
  const listAsked = useApp((state) => state.listAsked);
  const [shown, setShown] = useState(initially);
  const seen = useRef({ visits, listAsked });
  useEffect(() => {
    const { current } = seen;
    seen.current = { visits, listAsked };
    // Going somewhere and asking for the list there at once ends at the list.
    if (current.listAsked !== listAsked) setShown(true);
    else if (current.visits !== visits) setShown(false);
  }, [visits, listAsked]);
  const show = useCallback(() => setShown(true), []);
  return { shown, show };
}

/** Marks the history entry pushed for a thread opened on a phone. */
const THREAD_ENTRY = "qcc.phone-thread";

/**
 * A thread opened on a phone gets an entry of the browser's history, so the system's back
 * (Android's button and gesture, Safari's swipe from the left edge) leaves the thread for
 * the list instead of leaving the app.
 */
function useBackToList(inThread: boolean, showList: () => void) {
  useEffect(() => {
    if (!inThread) return;
    if ((history.state as Record<string, unknown> | null)?.[THREAD_ENTRY] !== true) {
      history.pushState({ ...(history.state as object | null), [THREAD_ENTRY]: true }, "");
    }
    const onPop = () => showList();
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, [inThread, showList]);
}

/** The header's back button goes through the same entry, so the history keeps no stale one. */
function leaveThread(showList: () => void) {
  return () => {
    if ((history.state as Record<string, unknown> | null)?.[THREAD_ENTRY] === true) history.back();
    else showList();
  };
}
