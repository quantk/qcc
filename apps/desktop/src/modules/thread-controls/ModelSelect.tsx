import { Loader2Icon } from "lucide-react";
import { type RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { ProviderId, Thread } from "../../api/protocol.gen";
import { effortChoices } from "../../state/levels";
import { modelLabel, runningModelLabel } from "../../state/models";
import {
  type AgentChange,
  type SelectorGroup,
  type SelectorItem,
  agentChange,
  archivedSummary,
  modelFilter,
  providersToList,
  selectorGroups,
} from "../../state/modelSelector";
import { agentMark, findProvider, modeLabel, pickableProviders, providerName } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { LevelSelect, effortMark } from "../../ui/kit";
import { AgentMarkView } from "../../ui/kit/AgentMark";
import type { ThreadContext } from "../../ui/registry";
import { rowRoom } from "../../util/flexRow";
import {
  ModelSelector,
  ModelSelectorContent,
  ModelSelectorEmpty,
  ModelSelectorGroup,
  ModelSelectorInput,
  ModelSelectorItem,
  ModelSelectorList,
  ModelSelectorName,
  ModelSelectorTrigger,
} from "@/components/ai-elements/model-selector";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Command } from "@/components/ui/command";

/**
 * A select drawn as a chip of the composer bar, beside the model selector's trigger; add a tone.
 * Where the bar is narrow only its mark shows: the tooltip and the open list still name it. These
 * labels go first, before the model's name (`ModelChip`); where it is narrowest the chevron goes too.
 */
export const CHIP_SELECT =
  "h-6! flex-none gap-1 bg-card px-2 text-xs [&_svg:not([class*='size-'])]:size-3 @max-[700px]/composer:**:data-[slot=choice-label]:hidden @max-[400px]/composer:[&>svg]:hidden";

export function lockReason(thread: Thread): string | null {
  if (thread.archived) return "The agent of this archived thread";
  if (thread.status === "active") return "Changes once the running turn ends";
  return null;
}

/** What is chosen now: by a thread, or for one about to start. */
export type AgentChosen = Pick<Thread, "provider" | "model" | "effort" | "session_model" | "session_effort">;

type ApplyAgent = (choice: Pick<AgentChange, "provider" | "model" | "effort">) => Promise<boolean>;

const applyTo =
  (thread: Thread): ApplyAgent =>
  ({ provider, model, effort }) =>
    store().setAgent(thread.id, provider, model, effort);

/** An agent that never ran has nothing to lose by the switch to another. */
const hasRun = (thread: Thread) => Boolean(thread.provider_session || thread.last_turn_status);

/** The agent chosen stays on the list even when its plugin is hidden. */
function useProviders(chosen: ProviderId) {
  const plugins = useApp((state) => state.plugins);
  const allPlugins = useApp((state) => state.allPlugins);
  const agents = useApp((state) => state.agents);
  return useMemo(() => {
    const shown = pickableProviders(plugins, agents);
    const own = findProvider(allPlugins, chosen);
    return own && !shown.some((candidate) => candidate.id === own.id) ? [own, ...shown] : shown;
  }, [plugins, allPlugins, agents, chosen]);
}

/** The chip beside the composer: agent and model opening the selector, and the effort beside it. */
export function ModelChip({ thread }: ThreadContext) {
  return <AgentChip chosen={thread} locked={lockReason(thread)} apply={applyTo(thread)} confirmFor={hasRun(thread) ? thread : undefined} />;
}

/** The same chip wherever an agent is chosen. */
export function AgentChip(props: {
  chosen: AgentChosen;
  /** Why it cannot be changed now. */
  locked?: string | null;
  apply: ApplyAgent;
  /** The thread that would lose its session to another agent, which is then confirmed. */
  confirmFor?: Thread;
}) {
  const { chosen, locked = null, apply, confirmFor } = props;
  const allPlugins = useApp((state) => state.allPlugins);
  const list = useApp((state) => state.models[chosen.provider]);
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState<AgentChange | null>(null);

  useEffect(() => {
    void store().loadModels(chosen.provider);
  }, [chosen.provider]);

  const models = list?.items ?? [];
  const model = runningModelLabel(models, chosen);
  const agent = providerName(allPlugins, chosen.provider);
  const mark = useRef<HTMLSpanElement>(null);
  const name = useRef<HTMLSpanElement>(null);
  const named = useNameRoom(mark, name, model);

  return (
    // `contents`: the trigger and the effort are items of the composer bar's row of chips, so the
    // model's name is what gives way where the row is short of room.
    <span className="contents">
      <ModelSelector
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (!next) setConfirming(null);
        }}
      >
        <ModelSelectorTrigger
          // A new button for each look: WebKit keeps the old one's width when its content changes.
          key={named ? "named" : "mark"}
          disabled={locked !== null}
          render={
            <Button
              type="button"
              variant="outline"
              size="xs"
              aria-label={`Agent and model: ${agent}, ${model}`}
              title={locked ?? `${agent} · ${model} — go on with another model or agent`}
              className="max-w-56 min-w-9 shrink bg-card text-muted-foreground"
            />
          }
        >
          <span ref={mark} className="contents">
            <AgentMarkView mark={agentMark(allPlugins, chosen.provider)} className="w-4" />
          </span>
          {named && (
            <span ref={name} className="truncate">
              {model}
            </span>
          )}
        </ModelSelectorTrigger>
        <ModelSelectorContent title="Agent and model" filter={modelFilter} showCloseButton={false} className="sm:max-w-md">
          {confirming && confirmFor ? (
            <SwitchConfirm
              thread={confirmFor}
              change={confirming}
              onDone={() => {
                setConfirming(null);
                setOpen(false);
              }}
              onCancel={() => setConfirming(null)}
            />
          ) : (
            <SelectorBody
              chosen={chosen}
              locked={locked}
              apply={apply}
              onChosen={() => setOpen(false)}
              onSwitch={confirmFor && setConfirming}
            />
          )}
        </ModelSelectorContent>
      </ModelSelector>
      <EffortChip chosen={chosen} locked={locked} apply={apply} />
    </span>
  );
}

/** Less room than this for the model's name, in its em, and the chip shows only the agent's mark. */
const NAME_LEAST_EM = 4;

/** A composer bar this narrow (in px, see `Composer`) leaves the model chip its mark alone. */
const NAMELESS_BAR = 560;

/**
 * Whether the model's name has room for a few letters before its ellipsis. Cut shorter, or in a
 * narrow composer bar, the chip drops it; it comes back once the end of the row of chips has that
 * room free. At one width of the row it comes back at most once, so the chip cannot flip between
 * the two.
 */
function useNameRoom(
  mark: RefObject<HTMLSpanElement | null>,
  name: RefObject<HTMLSpanElement | null>,
  label: string,
): boolean {
  const [named, setNamed] = useState(true);
  const droppedAt = useRef<number | null>(null);
  useLayoutEffect(() => {
    droppedAt.current = null;
  }, [label]);
  useLayoutEffect(() => {
    const row = mark.current?.closest<HTMLElement>("[data-slot=block-chips]");
    if (!row) return;
    const bar = row.closest<HTMLElement>("[data-slot=input-group-addon]");
    const check = () => {
      const least = parseFloat(getComputedStyle(row).fontSize) * NAME_LEAST_EM;
      const width = row.clientWidth;
      const narrow = bar !== null && contentWidth(bar) <= NAMELESS_BAR;
      const element = name.current;
      if (element) {
        if (narrow) {
          droppedAt.current = null;
          setNamed(false);
        } else if (element.scrollWidth > element.clientWidth && element.clientWidth < least) {
          droppedAt.current = width;
          setNamed(false);
        }
      } else if (!narrow && droppedAt.current !== width && rowRoom(row) >= least * 1.25) {
        droppedAt.current = null;
        setNamed(true);
      }
    };
    const resizes = new ResizeObserver(check);
    const watch = () => {
      resizes.disconnect();
      resizes.observe(row);
      if (bar) resizes.observe(bar);
      for (const box of row.querySelectorAll("button")) resizes.observe(box);
    };
    watch();
    const changes = new MutationObserver(() => {
      watch();
      check();
    });
    changes.observe(row, { childList: true, subtree: true });
    return () => {
      resizes.disconnect();
      changes.disconnect();
    };
  }, [mark, name, label, named]);
  return named;
}

/** The width a container query of the element compares. */
function contentWidth(element: HTMLElement): number {
  const style = getComputedStyle(element);
  return element.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
}

/**
 * Archived threads have no composer, so the header says what they ran. Models are not listed for
 * it: that could start the agent just to name one.
 */
export function ArchivedAgent({ thread }: ThreadContext) {
  const allPlugins = useApp((state) => state.allPlugins);
  const models = useApp((state) => state.models[thread.provider]?.items) ?? [];
  const label = archivedSummary({
    agent: providerName(allPlugins, thread.provider),
    model: thread.model || thread.session_model ? runningModelLabel(models, thread) : null,
    effort: thread.effort ?? thread.session_effort ?? null,
    mode: thread.permission_mode ? modeLabel[thread.permission_mode] : null,
  });
  return (
    <Badge variant="outline" className="h-7 max-w-80 gap-1.5 text-muted-foreground" title={`Ran with ${label}`}>
      <AgentMarkView mark={agentMark(allPlugins, thread.provider)} className="w-4" />
      <span className="truncate">{label}</span>
    </Badge>
  );
}

/** The same list where the layout puts the block in a tab or panel instead of a chip. */
export function ModelPanel({ thread }: ThreadContext) {
  const [confirming, setConfirming] = useState<AgentChange | null>(null);
  if (confirming) {
    const done = () => setConfirming(null);
    return <SwitchConfirm thread={thread} change={confirming} onDone={done} onCancel={done} />;
  }
  return (
    <Command className="h-auto rounded-none! bg-transparent p-0" filter={modelFilter}>
      <SelectorBody
        chosen={thread}
        locked={lockReason(thread)}
        apply={applyTo(thread)}
        onSwitch={hasRun(thread) ? setConfirming : undefined}
      />
    </Command>
  );
}

/** A pick of another agent goes to `onSwitch`, if there is one, to be confirmed; any other applies at once. */
function SelectorBody(props: {
  chosen: AgentChosen;
  locked: string | null;
  apply: ApplyAgent;
  onChosen?: () => void;
  onSwitch?: (change: AgentChange) => void;
}) {
  const { chosen, locked, onChosen } = props;
  const providers = useProviders(chosen.provider);
  const lists = useApp((state) => state.models);
  const [search, setSearch] = useState("");
  const [seen, setSeen] = useState<ReadonlySet<ProviderId>>(new Set());
  const [saving, setSaving] = useState(false);

  const toList = providersToList(providers, chosen.provider, search, seen).join("\n");
  useEffect(() => {
    for (const provider of toList.split("\n")) void store().loadModels(provider);
  }, [toList]);

  const groups = useMemo(() => selectorGroups(providers, lists, chosen, search), [providers, lists, chosen, search]);
  const markSeen = useCallback(
    (provider: ProviderId) => setSeen((current) => (current.has(provider) ? current : new Set(current).add(provider))),
    [],
  );

  const choose = async (item: SelectorItem) => {
    const change = agentChange(chosen, item.provider, item.model, lists[item.provider]?.items ?? []);
    if (!change) return onChosen?.();
    if (change.switches && props.onSwitch) return props.onSwitch(change);
    setSaving(true);
    const done = await props.apply(change);
    setSaving(false);
    if (done) onChosen?.();
  };

  return (
    <>
      <ModelSelectorInput placeholder="Search models and agents…" value={search} onValueChange={setSearch} />
      <ModelSelectorList className="max-h-[min(420px,60vh)]">
        <ModelSelectorEmpty>No such model.</ModelSelectorEmpty>
        {groups.map((group) => (
          <ModelSelectorGroup
            key={group.provider}
            value={group.provider}
            heading={<GroupHeading group={group} onSeen={markSeen} />}
          >
            {group.items.map((item) => (
              <ModelSelectorItem
                key={item.key}
                value={item.key}
                keywords={[item.label, item.detail ?? "", group.name]}
                data-checked={item.checked}
                disabled={locked !== null || saving}
                onSelect={() => void choose(item)}
              >
                <ModelSelectorName className="flex min-w-0 flex-col">
                  <span className="truncate">{item.label}</span>
                  {item.detail && <span className="truncate text-xs text-muted-foreground">{item.detail}</span>}
                </ModelSelectorName>
              </ModelSelectorItem>
            ))}
          </ModelSelectorGroup>
        ))}
      </ModelSelectorList>
      <p className="border-t px-3 py-2 text-xs text-muted-foreground">
        {locked ?? (saving ? "Applying…" : "Other agents are asked for their models when you search or scroll to them.")}
      </p>
    </>
  );
}

function SwitchConfirm(props: { thread: Thread; change: AgentChange; onDone: () => void; onCancel: () => void }) {
  const { thread, change } = props;
  const [saving, setSaving] = useState(false);
  const locked = lockReason(thread);
  const switchAgent = async () => {
    setSaving(true);
    const done = await store().setAgent(thread.id, change.provider, change.model, change.effort);
    setSaving(false);
    if (done) props.onDone();
  };
  const allPlugins = useApp((state) => state.allPlugins);
  const ownModels = useApp((state) => state.models[thread.provider]?.items) ?? [];
  const newModels = useApp((state) => state.models[change.provider]?.items) ?? [];
  const from = providerName(allPlugins, thread.provider);
  const to = providerName(allPlugins, change.provider);
  const oldModel = `the current model (${thread.model ? modelLabel(ownModels, thread.model) : "agent default"})`;
  const notKept = thread.effort
    ? `${oldModel} and ${thread.effort} effort are not carried over`
    : `${oldModel} is not carried over`;
  return (
    // Inside the command list, whose Enter would pick an item instead of pressing the focused
    // button; Escape still has to reach the dialog.
    <div
      className="flex flex-col gap-3 p-4"
      onKeyDown={(event) => {
        if (event.key !== "Escape") event.stopPropagation();
      }}
    >
      <h2 className="flex items-center gap-2 font-medium">
        <AgentMarkView mark={agentMark(allPlugins, change.provider)} className="w-4" />
        Switch this thread to {to}?
      </h2>
      <ul className="flex list-disc flex-col gap-1 pl-5 text-sm text-muted-foreground">
        <li>
          {from}&apos;s session is released. {to} starts its own in the same directory and gets the conversation
          so far with your next message.
        </li>
        <li>
          It runs {modelLabel(newModels, change.model)} at its default effort; {notKept}.
        </li>
        <li>A permission mode {to} does not support goes back to its default.</li>
      </ul>
      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" size="sm" onClick={props.onCancel} disabled={saving}>
          Cancel
        </Button>
        <Button
          type="button"
          size="sm"
          onClick={() => void switchAgent()}
          disabled={saving || locked !== null}
          title={locked ?? undefined}
          autoFocus
        >
          {saving ? "Switching…" : `Switch to ${to}`}
        </Button>
      </div>
    </div>
  );
}

function GroupHeading({ group, onSeen }: { group: SelectorGroup; onSeen: (provider: ProviderId) => void }) {
  const allPlugins = useApp((state) => state.allPlugins);
  const ref = useRef<HTMLSpanElement>(null);
  const { asked, provider } = group;

  useEffect(() => {
    const element = ref.current;
    if (asked || !element) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) onSeen(provider);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [asked, provider, onSeen]);

  const state = group.error
    ? `could not list models: ${group.error}`
    : group.loading
      ? "asking the agent…"
      : !asked
        ? "models not listed yet"
        : null;
  return (
    <span ref={ref} className="flex items-center gap-1.5">
      <AgentMarkView mark={agentMark(allPlugins, group.provider)} className="w-4" />
      <span>{group.name}</span>
      {group.switches && <span className="font-normal">· switches agent</span>}
      {state && <span className="truncate font-normal">· {state}</span>}
      {group.loading && <Loader2Icon className="size-3 animate-spin" />}
    </span>
  );
}

/** Shown only where the model takes levels, or one is chosen already. */
function EffortChip({ chosen: agent, locked, apply }: { chosen: AgentChosen; locked: string | null; apply: ApplyAgent }) {
  const list = useApp((state) => state.models[agent.provider]);
  const current = agent.effort ?? null;
  // Without a model of its own the thread runs the one its session said, at the level it said.
  const model = agent.model ?? agent.session_model ?? null;
  const choices = effortChoices(list?.items ?? [], model, current, agent.session_effort ?? null);
  if (choices.length === 0) return null;
  const chosen = choices.find((choice) => choice.value === current);
  return (
    <LevelSelect
      size="sm"
      aria-label={chosen?.label ?? "Effort"}
      className={CHIP_SELECT}
      choices={choices}
      mark={effortMark}
      value={current}
      disabled={locked !== null}
      title={locked ?? `${chosen?.label ?? "Effort"}: ${chosen?.detail ?? "how hard the agent thinks"}, from the next message`}
      onChange={(effort) => {
        if (effort !== current) void apply({ provider: agent.provider, model: agent.model ?? null, effort });
      }}
    />
  );
}
