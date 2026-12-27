import { describe, expect, it } from "vitest";

import { type KeyContext, NOTHING_PENDING, type Pending, bindingsByContext, bindingsIn, keysLabel, pendingText, press, pressedToken, reachable, tokensOf } from "./modeKeys";

const event = (key: string, code = "", held: ("ctrl" | "shift" | "alt" | "meta" | "altgr")[] = []) => ({
  key,
  code,
  ctrlKey: held.includes("ctrl"),
  shiftKey: held.includes("shift"),
  altKey: held.includes("alt"),
  metaKey: held.includes("meta"),
  getModifierState: (name: string) => name === "AltGraph" && held.includes("altgr"),
});

describe("pressedToken", () => {
  it("reads keys as Vim writes them", () => {
    expect(pressedToken(event("j", "KeyJ"))).toBe("j");
    expect(pressedToken(event("J", "KeyJ", ["shift"]))).toBe("J");
    expect(pressedToken(event("d", "KeyD", ["ctrl"]))).toBe("<C-d>");
    expect(pressedToken(event("Enter", "Enter"))).toBe("<Enter>");
    expect(pressedToken(event("ArrowLeft", "ArrowLeft"))).toBe("<Left>");
    expect(pressedToken(event("{", "BracketLeft", ["shift"]))).toBe("{");
  });

  it("has every key of the mode on a Russian layout", () => {
    const russian: [string, string, boolean, string][] = [
      ["о", "KeyJ", false, "j"],
      ["л", "KeyK", false, "k"],
      ["О", "KeyJ", true, "J"],
      ["Л", "KeyK", true, "K"],
      ["Р", "KeyH", true, "H"],
      ["Д", "KeyL", true, "L"],
      ["п", "KeyG", false, "g"],
      ["П", "KeyG", true, "G"],
      ["е", "KeyT", false, "t"],
      ["Е", "KeyT", true, "T"],
      ["ф", "KeyA", false, "a"],
      ["щ", "KeyO", false, "o"],
      ["н", "KeyY", false, "y"],
      ["к", "KeyR", false, "r"],
      ["с", "KeyC", false, "c"],
      ["ш", "KeyI", false, "i"],
      ["Ж", "Semicolon", true, ":"],
      ["Х", "BracketLeft", true, "{"],
      ["Ъ", "BracketRight", true, "}"],
      [",", "Slash", true, "?"],
    ];
    for (const [key, code, shift, token] of russian) expect(pressedToken(event(key, code, shift ? ["shift"] : [])), key).toBe(token);
    expect(pressedToken(event("в", "KeyD", ["ctrl"]))).toBe("<C-d>");
    expect(pressedToken(event("г", "KeyU", ["ctrl"]))).toBe("<C-u>");
  });

  it("takes signs wherever a layout has them", () => {
    expect(pressedToken(event("?", "Minus", ["shift"]))).toBe("?");
    expect(pressedToken(event("{", "Digit7", ["altgr"]))).toBe("{");
    expect(pressedToken(event("{", "Digit7", ["ctrl", "alt", "altgr"]))).toBe("{");
    expect(pressedToken(event(",", "Comma"))).toBe(",");
  });

  it("leaves other combinations alone", () => {
    for (const other of [event("Shift", "ShiftLeft", ["shift"]), event("j", "KeyJ", ["alt"]), event("j", "KeyJ", ["meta"]), event("Enter", "Enter", ["ctrl"]), event("F5", "F5")]) {
      expect(pressedToken(other)).toBeNull();
    }
    expect(pressedToken({ ...event("j", "KeyJ"), isComposing: true })).toBeNull();
  });
});

it("writes keys for people", () => {
  expect(tokensOf("g<C-d>j")).toEqual(["g", "<C-d>", "j"]);
  expect(["gg", "<C-d>", "<Enter>", "<Left>", ":"].map(keysLabel)).toEqual(["gg", "Ctrl+D", "Enter", "←", ":"]);
});

describe("press", () => {
  const bindings = ["j", "gg", "gt", "gT", "G", "<C-d>"].map((keys) => ({ keys: [keys] }));

  function type(...tokens: string[]) {
    let pending: Pending = NOTHING_PENDING;
    const log: string[] = [];
    for (const token of tokens) {
      const result = press(pending, token, bindings);
      pending = result.type === "pending" ? result.pending : NOTHING_PENDING;
      log.push(
        result.type === "run" ? `${result.binding.keys[0]}×${result.count ?? "-"}` : result.type === "pending" ? `…${pendingText(pending)}` : result.type,
      );
    }
    return log;
  }

  it("runs single keys at once and waits for the rest of a sequence", () => {
    expect(type("j", "g", "g", "G")).toEqual(["j×-", "…g", "gg×-", "G×-"]);
  });

  it("takes a count", () => {
    expect(type("5", "j", "1", "0", "j", "3", "g", "t")).toEqual(["…5", "j×5", "…1", "…10", "j×10", "…3", "…3g", "gt×3"]);
    expect(type("9", "9", "9", "9", "j").at(-1)).toBe("j×999");
  });

  it("does not count from zero", () => {
    expect(type("0")).toEqual(["none"]);
  });

  it("drops a sequence that means nothing, and starts anew", () => {
    expect(type("g", "x", "j")).toEqual(["…g", "dropped", "j×-"]);
    expect(type("5", "x", "j")).toEqual(["…5", "dropped", "j×-"]);
    expect(type("x")).toEqual(["none"]);
  });

  it("asks the bindings in order", () => {
    const own = { keys: ["j", "<Down>"], name: "own" };
    const other = { keys: ["j"], name: "other" };
    expect(press(NOTHING_PENDING, "j", [own, other])).toEqual({ type: "run", binding: own, count: null });
  });
});

it("asks the zone before the window, and lists what works where", () => {
  const key = (id: string, context: KeyContext | KeyContext[]) => ({ id, keys: [id], context });
  const all = [key("window", "window"), key("list", "list"), key("both", ["list", "panel"])];
  expect(bindingsIn(all, "list").map((each) => each.id)).toEqual(["list", "both", "window"]);
  expect(bindingsIn(all, "timeline").map((each) => each.id)).toEqual(["window"]);
  expect(bindingsByContext(all).map(({ title, bindings }) => [title, bindings.length])).toEqual([
    ["Everywhere", 1],
    ["Thread list", 1],
    ["Thread list, side panel", 1],
  ]);
});

it("gives a key to the next binding of the name while the first has nothing to do", () => {
  let there = false;
  const when = { get: () => there, subscribe: () => () => {} };
  const all = [
    { id: "write", keys: ["i"], context: "window" as const },
    { id: "type", keys: ["i", "a"], context: "panel" as const, when },
    { id: "keys", keys: ["?"], context: "window" as const },
  ];
  const got = (context: KeyContext, token: string) => {
    const result = press(NOTHING_PENDING, token, bindingsIn(all, context));
    return result.type === "run" ? result.binding.id : result.type;
  };
  const offered = (context: KeyContext) => reachable(bindingsIn(all, context)).map(({ id }) => id);
  expect([got("panel", "i"), got("panel", "a"), offered("panel")]).toEqual(["write", "none", ["write", "keys"]]);
  there = true;
  expect([got("panel", "i"), got("panel", "a"), offered("panel")]).toEqual(["type", "type", ["type", "keys"]]);
  expect([got("list", "i"), got("list", "a"), offered("list")]).toEqual(["write", "none", ["write", "keys"]]);
  expect(bindingsByContext(all).flatMap(({ bindings }) => bindings.map(({ id }) => id))).toContain("type");
});
