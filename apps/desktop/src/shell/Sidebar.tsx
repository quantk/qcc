import {
  ArchiveIcon,
  ArrowLeftIcon,
  ArrowRightIcon,
  ChevronsDownUpIcon,
  ChevronsUpDownIcon,
  PlusIcon,
  SearchIcon,
  XIcon,
} from "lucide-react";
import { type KeyboardEvent, useEffect, useLayoutEffect, useMemo, useRef } from "react";

import type { Thread } from "../api/protocol.gen";

import { startsBranch, threadGroups, type ThreadGroup } from "../state/selectors";
import { groupSummary } from "../state/groups";
import { useMediaQuery } from "../hooks/use-media-query";
import { NARROW, SIDEBAR, THREAD_MIN } from "../state/layout";
import { store, useApp } from "../state/store";
import {
  groupPlace,
  groupRows,
  listPrefs,
  pinnedFirst,
  searchThreads,
  useListPrefs,
} from "../state/threadList";
import { useUi } from "../ui/registry";
import { ZONE_FRAME } from "../ui/zones";
import { ResizeHandle } from "../ui/kit";
import { plural } from "../util/format";
import { useNow } from "../util/useNow";
import { SidebarBlocks } from "./SidebarBlocks";
import { GroupSection } from "./SidebarGroup";
import { SidebarToggle } from "./SidebarToggle";
import { ThreadRow } from "./ThreadRow";
import { useScreens } from "./useScreens";
import { type DragState, useThreadDrag } from "./useThreadDrag";
import { ViewButton } from "./ViewButton";
import { Button } from "@/components/ui/button";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";
import { Toggle } from "@/components/ui/toggle";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/** Collapsing unmounts the list; this is where it was scrolled. */
let listScroll = 0;

export function Sidebar() {
  const newThread = useUi((snapshot) => snapshot.commands.find((command) => command.id === "thread.new"));
  const newProject = useUi((snapshot) => snapshot.commands.find((command) => command.id === "project.new"));
  const findShortcut = useUi((snapshot) => snapshot.commands.find((command) => command.id === "thread.find")?.shortcut);
  const groupActions = useUi((snapshot) => snapshot.groupActions);
  const footItems = useUi((snapshot) => snapshot.sidebarFoot);
  const threads = useApp((state) => state.threads);
  const projects = useApp((state) => state.projects);
  const history = useApp((state) => state.history);
  const seen = useApp((state) => state.seen);
  const selected = useApp((state) => state.selected);
  const collapsed = useApp((state) => state.collapsed);
  const connected = useApp((state) => state.daemon.status === "connected");
  const width = useApp((state) => state.sidebarWidth);
  const narrow = useMediaQuery(NARROW);
  const { top, bottom, current } = useScreens();
  const list = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    // A phone's list, drawn again on the way back to it, starts at its top.
    if (!narrow && list.current) list.current.scrollTop = listScroll;
  }, [narrow]);
  const archivedShown = useApp((state) => state.archivedShown);
  const pins = useListPrefs((prefs) => prefs.pins);
  const query = useListPrefs((prefs) => prefs.query);
  const now = useNow(30_000);
  const { drag, start, wasDragged } = useThreadDrag();

  // A plugin's own threads are reached through the plugin, not listed.
  const all = useMemo(() => Object.values(threads).filter((thread) => !thread.hidden), [threads]);
  const archivedCount = all.filter((thread) => thread.archived).length;
  const groups = useMemo(
    () => pinnedFirst(threadGroups(all, threads, projects, archivedShown), pins.groups),
    [all, threads, projects, archivedShown, pins.groups],
  );
  const searching = query !== null && query.trim() !== "";
  const found = useMemo(() => (searching ? searchThreads(all, query) : []), [searching, all, query]);

  const foldedGroups = useApp((state) => state.foldedGroups);
  const allFolded = groups.length > 0 && groups.every((group) => foldedGroups.has(group.key));

  const renderRow = (row: Parameters<typeof ThreadRow>[0]["row"], group: ThreadGroup, branch = false) => (
    <ThreadRow
      key={row.thread.id}
      row={row}
      branch={branch}
      place={groupPlace(group)}
      groupKey={group.key}
      pinned={pins.threads.has(row.thread.id)}
      now={now}
      drag={drag}
      onPointerDown={(event) => start(event, row.thread, group.threads, group.key)}
      wasDragged={wasDragged}
    />
  );

  return (
    <TooltipProvider delay={300}>
      <aside data-zone={narrow ? undefined : "list"} className={cn("sidebar relative", ZONE_FRAME.list)}>
        {/* A container: in a narrow sidebar "New thread" is left with its icon. */}
        <div className={cn("sidebar-head narrow:px-gutter", !narrow && "@container pl-[9px]")}>
          {!narrow && <SidebarToggle expanded />}
          <span className={cn("brand", !narrow && "ml-1")}>qcc</span>
          <span className="ml-2 flex gap-0.5">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Back"
              title="Back (Alt+Left)"
              disabled={history.index === 0}
              onClick={() => store().navigate(-1)}
            >
              <ArrowLeftIcon />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Forward"
              title="Forward (Alt+Right)"
              disabled={history.index >= history.places.length - 1}
              onClick={() => store().navigate(1)}
            >
              <ArrowRightIcon />
            </Button>
          </span>
          <span className="flex-1" />
          {/* On a phone the screens' buttons share the header's one line. */}
          {narrow &&
            top.map((view) => <ViewButton key={view.id} view={view} current={view.id === current} side="bottom" />)}
          {narrow && (
            <Button
              variant="ghost"
              size="icon-sm"
              className="mr-1"
              aria-label={query === null ? "Find a thread" : "Close the search"}
              aria-pressed={query !== null}
              onClick={() => (query === null ? listPrefs.openSearch() : listPrefs.setQuery(null))}
            >
              <SearchIcon />
            </Button>
          )}
          {newThread &&
            (narrow ? (
              <Button size="icon-sm" disabled={!connected} onClick={newThread.run} aria-label={newThread.title}>
                <PlusIcon />
              </Button>
            ) : (
              <Button
                size="sm"
                className="@max-[250px]:w-7 @max-[250px]:px-0"
                disabled={!connected}
                onClick={newThread.run}
                aria-label={newThread.title}
                title={newThread.shortcut ? `${newThread.title} (${newThread.shortcut})` : newThread.title}
              >
                <PlusIcon /> <span className="@max-[250px]:hidden">{newThread.title}</span>
              </Button>
            ))}
        </div>
        {!narrow && top.length > 0 && (
          <nav className="flex flex-wrap items-center gap-1 border-b border-border px-3 pb-2 narrow:px-gutter" aria-label="Screens">
            {top.map((view) => (
              <ViewButton key={view.id} view={view} current={view.id === current} side="bottom" />
            ))}
          </nav>
        )}
        {(!narrow || query !== null) && <SearchField query={query ?? ""} shortcut={findShortcut} />}
        <nav
          ref={list}
          className="thread-list"
          aria-label="Threads"
          onScroll={(event) => (listScroll = event.currentTarget.scrollTop)}
        >
          {searching ? (
            <SearchResults found={found} query={query} pins={pins.threads} now={now} />
          ) : (
            <>
              <div className="flex items-center gap-0.5 pr-1 pl-3">
                <span className="flex-1 text-meta text-muted-foreground">
                  {projects.length === 0 ? "Threads by folder" : "Projects"}
                </span>
                {groups.length > 1 && (
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    className="text-muted-foreground"
                    aria-label={allFolded ? "Expand all groups" : "Collapse all groups"}
                    title={`${allFolded ? "Expand" : "Collapse"} all (Alt+click a group's heading)`}
                    onClick={() => store().foldGroups(groups.map((group) => group.key), !allFolded)}
                  >
                    {allFolded ? <ChevronsUpDownIcon /> : <ChevronsDownUpIcon />}
                  </Button>
                )}
                {newProject && (
                  <Button
                    variant="ghost"
                    size="xs"
                    disabled={!connected}
                    onClick={newProject.run}
                    title="Group repositories and folders under one name"
                  >
                    <PlusIcon /> Project
                  </Button>
                )}
              </div>
              {groups.length === 0 && (
                <p className="hint">No threads yet.</p>
              )}
              {groups.map((group) => {
                const folded = foldedGroups.has(group.key);
                const rows = groupRows(group, { folded: false, collapsed, pins, selected });
                const peek = folded ? groupRows(group, { folded, collapsed, pins, selected }) : [];
                return (
                  <GroupSection
                    key={group.key}
                    group={group}
                    folded={folded}
                    summary={folded ? groupSummary(group.threads, seen) : null}
                    actions={groupActions}
                    connected={connected}
                    dropOnTop={
                      drag?.over?.target === null &&
                      !!drag.drop &&
                      "parent" in drag.drop &&
                      group.threads.some((thread) => thread.id === drag.id)
                    }
                    onFold={(fold, all) => store().foldGroups(all ? groups.map((each) => each.key) : [group.key], fold)}
                    peek={folded && peek.map((row) => renderRow(row, group))}
                  >
                    {group.kind === "project" && group.threads.length === 0 && <p className="hint">No threads yet.</p>}
                    {rows.map((row, index) =>
                      folded && row.thread.id === selected ? null : renderRow(row, group, startsBranch(rows, index)),
                    )}
                  </GroupSection>
                );
              })}
            </>
          )}
          {narrow && archivedCount > 0 && !searching && (
            <button
              type="button"
              className="mt-2 flex min-h-touch w-full items-center gap-item rounded-control border-0 bg-transparent px-3 text-left text-meta text-muted-foreground hover:bg-card"
              aria-pressed={archivedShown.all}
              onClick={() => store().showAllArchived(!archivedShown.all)}
            >
              <ArchiveIcon aria-hidden className="size-4 text-faint" />
              <span className="flex-1">
                {archivedShown.all ? "Hide archived" : "Archived"} · {archivedCount}
              </span>
            </button>
          )}
        </nav>
        <SidebarBlocks />
        {footItems.map((item) => (
          <item.render key={item.id} />
        ))}
        {/* On a phone these screens are the bottom tabs (`PhoneTabs`), and the archive a row of the list. */}
        {!narrow && (bottom.length > 0 || archivedCount > 0) && (
          <div className="flex items-center gap-1 border-t border-border px-3 py-1.5">
            <nav className="flex flex-1 flex-wrap items-center gap-1" aria-label="Setup">
              {bottom.map((view) => (
                <ViewButton key={view.id} view={view} current={view.id === current} side="top" />
              ))}
            </nav>
            {archivedCount > 0 && (
              <Tooltip>
                <TooltipTrigger
                  render={
                    <Toggle
                      size="sm"
                      className="gap-1 px-2 text-muted-foreground tabular-nums aria-pressed:bg-card aria-pressed:text-foreground"
                      aria-label={`Show archived threads (${archivedCount})`}
                      pressed={archivedShown.all}
                      onPressedChange={store().showAllArchived}
                    />
                  }
                >
                  <ArchiveIcon />
                  {archivedCount}
                </TooltipTrigger>
                <TooltipContent side="top">{archivedShown.all ? "Hide" : "Show"} archived threads</TooltipContent>
              </Tooltip>
            )}
          </div>
        )}
        {drag && <DragGhost drag={drag} />}
        {!narrow && (
          <ResizeHandle
            edge="right"
            width={width}
            bounds={SIDEBAR}
            room={() => window.innerWidth - THREAD_MIN}
            resize={store().setSidebarWidth}
            label="Thread list width"
          />
        )}
      </aside>
    </TooltipProvider>
  );
}

/** Searches every thread, the archived ones too, by title, folder and worktree. */
function SearchField({ query, shortcut }: { query: string; shortcut: string | undefined }) {
  const input = useRef<HTMLInputElement>(null);
  const focus = useListPrefs((prefs) => prefs.focusSearch);
  useEffect(() => {
    if (focus > 0) input.current?.focus();
  }, [focus]);
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    listPrefs.setQuery(query ? "" : null);
    if (!query) input.current?.blur();
  };
  return (
    <div className="px-3 pt-2 pb-1.5 narrow:px-gutter narrow:pt-0" role="search">
      <InputGroup className="h-7 narrow:h-9">
        <InputGroupAddon>
          <SearchIcon />
        </InputGroupAddon>
        <InputGroupInput
          ref={input}
          placeholder="Find a thread"
          aria-label="Find a thread by title, folder or branch, archived ones too"
          title={shortcut ? `Find a thread (${shortcut})` : undefined}
          value={query}
          onChange={(event) => listPrefs.setQuery(event.target.value)}
          onKeyDown={onKeyDown}
        />
        {query && (
          <InputGroupAddon align="inline-end">
            <InputGroupButton size="icon-xs" aria-label="Clear the search" onClick={() => listPrefs.setQuery("")}>
              <XIcon />
            </InputGroupButton>
          </InputGroupAddon>
        )}
      </InputGroup>
    </div>
  );
}

/** Flat, most relevant first; each row names its project, since no heading does. */
function SearchResults({
  found,
  query,
  pins,
  now,
}: {
  found: readonly Thread[];
  query: string;
  pins: ReadonlySet<string>;
  now: number;
}) {
  return (
    <section aria-label="Found threads">
      <p className="px-3 pb-1 text-meta text-muted-foreground" role="status">
        {found.length === 0
          ? `No thread matches “${query.trim()}”.`
          : plural(found.length, "thread")}
      </p>
      {found.map((thread) => (
        <ThreadRow
          key={thread.id}
          row={{ thread, depth: 0, children: 0, collapsed: false, hidden: 0, hiddenAttention: null }}
          place={null}
          groupKey={null}
          pinned={pins.has(thread.id)}
          now={now}
          drag={null}
          wasDragged={() => false}
        />
      ))}
    </section>
  );
}

function DragGhost({ drag }: { drag: DragState }) {
  const { drop } = drag;
  const what = !drop
    ? "Drop on a thread to put it under that one, between threads to move it next to them"
    : "refused" in drop
      ? drop.refused
      : drop.parent === null
        ? "Make it a thread of its own"
        : "Put it under this thread";
  return (
    <div
      className="pointer-events-none fixed z-50 max-w-72 rounded-md border border-border bg-popover px-2 py-1 text-xs shadow-md"
      style={{ left: drag.x + 14, top: drag.y + 10 }}
    >
      <div className="truncate font-medium text-foreground">{drag.title}</div>
      <div className={drop && "refused" in drop ? "text-destructive" : "text-muted-foreground"}>{what}</div>
    </div>
  );
}
