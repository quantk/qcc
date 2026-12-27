// The timeline's keys in the Vim mode. What they do is the drawn timeline's (`useTimelineCursor`).

import { type TimelineControls, timelineControls } from "../../state/timelineCursor";
import type { UiRegistry } from "../../ui/registry";

export function registerTimelineKeys(ui: UiRegistry): void {
  const key = (
    order: number,
    id: string,
    keys: readonly string[],
    title: string,
    run: (controls: TimelineControls, count: number | null) => void | boolean,
  ) =>
    ui.modeKey({
      id: `timeline.${id}`,
      keys,
      title,
      context: "timeline",
      order,
      run: (count) => {
        const controls = timelineControls();
        return controls ? run(controls, count) : false;
      },
    });
  key(0, "down", ["j", "<Down>"], "Next block; one taller than the view is scrolled first", (timeline, count) => timeline.move(count ?? 1));
  key(1, "up", ["k", "<Up>"], "Previous block", (timeline, count) => timeline.move(-(count ?? 1)));
  key(2, "message.next", ["}"], "Your next message", (timeline, count) => timeline.toMessage(count ?? 1));
  key(3, "message.previous", ["{"], "Your previous message", (timeline, count) => timeline.toMessage(-(count ?? 1)));
  key(4, "half-down", ["<C-d>"], "Half a page down", (timeline, count) => timeline.halfPage(count ?? 1));
  key(5, "half-up", ["<C-u>"], "Half a page up", (timeline, count) => timeline.halfPage(-(count ?? 1)));
  key(6, "start", ["gg"], "To the start", (timeline) => timeline.toStart());
  key(7, "end", ["G"], "To the end, and follow the answer again", (timeline) => timeline.toEnd());
  key(8, "toggle", ["o", "<Enter>"], "Fold or unfold a step or a group; go into a card that waits for you", (timeline) => timeline.toggle());
  key(9, "choose.previous", ["h", "<Left>"], "Previous button of a card that waits; Enter presses it", (timeline, count) => timeline.choose(-(count ?? 1)));
  key(10, "choose.next", ["l", "<Right>"], "Next button of a card that waits", (timeline, count) => timeline.choose(count ?? 1));
  key(11, "copy", ["y"], "Copy the block's text", (timeline) => timeline.copy());
  key(12, "reply", ["r"], "Reply with a quote", (timeline) => timeline.reply());
  key(13, "note", ["c"], "Leave a note", (timeline) => timeline.note());
}
