import { useState } from "react";

import type { Thread } from "../../api/protocol.gen";
import { environmentsOf } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from "@/components/ui/sheet";

export function IsolateDialog({ thread, close }: { thread: Thread; close: () => void }) {
  const plugins = useApp((state) => state.allPlugins);
  const environment = environmentsOf(plugins)[0];
  const [carry, setCarry] = useState(true);
  const [working, setWorking] = useState(false);
  const move = async () => {
    if (!environment) return;
    setWorking(true);
    const done = await store().isolate(thread.id, environment.id, carry);
    setWorking(false);
    if (done) close();
  };
  return (
    <Sheet open onOpenChange={(open) => !open && close()}>
      <SheetContent className="sm:max-w-lg">
        <SheetHeader>
          <SheetTitle>Move into a worktree</SheetTitle>
          <SheetDescription>
            The thread goes on in a git worktree of its own, on a new branch from the current commit of {thread.cwd}.
            Its agent starts a new session there and is told the conversation so far. Your checkout is free again.
          </SheetDescription>
        </SheetHeader>
        <label className="flex items-start gap-2.5 text-sm">
          <Checkbox checked={carry} onCheckedChange={(checked) => setCarry(checked)} className="mt-0.5" />
          <span>
            Take the uncommitted changes along
            <span className="block text-compact text-muted-foreground">
              All of them, new files included, also any you made yourself: they leave this directory and continue in
              the worktree. Unchecked, the worktree starts clean and the changes stay here.
            </span>
          </span>
        </label>
        <SheetFooter>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button disabled={working || !environment} onClick={() => void move()}>
            {working ? "Moving…" : "Move"}
          </Button>
        </SheetFooter>
      </SheetContent>
    </Sheet>
  );
}
