// Pure: the virtualized timeline view measures, these decide.

import { isImagePath, replyMedia } from "./images";
import type { Entry } from "./timeline";
import type { SpawnGroup } from "./subthreads";
import type { TimelineRow } from "./traceGroups";

const LINE = 24;
const TRACE = 32;
const ATTACHMENTS = 88;
/** The boxes of pictures: under a read, in a reply, the strip of folded steps. */
const READ_PICTURE = 164;
const REPLY_PICTURE = 240;
/** A sound is one line with its player. */
const REPLY_SOUND = 40;
const STRIP = 60;
/** Roughly, at the timeline's widest. */
const LINE_CHARS = 95;

function textHeight(text: string): number {
  let lines = 0;
  for (const paragraph of text.split("\n")) lines += Math.max(1, Math.ceil(paragraph.length / LINE_CHARS));
  return lines * LINE;
}

/** Entries are replaced, never changed, so a guess holds for as long as its entry does. */
const guesses = new WeakMap<TimelineRow | SpawnGroup, number>();

/**
 * Only entries out of view are guessed and each is measured once drawn; a closer guess
 * just moves the scrollbar less. Remembered, as the virtualizer asks again for every entry
 * below the one just measured, while the reader scrolls.
 */
export function estimateEntryHeight(entry: TimelineRow | SpawnGroup): number {
  let guess = guesses.get(entry);
  if (guess === undefined) {
    guess = guessHeight(entry);
    guesses.set(entry, guess);
  }
  return guess;
}

function guessHeight(entry: TimelineRow | SpawnGroup): number {
  switch (entry.kind) {
    case "subthreads":
      return 78;
    case "steps": {
      const pictures = entry.entries.some(({ item }) => item.type === "fileRead" && isImagePath(item.path));
      return (entry.live ? TRACE * (entry.entries.length + 1) : TRACE) + (pictures ? STRIP : 0);
    }
    case "user":
      // qcc's report on finished children is a card: a head, a row per thread, the folded text.
      if (entry.origin?.kind === "children_finished") return 100 + entry.origin.threads.length * 30;
      if (entry.origin?.kind === "tasks_stopped") return 100 + entry.origin.tasks.length * 26;
      return textHeight(entry.text) + 20 + entry.notes.length * 20 + (entry.attachments.length > 0 ? ATTACHMENTS : 0);
    case "notice":
    case "conversation":
      return TRACE;
    case "rewind":
      return 36;
    case "interaction":
      return entry.resolution ? 56 : 140;
    case "item": {
      const { item } = entry;
      switch (item.type) {
        case "agentMessage":
          return replyMedia(item.text).reduce(
            (height, kind) => height + (kind === "audio" ? REPLY_SOUND : REPLY_PICTURE),
            textHeight(item.text) + 16,
          );
        case "plan":
          return TRACE + textHeight(item.text);
        case "fileChange": {
          // A short diff is shown open.
          const lines = item.diff ? item.diff.split("\n").length : 0;
          return lines > 0 && lines <= 34 ? TRACE + lines * 20 : TRACE;
        }
        case "fileRead":
          return TRACE + (isImagePath(item.path) ? READ_PICTURE : 0);
        default:
          return TRACE;
      }
    }
  }
}

/**
 * Nothing is new to a view that had nothing: the first message of a thread is at the top
 * anyway, and a timeline that arrives whole is opened at its end.
 */
export function newTurnKey(previous: readonly Entry[], next: readonly Entry[]): string | null {
  if (previous.length === 0) return null;
  const last = lastUserKey(next);
  if (last === null || last === lastUserKey(previous)) return null;
  return previous.some((entry) => entry.key === last) ? null : last;
}

function lastUserKey(entries: readonly Entry[]): string | null {
  for (let index = entries.length - 1; index >= 0; index--) {
    const entry = entries[index]!;
    if (entry.kind === "user") return entry.key;
  }
  return null;
}

/**
 * Empty space below the content that lets a new turn's message sit at the top of the
 * view while its answer is shorter than the view; once the answer fills the view it is
 * gone and the view follows the end as usual.
 */
export function turnRoom(options: {
  anchorStart: number;
  /** How much of the entry above it stays in view. */
  peek: number;
  /** Without this room. */
  contentEnd: number;
  viewportHeight: number;
}): number {
  const top = Math.max(0, options.anchorStart - options.peek);
  return Math.max(0, Math.ceil(top + options.viewportHeight - options.contentEnd));
}
