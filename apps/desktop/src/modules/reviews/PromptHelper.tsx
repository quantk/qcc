// Writes the prompt of the pre-review with the user: a question at a time, then an agent
// makes the prompt of the answers. The settings get it only by the button for that.

import { ArrowLeftIcon, ArrowRightIcon, ColumnsIcon, LoaderCircleIcon, SparklesIcon, TriangleAlertIcon } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";

import type { Question, Settings } from "../../api/protocol.gen";
import {
  type HelperAnswers,
  type HelperStep,
  type PromptRequest,
  anyGiven,
  clarifiedBy,
  draftOf,
  helperSteps,
  isGiven,
  plainPrompt,
} from "../../state/promptHelper";
import { PromptWriter, type WriterBase, type WriterState } from "../../state/promptWriter";
import { type Draft, choose, emptyDraft, keyAction, rowCount, write } from "../../state/questions";
import { reviewPrompt } from "../../state/reviewMode";
import { findProvider } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { InteractionPrompt, StopButton } from "../../ui/kit";
import { QuestionStep } from "../../ui/kit/QuestionsPrompt";
import { useReviewer } from "./reader";
import { Button } from "@/components/ui/button";
import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";

/** What outlives the dialog while the settings are open. */
export type PromptHelp = {
  answers: HelperAnswers;
  /** Written and not put into the settings. */
  text: string | null;
  /** What stood in the settings before each prompt of the helper, the last one last. */
  before: readonly string[];
};

export const NO_HELP: PromptHelp = { answers: {}, text: null, before: [] };

export function PromptHelper(props: {
  settings: Settings;
  /** The prompt qcc comes with. */
  standard: string;
  help: PromptHelp;
  keep: (help: PromptHelp) => void;
  use: (prompt: string) => void;
  close: () => void;
}) {
  const { settings, standard, help, keep } = props;
  const current = reviewPrompt(settings, standard).trim() || standard;
  const { agent, problem, words } = useReviewer(settings);
  const { steps, loading } = useSteps(agent?.provider);
  const { writer, state } = useWriter(help.text);
  const [answers, setAnswers] = useState(help.answers);
  const [at, setAt] = useState(0);
  // The questions over a prompt that is written: it stays until another takes its place.
  const [asking, setAsking] = useState(help.text === null);
  const writeButton = useRef<HTMLButtonElement>(null);
  const step = steps[Math.min(at, steps.length - 1)]!;
  const last = at === steps.length - 1;
  const base: WriterBase = { steps, answers, current, standard: current === standard };

  const answer = (id: HelperStep["id"], draft: Draft) => setAnswers((all) => ({ ...all, [id]: draft }));
  const close = () => {
    keep({ ...help, answers, text: state.text });
    props.close();
  };
  const ask = () => {
    if (!agent) return;
    setAsking(false);
    void writer.write(agent, base);
  };
  const plain = () => {
    writer.stop();
    writer.edit(plainPrompt(steps, answers));
    setAsking(false);
  };
  const reopen = () => {
    writer.stop();
    setAsking(true);
    setAt(steps.length - 1);
  };
  // An agent is started by its button alone, so Enter goes only as far as to that.
  const next = () => (last ? writeButton.current?.focus() : setAt(at + 1));

  const written = !asking && state.text !== null;
  const work = state.phase.kind !== "idle" && (
    <Work
      state={state}
      writer={writer}
      words={words}
      retry={agent && (() => void writer.retry(agent))}
      stop={written ? writer.stop : reopen}
      plain={written ? null : plain}
    />
  );
  return (
    <Sheet open onOpenChange={(open) => !open && close()}>
      <SheetContent className={written ? "sm:max-w-3xl" : "sm:max-w-xl"}>
        <SheetHeader>
          <SheetTitle>{written ? "The new prompt" : "Write the prompt with an agent"}</SheetTitle>
          <SheetDescription>
            {written
              ? "Edit it, or have it changed in words. The settings keep the present one until you use this."
              : asking
                ? `Step ${at + 1} of ${steps.length}. Skip what does not matter to you.`
                : "Your answers are kept."}
          </SheetDescription>
        </SheetHeader>
        {asking && (
          <>
            <StepBody
              key={step.id}
              step={step}
              draft={draftOf(answers, step)}
              loading={loading}
              change={(draft) => answer(step.id, draft)}
              next={next}
              turn={(by) => setAt(Math.max(0, Math.min(steps.length - 1, at + by)))}
            />
            {last && (
              <p className="flex items-start gap-1.5 text-compact text-muted-foreground" role="status">
                {problem ? <TriangleAlertIcon aria-hidden className="mt-0.5 size-3.5 flex-none text-warning" /> : <SparklesIcon aria-hidden className="mt-0.5 size-3.5 flex-none" />}
                <span className="min-w-0 wrap-anywhere">
                  {problem && `${problem} `}
                  {!anyGiven(answers)
                    ? "Answer at least one question to have something to write from."
                    : words
                      ? `${words} writes it from your answers, in one request. It sees no code and changes nothing.`
                      : "qcc found no agent on this computer, but the prompt can be put together without one."}
                </span>
              </p>
            )}
            <Footer>
              {at > 0 && (
                <Button variant="ghost" onClick={() => setAt(at - 1)}>
                  <ArrowLeftIcon /> Back
                </Button>
              )}
              {state.text !== null && (
                <Button variant="ghost" onClick={() => setAsking(false)}>
                  To the written one
                </Button>
              )}
              <span className="flex-1" />
              {last ? (
                <>
                  <Button variant="outline" disabled={!anyGiven(answers)} title="Put it together from ready phrases" onClick={plain}>
                    Without an agent
                  </Button>
                  <Button ref={writeButton} disabled={!agent || !anyGiven(answers)} onClick={ask}>
                    <SparklesIcon /> Write the prompt
                  </Button>
                </>
              ) : (
                <>
                  <Button
                    variant="ghost"
                    onClick={() => {
                      answer(step.id, emptyDraft);
                      setAt(at + 1);
                    }}
                  >
                    Skip
                  </Button>
                  <Button disabled={!isGiven(draftOf(answers, step))} onClick={next}>
                    Next <ArrowRightIcon />
                  </Button>
                </>
              )}
            </Footer>
          </>
        )}
        {!asking && !written && (
          <>
            {work}
            <Footer>
              <Button variant="ghost" className="mr-auto" onClick={reopen}>
                <ArrowLeftIcon /> Back to the questions
              </Button>
            </Footer>
          </>
        )}
        {written && (
          <Written
            text={state.text ?? ""}
            current={current}
            work={work}
            busy={state.phase.kind === "working" || state.phase.kind === "waiting"}
            edit={writer.edit}
            redo={agent && ((wish) => void writer.redo(agent, base, wish))}
            back={reopen}
            use={(prompt) => {
              keep({ answers, text: null, before: [...help.before, current] });
              props.use(prompt);
              props.close();
            }}
          />
        )}
      </SheetContent>
    </Sheet>
  );
}

/** The questions, with the skills the agent has once it named them. */
function useSteps(provider: string | undefined): { steps: HelperStep[]; loading: boolean } {
  const lists = useApp((state) => (provider ? (findProvider(state.allPlugins, provider)?.capabilities.list_skills ?? false) : false));
  const known = useApp((state) => (provider && lists ? state.agentSkills[provider] : undefined));
  useEffect(() => {
    if (provider && lists) void store().loadAgentSkills(provider);
  }, [provider, lists]);
  const steps = useMemo(() => helperSteps(known?.items ?? [], navigator.language), [known?.items]);
  return { steps, loading: known?.loading ?? false };
}

/** The writer of one opening of the dialog. Its thread goes with it. */
function useWriter(text: string | null): { writer: PromptWriter; state: WriterState } {
  const [writer] = useState(() => {
    const { api, adopt } = store();
    return new PromptWriter(
      {
        start: async (agent, message) => {
          const { thread } = await api.call("review.write_prompt", { ...agent, text: message });
          adopt(thread);
          return thread;
        },
        send: async (thread, message) => void (await api.call("thread.send", { thread_id: thread, text: message, delivery: "queue" })),
        // One that cannot be told so is ended by the daemon itself, later.
        end: (thread) => void api.call("review.end_prompt", { thread_id: thread }).catch(() => {}),
      },
      text,
    );
  });
  const state = useSyncExternalStore(writer.subscribe, writer.getState);
  const { thread: id } = state;
  const thread = useApp((app) => (id ? app.threads[id] : undefined));
  const timeline = useApp((app) => (id ? app.timelines[id] : undefined));
  useEffect(() => (id ? store().hold(id) : undefined), [id]);
  useEffect(() => writer.observe(thread, timeline), [writer, thread, timeline]);
  useEffect(() => () => writer.stop(), [writer]);
  return { writer, state };
}

function Footer({ children }: { children: ReactNode }) {
  // One row on a phone too: these are steps back and forth, not a choice of what to do.
  return <SheetFooter className="flex-row flex-wrap items-center justify-end">{children}</SheetFooter>;
}

/** The highlighted row and the keys of a question; they are those of the questions of agents. */
function Choices(props: {
  question: Question;
  draft: Draft;
  change: (draft: Draft) => void;
  /** Enter on an answer, or one choice that is the whole of it. */
  done: () => void;
  turn?: (by: number) => void;
  focused?: boolean;
  titled?: boolean;
  className?: string;
}) {
  const { question, draft, change, done, turn, focused = true, titled = true } = props;
  const options = question.options ?? [];
  const chosen = options.findIndex(({ id }) => draft.selected.includes(id));
  const [highlighted, setHighlighted] = useState(Math.max(0, chosen));
  // The keys work only here, so nothing is marked for them while the focus is elsewhere.
  const [inside, setInside] = useState(focused);
  const box = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (focused) box.current?.focus({ preventScroll: true });
  }, [focused]);
  useEffect(() => {
    box.current?.querySelector("[data-highlighted]")?.scrollIntoView({ block: "nearest" });
  }, [highlighted]);

  const pick = (row: number, byKey: boolean) => {
    const option = options[row];
    if (!option) {
      if (row === options.length && question.allow_text) {
        setHighlighted(row);
        field.current?.focus();
      }
      return;
    }
    setHighlighted(row);
    change(choose(question, draft, option.id));
    if (!byKey) box.current?.focus({ preventScroll: true });
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.nativeEvent.isComposing) return;
    if (event.target === field.current) {
      if (event.key !== "Enter") return;
      event.preventDefault();
      if (isGiven(draft)) done();
      return;
    }
    const action = keyAction(event.key, event.shiftKey, highlighted);
    // Tab goes to the buttons of the dialog, as in any other.
    if (action.type === "none" || event.key === "Tab" || (action.type === "step" && !turn)) return;
    event.preventDefault();
    switch (action.type) {
      case "move": {
        const rows = rowCount(question);
        if (rows > 0) setHighlighted((highlighted + action.by + rows) % rows);
        break;
      }
      case "step":
        turn?.(action.by);
        break;
      case "pick":
        pick(action.row, true);
        break;
      case "confirm":
        if (isGiven(draft)) done();
        else pick(highlighted, true);
    }
  };
  return (
    <div
      ref={box}
      role="group"
      aria-label={question.question}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onFocus={() => setInside(true)}
      onBlur={() => setInside(false)}
      className={cn("-m-1.5 rounded-control p-1.5 outline-none focus-visible:ring-2 focus-visible:ring-ring/50", props.className)}
    >
      <QuestionStep
        question={question}
        draft={draft}
        showText={titled}
        highlighted={inside ? highlighted : -1}
        hovered={null}
        disabled={false}
        field={field}
        onHover={() => {}}
        onPick={(row) => pick(row, false)}
        onWrite={(text) => change(write(question, draft, text))}
      />
    </div>
  );
}

function StepBody(props: {
  step: HelperStep;
  draft: Draft;
  /** The agent is still asked for its skills. */
  loading: boolean;
  change: (draft: Draft) => void;
  next: () => void;
  turn: (by: number) => void;
}) {
  const { step, draft, loading, change, next, turn } = props;
  if (step.long === undefined) return <Choices question={step.question} draft={draft} change={change} done={next} turn={turn} />;
  return (
    <div className="flex flex-col gap-3">
      <Field>
        <FieldLabel htmlFor="prompt-helper-team">{step.question.question}</FieldLabel>
        <Textarea
          id="prompt-helper-team"
          autoFocus
          rows={4}
          className="max-h-48"
          placeholder={step.long}
          value={draft.text}
          onChange={(event) => change({ ...draft, text: event.target.value })}
          onKeyDown={(event) => {
            if (event.key !== "Enter" || !(event.ctrlKey || event.metaKey)) return;
            event.preventDefault();
            next();
          }}
        />
      </Field>
      {loading && (
        <p className="flex items-center gap-2 text-compact text-muted-foreground" role="status">
          <LoaderCircleIcon aria-hidden className="size-3.5 animate-spin" /> Asking the agent for its skills…
        </p>
      )}
      {step.options.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <p className="text-sm font-medium">Skills and commands to use</p>
          <Choices
            question={{ ...step.question, question: "Skills and commands to use", allow_text: false }}
            draft={draft}
            change={change}
            done={next}
            focused={false}
            titled={false}
            className="max-h-56 overflow-y-auto"
          />
        </div>
      )}
    </div>
  );
}

/** What the agent does, wants or failed at. */
function Work(props: { state: WriterState; writer: PromptWriter; words: string | null; retry: (() => void) | undefined; stop: () => void; plain: (() => void) | null }) {
  const { state, writer, words, retry, stop, plain } = props;
  const { phase, thread } = state;
  switch (phase.kind) {
    case "idle":
      return null;
    case "working":
      return (
        <p className="flex items-center gap-2 text-sm text-muted-foreground" role="status">
          <LoaderCircleIcon aria-hidden className="size-4 flex-none animate-spin" />
          <span className="min-w-0 flex-1 wrap-anywhere">{words ?? "The agent"} is writing…</span>
          <StopButton labelled what="writing" onStop={stop} />
        </p>
      );
    case "waiting":
      return thread && phase.requests.map(({ id, request }) => <InteractionPrompt key={id} threadId={thread} id={id} request={request} />);
    case "question":
      return <AskedBack key={phase.question.question} question={phase.question} writer={writer} />;
    case "failed":
      return (
        <div className="flex flex-col gap-2" role="alert">
          <p className="flex items-start gap-2 text-sm">
            <TriangleAlertIcon aria-hidden className="mt-0.5 size-4 flex-none text-warning" />
            <span className="min-w-0 whitespace-pre-wrap wrap-anywhere">{phase.why}</span>
          </p>
          {phase.said && (
            <pre className="max-h-40 overflow-auto rounded-control bg-muted px-3 py-2 font-sans text-compact whitespace-pre-wrap wrap-anywhere">{phase.said}</pre>
          )}
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={!retry} onClick={retry}>
              Try again
            </Button>
            {plain ? (
              <Button variant="outline" size="sm" title="Put it together from ready phrases" onClick={plain}>
                Without an agent
              </Button>
            ) : (
              <Button variant="outline" size="sm" onClick={writer.stop}>
                Leave it as it is
              </Button>
            )}
          </div>
        </div>
      );
  }
}

function AskedBack({ question, writer }: { question: Question; writer: PromptWriter }) {
  const [draft, setDraft] = useState(emptyDraft);
  const tell = (draft: Draft) => void writer.answer(clarifiedBy(question, draft));
  return (
    <div className="flex flex-col gap-3">
      <p className="text-compact text-muted-foreground">The agent asks, before it writes:</p>
      <Choices question={question} draft={draft} change={setDraft} done={() => tell(draft)} />
      <div className="flex justify-end gap-2">
        <Button variant="ghost" title="Leave it to the agent" onClick={() => tell(emptyDraft)}>
          Skip
        </Button>
        <Button disabled={!isGiven(draft)} onClick={() => tell(draft)}>
          Answer
        </Button>
      </div>
    </div>
  );
}

function Written(props: {
  text: string;
  current: string;
  work: ReactNode;
  busy: boolean;
  edit: (text: string) => void;
  redo: ((wish: NonNullable<PromptRequest["redo"]>["wish"]) => void) | undefined;
  back: () => void;
  use: (prompt: string) => void;
}) {
  const { text, current, work, busy, edit, redo, back, use } = props;
  const [comparing, setComparing] = useState(false);
  const [wish, setWish] = useState("");
  const same = text.trim() === current;
  const change = () => {
    if (!redo || busy || !wish.trim() || !text.trim()) return;
    redo(wish.trim());
    setWish("");
  };
  return (
    <>
      <div className={cn("grid gap-3", comparing && "sm:grid-cols-2")}>
        <Field className="min-w-0">
          <FieldLabel htmlFor="prompt-helper-text">New</FieldLabel>
          <Textarea
            id="prompt-helper-text"
            className="max-h-[45dvh] min-h-40"
            value={text}
            disabled={busy}
            onChange={(event) => edit(event.target.value)}
          />
        </Field>
        {comparing && (
          <Field className="min-w-0">
            <FieldLabel htmlFor="prompt-helper-current">In the settings now</FieldLabel>
            <Textarea id="prompt-helper-current" readOnly className="max-h-[45dvh] min-h-40 bg-muted/40 text-muted-foreground" value={current} />
          </Field>
        )}
      </div>
      {work || (
        <div className="flex items-center gap-2">
          <Input
            aria-label="What to change in it"
            placeholder="What to change: shorter, add migrations…"
            value={wish}
            disabled={!redo}
            onChange={(event) => setWish(event.target.value)}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
              event.preventDefault();
              change();
            }}
          />
          <Button variant="outline" disabled={!redo || !wish.trim() || !text.trim()} onClick={change}>
            <SparklesIcon /> Change
          </Button>
        </div>
      )}
      <Footer>
        <Button variant="ghost" onClick={back}>
          <ArrowLeftIcon /> Questions
        </Button>
        <Button variant="ghost" className="mr-auto" aria-pressed={comparing} onClick={() => setComparing(!comparing)}>
          <ColumnsIcon /> {comparing ? "Hide the present one" : "Compare"}
        </Button>
        <Button disabled={busy || !text.trim() || same} title={same ? "It is the one in the settings already" : undefined} onClick={() => use(text.trim())}>
          Use this prompt
        </Button>
      </Footer>
    </>
  );
}
