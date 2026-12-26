// The page's own clipboard API: the app's window grants it, a browser may refuse, which is
// reported rather than thrown.

/** Whether the clipboard took it. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}
