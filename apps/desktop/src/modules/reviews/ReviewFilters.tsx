import { ListFilterIcon, XIcon } from "lucide-react";

import { type FilterGroup, type FilterId, type ReviewFilters, pickedFilters } from "../../state/reviewFilters";
import { Button } from "@/components/ui/button";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";

type Toggle = (id: FilterId, value: string) => void;

const hasEveryWord = (value: string, search: string) => {
  const text = value.toLowerCase();
  return search.toLowerCase().split(/\s+/).every((word) => text.includes(word)) ? 1 : 0;
};

/** All the filters in one list to search in. It stays open, to pick several. */
export function FilterMenu({ groups, toggle }: { groups: readonly FilterGroup[]; toggle: Toggle }) {
  if (groups.length === 0) return null;
  return (
    <Popover>
      <PopoverTrigger
        render={
          <Button variant="outline" title="Show only some of the reviews">
            <ListFilterIcon />
            Filter
          </Button>
        }
      />
      <PopoverContent align="end" className="w-72 p-0">
        <Command filter={hasEveryWord}>
          <CommandInput placeholder="Author, repository, checks…" aria-label="Find a filter" />
          {/* A click leaves the focus in the field, to go on typing. */}
          <CommandList className="max-h-[min(26rem,60vh)]" onMouseDown={(event) => event.preventDefault()}>
            <CommandEmpty>No such filter here.</CommandEmpty>
            {groups.map(({ id, title, choices }) => (
              <CommandGroup key={id} heading={title}>
                {choices.map(({ value, label, count, picked }) => (
                  <CommandItem
                    key={value}
                    value={`${title} ${label}`}
                    className="narrow:min-h-touch"
                    data-checked={picked}
                    aria-checked={picked}
                    onSelect={() => toggle(id, value)}
                  >
                    <span className="min-w-0 flex-1 truncate" title={label}>
                      {label}
                    </span>
                    <span className="flex-none text-count text-muted-foreground tabular-nums">{count}</span>
                  </CommandItem>
                ))}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

/** What is picked, each to be taken off by a click, and how many reviews that hides. */
export function PickedFilters({
  filters,
  hidden,
  toggle,
  clear,
}: {
  filters: ReviewFilters;
  hidden: number;
  toggle: Toggle;
  clear: () => void;
}) {
  const picked = pickedFilters(filters);
  if (picked.length === 0) return null;
  return (
    <div role="group" aria-label="Filters that are on" className="flex flex-none flex-wrap items-center gap-1.5 px-6 pb-3 narrow:gap-2 narrow:px-gutter">
      {picked.map(({ id, value, title, text }) => (
        <Button
          key={`${id} ${value}`}
          variant="secondary"
          size="xs"
          className="max-w-full min-w-0 narrow:h-8"
          title={`Take off the filter “${text}”`}
          onClick={() => toggle(id, value)}
        >
          {title && <span className="font-normal text-muted-foreground">{title}</span>}
          <span className="min-w-0 truncate">{text}</span>
          <XIcon className="text-muted-foreground" />
        </Button>
      ))}
      <Button variant="ghost" size="xs" className="text-muted-foreground narrow:h-8" onClick={clear}>
        Clear all
      </Button>
      {hidden > 0 && (
        <span className="ml-auto text-meta text-muted-foreground tabular-nums" role="status">
          {hidden} hidden
        </span>
      )}
    </div>
  );
}
