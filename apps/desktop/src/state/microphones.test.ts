// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";

import { connected, microphonesOf, saveMicrophone, savedMicrophone } from "./microphones";

const device = (deviceId: string, label: string, kind: MediaDeviceKind = "audioinput") => ({ deviceId, label, kind });

describe("microphonesOf", () => {
  it("lists each microphone once and names the system's", () => {
    const devices = [
      device("default", "Default - USB Microphone"),
      device("communications", "Communications - USB Microphone"),
      device("a", "USB Microphone"),
      device("b", "Built-in Microphone"),
      device("c", "Speakers", "audiooutput"),
    ];
    expect(microphonesOf(devices)).toEqual({
      all: [{ id: "a", label: "USB Microphone" }, { id: "b", label: "Built-in Microphone" }],
      system: "USB Microphone",
    });
  });

  it("numbers those the browser does not name", () => {
    expect(microphonesOf([device("", ""), device("a", ""), device("default", "Default")])).toEqual({
      all: [{ id: "a", label: "Microphone 1" }],
      system: null,
    });
  });
});

describe("the saved microphone", () => {
  beforeEach(() => localStorage.clear());

  it("is remembered, and the system's when there is none or it is broken", () => {
    expect(savedMicrophone()).toBeNull();
    saveMicrophone({ id: "a", label: "USB Microphone" });
    expect(savedMicrophone()).toEqual({ id: "a", label: "USB Microphone" });
    saveMicrophone(null);
    expect(savedMicrophone()).toBeNull();
    localStorage.setItem("qcc.voice.microphone", '{"id":3}');
    expect(savedMicrophone()).toBeNull();
  });

  it("is found by its id, else by its name", () => {
    const all = [{ id: "new", label: "USB Microphone" }, { id: "b", label: "Built-in" }];
    expect(connected({ id: "b", label: "Old name" }, all)?.id).toBe("b");
    expect(connected({ id: "gone", label: "USB Microphone" }, all)?.id).toBe("new");
    expect(connected({ id: "gone", label: "Headset" }, all)).toBeUndefined();
  });
});
