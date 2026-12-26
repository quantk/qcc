import { describe, expect, it } from "vitest";

import {
  DRAFT_MARK,
  type Note,
  SENT_KEPT,
  addNote,
  addReply,
  arrangeNotes,
  composeMessage,
  dropIndex,
  editNote,
  excerpt,
  keepSent,
  marksOn,
  moveNote,
  noteMarkdown,
  notesOn,
  removeNote,
  typeNote,
} from "./notes";

function note(id: string, text: string, quote = `quote ${id}`, entryKey = `item-${id}`): Note {
  return { id, entryKey, quote, fragment: true, text };
}

describe("excerpt", () => {
  it("keeps a short quote as it is", () => {
    expect(excerpt("one\ntwo")).toBe("one\ntwo");
  });

  it("drops blank edges and folds runs of blank lines", () => {
    expect(excerpt("\n\none\n\n\n\ntwo\n\n")).toBe("one\n\ntwo");
  });

  it("keeps at most the given lines and marks the cut", () => {
    expect(excerpt("a\nb\nc\nd\ne", 3)).toBe("a\nb\nc …");
  });

  it("cuts a long line at a word", () => {
    expect(excerpt("the quick brown fox jumps", 4, 17)).toBe("the quick brown …");
  });

  it("cuts a line with no word break near the limit where the limit is", () => {
    expect(excerpt("abcdefghijklmnop", 4, 6)).toBe("abcdef …");
  });

  it("counts characters across lines", () => {
    expect(excerpt("12345\n12345\n12345", 10, 12)).toBe("12345\n12345 …");
  });

  it("reads Windows line ends", () => {
    expect(excerpt("one\r\ntwo")).toBe("one\ntwo");
  });

  it("is empty for whitespace", () => {
    expect(excerpt(" \n\n ")).toBe("");
  });
});

describe("noteMarkdown", () => {
  it("quotes the fragment and puts the note under it", () => {
    expect(noteMarkdown({ quote: "use a mutex\nhere", text: "Why not a channel?" })).toBe(
      "> use a mutex\n> here\n\nWhy not a channel?",
    );
  });

  it("shortens a long quote", () => {
    const quote = Array.from({ length: 10 }, (_, index) => `line ${index}`).join("\n");
    expect(noteMarkdown({ quote, text: "ok" })).toBe("> line 0\n> line 1\n> line 2\n> line 3 …\n\nok");
  });
});

describe("composeMessage", () => {
  it("is the typed text alone without notes", () => {
    expect(composeMessage([], "  hello \n")).toBe("hello");
  });

  it("puts the notes first, in order, and the text after a rule", () => {
    const notes = [note("1", "First?", "alpha"), note("2", "Second.", "beta")];
    expect(composeMessage(notes, "Go on.")).toBe("> alpha\n\nFirst?\n\n> beta\n\nSecond.\n\n---\n\nGo on.");
  });

  it("sends the notes alone when nothing is typed", () => {
    expect(composeMessage([note("1", "Why?", "alpha")], "  ")).toBe("> alpha\n\nWhy?");
  });
});

describe("operations", () => {
  it("adds a note after the others, trimmed", () => {
    const notes = addNote([note("1", "a")], note("2", "  b \n"));
    expect(notes.map((each) => [each.id, each.text])).toEqual([
      ["1", "a"],
      ["2", "b"],
    ]);
  });

  it("does not add an empty note", () => {
    const notes = [note("1", "a")];
    expect(addNote(notes, note("2", " \n"))).toBe(notes);
  });

  it("edits a note in place", () => {
    const notes = editNote([note("1", "a"), note("2", "b")], "1", " changed ");
    expect(notes.map((each) => each.text)).toEqual(["changed", "b"]);
  });

  it("removes a note edited to nothing", () => {
    expect(editNote([note("1", "a"), note("2", "b")], "1", "").map((each) => each.id)).toEqual(["2"]);
  });

  it("leaves the list as it is for an unknown note", () => {
    const notes = [note("1", "a")];
    expect(editNote(notes, "9", "x")).toBe(notes);
    expect(removeNote(notes, "9")).toBe(notes);
  });

  it("removes a note", () => {
    expect(removeNote([note("1", "a"), note("2", "b")], "2").map((each) => each.id)).toEqual(["1"]);
  });

  it("lists the notes on one entry", () => {
    const notes = [note("1", "a", "q", "x"), note("2", "b", "q", "y"), note("3", "c", "q", "x")];
    expect(notesOn(notes, "x").map((each) => each.id)).toEqual(["1", "3"]);
  });
});

describe("marksOn", () => {
  const waiting = [note("a", "why?", "passage a", "item-1"), { ...note("b", "all of it", "reply", "item-1"), fragment: false }];
  const sent = [note("s", "done", "old passage", "item-1"), note("t", "elsewhere", "x", "item-2")];

  it("shows the waiting notes, then the sent ones, of the entry", () => {
    const marks = marksOn("item-1", waiting, sent, null);
    expect(marks.map((mark) => [mark.id, mark.state, mark.fragment])).toEqual([
      ["a", "pending", true],
      ["b", "pending", false],
      ["s", "sent", true],
    ]);
  });

  it("shows the passage of a new note being written on a fragment", () => {
    const draft = { entryKey: "item-1", noteId: null, quote: "new passage", fragment: true, at: 7 };
    const marks = marksOn("item-1", [], [], draft);
    expect(marks).toEqual([
      { id: DRAFT_MARK, state: "draft", quote: "new passage", fragment: true, at: 7, note: null, number: null },
    ]);
  });

  it("has no mark for a new note on the whole entry, or on another entry", () => {
    expect(marksOn("item-1", [], [], { entryKey: "item-1", noteId: null, quote: "r", fragment: false })).toEqual([]);
    expect(marksOn("item-2", [], [], { entryKey: "item-1", noteId: null, quote: "r", fragment: true })).toEqual([]);
  });

  it("keeps the mark of a saved note while it is being changed", () => {
    const draft = { entryKey: "item-1", noteId: "a", quote: "passage a", fragment: true };
    expect(marksOn("item-1", waiting.slice(0, 1), [], draft).map((mark) => mark.state)).toEqual(["pending"]);
  });
});

describe("keepSent", () => {
  it("adds the notes after the ones sent before", () => {
    expect(keepSent([note("a", "x")], [note("b", "y")]).map((n) => n.id)).toEqual(["a", "b"]);
  });

  it("lets the oldest go past the limit", () => {
    const many = Array.from({ length: SENT_KEPT }, (_, index) => note(`n${index}`, "x"));
    const kept = keepSent(many, [note("new", "y")]);
    expect(kept).toHaveLength(SENT_KEPT);
    expect(kept[0]!.id).toBe("n1");
    expect(kept[kept.length - 1]!.id).toBe("new");
  });

  it("is the same list when nothing was sent", () => {
    const sent = [note("a", "x")];
    expect(keepSent(sent, [])).toBe(sent);
  });
});

describe("replies", () => {
  it("starts empty and keeps the text as typed", () => {
    const replies = addReply([], { id: "r", entryKey: "1", quote: "q", fragment: true });
    expect(replies[0]!.text).toBe("");
    expect(typeNote(replies, "r", "two words ")[0]!.text).toBe("two words ");
  });

  it("sends the quote alone when nothing was written", () => {
    const replies = addReply([], { id: "r", entryKey: "1", quote: "alpha", fragment: true });
    expect(composeMessage(replies, "")).toBe("> alpha");
  });

  it("is not removed by saving it still empty", () => {
    const replies = addReply([], { id: "r", entryKey: "1", quote: "q", fragment: true });
    expect(editNote(replies, "r", " ")).toBe(replies);
  });
});

describe("arrangeNotes", () => {
  const at = (id: string, entryKey: string, offset?: number, fragment = true): Note => ({
    ...note(id, id, id, entryKey),
    fragment,
    ...(offset === undefined ? {} : { at: offset }),
  });
  const positions = new Map([
    ["first", 0],
    ["second", 1],
  ]);
  const added = [at("late", "second", 3), at("end", "first", 40), at("whole", "first", undefined, false), at("start", "first", 2)];
  const ids = (notes: readonly Note[]) => notes.map((each) => each.id);

  it("follows the reply: by entry, then passage, the whole reply first", () => {
    expect(ids(arrangeNotes(added, "reply", [], positions))).toEqual(["whole", "start", "end", "late"]);
  });

  it("puts what it cannot place after the rest, in the order added", () => {
    const notes = [at("lost", "gone"), at("no-offset", "first"), at("placed", "first", 9), at("also-lost", "")];
    expect(ids(arrangeNotes(notes, "reply", [], positions))).toEqual(["placed", "no-offset", "lost", "also-lost"]);
  });

  it("keeps the order added", () => {
    expect(ids(arrangeNotes(added, "added", [], positions))).toEqual(["late", "end", "whole", "start"]);
  });

  it("keeps a manual order, with newer cards after it", () => {
    expect(ids(arrangeNotes(added, "custom", ["end", "removed", "late"], positions))).toEqual(["end", "late", "whole", "start"]);
  });

  it("numbers the marks and the message by that order", () => {
    const cards = arrangeNotes(added, "custom", ["start", "late"], positions);
    expect(marksOn("first", cards, [], null).map((mark) => [mark.id, mark.number])).toEqual([
      ["start", 1],
      ["end", 3],
      ["whole", 4],
    ]);
    expect(composeMessage(cards, "").startsWith("> start\n\nstart\n\n> late")).toBe(true);
  });
});

describe("moving a card", () => {
  it("moves it to the index, within the list", () => {
    expect(moveNote(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
    expect(moveNote(["a", "b", "c"], "a", 9)).toEqual(["b", "c", "a"]);
  });

  it("is the same list when nothing moves", () => {
    const ids = ["a", "b"];
    expect(moveNote(ids, "a", -1)).toBe(ids);
    expect(moveNote(ids, "x", 1)).toBe(ids);
  });

  it("drops after the cards whose middle is above", () => {
    expect([dropIndex([10, 30], 0), dropIndex([10, 30], 20), dropIndex([10, 30], 90)]).toEqual([0, 1, 2]);
  });
});
