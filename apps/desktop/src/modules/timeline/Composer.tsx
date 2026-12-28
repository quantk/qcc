import { ArrowUpIcon, ChevronDownIcon, CornerDownRightIcon, PaperclipIcon, PencilIcon, SquareIcon, XIcon } from "lucide-react";
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";

import type { ProviderInfo, SendMode, Thread, TokenUsage } from "../../api/protocol.gen";
import { store, useApp } from "../../state/store";
import { type ContextView, contextOf } from "../../state/context";
import { type QueuedMessage, type Timeline, queuedMessages } from "../../state/timeline";
import { BlockChips, BlockStack } from "../../ui/blocks";
import { CompletionList, useCompletion } from "../../ui/kit/Completion";
import { type ThreadContext, useUi } from "../../ui/registry";
import { onTouchScreen } from "../../ui/dialogFocus";
import { fromAttachment, toNewAttachment } from "../../state/attachments";
import { ComposerAttachmentList, useComposerAttachments } from "./ComposerAttachments";
import { insertAt, listenComposer, listenComposerFocus, readDraft, saveDraft } from "../../state/composerInput";
import { keyMode } from "../../state/keyMode";
import { composeMessage, notePictures } from "../../state/notes";
import { type CardField, ComposerCards } from "./Cards";
import { clearNotes, sendsCards, typeInNote, useThreadNotes } from "../../state/threadNotes";
import { useWholeChips } from "./wholeChips";
import {
  Context,
  ContextCacheUsage,
  ContextContent,
  ContextContentBody,
  ContextContentHeader,
  ContextInputUsage,
  ContextOutputUsage,
  ContextTrigger,
} from "@/components/ai-elements/context";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupTextarea } from "@/components/ui/input-group";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { ButtonGroup, ButtonGroupSeparator } from "@/components/ui/button-group";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";


const DELIVERIES: { mode: SendMode; title: string; description: string }[] = [
  { mode: "queue", title: "Queue", description: "Send it as its own turn once this one ends" },
  { mode: "steer", title: "Steer", description: "Feed it into the turn that is running now" },
];

/** `label` is what the bar shows; working shows none, only a pulsing dot. */
type Status = { text: string; label: string | null };

function composerStatus(thread: Thread): Status | null {
  if ((thread.pending_interactions ?? []).length > 0) return { text: "Waiting for your answer", label: "Waiting for you" };
  if (thread.status === "active") return { text: "Working…", label: null };
  if (thread.status === "failed") return { text: "Failed — send a message to try again", label: "Failed" };
  if (thread.environment?.state === "pending") return { text: "Preparing the environment…", label: "Preparing…" };
  return null;
}

export function Composer(props: { thread: Thread; timeline: Timeline; provider?: ProviderInfo; context: ThreadContext }) {
  const { thread, timeline, provider } = props;
  const [text, setText] = useState(() => readDraft(thread.id));
  const [sending, setSending] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  // The field last written in: the message's (null) or a card's. Completion and dictation go there.
  const [field, setField] = useState<string | null>(null);
  const active = useRef<HTMLTextAreaElement | null>(null);
  // What Enter does while the agent works (Alt+Enter does the other); a setting for every thread.
  const preferred: SendMode = useApp((state) => state.desktop.delivery ?? "queue");
  const busy = thread.status === "active";
  const steerable = provider?.capabilities.steer ?? false;
  const canSteer = busy && steerable;
  const delivery: SendMode = canSteer ? preferred : "queue";
  const other: SendMode = delivery === "steer" ? "queue" : "steer";
  const queued = useMemo(() => queuedMessages(timeline), [timeline]);
  const files = useComposerAttachments(thread.id);
  const pictures = provider?.capabilities.images ?? false;
  // Notes go out ahead of the text and are enough to send alone.
  const { cards: notes } = useThreadNotes(thread.id);
  const card = notes.find((note) => note.id === field);
  const canSend =
    (text.trim() !== "" || files.attachments.length > 0 || notes.length > 0) && files.ready && !sending;
  const sources = useUi((snapshot) => snapshot.completions);
  const completionContext = useMemo(() => ({ thread, provider }), [thread, provider]);
  const cardId = card?.id;
  const setFieldText = useCallback(
    (next: string) => (cardId === undefined ? setText(next) : typeInNote(thread.id, cardId, next)),
    [thread.id, cardId],
  );
  const completion = useCompletion({
    text: card?.text ?? text,
    setText: setFieldText,
    input: active,
    sources,
    context: completionContext,
  });
  const completionId = useId();
  const chips = useWholeChips();

  useEffect(() => {
    saveDraft(thread.id, text);
    const element = input.current;
    if (element) {
      element.style.height = "auto";
      element.style.height = `${Math.min(element.scrollHeight, 240)}px`;
    }
  }, [thread.id, text]);

  // Opening a thread on a phone is to read it: a focused field would bring the keyboard up over it.
  useEffect(() => {
    if (!onTouchScreen() && keyMode.fieldsMayFocus()) input.current?.focus();
  }, []);
  useEffect(() => {
    if (!thread.archived) return listenComposerFocus(thread.id, () => input.current?.focus());
  }, [thread.id, thread.archived]);

  // Text another module puts in (what was dictated) goes in at the caret of the field last
  // written in, and the caret stays right after it.
  const caretTo = useRef<number | null>(null);
  const writing = useRef({ card, text });
  writing.current = { card, text };
  useEffect(
    () =>
      listenComposer(thread.id, (inserted) => {
        const { card, text } = writing.current;
        const element = card ? active.current : input.current;
        const current = card?.text ?? text;
        const placed = insertAt(
          current,
          element?.selectionStart ?? current.length,
          element?.selectionEnd ?? current.length,
          inserted,
        );
        caretTo.current = placed.caret;
        writing.current = card
          ? { card: { ...card, text: placed.text }, text }
          : { card: undefined, text: placed.text };
        if (card) typeInNote(thread.id, card.id, placed.text);
        else setText(placed.text);
      }),
    [thread.id],
  );
  useEffect(() => {
    const element = card ? active.current : input.current;
    const caret = caretTo.current;
    if (caret === null || !element) return;
    caretTo.current = null;
    element.focus();
    element.setSelectionRange(caret, caret);
  }, [text, card]);

  const send = async (mode: SendMode) => {
    const message = composeMessage(notes, text);
    if (!canSend) return;
    setSending(true);
    sendsCards(thread.id, notes);
    const taken = await store().send(thread.id, message, mode, [], [...notePictures(notes), ...files.outgoing()]);
    setSending(false);
    if (taken) {
      setText("");
      files.clear();
      clearNotes(thread.id, notes);
    }
    if (keyMode.fieldsMayFocus()) input.current?.focus();
  };

  // Enter sends from any field, unless the completion list takes the key.
  const keyDown = (event: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (completion.onKeyDown(event)) return;
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    void send(event.altKey && canSteer ? other : delivery);
  };
  const paste = (event: React.ClipboardEvent<HTMLTextAreaElement>) => {
    if (files.paste(event.clipboardData)) event.preventDefault();
  };
  const focusField = (id: string | null, element: HTMLTextAreaElement) => {
    active.current = element;
    setField(id);
    completion.onCaret();
  };
  const cardField: CardField = {
    focus: focusField,
    change: (id, next) => {
      typeInNote(thread.id, id, next);
      completion.onCaret();
    },
    select: completion.onCaret,
    blur: completion.onBlur,
    keyDown,
    paste,
    leave: () => input.current?.focus(),
    completion: { field, listId: completionId, open: completion.open },
  };

  const choose = (mode: SendMode) => {
    store().setDesktop({ delivery: mode === "queue" ? null : mode });
  };

  const edit = async (message: QueuedMessage) => {
    const back = await store().unqueue(thread.id, message.queueId);
    if (back === null) return;
    const { text: taken, attachments = [] } = back;
    setText((current) => (current.trim() ? `${current.trimEnd()}\n\n${taken}` : taken));
    files.restore(attachments);
    input.current?.focus();
  };

  const steerNow = async (message: QueuedMessage) => {
    const back = await store().unqueue(thread.id, message.queueId);
    if (back === null) return;
    const attachments = (back.attachments ?? []).map((attachment) => toNewAttachment(fromAttachment(attachment)));
    await store().send(thread.id, back.text, "steer", [], attachments);
  };

  if (thread.archived) {
    return (
      <div className="border-t p-3.5 text-center text-sm text-muted-foreground">
        This thread is archived. Its timeline stays readable.
      </div>
    );
  }

  const context = contextOf(thread, timeline.stats);
  const status = composerStatus(thread);
  return (
    <div className="border-t px-6 pt-2.5 pb-3.5">
      <form
        className="mx-auto max-w-[812px]"
        onSubmit={(event) => {
          event.preventDefault();
          void send(delivery);
        }}
      >
        {/* Blocks the layout pins over the message box (`thread.dock`). */}
        {/* A block may draw nothing when its moment passed (the activity bar after a wait):
            the gap under the stack is there only while some block shows. */}
        <div className="empty:hidden [&:has(>div>div:not(:empty))]:mb-1.5">
          <BlockStack slot="thread.dock" context={props.context} />
        </div>
        {queued.length > 0 && (
          <QueuedList
            messages={queued}
            canSteer={canSteer}
            steer={(message) => void steerNow(message)}
            edit={(message) => void edit(message)}
            remove={(message) => void store().unqueue(thread.id, message.queueId)}
          />
        )}
        <div className="relative">
          <CompletionList
            completion={completion}
            id={completionId}
            className="absolute inset-x-0 bottom-full z-50 mb-1.5"
          />
          <InputGroup className={cn("bg-card", files.dragging && "border-primary ring-3 ring-primary/30")}>
            {notes.length > 0 && (
              <InputGroupAddon
                align="block-start"
                className="cursor-auto flex-col items-stretch gap-0 p-0 font-normal text-foreground select-auto"
                // The addon's own click would take the focus from a card to an input of the bar.
                onClick={() => {}}
              >
                <ComposerCards threadId={thread.id} field={cardField} />
              </InputGroupAddon>
            )}
            {files.attachments.length > 0 && (
              <InputGroupAddon align="block-start">
                <ComposerAttachmentList state={files} />
              </InputGroupAddon>
            )}
            <InputGroupTextarea
              ref={input}
              rows={1}
              className="timeline-text-input max-h-60 min-h-0 px-3 pt-2.5"
              value={text}
              placeholder={
                !busy
                  ? notes.length > 0
                    ? "Add a message, or send the notes as they are…"
                    : "Message the agent…"
                  : delivery === "steer"
                    ? "Add to what the agent is doing now…"
                    : "Queue a message for when this turn ends…"
              }
              role="combobox"
              aria-autocomplete="list"
              aria-expanded={!card && completion.open}
              aria-controls={!card && completion.open ? completionId : undefined}
              onChange={(event) => {
                setText(event.target.value);
                completion.onCaret();
              }}
              onSelect={completion.onCaret}
              onFocus={(event) => focusField(null, event.currentTarget)}
              onBlur={completion.onBlur}
              onPaste={paste}
              onKeyDown={keyDown}
            />
            {/* One line, always: the chips, then the status with the send controls. As the bar (the
                `composer` container) narrows, the effort and mode chips drop their labels (700px),
                then the model chip its name (560px, or sooner when too little of it would show:
                `useNameRoom`), then the agents chip all but its total and
                who waits, the status its word and the context its percentage, or all of it
                without a ring (520px), and last Send its word, the chips their chevrons, the
                agents chip who waits (its tint stays) and the context its ring (400px; the Context
                panel still has it). The queries are in px: under the webview's zoom, rem in them
                scales. */}
            <InputGroupAddon align="block-end" className="@container/composer flex-nowrap gap-2">
              <div className="flex min-w-0 flex-1 items-center gap-x-3 @max-[560px]/composer:gap-x-2">
                <InputGroupButton
                  size="icon-xs"
                  variant="ghost"
                  className="flex-none"
                  onClick={() => void files.pick().then(() => input.current?.focus())}
                  aria-label="Attach files"
                  title={
                    pictures
                      ? "Attach files · or paste or drop them here"
                      : "Attach files · or paste or drop them here. This agent is told where they are saved; it does not see images as pictures"
                  }
                >
                  <PaperclipIcon />
                </InputGroupButton>
                {files.dragging && <span className="truncate text-primary">Drop to attach</span>}
                {/* A chip that does not fit even so is hidden whole, never cut in the middle. The
                    padding keeps the focus rings in. */}
                <BlockChips
                  ref={chips}
                  slot="thread.composer"
                  context={props.context}
                  className="-m-1 flex min-w-0 flex-1 items-center gap-1.5 overflow-hidden p-1 **:data-cut:invisible"
                />
              </div>
              <div className="flex flex-none items-center gap-2">
                <ComposerStatus status={status} />
                {context && <ContextUsage context={context} last={timeline.usage?.last} />}
                <div className="flex flex-none items-center gap-2">
                  {busy && (
                    <InputGroupButton
                      variant="destructive"
                      size="sm"
                      onClick={() => void store().stop(thread.id)}
                      aria-label="Stop"
                      title="Stop: interrupt the running turn"
                    >
                      <SquareIcon />
                    </InputGroupButton>
                  )}
                  <SendButton
                    busy={busy}
                    steerable={steerable}
                    preferred={preferred}
                    disabled={!canSend}
                    notes={notes.length}
                    choose={choose}
                    input={input}
                  />
                </div>
              </div>
            </InputGroupAddon>
          </InputGroup>
        </div>
      </form>
    </div>
  );
}

function QueuedList(props: {
  messages: readonly QueuedMessage[];
  canSteer: boolean;
  steer: (message: QueuedMessage) => void;
  edit: (message: QueuedMessage) => void;
  remove: (message: QueuedMessage) => void;
}) {
  return (
    <section aria-label="Queued messages" className="mb-2 rounded-lg border bg-card/60 px-3 py-2">
      <h3 className="mb-1 text-xs font-medium text-muted-foreground">
        Queued — each runs as its own turn when the agent is free
      </h3>
      <ol className="flex flex-col gap-1">
        {props.messages.map((message) => (
          <li key={message.queueId} className="flex items-center gap-2 text-sm">
            <span className="min-w-0 flex-1 truncate" title={message.text}>
              {message.text}
            </span>
            {message.attachments.length > 0 && (
              <span
                className="flex items-center gap-0.5 text-xs text-muted-foreground"
                title={message.attachments.map((attachment) => attachment.name).join("\n")}
              >
                <PaperclipIcon className="size-3" /> {message.attachments.length}
              </span>
            )}
            {props.canSteer && (
              <Button type="button" variant="ghost" size="xs" onClick={() => props.steer(message)} title="Feed it into the running turn now">
                <CornerDownRightIcon /> Steer now
              </Button>
            )}
            <Button type="button" variant="ghost" size="icon-xs" onClick={() => props.edit(message)} aria-label="Edit" title="Take it back into the composer">
              <PencilIcon />
            </Button>
            <Button type="button" variant="ghost" size="icon-xs" onClick={() => props.remove(message)} aria-label="Remove" title="Drop it from the queue">
              <XIcon />
            </Button>
          </li>
        ))}
      </ol>
    </section>
  );
}

/** The same numbers as the context panel's headline, so the two never disagree. */
function ContextUsage({ context, last }: { context: ContextView; last?: TokenUsage }) {
  const breakdown = last !== undefined && last.input_tokens + (last.cached_input_tokens ?? 0) + last.output_tokens > 0;
  return (
    <Context usedTokens={context.used} maxTokens={context.window} usage={last}>
      <ContextTrigger
        className={cn(
          "flex-none @max-[400px]/composer:hidden",
          "@max-[520px]/composer:**:data-[slot=context-share]:hidden",
          "@max-[520px]/composer:has-data-[slot=context-tokens]:hidden",
        )}
      />
      <ContextContent>
        <ContextContentHeader />
        {breakdown && (
          <ContextContentBody>
            <span className="mb-1 text-xs font-medium">Last request</span>
            <ContextInputUsage />
            <ContextCacheUsage />
            <ContextOutputUsage />
          </ContextContentBody>
        )}
      </ContextContent>
    </Context>
  );
}

/** The live region stays mounted, so screen readers hear each status as it changes. */
function ComposerStatus({ status }: { status: Status | null }) {
  return (
    <span role="status" aria-live="polite" className="flex items-center" title={status?.text}>
      {status && <span className="sr-only">{status.text}</span>}
      {status?.label === null && (
        <span aria-hidden className="status-working size-2 flex-none rounded-full bg-current" />
      )}
      {status?.label && (
        <>
          <span aria-hidden className="max-w-36 truncate @max-[520px]/composer:hidden">
            {status.label}
          </span>
          <span aria-hidden className="hidden size-2 flex-none rounded-full bg-current @max-[520px]/composer:block" />
        </>
      )}
    </span>
  );
}

/**
 * Sends with the current delivery. For an agent that can steer, an attached chevron picks what
 * Enter does while a turn runs (queue or steer), also beforehand; Alt+Enter does the other.
 */
function SendButton(props: {
  busy: boolean;
  steerable: boolean;
  preferred: SendMode;
  disabled: boolean;
  /** How many cards go with the message. */
  notes: number;
  choose: (mode: SendMode) => void;
  input: React.RefObject<HTMLTextAreaElement | null>;
}) {
  const { busy, steerable, preferred } = props;
  const delivery: SendMode = steerable ? preferred : "queue";
  const current = DELIVERIES.find((entry) => entry.mode === delivery)!;
  const other = delivery === "steer" ? "queue" : "steer";
  const title = !busy
    ? steerable
      ? `Enter · while the agent works: ${current.title.toLowerCase()}`
      : "Enter"
    : steerable
      ? `${current.description} · Enter · Alt+Enter to ${other} instead`
      : "This agent cannot take a message in the middle of a turn, so it waits for the turn to end · Enter";
  const send = (
    <InputGroupButton
      type="submit"
      variant="default"
      size="sm"
      disabled={props.disabled}
      title={title}
      aria-label={`${busy ? current.title : "Send"}${props.notes > 0 ? ` · ${props.notes} ${props.notes === 1 ? "note" : "notes"}` : ""}`}
    >
      <span>
        <span className="@max-[400px]/composer:hidden">{busy ? current.title : "Send"}</span>
        {props.notes > 0 && (
          <>
            <span className="@max-[400px]/composer:hidden"> · </span>
            {props.notes}
            <span className="@max-[520px]/composer:hidden">{props.notes === 1 ? " note" : " notes"}</span>
          </>
        )}
      </span>
      <ArrowUpIcon />
    </InputGroupButton>
  );
  if (!steerable) return send;
  return (
    <ButtonGroup>
      {send}
      <ButtonGroupSeparator className="bg-primary-foreground/30" />
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <InputGroupButton
              variant="default"
              size="sm"
              className="px-1"
              aria-label="What Enter does while the agent works"
              title="Queue or steer"
            />
          }
        >
          <ChevronDownIcon />
        </DropdownMenuTrigger>
        <DropdownMenuContent side="top" align="end" className="w-auto min-w-64" finalFocus={props.input}>
          <DropdownMenuGroup>
            <DropdownMenuLabel>While the agent works, Enter will</DropdownMenuLabel>
            <DropdownMenuRadioGroup
              value={delivery}
              onValueChange={(value: unknown) => {
                if (value === "queue" || value === "steer") props.choose(value);
              }}
            >
              {DELIVERIES.map((entry) => (
                <DropdownMenuRadioItem key={entry.mode} value={entry.mode} closeOnClick>
                  <span className="flex flex-col">
                    <span>{entry.title}</span>
                    <span className="text-xs text-muted-foreground">{entry.description}</span>
                  </span>
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuGroup>
        </DropdownMenuContent>
      </DropdownMenu>
    </ButtonGroup>
  );
}
