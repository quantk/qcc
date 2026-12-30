// Reads enough of a shell command line to tell which programs it runs and whether its exit
// code speaks for each of them. It never runs anything, and where it cannot be sure it says so.

/** What follows a command: the operator before the next one, "" after the last. */
export type ShellOperator = "&&" | "||" | "|" | ";" | "&" | "";

export type ShellCommand = {
  /** Unquoted, without redirections. */
  words: readonly string[];
  next: ShellOperator;
};

export type ShellScript = {
  commands: readonly ShellCommand[];
  /** Groups, loops and the like: which commands ran, and whose exit code came out, is unknown. */
  opaque: boolean;
  /** What is inside each `$(…)` and pair of backticks, without those in one another. */
  substitutions: readonly string[];
};

const OPAQUE_WORDS = new Set([
  "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "function", "select",
  "{", "}", "!", "trap", "exit", "return",
]);

/** The end of the heredoc bodies that start at `from`, one per delimiter, in order. */
function skipHeredocs(text: string, from: number, delimiters: readonly string[]): number {
  let at = from;
  for (const delimiter of delimiters) {
    for (;;) {
      if (at >= text.length) return at;
      const end = text.indexOf("\n", at);
      const line = text.slice(at, end < 0 ? text.length : end);
      at = end < 0 ? text.length : end + 1;
      if (line.replace(/^\t+/, "") === delimiter) break;
    }
  }
  return at;
}

const HEREDOC = /^<<-?[ \t]*\\?(['"]?)([A-Za-z_][\w.-]*)\1/;

/** The index past the `)` closing the substitution opened just before `from`. */
function skipSubstitution(text: string, from: number): number {
  let at = from;
  let depth = 1;
  let heredocs: string[] = [];
  while (at < text.length) {
    const char = text[at]!;
    if (char === "\\") at += 2;
    else if (char === "'") at = closing(text, at + 1, "'");
    else if (char === '"') at = skipDouble(text, at + 1);
    else if (char === "<" && HEREDOC.test(text.slice(at, at + 200))) {
      const match = HEREDOC.exec(text.slice(at, at + 200))!;
      heredocs.push(match[2]!);
      at += match[0].length;
    } else if (char === "\n" && heredocs.length > 0) {
      at = skipHeredocs(text, at + 1, heredocs);
      heredocs = [];
    } else {
      if (char === "(") depth++;
      if (char === ")" && --depth === 0) return at + 1;
      at++;
    }
  }
  return at;
}

function closing(text: string, from: number, quote: string): number {
  const end = text.indexOf(quote, from);
  return end < 0 ? text.length : end + 1;
}

/** The index past the `"` closing the string whose inside starts at `from`. */
function skipDouble(text: string, from: number): number {
  let at = from;
  while (at < text.length) {
    const char = text[at]!;
    if (char === "\\") at += 2;
    else if (char === "$" && text[at + 1] === "(") at = skipSubstitution(text, at + 2);
    else if (char === '"') return at + 1;
    else at++;
  }
  return at;
}

/** The insides of the substitutions in a string in double quotes. */
function substitutionsIn(quoted: string): string[] {
  const found: string[] = [];
  let at = 0;
  while (at < quoted.length) {
    if (quoted[at] === "\\") at += 2;
    else if (quoted[at] === "$" && quoted[at + 1] === "(") {
      const end = skipSubstitution(quoted, at + 2);
      found.push(quoted.slice(at + 2, end - 1));
      at = end;
    } else if (quoted[at] === "`") {
      const end = closing(quoted, at + 1, "`");
      found.push(quoted.slice(at + 1, end - 1));
      at = end;
    } else at++;
  }
  return found;
}

export function parseShell(text: string): ShellScript {
  const commands: { words: string[]; next: ShellOperator }[] = [];
  const substitutions: string[] = [];
  let words: string[] = [];
  let word: string | null = null;
  let opaque = false;
  let heredocs: string[] = [];
  // The next word is a redirection's target, not an argument.
  let target = false;

  const endWord = () => {
    if (word === null) return;
    if (target) target = false;
    else words.push(word);
    word = null;
  };
  const endCommand = (operator: ShellOperator) => {
    endWord();
    target = false;
    if (words.length > 0) {
      if (OPAQUE_WORDS.has(words[0]!) || (words[0] === "set" && words.includes("+e"))) opaque = true;
      commands.push({ words, next: operator });
      words = [];
    } else if (operator !== ";" && commands.length > 0 && commands.at(-1)!.next === ";") {
      commands.at(-1)!.next = operator;
    }
  };
  const add = (part: string) => {
    word = (word ?? "") + part;
  };

  let at = 0;
  while (at < text.length) {
    const char = text[at]!;
    const next = text[at + 1];
    if (char === "\\") {
      if (next !== "\n") add(next ?? "");
      at += 2;
    } else if (char === "'") {
      const end = closing(text, at + 1, "'");
      add(text.slice(at + 1, end - 1));
      at = end;
    } else if (char === '"') {
      const end = skipDouble(text, at + 1);
      substitutions.push(...substitutionsIn(text.slice(at + 1, end - 1)));
      add(text.slice(at + 1, end - 1).replace(/\\(["\\$`])/g, "$1"));
      at = end;
    } else if (char === "$" && next === "(") {
      const end = skipSubstitution(text, at + 2);
      substitutions.push(text.slice(at + 2, end - 1));
      add(text.slice(at, end));
      at = end;
    } else if (char === "`") {
      const end = closing(text, at + 1, "`");
      substitutions.push(text.slice(at + 1, end - 1));
      add(text.slice(at, end));
      at = end;
    } else if (char === "#" && word === null) {
      const end = text.indexOf("\n", at);
      at = end < 0 ? text.length : end;
    } else if (char === " " || char === "\t" || char === "\r") {
      endWord();
      at++;
    } else if (char === "\n") {
      endCommand(";");
      at = heredocs.length > 0 ? skipHeredocs(text, at + 1, heredocs) : at + 1;
      heredocs = [];
    } else if (char === "<" && next === "<" && text[at + 2] !== "<" && HEREDOC.test(text.slice(at, at + 200))) {
      const match = HEREDOC.exec(text.slice(at, at + 200))!;
      endWord();
      heredocs.push(match[2]!);
      at += match[0].length;
    } else if (char === ">" || char === "<" || (char === "&" && next === ">")) {
      // A number right before the arrow names the descriptor.
      if (word !== null && /^\d+$/.test(word)) word = null;
      endWord();
      const arrow = /^(&>>|&>|>>|>&|>\||<<<|<&|<>|>|<)/.exec(text.slice(at, at + 3))![0];
      target = true;
      at += arrow.length;
    } else if (char === "&" && next === "&") {
      endCommand("&&");
      at += 2;
    } else if (char === "|" && next === "|") {
      endCommand("||");
      at += 2;
    } else if (char === "|") {
      endCommand("|");
      at += next === "&" ? 2 : 1;
    } else if (char === "&") {
      endCommand("&");
      at++;
    } else if (char === ";") {
      endCommand(";");
      at++;
    } else if (char === "(" || char === ")") {
      opaque = true;
      endWord();
      at++;
    } else {
      add(char);
      at++;
    }
  }
  endCommand("");
  const last = commands.at(-1);
  if (last && last.next === ";") last.next = "";
  return { commands, opaque, substitutions };
}

const SHELLS = /^(?:.*\/)?(?:ba|z|da)?sh$/;
const ASSIGNMENT = /^[A-Za-z_]\w*=/;

export function programName(word: string): string {
  return word.slice(word.lastIndexOf("/") + 1);
}

/**
 * The words of the program a command really runs, past `env`, `timeout`, `nix develop -c` and
 * the like; `script` instead when it hands a whole line to another shell.
 */
export function unwrap(words: readonly string[]): { words: readonly string[] } | { script: string } {
  let rest = words;
  for (;;) {
    while (rest.length > 0 && ASSIGNMENT.test(rest[0]!)) rest = rest.slice(1);
    const [first, ...args] = rest;
    if (first === undefined) return { words: rest };
    const name = programName(first);
    if (SHELLS.test(first)) {
      const flag = args.findIndex((arg) => /^-[a-z]*c[a-z]*$/.test(arg));
      const script = flag < 0 ? undefined : args[flag + 1];
      return script === undefined ? { words: rest } : { script };
    }
    if (name === "time" || name === "nohup" || name === "xvfb-run" || name === "env" || name === "command") {
      let skip = 0;
      while (args[skip]?.startsWith("-")) skip++;
      rest = args.slice(skip);
    } else if (name === "nice" || name === "timeout") {
      let skip = 0;
      while (args[skip]?.startsWith("-")) skip += /^-[nks]$/.test(args[skip]!) ? 2 : 1;
      rest = args.slice(name === "timeout" ? skip + 1 : skip);
    } else if (name === "direnv" && args[0] === "exec") {
      rest = args.slice(2);
    } else if (name === "nix" || name === "nix-shell") {
      const flag = args.findIndex((arg) => arg === "-c" || arg === "--command" || arg === "--run");
      if (flag < 0) return { words: rest };
      if (args[flag] === "--run" || name === "nix-shell") {
        const script = args[flag + 1];
        return script === undefined ? { words: rest } : { script };
      }
      rest = args.slice(flag + 1);
    } else {
      return { words: rest };
    }
  }
}

/** A command on one line, as the user would type it: some agents hand each one to a shell of their own. */
export function commandLabel(command: string): string {
  const { commands, opaque } = parseShell(command);
  const [only] = commands;
  const inner = !opaque && commands.length === 1 && SHELLS.test(only!.words[0] ?? "") ? unwrap(only!.words) : null;
  const line = inner && "script" in inner ? inner.script : command;
  return line.trim().split("\n")[0]!.trim();
}

export type Step = {
  words: readonly string[];
  /** Exit code 0 of the whole line means this command ran and succeeded. */
  provenBySuccess: boolean;
};

/** Every program the line runs, those of nested shells included. */
export function shellSteps(text: string, depth = 0): { steps: readonly Step[]; opaque: boolean } {
  const { commands, opaque } = parseShell(text);
  const steps: Step[] = [];
  let unsure = opaque;
  // `a || b` leaves it open whether what follows ran.
  const alternative = commands.findIndex((command) => command.next === "||");
  commands.forEach((command, index) => {
    const proven =
      !unsure &&
      (alternative < 0 || index < alternative) &&
      commands.slice(index).every((after) => after.next === "&&" || after.next === "");
    const inner = unwrap(command.words);
    if ("words" in inner) {
      steps.push({ words: inner.words, provenBySuccess: proven });
      return;
    }
    if (depth >= 3) {
      unsure = true;
      return;
    }
    const nested = shellSteps(inner.script, depth + 1);
    unsure ||= nested.opaque;
    for (const step of nested.steps) steps.push({ ...step, provenBySuccess: proven && step.provenBySuccess });
  });
  return { steps: unsure ? steps.map((step) => ({ ...step, provenBySuccess: false })) : steps, opaque: unsure };
}

/**
 * The words of every program the line may start, those of nested shells, substitutions, loops and
 * functions included. What a line only has as text, in quotes or a heredoc, is no program of it.
 */
export function startedPrograms(text: string, depth = 0): (readonly string[])[] {
  if (depth > 3) return [];
  const { commands, substitutions } = parseShell(text);
  const found = substitutions.flatMap((inner) => startedPrograms(inner, depth + 1));
  for (const { words } of commands) {
    // `name() { …`: the brackets are no words.
    const body = words[1] === "{" ? 2 : 0;
    const start = words.findIndex((word, index) => index >= body && !OPAQUE_WORDS.has(word));
    const inner = unwrap(start < 0 ? [] : words.slice(start));
    if ("script" in inner) found.push(...startedPrograms(inner.script, depth + 1));
    else if (inner.words.length > 0) found.push(inner.words);
  }
  return found;
}
