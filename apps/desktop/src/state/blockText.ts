// The text of a block of the timeline, as the Vim mode copies and quotes it: what was written, in
// Markdown as it came, or what a step ran and said.

import type { InteractionRequest, Item } from "../api/protocol.gen";
import type { SpawnGroup } from "./subthreads";
import type { Entry } from "./timeline";
import type { TimelineRow } from "./traceGroups";

const lines = (...parts: (string | null | undefined)[]): string =>
  parts.filter((part): part is string => !!part && part.trim() !== "").join("\n");

function input(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  return typeof value === "string" ? value : JSON.stringify(value, null, 2);
}

/** The whole output of an item, whose own may be an excerpt. */
export type OutputOf = (item: Item & { output?: string | null }) => string | null | undefined;

const ownOutput: OutputOf = (item) => item.output;

function itemText(item: Item, outputOf: OutputOf = ownOutput): string | null {
  switch (item.type) {
    case "agentMessage":
    case "reasoning":
    case "plan":
      return item.text;
    case "todos":
      return item.todos.map((todo) => `- [${todo.status === "completed" ? "x" : " "}] ${todo.text}`).join("\n");
    case "command":
      return lines(item.command, outputOf(item));
    case "fileChange":
      return lines(item.path, item.diff);
    case "fileRead":
      return item.path;
    case "search":
      return item.query;
    case "tool":
      return lines(item.name, input(item.input), outputOf(item));
    case "extension":
      return null;
  }
}

function requestText(request: InteractionRequest): string {
  switch (request.type) {
    case "approval":
      return lines(request.title, request.detail);
    case "question":
      return request.question;
    case "questions":
      return request.questions.map((question) => question.question).join("\n");
    case "secret":
      return request.prompt;
  }
}

/** A step within a group is told by one line: a group is copied for what was done, not for every output. */
function stepLine(item: Item): string | null {
  return item.type === "command" ? item.command : item.type === "tool" ? item.name : itemText(item);
}

/** Null where only what is drawn tells: a plugin's own item, a mark between conversations. */
export function blockText(entry: Entry | TimelineRow | SpawnGroup, outputOf?: OutputOf): string | null {
  switch (entry.kind) {
    case "user":
    case "notice":
      return entry.text;
    case "item":
      return itemText(entry.item, outputOf);
    case "interaction":
      return requestText(entry.request);
    case "steps":
    case "subthreads":
      return lines(...entry.entries.map((step) => stepLine(step.item)));
    case "conversation":
    case "rewind":
      return null;
  }
}
