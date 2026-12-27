import { describe, expect, it } from "vitest";

import type { FoundFolder } from "../api/protocol.gen";
import {
  allState,
  importRequest,
  initialSelection,
  searchFolders,
  sessionsLabel,
  splitFolders,
  toggled,
  toggledAll,
} from "./setup";

function folder(name: string, patch: Partial<FoundFolder> = {}): FoundFolder {
  return { path: `/work/${name}`, name, providers: ["codex"], recent: false, ...patch };
}

const folders = [
  folder("app", { recent: true }),
  folder("lib", { name: "The library" }),
  folder("done", { recent: true, project: "prj_1" }),
];

describe("folders to import", () => {
  it("lists those already in a project apart", () => {
    const { offered, added } = splitFolders(folders);
    expect(offered.map((each) => each.name)).toEqual(["app", "The library"]);
    expect(added.map((each) => each.name)).toEqual(["done"]);
  });

  it("chooses the recent ones to begin with", () => {
    expect([...initialSelection(folders)]).toEqual(["/work/app"]);
  });

  it("searches names and paths, every word", () => {
    expect(searchFolders(folders, "library WORK")).toEqual([folders[1]]);
    expect(searchFolders(folders, "/work/lib")).toEqual([folders[1]]);
    expect(searchFolders(folders, "  ")).toHaveLength(3);
    expect(searchFolders(folders, "library app")).toEqual([]);
  });

  it("selects all that a search shows and leaves the rest", () => {
    const { offered } = splitFolders(folders);
    const some = initialSelection(folders);
    expect(allState(some, offered)).toBe("some");
    expect(allState(some, searchFolders(offered, "lib"))).toBe("none");
    const both = toggledAll(some, searchFolders(offered, "lib"), true);
    expect(allState(both, offered)).toBe("all");
    expect([...toggledAll(both, searchFolders(offered, "lib"), false)]).toEqual(["/work/app"]);
    expect([...toggled(both, "/work/app", false)]).toEqual(["/work/lib"]);
    expect(allState(some, [])).toBe("none");
  });

  it("asks for the chosen folders that are no project yet, under their names", () => {
    const chosen = new Set(["/work/lib", "/work/done", "/work/gone"]);
    expect(importRequest(folders, chosen)).toEqual([{ path: "/work/lib", name: "The library" }]);
  });

  it("counts sessions when an agent does", () => {
    expect([sessionsLabel(1), sessionsLabel(3), sessionsLabel(0), sessionsLabel(undefined)]).toEqual([
      "1 session",
      "3 sessions",
      "0 sessions",
      null,
    ]);
  });
});
