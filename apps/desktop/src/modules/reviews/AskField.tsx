import { useEffect, useRef } from "react";

import type { Thread, ThreadId } from "../../api/protocol.gen";
import { type AskDraft, askDraft, setAskDraft } from "../../state/askDrafts";
import { placeName, placeProblem } from "../../state/codePlace";
import { questionMode, reviewMode, reviewModeChoices } from "../../state/reviewMode";
import { CHANGE_PRESETS, PRESETS } from "../../state/reviewQuestions";
import { findProvider, modeLabel } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { REVIEWS_TAB, openSettings } from "../settings/tabs";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";

const FIELD = "ask-field";

/** The permission mode a question asked now would run in. */
export function useAskMode(thread: Thread) {
  const wanted = useApp((state) => reviewMode(state.settings?.settings));
  const provider = useApp((state) => findProvider(state.allPlugins, thread.provider));
  return questionMode(wanted, provider);
}

/** What the agent may do for an answer, or why it cannot be asked. */
export function AskTerms({ about, mode: { mode, note }, error }: { about?: string; mode: ReturnType<typeof useAskMode>; error?: string | null }) {
  if (error) {
    return (
      <span className="min-w-0 flex-1 text-xs wrap-anywhere text-destructive" role="alert">
        {error}
      </span>
    );
  }
  return (
    <span className="min-w-0 flex-1 text-xs text-muted-foreground">
      {about ? `${about} · the` : "The"} agent can open any file ·{" "}
      {mode && (
        <>
          <Button
            variant="link"
            className="h-auto p-0 text-xs font-normal text-muted-foreground underline"
            title={`${reviewModeChoices().find(({ value }) => value === mode)?.detail}. Change it in Settings → Reviews`}
            onClick={() => openSettings(REVIEWS_TAB)}
          >
            {modeLabel[mode].toLowerCase()}
          </Button>
          {note && ` (${note})`} ·{" "}
        </>
      )}
      Enter to ask
    </span>
  );
}

/** Ready questions, asked as they read. */
export function Presets({ place, disabled, ask }: { place: boolean; disabled: boolean; ask: (text: string) => void }) {
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {(place ? PRESETS : CHANGE_PRESETS).map((preset) => (
        <Button key={preset} variant="outline" size="xs" disabled={disabled} onClick={() => ask(preset)}>
          {preset}
        </Button>
      ))}
    </div>
  );
}

/** False when the field is not drawn. */
export function focusAskField(): boolean {
  const field = document.getElementById(FIELD);
  field?.focus();
  return field !== null;
}

async function ask(review: ThreadId, text: string, preset: boolean, asked: (question: ThreadId) => void) {
  const draft = askDraft(review);
  if (!draft || draft.sending || !text.trim()) return;
  setAskDraft(review, { ...draft, sending: true, error: undefined });
  const answer = await store().ask({ thread_id: review, text: text.trim(), place: draft.place });
  if ("thread" in answer) asked(answer.thread.id);
  const typed = askDraft(review)?.text ?? "";
  if ("error" in answer) setAskDraft(review, { ...draft, text: typed, error: answer.error });
  // What was typed when a ready question was picked instead is still to be asked.
  else setAskDraft(review, preset && typed.trim() ? { ...draft, text: typed } : null);
}

/** The field a question about a change is typed in, under the lines it is about. */
export function AskField({ thread, draft, asked }: { thread: Thread; draft: AskDraft; asked: (question: ThreadId) => void }) {
  const { place, text, sending = false } = draft;
  const field = useRef<HTMLTextAreaElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const update = (change: Partial<AskDraft>) => setAskDraft(thread.id, { ...draft, ...change });
  const close = () => setAskDraft(thread.id, null);

  // Once for each place: the field is drawn anew whenever it scrolls back into view.
  const { focus } = draft;
  useEffect(() => {
    if (!focus) return;
    field.current?.focus({ preventScroll: true });
    const now = askDraft(thread.id);
    if (now?.focus) setAskDraft(thread.id, { ...now, focus: false });
  }, [focus, thread.id]);
  useEffect(() => {
    // The row takes its place in the diff a frame after it is measured.
    const frame = requestAnimationFrame(() => box.current?.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, [place]);

  const mode = useAskMode(thread);
  const problem = (place && placeProblem(place)) ?? mode.problem;
  const about = place ? placeName(place) : "About the whole change";
  return (
    <div ref={box} className="flex flex-col gap-2">
      <Textarea
        ref={field}
        id={FIELD}
        value={text}
        aria-label={place ? `A question about ${about}` : "A question about the whole change"}
        placeholder={place ? "Ask about these lines…" : "Ask about the whole change…"}
        className="min-h-14 bg-background"
        onChange={(event) => update({ text: event.target.value })}
        // The diff around takes keys for scrolling and search.
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Escape") {
            event.preventDefault();
            close();
          } else if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            if (!problem) void ask(thread.id, text, false, asked);
          }
        }}
      />
      <Presets place={place !== null} disabled={sending || Boolean(problem)} ask={(preset) => void ask(thread.id, preset, true, asked)} />
      <div className="flex items-center gap-2">
        <AskTerms about={about} mode={mode} error={problem ?? draft.error} />
        <Button variant="ghost" size="sm" onClick={close}>
          Cancel
        </Button>
        <Button size="sm" disabled={!text.trim() || sending || Boolean(problem)} onClick={() => void ask(thread.id, text, false, asked)}>
          {sending ? "Asking…" : "Ask"}
        </Button>
      </div>
    </div>
  );
}
