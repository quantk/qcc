// Pure: what an agent did to its thread's pages, read from the `qcc browser …` commands it ran, so
// that the timeline tells it in words. What it cannot be sure of stays an ordinary command.

import type { Item } from "../api/protocol.gen";
import { shortAddress } from "./browser";
import { type ShellCommand, parseShell, unwrap } from "./shell";

type CommandItem = Extract<Item, { type: "command" }>;

export type BrowserStep = {
  /** The tab it was in, when the thread had several; null too when one line went through more than one. */
  tab: string | null;
  /** `clicked “New invoice”, took a screenshot`; while it runs, `clicking e3`. */
  text: string;
  /** Why the last of it failed, in qcc's words. */
  failure: string | null;
  /** The files of the pictures taken, in order. */
  pictures: readonly string[];
};

/** What the page said in the outcome of one command. */
type Told = { address: string | null; element: string | null };

/** The page cannot know the word its block ends with, so what looks like an end inside is not one. */
const BLOCK = /^--- page ([0-9a-f]{8}): [^\n]* ---\n([\s\S]*?)^--- end of page \1 ---$/gm;
/** In qcc's words, before the block of the page. With one tab there is nothing to tell. */
const TAB = /^Tab: (\d+)(?: of \d+)?$/gm;
const FAILED_TAB = /^tab (\d+): /;
const PICTURE = /^Picture: (.+) \(\d+x\d+\)$/gm;
/** The lines of an output a step is told by; what a page says starts after them. */
export const PAGE_LINES: readonly RegExp[] = [
  /^--- (?:page|end of page) [0-9a-f]{8}\b/,
  /^(?:address|title|element|Tab|Picture|qcc): /,
];
/** Beside `qcc browser` these change nothing worth telling. */
const BESIDE = new Set(["cd", "sleep", "true", "echo", "export", "set"]);
const FILTERS = new Set(["head", "tail", "grep", "rg", "sed", "awk", "jq", "cat", "wc", "tee", "cut", "tr"]);

/** The words after `qcc browser`, or null for another command. */
function browserWords({ words }: ShellCommand): readonly string[] | null {
  const inner = unwrap(words);
  if ("script" in inner) return null;
  const [program = "", ...args] = inner.words;
  if (!/(?:^|\/)qcc$|^\$\{?QCC_BIN\}?$/.test(program)) return null;
  const group = args.findIndex((arg) => !arg.startsWith("-"));
  return args[group] === "browser" ? args.slice(group + 1) : null;
}

/** The browser commands of a line that does nothing else worth its own words. */
function browserCommands(line: string): readonly (readonly string[])[] | null {
  if (!line.includes("browser")) return null;
  const { commands, opaque } = parseShell(line);
  if (opaque) return null;
  const only = commands.length === 1 ? unwrap(commands[0]!.words) : null;
  if (only && "script" in only) return browserCommands(only.script);
  const found: (readonly string[])[] = [];
  for (const [index, command] of commands.entries()) {
    const words = browserWords(command);
    if (words) {
      if (words.length > 0 && !words.includes("--help") && !words.includes("-h")) found.push(words);
      else return null;
      continue;
    }
    const program = command.words[0] ?? "";
    const filters = commands[index - 1]?.next === "|" && FILTERS.has(program);
    if (!filters && !BESIDE.has(program)) return null;
  }
  return found.length > 0 ? found : null;
}

function readBlocks(output: string): { told: Told[]; rest: string } {
  const told: Told[] = [];
  const rest = output.replace(BLOCK, (_, _word: string, body: string) => {
    // A cut output has `…` for what the page says.
    const head = body.split(/\n…?\n/, 1)[0]!;
    const line = (name: string) => new RegExp(`^${name}: (.*)$`, "m").exec(head)?.[1] ?? null;
    told.push({ address: line("address"), element: line("element") });
    return "";
  });
  return { told, rest };
}

const quoted = (text: string): string => `“${text.length > 60 ? `${text.slice(0, 59)}…` : text}”`;

/** `button "New invoice"` is called by its name, one without a name by what it is. */
function elementName(element: string | null, ref: string | undefined): string {
  const [, role, name] = /^(\S+)(?: "(.*)")?$/.exec(element ?? "") ?? [];
  if (name) return quoted(name);
  return role ? `a ${role}` : (ref ?? "an element");
}

/** Of flags with a value the value goes too. */
function operands(words: readonly string[]): string[] {
  const valued = new Set(["--thread", "--timeout", "--output", "-o", "--by", "--text", "--gone", "--selector", "--socket"]);
  const kept: string[] = [];
  for (let index = 0; index < words.length; index++) {
    const word = words[index]!;
    if (valued.has(word)) index++;
    else if (!word.startsWith("-") || word === "-") kept.push(word);
  }
  return kept;
}

function option(words: readonly string[], name: string): string | null {
  const at = words.indexOf(name);
  if (at >= 0) return words[at + 1] ?? null;
  return words.find((word) => word.startsWith(`${name}=`))?.slice(name.length + 1) ?? null;
}

type Tense = "doing" | "done" | "failed";

function phrase(words: readonly string[], told: Told | undefined, tense: Tense): string | null {
  const [command, ...rest] = words;
  const [first, second] = operands(rest);
  const verb = (doing: string, done: string, base: string) => (tense === "doing" ? doing : tense === "done" ? done : `could not ${base}`);
  const element = elementName(told?.element ?? null, first);
  const page = told?.address ? ` ${shortAddress(told.address)}` : " the page";
  switch (command) {
    case "open":
      return `${verb("opening", "opened", "open")} ${shortAddress(told?.address ?? first ?? "a page")}`;
    case "tabs":
      return verb("looking at the tabs", "looked at the tabs", "look at the tabs");
    case "use":
      return `${verb("going", "went", "go")} to tab ${first ?? "another"}`;
    case "close":
      return `${verb("closing", "closed", "close")} ${first ? `tab ${first}` : "its tab"}`;
    case "status":
      return verb("checking the page", "checked the page", "check the page");
    case "snapshot":
      return verb("reading the page", "read the page", "read the page");
    case "screenshot":
      return verb("taking a screenshot", "screenshot", "take a screenshot");
    case "click":
      return `${verb("clicking", "clicked", "click")} ${element}`;
    case "hover":
      return `${verb("pointing at", "pointed at", "point at")} ${element}`;
    case "type":
      return `${verb("typing into", "typed into", "type into")} ${element}`;
    case "press":
      return `${verb("pressing", "pressed", "press")} ${first ?? "a key"}`;
    case "select":
      return `${verb("choosing", "chose", "choose")} ${second ? quoted(second) : "an option"} in ${element}`;
    case "scroll":
      return verb("scrolling", "scrolled", "scroll");
    case "wait": {
      const text = option(rest, "--text") ?? option(rest, "--gone") ?? option(rest, "--selector");
      return `${verb("waiting for", "waited for", "wait for")} ${text ? quoted(text) : "the page"}`;
    }
    case "console":
      return verb("checking the console", "checked the console", "check the console");
    case "eval":
      return verb("running a script", "ran a script", "run a script");
    case "reload":
      return `${verb("reloading", "reloaded", "reload")}${page}`;
    case "back":
    case "forward":
      return `${verb("going", "went", "go")} ${command}`;
    case "size":
      return `${verb("setting", "set", "set")} the size to ${first ?? "another"}`;
    default:
      return null;
  }
}

function read(item: CommandItem): BrowserStep | null {
  const commands = browserCommands(item.command);
  if (!commands) return null;
  const { told, rest } = readBlocks(item.output ?? "");
  const running = item.status === "pending";
  const failed = item.status === "failed" || (item.exit_code ?? 0) !== 0;
  // The outcomes stand in the order of the commands, up to the one that failed.
  const done = failed ? Math.min(told.length, commands.length - 1) : commands.length;
  const parts = commands.slice(0, done + 1).map((words, index) =>
    phrase(words, told[index], index < done ? (running && index === commands.length - 1 ? "doing" : "done") : "failed"),
  );
  if (parts.some((part) => part === null)) return null;
  const said = failed ? (/^qcc: (.+)$/m.exec(rest)?.[1] ?? null) : null;
  const failure = said?.replace(FAILED_TAB, "") ?? null;
  const tabs = new Set([...rest.matchAll(TAB)].filter(([line]) => line.includes(" of ")).map((match) => match[1]!));
  const failedIn = FAILED_TAB.exec(said ?? "")?.[1];
  if (failedIn) tabs.add(failedIn);
  // Going to a tab or closing one names it already.
  const named = commands.length === 1 && ["tabs", "use", "close"].includes(commands[0]![0]!);
  const [tab = null] = tabs.size === 1 && !named ? tabs : [];
  return { tab, text: parts.join(", "), failure, pictures: [...rest.matchAll(PICTURE)].map((match) => match[1]!) };
}

/** Items are replaced, never changed. */
const steps = new WeakMap<Item, BrowserStep | null>();

/** Null for anything but a command line about the thread's pages. */
export function browserStep(item: Item): BrowserStep | null {
  if (item.type !== "command") return null;
  const known = steps.get(item);
  if (known !== undefined) return known;
  const step = read(item);
  steps.set(item, step);
  return step;
}
