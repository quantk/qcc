import { AlarmClockIcon, BotIcon, CalendarClockIcon, CogIcon, type LucideIcon, RadarIcon, TerminalIcon } from "lucide-react";

import type { WaitKind } from "../../api/protocol.gen";

export const WAIT_ICONS: Record<WaitKind, LucideIcon> = {
  command: TerminalIcon,
  monitor: RadarIcon,
  agent: BotIcon,
  timer: AlarmClockIcon,
  schedule: CalendarClockIcon,
  other: CogIcon,
};
