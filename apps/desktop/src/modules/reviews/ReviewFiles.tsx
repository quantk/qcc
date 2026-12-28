import { CheckIcon, ChevronRightIcon, SearchIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type { ChangedFile } from "../../api/protocol.gen";
import { type ReviewNode, linesOf, reviewTree, viewedCount } from "../../state/reviews";
import { ChangeKindMark, DiffStat, EmptyLine } from "../../ui/kit";
import { plural } from "../../util/format";
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group";
import { Progress } from "@/components/ui/progress";
import { cn } from "@/lib/utils";

const INDENT = 14;

/** The changed files as a tree, to go about the diff by and to see how much of it is left. */
export function ReviewFiles(props: {
  files: readonly ChangedFile[];
  /** The one in view. */
  current: string | null;
  viewed: ReadonlySet<string>;
  open: (path: string) => void;
}) {
  const { files, current, viewed, open } = props;
  const [query, setQuery] = useState("");
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const words = query.trim().toLowerCase();
  const tree = useMemo(
    () => reviewTree(words ? files.filter((file) => file.path.toLowerCase().includes(words)) : files),
    [files, words],
  );
  const toggle = (path: string) =>
    setFolded((before) => {
      const next = new Set(before);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    list.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  }, [current]);
  const done = viewedCount(files, viewed);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex-none p-2">
        <InputGroup>
          <InputGroupAddon>
            <SearchIcon />
          </InputGroupAddon>
          <InputGroupInput
            value={query}
            placeholder={`Filter ${plural(files.length, "file")}`}
            aria-label="Filter the changed files"
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key !== "Escape" || !query) return;
              event.preventDefault();
              setQuery("");
            }}
          />
        </InputGroup>
      </div>
      <ul ref={list} className="min-h-0 flex-1 overflow-y-auto pb-2 text-sm">
        {/* A filter shows what it found, folded away or not. */}
        <Nodes nodes={tree} depth={0} folded={words ? NONE : folded} toggle={toggle} current={current} viewed={viewed} open={open} />
        {tree.length === 0 && words && <EmptyLine className="px-3 py-1">No file matches.</EmptyLine>}
      </ul>
      <div className="flex flex-none flex-col gap-1.5 border-t px-3 py-2.5 text-meta text-muted-foreground">
        <span className="tabular-nums">
          {done} of {plural(files.length, "file")} viewed
        </span>
        <Progress value={files.length > 0 ? (100 * done) / files.length : 0} aria-label="Files viewed" className="**:data-[slot=progress-track]:bg-border" />
      </div>
    </div>
  );
}

const NONE: ReadonlySet<string> = new Set();

type Shared = {
  folded: ReadonlySet<string>;
  toggle: (path: string) => void;
  current: string | null;
  viewed: ReadonlySet<string>;
  open: (path: string) => void;
};

const ROW =
  "flex w-full min-w-0 cursor-pointer items-center gap-1.5 rounded-none border-0 bg-transparent py-1 pr-3 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset narrow:min-h-touch";

function Nodes({ nodes, depth, ...shared }: { nodes: readonly ReviewNode<ChangedFile>[]; depth: number } & Shared) {
  const { folded, toggle, current, viewed, open } = shared;
  const paddingLeft = 10 + depth * INDENT;
  return nodes.map((node) => {
    if (node.type === "folder") {
      const shut = folded.has(node.path);
      return (
        <li key={node.path}>
          <button type="button" className={ROW} style={{ paddingLeft }} aria-expanded={!shut} title={node.path} onClick={() => toggle(node.path)}>
            <ChevronRightIcon aria-hidden className={cn("size-3.5 flex-none text-muted-foreground transition-transform", !shut && "rotate-90")} />
            <span className="min-w-0 flex-1 truncate text-muted-foreground">{node.name}</span>
            {shut && (
              <span className="flex-none text-xs">
                <DiffStat {...linesOf(node.files)} />
              </span>
            )}
          </button>
          {!shut && (
            <ul>
              <Nodes nodes={node.children} depth={depth + 1} {...shared} />
            </ul>
          )}
        </li>
      );
    }
    const { file } = node;
    const seen = viewed.has(file.path);
    return (
      <li key={node.path}>
        <button
          type="button"
          className={cn(ROW, current === file.path && "bg-accent")}
          style={{ paddingLeft }}
          aria-current={current === file.path}
          title={file.path}
          onClick={() => open(file.path)}
        >
          {seen ? (
            <CheckIcon aria-label="viewed" className="size-3.5 flex-none text-success" />
          ) : (
            <ChangeKindMark kind={file.kind} className="w-3.5 flex-none text-center text-meta" />
          )}
          <span className={cn("min-w-0 flex-1 truncate font-mono text-code", seen && "text-muted-foreground")}>{node.name}</span>
          {file.additions != null && (
            <span className="flex-none text-xs">
              <DiffStat additions={file.additions} deletions={file.deletions ?? 0} />
            </span>
          )}
        </button>
      </li>
    );
  });
}
