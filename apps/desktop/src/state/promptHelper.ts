// The questions the prompt of the pre-review is written from, what the agent is asked to
// write from the answers, and how its answer is read.

import type { Question, QuestionAnswer } from "../api/protocol.gen";
import { type Draft, answerText, emptyDraft } from "./questions";

/** `says`: the choice as a phrase of a prompt, for the agent and for the prompt put together without one. */
export type HelperOption = { id: string; label: string; description?: string; says: string };

export type HelperStep = {
  id: "find" | "skip" | "strictness" | "team" | "language" | "style";
  question: Question;
  /** Before the chosen `says` in that prompt; without it each of them is a sentence of its own. */
  lead?: string;
  options: readonly HelperOption[];
  /** The user's own words take more than a line. */
  long?: string;
};

function step(
  id: HelperStep["id"],
  header: string,
  question: string,
  more: { multi?: boolean; lead?: string; long?: string },
  options: readonly HelperOption[],
): HelperStep {
  const offered = options.map(({ id, label, description }) => ({ id, label, description }));
  return {
    id,
    question: { header, question, options: offered, multi_select: more.multi ?? false, allow_text: true },
    lead: more.lead,
    long: more.long,
    options,
  };
}

/** The language of the system beside English and the change's own, by its English name. */
function ownLanguage(locale: string): string | null {
  try {
    const code = new Intl.Locale(locale).language;
    return code === "en" ? null : (new Intl.DisplayNames(["en"], { type: "language" }).of(code) ?? null);
  } catch {
    return null;
  }
}

/** A skill tells its agent at length when to use it; to pick one the start is enough. */
const SKILL_WORDS = 110;
const brief = (text: string): string => (text.length > SKILL_WORDS ? `${text.slice(0, SKILL_WORDS).trimEnd()}…` : text);

/** An agent may have dozens of skills, and the few that review are what one looks for here. */
const reviews = ({ name, description }: { name: string; description: string }): number =>
  /review/i.test(name) ? 2 : /review|ревью/i.test(description) ? 1 : 0;

/** `skills`: those the agent has. A prompt names a skill for every agent, so it is told to use it if it is there. */
export function helperSteps(skills: readonly { name: string; description: string }[], locale: string): HelperStep[] {
  const own = ownLanguage(locale);
  return [
    step("find", "Look for", "What should the review look for first?", { multi: true, lead: "Look first for" }, [
      { id: "bugs", label: "Bugs and lost data", description: "Wrong results, crashes, edge cases, data overwritten or dropped", says: "bugs and lost data" },
      { id: "security", label: "Security", description: "Access checks, injection, secrets, untrusted input", says: "security holes" },
      { id: "architecture", label: "Architecture", description: "Wrong place, broken boundaries, needless complexity", says: "design that will be hard to live with" },
      { id: "concurrency", label: "Concurrency", description: "Races, deadlocks, transactions, repeated delivery", says: "races and broken transactions" },
      { id: "performance", label: "Performance", description: "Queries in loops, growth with the data, leaks", says: "code that will be slow or leak on real data" },
      { id: "tests", label: "Tests", description: "Changed behaviour no test would catch", says: "behaviour that changed without a test to catch it" },
      { id: "compatibility", label: "Compatibility and migrations", description: "APIs, stored data, rollout and rollback", says: "broken APIs, stored data and migrations" },
    ]),
    step("skip", "Leave out", "What should it not report?", { multi: true, lead: "Do not report" }, [
      { id: "style", label: "Style and naming", says: "style and naming" },
      { id: "trifles", label: "Trifles", description: "What changes nothing if it stays", says: "trifles" },
      { id: "linter", label: "What a linter or the compiler catches", says: "what a linter or the compiler catches" },
      { id: "old", label: "Old code the change does not touch", says: "problems of old code the change does not touch" },
      { id: "docs", label: "Missing comments and documentation", says: "missing comments and documentation" },
    ]),
    step("strictness", "How sure", "How sure should it be before it reports something?", {}, [
      { id: "sure", label: "Only what is certain and matters", description: "Few findings, each shown in the code", says: "Report only what matters and what you confirmed in the code." },
      { id: "likely", label: "Also what is likely", description: "Guesses too, called guesses", says: "Report also likely problems you could not confirm, and say that they are guesses." },
      { id: "questions", label: "Also doubts and questions", description: "Whatever is worth asking the author", says: "Report also doubts and questions worth asking the author." },
    ]),
    step(
      "team",
      "Your team",
      "What is particular to your team or projects?",
      { multi: true, lead: "Use these skills if you have them:", long: "The stack, rules everyone follows, where it broke before…" },
      skills
        .filter(({ name }, at) => skills.findIndex((other) => other.name === name) === at)
        .sort((a, b) => reviews(b) - reviews(a))
        .map(({ name, description }) => ({ id: name, label: name, description: brief(description), says: name })),
    ),
    step("language", "Language", "In which language should it write?", {}, [
      { id: "change", label: "That of the change", description: "As its title and description are written", says: "Write in the language of the change's description." },
      { id: "english", label: "English", says: "Write in English." },
      ...(own ? [{ id: "own", label: own, says: `Write in ${own}.` }] : []),
    ]),
    step("style", "Findings", "How should a finding read? It may become a comment to the author.", { multi: true }, [
      { id: "short", label: "Short", description: "One to three sentences", says: "Keep each finding to one to three sentences." },
      { id: "failure", label: "Says when it breaks", description: "The input or situation that shows it", says: "Say in what situation the problem shows." },
      { id: "fix", label: "Suggests a fix", says: "Suggest a fix." },
      { id: "friendly", label: "Friendly", description: "As to a colleague, without orders", says: "Write as to a colleague: friendly, without orders." },
      { id: "dry", label: "Dry", description: "Facts only, no softening", says: "Write dryly: facts only, no praise or softening." },
    ]),
  ];
}

/** By step, those skipped left out. */
export type HelperAnswers = Partial<Record<HelperStep["id"], Draft>>;

export const draftOf = (answers: HelperAnswers, { id }: HelperStep): Draft => answers[id] ?? emptyDraft;

export const isGiven = ({ selected, text }: Draft): boolean => selected.length > 0 || text.trim() !== "";

export const anyGiven = (answers: HelperAnswers): boolean => Object.values(answers).some(isGiven);

/** What the agent asked back and was told. */
export type Clarified = { question: string; answer: string };

/** An agent that asks more is told to write. */
export const QUESTIONS_MAX = 2;

const FORM = `Use no tools: everything you need is here. Answer with the prompt in one block of exactly this form; the app shows the user only what is in it:

<prompt>
The prompt itself, as plain text.
</prompt>`;

const ASK = `Only if the answers contradict each other, or leave open something without which the prompt would be wrong, ask one short question instead, in this form:

<question>
The question in one sentence
- a ready answer
- another ready answer
</question>

Do not ask about what the user skipped.`;

const NO_MORE = "Do not ask anything more: decide what is still open yourself.";

const RULES = `What makes this prompt good:
- It is short and concrete: a few sentences or a short list, about 50 to 110 words, more only if the user's own words need it. It says what to look for, what to leave out, what a finding has to be backed with and how to write it.
- Every answer of the user is in it once, by its meaning. A reviewer knows what a bug or a race is: do not explain it.
- Add nothing they did not ask for: no role to play, no examples or checks of your own, no general advice on reviewing. What they skipped is not mentioned.
- It is one for all projects and all agents. Name no merge request, repository or file but those the user named. A skill is named as "use X if you have it".
- qcc itself adds after the prompt: the change with its description and files, the order to change nothing and to send nothing to the author, and the form of the report with severity, kind, lines, whether a finding was seen in the code or is a guess, what looked fine and what was not checked. Repeat none of it.
- Write it in the language of the user's own words in the answers; if there are none, in that of the prompt they have now. If they chose a language for the findings, the prompt names it outright, even when it is written in that language itself.`;

const OWN_PROMPT =
  "Keep of it what the answers do not speak of or contradict, in as few words. If it begins with a /command, the new one begins with the same.";

const STANDARD_PROMPT = "It is the one qcc comes with, not the user's words: carry nothing over from it that is not in the answers.";

const quote = (text: string): string =>
  text
    .split("\n")
    .map((line) => `> ${line}`.trimEnd())
    .join("\n");

/** An answer as the agent is told it: what was chosen, and the user's own words apart. */
function told(step: HelperStep, draft: Draft): string {
  const chosen = step.options.filter(({ id }) => draft.selected.includes(id));
  const lines = chosen.map(({ says }) => `- ${says}`);
  if (step.id === "team" && lines.length > 0) lines.unshift("Skills to use:");
  const own = draft.text.trim();
  if (own) lines.push("In the user's own words:", quote(own));
  return `${step.question.question}\n${lines.join("\n")}`;
}

export type PromptRequest = {
  steps: readonly HelperStep[];
  answers: HelperAnswers;
  /** The prompt of the settings, and whether it is only the one qcc comes with. */
  current: string;
  standard: boolean;
  clarified: readonly Clarified[];
  /** What is to be redone in a prompt written before, which the user may have edited. */
  redo?: { text: string; wish: string };
};

const asksLeft = ({ clarified, redo }: PromptRequest): boolean => !redo && clarified.length < QUESTIONS_MAX;

const redoing = ({ text, wish }: { text: string; wish: string }): string =>
  `The prompt as it is now; the user may have edited it:\n${quote(text)}\n\nThe user asks for this change:\n${quote(wish)}\n\nDo exactly that and leave the rest as it is. One who wants it shorter gets it a third shorter at least: say each thing once and drop explanations, but none of the user's rules.`;

/** The whole of it, for an agent that knows nothing yet. */
export function promptRequest(request: PromptRequest): string {
  const { steps, answers, current, standard, clarified, redo } = request;
  const given = steps.filter((step) => isGiven(draftOf(answers, step)));
  return [
    "In the app qcc an agent looks through a change in the code before the user reviews it. The user wants a good prompt for that agent and answered a few questions. Write the prompt from the answers. You review nothing now.",
    `The answers of the user:\n\n${given.map((step) => told(step, draftOf(answers, step))).join("\n\n")}`,
    ...(clarified.length > 0
      ? [`Asked back, the user said:\n\n${clarified.map(({ question, answer }) => `${question}\n${quote(answer)}`).join("\n\n")}`]
      : []),
    `The prompt they have now:\n${quote(current)}\n\n${standard ? STANDARD_PROMPT : OWN_PROMPT}`,
    RULES,
    ...(redo ? [`You wrote a prompt already. ${redoing(redo)}`] : []),
    FORM,
    asksLeft(request) ? ASK : NO_MORE,
  ].join("\n\n");
}

/** The answer to a question of the agent's, in the conversation it asked in. */
export function clarification(request: PromptRequest): string {
  const last = request.clarified.at(-1);
  return [`The user answers:\n${quote(last?.answer ?? "")}`, "Now write the prompt, by the same rules and in the same form.", ...(asksLeft(request) ? [] : [NO_MORE])].join("\n\n");
}

/** A wish for another version, in the conversation the first was written in. */
export const revision = (redo: { text: string; wish: string }): string => [redoing(redo), "The rules stay the same.", FORM, NO_MORE].join("\n\n");

export type HelperReply = { kind: "prompt"; text: string } | { kind: "question"; question: Question } | { kind: "unread" };

/** The last block of that name that is whole. */
function block(said: string, name: string): { at: number; text: string } | null {
  const end = said.lastIndexOf(`</${name}>`);
  const at = end < 0 ? -1 : said.lastIndexOf(`<${name}>`, end);
  if (at < 0) return null;
  const text = said.slice(at + name.length + 2, end).trim();
  return text ? { at, text } : null;
}

const unfenced = (text: string): string => /^```\w*\n([\s\S]*?)\n```$/.exec(text)?.[1]?.trim() ?? text;

export function readReply(said: string): HelperReply {
  const prompt = block(said, "prompt");
  const asked = block(said, "question");
  if (prompt && (!asked || asked.at < prompt.at)) return { kind: "prompt", text: unfenced(prompt.text) };
  if (!asked) return { kind: "unread" };
  const lines = asked.text.split("\n").map((line) => line.trim());
  const isOption = (line: string) => /^[-*•]\s+/.test(line);
  const question = lines.filter((line) => line && !isOption(line)).join(" ");
  if (!question) return { kind: "unread" };
  const labels = [...new Set(lines.filter(isOption).map((line) => line.replace(/^[-*•]\s+/, "")))];
  const options = labels.map((label) => ({ id: label, label }));
  return { kind: "question", question: { question, options, multi_select: false, allow_text: true } };
}

/** The words of an answer to the agent's question; a skipped one leaves it to the agent. */
export const clarifiedBy = (question: Question, answer: QuestionAnswer): Clarified => ({
  question: question.question,
  answer: answerText(question, answer) || "I have no preference: decide yourself.",
});

const sentence = (text: string): string => (/[.!?…:;]$/.test(text) ? text : `${text}.`);

/** From the answers alone, for when no agent writes it. */
export function plainPrompt(steps: readonly HelperStep[], answers: HelperAnswers): string {
  const parts = ["Review this change and check it in the code."];
  for (const step of steps) {
    const draft = draftOf(answers, step);
    const says = step.options.filter(({ id }) => draft.selected.includes(id)).map(({ says }) => says);
    const own = draft.text.trim();
    if (step.lead && step.id !== "team") {
      const listed = [...says, ...(own ? [own] : [])];
      if (listed.length > 0) parts.push(sentence(`${step.lead} ${listed.join(", ")}`));
      continue;
    }
    if (own) parts.push(step.id === "language" ? sentence(`Write in this language: ${own}`) : sentence(own));
    if (says.length > 0) parts.push(step.lead ? sentence(`${step.lead} ${says.join(", ")}`) : says.join(" "));
  }
  return parts.join("\n");
}
