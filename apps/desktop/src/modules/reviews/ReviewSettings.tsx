import { FolderOpenIcon, RotateCcwIcon, SparklesIcon, TriangleAlertIcon } from "lucide-react";
import { useState } from "react";

import { backend } from "../../api/backend";
import { native } from "../../api/platform";
import type { ProviderInfo, Settings } from "../../api/protocol.gen";
import { expandTilde, guessHome, tildePath } from "../../state/folders";
import { cloneDays, daysOffered, usesProjects, withClones } from "../../state/reviewClones";
import { READ_ONLY_LIMITS, reviewMode, reviewModeChoices, reviewModeNotes, reviewPrompt, withReviewMode, withReviewPrompt } from "../../state/reviewMode";
import { effortFor, modelLabel } from "../../state/models";
import { type PickedAgent, setAgentOf, withSetAgent } from "../../state/reviewAgent";
import { providerName } from "../../state/selectors";
import { useApp } from "../../state/store";
import { Choice, EffortPicker, LevelSelect, ModelPicker, SectionHeading, modeMark } from "../../ui/kit";
import { type PromptHelp, PromptHelper } from "./PromptHelper";
import { ReviewClones } from "./ReviewClones";
import { useReviewer } from "./reader";
import { Button } from "@/components/ui/button";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";

type SettingRow = React.ComponentType<{ title: string; hint: string; children: React.ReactNode; below?: React.ReactNode }>;

/** The Reviews page of the settings. */
export function ReviewSettings(props: {
  Setting: SettingRow;
  settings: Settings;
  defaultPrompt: string;
  /** Where repositories are cloned unless another folder is set. */
  defaultFolder: string;
  /** The agents on offer, to tell which of them lack the mode. */
  providers: readonly ProviderInfo[];
  change: (settings: Settings) => void;
  /** Of the helper with the prompt; it lasts as long as the settings are open. */
  help: PromptHelp;
  keepHelp: (help: PromptHelp) => void;
}) {
  const { Setting, settings, defaultPrompt, defaultFolder, providers, change, help, keepHelp } = props;
  const [helping, setHelping] = useState(false);
  const earlier = help.before.at(-1);
  const prompt = reviewPrompt(settings, defaultPrompt);
  const mode = reviewMode(settings);
  const choices = reviewModeChoices();
  const notes = [
    ...(mode === "read-only" ? [`${READ_ONLY_LIMITS}.`] : []),
    ...reviewModeNotes(mode, providers),
  ];
  return (
    <div className="flex flex-col">
      <SectionHeading>Reviewer</SectionHeading>
      <Reviewer Setting={Setting} settings={settings} providers={providers} change={change} />
      <Setting
        title="Permission mode"
        below={
          notes.length > 0 && (
            <ul className="flex flex-col gap-1 text-compact text-muted-foreground">
              {notes.map((note) => (
                <li key={note}>{note}</li>
              ))}
            </ul>
          )
        }
        hint="How much the agent may do unasked in the pre-review and in every new question, also in reviews started earlier. In any mode it is told to change nothing and to send nothing to the author."
      >
        <LevelSelect
          aria-label="Permission mode of reviews"
          className="w-56"
          choices={choices}
          value={mode}
          mark={modeMark}
          title={choices.find(({ value }) => value === mode)?.detail}
          onChange={(value) => value && change(withReviewMode(settings, value))}
        />
      </Setting>
      <Setting
        title="Prompt"
        hint="What the pre-review asks of any agent, from the next run on. The agent uses its own skills and AGENTS.md; name a skill here, or begin with its /command, to have a certain one. qcc adds the change, the format of the answer and the word not to change or send anything."
        below={
          <div className="flex flex-col gap-2">
            <Textarea
              aria-label="Prompt of the pre-review"
              value={prompt}
              placeholder={defaultPrompt}
              className="max-h-96"
              onChange={(event) => change(withReviewPrompt(settings, event.target.value, defaultPrompt))}
            />
            {earlier !== undefined && earlier !== prompt && (
              <p className="flex flex-wrap items-center gap-x-2 text-compact text-muted-foreground" role="status">
                The helper's prompt took the place of the earlier one. Save to keep it.
                <Button
                  variant="link"
                  size="sm"
                  className="h-auto p-0"
                  onClick={() => {
                    change(withReviewPrompt(settings, earlier, defaultPrompt));
                    keepHelp({ ...help, before: help.before.slice(0, -1) });
                  }}
                >
                  Bring back the earlier one
                </Button>
              </p>
            )}
            {helping && (
              <PromptHelper
                settings={settings}
                standard={defaultPrompt}
                help={help}
                keep={keepHelp}
                use={(text) => change(withReviewPrompt(settings, text, defaultPrompt))}
                close={() => setHelping(false)}
              />
            )}
          </div>
        }
      >
        <Button variant="outline" size="sm" title="Answer a few questions and have an agent write it" onClick={() => setHelping(true)}>
          <SparklesIcon /> Help me write it
        </Button>
        <Button
          variant="outline"
          size="sm"
          title="Go back to the text qcc comes with"
          disabled={prompt === defaultPrompt}
          onClick={() => change(withReviewPrompt(settings, defaultPrompt, defaultPrompt))}
        >
          <RotateCcwIcon /> Default
        </Button>
      </Setting>
      <SectionHeading className="pt-6">Repositories</SectionHeading>
      <Setting
        title="Use the project's own repository"
        hint="When it is in a qcc project already. The review gets a worktree of its own; your files and branches stay as they are."
      >
        <Switch
          aria-label="Use the project's own repository"
          checked={usesProjects(settings)}
          onCheckedChange={(checked) => change(withClones(settings, { use_projects: checked }))}
        />
      </Setting>
      <Setting
        title="Clone the others to"
        hint="One clone per repository, a worktree per merge request. Clones made before stay where they are and in use."
      >
        <ClonesFolder settings={settings} standard={defaultFolder} change={change} />
      </Setting>
      <Setting
        title="Delete a review's worktree"
        hint="A day after its change is merged or closed, which archives the review. Findings, questions and answers are kept. One with uncommitted work or commits of its own stays."
      >
        <Choice
          aria-label="Delete a review's worktree"
          className="w-56"
          value={settings.reviews?.delete_worktrees ?? "ended"}
          options={[
            { value: "ended", label: "When merged or closed" },
            { value: "never", label: "Never" },
          ]}
          onChange={(value) => change(withClones(settings, { delete_worktrees: value === "never" ? "never" : "ended" }))}
        />
      </Setting>
      <Setting title="Delete a clone" hint="Only clones qcc made, never the repositories of your projects.">
        <Choice
          aria-label="Delete a clone"
          className="w-56"
          value={String(cloneDays(settings))}
          options={daysOffered(cloneDays(settings))}
          onChange={(value) => change(withClones(settings, { delete_clones_after: Number(value) }))}
        />
      </Setting>
      <ReviewClones />
    </div>
  );
}

/** The agent new reviews start with, chosen as a new thread's is. */
function Reviewer(props: { Setting: SettingRow; settings: Settings; providers: readonly ProviderInfo[]; change: (settings: Settings) => void }) {
  const { Setting, settings, providers, change } = props;
  const allPlugins = useApp((state) => state.allPlugins);
  const set = setAgentOf(settings);
  const { problem, words } = useReviewer(settings);
  const models = useApp((state) => (set ? state.models[set.provider]?.items : undefined)) ?? [];
  // One that is set stays, so that it shows, whatever became of it.
  const agents = providers.map(({ id, name }) => ({ value: id, label: name }));
  if (set && !agents.some(({ value }) => value === set.provider)) {
    agents.push({ value: set.provider, label: providerName(allPlugins, set.provider) });
  }
  const own = set && settings.providers?.[set.provider];
  const pick = (patch: Partial<PickedAgent>) => set && change(withSetAgent(settings, { ...set, ...patch }));
  return (
    <>
      <Setting
        title="Agent"
        hint="Looks through the change before you and answers your questions, in every review started from now on. Another one picked beside Start review or in a review's header is for that review alone."
        below={
          problem ? (
            <p className="flex items-start gap-1.5 text-compact text-muted-foreground" role="status">
              <TriangleAlertIcon aria-hidden className="mt-0.5 size-3.5 flex-none text-warning" />
              <span className="min-w-0 wrap-anywhere">{problem}</span>
            </p>
          ) : (
            !set && (
              <p className="text-compact text-muted-foreground">
                Each review starts with the agent picked for the one before; until one is picked, with what a new thread starts with.
                {words && ` Now it is ${words}.`}
              </p>
            )
          )
        }
      >
        <Choice
          aria-label="Agent of reviews"
          className="w-56"
          value={set?.provider ?? null}
          options={[{ value: null, label: "Last picked" }, ...agents]}
          onChange={(provider) => change(withSetAgent(settings, provider ? { provider, model: null, effort: null } : null))}
        />
      </Setting>
      {set && (
        <>
          <Setting
            title="Model"
            hint={`The agent's default is what its new threads get${own?.model ? `: ${modelLabel(models, own.model)}, as set in the Agents tab` : ""}.`}
          >
            <ModelPicker
              id="review-model"
              className="w-72 max-w-full"
              provider={set.provider}
              value={set.model}
              onChange={(model) => pick({ model, effort: effortFor(models, model, set.effort) })}
            />
          </Setting>
          <Setting
            title="Effort"
            hint={`How long the model thinks. The default is what the agent's new threads get${own?.effort ? `: ${own.effort}, as set in the Agents tab` : ""}.`}
          >
            <EffortPicker
              aria-label="Effort of reviews"
              className="w-56"
              provider={set.provider}
              model={set.model ?? own?.model ?? null}
              value={set.effort}
              onChange={(effort) => pick({ effort })}
            />
          </Setting>
        </>
      )}
    </>
  );
}

/** Left empty, it is the folder qcc has for them. */
function ClonesFolder({ settings, standard, change }: { settings: Settings; standard: string; change: (settings: Settings) => void }) {
  const home = useApp((state) => guessHome([standard, ...Object.values(state.threads).map((thread) => thread.cwd)]));
  const folder = settings.reviews?.clones_dir ?? "";
  const set = (path: string) => change(withClones(settings, { clones_dir: path ? expandTilde(path, home) : null }));
  const browse = async () => {
    const picked = await backend?.openDialog({ directory: true, defaultPath: folder || standard, title: "Folder for the clones of reviews" });
    if (typeof picked === "string") set(picked);
  };
  return (
    <InputGroup className="w-80 max-w-full">
      <InputGroupInput
        aria-label="Folder for the clones"
        spellCheck={false}
        value={folder}
        placeholder={tildePath(standard, home)}
        title={folder || standard}
        onChange={(event) => set(event.target.value)}
      />
      {native && (
        <InputGroupAddon align="inline-end">
          <InputGroupButton size="icon-xs" aria-label="Choose a folder" title="Choose a folder" onClick={() => void browse()}>
            <FolderOpenIcon />
          </InputGroupButton>
        </InputGroupAddon>
      )}
    </InputGroup>
  );
}
