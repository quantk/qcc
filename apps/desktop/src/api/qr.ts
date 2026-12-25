// Drawn by the backend, which has a QR encoder already; the webview gets an SVG.
import { invoke } from "./invoke";

/** An SVG document of the code, black on white. */
export function qrSvg(text: string): Promise<string> {
  return invoke("qr_svg", { text });
}
