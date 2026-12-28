import { PlusIcon, XIcon } from "lucide-react";
import { useState } from "react";

import { type EnvRow, envProblem, isHiddenValue, sameVariables } from "../../state/settings";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

const nameless = (row: EnvRow) => !row.name.trim();

/**
 * Values are hidden as they often are keys. `change` is given every row as typed, rows without a name and
 * repeated names included: the editor keeps its own list, as a caller may only keep what can be saved.
 */
export function EnvEditor(props: {
  rows: EnvRow[];
  change: (rows: EnvRow[]) => void;
  addLabel?: string;
  title?: string;
  namePlaceholder?: string;
}) {
  const [own, setOwn] = useState(props.rows);
  const [added, setAdded] = useState(false);
  // Other variables than the editor holds mean they were changed from outside. Rows still without a name stay.
  const rows = sameVariables(own, props.rows)
    ? own
    : props.rows.some(nameless)
      ? props.rows
      : [...props.rows, ...own.filter(nameless)];
  if (rows !== own) setOwn(rows);
  const problem = envProblem(rows);
  const repeated = (name: string) => name.trim() !== "" && rows.filter((row) => row.name.trim() === name.trim()).length > 1;
  const change = (next: EnvRow[]) => {
    setOwn(next);
    props.change(next);
  };
  const set = (index: number, row: EnvRow) => change(rows.map((current, at) => (at === index ? row : current)));
  const keptOf = (row: EnvRow) => row.kept ?? (isHiddenValue(row.value) ? row.value : undefined);
  // Typing replaces a hidden value; taking the typed text back keeps it, rather than emptying it.
  const setValue = (index: number, row: EnvRow, typed: string) => {
    const kept = keptOf(row);
    set(index, kept === undefined ? { ...row, value: typed } : { ...row, value: typed || kept, kept });
  };
  return (
    <div className="flex flex-col gap-1.5">
      {rows.map((row, index) => (
        <div key={index} className="flex gap-1.5">
          <Input
            aria-label="Name"
            aria-invalid={repeated(row.name) || undefined}
            autoFocus={added && index === rows.length - 1 && !row.name}
            value={row.name}
            placeholder={props.namePlaceholder ?? "NAME"}
            spellCheck={false}
            className="w-2/5 font-mono text-xs"
            onChange={(event) => set(index, { ...row, name: event.target.value })}
          />
          <Input
            aria-label="Value"
            type="password"
            value={isHiddenValue(row.value) ? "" : row.value}
            placeholder={isHiddenValue(row.value) ? "Kept on the computer. Type to replace it" : "value"}
            spellCheck={false}
            className="font-mono text-xs"
            onChange={(event) => setValue(index, row, event.target.value)}
          />
          <Button type="button" variant="ghost" size="icon" aria-label={`Remove ${row.name || "the row"}`} onClick={() => change(rows.filter((_, at) => at !== index))}>
            <XIcon />
          </Button>
        </div>
      ))}
      {problem && (
        <p role="alert" className="text-xs text-destructive">
          {problem}
        </p>
      )}
      <Button
        type="button"
        variant="ghost"
        size="sm"
        className="self-start"
        onClick={() => {
          setAdded(true);
          change([...rows, { name: "", value: "" }]);
        }}
        title={props.title}
      >
        <PlusIcon /> {props.addLabel ?? "Add variable"}
      </Button>
    </div>
  );
}

