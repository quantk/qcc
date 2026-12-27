// The daemon's emulator answers what programs ask of a terminal: the cursor's place, its kind, its
// colors. A second answer from here would be typed into the program, and one to a snapshot would
// answer a question asked long ago. So the emulator of the window is made to answer nothing.

import type { IDisposable, IFunctionIdentifier, Terminal } from "@xterm/xterm";

const CSI: readonly IFunctionIdentifier[] = [
  { final: "c" },
  { prefix: ">", final: "c" },
  { prefix: "=", final: "c" },
  { final: "n" },
  { prefix: "?", final: "n" },
  { intermediates: "$", final: "p" },
  { prefix: "?", intermediates: "$", final: "p" },
  { prefix: ">", final: "q" },
  { prefix: "?", final: "u" },
  // Of the window: its size and its title.
  { final: "t" },
];

const DCS: readonly IFunctionIdentifier[] = [
  { intermediates: "$", final: "q" },
  { intermediates: "+", final: "q" },
];

/** The palette and the colors, which are the theme's to give and are read by the same sequences. */
const COLORS = [4, 5, 10, 11, 12, 13, 14, 17, 19, 104, 105, 110, 111, 112, 113, 114, 117, 119];
const CLIPBOARD = 52;

const FOCUS_EVENTS = 1004;

/** What is typed, without what the emulator says by itself. */
export function onlyTyped(terminal: Terminal, typed: (data: string) => void): IDisposable {
  const swallow = () => true;
  let toldToReportFocus = false;
  const disposables = [
    ...CSI.map((id) => terminal.parser.registerCsiHandler(id, swallow)),
    ...DCS.map((id) => terminal.parser.registerDcsHandler(id, swallow)),
    ...[...COLORS, CLIPBOARD].map((id) => terminal.parser.registerOscHandler(id, swallow)),
    terminal.parser.registerEscHandler({ final: "Z" }, swallow),
    // xterm.js reports the focus at once when it is asked for reports, also by a snapshot.
    terminal.parser.registerCsiHandler({ prefix: "?", final: "h" }, (params) => {
      toldToReportFocus = params.includes(FOCUS_EVENTS);
      if (toldToReportFocus) queueMicrotask(() => (toldToReportFocus = false));
      return false;
    }),
    terminal.onData((data) => {
      if (toldToReportFocus && /^\x1b\[[IO]$/.test(data)) return;
      // On a change of the theme, which the daemon tells of.
      if (/^\x1b\[\?997;[12]n$/.test(data)) return;
      typed(data);
    }),
  ];
  return { dispose: () => disposables.forEach((each) => each.dispose()) };
}
