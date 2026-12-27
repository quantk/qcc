import { ChevronDownIcon, ChevronUpIcon, XIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";

export function FindBar(props: {
  /** Goes up each time it is asked for. */
  asked: number;
  found: { active: number; total: number };
  find: (text: string, options?: { back?: boolean; incremental?: boolean }) => void;
  close: () => void;
}) {
  const { asked, found, find, close } = props;
  const [text, setText] = useState("");
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.select(), [asked]);
  return (
    <InputGroup
      className="absolute top-2 right-4 w-72 max-w-[calc(100%-2rem)] bg-popover shadow-md dark:bg-popover"
      role="search"
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        close();
      }}
    >
      <InputGroupInput
        ref={input}
        aria-label="Find in the terminal"
        placeholder="Find in the terminal"
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          find(event.target.value, { incremental: true });
        }}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          event.preventDefault();
          // The last output is the nearest: Enter goes up from it.
          find(text, { back: !event.shiftKey });
        }}
      />
      <InputGroupAddon align="inline-end" className="gap-0.5">
        {text !== "" && (
          <span className="pr-1 text-xs font-normal tabular-nums" role="status">
            {found.total === 0 ? "No matches" : `${found.active}/${found.total}`}
          </span>
        )}
        <InputGroupButton size="icon-xs" title="Previous (Enter)" onClick={() => find(text, { back: true })}>
          <ChevronUpIcon />
        </InputGroupButton>
        <InputGroupButton size="icon-xs" title="Next (Shift+Enter)" onClick={() => find(text)}>
          <ChevronDownIcon />
        </InputGroupButton>
        <InputGroupButton size="icon-xs" title="Close (Esc)" onClick={close}>
          <XIcon />
        </InputGroupButton>
      </InputGroupAddon>
    </InputGroup>
  );
}
