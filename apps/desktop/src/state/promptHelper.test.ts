import { describe, expect, it } from "vitest";

import {
  type HelperAnswers,
  type PromptRequest,
  anyGiven,
  clarification,
  clarifiedBy,
  helperSteps,
  isGiven,
  plainPrompt,
  promptRequest,
  readReply,
  revision,
} from "./promptHelper";
import { emptyDraft } from "./questions";

const skills = [
  { name: "rust-review", description: "Reviews Rust. ".repeat(20) },
  { name: "sql", description: "Queries" },
  { name: "sql", description: "The same from another folder" },
];
const steps = helperSteps(skills, "ru-RU");
const answers: HelperAnswers = {
  find: { selected: ["bugs", "compatibility"], text: "rounding of money" },
  skip: emptyDraft,
  team: { selected: ["sql"], text: "Migrations go in two releases.\nNever lock orders." },
  language: { selected: ["own"], text: "" },
};
const request = (fields: Partial<PromptRequest> = {}): PromptRequest => ({
  steps,
  answers,
  current: "Look at it.\n\nBe kind.",
  standard: false,
  clarified: [],
  ...fields,
});

describe("helperSteps", () => {
  it("asks six questions and offers each skill once, in brief", () => {
    expect(steps.map(({ id }) => id)).toEqual(["find", "skip", "strictness", "team", "language", "style"]);
    const team = steps[3]!;
    expect(team.options.map(({ id }) => id)).toEqual(["rust-review", "sql"]);
    expect(team.options[0]!.description!.length).toBeLessThan(120);
  });

  it("puts the skills that review first", () => {
    const named = [
      { name: "pdf", description: "Files" },
      { name: "audit", description: "Reviews access" },
      { name: "deploy", description: "Releases" },
      { name: "code-review", description: "Looks at a diff" },
    ];
    expect(helperSteps(named, "en")[3]!.options.map(({ id }) => id)).toEqual(["code-review", "audit", "pdf", "deploy"]);
  });

  it("offers the language of the system, unless it is English or unknown", () => {
    const languages = (locale: string) => helperSteps([], locale)[4]!.options.map(({ label }) => label);
    expect(languages("ru-RU")).toEqual(["That of the change", "English", "Russian"]);
    expect(languages("en-GB")).toEqual(["That of the change", "English"]);
    expect(languages("!")).toEqual(["That of the change", "English"]);
  });
});

describe("answers", () => {
  it("count when something is chosen or written", () => {
    expect(isGiven({ selected: [], text: "  " })).toBe(false);
    expect(isGiven({ selected: [], text: "a" })).toBe(true);
    expect(anyGiven({ find: emptyDraft })).toBe(false);
    expect(anyGiven({})).toBe(false);
    expect(anyGiven(answers)).toBe(true);
  });
});

describe("promptRequest", () => {
  it("tells the answers and the present prompt, and nothing of what was skipped", () => {
    const text = promptRequest(request());
    expect(text).toContain("- bugs and lost data\n");
    expect(text).toContain("> rounding of money");
    expect(text).toContain("Skills to use:\n- sql\n");
    expect(text).toContain("> Migrations go in two releases.\n> Never lock orders.");
    expect(text).toContain("- Write in Russian.");
    expect(text).toContain("> Look at it.\n>\n> Be kind.");
    expect(text).not.toContain("What should it not report?");
    expect(text).not.toContain("How sure should it be");
    expect(text).toContain("<question>");
  });

  it("says when the present prompt is only the one qcc comes with", () => {
    expect(promptRequest(request())).toContain("Keep of it what");
    expect(promptRequest(request({ standard: true }))).toContain("carry nothing over");
  });

  it("lets it ask twice and no more", () => {
    const one = { question: "Which database?", answer: "Postgres" };
    const once = promptRequest(request({ clarified: [one] }));
    expect(once).toContain("Which database?\n> Postgres");
    expect(once).toContain("<question>");
    const twice = request({ clarified: [one, one] });
    expect(promptRequest(twice)).not.toContain("<question>");
    expect(clarification(twice)).toContain("Do not ask anything more");
    expect(clarification(request({ clarified: [one] }))).not.toContain("Do not ask anything more");
  });

  it("asks for a change of what was written, with the user's edits", () => {
    const redo = { text: "My edit", wish: "shorter" };
    for (const text of [revision(redo), promptRequest(request({ redo }))]) {
      expect(text).toContain("> My edit");
      expect(text).toContain("> shorter");
      expect(text).not.toContain("<question>");
    }
  });
});

describe("readReply", () => {
  it("reads the prompt without what is around it", () => {
    expect(readReply("Here:\n<prompt>\nLook for bugs.\n\n- one\n</prompt>\nDone")).toEqual({ kind: "prompt", text: "Look for bugs.\n\n- one" });
    expect(readReply("<prompt>\n```text\nLook.\n```\n</prompt>")).toEqual({ kind: "prompt", text: "Look." });
    expect(readReply("<prompt>first</prompt> <prompt>second</prompt>")).toEqual({ kind: "prompt", text: "second" });
  });

  it("reads a question with its options", () => {
    const reply = readReply("<question>\nOne report or many?\n- One\n- Many\n- One\n</question>");
    expect(reply).toEqual({
      kind: "question",
      question: {
        question: "One report or many?",
        options: [
          { id: "One", label: "One" },
          { id: "Many", label: "Many" },
        ],
        multi_select: false,
        allow_text: true,
      },
    });
  });

  it("takes what came last of the two", () => {
    expect(readReply("<question>Which?</question><prompt>Look.</prompt>").kind).toBe("prompt");
    expect(readReply("<prompt>Look.</prompt><question>Which?</question>").kind).toBe("question");
  });

  it("does not take anything else for a prompt", () => {
    for (const said of ["", "Look for bugs.", "<prompt></prompt>", "<prompt>cut off", "<question>\n- only\n- options\n</question>"]) {
      expect(readReply(said)).toEqual({ kind: "unread" });
    }
  });
});

describe("clarifiedBy", () => {
  it("leaves a skipped question to the agent", () => {
    const question = { question: "Which?", options: [{ id: "a", label: "A" }], multi_select: false, allow_text: true };
    expect(clarifiedBy(question, { selected: ["a"], text: "" })).toEqual({ question: "Which?", answer: "A" });
    expect(clarifiedBy(question, emptyDraft).answer).toContain("decide yourself");
  });
});

describe("plainPrompt", () => {
  it("is put together from the answers", () => {
    expect(plainPrompt(steps, answers)).toBe(
      [
        "Review this change and check it in the code.",
        "Look first for bugs and lost data, broken APIs, stored data and migrations, rounding of money.",
        "Migrations go in two releases.\nNever lock orders.",
        "Use these skills if you have them: sql.",
        "Write in Russian.",
      ].join("\n"),
    );
  });
});
