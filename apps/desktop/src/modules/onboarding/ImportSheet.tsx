import { FolderPicker } from "./FolderPicker";
import { useFolders } from "./useFolders";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from "@/components/ui/sheet";

export function ImportSheet({ close }: { close: () => void }) {
  const folders = useFolders();
  const add = async () => {
    if (await folders.importChosen()) close();
  };
  return (
    <Sheet open onOpenChange={(open) => !open && close()}>
      <SheetContent className="sm:max-w-2xl">
        <div className="flex max-h-[75vh] min-h-0 flex-col gap-group">
          <SheetHeader>
            <SheetTitle>Import projects</SheetTitle>
            <SheetDescription>
              Folders you worked in with your agents. Only folders are added: nothing of the agents' is read further or
              changed.
            </SheetDescription>
          </SheetHeader>
          <div className="min-h-0 flex-1 overflow-y-auto p-0.5">
            <FolderPicker folders={folders} />
          </div>
          <SheetFooter>
            <Button variant="ghost" onClick={close}>
              Cancel
            </Button>
            <Button disabled={folders.count === 0 || folders.importing} onClick={() => void add()}>
              {addLabel(folders.count, folders.importing)}
            </Button>
          </SheetFooter>
        </div>
      </SheetContent>
    </Sheet>
  );
}

export function addLabel(count: number, importing: boolean): string {
  if (importing) return "Adding…";
  if (count === 0) return "Add projects";
  return count === 1 ? "Add 1 project" : `Add ${count} projects`;
}
