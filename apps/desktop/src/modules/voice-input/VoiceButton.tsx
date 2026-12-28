import { MicIcon, MicOffIcon } from "lucide-react";
import { useEffect } from "react";

import { useApp } from "../../state/store";
import {
  VOICE_SHORTCUT_LABEL,
  VOICE_TAP_MS,
  type VoiceOffer,
  chosenRecognizer,
  endsVoiceHold,
  isVoiceKey,
  voiceOffer,
} from "../../state/voiceInput";
import type { ThreadContext } from "../../ui/registry";
import { openSettings } from "../settings";
import { recorderSupport } from "./capture";
import { VOICE_SECTION, keepFocus } from "./open";
import { useVoice, voiceRecorder } from "./recorder";
import { refreshVoiceStatus, useVoiceStatus } from "./status";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/** The plugins that turn speech into text, as `plugin.list` has them: a key that changes with them. */
function useTranscriberPlugins(): string {
  return useApp((state) =>
    state.allPlugins
      .filter((plugin) => plugin.enabled && plugin.permissions.transcription)
      .map((plugin) => plugin.id)
      .join(" "),
  );
}

function useAvailability() {
  const transcribers = useTranscriberPlugins();
  const status = useVoiceStatus();
  useEffect(() => {
    refreshVoiceStatus(true);
  }, [transcribers]);
  useEffect(() => {
    const focused = () => refreshVoiceStatus();
    window.addEventListener("focus", focused);
    return () => window.removeEventListener("focus", focused);
  }, []);
  return { offer: transcribers ? voiceOffer(recorderSupport(), status) : "hidden", status };
}

/**
 * The shortcut held: record while it is down; tapped: start, and a second tap ends it. Esc drops
 * the recording. Only one composer is drawn at a time, so the shortcut is the shown thread's.
 */
function useShortcut(threadId: string, offer: VoiceOffer) {
  useEffect(() => {
    if (offer === "hidden") return;
    let pressedAt: number | null = null;
    const down = (event: KeyboardEvent) => {
      const phase = voiceRecorder.getSnapshot().current.phase;
      if (event.key === "Escape" && phase !== "idle") {
        event.preventDefault();
        event.stopPropagation();
        voiceRecorder.cancel();
        return;
      }
      if (!isVoiceKey(event)) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      if (phase === "recording" || phase === "opening") {
        voiceRecorder.stop();
        return;
      }
      if (phase !== "idle") return;
      if (offer === "setUp") return openSettings(VOICE_SECTION);
      pressedAt = Date.now();
      void voiceRecorder.start(threadId);
    };
    const up = (event: KeyboardEvent) => {
      if (pressedAt === null || !endsVoiceHold(event)) return;
      const held = Date.now() - pressedAt;
      pressedAt = null;
      if (held >= VOICE_TAP_MS) voiceRecorder.stop();
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
    };
  }, [threadId, offer]);
}

function VoiceControl({ thread, panel }: { thread: ThreadContext["thread"]; panel: boolean }) {
  const { offer, status } = useAvailability();
  const { current, failures } = useVoice();
  const here = current.phase !== "idle" && current.threadId === thread.id;
  const elsewhere = current.phase !== "idle" && !here;
  const failure = failures[thread.id];
  useShortcut(thread.id, elsewhere ? "hidden" : here ? "ready" : offer);
  // Leaving the thread mid-sentence: what was said lands in its draft.
  useEffect(
    () => () => {
      const now = voiceRecorder.getSnapshot().current;
      if ((now.phase === "recording" || now.phase === "opening") && now.threadId === thread.id) voiceRecorder.stop();
    },
    [thread.id],
  );

  if (offer === "hidden" && !here) {
    return panel ? <p className="text-muted-foreground">Voice input is not available here.</p> : null;
  }
  const recognizer = chosenRecognizer(status);
  const title =
    offer === "setUp"
      ? `Set up voice input${status?.reason ? `\n${status.reason}` : ""}`
      : [
          `Voice input · click, or hold ${VOICE_SHORTCUT_LABEL} while you talk`,
          recognizer && `${recognizer.name} · ${recognizer.description}`,
        ]
          .filter(Boolean)
          .join("\n");
  return (
    <span className="flex min-w-0 items-center gap-1.5">
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        className={cn("flex-none text-muted-foreground", failure && "text-destructive")}
        disabled={current.phase !== "idle"}
        aria-label={offer === "setUp" ? "Set up voice input" : "Voice input"}
        title={title}
        onMouseDown={keepFocus}
        onClick={() => (offer === "setUp" ? openSettings(VOICE_SECTION) : void voiceRecorder.start(thread.id))}
      >
        {failure ? <MicOffIcon /> : <MicIcon />}
      </Button>
      {failure && !failure.kept && (
        <span className="truncate text-destructive" title={failure.message} role="status">
          {failure.message}
        </span>
      )}
    </span>
  );
}

/** Beside the composer, by the attach button. */
export function VoiceChip(context: ThreadContext) {
  return <VoiceControl thread={context.thread} panel={false} />;
}

/** Where the layout puts the block in a tab or panel. */
export function VoicePanel(context: ThreadContext) {
  return (
    <div className="flex flex-col gap-1.5 p-2 text-sm">
      <span className="text-muted-foreground">
        Dictate into the message box: click, or hold {VOICE_SHORTCUT_LABEL} while you talk. The text goes in at the
        cursor; nothing is sent by itself.
      </span>
      <VoiceControl thread={context.thread} panel />
    </div>
  );
}
