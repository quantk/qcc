import { describe, expect, it } from "vitest";

import { isLoopbackHost, latinKey, pressesShortcut, sameAddress } from "./shared.mjs";

describe("isLoopbackHost", () => {
  it("knows this machine and nothing that only looks like it", () => {
    for (const host of ["localhost", "LOCALHOST", "localhost.", "app.localhost", "127.0.0.1", "127.1.2.3", "[::1]"]) {
      expect(isLoopbackHost(host), host).toBe(true);
    }
    for (const host of ["localhost.example.com", "notlocalhost", "127.0.0.1.nip.io", "128.0.0.1", "192.168.1.2", "0.0.0.0", ""]) {
      expect(isLoopbackHost(host), host).toBe(false);
    }
  });
});

describe("pressesShortcut", () => {
  const press = (key: string, held: string[] = [], code?: string) => ({
    key,
    ...(code && { code }),
    control: held.includes("ctrl"),
    meta: held.includes("cmd"),
    shift: held.includes("shift"),
    alt: held.includes("alt"),
  });

  it("wants exactly the named modifiers", () => {
    expect(pressesShortcut(press("b", ["ctrl"]), "Ctrl+B")).toBe(true);
    expect(pressesShortcut(press("b", ["cmd"]), "Ctrl+B")).toBe(true);
    expect(pressesShortcut(press("B", ["ctrl", "shift"]), "Ctrl+B")).toBe(false);
    expect(pressesShortcut(press("b"), "Ctrl+B")).toBe(false);
    expect(pressesShortcut(press("F12"), "F12")).toBe(true);
  });

  it("knows the keys that go by a name", () => {
    expect(pressesShortcut(press("+", ["ctrl", "shift"]), "Ctrl+Plus")).toBe(true);
    expect(pressesShortcut(press(" ", ["ctrl", "shift"]), "Ctrl+Shift+Space")).toBe(true);
    expect(pressesShortcut(press(" ", ["ctrl"]), "Ctrl+Shift+Space")).toBe(false);
    expect(pressesShortcut(press("ArrowLeft", ["alt"]), "Alt+Left")).toBe(true);
  });

  it("goes by the physical key where the layout has no Latin letters", () => {
    expect(pressesShortcut(press("т", ["ctrl"], "KeyN"), "Ctrl+N")).toBe(true);
    expect(pressesShortcut(press("Т", ["ctrl"], "KeyN"), "Ctrl+N")).toBe(true);
    expect(pressesShortcut(press("А", ["ctrl", "shift"], "KeyF"), "Ctrl+Shift+F")).toBe(true);
    expect(pressesShortcut(press("б", ["ctrl"], "Comma"), "Ctrl+,")).toBe(true);
    expect(pressesShortcut(press("ν", ["ctrl"], "KeyN"), "Ctrl+N")).toBe(true);
    expect(pressesShortcut(press("т", ["ctrl"], "KeyN"), "Ctrl+B")).toBe(false);
  });

  it("goes by what is typed on every Latin layout", () => {
    // Dvorak and AZERTY: the letter is elsewhere than on a US keyboard.
    expect(pressesShortcut(press("b", ["ctrl"], "KeyN"), "Ctrl+B")).toBe(true);
    expect(pressesShortcut(press("b", ["ctrl"], "KeyN"), "Ctrl+N")).toBe(false);
    expect(pressesShortcut(press("é", ["alt"], "Digit2"), "Alt+2")).toBe(false);
    expect(pressesShortcut(press("ö", ["ctrl"], "Semicolon"), "Ctrl+;")).toBe(false);
  });
});

describe("latinKey", () => {
  it("reads a letter of another script as the US key in its place", () => {
    const russian: [string, string, boolean, string][] = [
      ["о", "KeyJ", false, "j"],
      ["О", "KeyJ", true, "J"],
      ["Ж", "Semicolon", true, ":"],
      ["Х", "BracketLeft", true, "{"],
      ["Ъ", "BracketRight", true, "}"],
      ["ё", "Backquote", false, "`"],
    ];
    for (const [key, code, shift, latin] of russian) expect(latinKey(key, code, shift), key).toBe(latin);
  });

  it("leaves Latin letters, signs and named keys as they are", () => {
    for (const [key, code] of [["z", "KeyY"], ["ß", "Minus"], ["ü", "BracketLeft"], ["?", "Minus"], ["Escape", "Escape"], ["о", ""]] as const) {
      expect(latinKey(key, code, false), key).toBe(key);
    }
  });
});

it("takes addresses for the same page whose difference is only where on it", () => {
  const home = "http://localhost:5173/";
  for (const same of ["http://localhost:5173", "http://localhost:5173/#part", "http://LOCALHOST:5173/#", "http://localhost:5173/#/"]) {
    expect(sameAddress(home, same), same).toBe(true);
  }
  expect(sameAddress(`${home}a/`, `${home}a`)).toBe(true);
  const others = [`${home}a`, `${home}?x=1`, "https://localhost:5173/", "http://127.0.0.1:5173/", "http://localhost:5174/", `${home}#/invoices`, "about:blank", ""];
  for (const other of others) expect(sameAddress(home, other), other).toBe(false);
  // Pages of an app that keeps its routes there.
  expect(sameAddress(`${home}#/invoices`, `${home}#/invoices/`)).toBe(true);
  expect(sameAddress(`${home}#/invoices`, `${home}#/clients`)).toBe(false);
});
