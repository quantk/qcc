/** Whether two values read the same, as what comes from the daemon does again and again. For plain data without cycles. */
export function readsSame(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null || Array.isArray(a) !== Array.isArray(b)) return false;
  const keys = Object.keys(a);
  if (keys.length !== Object.keys(b).length) return false;
  return keys.every((key) => Object.hasOwn(b, key) && readsSame((a as Record<string, unknown>)[key], (b as Record<string, unknown>)[key]));
}
