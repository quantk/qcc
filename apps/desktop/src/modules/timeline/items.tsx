import { FilePenIcon, FileTextIcon, ListTodoIcon, SearchIcon, WrenchIcon } from "lucide-react";
import { useContext } from "react";

import type { ItemStatus, Thread } from "../../api/protocol.gen";
import { parseDiff } from "../../state/diff";
import type { Timing } from "../../state/durations";
import { type FileRef, placeLabel, readPlace, toolFileRef } from "../../state/filePaths";
import { useApp } from "../../state/store";
import { relativePath } from "../../util/format";
import {
  CommandTrace,
  CopyButton,
  DiffView,
  Duration,
  FileLink,
  ItemButtons,
  ItemMenu,
  ItemTrace,
  Markdown,
  OpenFileButton,
  PictureStamp,
  ReadPicture,
  ReasoningTrace,
  RememberedScope,
  ReplyFooters,
  StatusMark,
  ToolTrace,
  useThreadFile,
} from "../../ui/kit";
import type { ItemRendererProps } from "../../ui/registry";
import { TraceCode } from "@/components/ui/trace";
import { ItemView } from "./ItemView";
import { NotedText } from "./NoteMarks";
import { NoteButton } from "./Notes";
import { InStepGroup } from "./StepGroup";
import { SubAgentTrace } from "./SubAgent";
import { stopStep } from "./stopStep";
import { isSpawnItem, isWaitItem } from "../../state/subthreads";
import { SubthreadsTrace, SubthreadsWaitTrace } from "../subthreads/SubthreadsTrace";

export const CORE_ITEM_TYPES = [
  "agentMessage",
  "reasoning",
  "plan",
  "command",
  "fileChange",
  "fileRead",
  "search",
  "tool",
] as const;

function summarize(value: unknown): string {
  if (value === null || value === undefined) return "";
  const text = typeof value === "string" ? value : JSON.stringify(value);
  return text.length > 120 ? `${text.slice(0, 120)}…` : text;
}

function taskDescription(input: unknown): string | null {
  const said = input && typeof input === "object" && "description" in input ? input.description : null;
  return typeof said === "string" && said.trim() !== "" ? said : null;
}

/** The path opens the file at the lines read. */
function FileReadTrace(props: {
  path: string;
  place: Pick<FileRef, "line" | "lines">;
  thread: Thread;
  status: ItemStatus;
  timing?: Timing;
}) {
  const { path, place, thread } = props;
  const file = useThreadFile(path);
  const label = `${relativePath(path, thread.cwd)}${placeLabel(place)}`;
  // Steps folded into one line show their pictures under it instead.
  const grouped = useContext(InStepGroup);
  const pictured = !grouped && (props.status === "pending" || props.status === "completed");
  const line = (
    <ToolTrace
      icon={<FileTextIcon />}
      title={
        <>
          Read{" "}
          {file === null ? (
            <TraceCode>{label}</TraceCode>
          ) : (
            <FileLink target={{ path: file, ...place }} className="underline-offset-2 hover:underline">
              <TraceCode>{label}</TraceCode>
            </FileLink>
          )}
        </>
      }
      hint={path}
      status={props.status}
      timing={props.timing}
      actions={<OpenFileButton path={path} line={place.line} lines={place.lines} />}
    />
  );
  return (
    <div className="flex min-w-0 flex-col">
      {line}
      {pictured && (
        <ReadPicture path={path} stamp={props.timing?.startedAt ?? 0} ready={props.status === "completed"} />
      )}
    </div>
  );
}

/** Registered per type, so any one can be replaced. */
export function CoreItem({ item, thread, timing, turn, steps, stoppedAt }: ItemRendererProps) {
  const live = useApp((state) => state.outputs[thread.id]?.[item.id]);
  switch (item.type) {
    case "agentMessage":
      return (
        <div className="message agent group/message">
          {item.text ? (
            <PictureStamp value={timing?.startedAt ?? 0}>
              <NotedText text={item.text}>
                <Markdown text={item.text} streaming={item.status === "pending"} interactive />
              </NotedText>
            </PictureStamp>
          ) : (
            <StatusMark status={item.status} />
          )}
          {item.text && item.status !== "pending" && (
            // Faint until hover, so a long conversation does not read as a column of buttons.
            <div className="mt-1 flex items-center gap-1">
              <StatusMark status={item.status} />
              <Duration
                timing={turn}
                running={false}
                className="text-xs text-faint tabular-nums"
              />
              {/* Flush buttons: each one's padding is the space around its icon, so all gaps
                  come out equal. A 20px box keeps the hover fill close to the 16px duration line. */}
              <div className="flex items-center">
                <CopyButton
                  text={item.text}
                  label="Copy the reply"
                  className="size-5 opacity-0 transition-opacity group-hover/message:opacity-100 focus-visible:opacity-100"
                />
                <NoteButton
                  text={item.text}
                  className="size-5 opacity-0 transition-opacity group-hover/message:opacity-100 focus-visible:opacity-100"
                />
                <ItemButtons
                  item={item}
                  thread={thread}
                  className="opacity-0 transition-opacity group-hover/message:opacity-100 focus-visible:opacity-100"
                />
                <ItemMenu
                  item={item}
                  thread={thread}
                  className="size-5 opacity-0 transition-opacity group-hover/message:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100"
                />
              </div>
            </div>
          )}
          {item.status !== "pending" && <ReplyFooters item={item} thread={thread} />}
        </div>
      );
    case "reasoning":
      return <ReasoningTrace text={item.text} status={item.status} timing={timing} />;
    case "plan":
      return (
        <ItemTrace icon={<ListTodoIcon />} title="Plan" status={item.status} open>
          <div className="text-foreground">
            <Markdown text={item.text} />
          </div>
        </ItemTrace>
      );
    case "command": {
      const { stop, button } = stopStep({ item, thread, stoppedAt, what: item.command });
      const plain = (
        <CommandTrace
          command={item.command}
          output={item.output}
          exitCode={item.exit_code}
          live={live}
          background={item.task?.background}
          status={item.status}
          stop={stop}
          timing={timing}
          actions={button}
        >
          {steps?.length
            ? steps.map((entry) => (
                <RememberedScope key={entry.key} name={entry.key}>
                  <ItemView entry={entry} thread={thread} />
                </RememberedScope>
              ))
            : null}
        </CommandTrace>
      );
      if (isSpawnItem(item)) {
        const spawn = [{ item, ts: timing?.startedAt ?? 0, endTs: timing?.endedAt }];
        return <SubthreadsTrace steps={spawn} thread={thread} fallback={plain} />;
      }
      if (isWaitItem(item)) {
        return <SubthreadsWaitTrace item={item} thread={thread} timing={timing} stoppedAt={stoppedAt} />;
      };
      return plain;
    }
    case "fileChange": {
      const files = item.diff ? parseDiff(item.diff, item.path) : [];
      const additions = files.reduce((sum, file) => sum + file.additions, 0);
      const deletions = files.reduce((sum, file) => sum + file.deletions, 0);
      const lines = files.reduce((sum, file) => sum + file.lines.length, 0);
      return (
        <ItemTrace
          icon={<FilePenIcon />}
          title={
            <>
              Edit <TraceCode>{relativePath(item.path, thread.cwd)}</TraceCode>
            </>
          }
          hint={item.path}
          status={item.status}
          timing={timing}
          description={
            files.length > 0 && (
              <span className="diff-stat">
                <span className="add">+{additions}</span> <span className="del">−{deletions}</span>
              </span>
            )
          }
          open={lines > 0 && lines <= 30}
          actions={<OpenFileButton path={item.path} />}
        >
          {files.length > 0 ? <DiffView files={files} thread={thread} bare /> : null}
        </ItemTrace>
      );
    }
    case "fileRead":
      return (
        <FileReadTrace
          path={item.path}
          place={readPlace(item.start_line, item.line_count)}
          thread={thread}
          status={item.status}
          timing={timing}
        />
      );
    case "search":
      return <ToolTrace icon={<SearchIcon />} title={
            <>
              Search <TraceCode>{item.query}</TraceCode>
            </>
          } hint={item.query} status={item.status} timing={timing} />;
    case "tool": {
      if (item.subagent) {
        return <SubAgentTrace item={item} subagent={item.subagent} thread={thread} timing={timing} steps={steps} stoppedAt={stoppedAt} />;
      }
      // Whatever the agent calls the tool, a key of its input names the file.
      const file = toolFileRef(item.input);
      // A task it runs is known by what the agent says of it, better than by its input.
      const about = item.task ? taskDescription(item.input) : null;
      const { stop, button } = stopStep({ item, thread, stoppedAt, what: about ?? item.name });
      const watching = (thread.waits ?? []).some((wait) => wait.kind === "monitor" && wait.id === item.task?.id);
      return (
        <ToolTrace
          icon={<WrenchIcon />}
          title={
            <>
              {item.name} {about ?? <TraceCode>{summarize(item.input)}</TraceCode>}
            </>
          }
          hint={item.name}
          status={item.status}
          input={item.input}
          output={item.output}
          live={live}
          task={!!item.task}
          description={item.status !== "pending" ? undefined : watching ? "watching" : item.task?.background ? "in the background" : undefined}
          stop={stop}
          timing={timing}
          actions={
            (file || button) && (
              <>
                {file && <OpenFileButton path={file.path} line={file.line} lines={file.lines} />}
                {button}
              </>
            )
          }
        />
      );
    }
    // Drawn by the `todos` module; other kinds have renderers of their own.
    case "todos":
    case "extension":
      return null;
  }
}

