import { CheckIcon, ChevronRightIcon, ScanSearchIcon, SearchIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type { ChangedFile, Finding, Thread, ThreadId } from "../../api/protocol.gen";
import { type ReviewNode, linesOf, reviewTree, viewedCount } from "../../state/reviews";
import { placeName } from "../../state/codePlace";
import { fileFindings, isDismissed, isUnderWay, plainTitle, prereviewPhase, prereviewStatus, severityLabel } from "../../state/prereview";
import { shownInDiff, talksOf } from "../../state/findingTalks";
import { type Standing, isOutdated } from "../../state/questionPlaces";
import { isCommented } from "../../state/reviewComments";
import { fileQuestions, questionLabel, questionState, questionTone } from "../../state/reviewQuestions";
import { onlyMoved, pathLabel } from "../../state/renames";
import { threadTitle } from "../../state/selectors";
import { ChangeKindMark, DiffStat, EmptyLine, SectionHeading, StatusDot } from "../../ui/kit";
import { plural } from "../../util/format";
import { SeverityIcon } from "./findings";
import { AskedIcon } from "./talk";
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group";
import { Progress } from "@/components/ui/progress";
import { cn } from "@/lib/utils";

const INDENT = 14;

/** The changed files as a tree, to go about the diff by and to see how much of it is left. */
export function ReviewFiles(props: {
  thread: Thread;
  /** The Pre-review screen is what is shown. */
  prereview: boolean;
  openPrereview: () => void;
  files: readonly ChangedFile[];
  /** The one in view. */
  current: string | null;
  viewed: ReadonlySet<string>;
  open: (path: string) => void;
  questions: readonly Thread[];
  standings: ReadonlyMap<ThreadId, Standing>;
  goTo: (question: Thread) => void;
  goToFinding: (finding: Finding) => void;
}) {
  const { thread, files, current, viewed, open, questions } = props;
  const { prereview, review_comments } = thread;
  const found = useMemo(() => {
    const review = { prereview, review_comments };
    return fileFindings(shownInDiff(review, talksOf(questions), null).filter(({ id }) => !isDismissed(prereview, id) && !isCommented(review, id)));
  }, [prereview, review_comments, questions]);
  const asked = useMemo(() => fileQuestions(questions), [questions]);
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
      <PrereviewRow thread={thread} current={props.prereview} open={props.openPrereview} />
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
        <Nodes nodes={tree} depth={0} folded={words ? NONE : folded} toggle={toggle} current={current} viewed={viewed} asked={asked} found={found} open={open} goTo={props.goTo} goToFinding={props.goToFinding} />
        {tree.length === 0 && words && <EmptyLine className="px-3 py-1">No file matches.</EmptyLine>}
      </ul>
      <QuestionList questions={questions} standings={props.standings} goTo={props.goTo} />
      <div className="flex flex-none flex-col gap-1.5 border-t px-3 py-2.5 text-meta text-muted-foreground">
        <span className="tabular-nums">
          {done} of {plural(files.length, "file")} viewed
        </span>
        <Progress value={files.length > 0 ? (100 * done) / files.length : 0} aria-label="Files viewed" className="**:data-[slot=progress-track]:bg-border" />
      </div>
    </div>
  );
}

function aboutOf({ question }: Thread): string | null {
  return question?.finding ? `About the finding: ${plainTitle(question.finding)}` : null;
}

function PrereviewRow({ thread, current, open }: { thread: Thread; current: boolean; open: () => void }) {
  const phase = prereviewPhase(thread);
  return (
    <button type="button" className={cn(ROW, "flex-none gap-2 border-b px-3 py-2.5", current && "bg-accent")} aria-current={current ? "page" : undefined} onClick={open}>
      <ScanSearchIcon aria-hidden className="size-4 flex-none text-muted-foreground" />
      <span className="flex-none text-sm font-medium">Pre-review</span>
      <span className="flex min-w-0 flex-1 items-center justify-end gap-1.5 text-meta text-muted-foreground">
        {isUnderWay(phase) && phase !== "waiting" && <span aria-hidden className="spinner" />}
        <span className="truncate">{prereviewStatus(thread)}</span>
      </span>
    </button>
  );
}

/** Where each question stands and how it is going; a click goes to it. */
function QuestionList(props: { questions: readonly Thread[]; standings: ReadonlyMap<ThreadId, Standing>; goTo: (question: Thread) => void }) {
  const { questions, standings, goTo } = props;
  return (
    <section className="flex max-h-2/5 flex-none flex-col border-t pt-2.5 pb-1.5">
      <SectionHeading count={questions.length > 0 ? questions.length : undefined} className="flex-none px-3 pb-1">
        Your questions
      </SectionHeading>
      {questions.length === 0 ? (
        <EmptyLine className="px-3 pb-1">Ask about a finding, or select lines or a name in the code: the answer stays there.</EmptyLine>
      ) : (
        <ul className="min-h-0 overflow-y-auto text-sm">
          {questions.map((question) => {
            const state = questionState(question);
            const standing = standings.get(question.id);
            const lines = standing?.at === "lines" ? standing.lines : undefined;
            return (
              <li key={question.id}>
                <button type="button" className={cn(ROW, "items-baseline gap-2 pl-3")} title={threadTitle(question)} onClick={() => goTo(question)}>
                  <StatusDot tone={questionTone[state]} title={questionLabel[state]} />
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className={cn("truncate", state === "done" && "text-muted-foreground")}>{threadTitle(question)}</span>
                    <span className="truncate text-meta text-muted-foreground">
                      {[aboutOf(question) ?? placeName(question.question?.place, lines), ...(isOutdated(standing) ? ["outdated"] : [])].join(" · ")}
                    </span>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

const NONE: ReadonlySet<string> = new Set();

type Shared = {
  folded: ReadonlySet<string>;
  toggle: (path: string) => void;
  current: string | null;
  viewed: ReadonlySet<string>;
  asked: ReturnType<typeof fileQuestions>;
  found: ReturnType<typeof fileFindings>;
  open: (path: string) => void;
  goTo: (question: Thread) => void;
  goToFinding: (finding: Finding) => void;
};

/** A button in the row of a file, over the one the row is. */
const MARK =
  "relative z-[1] -my-1 flex flex-none cursor-pointer items-center rounded-sm border-0 bg-transparent px-0.5 py-1 outline-none hover:bg-border focus-visible:ring-2 focus-visible:ring-ring/50 touch-hit";

const ROW =
  "flex w-full min-w-0 cursor-pointer items-center gap-1.5 rounded-none border-0 bg-transparent py-1 pr-3 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset narrow:min-h-touch";

function Nodes({ nodes, depth, ...shared }: { nodes: readonly ReviewNode<ChangedFile>[]; depth: number } & Shared) {
  const { folded, toggle, current, viewed, asked, found, open, goTo, goToFinding } = shared;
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
    const questions = asked.get(file.path);
    const findings = found.get(file.path);
    const said = questions && `${plural(questions.count, "question")}: ${questionLabel[questions.state].toLowerCase()}`;
    const worst = findings && `${plural(findings.count, "finding")}, the most serious: ${severityLabel[findings.worst.severity].toLowerCase()}`;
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
        {findings && (
          <button type="button" className={MARK} title={`${worst}. Go to it`} aria-label={`${worst}. Go to it`} onClick={() => goToFinding(findings.worst)}>
            <SeverityIcon severity={findings.worst.severity} />
          </button>
        )}
        {questions && (
          <button type="button" className={MARK} title={`${said}. Go to it`} aria-label={`${said}. Go to it`} onClick={() => goTo(questions.first)}>
            <AskedIcon state={questions.state} />
          </button>
        )}
        {file.additions != null && !onlyMoved(file) && (
          <span className="flex-none text-xs">
            <DiffStat additions={file.additions} deletions={file.deletions ?? 0} />
          </span>
        )}
      </li>
    );
  });
}
