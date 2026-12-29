import { ArrowRightIcon, GitPullRequestArrowIcon, KeyRoundIcon, ListFilterIcon, LoaderCircleIcon, RefreshCwIcon, SearchIcon, TriangleAlertIcon } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import type { ReviewRef } from "../../api/protocol.gen";
import { REVIEW_FILTERS, type FilterId, type FiltersByTab, type ReviewFilters, filterGroups, filtered, readFilters, toggleFilter } from "../../state/reviewFilters";
import {
  type ReviewEntry,
  type ReviewGroup,
  type ReviewListState,
  type ReviewTab,
  type ReviewTrouble,
  entriesOf,
  entryKey,
  factsOf,
  groupsOf,
  isLink,
  matches,
  needsSetup,
  notesOf,
  reviewKey,
  stampOf,
  threadOf,
  troublesOf,
} from "../../state/reviews";
import { threadsIn } from "../../state/startedReviews";
import { store, useApp } from "../../state/store";
import { Card, DiffStat, EmptyLine, EmptyState, ScreenHeader, SectionHeading } from "../../ui/kit";
import { useUi } from "../../ui/registry";
import { errorMessage, relativeTime } from "../../util/format";
import { readJson, saveJson } from "../../util/storage";
import { useNow } from "../../util/useNow";
import { ApprovalsMark, ChecksMark, SourceMark } from "./parts";
import { FilterMenu, PickedFilters } from "./ReviewFilters";
import { ReviewPreview } from "./ReviewPreview";
import { reviewSources, reviews, useReviews } from "./reader";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";

const TABS: readonly { id: ReviewTab; title: string }[] = [
  { id: "forMe", title: "For me" },
  { id: "mine", title: "Mine" },
  { id: "all", title: "All open" },
];

/** "All open" asks every repository, so it is read when looked at and kept this long. */
const ALL_MAX_AGE_MS = 5 * 60_000;

/** Coming back from a review finds the screen as it was left. */
let left: { tab: ReviewTab; picked: ReviewRef | null; filters: FiltersByTab } = {
  tab: "forMe",
  picked: null,
  filters: readFilters(readJson(REVIEW_FILTERS)),
};

export function ReviewsView() {
  const { lists } = useReviews();
  const [tab, setTab] = useState(left.tab);
  const [picked, setPicked] = useState(left.picked);
  const [filtersOf, setFiltersOf] = useState(left.filters);
  const [query, setQuery] = useState("");
  const now = useNow(30_000);
  const connected = useApp((state) => state.daemon.status === "connected");
  const sources = useApp(reviewSources);
  const threads = useApp((state) => state.threads);
  const started = useMemo(() => threadsIn("reviews", threads).filter((thread) => thread.review && !thread.archived).length, [threads]);
  const scope = tab === "all" ? "inProjects" : "involvingMe";
  const list = lists[scope];
  useEffect(() => {
    left = { tab, picked, filters: filtersOf };
  }, [tab, picked, filtersOf]);
  useEffect(() => {
    if (connected && sources && tab === "all") void reviews.refresh("inProjects", { maxAge: ALL_MAX_AGE_MS });
  }, [connected, sources, tab]);

  const mine = useMemo(() => entriesOf(lists.involvingMe.result), [lists.involvingMe.result]);
  const entries = useMemo(() => entriesOf(list.result), [list.result]);
  const link = isLink(query) ? query.trim() : null;
  const found = useLink(link, setPicked);
  const words = link ? "" : query.trim();
  const filters = filtersOf[tab];
  const { groups, choices, hidden } = useMemo(() => {
    const all = groupsOf(tab, entries).flatMap((group) => group.entries);
    const matching = words ? all.filter((entry) => matches(entry, words)) : all;
    const passing = filtered(matching, filters);
    return {
      groups: groupsOf(tab, passing),
      choices: filterGroups(all, matching, filters),
      hidden: matching.length - passing.length,
    };
  }, [tab, entries, words, filters]);
  const setFilters = (next: ReviewFilters) => {
    const all = { ...filtersOf, [tab]: next };
    setFiltersOf(all);
    saveJson(REVIEW_FILTERS, all);
  };
  const toggle = (id: FilterId, value: string) => setFilters(toggleFilter(filters, id, value));
  const clear = () => setFilters({});
  const count = (of: ReviewTab) => {
    const known = of === "all" ? lists.inProjects.result : lists.involvingMe.result;
    if (!known) return null;
    return groupsOf(of, of === "all" ? entriesOf(known) : mine).reduce((sum, group) => sum + group.entries.length, 0);
  };
  const shown = picked ?? refOf(groups[0]?.entries[0]);
  const shownKey = shown && reviewKey(shown);
  const entry = entries.find((candidate) => entryKey(candidate) === shownKey) ?? mine.find((candidate) => entryKey(candidate) === shownKey);

  return (
    <div className="@container/reviews flex min-h-0 flex-1 flex-col">
      <ScreenHeader
        title="Reviews"
        actions={
          <span className="flex items-center gap-2 text-meta text-muted-foreground">
            {/* Elsewhere they stand beside this screen. */}
            {started > 0 && (
              <Button variant="outline" size="sm" className="hidden narrow:inline-flex" onClick={store().showList}>
                Started
                <span className="text-count text-muted-foreground tabular-nums">{started}</span>
                <ArrowRightIcon />
              </Button>
            )}
            {list.at !== null && <span>updated {updatedAgo(list.at, now)}</span>}
            <Button
              variant="ghost"
              size="icon-sm"
              title="Look again"
              aria-label="Look again"
              disabled={!connected || !sources || list.loading}
              onClick={() => {
                void reviews.refresh(scope, { fresh: true });
                if (shown) void reviews.open(shown, entry ? stampOf(entry.review) : null, true);
              }}
            >
              <RefreshCwIcon className={list.loading ? "animate-spin" : undefined} />
            </Button>
          </span>
        }
      />
      {!sources ? (
        <NoSource connected={connected} />
      ) : (
        <div className="flex min-h-0 flex-1">
          <div className={cn("flex min-w-0 flex-1 flex-col", picked && "@max-[899px]/reviews:hidden")}>
            <div className="flex flex-none flex-wrap items-center gap-3 px-6 pt-4 pb-3 narrow:px-gutter">
              <Tabs value={tab} onValueChange={(next) => setTab(next as ReviewTab)}>
                <TabsList>
                  {TABS.map(({ id, title }) => {
                    const number = count(id);
                    return (
                      <TabsTrigger key={id} value={id} className="px-2.5">
                        {title}
                        {number !== null && <span className="text-count text-muted-foreground tabular-nums">{number}</span>}
                      </TabsTrigger>
                    );
                  })}
                </TabsList>
              </Tabs>
              <div className="flex min-w-72 flex-1 items-center gap-2">
                <InputGroup className="min-w-0 flex-1">
                  <InputGroupAddon>
                    {found.state === "looking" ? <LoaderCircleIcon className="animate-spin" /> : <SearchIcon />}
                  </InputGroupAddon>
                  <InputGroupInput
                    value={query}
                    placeholder="Search, or paste a link"
                    aria-label="Search the reviews, or paste a link to one"
                    onChange={(event) => setQuery(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === "Escape" && query) {
                        event.preventDefault();
                        setQuery("");
                      }
                    }}
                  />
                </InputGroup>
                <FilterMenu groups={choices} toggle={toggle} />
              </div>
            </div>
            <PickedFilters filters={filters} hidden={hidden} toggle={toggle} clear={clear} />
            <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 pb-10 narrow:px-gutter">
              {found.state === "missing" && <EmptyLine>{found.message}</EmptyLine>}
              <Troubles list={list} />
              <List
                list={list}
                tab={tab}
                words={words}
                groups={groups}
                hidden={hidden}
                clear={clear}
                now={now}
                shown={shownKey}
                pick={(chosen) => setPicked(refOf(chosen))}
              />
              {notesOf(list.result).map((note) => (
                <EmptyLine key={note}>{note}</EmptyLine>
              ))}
            </div>
          </div>
          {shown && (
            <aside
              aria-label="The review"
              className={cn(
                "flex min-h-0 min-w-0 flex-col border-l bg-background @min-[900px]/reviews:w-[42%] @min-[900px]/reviews:max-w-2xl @min-[900px]/reviews:flex-none @max-[899px]/reviews:flex-1 @max-[899px]/reviews:border-l-0",
                !picked && "@max-[899px]/reviews:hidden",
              )}
            >
              <ReviewPreview key={shownKey} at={shown} entry={entry} back={picked ? () => setPicked(null) : null} />
            </aside>
          )}
        </div>
      )}
    </div>
  );
}

const refOf = (entry: ReviewEntry | undefined): ReviewRef | null =>
  entry ? { plugin: entry.plugin, id: entry.review.id } : null;

function updatedAgo(at: number, now: number): string {
  const time = relativeTime(at, now);
  return time === "now" ? "just now" : `${time} ago`;
}

type Found = { state: "none" | "looking" } | { state: "missing"; message: string };

/** A pasted link is looked up by the plugins and shown in the preview. */
function useLink(link: string | null, show: (at: ReviewRef) => void): Found {
  const [found, setFound] = useState<Found>({ state: "none" });
  useEffect(() => {
    if (!link) return setFound({ state: "none" });
    let current = true;
    setFound({ state: "looking" });
    store()
      .api.call("review.find", { url: link })
      .then(
        (answer) => {
          if (!current) return;
          if (answer.found) show(answer.found);
          setFound(
            answer.found
              ? { state: "none" }
              : { state: "missing", message: "This link leads to no review on a server named in the settings of the plugins." },
          );
        },
        (error: unknown) => current && setFound({ state: "missing", message: errorMessage(error) }),
      );
    return () => {
      current = false;
    };
  }, [link, show]);
  return found;
}

function NoSource({ connected }: { connected: boolean }) {
  return (
    <div className="p-6 narrow:p-gutter">
      <EmptyState icon={GitPullRequestArrowIcon} title={connected ? "No plugin lists reviews" : "Not connected"}>
        {connected
          ? "Turn on a plugin for the server your team reviews on, such as GitLab, in the Plugins tab of the settings."
          : "The reviews come once qccd answers."}
      </EmptyState>
    </div>
  );
}

function Troubles({ list }: { list: ReviewListState }) {
  // With nothing else to show they fill the screen instead.
  const troubles = needsSetup(list.result) && entriesOf(list.result).length === 0 ? [] : troublesOf(list.result);
  if (troubles.length === 0 && (!list.error || !list.result)) return null;
  return (
    <div className="flex flex-col gap-2">
      {list.error && list.result && <TroubleLine message={`The list could not be read again: ${list.error}`} />}
      {troubles.map((trouble) => (
        <TroubleLine key={`${trouble.plugin} ${trouble.server ?? ""}`} message={trouble.message} trouble={trouble} />
      ))}
    </div>
  );
}

function TroubleLine({ message, trouble }: { message: string; trouble?: ReviewTrouble }) {
  return (
    <div className="flex items-center gap-2 rounded-control border bg-muted/40 px-3 py-2 text-compact" role="status">
      <TriangleAlertIcon aria-hidden className={cn("size-4 flex-none", trouble?.kind === "setup" ? "text-muted-foreground" : "text-warning")} />
      <span className="min-w-0 flex-1 wrap-anywhere">{message}</span>
      {trouble?.kind === "setup" && <SetUp plugin={trouble.plugin} />}
    </div>
  );
}

function SetUp({ plugin }: { plugin: string }) {
  const open = useUi((snapshot) => snapshot.pluginSettingsOpener);
  if (!open) return null;
  return (
    <Button variant="outline" size="sm" onClick={() => open(plugin)}>
      Set up
    </Button>
  );
}

const NOTHING: Record<ReviewTab, { title: string; text: string }> = {
  forMe: { title: "Nothing waits for you", text: "Reviews you are asked for show up here." },
  mine: { title: "You have none open", text: "What you open for others to review shows up here." },
  all: { title: "Nothing open", text: "What is open in the repositories of your qcc projects shows up here." },
};

function List(props: {
  list: ReviewListState;
  tab: ReviewTab;
  words: string;
  groups: readonly ReviewGroup[];
  /** How many the filters hide. */
  hidden: number;
  clear: () => void;
  now: number;
  shown: string | null;
  pick: (entry: ReviewEntry) => void;
}) {
  const { list, tab, words, groups, hidden, clear } = props;
  if (!list.result) {
    if (list.error) {
      return (
        <EmptyState icon={TriangleAlertIcon} title="The reviews could not be read">
          {list.error}
        </EmptyState>
      );
    }
    return (
      <EmptyLine className="flex items-center gap-2">
        <LoaderCircleIcon aria-hidden className="size-4 animate-spin" /> Asking for the reviews…
      </EmptyLine>
    );
  }
  if (groups.length > 0) return groups.map((group) => <Group key={group.id} group={group} {...props} />);
  if (hidden > 0) {
    return (
      <EmptyState icon={ListFilterIcon} title="The filters hide everything here">
        <span className="flex flex-col items-center gap-3">
          <span>
            {hidden === 1 ? "One review" : `${hidden} reviews`}
            {words && ` that ${hidden === 1 ? "matches" : "match"} “${words}”`} would be here without them.
          </span>
          <Button variant="outline" size="sm" onClick={clear}>
            Clear filters
          </Button>
        </span>
      </EmptyState>
    );
  }
  if (words) return <EmptyLine>Nothing here matches “{words}”.</EmptyLine>;
  const troubles = troublesOf(list.result);
  if (needsSetup(list.result)) {
    return (
      <EmptyState icon={KeyRoundIcon} title="qcc cannot read your reviews yet">
        <span className="flex flex-col items-center gap-3">
          {troubles.map(({ plugin, server, message }) => (
            <span key={`${plugin} ${server}`}>{message}</span>
          ))}
          <SetUp plugin={troubles[0]!.plugin} />
        </span>
      </EmptyState>
    );
  }
  // A server that failed may well have some.
  if (troubles.some((trouble) => trouble.kind === "trouble")) return null;
  return (
    <EmptyState icon={GitPullRequestArrowIcon} title={NOTHING[tab].title}>
      {NOTHING[tab].text}
    </EmptyState>
  );
}

function Group({ group, now, shown, pick }: { group: ReviewGroup; now: number; shown: string | null; pick: (entry: ReviewEntry) => void }) {
  return (
    <section className="flex flex-col gap-2">
      <SectionHeading as="h2" count={group.entries.length}>
        {group.title}
      </SectionHeading>
      <Card as="div" className={cn("flex flex-none flex-col divide-y overflow-hidden", group.quiet && "opacity-70")}>
        {group.entries.map((entry) => (
          <Row key={entryKey(entry)} entry={entry} now={now} current={entryKey(entry) === shown} pick={pick} />
        ))}
      </Card>
    </section>
  );
}

function Row({ entry, now, current, pick }: { entry: ReviewEntry; now: number; current: boolean; pick: (entry: ReviewEntry) => void }) {
  const { review, source, plugin } = entry;
  const opened = useApp((state) => threadOf(state.threads, { plugin, id: review.id }) !== undefined);
  const { additions, deletions, checks, approvals } = review;
  return (
    <button
      type="button"
      className={cn(
        "flex w-full items-start gap-3 rounded-none border-0 bg-transparent px-3 py-2.5 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset",
        current && "bg-accent",
      )}
      aria-current={current}
      onClick={() => pick(entry)}
    >
      <span className="mt-px">
        <SourceMark source={source} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex min-w-0 items-baseline gap-2 text-sm">
          <span className="min-w-0 truncate font-medium" title={review.title}>
            {review.title}
          </span>
          <span className="flex-none text-meta text-muted-foreground">{review.label}</span>
          {review.draft && <Badge variant="outline">draft</Badge>}
          {opened && (
            <Badge variant="secondary" title="It is open as a thread">
              opened
            </Badge>
          )}
        </span>
        <span className="truncate text-meta text-muted-foreground">{[review.repository, review.author, ...factsOf(entry, now)].join(" · ")}</span>
      </span>
      <span className="flex flex-none flex-col items-end gap-0.5 text-meta tabular-nums">
        {additions != null && deletions != null && <DiffStat additions={additions} deletions={deletions} />}
        <span className="flex items-center gap-2 narrow:flex-col narrow:items-end narrow:gap-0.5">
          {approvals && <ApprovalsMark approvals={approvals} />}
          {checks && <ChecksMark checks={checks} />}
        </span>
      </span>
    </button>
  );
}
