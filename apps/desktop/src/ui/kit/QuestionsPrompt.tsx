// Questions an agent asked together, answered in one card: a tab per question, a list of
// options to pick from, a field for one's own words and a last step to send them all.
import { CircleCheckIcon, CircleIcon, MessageCircleQuestionIcon, SendIcon } from "lucide-react";
import { useRef, useState, type KeyboardEvent } from "react";

import type { InteractionId, InteractionResolution, Question, ThreadId } from "../../api/protocol.gen";
import {
  allAnswered,
  answerText,
  choose,
  drafts,
  emptyDraft,
  isAnswered,
  keyAction,
  questionName,
  resolution,
  rowCount,
  stepCount,
  write,
  type Draft,
} from "../../state/questions";
import { store } from "../../state/store";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Item, ItemContent, ItemMedia, ItemTitle } from "@/components/ui/item";
import { Kbd } from "@/components/ui/kbd";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";

/** The radio of the field for one's own words. */
const OWN_WORDS = "\u0000own-words";

type Props = { threadId: ThreadId; id: InteractionId; questions: Question[] };

export function QuestionsPrompt({ threadId, id, questions }: Props) {
  const [given, setGiven] = useState<Draft[]>(() => drafts(questions));
  const [step, setStep] = useState(0);
  const [highlighted, setHighlighted] = useState(0);
  const [hovered, setHovered] = useState<string | null>(null);
  const [sent, setSent] = useState(false);
  const card = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);

  const steps = stepCount(questions);
  const several = questions.length > 1;
  const reviewing = step === questions.length;
  const question = questions[step];
  const draft = given[step] ?? emptyDraft;
  const ready = allAnswered(questions, given);

  const send = (answer: InteractionResolution) => {
    setSent(true);
    void store()
      .resolve(threadId, id, answer)
      .then((result) => {
        if (result === null) setSent(false);
      });
  };
  const submit = () => {
    if (ready && !sent) send(resolution(given));
  };

  const goTo = (next: number) => {
    const target = Math.max(0, Math.min(steps - 1, next));
    setStep(target);
    setHovered(null);
    const options = questions[target]?.options ?? [];
    const chosen = options.findIndex((option) => given[target]?.selected.includes(option.id));
    setHighlighted(Math.max(0, chosen));
  };

  const update = (at: number, change: (question: Question, draft: Draft) => Draft) => {
    const asked = questions[at];
    if (asked) setGiven((all) => all.map((draft, index) => (index === at ? change(asked, draft) : draft)));
  };

  const pick = (row: number) => {
    if (!question) return;
    const options = question.options ?? [];
    setHighlighted(row);
    if (row === options.length && question.allow_text) {
      field.current?.focus();
      return;
    }
    const option = options[row];
    if (!option) return;
    update(step, (question, draft) => choose(question, draft, option.id));
    // One choice is the whole answer: go on to the next question, as the agents' own UIs do.
    if (several && !question.multi_select) goTo(step + 1);
  };

  const confirm = () => {
    if (reviewing || !question) return submit();
    if (!isAnswered(question, draft)) return pick(highlighted);
    if (several) goTo(step + 1);
    else submit();
  };

  // Keys go to the card, not to the control last clicked or a field that is gone.
  const refocus = () => card.current?.focus({ preventScroll: true });

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (sent || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.target === field.current) {
      if (event.key === "Enter") {
        event.preventDefault();
        refocus();
        confirm();
      } else if (event.key === "Escape") {
        event.preventDefault();
        refocus();
      }
      return;
    }
    const action = keyAction(event.key, event.shiftKey, highlighted);
    if (action.type === "none" || (action.type === "step" && !several)) return;
    event.preventDefault();
    event.stopPropagation();
    switch (action.type) {
      case "move": {
        const rows = question ? rowCount(question) : 0;
        if (rows > 0) setHighlighted((highlighted + action.by + rows) % rows);
        break;
      }
      case "step":
        goTo(step + action.by);
        break;
      case "pick":
        if (!reviewing) pick(action.row);
        break;
      case "confirm":
        confirm();
        break;
    }
  };

  return (
    <Item
      ref={card}
      variant="outline"
      size="sm"
      // The blue border is the sidebar's color for "waiting for you".
      className="@container flex-col items-stretch gap-2 border-(--blue) bg-card outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
      data-waiting-card="keys"
      role="group"
      aria-label="The agent is waiting for your answers"
      tabIndex={0}
      onKeyDown={onKeyDown}
      onClick={(event) => event.stopPropagation()}
    >
      <div className="flex items-start gap-2">
        <ItemMedia variant="icon">
          <MessageCircleQuestionIcon />
        </ItemMedia>
        <ItemContent className="min-w-0">
          <ItemTitle className="wrap-anywhere">
            {several ? `The agent asks ${questions.length} questions` : questions[0]?.question}
          </ItemTitle>
        </ItemContent>
      </div>

      {several && (
        <Tabs
          value={step}
          onValueChange={(value) => {
            goTo(value as number);
            refocus();
          }}
        >
          <TabsList variant="line" className="max-w-full flex-wrap justify-start">
            {questions.map((question, at) => {
              const answered = isAnswered(question, given[at] ?? emptyDraft);
              return (
                <TabsTrigger key={at} value={at} className="flex-none" title={question.question}>
                  {answered ? <CircleCheckIcon className="text-(--green)" /> : <CircleIcon />}
                  <span className="max-w-40 truncate">{questionName(question)}</span>
                </TabsTrigger>
              );
            })}
            <TabsTrigger value={questions.length} className="flex-none">
              <SendIcon />
              Submit
            </TabsTrigger>
          </TabsList>
        </Tabs>
      )}

      {reviewing ? (
        <Review questions={questions} given={given} onOpen={goTo} />
      ) : (
        question && (
          <QuestionStep
            question={question}
            draft={draft}
            showText={several}
            highlighted={highlighted}
            hovered={hovered}
            disabled={sent}
            field={field}
            onHover={setHovered}
            onPick={(row) => {
              pick(row);
              if (row < (question.options ?? []).length) refocus();
            }}
            onWrite={(text) => update(step, (question, draft) => write(question, draft, text))}
          />
        )
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="ghost" disabled={sent} onClick={() => send({ type: "cancelled" })}>
          Cancel
        </Button>
        <span className="mr-auto hidden items-center gap-1 text-xs text-muted-foreground @md:flex">
          <Kbd>↑↓</Kbd>
          <Kbd>1–9</Kbd> choose
          {several && (
            <>
              <Kbd>←→</Kbd> question
            </>
          )}
          <Kbd>Enter</Kbd> {several && !reviewing ? "next" : "send"}
        </span>
        {several && !reviewing ? (
          <Button size="sm" variant="outline" disabled={sent} onClick={() => goTo(step + 1)}>
            Next
          </Button>
        ) : (
          <Button size="sm" disabled={sent || !ready} onClick={submit}>
            Submit
          </Button>
        )}
      </div>
    </Item>
  );
}

/** One question: its options, and the field for one's own words. The keys are up to whoever shows it. */
export function QuestionStep(props: {
  question: Question;
  draft: Draft;
  showText: boolean;
  highlighted: number;
  hovered: string | null;
  disabled: boolean;
  field: React.RefObject<HTMLInputElement | null>;
  onHover: (option: string | null) => void;
  onPick: (row: number) => void;
  onWrite: (text: string) => void;
}) {
  const { question, draft, highlighted, disabled } = props;
  const options = question.options ?? [];
  const multi = question.multi_select === true;
  const previewed =
    options.find((option) => option.id === props.hovered) ??
    options[highlighted] ??
    options.find((option) => draft.selected.includes(option.id));
  const hasPreviews = options.some((option) => option.preview);
  const preview = previewed?.preview ?? (hasPreviews ? "" : undefined);

  const rows = options.map((option, at) => {
    const chosen = draft.selected.includes(option.id);
    return (
      <div
        key={option.id}
        role="presentation"
        data-highlighted={at === highlighted || undefined}
        className={cn(
          "flex cursor-pointer items-start gap-2 rounded-md px-2 py-1.5 hover:bg-muted",
          at === highlighted && "bg-muted",
        )}
        onMouseEnter={() => props.onHover(option.id)}
        onMouseLeave={() => props.onHover(null)}
        onClick={() => !disabled && props.onPick(at)}
      >
        {multi ? (
          <Checkbox
            className="mt-0.5"
            tabIndex={-1}
            checked={chosen}
            disabled={disabled}
            aria-label={option.label}
            onClick={(event) => event.stopPropagation()}
            onCheckedChange={() => props.onPick(at)}
          />
        ) : (
          <RadioGroupItem className="mt-0.5" tabIndex={-1} value={option.id} disabled={disabled} aria-label={option.label} />
        )}
        <div className="min-w-0 flex-1">
          <div className="text-sm font-medium wrap-anywhere">{option.label}</div>
          {option.description && <div className="text-xs text-muted-foreground wrap-anywhere">{option.description}</div>}
        </div>
        {at < 9 && <Kbd>{at + 1}</Kbd>}
      </div>
    );
  });

  const textRow = question.allow_text && (
    <div
      className={cn("flex items-center gap-2 rounded-md px-2 py-1", highlighted === options.length && "bg-muted")}
      onMouseEnter={() => props.onHover(null)}
    >
      {options.length > 0 &&
        (multi ? (
          <Checkbox tabIndex={-1} checked={draft.text.trim() !== ""} disabled aria-label="Other" />
        ) : (
          <RadioGroupItem tabIndex={-1} value={OWN_WORDS} disabled={disabled} aria-label="Other" />
        ))}
      <Input
        ref={props.field}
        className="h-7"
        value={draft.text}
        disabled={disabled}
        placeholder={options.length > 0 ? "Other: type your own answer" : "Type your answer"}
        onChange={(event) => props.onWrite(event.target.value)}
      />
      {options.length > 0 && options.length < 9 && <Kbd>{options.length + 1}</Kbd>}
    </div>
  );

  const list = (
    <div className="flex min-w-0 flex-col gap-0.5">
      {multi ? (
        <>
          {rows}
          {textRow}
        </>
      ) : (
        <RadioGroup
          className="gap-0.5"
          value={draft.selected[0] ?? (draft.text.trim() ? OWN_WORDS : null)}
          onValueChange={(value) => {
            const at = options.findIndex((option) => option.id === value);
            props.onPick(at >= 0 ? at : options.length);
          }}
        >
          {rows}
          {textRow}
        </RadioGroup>
      )}
    </div>
  );

  return (
    <div className="flex flex-col gap-1.5">
      {props.showText && <div className="text-sm wrap-anywhere">{question.question}</div>}
      {multi && <div className="text-xs text-muted-foreground">Choose any that apply.</div>}
      {preview === undefined ? (
        list
      ) : (
        <div className="grid gap-2 @lg:grid-cols-2">
          {list}
          <pre
            aria-label="Preview"
            className="max-h-64 min-h-16 overflow-auto rounded-md border bg-muted/50 p-2 font-mono text-xs whitespace-pre-wrap"
          >
            {preview || <span className="text-muted-foreground">Hover an option to see its preview.</span>}
          </pre>
        </div>
      )}
    </div>
  );
}

function Review(props: { questions: Question[]; given: Draft[]; onOpen: (step: number) => void }) {
  return (
    <div className="flex flex-col gap-1">
      {props.questions.map((question, at) => {
        const draft = props.given[at] ?? emptyDraft;
        const answered = isAnswered(question, draft);
        return (
          <button
            key={at}
            type="button"
            className="flex items-baseline gap-2 rounded-md border-0 bg-transparent px-2 py-1 text-left text-sm hover:bg-muted"
            onClick={() => props.onOpen(at)}
          >
            <span className="shrink-0 font-medium">{questionName(question)}</span>
            <span className={cn("min-w-0 wrap-anywhere", answered ? "text-muted-foreground" : "text-(--red)")}>
              {answered ? answerText(question, { selected: draft.selected, text: draft.text }) : "Not answered"}
            </span>
          </button>
        );
      })}
    </div>
  );
}
