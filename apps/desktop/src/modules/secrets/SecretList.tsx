// Pieces shared by the settings section and a project's Secrets tab. Their dialogs are drawn in
// place rather than through `ui.showDialog`, whose single slot holds the project dialog.

import { PencilIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { type ReactNode, useState } from "react";

import type { SecretInfo, SecretScope } from "../../api/protocol.gen";
import { store } from "../../state/store";
import { cardClass } from "../../ui/kit/Card";
import { EmptyLine } from "../../ui/kit/EmptyState";
import { relativeTime } from "../../util/format";
import { useNow } from "../../util/useNow";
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
import { Button } from "@/components/ui/button";
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemTitle } from "@/components/ui/item";
import { SecretDialog } from "./SecretDialog";

/** Secrets with a new-value and a delete button each; `note` adds to "Set … ago". */
export function SecretList(props: { secrets: readonly SecretInfo[]; empty: string; note?: (secret: SecretInfo) => ReactNode }) {
  const now = useNow(60_000);
  if (props.secrets.length === 0) return <EmptyLine>{props.empty}</EmptyLine>;
  return (
    <ItemGroup className="gap-1.5">
      {props.secrets.map((secret) => {
        const note = props.note?.(secret);
        return (
          <Item key={secret.name} variant="outline" size="sm" className={cardClass}>
            <ItemContent className="min-w-0">
              <ItemTitle className="font-mono">{secret.name}</ItemTitle>
              <ItemDescription>
                Set {ago(secret.updated_at, now)}
                {note && <> · {note}</>}
              </ItemDescription>
            </ItemContent>
            <ItemActions>
              <NewValue secret={secret} />
              <DeleteSecret secret={secret} />
            </ItemActions>
          </Item>
        );
      })}
    </ItemGroup>
  );
}

export function AddSecret(props: { scope: SecretScope }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)}>
        <PlusIcon /> Add
      </Button>
      {open && <SecretDialog close={() => setOpen(false)} scope={props.scope} />}
    </>
  );
}

export function NewValue(props: { secret: SecretInfo }) {
  const { secret } = props;
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="icon-sm" variant="ghost" aria-label={`New value of ${secret.name}`} title="New value" onClick={() => setOpen(true)}>
        <PencilIcon />
      </Button>
      {open && <SecretDialog close={() => setOpen(false)} existing={{ name: secret.name, scope: secret.scope }} />}
    </>
  );
}

export function DeleteSecret(props: { secret: SecretInfo }) {
  const { secret } = props;
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="icon-sm" variant="ghost" aria-label={`Delete ${secret.name}`} title="Delete" onClick={() => setOpen(true)}>
        <Trash2Icon />
      </Button>
      <AlertDialog open={open} onOpenChange={setOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete {secret.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              The value is deleted from the store. Commands that use it will fail until it is set again.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => void store().deleteSecret(secret.name, secret.scope)}>
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

function ago(ts: number, now: number): string {
  const when = relativeTime(ts, now);
  return when === "now" ? "just now" : /^\d/.test(when) ? `${when} ago` : `on ${when}`;
}
