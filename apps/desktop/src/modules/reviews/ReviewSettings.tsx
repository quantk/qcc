import { FolderOpenIcon, RotateCcwIcon } from "lucide-react";

import { backend } from "../../api/backend";
import { native } from "../../api/platform";
import type { ProviderInfo, Settings } from "../../api/protocol.gen";
import { expandTilde, guessHome, tildePath } from "../../state/folders";
import { cloneDays, daysOffered, usesProjects, withClones } from "../../state/reviewClones";
import { READ_ONLY_LIMITS, reviewMode, reviewModeChoices, reviewModeNotes, reviewPrompt, withReviewMode, withReviewPrompt } from "../../state/reviewMode";
import { useApp } from "../../state/store";
import { Choice, LevelSelect, SectionHeading, modeMark } from "../../ui/kit";
import { ReviewClones } from "./ReviewClones";
import { Button } from "@/components/ui/button";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";

/** The Reviews page of the settings. */
export function ReviewSettings(props: {
  Setting: React.ComponentType<{ title: string; hint: string; children: React.ReactNode; below?: React.ReactNode }>;
  settings: Settings;
  defaultPrompt: string;
  /** Where repositories are cloned unless another folder is set. */
  defaultFolder: string;
  /** The agents on offer, to tell which of them lack the mode. */
  providers: readonly ProviderInfo[];
  change: (settings: Settings) => void;
}) {
  const { Setting, settings, defaultPrompt, defaultFolder, providers, change } = props;
  const prompt = reviewPrompt(settings, defaultPrompt);
  const mode = reviewMode(settings);
  const choices = reviewModeChoices();
  const notes = [
    ...(mode === "read-only" ? [`${READ_ONLY_LIMITS}.`] : []),
    ...reviewModeNotes(mode, providers),
  ];
  return (
    <div className="flex flex-col">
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
          <Textarea
            aria-label="Prompt of the pre-review"
            value={prompt}
            placeholder={defaultPrompt}
            className="max-h-96"
            onChange={(event) => change(withReviewPrompt(settings, event.target.value, defaultPrompt))}
          />
        }
      >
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
