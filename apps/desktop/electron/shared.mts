// What the main process and the window's page must agree on. No imports: both load it.

/** Of this machine: `localhost` and what stands for it. */
export function isLoopbackHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/\.$/, "");
  return host === "localhost" || host.endsWith(".localhost") || host === "[::1]" || /^127(\.\d{1,3}){3}$/.test(host);
}

/** `code` is the physical key, which a shortcut needs only on a layout without Latin letters. */
export type Keys = { key: string; code?: string; control: boolean; meta: boolean; shift: boolean; alt: boolean };

/** The physical keys where a layout may have a letter: what a US keyboard types with them, plain and with Shift. */
const US_KEYS: Readonly<Record<string, string>> = {
  Backquote: "`~",
  Minus: "-_",
  Equal: "=+",
  BracketLeft: "[{",
  BracketRight: "]}",
  Backslash: "\\|",
  Semicolon: ";:",
  Quote: "'\"",
  Comma: ",<",
  Period: ".>",
  Slash: "/?",
};

/**
 * The key a shortcut means. A letter of another script (`т`, `Ж`) stands for what a US keyboard has in
 * its place (`n`, `:`); Latin letters, accented ones too, and signs are taken as typed, so a Latin
 * layout with its own order of keys keeps it.
 */
export function latinKey(key: string, code: string | undefined, shift: boolean): string {
  if (!code || !/^\p{L}$/u.test(key) || /^\p{Script=Latin}$/u.test(key)) return key;
  const letter = /^Key([A-Z])$/.exec(code)?.[1];
  if (letter) return shift ? letter : letter.toLowerCase();
  return US_KEYS[code]?.[shift ? 1 : 0] ?? key;
}

/**
 * Keys named in a shortcut rather than typed: `+` would split it, and it and `-` share a
 * physical key with another character, so Shift is not part of them.
 */
const NAMED_KEYS: Record<string, readonly string[]> = {
  plus: ["+", "="],
  minus: ["-", "_"],
  left: ["arrowleft"],
  right: ["arrowright"],
  space: [" "],
};

/** `Ctrl+N`, `Ctrl+Shift+P`: modifiers then one key. Ctrl also matches Cmd. */
export function pressesShortcut(input: Keys, shortcut: string): boolean {
  const parts = shortcut.toLowerCase().split("+");
  const key = parts.pop() ?? "";
  const named = NAMED_KEYS[key];
  const pressed = latinKey(input.key, input.code, input.shift).toLowerCase();
  const shifted = key === "plus" || key === "minus";
  return (
    (named ? named.includes(pressed) : pressed === key) &&
    (input.control || input.meta) === parts.includes("ctrl") &&
    (shifted || input.shift === parts.includes("shift")) &&
    input.alt === parts.includes("alt")
  );
}

/** The address meant by what was typed, or null: `localhost:5173`, `:5173`, `example.com/a`. */
export function toAddress(typed: string): string | null {
  const text = typed.trim();
  if (text === "" || /\s/.test(text)) return null;
  if (text === "about:blank") return text;
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(text)) {
    return /^https?:/i.test(text) && URL.canParse(text) ? new URL(text).href : null;
  }
  const bare = /^:\d/.test(text) ? `localhost${text}` : text;
  // `javascript:…` and the like: a scheme, not a host with a port.
  if (/^[a-z][a-z0-9+.-]*:(?!\d)/i.test(bare)) return null;
  if (!URL.canParse(`http://${bare}`)) return null;
  const { hostname } = new URL(`http://${bare}`);
  const loopback = isLoopbackHost(hostname);
  if (!loopback && !hostname.includes(".") && !hostname.startsWith("[")) return null;
  return new URL(`${loopback ? "http" : "https"}://${bare}`).href;
}

/**
 * Whether two addresses are of one page: the fragment and a slash at the end do not count. A fragment
 * that is a route of its own (`#/invoices`, `#!/invoices`) does, as it says which page of an app it is.
 */
export function sameAddress(a: string, b: string): boolean {
  const plain = (address: string): string => {
    if (!URL.canParse(address)) return address;
    const { protocol, username, host, pathname, search, hash } = new URL(address);
    const route = /^#!?\//.test(hash) ? hash.replace(/\/$/, "") : "";
    return JSON.stringify([protocol, username, host, pathname.replace(/\/$/, ""), search, /^#!?$/.test(route) ? "" : route]);
  };
  return plain(a) === plain(b);
}

/** The profile everyone has: each project keeps cookies of its own. */
export const EACH_PROJECT = "project";

export type Choices = {
  default: string;
  /** By the thread's project, or the folder of threads without one. */
  projects: Readonly<Record<string, string>>;
  threads: Readonly<Record<string, string>>;
};

/** The profile a thread's page uses: its own, else the project's, else the default one. */
export function chosenProfile(choices: Choices, thread: string | null, project: string): string {
  return (thread !== null && choices.threads[thread]) || choices.projects[project] || choices.default;
}

/** Names one set of cookies: a named profile's, or those of a project. No project is called `own:…`. */
export function cookieJar(profile: string, project: string): string {
  return profile === EACH_PROJECT ? project : `own:${profile}`;
}

/**
 * Whether the line under a page the user has may go: nothing of the agent's waits for it, and nothing
 * is written there. Only the window can tell, as the text lives there.
 */
export const holdsNothing = (agent: { dismissible: boolean }, note: string): boolean => agent.dismissible && note.trim() === "";

/** The first line of what qcc says in the message of a Hand back, which the timeline knows it by. */
export const HANDED_BACK = "Page handed back";

/** The page's address as the agent may be told it, before and after the user had the page. */
export type Moved = { was: string; now: string } | "unshown" | null;

/**
 * The message the user's Hand back sends for a tab; `here`: the one the agent is on. What qcc says is a quote and the user's own words stand
 * under a rule, as in a message with cards, so neither the agent nor the timeline takes one for the
 * other.
 */
export function handBackMessage(tab: string, here: boolean, note: string, moved: Moved): string {
  const said = [
    HANDED_BACK,
    `Tab ${tab} beside this thread is yours again.${here ? "" : ` You are on another now: \`qcc browser use ${tab}\` goes there.`} Refs from before are stale: take a new \`qcc browser snapshot\` before you act.`,
    ...(moved === null ? [] : [moved === "unshown" ? "Its address changed meanwhile." : `Address: was ${moved.was}, now ${moved.now}`]),
    ...(note === "" ? [] : ["What the user says about it is under the line below."]),
  ];
  const quote = said.map((line) => `> ${line}`).join("\n");
  return note === "" ? quote : `${quote}\n\n---\n\n${note}`;
}
