import { SearchIcon, XIcon } from "lucide-react";
import { type KeyboardEvent, useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";

import type { ProviderInfo } from "../../api/protocol.gen";
import { useMediaQuery } from "../../hooks/use-media-query";
import { type Bounds, NARROW, clampWidth } from "../../state/layout";
import { agentMark, pickableProviders } from "../../state/selectors";
import {
  QCC_GROUP,
  type SkillEntry,
  agentSkillEntries,
  byOrigin,
  groupOpen,
  matchingEntries,
  pluginSkillEntries,
  searchTerms,
  visibleSkills,
} from "../../state/skills";
import { type AgentSkillList, store, useApp } from "../../state/store";
import { ResizeHandle } from "../../ui/kit/ResizeHandle";
import { EmptyLine, ScreenHeader, screenColumn } from "../../ui/kit";
import { readJson, saveJson } from "../../util/storage";
import { type SkillOwner, SkillInspector } from "./SkillInspector";
import { GroupNote, RefreshButton, RowsHeading, SkillGroup, SkillRow, SkillRows, skillCount } from "./SkillList";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";

export const SKILLS_VIEW = "skills";

const PLUGIN_SKILLS_HINT =
  "Instructions qcc's plugins offer agents: a session is told each one's name and where to read it. One offered on request reaches only the threads that ask for it. A switch reaches sessions that start after it.";

const AGENTS_HINT =
  "Skills the agent finds by itself, in its own folders and plugins, as it reports them. Shown here, not switched: the agent's own configuration decides.";

const FOLDS = "qcc.skills-groups-open";
const INSPECTOR_WIDTH = "qcc.skills-inspector-width";
const INSPECTOR: Bounds = { min: 320, max: 960, initial: 440 };
/** What the list keeps beside the inspector. */
const LIST_MIN = 340;

type Selection = { group: string; key: string };

function readFolds(): Record<string, boolean> {
  const saved = readJson(FOLDS);
  return saved && typeof saved === "object" ? (saved as Record<string, boolean>) : {};
}

type Group = {
  id: string;
  title: string;
  provider?: ProviderInfo;
  entries: SkillEntry[];
  list?: AgentSkillList;
};

function usePluginEntries(): SkillEntry[] {
  const all = useApp((state) => state.skills);
  const plugins = useApp((state) => state.plugins);
  const settings = useApp((state) => state.settings?.settings);
  return useMemo(() => pluginSkillEntries(visibleSkills(all, plugins), settings), [all, plugins, settings]);
}

function useGroups(): Group[] {
  const plugins = useApp((state) => state.plugins);
  const settings = useApp((state) => state.settings?.settings);
  const agentSkills = useApp((state) => state.agentSkills);
  const providers = useMemo(() => pickableProviders(plugins, settings), [plugins, settings]);
  const qcc = usePluginEntries();

  useEffect(() => {
    for (const provider of providers) {
      if (provider.capabilities.list_skills) void store().loadAgentSkills(provider.id);
    }
  }, [providers]);

  // Each agent's rows are made once per answer, not on every keystroke of a search.
  const agentEntries = useMemo(() => {
    const made: Record<string, SkillEntry[]> = {};
    for (const provider of providers) made[provider.id] = agentSkillEntries(agentSkills[provider.id]?.items ?? []);
    return made;
  }, [providers, agentSkills]);

  return useMemo(
    () => [
      { id: QCC_GROUP, title: "qcc", entries: qcc },
      ...providers.map((provider) => ({
        id: provider.id,
        title: provider.name,
        provider,
        entries: agentEntries[provider.id] ?? [],
        list: agentSkills[provider.id],
      })),
    ],
    [qcc, providers, agentEntries, agentSkills],
  );
}

export function SkillsView() {
  const narrow = useMediaQuery(NARROW);
  const plugins = useApp((state) => state.plugins);
  const groups = useGroups();
  const [query, setQuery] = useState("");
  const deferred = useDeferredValue(query);
  const terms = useMemo(() => searchTerms(deferred), [deferred]);
  const searching = terms.length > 0;
  const [folds, setFolds] = useState(readFolds);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [width, setWidth] = useState(() => clampWidth(readJson(INSPECTOR_WIDTH), INSPECTOR));
  const frame = useRef<HTMLDivElement>(null);

  const shown = useMemo(
    () => groups.map((group) => ({ group, entries: matchingEntries(group.entries, terms) })),
    [groups, terms],
  );
  const total = groups.reduce((sum, group) => sum + group.entries.length, 0);
  const found = shown.reduce((sum, { entries }) => sum + entries.length, 0);

  const selectedGroup = selection ? groups.find((group) => group.id === selection.group) : undefined;
  const selected = selectedGroup?.entries.find((entry) => entry.key === selection?.key);
  const owner: SkillOwner | null = selectedGroup
    ? selectedGroup.provider
      ? { label: selectedGroup.title, detail: selected?.source }
      : { label: "QCC", detail: selected?.plugin }
    : null;

  const fold = (id: string, open: boolean) => {
    setFolds((folds) => {
      const next = { ...folds, [id]: open };
      saveJson(FOLDS, next);
      return next;
    });
  };
  const close = useCallback(() => setSelection(null), []);
  const openers = useMemo(() => {
    const made: Record<string, (entry: SkillEntry) => void> = {};
    for (const group of groups) made[group.id] = (entry) => setSelection({ group: group.id, key: entry.key });
    return made;
  }, [groups]);

  // Escape inside the screen closes the inspector; a menu or popover's own Escape is not the screen's.
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "Escape" || event.defaultPrevented || !selection) return;
    if (!(event.target instanceof Node) || !frame.current?.contains(event.target)) return;
    event.preventDefault();
    close();
  };

  if (narrow && selected && owner) {
    return (
      <div className="flex min-h-0 flex-1 flex-col" onKeyDown={onKeyDown} ref={frame}>
        <SkillInspector key={`${selection?.group}:${selected.key}`} entry={selected} owner={owner} close={close} narrow />
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1" ref={frame} onKeyDown={onKeyDown}>
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <ScreenHeader
          title="Skills"
          actions={
            <span className="text-sm text-muted-foreground tabular-nums">
              {searching ? `${found} of ${skillCount(total)}` : skillCount(total)}
            </span>
          }
        />
        <div className={cn("pt-4 pb-3 narrow:pt-3", screenColumn)}>
          <InputGroup className="narrow:h-11">
            <InputGroupAddon>
              <SearchIcon />
            </InputGroupAddon>
            <InputGroupInput
              placeholder="Search skills…"
              aria-label="Search skills"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Escape" && query) {
                  event.preventDefault();
                  setQuery("");
                }
              }}
            />
            {query && (
              <InputGroupAddon align="inline-end">
                <InputGroupButton size="icon-xs" aria-label="Clear the search" onClick={() => setQuery("")}>
                  <XIcon />
                </InputGroupButton>
              </InputGroupAddon>
            )}
          </InputGroup>
        </div>
        <div className="min-h-0 flex-1 overflow-auto">
          <div className={cn("flex flex-col gap-group pb-10", screenColumn)}>
            {shown.map(({ group, entries }) => {
              if (searching && entries.length === 0) return null;
              const open = groupOpen(group.id, folds, searching, entries.length);
              return (
                <GroupView
                  key={group.id}
                  group={group}
                  entries={entries}
                  open={open}
                  fold={(next) => fold(group.id, next)}
                  mark={group.provider ? agentMark(plugins, group.provider.id) : undefined}
                  selectedKey={selection?.group === group.id ? selection.key : null}
                  select={openers[group.id] ?? (() => {})}
                />
              );
            })}
            {searching && found === 0 && (
              <EmptyLine className="py-6 text-center">
                No skill matches.{" "}
                <button
                  type="button"
                  data-slot="link"
                  className="text-primary underline-offset-2 hover:underline"
                  onClick={() => setQuery("")}
                >
                  Show all
                </button>
              </EmptyLine>
            )}
          </div>
        </div>
      </div>
      {selected && owner && (
        <aside
          className="relative flex min-h-0 flex-none flex-col border-l bg-background"
          style={{ width, maxWidth: `calc(100% - ${LIST_MIN}px)` }}
          aria-label="Skill"
        >
          <ResizeHandle
            edge="left"
            width={width}
            bounds={INSPECTOR}
            room={() => (frame.current?.clientWidth ?? window.innerWidth) - LIST_MIN}
            resize={(next, done) => {
              setWidth(next);
              if (done) saveJson(INSPECTOR_WIDTH, next);
            }}
            label="Skill panel width"
          />
          <SkillInspector
            key={`${selection?.group}:${selected.key}`}
            entry={selected}
            owner={owner}
            close={close}
            narrow={false}
          />
        </aside>
      )}
    </div>
  );
}

function GroupView(props: {
  group: Group;
  entries: readonly SkillEntry[];
  open: boolean;
  fold: (open: boolean) => void;
  mark?: ReturnType<typeof agentMark>;
  selectedKey: string | null;
  select: (entry: SkillEntry) => void;
}) {
  const { group, entries, open, fold, mark, selectedKey, select } = props;
  const { provider, list } = group;
  const can = provider ? (provider.capabilities.list_skills ?? false) : true;
  const loading = list ? list.loading : can && provider !== undefined;
  const count = !can ? "not listed" : loading && group.entries.length === 0 ? "asking…" : skillCount(group.entries.length);
  const on = group.entries.filter((entry) => !entry.off).length;
  const aside = provider ? (
    can && (
      <RefreshButton
        name={provider.name}
        loading={loading}
        refresh={() => void store().loadAgentSkills(provider.id, true)}
      />
    )
  ) : (
    <span className="px-1 text-meta text-muted-foreground tabular-nums">{on} enabled</span>
  );

  return (
    <SkillGroup
      title={group.title}
      mark={mark}
      open={open}
      onOpenChange={fold}
      count={count}
      aside={aside || undefined}
      info={<p>{provider ? AGENTS_HINT : PLUGIN_SKILLS_HINT}</p>}
    >
      {!can ? (
        <GroupNote>{group.title} does not say which skills it finds.</GroupNote>
      ) : list?.error && group.entries.length === 0 ? (
        <GroupNote>
          Could not list them: {list.error}{" "}
          {provider && (
            <Button variant="link" size="sm" className="h-auto p-0" onClick={() => void store().loadAgentSkills(provider.id, true)}>
              Try again
            </Button>
          )}
        </GroupNote>
      ) : entries.length === 0 ? (
        <GroupNote>{loading ? "Asking the agent…" : provider ? "It finds no skills." : "No plugin offers skills."}</GroupNote>
      ) : (
        <OriginRows entries={entries} selectedKey={selectedKey} select={select} />
      )}
    </SkillGroup>
  );
}

/** The installed skills, then the agent's built-in ones; a heading over each only when both are there. */
function OriginRows(props: { entries: readonly SkillEntry[]; selectedKey: string | null; select: (entry: SkillEntry) => void }) {
  const { entries, selectedKey, select } = props;
  const parts = byOrigin(entries);
  const titled = parts.installed.length > 0 && parts.builtIn.length > 0;
  const rows = (part: readonly SkillEntry[]) =>
    part.map((entry) => <SkillRow key={entry.key} entry={entry} selected={entry.key === selectedKey} open={select} />);
  return (
    <SkillRows>
      {titled && <RowsHeading>Installed</RowsHeading>}
      {rows(parts.installed)}
      {titled && <RowsHeading>Built-in</RowsHeading>}
      {rows(parts.builtIn)}
    </SkillRows>
  );
}
