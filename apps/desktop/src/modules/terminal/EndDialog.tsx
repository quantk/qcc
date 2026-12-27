import { terminalName } from "../../state/terminals";
import { type ClosedTerminal, closeTerminal, keepTerminal } from "./live";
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

/** Their tabs were closed with programs in them. */
export function EndDialog({ closed, close }: { closed: readonly ClosedTerminal[]; close: () => void }) {
  const one = closed.length === 1;
  const keep = () => {
    close();
    // From the right, so that each finds the one it stood before.
    for (const each of closed.toReversed()) keepTerminal(each);
  };
  const end = () => {
    close();
    for (const { terminal } of closed) closeTerminal(terminal.id);
  };
  return (
    <AlertDialog open onOpenChange={(open) => !open && keep()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>End what runs in {closed.map(({ terminal }) => terminalName(terminal)).join(", ")}?</AlertDialogTitle>
          <AlertDialogDescription>
            {closed.map(({ terminal }) => terminal.running).join(", ")} {one ? "is" : "are"} still running there. To keep {one ? "it" : "them"} out of sight, hide the side panel instead (Ctrl+B).
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep {one ? "it" : "them"}</AlertDialogCancel>
          <AlertDialogAction variant="destructive" onClick={end}>
            End {one ? "it" : "them"}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
