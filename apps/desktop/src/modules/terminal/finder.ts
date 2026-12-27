import { SearchAddon } from "@xterm/addon-search";
import type { IMarker, Terminal } from "@xterm/xterm";

/**
 * The search of xterm.js, with a way around a bug of 6.1.0-beta.340: it looks a decoration up by the
 * line of its marker, and the addon disposes of the marker, which has no line then, while the
 * decoration is still in the list. The lookups that follow go astray, and some matches stay painted.
 * So markers are let go only after the list was cleaned, which the next decoration does.
 */
export class Finder extends SearchAddon {
  override activate(terminal: Terminal): void {
    const spent: (() => void)[] = [];
    super.activate(
      Object.create(terminal, {
        registerMarker: {
          value: (offset?: number): IMarker => {
            const marker = terminal.registerMarker(offset);
            const dispose = marker.dispose.bind(marker);
            marker.dispose = () => void spent.push(dispose);
            return marker;
          },
        },
        registerDecoration: {
          value: (options: Parameters<Terminal["registerDecoration"]>[0]) => {
            const decoration = terminal.registerDecoration(options);
            for (const dispose of spent.splice(0)) dispose();
            return decoration;
          },
        },
      }) as Terminal,
    );
  }
}
