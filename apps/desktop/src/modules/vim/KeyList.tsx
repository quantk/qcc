import { useRef } from "react";

import { bindingsByContext, keysLabel } from "../../state/modeKeys";
import { type UiRegistry, useUi } from "../../ui/registry";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Kbd } from "@/components/ui/kbd";

type Line = { id: string; keys: readonly string[]; title: string };

function Section({ title, lines }: { title: string; lines: readonly Line[] }) {
  return (
    <section className="break-inside-avoid pb-5">
      <h4 className="pb-1.5 text-xs font-medium tracking-wide text-muted-foreground uppercase">{title}</h4>
      <dl className="flex flex-col gap-1 text-sm">
        {lines.map((line) => (
          <div key={line.id} className="grid grid-cols-[7.5rem_minmax(0,1fr)] items-baseline gap-3">
            <dt className="flex flex-wrap gap-1">
              {line.keys.map((keys) => (
                <Kbd key={keys} className="font-mono">
                  {keys}
                </Kbd>
              ))}
            </dt>
            <dd>{line.title}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** What modules registered, so it cannot tell of a key that is not there. */
export function KeyList() {
  const bindings = useUi((snapshot) => snapshot.modeKeys);
  const commands = useUi((snapshot) => snapshot.commands);
  const shortcuts = commands.flatMap(({ id, title, shortcut, keys = [] }) => (shortcut || keys.length > 0 ? [{ id, title, keys: [...(shortcut ? [shortcut] : []), ...keys] }] : []));
  return (
    <div className="gap-x-8 sm:columns-2">
      {bindingsByContext(bindings).map((group) => (
        <Section
          key={group.title}
          title={group.title}
          lines={group.bindings.map(({ id, title, keys }) => ({ id, title, keys: keys.map(keysLabel) }))}
        />
      ))}
      {shortcuts.length > 0 && <Section title="In both modes" lines={shortcuts} />}
    </div>
  );
}

function KeysDialog({ close }: { close: () => void }) {
  const list = useRef<HTMLDivElement>(null);
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-4xl" initialFocus={list}>
        <DialogHeader>
          <DialogTitle>Keys of NORMAL</DialogTitle>
          <DialogDescription>
            A number in front repeats a move: 5j. Esc leaves any field for NORMAL, once nothing else needs it.
          </DialogDescription>
        </DialogHeader>
        <div ref={list} tabIndex={0} aria-label="Keys" className="-mx-2 min-h-0 overflow-y-auto px-2 outline-none">
          <KeyList />
        </div>
      </DialogContent>
    </Dialog>
  );
}

export const showKeys = (ui: UiRegistry): void => ui.showDialog(({ close }) => <KeysDialog close={close} />);
