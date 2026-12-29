import { CheckIcon, ChevronRightIcon, MessageSquareTextIcon, SearchIcon, SquareStackIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type { ChangedFile, Thread } from "../../api/protocol.gen";
import { isUnderWay, prereviewPhase, severityLabel } from "../../state/prereview";
import { onlyMoved, pathLabel } from "../../state/renames";
import { type ReviewNode, linesOf, reviewTree, viewedCount } from "../../state/reviews";
import { type FileMark, type ReviewThread, fileMarks, reviewStatus } from "../../state/reviewThreads";
import { ChangeKindMark, DiffStat, EmptyLine, StatusDot } from "../../ui/kit";
import { plural } from "../../util/format";
import { SeverityIcon } from "./findings";
import type { PlacedThread } from "./useThreads";
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group";
import { Progress } from "@/components/ui/progress";
import { cn } from "@/lib/utils";

const INDENT = 14;

/** The changed files as a tree, to go about the diff by and to see how much of it is left. */
export function ReviewFiles(props: {
  thread: Thread;
  /** The page of the review is what is shown. */
  onPage: boolean;
  openPage: () => void;
  files: readonly ChangedFile[];
  /** The one in view. */
  current: string | null;
  viewed: ReadonlySet<string>;
  open: (path: string) => void;
  threads: readonly PlacedThread[];
  isShown: (thread: ReviewThread) => boolean;
  goTo: (thread: string) => void;
}) {
  const { thread, files, current, viewed, open, threads, isShown, goTo } = props;
  const marks = useMemo(() => fileMarks(threads.filter((one) => isShown(one.thread))), [threads, isShown]);
  const [query, setQuery] = useState("");
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const words = query.trim().toLowerCase();
  const tree = useMemo(
    () => reviewTree(words ? files.filter((file) => pathLabel(file).toLowerCase().includes(words)) : files),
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
      <PageRow thread={thread} threads={threads} current={props.onPage} open={props.openPage} />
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
        <Nodes nodes={tree} depth={0} folded={words ? NONE : folded} toggle={toggle} current={current} viewed={viewed} marks={marks} open={open} goTo={goTo} />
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

function PageRow(props: { thread: Thread; threads: readonly PlacedThread[]; current: boolean; open: () => void }) {
  const { thread, current, open } = props;
  const threads = props.threads.map((one) => one.thread);
  const phase = prereviewPhase(thread);
  const news = threads.some((one) => one.news || one.unlooked);
  return (
    <button type="button" className={cn(ROW, "flex-none gap-2 border-b px-3 py-2.5", current && "bg-accent")} aria-current={current ? "page" : undefined} onClick={open}>
      <SquareStackIcon aria-hidden className="size-4 flex-none text-muted-foreground" />
      <span className="flex-none text-sm font-medium">Review</span>
      <span className="flex min-w-0 flex-1 items-center justify-end gap-1.5 text-meta text-muted-foreground">
        {isUnderWay(phase) && phase !== "waiting" && <span aria-hidden className="spinner" />}
        {news && <StatusDot tone="waiting" title="There is something new in the threads" />}
        <span className="truncate">{reviewStatus(thread, threads)}</span>
      </span>
    </button>
  );
}

const NONE: ReadonlySet<string> = new Set();

type Shared = {
  folded: ReadonlySet<string>;
  toggle: (path: string) => void;
  current: string | null;
  viewed: ReadonlySet<string>;
  marks: ReadonlyMap<string, FileMark>;
  open: (path: string) => void;
  goTo: (thread: string) => void;
};

/** A button in the row of a file, over the one the row is. */
const MARK =
  "relative z-[1] -my-1 flex flex-none cursor-pointer items-center rounded-sm border-0 bg-transparent px-0.5 py-1 outline-none hover:bg-border focus-visible:ring-2 focus-visible:ring-ring/50 touch-hit";

const ROW =
  "flex w-full min-w-0 cursor-pointer items-center gap-1.5 rounded-none border-0 bg-transparent py-1 pr-3 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset narrow:min-h-touch";

function Nodes({ nodes, depth, ...shared }: { nodes: readonly ReviewNode<ChangedFile>[]; depth: number } & Shared) {
  const { folded, toggle, current, viewed, marks, open, goTo } = shared;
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
    const mark = marks.get(file.path);
    return (
      <li key={node.path} className={cn(ROW, "relative", current === file.path && "bg-accent")} style={{ paddingLeft }}>
        <button
          type="button"
          className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 border-0 bg-transparent p-0 text-left outline-none after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-ring/50 focus-visible:after:ring-inset"
          aria-current={current === file.path}
          title={pathLabel(file)}
          onClick={() => open(file.path)}
        >
          {seen ? (
            <CheckIcon aria-label="viewed" className="size-3.5 flex-none text-success" />
          ) : (
            <ChangeKindMark kind={file.kind} from={file.old_path} className="w-3.5 flex-none text-center text-meta" />
          )}
          <span className={cn("min-w-0 flex-1 truncate font-mono text-code", seen && "text-muted-foreground")}>{node.name}</span>
        </button>
        {mark && <ThreadsMark mark={mark} goTo={goTo} />}
        {file.additions != null && !onlyMoved(file) && (
          <span className="flex-none text-xs">
            <DiffStat additions={file.additions} deletions={file.deletions ?? 0} />
          </span>
        )}
      </li>
    );
  });
}

/** The open threads of a file: the most serious finding among them that is not decided on, or that there are some. */
function ThreadsMark({ mark: { count, first, worst, state, news }, goTo }: { mark: FileMark; goTo: (thread: string) => void }) {
  const said = [
    plural(count, "thread"),
    ...(worst ? [`a finding of ${severityLabel[worst].toLowerCase()} severity`] : []),
    ...(state === "waiting" ? ["the agent waits for your answer"] : state === "working" ? ["the agent is working"] : []),
    ...(news ? ["something new"] : []),
  ].join(", ");
  return (
    <button type="button" className={cn(MARK, "gap-1")} title={`${said}. Go to it`} aria-label={`${said}. Go to it`} onClick={() => goTo(first.id)}>
      {news && <StatusDot tone="waiting" className="size-1.5" />}
      {worst ? (
        <SeverityIcon severity={worst} />
      ) : (
        <MessageSquareTextIcon aria-hidden className={cn("size-3.5", state === "waiting" ? "text-info" : state === "working" ? "text-primary" : "text-muted-foreground")} />
      )}
    </button>
  );
}
