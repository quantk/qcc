import { store, useApp } from "../../state/store";
import { Group, Setting } from "../settings/parts";
import { KeyList } from "./KeyList";
import { Switch } from "@/components/ui/switch";

export function KeyboardSettings() {
  const on = useApp((state) => state.desktop.vim_mode ?? false);
  return (
    <div className="flex flex-col gap-6">
      <Setting
        title="Vim mode"
        hint="Esc in the message box turns letters into commands (NORMAL): j and k go through the blocks of the timeline, H and L between the parts of the window, i goes back to writing. Kept for this device."
      >
        <Switch
          aria-label="Vim mode"
          checked={on}
          onCheckedChange={(checked) => store().setDesktop({ vim_mode: checked || null })}
        />
      </Setting>
      <Group title="Keys">
        <div className="pt-4">
          <KeyList />
        </div>
      </Group>
    </div>
  );
}
