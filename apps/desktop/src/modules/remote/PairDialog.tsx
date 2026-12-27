import { useState } from "react";

import type { WebSocketApi } from "../../api/web";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";

/** For a browser without a token: the link of `qcc remote pair`, pasted. */
export function PairDialog({ api, close }: { api: WebSocketApi; close: () => void }) {
  const [text, setText] = useState("");
  const [wrong, setWrong] = useState(false);
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className="sm:max-w-md">
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault();
            if (api.pair(text)) close();
            else setWrong(true);
          }}
        >
          <DialogHeader>
            <DialogTitle>Pair this browser</DialogTitle>
            <DialogDescription>
              On the computer qcc runs on, run <code>qcc remote pair</code> and scan its code with this device's camera,
              or paste its link here.
            </DialogDescription>
          </DialogHeader>
          <Input
            aria-label="Pairing link or token"
            placeholder="http://…/#pair=…"
            value={text}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => {
              setText(event.target.value);
              setWrong(false);
            }}
          />
          {wrong && <p className="text-compact text-destructive">This is not a pairing link or token.</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={close}>
              Later
            </Button>
            <Button type="submit" disabled={!text.trim()}>
              Pair
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
