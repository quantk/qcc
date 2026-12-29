import { RotateCcwIcon } from "lucide-react";

import type { ProviderInfo, Settings } from "../../api/protocol.gen";
import { READ_ONLY_LIMITS, reviewMode, reviewModeChoices, reviewModeNotes, reviewPrompt, withReviewMode, withReviewPrompt } from "../../state/reviewMode";
import { LevelSelect, modeMark } from "../../ui/kit";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";

/** The Reviews page of the settings. */
export function ReviewSettings(props: {
  Setting: React.ComponentType<{ title: string; hint: string; children: React.ReactNode; below?: React.ReactNode }>;
  settings: Settings;
  defaultPrompt: string;
  /** The agents on offer, to tell which of them lack the mode. */
  providers: readonly ProviderInfo[];
  change: (settings: Settings) => void;
}) {
  const { Setting, settings, defaultPrompt, providers, change } = props;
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
          className="w-52"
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
    </div>
  );
}
