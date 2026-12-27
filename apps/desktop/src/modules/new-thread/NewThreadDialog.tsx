import { CheckIcon, ChevronDownIcon, FolderIcon, FolderOpenIcon, GitBranchIcon, PaperclipIcon, RefreshCwIcon, SparklesIcon } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { backend } from "../../api/backend";
import { native } from "../../api/platform";
import type { PermissionMode, ProjectId, ProviderInfo } from "../../api/protocol.gen";
import { guessHome, recentFolders, tildePath } from "../../state/folders";
import { effortFor, modelLabel } from "../../state/models";
import {
  type AgentChoice,
  agentChoice,
  memoryFor,
  newThreadStart,
  readNewThreadMemory,
  rememberNewThread,
  startingProvider,
} from "../../state/newThread";
import { agentOf, installable, isMissing } from "../../state/agents";
import { agentMark, environmentsOf, pickableProviders } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { AgentMarkView, Choice, EffortPicker, InstallHint, ModePicker, ModelPicker, ProjectIconView } from "../../ui/kit";
import { readJson, saveJson } from "../../util/storage";
import { AGENTS_TAB, openSettings } from "../settings/tabs";
import { ComposerAttachmentList, useComposerAttachments } from "../timeline/ComposerAttachments";
import { Button } from "@/components/ui/button";
import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { InputGroup, InputGroupAddon, InputGroupTextarea } from "@/components/ui/input-group";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Sheet, SheetContent, SheetFooter, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";

const REMEMBERED = "qcc.new-thread";
/** The attachments of the dialog's first message, apart from every thread's composer. */
const DRAFT = "\u0000new-thread";

/** A select drawn as a chip: as wide as its value, a finger's height on a phone. */
const CHIP =
  "h-8 w-auto max-w-full min-w-0 gap-1.5 rounded-control px-2.5 font-normal narrow:h-9 [&_svg:not([class*='size-'])]:size-3.5";
/** The chips inside the message's frame have no border of their own. */
const INNER_CHIP = `${CHIP} border-transparent bg-muted/60 hover:bg-muted dark:bg-muted/60 dark:hover:bg-muted`;

function remembered() {
  return readNewThreadMemory(readJson(REMEMBERED));
}

export function NewThreadDialog({ close: onClose, project: preset }: { close: () => void; project?: ProjectId }) {
  const plugins = useApp((state) => state.plugins);
  const projects = useApp((state) => state.projects);
  const threads = useApp((state) => state.threads);
  const settings = useApp((state) => state.settings?.settings);
  const agents = useApp((state) => state.agents);
  const providers = useMemo(() => pickableProviders(plugins, agents), [plugins, agents]);
  // An agent may have been installed since the window last asked.
  useEffect(() => void store().reloadAgents(), []);
  const environments = useMemo(() => environmentsOf(plugins), [plugins]);
  const saved = useMemo(remembered, []);
  // Only a dialog opened from a project starts in one; see `newThreadStart`.
  const [initial] = useState(() => newThreadStart(saved, preset, projects));

  const [projectId, setProjectId] = useState<string | null>(initial.project);
  const project = projects.find((candidate) => candidate.id === projectId);
  // The agent and its choices are those last used in the project, if any.
  const last = useMemo(() => memoryFor(saved, project?.id), [saved, project?.id]);
  // Until an agent is picked, the starting one is worked out on every render: the settings
  // and the list of agents may arrive after the dialog opens.
  const [picked, setPicked] = useState<string | null>(null);
  const [cwd, setCwd] = useState(initial.cwd);
  // A separate copy is decided per thread: it starts off and is not remembered.
  const [environment, setEnvironment] = useState("");
  const [base, setBase] = useState("");
  // A model means something only to the agent it was chosen for, so choices are kept per agent.
  const [edited, setEdited] = useState<Record<string, AgentChoice>>({});
  const [prompt, setPrompt] = useState("");
  const [starting, setStarting] = useState(false);

  const installed = providers.filter((candidate) => !isMissing(agents, candidate.id));
  const providerId =
    picked ?? startingProvider(last, settings, installed.length ? installed : providers, project?.id, agents?.default_provider);
  const provider = providers.find((candidate) => candidate.id === providerId) ?? providers[0];
  const modelList = useApp((state) => (provider ? state.models[provider.id] : undefined));
  const missing = provider && isMissing(agents, provider.id) ? agentOf(agents, provider.id) : undefined;
  const { model, effort, mode } = provider
    ? (edited[provider.id] ?? agentChoice(last, settings, provider.id, modelList))
    : { model: null, effort: null, mode: "" };
  const edit = (change: Partial<AgentChoice>) => {
    if (provider) setEdited((all) => ({ ...all, [provider.id]: { model, effort, mode, ...change } }));
  };
  const modes = provider?.capabilities.permission_modes ?? [];
  const chosenMode = modes.includes(mode as PermissionMode) ? (mode as PermissionMode) : null;
  const chosenEnvironment = environments.some((candidate) => candidate.id === environment) ? environment : "";
  const home = useMemo(() => guessHome(Object.values(threads).map((thread) => thread.cwd)), [threads]);

  const message = useRef<HTMLTextAreaElement>(null);
  const files = useComposerAttachments(DRAFT);
  const pictures = provider?.capabilities.images ?? false;
  // Like the message, the attachments go with the dialog.
  const close = () => {
    files.clear();
    onClose();
  };

  const start = async () => {
    if (!provider || missing || !cwd.trim()) return;
    setStarting(true);
    const thread = await store().spawn({
      provider: provider.id,
      cwd: cwd.trim(),
      project: project?.id ?? null,
      environment: chosenEnvironment || null,
      base: chosenEnvironment && base.trim() ? base.trim() : null,
      model,
      effort,
      permission_mode: chosenMode,
      prompt: prompt.trim() || null,
      attachments: files.outgoing(),
    });
    setStarting(false);
    if (!thread) return;
    saveJson(
      REMEMBERED,
      rememberNewThread(remembered(), { provider: provider.id, mode, model, effort, project, cwd: cwd.trim() }),
    );
    close();
  };

  return (
    <Sheet open onOpenChange={(open) => !open && close()}>
      <SheetContent className="sm:max-w-2xl" initialFocus={message}>
        <form
          className="flex flex-col gap-group"
          onSubmit={(event) => {
            event.preventDefault();
            void start();
          }}
        >
          <SheetHeader>
            <SheetTitle>New thread</SheetTitle>
          </SheetHeader>

          {providers.length > 0 ? (
            <AgentCards providers={providers} value={provider?.id} onChange={setPicked} />
          ) : (
            agents && <NoAgents close={close} />
          )}
          {missing?.program && (
            <div role="status" className="flex flex-col gap-item text-compact">
              <p>
                {missing.name} is not installed, so a thread cannot start. Install it, or say where its program is in
                Settings, then check again.
              </p>
              <InstallHint name={missing.name} program={missing.program} />
              <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => void store().reloadAgents()}>
                <RefreshCwIcon /> Check again
              </Button>
            </div>
          )}

          <InputGroup
            className={cn(files.dragging && "border-primary ring-3 ring-primary/30")}
            // In a browser a drop arrives here; the app's window hands it to the hook itself.
            onDragOver={(event) => event.preventDefault()}
            onDrop={(event) => {
              if (files.paste(event.dataTransfer)) event.preventDefault();
            }}
          >
            {files.attachments.length > 0 && (
              <InputGroupAddon align="block-start">
                <ComposerAttachmentList state={files} />
              </InputGroupAddon>
            )}
            <InputGroupTextarea
              aria-label="First message"
              rows={6}
              ref={message}
              className="min-h-36 px-3 py-2.5"
              value={prompt}
              onChange={(event) => setPrompt(event.target.value)}
              placeholder="What should the agent do?"
              onPaste={(event) => {
                if (files.paste(event.clipboardData)) event.preventDefault();
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) void start();
              }}
            />
            <InputGroupAddon align="block-end" className="flex-wrap gap-item border-t px-2 pt-2">
              <Button
                type="button"
                variant="outline"
                className={cn(INNER_CHIP, "px-2")}
                onClick={() => void files.pick().then(() => message.current?.focus())}
                aria-label="Attach files"
                title={
                  pictures
                    ? "Attach files · or paste or drop them here"
                    : "Attach files · or paste or drop them here. This agent is told where they are saved; it does not see images as pictures"
                }
              >
                <PaperclipIcon />
                {files.dragging && <span className="text-primary">Drop to attach</span>}
              </Button>
              {projects.length > 0 && (
                <Choice
                  aria-label="Project"
                  className={INNER_CHIP}
                  value={project?.id ?? null}
                  options={[
                    { value: null, label: "No project", icon: <FolderIcon className="text-muted-foreground" /> },
                    ...projects.map((candidate) => ({
                      value: candidate.id,
                      label: candidate.name,
                      icon: <ProjectIconView icon={candidate.icon} className="text-muted-foreground" />,
                    })),
                  ]}
                  onChange={(value) => {
                    setProjectId(value);
                    const next = projects.find((candidate) => candidate.id === value);
                    if (next && !next.folders.includes(cwd.trim())) setCwd(next.folders[0] ?? "");
                  }}
                />
              )}
              <FolderChip
                cwd={cwd}
                onChange={setCwd}
                folders={project?.folders ?? []}
                recent={recentFolders(Object.values(threads), project?.folders ?? [], "", home, 5)}
                home={home}
              />
              {environments.length > 0 && (
                <ChipPopover
                  label={chosenEnvironment ? "Worktree on" : "Worktree off"}
                  icon={<GitBranchIcon className={chosenEnvironment ? "text-primary" : "text-muted-foreground"} />}
                  title="Work in a separate Git checkout"
                  className={INNER_CHIP}
                >
                  <div className="flex items-start justify-between gap-group">
                    <label htmlFor="new-thread-isolated" className="flex flex-col gap-0.5">
                      <span className="font-medium">Isolated worktree</span>
                      <span className="text-meta text-muted-foreground">Work in a separate Git checkout</span>
                    </label>
                    <Switch
                      id="new-thread-isolated"
                      checked={Boolean(chosenEnvironment)}
                      onCheckedChange={(checked) => setEnvironment(checked ? (environments[0]?.id ?? "") : "")}
                    />
                  </div>
                  {chosenEnvironment && environments.length > 1 && (
                    <Field>
                      <FieldLabel className="text-muted-foreground">Kind of copy</FieldLabel>
                      <Choice
                        aria-label="Kind of copy"
                        className="w-full"
                        value={chosenEnvironment}
                        options={environments.map((candidate) => ({ value: candidate.id, label: candidate.name }))}
                        onChange={(value) => setEnvironment(value ?? "")}
                      />
                    </Field>
                  )}
                  {chosenEnvironment && (
                    <Field>
                      <FieldLabel htmlFor="new-thread-base" className="text-muted-foreground">
                        Start from
                      </FieldLabel>
                      <Input
                        id="new-thread-base"
                        value={base}
                        onChange={(event) => setBase(event.target.value)}
                        placeholder="HEAD (a branch, tag or commit)"
                        spellCheck={false}
                      />
                    </Field>
                  )}
                </ChipPopover>
              )}
            </InputGroupAddon>
          </InputGroup>

          <div className="flex flex-wrap items-center gap-item">
            <ChipPopover
              label={model ? modelLabel(modelList?.items ?? [], model) : defaultModelName(modelList?.items)}
              icon={<SparklesIcon className="text-muted-foreground" />}
              title="Model"
              className={CHIP}
            >
              <Field>
                <FieldLabel htmlFor="new-thread-model">Model</FieldLabel>
                <ModelPicker
                  id="new-thread-model"
                  provider={provider?.id}
                  value={model}
                  onChange={(next) => edit({ model: next, effort: effortFor(modelList?.items ?? [], next, effort) })}
                />
              </Field>
            </ChipPopover>
            <EffortPicker
              className={CHIP}
              provider={provider?.id}
              model={model}
              value={effort}
              onChange={(next) => edit({ effort: next })}
            />
            <ModePicker
              aria-label="Permissions"
              className={CHIP}
              modes={modes}
              defaultLabel="Default permissions"
              value={chosenMode}
              disabled={modes.length === 0}
              onChange={(value) => edit({ mode: value ?? "" })}
            />
          </div>

          <SheetFooter>
            <Button type="button" variant="ghost" className="narrow:hidden" onClick={close}>
              Cancel
            </Button>
            <Button
              type="submit"
              className="narrow:h-10 narrow:w-full"
              disabled={starting || !provider || Boolean(missing) || !cwd.trim() || !files.ready}
              title={cwd.trim() ? "Ctrl+Enter" : "Choose a folder first"}
            >
              {starting ? "Starting…" : "Start thread"}
            </Button>
          </SheetFooter>
        </form>
      </SheetContent>
    </Sheet>
  );
}

function defaultModelName(models: readonly { name: string; is_default?: boolean }[] | undefined): string {
  return models?.find((model) => model.is_default)?.name ?? "Default model";
}

/** A chip that opens a small panel of its own settings. */
function ChipPopover(props: { label: string; icon: ReactNode; title: string; className: string; children: ReactNode }) {
  return (
    <Popover>
      <PopoverTrigger
        render={
          <Button type="button" variant="outline" className={props.className} title={props.title} aria-label={`${props.title}: ${props.label}`} />
        }
      >
        {props.icon}
        <span className="truncate">{props.label}</span>
        <ChevronDownIcon className="text-muted-foreground" />
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-80 max-w-(--available-width) flex-col gap-group p-3">
        {props.children}
      </PopoverContent>
    </Popover>
  );
}

/** The working directory: a folder of the project, one of the recent ones, or any typed in. */
function FolderChip(props: {
  cwd: string;
  onChange: (cwd: string) => void;
  folders: readonly string[];
  recent: readonly string[];
  home: string | null;
}) {
  const [open, setOpen] = useState(false);
  const { cwd, onChange, home } = props;
  const pick = (folder: string) => {
    onChange(folder);
    setOpen(false);
  };
  const browse = async () => {
    const picked = await backend?.openDialog({ directory: true, defaultPath: cwd || undefined, title: "Working directory" });
    if (typeof picked === "string") pick(picked);
  };
  const row = (folder: string) => (
    <Button
      key={folder}
      type="button"
      variant="ghost"
      className="h-auto min-h-8 justify-start gap-item px-2 py-1.5 font-normal narrow:min-h-touch"
      title={folder}
      onClick={() => pick(folder)}
    >
      <FolderIcon className="text-faint" />
      <span className="min-w-0 flex-1 truncate text-left">{tildePath(folder, home)}</span>
      {folder === cwd.trim() && <CheckIcon className="text-primary" />}
    </Button>
  );
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <Button
            type="button"
            variant="outline"
            className={cn(INNER_CHIP, "max-w-72", !cwd.trim() && "text-primary")}
            title={cwd || "Working directory"}
            aria-label={`Working directory: ${cwd || "none"}`}
          />
        }
      >
        <FolderIcon className="text-muted-foreground" />
        <span className="truncate">{cwd.trim() ? tildePath(cwd.trim(), home) : "Choose folder"}</span>
        <ChevronDownIcon className="text-muted-foreground" />
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-96 max-w-(--available-width) flex-col gap-item p-2">
        {props.folders.length > 0 && (
          <div role="group" aria-label="Folders of the project" className="flex flex-col">
            <span className="px-2 pb-1 text-meta text-faint">Project folders</span>
            {props.folders.map(row)}
          </div>
        )}
        {props.recent.length > 0 && (
          <div role="group" aria-label="Recent folders" className="flex flex-col">
            <span className="px-2 pb-1 text-meta text-faint">Recent folders</span>
            {props.recent.map(row)}
          </div>
        )}
        <div className="flex gap-item p-1">
          <Input
            aria-label="Directory"
            value={cwd}
            onChange={(event) => onChange(event.target.value)}
            onKeyDown={(event) => {
              // Enter takes the typed directory and closes the list, not the whole dialog.
              if (event.key !== "Enter") return;
              event.preventDefault();
              setOpen(false);
            }}
            placeholder="/path/to/project"
            spellCheck={false}
          />
          {native && (
            <Button type="button" variant="outline" onClick={() => void browse()}>
              <FolderOpenIcon /> Browse…
            </Button>
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}

/** What the dialog says instead of the agents when there is none to offer. */
function NoAgents({ close }: { close: () => void }) {
  const agents = useApp((state) => state.agents);
  const missing = installable(agents);
  const off = agents?.agents.some((agent) => agent.installed && !agent.example);
  return (
    <div role="status" className="flex flex-col gap-group rounded-card border p-3 text-compact">
      <p className="font-medium">{off ? "Every installed agent is turned off" : "No agent is installed"}</p>
      {!off && (
        <>
          <p className="text-muted-foreground">
            qcc runs the coding agents installed on the computer of its daemon. Install one of these, then check again.
          </p>
          {missing.map(
            (agent) =>
              agent.program && (
                <div key={agent.provider} className="flex flex-col gap-1">
                  <span className="font-medium">{agent.name}</span>
                  <InstallHint name={agent.name} program={agent.program} />
                </div>
              ),
          )}
        </>
      )}
      <div className="flex flex-wrap gap-item">
        <Button type="button" variant="outline" size="sm" onClick={() => void store().reloadAgents()}>
          <RefreshCwIcon /> Check again
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => {
            close();
            openSettings(AGENTS_TAB);
          }}
        >
          Agent settings
        </Button>
      </div>
    </div>
  );
}

/** The agents side by side, each a card with its mark; picking one is a radio choice. */
function AgentCards(props: {
  providers: readonly ProviderInfo[];
  value: string | undefined;
  onChange: (id: string) => void;
}) {
  const plugins = useApp((state) => state.plugins);
  const agents = useApp((state) => state.agents);
  return (
    <div role="radiogroup" aria-label="Agent" className="grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-item">
      {props.providers.map((candidate) => {
        const chosen = candidate.id === props.value;
        return (
          <Button
            key={candidate.id}
            type="button"
            variant="outline"
            role="radio"
            aria-checked={chosen}
            onClick={() => props.onChange(candidate.id)}
            className={cn(
              "h-10 min-w-0 justify-start gap-item px-3 narrow:h-11",
              chosen && "border-primary bg-(--brand-bg) hover:bg-(--brand-bg) dark:bg-(--brand-bg) dark:hover:bg-(--brand-bg)",
            )}
          >
            <AgentMarkView mark={agentMark(plugins, candidate.id)} className={chosen ? "text-primary" : "text-muted-foreground"} />
            <span className="min-w-0 flex-1 truncate text-left">{candidate.name}</span>
            {isMissing(agents, candidate.id) && <span className="shrink-0 text-meta text-destructive">not installed</span>}
            {chosen && <CheckIcon className="text-primary" />}
          </Button>
        );
      })}
    </div>
  );
}
