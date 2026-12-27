import { useEffect, useState } from "react";

import type { Thread, TurnFiles, TurnId } from "../../api/protocol.gen";
import { environmentsOf } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { Choice } from "../../ui/kit";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";

type Place = "same" | "environment";

function filesNote(files: TurnFiles): string {
  return files.kind === "checkpoint"
    ? `From checkpoint ${files.checkpoint.slice(0, 12)}, saved before the next turn: uncommitted changes and new files as they were then. Files git ignores are not in it.`
    : "This is the latest reply: the files as they are now, uncommitted changes and new files included, are saved and copied.";
}

export function ForkDialog(props: { thread: Thread; turnId: TurnId; close: () => void }) {
  const { thread, turnId, close } = props;
  const plugins = useApp((state) => state.allPlugins);
  const environment = environmentsOf(plugins)[0];
  // Two agents in one directory step on each other's files: a thread with a directory of
  // its own gets a fork with one too.
  const [place, setPlace] = useState<Place>(thread.environment && environment ? "environment" : "same");
  const [prompt, setPrompt] = useState("");
  const [working, setWorking] = useState(false);
  // What a fork with the files as they stood after this reply would start from.
  const [files, setFiles] = useState<TurnFiles | null>(null);
  const [restore, setRestore] = useState(false);
  useEffect(() => {
    let current = true;
    void store()
      .turnFiles(thread.id, turnId)
      .then((found) => current && setFiles(found));
    return () => {
      current = false;
    };
  }, [thread.id, turnId]);
  const restoring = restore && files !== null;
  const fork = async () => {
    setWorking(true);
    const forked = await store().fork({
      thread_id: thread.id,
      turn_id: turnId,
      environment: restoring ? files.environment : place === "environment" ? environment?.id : null,
      prompt: prompt.trim() || null,
      files: restoring,
    });
    setWorking(false);
    if (forked) close();
  };
  const options = [
    { value: "same", label: "In the same directory" },
    ...(environment ? [{ value: "environment", label: `In a new ${environment.name.toLowerCase()}` }] : []),
  ];
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Fork the thread from here</DialogTitle>
          <DialogDescription>
            A new thread goes on from this reply: its agent knows the conversation up to here and nothing after.
            This thread stays as it is, and so do its files.
          </DialogDescription>
        </DialogHeader>
        <div className="grid gap-2">
          <Label htmlFor="fork-place">Where the fork works</Label>
          <Choice
            id="fork-place"
            value={restoring ? "environment" : place}
            options={options}
            disabled={restoring}
            onChange={(value) => setPlace((value as Place | null) ?? "same")}
          />
          <p className="text-compact text-muted-foreground">
            {restoring
              ? "A worktree of its own, on a new branch from the commit the files were on then."
              : place === "environment"
              ? `A worktree of its own, on a new branch from the current commit of ${thread.cwd}. What is not committed there yet stays behind: the fork starts without it.`
              : `Right in ${thread.cwd}, beside this thread${thread.status === "active" ? ", which is working there now" : ""}: the two agents see each other's changes.`}
          </p>
        </div>
        <label className="flex items-start gap-2.5 text-sm">
          <Checkbox
            checked={restoring}
            disabled={files === null}
            onCheckedChange={(checked) => setRestore(checked)}
            className="mt-0.5"
          />
          <span>
            Restore the files as they were after this reply
            <span className="block text-compact text-muted-foreground">
              {files
                ? filesNote(files)
                : "No checkpoint holds them: the reply came before qcc saved checkpoints, or its directory is not a git checkout."}{" "}
              Only files go back: what the agent did outside them stays done.
            </span>
          </span>
        </label>
        <div className="grid gap-2">
          <Label htmlFor="fork-prompt">First message</Label>
          <Textarea
            id="fork-prompt"
            value={prompt}
            placeholder="Optional: what the fork should do"
            onChange={(event) => setPrompt(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) void fork();
            }}
          />
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button disabled={working} onClick={() => void fork()}>
            {working ? "Forking…" : "Fork"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
