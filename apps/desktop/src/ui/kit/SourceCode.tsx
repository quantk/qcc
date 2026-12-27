// Draws code with the source decorators' marks the same in every view of code, and hands
// them the user's clicks and keys. A view marks each line it draws with `data-source-doc`
// (the document's id) and `data-source-line` (from 1), and the code's own text, without
// gutter or diff sign, with `data-source-code`.

import { type CSSProperties, type KeyboardEvent, type MouseEvent, memo } from "react";

import { type Mark, pieces, wordAt } from "../../state/sourceText";
import type { SourceDecoration, SourceDecorationKind, SourceStatus } from "../registry";
import type { SourceSessions } from "./sourceSessions";
import { Button } from "@/components/ui/button";
import { TOKEN_CLASS } from "@/lib/highlighter";
import { cn } from "@/lib/utils";

export const SEARCH_HIT_CLASS = "rounded-xs bg-(--yellow)/30";
export const SEARCH_CURRENT_CLASS = "rounded-xs bg-(--yellow)/60 ring-1 ring-(--yellow)";

export const DECORATION_CLASSES: Record<SourceDecorationKind, string> = {
  occurrence: "rounded-xs bg-(--blue)/20",
  "occurrence-current": "rounded-xs bg-(--blue)/40 ring-1 ring-(--blue)",
  link: "cursor-pointer underline decoration-(--blue) underline-offset-2",
  search: SEARCH_HIT_CLASS,
  "search-current": SEARCH_CURRENT_CLASS,
};

export type CodeToken = { content: string; style?: CSSProperties };

function marksOf(decorations: readonly SourceDecoration[]): Mark[] {
  return decorations.map((decoration) => ({
    start: decoration.start,
    end: decoration.end,
    className: DECORATION_CLASSES[decoration.kind],
  }));
}

/** Tokens are cut where the line's decorations start and end. */
export const CodeText = memo(function CodeText({
  text,
  tokens,
  decorations,
}: {
  text: string;
  tokens: readonly CodeToken[] | undefined;
  decorations: readonly SourceDecoration[] | undefined;
}) {
  if (!decorations || decorations.length === 0) {
    if (!tokens) return <>{text}</>;
    return tokens.map((token, index) => (
      <span key={index} style={token.style} className={TOKEN_CLASS}>
        {token.content}
      </span>
    ));
  }
  return pieces(tokens ?? [{ content: text }], marksOf(decorations)).map((piece, index) => (
    <span key={index} style={piece.style} className={cn(piece.style && TOKEN_CLASS, ...piece.marks)}>
      {piece.text}
    </span>
  ));
});

type CaretDocument = Document & {
  caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
  caretRangeFromPoint?: (x: number, y: number) => Range | null;
};

/** Null when the click is past the end of the text or not over it. */
function caretColumn(code: HTMLElement, x: number, y: number): number | null {
  const doc = code.ownerDocument as CaretDocument;
  let node: Node | null = null;
  let offset = 0;
  if (doc.caretPositionFromPoint) {
    const position = doc.caretPositionFromPoint(x, y);
    if (position) ({ offsetNode: node, offset } = position);
  } else if (doc.caretRangeFromPoint) {
    const range = doc.caretRangeFromPoint(x, y);
    if (range) [node, offset] = [range.startContainer, range.startOffset];
  }
  if (!node || !code.contains(node)) return null;
  const whole = doc.createRange();
  whole.selectNodeContents(code);
  if (x > whole.getBoundingClientRect().right) return null;
  const before = doc.createRange();
  before.setStart(code, 0);
  before.setEnd(node, offset);
  return before.toString().length;
}

/**
 * A click outside every line (a header, a comment, a button) is not theirs; one that ends a
 * selection is left alone, so text can be selected and copied.
 */
export function clickSource(event: MouseEvent<HTMLElement>, sessions: SourceSessions): void {
  if (event.button !== 0) return;
  const selection = window.getSelection();
  if (selection && !selection.isCollapsed && selection.toString() !== "") return;
  const target = event.target as Element;
  const row = target.closest<HTMLElement>("[data-source-line]");
  const id = row?.dataset.sourceDoc;
  const document = id === undefined ? undefined : sessions.document(id);
  if (!row || id === undefined || !document) return;
  const line = Number(row.dataset.sourceLine);
  const text = document.lines[line - 1] ?? "";
  const code = target.closest<HTMLElement>("[data-source-code]");
  const column = code && row.contains(code) ? caretColumn(code, event.clientX, event.clientY) : null;
  sessions.click(id, {
    document,
    position: { line, column: column ?? text.length },
    origin: document.origin(line),
    word: column === null ? null : wordAt(text, column, document.wordChars),
    event: event.nativeEvent,
  });
}

/** While Ctrl (Cmd) is held, so a word can show it is a link; released, or off the text, they hear null. */
export function hoverSource(event: MouseEvent<HTMLElement>, sessions: SourceSessions): void {
  const held = event.ctrlKey || event.metaKey;
  if (!held || event.buttons !== 0) {
    if (sessions.hovering) sessions.hover(null, null);
    return;
  }
  const target = event.target as Element;
  const row = target.closest<HTMLElement>("[data-source-line]");
  const id = row?.dataset.sourceDoc;
  const document = id === undefined ? undefined : sessions.document(id);
  const code = target.closest<HTMLElement>("[data-source-code]");
  if (!row || id === undefined || !document || !code || !row.contains(code)) {
    if (sessions.hovering) sessions.hover(null, null);
    return;
  }
  const line = Number(row.dataset.sourceLine);
  const text = document.lines[line - 1] ?? "";
  const column = caretColumn(code, event.clientX, event.clientY);
  sessions.hover(id, {
    document,
    position: { line, column: column ?? text.length },
    word: column === null ? null : wordAt(text, column, document.wordChars),
  });
}

export function leaveSource(sessions: SourceSessions): void {
  if (sessions.hovering) sessions.hover(null, null);
}

/** Only keys pressed on the view itself: a field or a button inside it keeps its own. */
export function keySource(event: KeyboardEvent<HTMLElement>, sessions: SourceSessions): void {
  if (event.target !== event.currentTarget) return;
  if (sessions.key(event.nativeEvent)) {
    event.preventDefault();
    event.stopPropagation();
  }
}

/**
 * Drawn as spans because a diff's file header is a button itself; a press must not reach it
 * (it would fold the file).
 */
export function SourceStatusList({ status, className }: { status: readonly SourceStatus[]; className?: string }) {
  return status.map((said, index) =>
    typeof said === "string" ? (
      <span
        key={index}
        className={cn("flex-none font-[family-name:var(--mono)] text-xs text-muted-foreground tabular-nums", className)}
      >
        {said}
      </span>
    ) : (
      <Button
        key={index}
        render={<span />}
        nativeButton={false}
        variant="ghost"
        size="xs"
        title={said.title}
        className={cn("h-5 flex-none px-1.5 text-xs text-muted-foreground", className)}
        onClick={(event) => {
          event.preventDefault();
          event.stopPropagation();
          said.run();
        }}
      >
        {said.text}
      </Button>
    ),
  );
}
