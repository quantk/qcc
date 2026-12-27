// The timeline's keys in the Vim mode. What they do is the drawn timeline's (`useTimelineCursor`).

import { type CursorPlace, type TimelineControls, cursorPlace, timelineControls } from "../../state/timelineCursor";
import type { ModeKey, UiRegistry } from "../../ui/registry";

/** Only where the cursor is on one of these. */
const on =
  (hint: string, ...places: CursorPlace["on"][]) =>
  () =>
    places.includes(cursorPlace.get()?.on ?? "entry") ? hint : null;

export function registerTimelineKeys(ui: UiRegistry): void {
  let order = 0;
  const key = (
    id: string,
    keys: readonly string[],
    title: string,
    run: (controls: TimelineControls, count: number | null) => void | boolean,
    hint?: ModeKey["hint"],
  ) =>
    ui.modeKey({
      id: `timeline.${id}`,
      keys,
      title,
      context: "timeline",
      order: order++,
      hint,
      run: (count) => {
        const controls = timelineControls();
        return controls ? run(controls, count) : false;
      },
    });
  key("down", ["j", "<Down>"], "Next block: a paragraph, a list item, code, a step; a tall one is scrolled first", (timeline, count) => timeline.move(count ?? 1));
  key("up", ["k", "<Up>"], "Previous block", (timeline, count) => timeline.move(-(count ?? 1)));
  key("sentence.next", [")"], "Next sentence; j, k or Esc go back to blocks", (timeline, count) => timeline.toSentence(count ?? 1), on("next sentence", "block", "sentence"));
  key("sentence.previous", ["("], "Previous sentence", (timeline, count) => timeline.toSentence(-(count ?? 1)));
  key("entry.next", ["]"], "Next message or step", (timeline, count) => timeline.toEntry(count ?? 1));
  key("entry.previous", ["["], "Previous message or step", (timeline, count) => timeline.toEntry(-(count ?? 1)));
  key("message.next", ["}"], "Your next message", (timeline, count) => timeline.toMessage(count ?? 1));
  key("message.previous", ["{"], "Your previous message", (timeline, count) => timeline.toMessage(-(count ?? 1)));
  key("half-down", ["<C-d>"], "Half a page down", (timeline, count) => timeline.halfPage(count ?? 1));
  key("half-up", ["<C-u>"], "Half a page up", (timeline, count) => timeline.halfPage(-(count ?? 1)));
  key("start", ["gg"], "To the start", (timeline) => timeline.toStart());
  key("end", ["G"], "To the end, and follow the answer again", (timeline) => timeline.toEnd());
  key("toggle", ["o", "<Enter>"], "Fold or unfold a step or a group; go into a card that waits for you", (timeline) => timeline.toggle(), on("fold", "folds"));
  key("choose.previous", ["h", "<Left>"], "Previous button of a card that waits; Enter presses it", (timeline, count) => timeline.choose(-(count ?? 1)));
  key("choose.next", ["l", "<Right>"], "Next button of a card that waits", (timeline, count) => timeline.choose(count ?? 1), on("next button", "card"));
  key("copy", ["y"], "Copy the sentence or the block", (timeline) => timeline.copy(false), "copy");
  key("reply", ["r"], "Reply with a quote of it", (timeline) => timeline.reply(false), "reply");
  key("note", ["c"], "Leave a note on it", (timeline) => timeline.note(false), "note");
  key("copy.whole", ["Y"], "Copy the whole message", (timeline) => timeline.copy(true));
  key("reply.whole", ["R"], "Reply with a quote of the whole message", (timeline) => timeline.reply(true));
  key("note.whole", ["C"], "Leave a note on the whole message", (timeline) => timeline.note(true));
}
