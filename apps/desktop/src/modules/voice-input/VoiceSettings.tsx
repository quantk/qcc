import { Fragment, useCallback, useEffect, useId, useRef, useState } from "react";

import type { VoiceChoice, VoiceRecognizer } from "../../api/protocol.gen";
import { type Microphone, type Microphones, connected, saveMicrophone, savedMicrophone } from "../../state/microphones";
import { store } from "../../state/store";
import { chosenRecognizer, loudness, microphoneError } from "../../state/voiceInput";
import { Choice } from "../../ui/kit/Choice";
import { Card } from "../../ui/kit/Card";
import { errorMessage } from "../../util/format";
import { Group } from "../settings/parts";
import { Capture, listMicrophones, onMicrophonesChanged, recorderSupport } from "./capture";
import { refreshVoiceStatus, useVoiceStatus } from "./status";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { cn } from "@/lib/utils";

export function VoiceSettings() {
  return (
    <div className="flex flex-col gap-6">
      <MicrophoneSettings />
      <Recognizers />
    </div>
  );
}

// ----- microphone

function useMicrophones(): [Microphones, () => void] {
  const [microphones, setMicrophones] = useState<Microphones>({ all: [], system: null });
  const refresh = useCallback(() => void listMicrophones().then(setMicrophones, () => {}), []);
  useEffect(() => {
    if (!recorderSupport().microphone) return;
    refresh();
    return onMicrophonesChanged(refresh);
  }, [refresh]);
  return [microphones, refresh];
}

function MicrophoneSettings() {
  const [microphones, refresh] = useMicrophones();
  const [saved, setSaved] = useState(savedMicrophone);
  if (!recorderSupport().microphone) {
    return (
      <Group title="Microphone">
        <Card className="mt-2 px-4 py-3 text-compact text-muted-foreground">
          This page cannot use a microphone: browsers allow it only over HTTPS.
        </Card>
      </Group>
    );
  }
  const present = saved && connected(saved, microphones.all);
  const missing = saved && !present && microphones.all.length > 0;
  const choose = (id: string | null) => {
    const next = microphones.all.find((one) => one.id === id) ?? null;
    saveMicrophone(next);
    setSaved(next);
  };
  return (
    <Group title="Microphone">
      <Card className="mt-2 flex flex-col text-sm">
        <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 px-4 py-3">
          <div className="min-w-52 flex-1">
            <h4 className="font-semibold">Input</h4>
            <p className="text-compact text-muted-foreground">
              {missing
                ? `${saved.label} is not connected. The system default is used until it is back.`
                : "For this device only: a phone or another computer keeps its own."}
            </p>
          </div>
          <Choice
            aria-label="Microphone"
            className="max-w-72"
            value={present?.id ?? saved?.id ?? null}
            options={[
              { value: null, label: microphones.system ? `System default · ${microphones.system}` : "System default" },
              ...microphones.all.map((one) => ({ value: one.id, label: one.label })),
              ...(saved && !present ? [{ value: saved.id, label: missing ? `${saved.label} · not connected` : saved.label }] : []),
            ]}
            onChange={choose}
          />
        </div>
        <LevelCheck microphone={saved} opened={refresh} />
      </Card>
    </Group>
  );
}

const SEGMENTS = 24;

function LevelCheck({ microphone, opened }: { microphone: Microphone | null; opened: () => void }) {
  const [on, setOn] = useState(false);
  const [level, setLevel] = useState(0);
  const [peak, setPeak] = useState(0);
  const [problem, setProblem] = useState<string | null>(null);
  const highest = useRef(0);
  useEffect(() => {
    if (!on) return;
    let capture: Capture | null = null;
    let over = false;
    highest.current = 0;
    const failed = (error: unknown) => {
      if (over) return;
      setProblem(microphoneError(error));
      setOn(false);
    };
    const events = {
      onSound: (pcm: Int16Array) => {
        if (over) return;
        const now = loudness(pcm);
        highest.current = Math.max(now, highest.current - 0.01);
        setLevel(now);
        setPeak(highest.current);
      },
      onSource: () => opened(),
      onBroken: failed,
    };
    Capture.open(microphone, events, false).then((it) => {
      if (over) it.close();
      else capture = it;
    }, failed);
    return () => {
      over = true;
      capture?.close();
      setLevel(0);
      setPeak(0);
    };
  }, [on, microphone, opened]);
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t px-4 py-3">
      <div className="min-w-52 flex-1">
        <h4 className="font-semibold">Check the level</h4>
        <p className={cn("text-compact", problem ? "text-destructive" : "text-muted-foreground")}>
          {problem ?? "Say something. Nothing is recorded or sent."}
        </p>
      </div>
      <div
        role="meter"
        aria-label="Microphone level"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(level * 100)}
        className="flex w-72 max-w-full min-w-40 gap-[3px]"
      >
        {Array.from({ length: SEGMENTS }, (_, index) => {
          const at = (index + 0.5) / SEGMENTS;
          return (
            <span
              key={index}
              className={cn("h-3 flex-1 rounded-xs bg-muted", at <= peak && "bg-success/25", at <= level && "bg-success")}
            />
          );
        })}
      </div>
      <Button
        variant="outline"
        size="sm"
        className="w-16"
        onClick={() => {
          setProblem(null);
          setOn(!on);
        }}
      >
        {on ? "Stop" : "Check"}
      </Button>
    </div>
  );
}

// ----- recognizers

const choiceOf = (one: VoiceRecognizer): VoiceChoice => ({ plugin: one.plugin, recognizer: one.id });
const keyOf = (one: VoiceRecognizer) => `${one.plugin}/${one.id}`;

/** Of a file to download, as download pages count: millions of bytes. */
const megabytes = (bytes: number) => Math.round(bytes / 1_000_000);

function Recognizers() {
  const status = useVoiceStatus();
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => refreshVoiceStatus(true), []);
  if (!status) return null;
  const ask = (method: "voice.choose" | "voice.install" | "voice.stop_install" | "voice.uninstall", one: VoiceRecognizer) => {
    setProblem(null);
    store()
      .api.call(method, choiceOf(one))
      .then(
        () => refreshVoiceStatus(true),
        (error: unknown) => setProblem(errorMessage(error)),
      );
  };
  const { recognizers } = status;
  const chosen = chosenRecognizer(status);
  const coming = recognizers.find((one) => one.state.kind === "installing");
  const row = (one: VoiceRecognizer) => (
    <RecognizerRow key={keyOf(one)} one={one} waitsFor={one === chosen ? coming : undefined} ask={ask} />
  );
  const local = recognizers.filter((one) => one.local);
  const cloud = recognizers.filter((one) => !one.local);
  return (
    <RadioGroup
      aria-label="Speech to text"
      className="gap-6"
      value={chosen?.state.kind === "ready" ? keyOf(chosen) : null}
      onValueChange={(key: unknown) => {
        const one = recognizers.find((each) => keyOf(each) === key);
        if (one) ask("voice.choose", one);
      }}
    >
      {local.length > 0 && (
        <Group title="On this computer">
          <p className="text-compact text-muted-foreground">Recordings never leave it. Works offline.</p>
          <Card className="mt-2 text-sm">{local.map(row)}</Card>
        </Group>
      )}
      {cloud.length > 0 && (
        <Group title="Cloud">
          <Card className="mt-2 text-sm">{cloud.map(row)}</Card>
        </Group>
      )}
      {problem && (
        <p role="alert" className="text-compact text-destructive">
          {problem}
        </p>
      )}
    </RadioGroup>
  );
}

type Ask = (method: "voice.choose" | "voice.install" | "voice.stop_install" | "voice.uninstall", one: VoiceRecognizer) => void;

function RecognizerRow({ one, waitsFor, ask }: { one: VoiceRecognizer; waitsFor?: VoiceRecognizer; ask: Ask }) {
  const { state } = one;
  const id = useId();
  const size = one.size ?? 0;
  const about = [one.description, size > 0 && `${megabytes(size)} MB`].filter(Boolean).join(" · ");
  const ready = state.kind === "ready";
  const wrong = (state.kind === "not_installed" && state.error) || null;
  const detail =
    state.kind === "installing"
      ? `Downloading · ${megabytes(state.done)} of ${megabytes(size)} MB`
      : state.kind === "unavailable"
        ? state.reason
        : wrong
          ? wrong
          : state.kind === "not_installed" && state.done > 0
            ? `${one.description} · ${megabytes(state.done)} of ${megabytes(size)} MB downloaded`
            : waitsFor
              ? `In use until ${waitsFor.name} is ready`
              : about;
  return (
    <div className="flex items-center gap-3 border-b px-4 py-3 last:border-b-0">
      <RadioGroupItem id={id} value={keyOf(one)} disabled={!ready} />
      <div className="min-w-0 flex-1">
        <label htmlFor={id} className={cn("font-semibold", ready && "cursor-pointer")}>
          {one.name}
        </label>
        <p className={cn("text-compact tabular-nums", wrong ? "text-destructive" : "text-muted-foreground")}>
          <WithCode text={detail} />
        </p>
        {state.kind === "installing" && (
          <Progress className="mt-2" aria-label={`Downloading ${one.name}`} value={size > 0 ? (state.done / size) * 100 : null} />
        )}
      </div>
      {state.kind === "installing" ? (
        <Button variant="outline" size="sm" onClick={() => ask("voice.stop_install", one)}>
          Cancel
        </Button>
      ) : state.kind === "not_installed" ? (
        <Button variant="outline" size="sm" onClick={() => ask("voice.install", one)}>
          {state.done > 0 ? "Resume" : wrong ? "Try again" : "Download"}
        </Button>
      ) : state.kind === "unavailable" ? (
        <Button variant="outline" size="sm" onClick={() => refreshVoiceStatus(true)}>
          Check again
        </Button>
      ) : one.local ? (
        size > 0 && (
          <Button variant="outline" size="sm" onClick={() => ask("voice.uninstall", one)}>
            Delete
          </Button>
        )
      ) : (
        <span className="text-compact text-success">Signed in</span>
      )}
    </div>
  );
}

/** Plugins put commands between backticks. */
function WithCode({ text }: { text: string }) {
  return text.split("`").map((part, index) =>
    index % 2 === 1 ? (
      <code key={index} className="font-mono">
        {part}
      </code>
    ) : (
      <Fragment key={index}>{part}</Fragment>
    ),
  );
}
