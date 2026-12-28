export const VOICE_SECTION = "voice";

/** For buttons beside a text field: a click leaves the caret, where the spoken text goes, as it is. */
export function keepFocus(event: { preventDefault: () => void }): void {
  event.preventDefault();
}
