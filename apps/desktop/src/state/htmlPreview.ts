/**
 * The frame's sandbox. Without `allow-scripts` nothing in the page ever runs, and without
 * `allow-forms`, `allow-popups` or `allow-top-navigation` it cannot submit, open windows
 * or leave the app. `allow-same-origin` only lets the app read the page's height and stop
 * its links: with no scripts of its own, the page cannot use that origin.
 */
export const PREVIEW_SANDBOX = "allow-same-origin";

/** While text streams in, the page is redrawn at most this often; the last text at once. */
export const STREAM_INTERVAL_MS = 100;

/** How long to wait before showing new text, given when the page was last redrawn. */
export function throttleWait(lastShownAt: number | null, now: number, interval: number): number {
  if (lastShownAt === null) return 0;
  return Math.max(0, lastShownAt + interval - now);
}

export type PreviewWidth = "fit" | "mobile" | "tablet" | "desktop";

export const PREVIEW_WIDTHS: { id: PreviewWidth; label: string; px: number | null }[] = [
  { id: "fit", label: "Fit", px: null },
  { id: "mobile", label: "Mobile", px: 375 },
  { id: "tablet", label: "Tablet", px: 768 },
  { id: "desktop", label: "Desktop", px: 1280 },
];

/** A page wider than the column is shrunk to fit it rather than cut. */
export function previewScale(pagePx: number | null, columnPx: number): number {
  if (pagePx === null || columnPx <= 0 || pagePx <= columnPx) return 1;
  return columnPx / pagePx;
}

/**
 * What of a page its preview leaves out though the file asks for it: its scripts, and the
 * stylesheets it has beside it.
 */
export function leftOutOfPreview(html: string): { scripts: boolean; styles: boolean } {
  const page = new DOMParser().parseFromString(html, "text/html");
  const scripts = [...page.querySelectorAll("script")].some((script) =>
    /^(|module|(text|application)\/(java|ecma)script)$/i.test(script.getAttribute("type")?.trim() ?? ""),
  );
  const styles = [...page.querySelectorAll("link[href]")].some((link) => {
    const href = link.getAttribute("href")!.trim();
    return /(^|\s)stylesheet(\s|$)/i.test(link.getAttribute("rel") ?? "") && href !== "" && !/^([a-z][a-z0-9+.-]*:|\/\/)/i.test(href);
  });
  return { scripts, styles };
}

function languageNames(className: unknown): string[] {
  return Array.isArray(className) ? className.map(String) : String(className ?? "").split(" ");
}

export function isHtmlBlock(className: unknown): boolean {
  return languageNames(className).includes("language-html");
}

function hasMark(meta: unknown, mark: string): boolean {
  return typeof meta === "string" && meta.split(/\s+/).includes(mark);
}

/** Whether the agent marked the block ```html interactive: its scripts are to run. */
export function isInteractiveBlock(meta: unknown): boolean {
  return hasMark(meta, "interactive");
}

/**
 * How an ```html block opens. Any can be switched; a whole page (or one marked
 * ```html preview or ```html interactive) opens drawn, a snippet as code: a fragment of
 * markup in an explanation is there to be read, and alone it draws as little.
 */
export function htmlBlockOpensAsPreview(source: string, meta: unknown): boolean {
  if (hasMark(meta, "preview") || isInteractiveBlock(meta)) return true;
  return /^\s*(<!--[\s\S]*?-->\s*)*<(!doctype\s+html|html[\s>])/i.test(source);
}
