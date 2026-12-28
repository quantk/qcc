import { CheckIcon, MicOffIcon, XIcon } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import { type Microphones, savedMicrophone } from "../../state/microphones";
import { VOICE_SHORTCUT_LABEL, recognizerInUse, voiceClock } from "../../state/voiceInput";
import { useNow } from "../../util/useNow";
import { openSettings } from "../settings";
import { listMicrophones } from "./capture";
import { VOICE_SECTION, keepFocus } from "./open";
import { type VoiceSnapshot, voiceRecorder } from "./recorder";
import { useVoiceStatus } from "./status";
import { Wave } from "./Wave";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";

const levels = () => voiceRecorder.levels;

function Clock({ since }: { since: number | null }) {
  const now = useNow(since === null ? null : 250);
  const { label, ending } = voiceClock(since === null ? 0 : Math.max(0, now - since));
  return <span className={cn("flex-none text-destructive tabular-nums", ending && "font-semibold")}>{label}</span>;
}

/** A new engine mostly catches up sooner than this, and then there is nothing to tell. */
const PAUSE_NOTICED_MS = 400;

function useLasting(on: boolean, ms: number): boolean {
  const [lasting, setLasting] = useState(false);
  useEffect(() => {
    if (!on) return;
    const timer = setTimeout(() => setLasting(true), ms);
    return () => {
      clearTimeout(timer);
      setLasting(false);
    };
  }, [on, ms]);
  return on && lasting;
}

/** Takes the place of the composer's lower row while a recording goes on or is turned into text. */
export function RecordingBar({ voice }: { voice: VoiceSnapshot }) {
  const { current, live, recognizer, microphone, silent, trouble } = voice;
  const working = current.phase === "transcribing";
  const model = recognizer ?? "the model";
  const stage = live?.stage;
  const restarting = useLasting(stage?.kind === "restarting", PAUSE_NOTICED_MS);
  const waiting =
    stage?.kind === "starting"
      ? `Loading ${model}…`
      : stage?.kind === "restarting"
        ? `Starting ${model} again…`
        : "Transcribing…";
  const stopped = trouble ?? (stage?.kind === "stopped" ? stage.reason : null);
  const note = stopped ? (
    <Note>
      <b className="font-semibold">{stopped.replace(/\.$/, "")}.</b>{" "}
      {live ? "Live text stopped here, but the recording goes on and is kept." : "The recording goes on and is kept."}
    </Note>
  ) : (
    restarting && (
      <Note>
        <b className="font-semibold">{model} broke off.</b> Starting it again… The recording goes on.
      </Note>
    )
  );
  return (
    <div className="flex w-full min-w-0 flex-col gap-2">
      <div className="flex w-full min-w-0 items-center gap-2.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="flex-none text-foreground"
          aria-label={working ? "Cancel" : "Drop the recording"}
          title={`${working ? "Cancel" : "Drop the recording"} · Esc`}
          onMouseDown={keepFocus}
          onClick={() => voiceRecorder.cancel()}
        >
          <XIcon />
        </Button>
        <span role="status" className="sr-only">
          {working ? waiting : "Recording"}
        </span>
        {working ? (
          <span aria-hidden className="flex-none">
            {waiting}
          </span>
        ) : (
          <>
            <span aria-hidden className="size-2 flex-none animate-pulse rounded-full bg-destructive motion-reduce:animate-none" />
            <Clock since={current.phase === "recording" ? current.since : null} />
          </>
        )}
        <Wave
          levels={levels}
          frozen={working}
          className={cn(working || silent ? "text-muted-foreground" : "text-destructive")}
        />
        {!working && (
          <Button
            type="button"
            size="sm"
            className="flex-none"
            title={`Turn it into text · Enter, or let go of ${VOICE_SHORTCUT_LABEL}`}
            onMouseDown={keepFocus}
            onClick={() => voiceRecorder.stop()}
          >
            <CheckIcon /> Done
          </Button>
        )}
      </div>
      {!working && note}
      {!working && !note && silent && (
        <Note>
          No sound from <b className="font-semibold">{microphone?.label}</b> <MicrophoneMenu />
        </Note>
      )}
      {!working && !note && !silent && microphone?.missing && (
        <Note>
          <b className="font-semibold">{microphone.missing}</b> is not connected, so {microphone.label} records.
        </Note>
      )}
    </div>
  );
}

function Note({ children }: { children: ReactNode }) {
  return (
    <p role="status" className="border-t pt-2 font-normal text-foreground">
      {children}
    </p>
  );
}

const SYSTEM = "";

function MicrophoneMenu() {
  const [microphones, setMicrophones] = useState<Microphones>({ all: [], system: null });
  useEffect(() => {
    listMicrophones().then(setMicrophones, () => {});
  }, []);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button type="button" variant="link" size="sm" className="px-1 underline" />}>
        Choose another
      </DropdownMenuTrigger>
      <DropdownMenuContent side="top" align="start" className="w-auto max-w-80 min-w-56">
        <DropdownMenuRadioGroup
          value={savedMicrophone()?.id ?? SYSTEM}
          onValueChange={(id: unknown) =>
            voiceRecorder.useMicrophone(microphones.all.find((one) => one.id === id) ?? null)
          }
        >
          <DropdownMenuRadioItem value={SYSTEM} closeOnClick>
            System default{microphones.system && ` · ${microphones.system}`}
          </DropdownMenuRadioItem>
          {microphones.all.map((microphone) => (
            <DropdownMenuRadioItem key={microphone.id} value={microphone.id} closeOnClick>
              {microphone.label}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Over the composer: what went wrong, and the recording waiting to be tried again if there is one. */
export function VoiceFailed({ threadId, voice }: { threadId: string; voice: VoiceSnapshot }) {
  const status = useVoiceStatus();
  const failure = voice.failures[threadId];
  if (!failure) return null;
  if (!failure.kept) {
    return (
      <p role="status" className="mb-1.5 flex items-center gap-2 px-1 text-sm text-destructive">
        <MicOffIcon className="size-4 flex-none" /> {failure.message}
      </p>
    );
  }
  const now = recognizerInUse(status);
  const elsewhere = failure.local && now?.local === false;
  return (
    <section role="alert" className="mb-2 flex items-start gap-2 rounded-lg border bg-card px-3 py-2.5 text-sm">
      <MicOffIcon className="mt-0.5 size-4 flex-none text-destructive" />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <h3 className="font-semibold">{failure.message}</h3>
        <p className="text-muted-foreground">
          The recording is kept{failure.local ? ". It was not sent anywhere." : " while this window is open."}
        </p>
        <div className="mt-1.5 flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            disabled={voice.current.phase !== "idle"}
            onClick={() => voiceRecorder.retry(threadId)}
          >
            {elsewhere ? `Send to ${now.name}` : "Try again"}
          </Button>
          <Button type="button" variant="outline" size="sm" onClick={() => openSettings(VOICE_SECTION)}>
            Voice settings
          </Button>
        </div>
      </div>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        className="flex-none text-muted-foreground"
        aria-label="Drop the recording"
        title="Drop the recording"
        onClick={() => voiceRecorder.dismiss(threadId)}
      >
        <XIcon />
      </Button>
    </section>
  );
}
