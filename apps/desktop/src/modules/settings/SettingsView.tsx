import { ChevronRightIcon, CircleAlertIcon, CircleCheckIcon, FolderOpenIcon, MinusIcon, PlusIcon, RefreshCwIcon, XIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type {
  PermissionMode,
  PluginInfo,
  ProgramStatus,
  ProviderId,
  ProviderInfo,
  SettingField,
  Settings,
} from "../../api/protocol.gen";
import { backend } from "../../api/backend";
import { native } from "../../api/platform";
import { useMediaQuery } from "../../hooks/use-media-query";
import { NARROW } from "../../state/layout";
import { defaultLabel, effectiveSetting, pluginSetting, withPluginSetting } from "../../state/pluginSettings";
import { agentOf, brokenAgents } from "../../state/agents";
import { modeLabel, pickableProviders, providersOf, visiblePlugins } from "../../state/selectors";
import {
  agentSummary,
  type EnvRow,
  envOf,
  envProblem,
  envRows,
  sameVariables,
  missingPrograms,
  providerSettings,
  rebaseDraft,
  sameSettings,
  withProgram,
  withProvider,
} from "../../state/settings";
import { store, useApp } from "../../state/store";
import { formatScale } from "../../state/scale";
import { Choice, EffortPicker, EnvEditor, InstallHint, ModelPicker, ScreenHeader, cardClass, screenColumn } from "../../ui/kit";
import { useUi } from "../../ui/registry";
import { Group, Setting } from "./parts";
import { RecordsSettingField } from "./RecordsSettingField";
import { SecretSettingField } from "./SecretSettingField";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { cn } from "@/lib/utils";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { EditorSetting } from "../open-in-editor/EditorSetting";
import { NO_HELP } from "../reviews/PromptHelper";
import { ReviewSettings } from "../reviews/ReviewSettings";
import { LayoutSettings } from "./LayoutSettings";
import {
  AGENTS_TAB,
  GENERAL_TAB,
  LAYOUT_TAB,
  PLUGINS_TAB,
  REVIEWS_TAB,
  pluginCardId,
  selectSettingsTab,
  setPluginCardOpen,
  shownTab,
  usePluginCardOpen,
  useSettingsTab,
} from "./tabs";
import { type ScaleSetting, timelineText, zoom } from "./scales";

function Pane(props: { title: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className={cn("flex flex-col gap-4 pt-5 pb-10", screenColumn)}>
      <div>
        <h2 className="text-base font-semibold">{props.title}</h2>
        {props.hint && <p className="text-compact text-muted-foreground">{props.hint}</p>}
      </div>
      {props.children}
    </div>
  );
}

/** A card folded to its header; `actions` sit beside the header's toggle rather than inside it. */
/** Folded by default; `open` and `onOpenChange` let someone else unfold it. */
function FoldCard(props: {
  id?: string;
  title: React.ReactNode;
  actions: React.ReactNode;
  children: React.ReactNode;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}) {
  return (
    <Collapsible
      render={<article id={props.id} />}
      open={props.open}
      onOpenChange={props.onOpenChange}
      className={cn("@container scroll-mt-2 text-sm", cardClass)}
    >
      <header className="flex items-center gap-2 px-4 py-2.5">
        <CollapsibleTrigger className="group flex min-w-0 flex-1 items-center gap-2 overflow-hidden text-left">
          <ChevronRightIcon className="size-4 shrink-0 transition-transform group-data-[panel-open]:rotate-90" />
          {props.title}
        </CollapsibleTrigger>
        <div className="flex shrink-0 items-center gap-2">{props.actions}</div>
      </header>
      <CollapsibleContent className="flex flex-col gap-3 border-t p-4">{props.children}</CollapsibleContent>
    </Collapsible>
  );
}

type Tab = { id: string; title: string; problem?: string };

/** An agent's variables as typed, and the ones the draft held meanwhile. */
type Clash = { rows: EnvRow[]; over: EnvRow[] };

/** Daemon settings are edited as a draft and saved together; window preferences apply at once. */
export function SettingsView() {
  const loaded = useApp((state) => state.settings);
  const allPlugins = useApp((state) => state.allPlugins);
  const showExamples = useApp((state) => state.showExamples);
  const sections = useUi((snapshot) => snapshot.settingsSections);
  const selected = useSettingsTab();
  // `base` is what the edit was made from: the CLI may change the settings under it.
  const [edit, setEdit] = useState<{ base: Settings; draft: Settings } | null>(null);
  const [saving, setSaving] = useState(false);
  const [promptHelp, setPromptHelp] = useState(NO_HELP);
  // Variables that repeat a name cannot be part of a draft, so their rows are held here until mended.
  const [clashes, setClashes] = useState<Partial<Record<ProviderId, Clash>>>({});
  const saved = loaded?.settings ?? {};
  const settings = edit ? rebaseDraft(edit.base, edit.draft, saved) : saved;
  const setDraft = (draft: Settings) => setEdit({ base: saved, draft });
  // A change from outside to the same agent's variables replaces what was held.
  const clashOf = (provider: ProviderId): Clash | undefined => {
    const clash = clashes[provider];
    const env = envRows(providerSettings(settings, provider).env);
    return clash && sameVariables(clash.over, env) ? clash : undefined;
  };
  const changeEnv = (provider: ProviderId, rows: EnvRow[]) => {
    const env = providerSettings(settings, provider).env;
    const clash = envProblem(rows) !== null;
    setClashes({ ...clashes, [provider]: clash ? { rows, over: envRows(env) } : undefined });
    if (!clash) setDraft(withProvider(settings, provider, { env: envOf(rows) }));
  };
  const plugins = useMemo(() => visiblePlugins(allPlugins, showExamples), [allPlugins, showExamples]);
  const providers = useMemo(() => providersOf(plugins), [plugins]);
  const clashing = providers.filter((provider) => clashOf(provider.id));
  const clash = clashing[0];
  const unsavable = clash && `${clash.name}: ${envProblem(clashOf(clash.id)?.rows ?? [])}`;
  const dirty = (edit !== null && !sameSettings(settings, saved)) || clashing.length > 0;
  const discard = () => {
    setEdit(null);
    setClashes({});
  };

  const agents = useApp((state) => state.agents);
  const missing = brokenAgents(agents, loaded?.settings.default_provider)
    .filter((agent) => providers.some((provider) => provider.id === agent.provider))
    .map((agent) => agent.name);
  // The default is among the agents on offer; one already named stays, so that it shows.
  const offered = pickableProviders(plugins, agents);
  const defaults = providers.filter((provider) => offered.includes(provider) || provider.id === settings.default_provider);
  const broken = allPlugins.filter((plugin) => plugin.error).map((plugin) => plugin.name ?? plugin.id);
  const contributed = (early: boolean): Tab[] =>
    sections.filter(({ order }) => order < 0 === early).map(({ id, title }) => ({ id, title }));
  const tabs: Tab[] = [
    { id: GENERAL_TAB, title: "General" },
    ...contributed(true),
    {
      id: AGENTS_TAB,
      title: "Agents",
      problem: unsavable ?? (missing.length > 0 ? `${missing.join(", ")} not installed` : undefined),
    },
    { id: REVIEWS_TAB, title: "Reviews" },
    { id: PLUGINS_TAB, title: "Plugins", problem: broken.length > 0 ? `${broken.join(", ")} cannot start` : undefined },
    { id: LAYOUT_TAB, title: "Layout" },
    ...contributed(false),
  ];
  const tab = shownTab(
    selected,
    tabs.map((tab) => tab.id),
  );

  const narrow = useMediaQuery(NARROW);
  const nav = useRef<HTMLElement>(null);
  // A tab opened from elsewhere (a link to Secrets, say) may sit off the strip's visible part.
  useEffect(() => {
    if (narrow) nav.current?.querySelector("[data-active]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [narrow, tab]);

  const save = async () => {
    if (!edit) return;
    setSaving(true);
    const latest = store().getState().settings?.settings ?? {};
    if (await store().saveSettings(rebaseDraft(edit.base, edit.draft, latest))) setEdit(null);
    setSaving(false);
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ScreenHeader
        title="Settings"
        actions={
          dirty && (
            <>
              <span className={cn("text-compact narrow:hidden", unsavable ? "text-destructive" : "text-muted-foreground")}>
                {unsavable ?? "Unsaved changes"}
              </span>
              <Button variant="outline" size="sm" onClick={discard}>
                Discard
              </Button>
              <Button size="sm" disabled={saving || unsavable !== undefined} title={unsavable} onClick={() => void save()}>
                {saving ? "Saving…" : "Save"}
              </Button>
            </>
          )
        }
      />
      <Tabs
        orientation={narrow ? "horizontal" : "vertical"}
        value={tab}
        onValueChange={(value) => selectSettingsTab(String(value))}
        className="min-h-0 flex-1 gap-0"
      >
        {/* A phone has no room for a column of tabs beside the pane, so they become a strip above it. */}
        <nav
          ref={nav}
          className={
            narrow
              ? "shrink-0 overflow-x-auto border-b px-2 pt-1 pb-1.5 [scrollbar-width:none]"
              : "w-40 shrink-0 overflow-auto border-r p-2"
          }
        >
          <TabsList variant="line" className={narrow ? "w-max" : "w-full items-stretch"}>
            {tabs.map((tab) => (
              <TabsTrigger
                key={tab.id}
                value={tab.id}
                title={tab.problem}
                className={narrow ? "flex-none px-2.5 py-1.5" : "px-2.5 py-1.5 hover:bg-muted"}
              >
                {tab.title}
                {tab.problem && (
                  <CircleAlertIcon aria-label={tab.problem} className="ml-auto size-3.5 text-destructive" />
                )}
              </TabsTrigger>
            ))}
          </TabsList>
        </nav>
        <TabsContent value={GENERAL_TAB} className="min-h-0 overflow-auto">
          <Pane title="General" hint="How the window looks and what qcc does by default.">
            <Group title="Appearance">
              <ScaleControl
                title="Interface scale"
                hint="The whole window. Ctrl+Plus and Ctrl+Minus change it from anywhere, as in a browser."
                name="interface scale"
                setting={zoom}
              />
              <ScaleControl
                title="Timeline text size"
                hint="The conversation and the text of the message box, on top of the interface scale."
                name="timeline text size"
                setting={timelineText}
              />
              <ExpandStepsSetting />
              <ExamplesSetting />
            </Group>
            <Group title="Behaviour">
              <Setting
                title="Default agent"
                hint="What a new thread starts with, here and in the CLI. Without one, or while it is not installed, the app takes the last used and the CLI the first installed."
              >
                <Choice
                  aria-label="Default agent"
                  className="w-52"
                  value={settings.default_provider ?? null}
                  options={[
                    { value: null, label: "Last used" },
                    ...defaults.map((provider) => ({ value: provider.id, label: provider.name })),
                  ]}
                  onChange={(value) => setDraft({ ...settings, default_provider: value })}
                />
              </Setting>
              <Setting
                title="Resume after a usage limit"
                hint="A thread whose turn a subscription limit cut off goes on by itself once the limit starts over. A thread can be set otherwise from its menu."
              >
                <Switch
                  aria-label="Resume after a usage limit"
                  checked={settings.resume_after_limit ?? false}
                  onCheckedChange={(checked) => setDraft({ ...settings, resume_after_limit: checked })}
                />
              </Setting>
              <Setting
                title="Tell agents when their subthreads finish"
                hint="When a thread an agent started with a task finishes, qcc sends that agent a message with its answer, so the agent need not wait or poll. A thread can be started otherwise (qcc thread spawn --no-notify)."
              >
                <Switch
                  aria-label="Tell agents when their subthreads finish"
                  checked={settings.report_children ?? true}
                  onCheckedChange={(checked) => setDraft({ ...settings, report_children: checked ? null : false })}
                />
              </Setting>
              <EditorSetting Setting={Setting} />
            </Group>
          </Pane>
        </TabsContent>
        <TabsContent value={AGENTS_TAB} className="min-h-0 overflow-auto">
          <Pane
            title="Agents"
            hint="Which agents new threads are offered, where each one's program is, and what its threads start with. Unless you choose, an agent is offered when it is installed. Saved in the daemon, so the CLI uses them too."
          >
            <LookForAgents />
            <div className="flex flex-col gap-2">
              {providers.map((provider) => (
                <AgentSettings
                  key={provider.id}
                  provider={provider}
                  plugin={plugins.find((plugin) => plugin.providers.some((own) => own.id === provider.id))}
                  programs={loaded?.programs ?? []}
                  settings={settings}
                  change={setDraft}
                  env={clashOf(provider.id)?.rows ?? envRows(providerSettings(settings, provider.id).env)}
                  changeEnv={(rows) => changeEnv(provider.id, rows)}
                />
              ))}
            </div>
          </Pane>
        </TabsContent>
        <TabsContent value={REVIEWS_TAB} className="min-h-0 overflow-auto">
          <Pane
            title="Reviews"
            hint="How agents work on the changes you review. Saved in the daemon, so the CLI sees it too (qcc settings reviews)."
          >
            <ReviewSettings
              Setting={Setting}
              settings={settings}
              defaultPrompt={loaded?.prereview_prompt ?? ""}
              defaultFolder={loaded?.review_clones_dir ?? ""}
              providers={offered}
              change={setDraft}
              help={promptHelp}
              keepHelp={setPromptHelp}
            />
          </Pane>
        </TabsContent>
        <TabsContent value={PLUGINS_TAB} className="min-h-0 overflow-auto">
          <Pane
            title="Plugins"
            hint="What each one adds and what it is allowed to do. A plugin turned off stops at once: what it adds goes away, and threads made with it can be read but take no messages until it is back."
          >
            <div className="flex flex-col gap-2">
              {allPlugins.map((plugin) => (
                <PluginCard key={plugin.id} plugin={plugin} settings={settings} providers={providers} change={setDraft} />
              ))}
            </div>
          </Pane>
        </TabsContent>
        <TabsContent value={LAYOUT_TAB} className="min-h-0 overflow-auto">
          <Pane
            title="Layout"
            hint="Which blocks the window shows and where: screens, sidebar, a thread's tabs, its side panel and the chips beside its composer."
          >
            <LayoutSettings />
          </Pane>
        </TabsContent>
        {sections.map((section) => (
          <TabsContent key={section.id} value={section.id} className="min-h-0 overflow-auto">
            <Pane title={section.title} hint={section.hint}>
              <section.render />
            </Pane>
          </TabsContent>
        ))}
      </Tabs>
    </div>
  );
}

/** The daemon is asked again when the tab opens, and on demand: agents get installed. */
function LookForAgents() {
  const [looking, setLooking] = useState(false);
  const look = async () => {
    setLooking(true);
    await Promise.all([store().reloadAgents(), store().reloadSettings()]);
    setLooking(false);
  };
  useEffect(() => void look(), []);
  return (
    <Button variant="outline" size="sm" className="self-start" disabled={looking} onClick={() => void look()}>
      <RefreshCwIcon /> Check again
    </Button>
  );
}

function ExpandStepsSetting() {
  const expand = useApp((state) => state.desktop.expand_steps ?? false);
  return (
    <Setting
      title="Unfold steps while the agent works"
      hint="Shows each command, edit and thought as it happens; once the agent replies they fold into one line. Off, they are folded from the start, and the line says what goes on."
    >
      <Switch
        aria-label="Unfold steps while the agent works"
        checked={expand}
        onCheckedChange={(checked) => store().setDesktop({ expand_steps: checked || null })}
      />
    </Setting>
  );
}

function ExamplesSetting() {
  const showExamples = useApp((state) => state.showExamples);
  return (
    <Setting
      title="Show example plugins"
      hint="Echo is the test agent that repeats what it is sent, and the example of the plugin API (its Echo canvas screen and tabs). It costs nothing and is not a real agent."
    >
      <Switch
        aria-label="Show example plugins"
        checked={showExamples}
        onCheckedChange={(checked) => store().setShowExamples(checked)}
      />
    </Setting>
  );
}

function ScaleControl(props: { title: string; hint: string; name: string; setting: ScaleSetting }) {
  const { setting } = props;
  const value = setting.use();
  return (
    <Setting title={props.title} hint={props.hint}>
      <Button
        variant="outline"
        size="icon"
        aria-label={`Decrease ${props.name}`}
        disabled={value <= setting.scale.min}
        onClick={() => setting.set(setting.scale.down(value))}
      >
        <MinusIcon />
      </Button>
      <output className="w-12 text-center text-sm tabular-nums" aria-live="polite">
        {formatScale(value)}
      </output>
      <Button
        variant="outline"
        size="icon"
        aria-label={`Increase ${props.name}`}
        disabled={value >= setting.scale.max}
        onClick={() => setting.set(setting.scale.up(value))}
      >
        <PlusIcon />
      </Button>
      <Button variant="ghost" disabled={value === 1} onClick={() => setting.set(1)}>
        Reset
      </Button>
    </Setting>
  );
}

function AgentSettings(props: {
  provider: ProviderInfo;
  plugin: PluginInfo | undefined;
  programs: readonly ProgramStatus[];
  settings: Settings;
  change: (settings: Settings) => void;
  env: EnvRow[];
  changeEnv: (rows: EnvRow[]) => void;
}) {
  const { provider, settings, change } = props;
  const own = providerSettings(settings, provider.id);
  const programs = props.programs.filter((program) => props.plugin && program.plugins.includes(props.plugin.id));
  const modes = provider.capabilities.permission_modes ?? [];
  const update = (patch: Parameters<typeof withProvider>[2]) => change(withProvider(settings, provider.id, patch));
  const agent = useApp((state) => agentOf(state.agents, provider.id));
  const installed = agent?.installed !== false;
  // What is chosen in the draft shows at once; with nothing chosen, installedness decides.
  const offered = own.enabled ?? installed;

  // Its other programs: the agent's own is told by its state.
  const missing = missingPrograms(programs).filter((name) => name !== agent?.program?.name);

  // Folded by default; the header keeps what must not hide: the pickers switch and a
  // program that cannot run.
  return (
    <FoldCard
      title={
        <>
          <span className="max-w-3/5 shrink-0 truncate font-semibold">{provider.name}</span>
          {provider.id !== provider.name && (
            <Badge variant="outline" className="hidden shrink-0 font-mono @lg:inline-flex">
              {provider.id}
            </Badge>
          )}
          {!installed && (
            <Badge variant={offered ? "destructive" : "outline"} className="shrink-0">
              {offered && <CircleAlertIcon />} not installed
            </Badge>
          )}
          {missing.length > 0 && (
            <Badge variant="destructive" className="shrink-0">
              <CircleAlertIcon /> {missing.join(", ")} not found
            </Badge>
          )}
          <span className="min-w-0 shrink-[8] truncate text-compact text-muted-foreground">{agentSummary(own, (mode) => modeLabel[mode])}</span>
        </>
      }
      actions={
        <label className="flex items-center gap-2 text-compact text-muted-foreground">
          <span className="hidden @lg:inline">Offer in pickers</span>
          <Switch
            aria-label={`Offer ${provider.name} in pickers`}
            checked={offered}
            onCheckedChange={(checked) => update({ enabled: checked })}
          />
        </label>
      }
    >
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-compact text-muted-foreground">
          {typeof own.enabled === "boolean" ? (
            <>
              <span>{own.enabled ? "Turned on" : "Turned off"} by you.</span>
              <Button variant="link" size="sm" className="h-auto p-0" onClick={() => update({ enabled: null })}>
                Offer it when it is installed
              </Button>
            </>
          ) : (
            <span>{installed ? "Offered because it is installed." : "Not offered until it is installed."}</span>
          )}
        </div>
        {!installed && agent?.program && <InstallHint name={provider.name} program={agent.program} />}
        {programs.map((program) => (
          <ProgramRow
            key={program.name}
            program={program}
            value={settings.programs?.[program.name] ?? ""}
            change={(path) => change(withProgram(settings, program.name, path))}
          />
        ))}
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field>
            <FieldLabel>Model of new threads</FieldLabel>
            <ModelPicker provider={provider.id} value={own.model ?? null} onChange={(model) => update({ model })} />
          </Field>
          <Field>
            <FieldLabel>Effort of new threads</FieldLabel>
            <EffortPicker
              provider={provider.id}
              model={own.model ?? null}
              value={own.effort ?? null}
              onChange={(effort) => update({ effort })}
            />
          </Field>
          <Field>
            <FieldLabel>Permissions</FieldLabel>
            <Choice
              aria-label="Default permissions"
              className="w-full"
              value={own.permission_mode ?? null}
              disabled={modes.length === 0}
              options={[
                { value: null, label: "Agent's own configuration" },
                ...modes.map((mode) => ({ value: mode, label: modeLabel[mode] })),
              ]}
              onChange={(mode) => update({ permission_mode: mode as PermissionMode | null })}
            />
          </Field>
        </div>
        <Field>
          <FieldLabel>Environment of its sessions</FieldLabel>
          <EnvEditor
            rows={props.env}
            change={props.changeEnv}
            title="A variable every session of this agent sees: an API key, a config directory"
          />
        </Field>
    </FoldCard>
  );
}

function ProgramRow(props: { program: ProgramStatus; value: string; change: (path: string | null) => void }) {
  const { program, value, change } = props;
  const browse = async () => {
    const picked = await backend?.openDialog({ directory: false, multiple: false, title: `The ${program.name} program` });
    if (typeof picked === "string") change(picked);
  };
  return (
    <Field>
      <FieldLabel>
        Program <code>{program.name}</code>
      </FieldLabel>
      <div className="flex items-center gap-2">
        <Input
          aria-label={`Path of ${program.name}`}
          value={value}
          onChange={(event) => change(event.target.value)}
          placeholder={program.path ? "Found by qcc" : "Not found: give the full path"}
          spellCheck={false}
          className="font-mono text-xs"
        />
        {native && (
          <Button variant="outline" size="icon" aria-label={`Choose the ${program.name} file`} onClick={() => void browse()}>
            <FolderOpenIcon />
          </Button>
        )}
        {value && (
          <Button variant="ghost" size="icon" aria-label="Look it up again" title="Look it up again" onClick={() => change(null)}>
            <XIcon />
          </Button>
        )}
      </div>
      <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
        {program.path ? (
          <>
            <CircleCheckIcon className="size-3.5 text-(--green)" /> Runs {program.path}
          </>
        ) : (
          <>
            <CircleAlertIcon className="size-3.5 text-destructive" /> {program.error ?? "Not found"}
          </>
        )}
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Check again"
          title="Check again"
          onClick={() => void Promise.all([store().reloadSettings(), store().reloadAgents()])}
        >
          <RefreshCwIcon />
        </Button>
      </p>
    </Field>
  );
}

function PluginCard(props: {
  plugin: PluginInfo;
  settings: Settings;
  providers: readonly ProviderInfo[];
  change: (settings: Settings) => void;
}) {
  const { plugin } = props;
  const { permissions } = plugin;
  const [switching, setSwitching] = useState(false);
  /** Turning it off was refused: its agents are working. */
  const [busy, setBusy] = useState(false);
  const threads = useApp((state) => state.threads);
  const working = Object.values(threads).filter(
    (thread) => thread.status === "active" && plugin.providers.some((provider) => provider.id === thread.provider),
  ).length;
  const name = plugin.name ?? plugin.id;
  const open = usePluginCardOpen(plugin.id);
  const toggle = async (enabled: boolean, force = false) => {
    setSwitching(true);
    const result = await store().setPluginEnabled(plugin.id, enabled, force);
    setSwitching(false);
    setBusy(result.busy !== undefined);
  };
  const allowed = [
    permissions.deltas && "timeline",
    permissions.kv && "storage",
    permissions.timers && "timers",
    permissions.threads && "threads",
    permissions.skills && "skills",
    permissions.turn_events && "turn events",
    permissions.comments && "comments",
    permissions.files && "reads files",
    permissions.own_files && "writes files in its own folder",
    permissions.thread_events && "follows all threads",
    permissions.notifications && "notifications",
    permissions.session_context && "adds to sessions",
    permissions.native_memory && "replaces agents' memory",
    permissions.project_keys && "knows repositories",
    permissions.read_native_memory && "reads agents' memory",
    permissions.agent_folders && "lists the folders you used its agents in",
    permissions.process.length > 0 && `runs ${permissions.process.join(", ")}`,
    (permissions.home_files ?? []).length > 0 &&
      `reads ${(permissions.home_files ?? []).map((dir) => `~/${dir}`).join(", ")}`,
    (permissions.output_files ?? []).length > 0 && "reads commands' output files",
    (permissions.secrets ?? []).length > 0 && `reads secrets ${(permissions.secrets ?? []).join(", ")}`,
    (permissions.http ?? []).length > 0 && `connects to ${(permissions.http ?? []).join(", ")}`,
  ].filter(Boolean);
  const adds = [
    ...plugin.providers.map((provider) => `agent ${provider.name}`),
    ...plugin.environments.map((environment) => `workspace ${environment.name}`),
    ...plugin.commands.map((command) => `command ${command.title}`),
    ...plugin.skills.map((skill) => `skill ${skill}`),
  ];
  // Folded by default; the header keeps the switch and whether it failed to start.
  return (
    <>
      <FoldCard
        id={pluginCardId(plugin.id)}
        open={open}
        onOpenChange={(next) => setPluginCardOpen(plugin.id, next)}
        title={
          <>
            <span
              className={cn(
                "max-w-3/5 shrink-0 truncate font-semibold narrow:max-w-none narrow:shrink",
                !plugin.enabled && "text-muted-foreground",
              )}
            >
              {name}
            </span>
            <Badge variant="outline" className="hidden shrink-0 font-mono @lg:inline-flex">
              {plugin.id} {plugin.version}
            </Badge>
            {plugin.error && (
              <Badge variant="destructive" className="shrink-0">
                <CircleAlertIcon /> cannot start
              </Badge>
            )}
            {plugin.description && <span className="hidden min-w-0 shrink-[8] truncate text-compact @lg:block text-muted-foreground">{plugin.description}</span>}
          </>
        }
        actions={
          <>
            {/* Nearly every plugin is bundled, so on a phone the name gets that room. */}
            {plugin.bundled && (
              <Badge variant="secondary" className="narrow:hidden">
                bundled
              </Badge>
            )}
            {plugin.example && <Badge variant="outline">example</Badge>}
            {!plugin.enabled && <Badge variant="outline">off</Badge>}
            <Switch
              aria-label={plugin.enabled ? `Turn off ${name}` : `Turn on ${name}`}
              title={plugin.enabled ? "Turn off" : "Turn on"}
              checked={plugin.enabled}
              disabled={switching}
              onCheckedChange={(checked) => void toggle(checked)}
            />
          </>
        }
      >
        {plugin.description && <p>{plugin.description}</p>}
        {plugin.error && (
          <p className="flex items-center gap-1.5 text-destructive">
            <CircleAlertIcon className="size-3.5 shrink-0" /> Cannot start: {plugin.error}
          </p>
        )}
        {adds.length > 0 && <p className="text-muted-foreground">Adds: {adds.join(" · ")}</p>}
        <p className="text-muted-foreground">May: {allowed.length > 0 ? allowed.join(" · ") : "nothing beyond logging"}</p>
        {plugin.enabled && (plugin.settings ?? []).length > 0 && (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            {(plugin.settings ?? []).map((field) => (
              <PluginSettingField
                key={field.id}
                plugin={plugin}
                field={field}
                settings={props.settings}
                providers={props.providers}
                change={(value) => props.change(withPluginSetting(props.settings, plugin.id, field.id, value))}
              />
            ))}
          </div>
        )}
      </FoldCard>
      <AlertDialog open={busy} onOpenChange={(open) => !open && setBusy(false)}>
        <AlertDialogContent className="data-[size=default]:sm:max-w-lg">
          <AlertDialogHeader>
            <AlertDialogTitle>Turn off {name} while it works?</AlertDialogTitle>
            <AlertDialogDescription>
              {working === 1 ? "One of its threads is" : `${working || "Some"} of its threads are`} working. Turning it off now cuts
              the turns short; the threads stay and can be read, and take messages again once it is back on.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep it on</AlertDialogCancel>
            <AlertDialogAction variant="destructive" disabled={switching} onClick={() => void toggle(false, true)}>
              Turn off anyway
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

function PluginSettingField(props: {
  plugin: PluginInfo;
  field: SettingField;
  settings: Settings;
  providers: readonly ProviderInfo[];
  change: (value: string | null) => void;
}) {
  const { plugin, field, settings, change } = props;
  const value = pluginSetting(settings, plugin.id, field.id);
  const id = `plugin-${plugin.id}-${field.id}`;
  const other = (name: string) => effectiveSetting(settings, plugin, name);
  const { kind } = field;
  let control: React.ReactNode;
  switch (kind.type) {
    case "text":
      control = (
        <Input
          id={id}
          value={value ?? ""}
          placeholder={field.default ?? ""}
          spellCheck={false}
          onChange={(event) => change(event.target.value)}
        />
      );
      break;
    case "flag":
      control = (
        <Switch
          id={id}
          aria-label={field.label}
          checked={(value ?? field.default) === "true"}
          onCheckedChange={(checked) => change(checked ? "true" : "false")}
        />
      );
      break;
    case "choice":
      control = (
        <Choice
          id={id}
          aria-label={field.label}
          className="w-full"
          value={value}
          options={[{ value: null, label: defaultLabel(field) }, ...kind.options.map((option) => ({ value: option, label: option }))]}
          onChange={change}
        />
      );
      break;
    case "provider":
      control = (
        <Choice
          id={id}
          aria-label={field.label}
          className="w-full"
          value={value}
          options={[
            { value: null, label: defaultLabel(field) },
            ...props.providers.map((provider) => ({ value: provider.id, label: provider.name })),
          ]}
          onChange={change}
        />
      );
      break;
    case "model":
      control = <ModelPicker id={id} provider={other(kind.provider) ?? undefined} value={value} onChange={change} />;
      break;
    case "effort":
      control = (
        <EffortPicker
          id={id}
          provider={other(kind.provider) ?? undefined}
          model={other(kind.model)}
          value={value}
          onChange={change}
        />
      );
      break;
    case "permission-mode":
      control = (
        <Choice
          id={id}
          aria-label={field.label}
          className="w-full"
          value={value}
          options={[
            { value: null, label: defaultLabel(field) },
            ...Object.entries(modeLabel).map(([mode, label]) => ({ value: mode, label })),
          ]}
          onChange={change}
        />
      );
      break;
    case "secret":
      control = <SecretSettingField id={id} plugin={plugin} field={field} value={value} change={change} />;
      break;
    case "records":
      control = (
        <RecordsSettingField
          id={id}
          plugin={plugin}
          field={field}
          columns={kind.columns}
          providers={props.providers}
          value={value}
          change={change}
        />
      );
      break;
  }
  return (
    <Field className={kind.type === "records" ? "sm:col-span-2" : undefined}>
      <FieldLabel htmlFor={id}>{field.label}</FieldLabel>
      {control}
      {field.description && <p className="text-xs text-muted-foreground">{field.description}</p>}
    </Field>
  );
}
