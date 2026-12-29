import { describe, expect, it } from "vitest";

import type { Finding } from "../api/protocol.gen";
import type { DiffFile } from "./diff";
import { type DiffView, type FindingStop, type Gone, findingStops, goneTo, positionIn } from "./findingNav";
import type { Standing } from "./questionPlaces";

const PATHS = ["a.rs", "b.rs", "c.rs"];

const about = (id: string, path: string, line = 1): Finding => ({
  id,
  title: id,
  severity: "low",
  kind: "bug",
  seen: true,
  place: { path, lines: [{ new: line, text: "x" }] },
});
const lines = (to: number): Standing => ({ at: "lines", range: { from: to, to }, lines: [] });
const file = (...numbers: number[]) => ({ lines: numbers.map((newNo) => ({ kind: "add", text: "x", newNo })) }) as unknown as DiffFile;

const order = (shown: { finding: Finding; standing: Standing }[], files: Record<string, DiffFile> = {}) =>
  findingStops(PATHS, shown, (path) => files[path]).map(({ finding }) => finding.id);

describe("the order of findings", () => {
  it("is that of the files and the lines, not of how serious they are", () => {
    const shown = [
      { finding: about("c", "c.rs"), standing: lines(0) },
      { finding: about("a2", "a.rs"), standing: lines(7) },
      { finding: about("a1", "a.rs"), standing: lines(3) },
      { finding: about("a1 too", "a.rs"), standing: lines(3) },
      { finding: about("head", "a.rs"), standing: { at: "head", why: "outdated" } as const },
    ];
    expect(order(shown)).toEqual(["head", "a1", "a1 too", "a2", "c"]);
  });

  it("puts those of a file that is not read by their numbers, and a folded one between its neighbours", () => {
    const unread = { at: "unread" } as const;
    expect(order([{ finding: about("30", "b.rs", 30), standing: unread }, { finding: about("9", "b.rs", 9), standing: unread }])).toEqual(["9", "30"]);
    const shown = [
      { finding: about("after", "a.rs", 90), standing: lines(2) },
      { finding: about("folded", "a.rs", 42), standing: { at: "folded" } as const },
      { finding: about("before", "a.rs", 2), standing: lines(1) },
    ];
    expect(order(shown, { "a.rs": file(1, 2, 90) })).toEqual(["before", "folded", "after"]);
  });

  it("begins with those whose file is not in the diff any more", () => {
    const gone = { finding: about("gone", "z.rs"), standing: { at: "lead", outdated: true } as const };
    expect(order([{ finding: about("a", "a.rs"), standing: lines(0) }, gone])).toEqual(["gone", "a"]);
  });
});

// Rows: 0 the header of a.rs, 1-20 its lines and cards, 30 the header of b.rs (viewed, so folded),
// 33 the header of c.rs with its lines after.
const stop = (id: string, path: string, at: number): FindingStop => ({
  finding: about(id, path),
  path,
  file: PATHS.indexOf(path),
  at,
  row: `b:${path}:${at - 1}`,
});
const STOPS = [stop("1", "a.rs", 5), stop("2", "a.rs", 9), stop("3", "b.rs", 4), stop("4", "b.rs", 8), stop("5", "c.rs", 6)];
const ROWS: Record<string, number> = { "f:a.rs": 0, "b:a.rs:4": 6, "b:a.rs:8": 11, "l:a.rs:8": 10, "f:b.rs": 30, "f:c.rs": 33, "b:c.rs:5": 40 };
const view = (top: number, middle: number, seeking: string | null = null): DiffView => ({
  rowOf: (key) => ROWS[key],
  top,
  middle,
  bottom: 2 * middle - top,
  seeking,
});

const from = (looking: DiffView, gone: Gone | null = null, open: string[] = [], stops = STOPS) => {
  const { previous, current, next } = positionIn(stops, looking, gone, (id) => open.includes(id));
  const id = (index: number) => stops[index]?.finding.id ?? null;
  return [id(previous), id(current), id(next)];
};

describe("the next finding", () => {
  it("is the first at the start, and the ends lead to each other", () => {
    expect(from(view(-1, 4))).toEqual(["5", null, "1"]);
    expect(from(view(38, 60), goneTo(STOPS[4]!))).toEqual(["4", "5", "1"]);
    expect(from(view(50, 60))).toEqual(["5", null, "1"]);
    expect(from(view(0, 9), null, [], [])).toEqual([null, null, null]);
  });

  it("goes on from the one gone to while it is in sight, and from where the user looks after that", () => {
    const gone = goneTo(STOPS[0]!);
    expect(from(view(2, 20), gone, ["1"])).toEqual(["5", "1", "2"]);
    expect(from(view(10, 25), gone, ["1"])).toEqual(["1", null, "2"]);
    expect(from(view(34, 50), gone, ["1"])).toEqual(["4", null, "5"]);
    expect(from(view(2, 8), goneTo(STOPS[1]!), ["1", "2"])).toEqual(["1", "2", "3"]);
  });

  it("is a folded card in sight, and is not one that is read", () => {
    expect(from(view(2, 20))).toEqual(["5", null, "1"]);
    expect(from(view(2, 20), null, ["1"])).toEqual(["5", "1", "2"]);
  });

  it("does not pass by the findings of a file folded as viewed", () => {
    expect(from(view(12, 25))).toEqual(["2", null, "3"]);
    expect(from(view(28, 45))).toEqual(["2", null, "3"]);
    expect(from(view(28, 45), goneTo(STOPS[2]!), ["3"])).toEqual(["2", "3", "4"]);
  });

  it("counts from the one being gone to before its file is read", () => {
    expect(from(view(2, 20, "4"), goneTo(STOPS[3]!))).toEqual(["3", "4", "5"]);
  });

  it("goes on from where one stood that was dismissed", () => {
    const left = STOPS.filter(({ finding }) => finding.id !== "2");
    expect(from(view(5, 20), goneTo(STOPS[1]!), ["1"], left)).toEqual(["1", null, "3"]);
    expect(from(view(34, 50), goneTo(STOPS[1]!), [], left)).toEqual(["4", null, "5"]);
  });
});
