// @vitest-environment jsdom
import { act, createElement, useState } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeAll, describe, expect, it } from "vitest";

import { HIDDEN_VALUE_PREFIX } from "../../api/protocol.gen";
import { type EnvRow, envOf, envRows } from "../../state/settings";
import { EnvEditor } from "./EnvEditor";

type Env = { [name: string]: string };

let unmount: (() => void) | null = null;

beforeAll(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

afterEach(() => {
  unmount?.();
  unmount = null;
});

function mount<T>(start: T, view: (value: T, set: (next: T) => void) => React.ReactElement) {
  const page = { value: start, set: (_: T) => {}, container: document.createElement("div") };
  function Parent() {
    const [value, set] = useState(start);
    page.value = value;
    page.set = set;
    return view(value, set);
  }
  document.body.append(page.container);
  const root = createRoot(page.container);
  act(() => root.render(createElement(Parent)));
  unmount = () => {
    act(() => root.unmount());
    page.container.remove();
  };
  return page;
}

/** Like the agent settings: only a map is kept, so rows without a name are not given back. */
const mapped = (env: Env) =>
  mount(env, (value, set) => createElement(EnvEditor, { rows: envRows(value), change: (rows) => set(envOf(rows)) }));

/** Like the MCP server's dialog: every row is kept. */
const listed = (rows: EnvRow[]) => mount(rows, (value, set) => createElement(EnvEditor, { rows: value, change: set }));

const inputs = (page: { container: HTMLElement }, label: string) => [
  ...page.container.querySelectorAll<HTMLInputElement>(`input[aria-label="${label}"]`),
];
const names = (page: { container: HTMLElement }) => inputs(page, "Name").map((input) => input.value);
const values = (page: { container: HTMLElement }) => inputs(page, "Value").map((input) => input.value);

function type(input: HTMLInputElement | undefined, text: string) {
  if (!input) throw new Error("no such input");
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
  for (let length = Math.min(1, text.length); length <= text.length; length++) {
    act(() => {
      setter?.call(input, text.slice(0, length));
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  }
}

function press(page: { container: HTMLElement }, label: string) {
  const button = [...page.container.querySelectorAll("button")].find(
    (button) => button.textContent?.trim() === label || button.getAttribute("aria-label") === label,
  );
  if (!button) throw new Error(`no button ${label}`);
  act(() => button.click());
}

describe("the variables editor", () => {
  it("changes no other row while a name being typed equals another", () => {
    const page = mapped({ API: "v1" });
    press(page, "Add variable");
    type(inputs(page, "Name")[1], "API_KEY");
    type(inputs(page, "Value")[1], "v2");
    expect(names(page)).toEqual(["API", "API_KEY"]);
    expect(values(page)).toEqual(["v1", "v2"]);
    expect(page.value).toEqual({ API: "v1", API_KEY: "v2" });
    expect(page.container.querySelector('[role="alert"]')).toBeNull();
  });

  it.each([
    ["keeps every row", () => listed([{ name: "A", value: "1" }])],
    ["keeps only a map", () => mapped({ A: "1" })],
  ])("shows a row without a name once when the caller %s", (_, show) => {
    const page = show();
    press(page, "Add variable");
    expect(names(page)).toEqual(["A", ""]);
    type(inputs(page, "Value")[1], "x");
    expect(names(page)).toEqual(["A", ""]);
    expect(values(page)).toEqual(["1", "x"]);
  });

  it("removes only the row asked for", () => {
    const page = mapped({ A: "1", B: "2" });
    press(page, "Add variable");
    type(inputs(page, "Name")[2], "A");
    press(page, "Remove B");
    expect(names(page)).toEqual(["A", "A"]);
    expect(values(page)).toEqual(["1", ""]);
  });

  it("says that a name is used twice, and gives the caller both rows", () => {
    const page = listed([{ name: "A", value: "1" }]);
    press(page, "Add variable");
    type(inputs(page, "Name")[1], "A");
    expect(page.container.querySelector('[role="alert"]')?.textContent).toBe("A is named twice");
    expect(page.value).toEqual([
      { name: "A", value: "1" },
      { name: "A", value: "" },
    ]);
  });

  it("shows nothing of a value kept on the computer, and keeps it unless one is typed", () => {
    const hidden = `${HIDDEN_VALUE_PREFIX}providers/codex/env/A`;
    const page = mapped({ A: hidden });
    expect(values(page)).toEqual([""]);
    expect(inputs(page, "Value")[0]?.placeholder).toContain("Kept on the computer");
    type(inputs(page, "Value")[0], "new");
    expect(page.value).toEqual({ A: "new" });
    type(inputs(page, "Value")[0], "");
    expect(values(page)).toEqual([""]);
    expect(page.value).toEqual({ A: hidden });
  });

  it("follows a change from outside, keeping a row not named yet", () => {
    const page = mapped({ A: "1" });
    press(page, "Add variable");
    act(() => page.set({ A: "changed", C: "3" }));
    expect(names(page)).toEqual(["A", "C", ""]);
    expect(values(page)).toEqual(["changed", "3", ""]);
  });
});
