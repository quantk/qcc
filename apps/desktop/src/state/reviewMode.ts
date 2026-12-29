import type { PermissionMode, ProviderInfo, Settings } from "../api/protocol.gen";
import { type LevelChoice, modeLevelChoices } from "./levels";
import { MODE_ORDER, modeLabel } from "./selectors";

/** What the daemon takes where nothing is set (`ReviewSettings::mode`). */
const DEFAULT_MODE: PermissionMode = "auto";

/** The mode set for reviews and the questions asked in them. */
export function reviewMode(settings: Settings | undefined): PermissionMode {
  return settings?.reviews?.permission_mode ?? DEFAULT_MODE;
}

export function withReviewMode(settings: Settings, mode: PermissionMode): Settings {
  return { ...settings, reviews: { ...settings.reviews, permission_mode: mode === DEFAULT_MODE ? null : mode } };
}

/** What the pre-review asks for. A field emptied on the way to other words stays empty; saved so, it is `standard`. */
export function reviewPrompt(settings: Settings, standard: string): string {
  return settings.reviews?.prompt ?? standard;
}

export function withReviewPrompt(settings: Settings, prompt: string, standard: string): Settings {
  return { ...settings, reviews: { ...settings.reviews, prompt: prompt === standard ? null : prompt } };
}

export const READ_ONLY_LIMITS = "In this mode Claude Code cannot use its skills and MCP servers";

/** Every mode of qcc, whichever of them an agent has. */
export function reviewModeChoices(): LevelChoice<PermissionMode>[] {
  return modeLevelChoices(MODE_ORDER, undefined)
    .filter(({ value }) => value !== null)
    .map((choice) => (choice.value === "read-only" ? { ...choice, detail: `${choice.detail}. ${READ_ONLY_LIMITS}` } : choice));
}

/** The loosest of `supported` no looser than `mode` (mirrors the daemon's `PermissionMode::fit`). */
export function fitMode(mode: PermissionMode, supported: readonly PermissionMode[]): PermissionMode | null {
  const allowed = MODE_ORDER.slice(0, MODE_ORDER.indexOf(mode) + 1);
  return allowed.filter((candidate) => supported.includes(candidate)).at(-1) ?? null;
}

/** How a question to an agent will run: in `mode`, for the reason `note` gives, or not at all. */
export type QuestionMode = { mode: PermissionMode | null; note: string | null; problem: string | null };

export function questionMode(wanted: PermissionMode, provider: ProviderInfo | undefined): QuestionMode {
  const supported = provider?.capabilities.permission_modes ?? [];
  if (!provider || supported.length === 0) return { mode: null, note: null, problem: null };
  const mode = fitMode(wanted, supported);
  const lacks = `${provider.name} has no ${modeLabel[wanted]} mode`;
  if (!mode) {
    return { mode, note: null, problem: `${lacks} and nothing stricter. Choose another agent, or another mode in Settings → Reviews.` };
  }
  return { mode, note: mode === wanted ? null : `${lacks}, so the nearest stricter one is used`, problem: null };
}

/** What the agents without `wanted` do instead, a line for each mode they get. */
export function reviewModeNotes(wanted: PermissionMode, providers: readonly ProviderInfo[]): string[] {
  const instead = new Map<PermissionMode | null, string[]>();
  for (const provider of providers) {
    const supported = provider.capabilities.permission_modes ?? [];
    const mode = fitMode(wanted, supported);
    if (supported.length > 0 && mode !== wanted) instead.set(mode, [...(instead.get(mode) ?? []), provider.name]);
  }
  return [...instead].map(([mode, names]) =>
    mode
      ? `${names.join(", ")}: no ${modeLabel[wanted]}, so ${modeLabel[mode]} is used.`
      : `${names.join(", ")}: no ${modeLabel[wanted]} and nothing stricter, so questions are refused.`,
  );
}
