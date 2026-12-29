// Shared so that every view listing changes agrees on the letter and colour of each kind.

import type { ChangeKind } from "../../api/protocol.gen";
import { cn } from "@/lib/utils";

const MARK: Record<ChangeKind, string> = { added: "A", modified: "M", deleted: "D", untracked: "N" };

const TITLE: Record<ChangeKind, string> = {
  added: "Added",
  modified: "Modified",
  deleted: "Deleted",
  untracked: "New, not yet tracked",
};

export const changeKindColor: Record<ChangeKind, string> = {
  added: "text-(--green)",
  untracked: "text-(--green)",
  modified: "text-(--blue)",
  deleted: "text-destructive",
};

/** `from`: where the file was, if it moved. */
export function ChangeKindMark({ kind, from, className }: { kind: ChangeKind; from?: string | null; className?: string }) {
  return (
    <span className={cn("flex-none font-mono font-semibold", changeKindColor[kind], className)} title={from ? `Renamed from ${from}` : TITLE[kind]}>
      {from ? "R" : MARK[kind]}
    </span>
  );
}
