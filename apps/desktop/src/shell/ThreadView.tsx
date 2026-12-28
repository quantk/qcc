import { PanelRightIcon } from "lucide-react";
import { type CSSProperties, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef } from "react";

import type { ThreadId } from "../api/protocol.gen";
import { useMediaQuery } from "../hooks/use-media-query";
import { useRoom } from "../hooks/use-room";
import { NARROW, SIDE_PANEL_WIDTH, THREAD_MIN, panelWidth } from "../state/layout";
import { tabsOf } from "../state/openTabs";
import { panelScroll, panelScrollKey } from "../state/panelScroll";
import { attentionLabel, attentionOf, childrenOf, findProvider, threadTitle } from "../state/selectors";
import { store, useApp } from "../state/store";
import { ResizeHandle, ThreadFiles } from "../ui/kit";
import { BlockContent, useSlot } from "../ui/blocks";
import { type Panel, usePanel } from "../ui/panel";
import { type ThreadContext, blockApplies, useUi } from "../ui/registry";
import { ZONE_FRAME } from "../ui/zones";
import { tailPath } from "../util/format";
import { PanelStart } from "./PanelStart";
import { PanelStrip } from "./PanelStrip";
import { ThreadTabBar } from "./ThreadTabBar";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/** What stays in sight of the thread under a panel that covers it. */
const OVERLAY_EDGE = 48;

/** What fills it (the conversation, the side panel's tabs and header controls) is contributed. */
export function ThreadView({ threadId }: { threadId: ThreadId }) {
  const threads = useApp((state) => state.threads);
  const thread = threads[threadId];
  const timeline = useApp((state) => state.timelines[threadId]);
  const loading = useApp((state) => state.loading || state.daemon.status !== "connected");
  const plugins = useApp((state) => state.allPlugins);
  const provider = useMemo(() => (thread ? findProvider(plugins, thread.provider) : undefined), [plugins, thread]);
  const children = useMemo(() => childrenOf(Object.values(threads), threadId), [threads, threadId]);
  useEffect(() => store().show(threadId), [threadId]);
  if (!thread) return <div className="empty">{loading ? "Loading…" : "This thread is not known to the daemon."}</div>;
  const parent = thread.parent ? threads[thread.parent] : undefined;
  return (
    <ThreadFiles thread={thread}>
      <ThreadFrame context={{ thread, timeline, provider, parent, children }} />
    </ThreadFiles>
  );
}

/**
 * The conversation with the side panel beside it, over it, or, expanded, in its place. The panel
 * is the same element in all three, so what it shows stays as it is.
 */
function ThreadFrame({ context }: { context: ThreadContext }) {
  const { thread } = context;
  const open = useApp((state) => state.sidePanel.open);
  const chosen = useApp((state) => state.sidePanel.width);
  const overlay = useApp((state) => state.sideOverlay);
  const expanded = useApp((state) => state.expanded[thread.id] ?? false);
  const threadTabs = useApp((state) => tabsOf(state.threadTabs, thread.id));
  const phone = useMediaQuery(NARROW);
  const { room, beside } = useRoom();
  const panel = usePanel(context, threadTabs);
  const centre = useSlot("thread.tabs").filter((block) => blockApplies(block, context));
  const shown = centre.find((block) => block.id === threadTabs.block) ?? centre[0];
  const panelOpen = expanded || (beside ? open : overlay);
  const covers = panelOpen && !expanded && !beside;
  const width = panelWidth(chosen, room);
  const frame = useRef<HTMLDivElement>(null);

  // Over the thread, the panel hides what is under it: Escape puts it away.
  useEffect(() => {
    if (!covers) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      store().toggleSidePanel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [covers]);

  const covered = [...centre, ...panel.blocks].flatMap((block) =>
    block.scope === "thread" && block.whenCovered ? [{ id: block.id, Rest: block.whenCovered }] : [],
  );
  const stands = panelOpen && !expanded && beside;
  // In the thread's own rows the strip is as tall as the header and the lines under them
  // meet. A phone's panel hides the whole header, so there it is a column of its own.
  const inRows = stands || (covers && !phone);
  // Beside the thread, the panel leaves it room; over it, a strip to see what is under.
  const place: CSSProperties = expanded
    ? { gridArea: "2 / 1 / 3 / -1" }
    : beside
      ? { gridArea: "1 / 2 / -1 / 3" }
      : {
          gridArea: phone ? undefined : "1 / 1 / -1 / -1",
          width: phone ? "100%" : width,
          maxWidth: `calc(100% - ${OVERLAY_EDGE}px)`,
        };
  return (
    <div
      ref={frame}
      className="relative grid min-h-0 flex-1 grid-rows-[auto_minmax(0,1fr)_auto]"
      style={{ gridTemplateColumns: stands ? `minmax(0, 1fr) min(${width}px, calc(100% - ${THREAD_MIN}px))` : "minmax(0, 1fr)" }}
    >
      <ThreadHeader context={context} panelOpen={panelOpen} expanded={expanded} />
      {!expanded && (
        <div className="thread min-w-0" style={{ gridArea: "2 / 1 / -1 / 2" }}>
          {centre.length > 1 && shown && <ThreadTabBar threadId={thread.id} blocks={centre} active={shown.id} />}
          {shown ? (
            <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
              <BlockContent block={shown} context={context} />
            </div>
          ) : (
            <div className="empty">Nothing to show for this thread.</div>
          )}
        </div>
      )}
      {panelOpen && (
        <aside
          key="panel"
          data-zone="panel"
          className={cn(
            ZONE_FRAME.panel,
            "min-h-0 min-w-0 bg-background",
            inRows ? "relative grid grid-cols-1 grid-rows-subgrid border-l" : "flex flex-col",
            covers && "z-20 border-l shadow-xl",
            covers && (phone ? "absolute inset-y-0 right-0" : "justify-self-end"),
          )}
          style={place}
          aria-label="Side panel"
        >
          {!expanded && !phone && (
            <ResizeHandle
              edge="left"
              width={width}
              bounds={SIDE_PANEL_WIDTH}
              room={() => (frame.current?.clientWidth ?? window.innerWidth) - (beside ? THREAD_MIN : OVERLAY_EDGE)}
              resize={store().setSidePanelWidth}
              reset={() => store().setSidePanelWidth(null)}
              label="Side panel width"
            />
          )}
          <PanelStrip context={context} panel={panel} expanded={expanded} hide={covers ? store().toggleSidePanel : null} />
          <PanelContent context={context} panel={panel} />
        </aside>
      )}
      {expanded && (
        <div className="min-w-0" style={{ gridArea: "3 / 1 / 4 / -1" }}>
          {covered.map(({ id, Rest }) => (
            <Rest key={id} {...context} />
          ))}
        </div>
      )}
    </div>
  );
}

function ThreadHeader({ context, panelOpen, expanded }: { context: ThreadContext; panelOpen: boolean; expanded: boolean }) {
  const { thread } = context;
  const actions = useUi((snapshot) => snapshot.actions).filter((action) => action.when?.(context) ?? true);
  const attention = attentionOf(thread);
  return (
    <header className={cn("thread-head min-w-0", ZONE_FRAME.main)} style={{ gridArea: expanded ? "1 / 1 / 2 / -1" : "1 / 1 / 2 / 2" }}>
      <div className="thread-head-main">
        <h1>
          <span className={`dot ${attention}`} title={attentionLabel[attention]} />
          <span className="truncate">{threadTitle(thread)}</span>
        </h1>
        <div className="thread-facts">
          <span className="path" title={thread.cwd}>
            {tailPath(thread.cwd, 70)}
          </span>
          {thread.environment && (
            <span title={`Made from ${thread.environment.source_dir}`}>
              {thread.environment.id} · {thread.environment.state}
            </span>
          )}
        </div>
      </div>
      <div className="thread-head-actions">
        {actions.map((action) => (
          <action.render key={action.id} {...context} />
        ))}
        <Button
          variant={panelOpen ? "secondary" : "ghost"}
          size="icon-sm"
          aria-pressed={panelOpen}
          title={expanded ? "Show the chat beside (Ctrl+B)" : panelOpen ? "Hide the side panel (Ctrl+B)" : "Show the side panel (Ctrl+B)"}
          onClick={store().toggleSidePanel}
        >
          <PanelRightIcon />
        </Button>
      </div>
    </header>
  );
}

function PanelContent({ context, panel }: { context: ThreadContext; panel: Panel }) {
  const { tab, pin } = panel;
  const id = tab?.tab.id ?? pin?.id ?? "";
  const block = pin ?? (tab && "block" in tab ? tab.block : null);
  return (
    <PanelScroll key={id} place={panelScrollKey(context.thread.id, id)}>
      {block ? (
        <BlockContent block={block} context={context} />
      ) : tab && "kind" in tab ? (
        <tab.kind.render {...context} params={tab.tab.params} tab={tab.tab} />
      ) : (
        <PanelStart context={context} panel={panel} />
      )}
    </PanelScroll>
  );
}

/**
 * Each tab, in each thread, comes back scrolled where it was left. A tab that scrolls a part of
 * itself (a header above a list) marks that part `data-panel-scroll`. What it shows may load
 * after it is drawn, so the place is sought again as the content grows, until the user scrolls.
 */
function PanelScroll({ place, children }: { place: string; children: ReactNode }) {
  const viewport = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = viewport.current;
    if (!element) return;
    const scroller = () => element.querySelector<HTMLElement>("[data-panel-scroll]") ?? element;
    const target = panelScroll.get(place);
    let seeking = target > 0;
    const stop = () => {
      seeking = false;
      grown.disconnect();
      changed.disconnect();
    };
    const seek = () => {
      if (!seeking) return;
      const current = scroller();
      current.scrollTop = target;
      if (current.scrollTop >= target - 1) stop();
    };
    const save = (event: Event) => {
      const current = scroller();
      if (!seeking && event.target === current) panelScroll.set(place, current.scrollTop);
    };
    const watch = () => {
      for (const child of scroller().children) grown.observe(child);
    };
    // A tab may draw its scrolled part only once its data is in.
    const grown = new ResizeObserver(() => seek());
    const changed = new MutationObserver(() => {
      watch();
      seek();
    });
    if (seeking) {
      watch();
      changed.observe(element, { childList: true, subtree: true });
      seek();
    }
    const inputs = ["wheel", "touchstart", "pointerdown", "keydown"] as const;
    for (const input of inputs) element.addEventListener(input, stop, { passive: true });
    element.addEventListener("scroll", save, { passive: true, capture: true });
    return () => {
      stop();
      for (const input of inputs) element.removeEventListener(input, stop);
      element.removeEventListener("scroll", save, { capture: true });
    };
  }, [place]);
  return (
    <div ref={viewport} className="row-[2/-1] flex min-h-0 flex-1 flex-col overflow-y-auto">
      {children}
    </div>
  );
}
