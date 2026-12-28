import { HIDDEN_VALUE_PREFIX, type PermissionMode, type ProgramStatus, type ProviderId, type ProviderSettings, type Settings } from "../api/protocol.gen";

export function providerSettings(settings: Settings, provider: ProviderId): ProviderSettings {
  return settings.providers?.[provider] ?? {};
}

/** An agent left with nothing set is dropped. */
export function withProvider(settings: Settings, provider: ProviderId, patch: Partial<ProviderSettings>): Settings {
  const next: ProviderSettings = { ...providerSettings(settings, provider), ...patch };
  const providers = { ...settings.providers };
  const empty =
    !next.model &&
    !next.effort &&
    !next.permission_mode &&
    typeof next.enabled !== "boolean" &&
    Object.keys(next.env ?? {}).length === 0;
  if (empty) delete providers[provider];
  else providers[provider] = next;
  return { ...settings, providers };
}

/** `null` or empty goes back to the PATH. */
export function withProgram(settings: Settings, name: string, path: string | null): Settings {
  const programs = { ...settings.programs };
  if (path?.trim()) programs[name] = path.trim();
  else delete programs[name];
  return { ...settings, programs };
}

/**
 * Rows without a name are dropped. `kept` is what the daemon gave in place of a value it
 * hides from this device, to go back to when a value typed over it is taken back.
 */
export type EnvRow = { name: string; value: string; kept?: string };

/** Whether a value stands for one kept on the computer, which a paired device is not shown. */
export function isHiddenValue(value: string): boolean {
  return value.startsWith(HIDDEN_VALUE_PREFIX);
}

export function envRows(env: { [name: string]: string } | undefined): EnvRow[] {
  return Object.entries(env ?? {}).map(([name, value]) => ({ name, value }));
}

export function envOf(rows: readonly EnvRow[]): { [name: string]: string } {
  return Object.fromEntries(rows.filter((row) => row.name.trim()).map((row) => [row.name.trim(), row.value]));
}

/** `envOf` keeps one value of a name, so rows that repeat one must not be saved. */
export function envProblem(rows: readonly EnvRow[]): string | null {
  const names = rows.map((row) => row.name.trim()).filter(Boolean);
  const twice = names.find((name, index) => names.indexOf(name) !== index);
  return twice === undefined ? null : `${twice} is named twice`;
}

/** Whether two lists save the same variables, in any order. */
export function sameVariables(a: readonly EnvRow[], b: readonly EnvRow[]): boolean {
  const saved = (rows: readonly EnvRow[]) => JSON.stringify(Object.entries(envOf(rows)).sort(([x], [y]) => (x < y ? -1 : 1)));
  return saved(a) === saved(b);
}

export function agentSummary(own: ProviderSettings, modeLabel: (mode: PermissionMode) => string): string {
  const env = Object.keys(own.env ?? {}).length;
  const parts = [
    own.model,
    own.effort,
    own.permission_mode && modeLabel(own.permission_mode),
    env > 0 && (env === 1 ? "1 variable" : `${env} variables`),
  ].filter((part): part is string => Boolean(part));
  return parts.length > 0 ? parts.join(" · ") : "Agent's own defaults";
}

export function missingPrograms(programs: readonly ProgramStatus[]): string[] {
  return programs.filter((program) => !program.path).map((program) => program.name);
}

type Json = unknown;

const isObject = (value: Json): value is Record<string, Json> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The daemon leaves out what is not set, so a null or an empty map says the same as nothing. */
function isUnset(value: Json): boolean {
  return value === undefined || value === null || (isObject(value) && Object.values(value).every(isUnset));
}

function same(a: Json, b: Json): boolean {
  if (isUnset(a) || isUnset(b)) return isUnset(a) && isUnset(b);
  if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((item, index) => same(item, b[index]));
  if (isObject(a)) return isObject(b) && [...Object.keys(a), ...Object.keys(b)].every((key) => same(a[key], b[key]));
  return a === b;
}

function rebase(base: Json, mine: Json, theirs: Json): Json {
  if (same(mine, base)) return theirs;
  if (same(theirs, base) || !isObject(mine) || !isObject(theirs)) return mine;
  const from = isObject(base) ? base : {};
  const entries = Object.keys({ ...theirs, ...mine }).map((key) => [key, rebase(from[key], mine[key], theirs[key])]);
  return Object.fromEntries(entries.filter(([, value]) => value !== undefined));
}

export function sameSettings(a: Settings, b: Settings): boolean {
  return same(a, b);
}

/**
 * A draft made from `base`, carried over to `latest`: what it changed stays, the rest is
 * as it is saved now, so saving it undoes nothing the CLI did meanwhile.
 */
export function rebaseDraft(base: Settings, draft: Settings, latest: Settings): Settings {
  return rebase(base, draft, latest) as Settings;
}
