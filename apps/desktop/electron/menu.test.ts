import { expect, it, vi } from "vitest";

vi.mock("electron", () => ({ Menu: {} }));

const { textMenu } = await import("./menu.cjs");
const editFlags = { canUndo: false, canRedo: false, canCut: true, canCopy: true, canPaste: true, canDelete: true, canSelectAll: true, canEditRichly: false };
const roles = (clicked: object) =>
  textMenu({ isEditable: false, selectionText: "", mediaType: "none", editFlags, ...clicked }).map((item) => item.role ?? item.id);

it("offers what can be done with the text under the pointer", () => {
  expect(roles({})).toEqual([]);
  expect(roles({ selectionText: "some" })).toEqual(["copy"]);
  expect(roles({ mediaType: "image" })).toEqual(["copy-image"]);
  expect(roles({ isEditable: true })).toEqual(expect.arrayContaining(["cut", "copy", "paste", "selectAll"]));
});
