// The field that opens under lines of a change picked by the user, or over the list for the change
// as a whole: to ask the agent, or to write to the author without one.

import { LockIcon, MessageSquareTextIcon, SendIcon } from "lucide-react";
import { type ReactNode, useEffect, useRef } from "react";

import type { Thread, ThreadId } from "../../api/protocol.gen";
import { type AskDraft, askDraft, closeAskDraft, forgetUnsaved, moveAskDraft, setAskDraft } from "../../state/askDrafts";
import { linesLabel, placeName, placeProblem } from "../../state/codePlace";
import type { Destination } from "../../state/reviewComments";
import { questionMode, reviewMode, reviewModeChoices } from "../../state/reviewMode";
import { CHANGE_PRESETS, PRESETS } from "../../state/reviewQuestions";
import { findProvider, modeLabel } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { sentence } from "../../util/format";
import { REVIEWS_TAB, openSettings } from "../settings/tabs";
import { Choices } from "./parts";
import { sendDraft } from "./sendDraft";
import { SeverityPicker } from "./severity";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";

const FIELD = "ask-field";

/** The permission mode a question asked now would run in. */
export function useAskMode(thread: Thread) {
  const wanted = useApp((state) => reviewMode(state.settings?.settings));
  const provider = useApp((state) => findProvider(state.allPlugins, thread.provider));
  return questionMode(wanted, provider);
}

/** What the agent may do for an answer, or why it cannot be asked. */
export function AskTerms({ mode: { mode, note }, error }: { mode: ReturnType<typeof useAskMode>; error?: string | null }) {
  if (error) {
    return (
      <span className="min-w-0 flex-1 text-xs wrap-anywhere text-destructive" role="alert">
        {error}
      </span>
    );
  }
  return (
    <span className="min-w-0 flex-1 text-xs text-muted-foreground">
      The agent can open any file ·{" "}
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
  const answer = await store().ask({ thread_id: review, text: text.trim(), place: draft.place, severity: draft.severity });
  if ("thread" in answer) asked(answer.thread.id);
  const typed = askDraft(review)?.text ?? "";
  if ("error" in answer) setAskDraft(review, { ...draft, text: typed, error: answer.error });
  // What was typed when a ready question was picked instead is still to be asked.
  else setAskDraft(review, preset && typed.trim() ? { ...draft, text: typed, severity: undefined } : null);
}

/** Esc and Cancel. A question goes, as it is quick to ask again; a comment is not lost without a word. */
export function closeAskField(review: ThreadId): void {
  const place = askDraft(review)?.place ?? null;
  if (!closeAskDraft(review)) return;
  const where = place ? "you pick the same lines" : "you comment on the whole change";
  store().notify(`The comment was not saved. It is there again when ${where}`, () => moveAskDraft(review, place, true));
}

/** Begins to speak to the other of the two with what is typed. */
export function switchAskField(review: ThreadId, blocked: string | undefined): boolean {
  const draft = askDraft(review);
  if (!draft || draft.sending || (draft.to === "agent" && blocked)) return false;
  setAskDraft(review, { ...draft, to: draft.to === "agent" ? "author" : "agent", focus: true, error: undefined });
  return true;
}

export const SWITCH_KEY = "Alt+C";

/** `Alt+C`, on whatever layout; with Alt a Mac types another character. */
export const isSwitchKey = ({ code, altKey, ctrlKey, metaKey, shiftKey }: Pick<KeyboardEvent, "code" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey">): boolean =>
  code === "KeyC" && altKey && !ctrlKey && !metaKey && !shiftKey;

type FieldProps = {
  thread: Thread;
  draft: AskDraft;
  /** Why the author cannot be written to. */
  blocked: string | undefined;
  asked: (question: ThreadId) => void;
  /** Where the comment typed goes. */
  to: Destination;
  /** A comment is a thread of the review now. */
  begun: (comment: string) => void;
};

/** The field under the lines it is about: a question to the agent, or a comment to the author. */
export function AskField(props: FieldProps) {
  const { thread, draft, blocked } = props;
  const { place, text, sending = false } = draft;
  const field = useRef<HTMLTextAreaElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const update = (change: Partial<AskDraft>) => setAskDraft(thread.id, { ...draft, ...change });
  const toAuthor = draft.to === "author";

  // Once for each place: the field is drawn anew whenever it scrolls back into view.
  const { focus } = draft;
  useEffect(() => {
    if (!focus || !field.current) return;
    field.current.focus({ preventScroll: true });
    field.current.setSelectionRange(field.current.value.length, field.current.value.length);
    const now = askDraft(thread.id);
    if (now?.focus) setAskDraft(thread.id, { ...now, focus: false });
  }, [focus, thread.id]);
  useEffect(() => {
    // The row takes its place in the diff a frame after it is measured.
    const frame = requestAnimationFrame(() => box.current?.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, [place]);

  const mode = useAskMode(thread);
  const tooMuch = place && placeProblem(place);
  const { submit, footer } = toAuthor ? commenting(props, tooMuch, mode.problem) : asking(props, tooMuch ?? mode.problem, mode);
  const about = place ? placeName(place) : "the whole change";
  return (
    <div ref={box} className="flex scroll-my-12 flex-col gap-2 rounded-md border bg-card px-3 py-2 text-sm">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <Choices
          onCard
          label="Who it is for"
          value={draft.to}
          choices={[
            { value: "agent", label: "Ask the agent", icon: LockIcon, tip: "Only you and the agent see it" },
            { value: "author", label: "Comment to the author", icon: MessageSquareTextIcon, tip: "You write it yourself. Nothing goes out before you send it", keys: SWITCH_KEY, blocked },
          ]}
          pick={(to) => !sending && update({ to, focus: true, error: undefined })}
        />
        <span className="ml-auto flex min-w-0 items-center gap-x-2">
          <SeverityPicker value={draft.severity} disabled={sending} pick={(severity) => update({ severity })} focus={() => document.getElementById(FIELD)} />
          <span className="min-w-0 truncate text-compact text-muted-foreground" title={place ? `${place.path}:${linesLabel(place.lines)}` : undefined}>
            {place ? about : "The whole change"}
          </span>
        </span>
      </div>
      <Textarea
        ref={field}
        id={FIELD}
        value={text}
        readOnly={toAuthor && sending}
        aria-label={toAuthor ? `A comment to the author about ${about}, in Markdown` : `A question about ${about}`}
        placeholder={toAuthor ? "Write to the author…" : place ? "Ask about these lines…" : "Ask about the whole change…"}
        className={cn("min-h-14 bg-background", toAuthor && "dark:bg-background")}
        onChange={(event) => update({ text: event.target.value })}
        // The diff around takes keys for scrolling and search.
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Escape") {
            event.preventDefault();
            closeAskField(thread.id);
          } else if (isSwitchKey(event)) {
            event.preventDefault();
            switchAskField(thread.id, blocked);
          } else if (event.key === "Enter" && (toAuthor ? event.ctrlKey || event.metaKey : !event.shiftKey)) {
            event.preventDefault();
            submit();
          }
        }}
      />
      {footer}
    </div>
  );
}

type Mode = { submit: () => void; footer: ReactNode };

const Cancel = ({ review, disabled }: { review: ThreadId; disabled?: boolean }) => (
  <Button variant="outline" size="sm" disabled={disabled} onClick={() => closeAskField(review)}>
    Cancel
  </Button>
);

function asking({ thread, draft, asked }: FieldProps, problem: string | null | undefined, mode: ReturnType<typeof useAskMode>): Mode {
  const { place, text, sending = false } = draft;
  const send = (typed: string, preset: boolean) => {
    if (!problem) void ask(thread.id, typed, preset, asked);
  };
  return {
    submit: () => send(text, false),
    footer: (
      <>
        <Presets place={place !== null} disabled={sending || Boolean(problem)} ask={(preset) => send(preset, true)} />
        <div className="flex items-center gap-2">
          <AskTerms mode={mode} error={problem ?? draft.error} />
          <Cancel review={thread.id} />
          <Button size="sm" disabled={!text.trim() || sending || Boolean(problem)} onClick={() => send(text, false)}>
            {sending ? "Asking…" : "Ask"}
          </Button>
        </div>
      </>
    ),
  };
}

type Begin = "save" | "send" | "write";

function commenting({ thread, draft, blocked, to, begun }: FieldProps, tooMuch: string | null, noAgent: string | null): Mode {
  const { text, sending = false, error } = draft;
  const typed = text.trim() !== "";
  // The review may have ended since the field was opened.
  const problem = tooMuch ?? blocked;
  const idle = !sending && !problem;
  const begin = (how: Begin) => void beginComment(thread, how, to, begun);
  const save = () => {
    if (idle && typed) begin("save");
  };
  const said = problem ?? error;
  return {
    submit: save,
    footer: (
      <>
        {said ? (
          <p className="text-compact wrap-anywhere text-destructive" role="alert">
            {sentence(said)}
          </p>
        ) : (
          to.note && <p className="text-compact wrap-anywhere text-muted-foreground">{to.note}</p>
        )}
        <div className="flex flex-wrap items-center justify-end gap-2">
          <Button
            variant="outline"
            size="sm"
            className="mr-auto"
            disabled={!idle || Boolean(noAgent)}
            title={noAgent ?? (typed ? "The agent writes it out from your words" : "The agent writes it from the code")}
            onClick={() => begin("write")}
          >
            Let the agent write
          </Button>
          <div className="flex items-center gap-2">
            <Cancel review={thread.id} disabled={sending} />
            <Button variant="outline" size="sm" disabled={!idle || !typed || !to.target} onClick={() => begin("send")}>
              <SendIcon /> Send now
            </Button>
            <Button size="sm" disabled={!idle || !typed} title="Only you see it until you send it (Ctrl+Enter)" onClick={save}>
              Save draft
            </Button>
          </div>
        </div>
      </>
    ),
  };
}

/** Whatever becomes of it, the comment is a draft of the review first, so nothing typed is lost. */
async function beginComment(thread: Thread, how: Begin, { target }: Destination, begun: (comment: string) => void) {
  const draft = askDraft(thread.id);
  if (!draft || draft.sending) return;
  const { place, text, severity } = draft;
  setAskDraft(thread.id, { ...draft, sending: true, error: undefined });
  const answer = await store().beginComment({ thread_id: thread.id, place, text: text.trim(), severity, write: how === "write" });
  if ("error" in answer) return setAskDraft(thread.id, { ...draft, sending: false, error: answer.error });
  forgetUnsaved(thread.id, place);
  setAskDraft(thread.id, null);
  begun(answer.comment);
  if (how === "send" && target) await sendDraft(thread, answer.comment, target);
}
