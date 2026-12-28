import { MicIcon } from "lucide-react";

import type { UiModule } from "../../ui/registry";
import { openSettings } from "../settings";
import { VOICE_SECTION } from "./open";
import { VoiceSettings } from "./VoiceSettings";
import { VoiceChip, VoicePanel } from "./VoiceButton";

/**
 * Dictation into a thread's composer: the recording is made here and turned into text by the
 * recognizer chosen in the settings; the text goes in at the cursor, never sent by itself.
 */
export const voiceInputModule: UiModule = {
  id: "core.voice-input",
  activate(ui) {
    ui.settingsSection({
      id: VOICE_SECTION,
      order: 35,
      title: "Voice",
      hint: "What turns your speech into text in the message box. Nothing is sent by itself.",
      render: VoiceSettings,
    });
    ui.command({ id: "voice.settings", title: "Voice input settings", run: () => openSettings(VOICE_SECTION) });
    ui.listensFor("Ctrl+Shift+Space");
    ui.block({
      id: "voice-input",
      title: "Voice input",
      hint: "Dictate into the message box",
      scope: "thread",
      placement: { slot: "thread.composer", order: -20 },
      icon: MicIcon,
      when: ({ thread }) => !thread.archived,
      chip: VoiceChip,
      render: VoicePanel,
    });
  },
};
