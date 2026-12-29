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

/** False when the field is not drawn. */
export function focusAskField(): boolean {
  const field = document.getElementById(FIELD);
  field?.focus();
  return field !== null;
}

async function ask(review: ThreadId, text: string, preset: boolean) {
  const draft = askDraft(review);
  if (!draft || draft.sending || !text.trim()) return;
  setAskDraft(review, { ...draft, sending: true, error: undefined });
  const answer = await store().ask({ thread_id: review, text: text.trim(), place: draft.place, finding: draft.finding?.id });
  const typed = askDraft(review)?.text ?? "";
  if ("error" in answer) setAskDraft(review, { ...draft, text: typed, error: answer.error });
  // What was typed when a ready question was picked instead is still to be asked.
  else setAskDraft(review, preset && typed.trim() ? { ...draft, text: typed } : null);
}

/** The field a question about a change is typed in, under the lines it is about. */
export function AskField({ thread, draft }: { thread: Thread; draft: AskDraft }) {
  const { place, finding, text, sending = false } = draft;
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
  }, [place, finding?.id]);

  const wanted = useApp((state) => reviewMode(state.settings?.settings));
  const provider = useApp((state) => findProvider(state.allPlugins, thread.provider));
  const { mode, note, problem: unfit } = questionMode(wanted, provider);
  const problem = (place && placeProblem(place)) ?? unfit;
  const error = problem ?? draft.error;
  const about = finding ? ["About the finding", ...(place ? [placeName(place)] : [])].join(", ") : place ? placeName(place) : "About the whole change";
  return (
    <div ref={box} className="flex flex-col gap-2">
      <Textarea
        ref={field}
        id={FIELD}
        value={text}
        aria-label={finding ? "A question about the finding" : place ? `A question about ${about}` : "A question about the whole change"}
        placeholder={finding ? "Ask about this finding…" : place ? "Ask about these lines…" : "Ask about the whole change…"}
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
            if (!problem) void ask(thread.id, text, false);
          }
        }}
      />
      <div className="flex flex-wrap items-center gap-1.5">
        {(place ? PRESETS : CHANGE_PRESETS).map((preset) => (
          <Button key={preset} variant="outline" size="xs" disabled={sending || Boolean(problem)} onClick={() => void ask(thread.id, preset, true)}>
            {preset}
          </Button>
        ))}
      </div>
      <div className="flex items-center gap-2">
        <span className="min-w-0 flex-1 text-xs text-muted-foreground">
          {error ? (
            <span className="wrap-anywhere text-destructive" role="alert">
              {error}
            </span>
          ) : (
            <>
              {about} · the agent can open any file ·{" "}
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
            </>
          )}
        </span>
        <Button variant="ghost" size="sm" onClick={close}>
          Cancel
        </Button>
        <Button size="sm" disabled={!text.trim() || sending || Boolean(problem)} onClick={() => void ask(thread.id, text, false)}>
          {sending ? "Asking…" : "Ask"}
        </Button>
      </div>
    </div>
  );
}
