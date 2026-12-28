import { PanelRightIcon } from "lucide-react";

import { store } from "../../state/store";
import { Button } from "@/components/ui/button";

export function PanelToggle({ open, expanded = false }: { open: boolean; expanded?: boolean }) {
  return (
    <Button
      variant={open ? "secondary" : "ghost"}
      size="icon-sm"
      aria-pressed={open}
      title={expanded ? "Show the chat beside (Ctrl+B)" : open ? "Hide the side panel (Ctrl+B)" : "Show the side panel (Ctrl+B)"}
      onClick={store().toggleSidePanel}
    >
      <PanelRightIcon />
    </Button>
  );
}
