// A line under the reply that ended a turn: what the turn edited and committed, and how its
// last test run came out, so a long one can be judged without reading it.

import type { UiModule } from "../../ui/registry";
import { TurnSummaryLine } from "./TurnSummaryLine";

export const turnSummaryModule: UiModule = {
  id: "core.turn-summary",
  activate(ui) {
    ui.replyFooter({ id: "turn-summary", order: 0, render: TurnSummaryLine });
  },
};
