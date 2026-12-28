import type { ProviderInfo, Settings } from "../../api/protocol.gen";
import { READ_ONLY_LIMITS, reviewMode, reviewModeChoices, reviewModeNotes, withReviewMode } from "../../state/reviewMode";
import { LevelSelect, modeMark } from "../../ui/kit";

/** The Reviews page of the settings. */
export function ReviewSettings(props: {
  Setting: React.ComponentType<{ title: string; hint: string; children: React.ReactNode }>;
  settings: Settings;
  /** The agents on offer, to tell which of them lack the mode. */
  providers: readonly ProviderInfo[];
  change: (settings: Settings) => void;
}) {
  const { Setting, settings, providers, change } = props;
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
        hint="How much the agent may do unasked in new reviews and in every new question, also in reviews started earlier. In any mode it is told to change nothing and to send nothing to the author."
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
      {notes.length > 0 && (
        <ul className="flex flex-col gap-1 pt-3 text-compact text-muted-foreground">
          {notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
