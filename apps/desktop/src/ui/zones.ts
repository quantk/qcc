// The parts of the window the keyboard mode goes between. The shell marks them; which one has the
// keys is an attribute of the root (`data-key-zone`), set by `modules/vim` while the mode is on.

import type { Zone } from "../state/keyMode";

const FRAME = "after:pointer-events-none after:absolute after:inset-x-0 after:top-0 after:z-30 after:hidden after:h-0.5 after:bg-primary";

/** A line along the top of the zone that has the keys. */
export const ZONE_FRAME: Readonly<Record<Zone, string>> = {
  list: `${FRAME} in-data-[key-zone=list]:after:block`,
  // Positioned only for the line, not to become what the screens inside are placed by.
  main: `${FRAME} in-data-[key-zone=main]:relative in-data-[key-zone=main]:after:block`,
  panel: `${FRAME} in-data-[key-zone=panel]:after:block`,
};
