/** An SVG document of the code, black on white, with the margin scanners need. */
export async function qrSvg(text: string): Promise<string> {
  // Loaded only when a phone is being paired.
  const { renderSVG } = await import("uqr");
  return renderSVG(text, { border: 4, blackColor: "#000", whiteColor: "#fff" });
}
