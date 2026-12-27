import type { Terminal } from "../../api/protocol.gen";
import { terminalName } from "../../state/terminals";
import { closeTerminal, showTerminal } from "./live";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";

/** Its tab was closed with a program in it. */
export function EndDialog({ terminal, close }: { terminal: Terminal; close: () => void }) {
  const keep = () => {
    close();
    showTerminal(terminal);
  };
  const end = () => {
    close();
    closeTerminal(terminal.id);
  };
  return (
    <AlertDialog open onOpenChange={(open) => !open && keep()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>End what runs in {terminalName(terminal)}?</AlertDialogTitle>
          <AlertDialogDescription>
            {terminal.running} is still running there. To keep it out of sight, hide the side panel instead (Ctrl+B).
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep it</AlertDialogCancel>
          <AlertDialogAction variant="destructive" onClick={end}>
            End it
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
