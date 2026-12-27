// Draws the UI nodes plugins describe their views with. The set is closed: a node
// of an unknown type, or with fields of the wrong shape, is not drawn at all, so
// nothing a plugin sends can put markup or code of its own on screen.

import { ArrowLeftIcon, ChevronDownIcon, ChevronRightIcon, SearchIcon, SettingsIcon, XIcon } from "lucide-react";
import { type ReactNode, createContext, useContext, useLayoutEffect, useRef, useState } from "react";

import { useMediaQuery } from "../../hooks/use-media-query";
import { nodeIcon } from "../../modules/plugin-ui/icons";
import { NARROW } from "../../state/layout";
import { byDay, dayHeading, dayLabel, diffLines, formActions, openSplit, timeOf, timeOfDay } from "../../state/pluginNodes";
import { agentMark } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { useNow } from "../../util/useNow";
import { ui } from "../registry";
import { AgentMarkView } from "./AgentMark";
import { Card, cardClass } from "./Card";
import { Choice } from "./Choice";
import { Markdown } from "./Markdown";
import { SectionHeading } from "./SectionHeading";
import { ThreadRef } from "./ThreadRef";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";

export type NodeAction = (action: string, value?: string) => void;

type Fields = Record<string, unknown>;

const TONES = new Set(["muted", "success", "warning", "danger"]);
const MAX_DEPTH = 12;

const str = (value: unknown): string | undefined => (typeof value === "string" ? value : undefined);
const tone = (value: unknown): string => (typeof value === "string" && TONES.has(value) ? ` tone-${value}` : "");

function openLink(thread: string, path: string | undefined, line: number | null) {
  const openChanges = ui.getSnapshot().changesOpener;
  if (path && openChanges) openChanges(thread, path, line);
  else store().select(thread);
}

function InputNode({ node, act, busy }: { node: Fields; act: NodeAction; busy: boolean }) {
  // A field that starts with a value (a setting) keeps what was submitted.
  const initial = str(node.value);
  const [text, setText] = useState(initial ?? "");
  const action = str(node.action);
  if (!action) return null;
  if (node.search === true) {
    const label = str(node.placeholder) ?? "Search";
    const clear = () => {
      setText("");
      act(action, "");
    };
    return (
      <form
        role="search"
        className="w-full"
        onSubmit={(event) => {
          event.preventDefault();
          act(action, text);
        }}
      >
        <InputGroup className="narrow:h-11">
          <InputGroupAddon>
            <SearchIcon />
          </InputGroupAddon>
          <InputGroupInput
            aria-label={label}
            placeholder={label}
            value={text}
            onChange={(event) => setText(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape" && text) {
                event.preventDefault();
                clear();
              }
            }}
          />
          {text && (
            <InputGroupAddon align="inline-end">
              <InputGroupButton size="icon-xs" aria-label="Clear the search" disabled={busy} onClick={clear}>
                <XIcon />
              </InputGroupButton>
            </InputGroupAddon>
          )}
        </InputGroup>
      </form>
    );
  }
  return (
    <form
      className="pn-input"
      onSubmit={(event) => {
        event.preventDefault();
        act(action, text);
        if (initial === undefined) setText("");
      }}
    >
      <Input value={text} placeholder={str(node.placeholder)} onChange={(event) => setText(event.target.value)} />
      <Button type="submit" disabled={busy}>
        {str(node.submit) ?? "Submit"}
      </Button>
    </form>
  );
}

type Option = { value: string; label: string };

function options(value: unknown): Option[] {
  return (Array.isArray(value) ? value : []).flatMap((option: Fields | null) => {
    const value = str(option?.value);
    return value === undefined ? [] : [{ value, label: str(option?.label) ?? value }];
  });
}

/** The values of the fields of the form being drawn, by name. */
type FormValues = { values: Record<string, string>; set: (name: string, value: string) => void };
const FormContext = createContext<FormValues | null>(null);

/** The `field` nodes anywhere under a node, as `name → value`: what a form starts with. */
export function fieldValues(node: unknown, into: Record<string, string> = {}, depth = 0): Record<string, string> {
  if (typeof node !== "object" || node === null || Array.isArray(node) || depth > MAX_DEPTH) return into;
  const fields = node as Fields;
  if (fields.type === "field") {
    const name = str(fields.name);
    if (name !== undefined) into[name] = str(fields.value) ?? "";
  } else if (fields.type !== "form" && Array.isArray(fields.children)) {
    for (const child of fields.children) fieldValues(child, into, depth + 1);
  }
  return into;
}

function FormNode({ node, drawing, depth, others }: { node: Fields; drawing: Drawing; depth: number; others?: unknown[] }) {
  const [values, setValues] = useState(() => fieldValues({ children: node.children }));
  const action = str(node.action);
  if (!action) return null;
  const set = (name: string, value: string) => setValues((values) => ({ ...values, [name]: value }));
  const children = Array.isArray(node.children) ? node.children : [];
  return (
    <FormContext.Provider value={{ values, set }}>
      <form
        className="pn-stack"
        onSubmit={(event) => {
          event.preventDefault();
          drawing.act(action, JSON.stringify(values));
        }}
      >
        {drawAll(children, drawing, depth)}
        {/* As in a dialog: the other actions, then the main one, at the bottom right. */}
        <div className="flex flex-wrap justify-end gap-2" data-slot="pn-form-actions">
          {others?.map((child, index) => draw(child, drawing, depth + 1, index))}
          <Button type="submit" disabled={drawing.busy}>
            {str(node.submit) ?? "Submit"}
          </Button>
        </div>
      </form>
    </FormContext.Provider>
  );
}

function FieldNode({ node }: { node: Fields }) {
  const form = useContext(FormContext);
  const name = str(node.name);
  if (!form || name === undefined) return null;
  const label = str(node.label);
  const value = form.values[name] ?? "";
  const choices = options(node.options);
  let control: ReactNode;
  if (choices.length > 0) {
    control = (
      <Choice
        className="w-full max-w-full"
        aria-label={label}
        value={value || null}
        options={choices}
        onChange={(next) => form.set(name, next ?? "")}
      />
    );
  } else if (node.multiline === true) {
    control = (
      <Textarea
        aria-label={label}
        value={value}
        placeholder={str(node.placeholder)}
        rows={Math.min(12, Math.max(3, value.split("\n").length + 1))}
        onChange={(event) => form.set(name, event.target.value)}
      />
    );
  } else {
    control = (
      <Input aria-label={label} value={value} placeholder={str(node.placeholder)} onChange={(event) => form.set(name, event.target.value)} />
    );
  }
  return (
    <label className="flex min-w-48 flex-1 flex-col gap-1 text-sm">
      {label && <span className="text-muted-foreground">{label}</span>}
      {control}
    </label>
  );
}

type Drawing = {
  act: NodeAction;
  busy: boolean;
  plugin?: string;
  /** Inside the small print of an item or an event: badges and buttons are drawn smaller. */
  small?: boolean;
  /** Among the actions of a screen's header. */
  header?: boolean;
  /** The value of the item a `list` marks as shown. */
  selected?: string;
  /** Too narrow for a `split` to show its list and detail side by side. */
  narrow?: boolean;
};

/** The icon a node names, drawn at the size of the text around it. */
function NodeIcon({ name, className }: { name: unknown; className?: string }) {
  const Icon = nodeIcon(name);
  return Icon ? <Icon aria-hidden className={cn("size-[1.1em] flex-none", className)} /> : null;
}

const TONE_TEXT: Record<string, string> = {
  muted: "text-muted-foreground",
  success: "text-success",
  warning: "text-primary",
  danger: "text-destructive",
};

const toneText = (value: unknown): string | undefined => (typeof value === "string" ? TONE_TEXT[value] : undefined);

function nodes(value: unknown, drawing: Drawing, depth: number): ReactNode[] {
  return Array.isArray(value) ? drawAll(value, drawing, depth) : [];
}

function drawAll(children: unknown[], drawing: Drawing, depth: number): ReactNode[] {
  const drawn: ReactNode[] = [];
  for (let index = 0; index < children.length; index++) {
    const child = children[index] as Fields | null;
    const others = child?.type === "form" ? formActions(children[index + 1]) : null;
    if (child && others) {
      drawn.push(<FormNode key={`${index}:${str(child.id) ?? ""}`} node={child} drawing={drawing} depth={depth + 1} others={others} />);
      index++;
    } else {
      drawn.push(draw(child, drawing, depth + 1, index));
    }
  }
  return drawn;
}

function GroupNode({ node, drawing, depth }: { node: Fields; drawing: Drawing; depth: number }) {
  const [open, setOpen] = useState(node.collapsed !== true);
  const title = str(node.title) ?? "";
  const count = str(node.count);
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="flex flex-col gap-1.5" data-slot="pn-group">
      <CollapsibleTrigger className="flex min-h-9 min-w-0 cursor-pointer items-center gap-2 self-start rounded-md pr-2 text-left narrow:min-h-11">
        <Chevron aria-hidden className="size-4 flex-none text-muted-foreground" />
        <NodeIcon name={node.icon} className="text-muted-foreground" />
        <span className="truncate text-sm font-semibold">{title}</span>
        {count && <span className="flex-none text-meta text-muted-foreground tabular-nums">{count}</span>}
      </CollapsibleTrigger>
      <CollapsibleContent className="flex flex-col gap-2">{nodes(node.children, drawing, depth)}</CollapsibleContent>
    </Collapsible>
  );
}

function ItemNode({ node, drawing, depth }: { node: Fields; drawing: Drawing; depth: number }) {
  const now = useNow(60_000);
  const plugins = useApp((state) => state.plugins);
  const action = str(node.action);
  const value = str(node.value);
  const open = action ? () => drawing.act(action, value) : undefined;
  const selected = value !== undefined && value === drawing.selected;
  const title = str(node.title) ?? "";
  const description = str(node.description);
  const at = timeOf(node.at);
  const trailing = str(node.trailing) ?? (at === null ? undefined : dayLabel(at, now));
  const agent = str(node.agent);
  const meta = nodes(node.meta, { ...drawing, small: true }, depth);
  return (
    <li
      data-slot="pn-item"
      data-selected={selected || undefined}
      className={cn(
        "flex min-h-touch items-center gap-item pr-3 pl-3",
        open && "cursor-pointer transition-colors duration-(--motion-fast) hover:bg-muted/50",
        selected && "bg-muted hover:bg-muted",
        node.dimmed === true && "opacity-60",
      )}
      onClick={drawing.busy ? undefined : open}
    >
      {agent ? (
        <AgentMarkView mark={agentMark(plugins, agent)} className="text-muted-foreground" />
      ) : (
        <NodeIcon name={node.icon} className="text-muted-foreground" />
      )}
      {open ? (
        <button
          type="button"
          data-slot="pn-item-button"
          className="flex min-w-0 flex-1 cursor-pointer flex-col gap-1 py-2.5 text-left focus-visible:outline-none"
          aria-current={selected || undefined}
        >
          <ItemText title={title} description={description} meta={meta} />
        </button>
      ) : (
        <div className="flex min-w-0 flex-1 flex-col gap-1 py-2.5">
          <ItemText title={title} description={description} meta={meta} />
        </div>
      )}
      {trailing && (
        <span className="flex-none text-meta text-muted-foreground tabular-nums" title={at === null ? undefined : new Date(at).toLocaleString()}>
          {trailing}
        </span>
      )}
      {open && <ChevronRightIcon aria-hidden className="size-4 flex-none text-faint" />}
    </li>
  );
}

function ItemText({ title, description, meta }: { title: string; description?: string; meta: ReactNode[] }) {
  return (
    <>
      <span className="text-sm font-medium [overflow-wrap:anywhere]">{title}</span>
      {description && <span className="text-meta text-muted-foreground [overflow-wrap:anywhere]">{description}</span>}
      {meta.length > 0 && <span className="flex flex-wrap items-center gap-1.5">{meta}</span>}
    </>
  );
}

/**
 * The reading width of a `column`, which a `split`'s list keeps too while nothing is open:
 * pages with and without a detail line up.
 */
const COLUMN = "pn-stack w-full max-w-3xl";

/** Below this width a `split` shows its list or its detail, not both. */
const SPLIT_MIN = 640;

function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState<number | null>(null);
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => entry && setWidth(entry.contentRect.width));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return { ref, width };
}

function DetailHeader({ node, drawing, narrow }: { node: Fields; drawing: Drawing; narrow: boolean }) {
  const close = str(node.close);
  const label = str(node.label);
  return (
    <header className="flex min-h-9 items-center gap-2">
      {narrow && close && (
        <Button variant="ghost" size="icon-sm" className="-ml-1.5" aria-label="Back" onClick={() => drawing.act(close)}>
          <ArrowLeftIcon />
        </Button>
      )}
      <span className="min-w-0 flex-1 truncate text-meta text-muted-foreground">{label}</span>
      {!narrow && close && (
        <Button variant="ghost" size="icon-sm" aria-label="Close" title="Close" onClick={() => drawing.act(close)}>
          <XIcon />
        </Button>
      )}
    </header>
  );
}

function SplitNode({ node, drawing, depth, narrow }: { node: Fields; drawing: Drawing; depth: number; narrow: boolean }) {
  const detail = node.detail;
  const master = draw(node.master, drawing, depth + 1);
  if (typeof detail !== "object" || detail === null)
    return (
      <div className={COLUMN} data-slot="pn-split">
        {master}
      </div>
    );
  if (narrow) return <SplitDetail node={node} drawing={drawing} depth={depth} narrow />;
  return (
    <div className="flex min-w-0 items-start gap-5" data-slot="pn-split" data-detail>
      <div className="min-w-0 flex-1">{master}</div>
      <aside
        aria-label={str(node.label)}
        className={cn("sticky top-0 flex max-h-[calc(100dvh-5rem)] w-[min(440px,45%)] flex-none flex-col gap-3 overflow-y-auto px-4 pt-2 pb-4", cardClass)}
      >
        <SplitDetail node={node} drawing={drawing} depth={depth} narrow={false} />
      </aside>
    </div>
  );
}

function SplitDetail({ node, drawing, depth, narrow }: { node: Fields; drawing: Drawing; depth: number; narrow: boolean }) {
  return (
    <div className="flex min-w-0 flex-col gap-3" data-slot="pn-detail">
      <DetailHeader node={node} drawing={drawing} narrow={narrow} />
      {draw(node.detail, drawing, depth + 1)}
    </div>
  );
}

function DetailsTrigger({ summary, open, className }: { summary: string; open: boolean; className?: string }) {
  return (
    <CollapsibleTrigger
      className={cn("inline-flex cursor-pointer items-center gap-0.5 text-meta text-muted-foreground hover:text-foreground", className)}
    >
      {summary}
      <ChevronRightIcon aria-hidden className={cn("size-3.5", open && "rotate-90")} />
    </CollapsibleTrigger>
  );
}

function DetailsNode({ summary, children }: { summary: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="flex min-w-0 flex-col gap-1.5">
      <DetailsTrigger summary={summary} open={open} className="self-start" />
      <CollapsibleContent className="flex flex-col gap-1.5 text-meta">{children}</CollapsibleContent>
    </Collapsible>
  );
}

function TimelineNode({ node, drawing, depth }: { node: Fields; drawing: Drawing; depth: number }) {
  const now = useNow(60_000);
  const children = Array.isArray(node.children) ? node.children : [];
  const days = byDay(
    children.map((child, index) => ({ child, index })),
    ({ child }) => (typeof child === "object" && child !== null ? timeOf((child as Fields).at) : null),
  );
  return (
    <div className="flex min-w-0 flex-col gap-3" data-slot="pn-timeline">
      {days.map(({ day, items }) => (
        <section key={`${day ?? "none"}:${items[0]?.index ?? 0}`} className="flex flex-col">
          {day !== null && <DayHeading text={dayHeading(day, now)} />}
          <ol className="flex flex-col">
            {items.map(({ child, index }, position) => (
              <li key={index} className="relative flex gap-3 pb-3">
                {position < items.length - 1 && (
                  <span aria-hidden className="absolute top-7 bottom-0 left-3 w-px -translate-x-1/2 bg-border" />
                )}
                {draw(child, drawing, depth + 1)}
              </li>
            ))}
          </ol>
        </section>
      ))}
    </div>
  );
}

function DayHeading({ text }: { text: string }) {
  return (
    <div className="flex items-center gap-2 pb-2 text-meta text-muted-foreground">
      <span className="flex-none">{text}</span>
      <span aria-hidden className="h-px flex-1 bg-border" />
    </div>
  );
}

function EventNode({ node, drawing, depth }: { node: Fields; drawing: Drawing; depth: number }) {
  const [open, setOpen] = useState(false);
  const at = timeOf(node.at);
  const details = nodes(node.details, drawing, depth);
  const actions = nodes(node.actions, { ...drawing, small: true }, depth);
  const color = toneText(node.tone);
  return (
    <>
      <span className={cn("relative z-[1] flex size-6 flex-none items-center justify-center rounded-full border bg-card", color)}>
        <NodeIcon name={node.icon} className="size-3.5" />
      </span>
      <div className={cn("flex min-w-0 flex-1 flex-col gap-1", node.dimmed === true && "opacity-55")}>
        <div className="flex min-h-6 min-w-0 flex-wrap items-center gap-1.5">
          <span className={cn("text-meta font-medium", color)}>{str(node.label)}</span>
          {nodes(node.meta, { ...drawing, small: true }, depth)}
          <span className="flex-1" />
          {at !== null && (
            <time className="text-meta text-muted-foreground tabular-nums" dateTime={new Date(at).toISOString()} title={new Date(at).toLocaleString()}>
              {timeOfDay(at)}
            </time>
          )}
        </div>
        <div className="flex min-w-0 flex-col gap-1.5 text-sm">{nodes(node.children, drawing, depth)}</div>
        {(details.length > 0 || actions.length > 0) && (
          <Collapsible open={open} onOpenChange={setOpen} className="flex min-w-0 flex-col gap-1.5">
            <div className="flex min-h-6 min-w-0 items-center gap-2">
              {details.length > 0 && <DetailsTrigger summary="Details" open={open} />}
              <span className="flex-1" />
              {actions.length > 0 && <div className="flex flex-none items-center gap-1 text-meta">{actions}</div>}
            </div>
            {details.length > 0 && <CollapsibleContent className="flex flex-col gap-1.5 text-meta">{details}</CollapsibleContent>}
          </Collapsible>
        )}
      </div>
    </>
  );
}

function DiffNode({ node }: { node: Fields }) {
  const lines = diffLines(str(node.before) ?? "", str(node.after) ?? "");
  return (
    <div className="flex min-w-0 flex-col overflow-hidden rounded-md border text-sm" data-slot="pn-diff">
      {lines.map((line, index) => (
        <div
          key={index}
          className={cn(
            "flex gap-2 px-2.5 py-1 whitespace-pre-wrap [overflow-wrap:anywhere]",
            line.kind === "removed" && "bg-danger-muted text-destructive",
            line.kind === "added" && "bg-success-muted text-success",
            line.kind === "same" && "text-muted-foreground",
          )}
        >
          <span aria-hidden className="w-2 flex-none select-none">
            {line.kind === "removed" ? "−" : line.kind === "added" ? "+" : ""}
          </span>
          <span className="sr-only">{line.kind === "removed" ? "Removed: " : line.kind === "added" ? "Added: " : ""}</span>
          <span className="min-w-0 flex-1">{line.text || " "}</span>
        </div>
      ))}
    </div>
  );
}

function TimeNode({ node }: { node: Fields }) {
  const now = useNow(60_000);
  const at = timeOf(node.at);
  if (at === null) return null;
  const label = str(node.label);
  const day = dayLabel(at, now);
  // "Last updated today", but "Last updated Dec 11".
  const shown = label ? `${label} ${/^(Today|Yesterday)$/.test(day) ? day.toLowerCase() : day}` : day;
  return (
    <time className="text-meta text-muted-foreground" dateTime={new Date(at).toISOString()} title={new Date(at).toLocaleString()}>
      {shown}
    </time>
  );
}

function draw(value: unknown, drawing: Drawing, depth: number, key?: number): ReactNode {
  if (typeof value !== "object" || value === null || Array.isArray(value) || depth > MAX_DEPTH) return null;
  const { act, busy } = drawing;
  const node = value as Fields;
  const children = () => nodes(node.children, drawing, depth);

  switch (node.type) {
    case "stack":
      return (
        <div key={key} className="pn-stack">
          {children()}
        </div>
      );
    case "row":
      return (
        <div key={key} className="pn-row">
          {children()}
        </div>
      );
    case "heading": {
      const description = str(node.description);
      if (description === undefined)
        return (
          <h3 key={key} className="pn-heading">
            {str(node.text)}
          </h3>
        );
      return (
        <hgroup key={key} className="flex min-w-0 flex-col gap-0.5">
          <h3 className="text-lg font-semibold">{str(node.text)}</h3>
          <p className="text-sm text-muted-foreground">{description}</p>
        </hgroup>
      );
    }
    case "column":
      return (
        <div key={key} className={COLUMN}>
          {children()}
        </div>
      );
    case "text":
      return (
        <p key={key} className={cn(`pn-text${tone(node.tone)}`, node.icon !== undefined && "flex items-center gap-1.5")}>
          <NodeIcon name={node.icon} />
          {str(node.text)}
        </p>
      );
    case "markdown":
      return <Markdown key={key} text={str(node.text) ?? ""} />;
    case "code":
      return (
        <pre key={key} className="output pn-code">
          {str(node.text)}
        </pre>
      );
    case "badge":
      if (drawing.small)
        return (
          <span
            key={key}
            className={cn(
              "inline-flex max-w-48 flex-none items-center gap-1 truncate rounded-sm bg-muted px-1.5 text-meta leading-5 text-muted-foreground",
              toneText(node.tone) !== TONE_TEXT.muted && toneText(node.tone),
            )}
          >
            <NodeIcon name={node.icon} />
            {str(node.text)}
          </span>
        );
      return (
        <span key={key} className={cn(`tag${tone(node.tone)}`, node.icon !== undefined && "inline-flex items-center gap-1")}>
          <NodeIcon name={node.icon} />
          {str(node.text)}
        </span>
      );
    case "divider": {
      const label = str(node.label);
      if (!label) return <hr key={key} className="pn-divider" />;
      return <DayHeading key={key} text={label} />;
    }
    case "group":
      return <GroupNode key={`${key ?? 0}:${str(node.title) ?? ""}`} node={node} drawing={drawing} depth={depth} />;
    case "list": {
      const items = { ...drawing, selected: str(node.selected) };
      return (
        <ul key={key} className={cn("flex min-w-0 flex-col divide-y overflow-hidden", cardClass)} data-slot="pn-list">
          {nodes(node.children, items, depth)}
        </ul>
      );
    }
    case "item":
      return <ItemNode key={key} node={node} drawing={drawing} depth={depth} />;
    case "split":
      return <SplitNode key={key} node={node} drawing={drawing} depth={depth} narrow={drawing.narrow ?? false} />;
    case "details":
      return (
        <DetailsNode key={key} summary={str(node.summary) ?? "Details"}>
          {children()}
        </DetailsNode>
      );
    case "timeline":
      return <TimelineNode key={key} node={node} drawing={drawing} depth={depth} />;
    case "event":
      return <EventNode key={key} node={node} drawing={drawing} depth={depth} />;
    case "diff":
      return <DiffNode key={key} node={node} />;
    case "card":
      return (
        <Card key={key} className="flex min-w-0 flex-col gap-2 px-3 py-2.5">
          {children()}
        </Card>
      );
    case "section":
      return (
        <section key={key} className="flex min-w-0 flex-col gap-2">
          <SectionHeading as="h4">{str(node.title)}</SectionHeading>
          {children()}
        </section>
      );
    case "spacer":
      return <span key={key} aria-hidden className="flex-1" />;
    case "status":
      return (
        <span key={key} className={cn("inline-flex items-center gap-1.5 text-meta", toneText(node.tone) ?? "text-muted-foreground")}>
          <span aria-hidden className="size-2 rounded-full bg-current" />
          <span className={node.tone === undefined ? undefined : "text-foreground"}>{str(node.text)}</span>
        </span>
      );
    case "time":
      return <TimeNode key={key} node={node} />;
    case "keyValues":
      return (
        <dl key={key} className="pn-kv">
          {(Array.isArray(node.items) ? node.items : []).map((item: Fields | null, index) => (
            <div key={index}>
              <dt>{str(item?.key)}</dt>
              <dd>{str(item?.value)}</dd>
            </div>
          ))}
        </dl>
      );
    case "table": {
      const columns = Array.isArray(node.columns) ? node.columns : [];
      const rows = Array.isArray(node.rows) ? node.rows : [];
      // Rows that open something: a click sends the action with the row's value.
      const action = str(node.action);
      const values = Array.isArray(node.values) ? node.values : [];
      const selected = str(node.selected);
      return (
        <table key={key} className={cn("pn-table", action && "w-full")}>
          <thead>
            <tr>
              {columns.map((column, index) => (
                <th key={index}>{str(column)}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, index) => {
              const value = action ? str(values[index]) : undefined;
              const open = value === undefined ? undefined : () => act(action as string, value);
              return (
                <tr
                  key={index}
                  className={cn(open && "cursor-pointer hover:bg-muted", value !== undefined && value === selected && "bg-muted")}
                  tabIndex={open ? 0 : undefined}
                  aria-selected={open ? value === selected : undefined}
                  onClick={open}
                  onKeyDown={
                    open &&
                    ((event) => {
                      if (event.key === "Enter" || event.key === " ") {
                        event.preventDefault();
                        open();
                      }
                    })
                  }
                >
                  {(Array.isArray(row) ? row : []).map((cell, cellIndex) => {
                    const text = str(cell);
                    // A single word (a date, an id) reads wrong broken at its hyphens.
                    return (
                      <td key={cellIndex} className={cn(text && !/\s/.test(text) && "whitespace-nowrap")}>
                        {text}
                      </td>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
      );
    }
    case "tabs": {
      const action = str(node.action);
      const choices = options(node.options);
      const first = choices[0];
      if (!action || !first) return null;
      return (
        <Tabs key={key} value={str(node.value) ?? first.value} onValueChange={(value) => act(action, String(value))}>
          <TabsList>
            {choices.map((choice) => (
              <TabsTrigger key={choice.value} value={choice.value} disabled={busy}>
                {choice.label}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
      );
    }
    case "form":
      // A new id is a new form, starting again from its fields' values.
      return <FormNode key={`${key ?? 0}:${str(node.id) ?? ""}`} node={node} drawing={drawing} depth={depth} />;
    case "field":
      return <FieldNode key={key} node={node} />;
    case "button": {
      const action = str(node.action);
      if (!action) return null;
      const variant =
        node.style === "primary" ? "default" : node.style === "danger" ? "destructive" : node.style === "ghost" ? "ghost" : "outline";
      const label = str(node.label) ?? action;
      if (node.compact === true && drawing.narrow && nodeIcon(node.icon))
        return (
          <Button
            key={key}
            variant={variant}
            size={drawing.header ? "icon-sm" : "icon"}
            aria-label={label}
            title={label}
            disabled={busy}
            onClick={() => act(action, str(node.value))}
          >
            <NodeIcon name={node.icon} />
          </Button>
        );
      return (
        <Button
          key={key}
          variant={variant}
          size={drawing.small ? "xs" : drawing.header ? "sm" : "default"}
          disabled={busy}
          onClick={() => act(action, str(node.value))}
        >
          <NodeIcon name={node.icon} />
          {str(node.label) ?? action}
        </Button>
      );
    }
    case "input":
      return <InputNode key={key} node={node} act={act} busy={busy} />;
    case "select": {
      const action = str(node.action);
      const choices = options(node.options);
      if (!action || choices.length === 0) return null;
      const label = str(node.label);
      return (
        <label key={key} className="flex flex-col gap-1 text-sm">
          {label && <span className="text-muted-foreground">{label}</span>}
          <Choice
            size="sm"
            className="w-full max-w-full"
            aria-label={label}
            value={str(node.value) ?? null}
            options={choices}
            disabled={busy}
            onChange={(value) => act(action, value ?? "")}
          />
        </label>
      );
    }
    case "link": {
      // A place in the app, opened by the app: a thread, or a file (and line) of its
      // changes. A plugin names the place; it cannot point anywhere else.
      const thread = str(node.thread);
      if (!thread) return null;
      const path = str(node.path);
      const line = typeof node.line === "number" && Number.isInteger(node.line) && node.line > 0 ? node.line : null;
      const label = str(node.label) ?? (path ? (line ? `${path}:${line}` : path) : "Open");
      const plain = (
        <Button
          key={key}
          variant="link"
          className="h-auto self-start p-0 font-normal whitespace-normal underline-offset-2"
          onClick={() => openLink(thread, path, line)}
        >
          {label}
        </Button>
      );
      if (node.chip !== true || path) return plain;
      return (
        <span key={key} className="flex min-w-0">
          <ThreadRef id={thread} variant="chip" unknown={plain} />
        </span>
      );
    }
    case "settings": {
      // The settings of the plugin that drew the view, and no other's.
      const { plugin } = drawing;
      const open = ui.getSnapshot().pluginSettingsOpener;
      if (!plugin || !open) return null;
      return (
        <Button key={key} variant="outline" size="sm" className="self-start" onClick={() => open(plugin)}>
          <SettingsIcon /> {str(node.label) ?? "Settings"}
        </Button>
      );
    }
    case "switch": {
      const action = str(node.action);
      if (!action) return null;
      const label = str(node.label);
      const description = str(node.description);
      if (description !== undefined)
        return (
          <label key={key} className="flex min-h-touch items-center gap-3 text-sm">
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              {label && <span className="font-medium">{label}</span>}
              <span className="text-meta text-muted-foreground">{description}</span>
            </span>
            <Switch
              aria-label={label}
              checked={node.checked === true}
              disabled={busy}
              onCheckedChange={(checked) => act(action, checked ? "true" : "false")}
            />
          </label>
        );
      return (
        <label key={key} className="flex items-center gap-2 text-sm">
          <Switch
            aria-label={label}
            checked={node.checked === true}
            disabled={busy}
            onCheckedChange={(checked) => act(action, checked ? "true" : "false")}
          />
          {label && <span className="min-w-0 flex-1">{label}</span>}
        </label>
      );
    }
    default:
      return null;
  }
}

const noAction: NodeAction = () => {};

/** What a plugin put beside a screen's heading, drawn for the screen's header. */
export function HeaderActions(props: { nodes: unknown[]; onAction: NodeAction; busy: boolean; plugin: string }) {
  const phone = useMediaQuery(NARROW);
  const drawing: Drawing = { act: props.onAction, busy: props.busy, plugin: props.plugin, header: true, narrow: phone };
  return drawAll(props.nodes, drawing, 0);
}

const isWide = (tree: unknown): boolean =>
  typeof tree === "object" && tree !== null && (tree as Fields).wide === true;

/**
 * A tree of UI nodes. `onAction` receives what buttons and inputs send; `plugin` is the plugin
 * that drew the tree: a `settings` node opens its settings.
 *
 * On a phone, or in a panel too thin for a list beside a detail, a `split` with a detail open
 * takes the whole view, as a screen of its own with a way back.
 */
export function NodeView(props: { tree: unknown; onAction?: NodeAction; busy?: boolean; plugin?: string }) {
  const phone = useMediaQuery(NARROW);
  const { ref, width } = useWidth();
  const narrow = phone || (width !== null && width < SPLIT_MIN);
  const drawing: Drawing = { act: props.onAction ?? noAction, busy: props.busy ?? false, plugin: props.plugin, narrow };
  const split = narrow ? openSplit(props.tree, MAX_DEPTH) : null;
  return (
    <div className="pn" ref={ref} data-wide={(isWide(props.tree) && !split) || undefined}>
      {split ? <SplitDetail node={split} drawing={drawing} depth={0} narrow /> : draw(props.tree, drawing, 0)}
    </div>
  );
}
