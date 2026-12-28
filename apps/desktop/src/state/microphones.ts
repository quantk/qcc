// Which microphone voice input records from. Remembered by the browser or app the window runs in,
// not by the daemon: a phone and a computer that share one daemon have microphones of their own.

import { readJson, saveJson } from "../util/storage";

export type Microphone = { id: string; label: string };

const KEY = "qcc.voice.microphone";

/** Null: whichever the system uses. */
export function savedMicrophone(): Microphone | null {
  const saved = readJson(KEY);
  if (typeof saved !== "object" || saved === null) return null;
  const { id, label } = saved as Partial<Microphone>;
  return typeof id === "string" && id !== "" && typeof label === "string" ? { id, label } : null;
}

export function saveMicrophone(microphone: Microphone | null): void {
  saveJson(KEY, microphone);
}

type Device = Pick<MediaDeviceInfo, "deviceId" | "kind" | "label">;

// Chromium lists the system's choice once more under these names.
const ALIASES = ["default", "communications"];

export type Microphones = {
  all: Microphone[];
  /** What the system uses now, when the browser tells. */
  system: string | null;
};

/** Without the permission to record, browsers give devices no names and often no ids. */
export function microphonesOf(devices: readonly Device[]): Microphones {
  const inputs = devices.filter((device) => device.kind === "audioinput" && device.deviceId !== "");
  const system = inputs.find((device) => device.deviceId === "default")?.label.replace(/^Default - /, "");
  return {
    all: inputs
      .filter((device) => !ALIASES.includes(device.deviceId))
      .map((device, index) => ({ id: device.deviceId, label: device.label || `Microphone ${index + 1}` })),
    system: system && system !== "Default" ? system : null,
  };
}

/** The saved microphone among those connected: ids change when a browser's data is cleared, names stay. */
export function connected(saved: Microphone, all: readonly Microphone[]): Microphone | undefined {
  return all.find((one) => one.id === saved.id) ?? all.find((one) => one.label === saved.label);
}
