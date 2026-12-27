// The colors and the font of a terminal, from the tokens of the theme.

import type { ITheme } from "@xterm/xterm";

import type { TerminalColors } from "../../api/protocol.gen";

export const DARK = "(prefers-color-scheme: dark)";

const NAMES = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;
const ANSI = [...NAMES, ...NAMES.map((name) => `bright-${name}` as const)];

export type Look = { theme: ITheme; colors: TerminalColors; search: { found: string; current: string } };

/** Any color CSS knows as `#rrggbb`, over `under` where it lets that through. */
function painter(): (color: string, under?: string) => string {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true })!;
  const probe = document.createElement("span");
  document.body.append(probe);
  return (color, under) => {
    for (const each of under === undefined ? [color] : [under, color]) {
      probe.style.color = "";
      probe.style.color = each;
      context.fillStyle = getComputedStyle(probe).color;
      context.fillRect(0, 0, 1, 1);
    }
    const [r = 0, g = 0, b = 0] = context.getImageData(0, 0, 1, 1).data;
    return `#${[r, g, b].map((each) => each.toString(16).padStart(2, "0")).join("")}`;
  };
}

let known: { dark: boolean; look: Look } | null = null;

export function currentLook(): Look {
  const dark = matchMedia(DARK).matches;
  if (known?.dark === dark) return known.look;
  const hex = painter();
  const background = hex("var(--card)");
  const over = (color: string) => hex(color, "var(--card)");
  const ansi = ANSI.map((name) => hex(`var(--ansi-${name})`));
  const colors: TerminalColors = { dark, foreground: hex("var(--text)"), background, cursor: hex("var(--brand)"), ansi };
  const theme: ITheme = {
    foreground: colors.foreground,
    background,
    cursor: colors.cursor,
    cursorAccent: background,
    overviewRulerBorder: background,
    selectionBackground: over("color-mix(in srgb, var(--brand) 35%, transparent)"),
    selectionInactiveBackground: over("color-mix(in srgb, var(--brand) 20%, transparent)"),
    scrollbarSliderBackground: over("color-mix(in srgb, var(--text) 15%, transparent)"),
    scrollbarSliderHoverBackground: over("color-mix(in srgb, var(--text) 25%, transparent)"),
    scrollbarSliderActiveBackground: over("color-mix(in srgb, var(--text) 35%, transparent)"),
  };
  for (const [at, name] of ANSI.entries()) {
    const key = name.startsWith("bright-") ? `bright${name[7]!.toUpperCase()}${name.slice(8)}` : name;
    (theme as Record<string, string>)[key] = ansi[at]!;
  }
  const search = {
    found: over("color-mix(in srgb, var(--yellow) 35%, transparent)"),
    current: over("color-mix(in srgb, var(--orange) 60%, transparent)"),
  };
  known = { dark, look: { theme, colors, search } };
  return known.look;
}

/**
 * Where the icons of prompts and file lists may come from. They are private characters, for which
 * Chromium looks through the named fonts only.
 */
const ICONS = [
  "Symbols Nerd Font Mono",
  "Symbols Nerd Font",
  ...["JetBrainsMono", "FiraCode", "Hack", "CaskaydiaCove", "MesloLGS", "Iosevka"].flatMap((name) => [
    `${name} Nerd Font Mono`,
    `${name} Nerd Font`,
  ]),
  "MesloLGS NF",
];

/** The font as it is on the element: xterm.js measures it itself and knows no CSS variables. */
export function fontOf(element: HTMLElement): { fontFamily: string; fontSize: number } {
  const { fontFamily, fontSize } = getComputedStyle(element);
  return { fontFamily: [fontFamily, ...ICONS.map((name) => `"${name}"`)].join(", "), fontSize: parseFloat(fontSize) };
}
