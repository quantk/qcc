import { RefreshCwIcon, SearchIcon } from "lucide-react";
import { useMemo, useState } from "react";

import type { FoundFolder } from "../../api/protocol.gen";
import { guessHome, tildePath } from "../../state/folders";
import { agentMark, providerName } from "../../state/selectors";
import { allState, searchFolders, sessionsLabel, splitFolders, toggled, toggledAll } from "../../state/setup";
import { useApp } from "../../state/store";
import { AgentMarkView } from "../../ui/kit";
import { relativeTime } from "../../util/format";
import type { Folders } from "./useFolders";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group";

/** The folders found, with a search, "Select all" and a box each. */
export function FolderPicker({ folders }: { folders: Folders }) {
  const { found, error, selection, select } = folders;
  const [query, setQuery] = useState("");
  const { offered, added } = useMemo(() => splitFolders(found?.folders ?? []), [found]);
  const shown = searchFolders(offered, query);
  const home = useMemo(() => guessHome(found?.folders.map((folder) => folder.path) ?? []), [found]);
  const all = allState(selection, shown);
  const noAgent = useApp((state) => state.agents?.agents.every((agent) => agent.example || !agent.installed) ?? false);

  if (!found) {
    return (
      <div className="flex flex-col items-start gap-item text-compact" role="status">
        {error ? (
          <>
            <p className="text-destructive">Could not list your folders: {error}</p>
            <Button variant="outline" size="sm" onClick={folders.reload}>
              <RefreshCwIcon /> Try again
            </Button>
          </>
        ) : (
          <p className="text-muted-foreground">Looking through your agents…</p>
        )}
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-col gap-item">
      {error && (
        <p role="alert" className="text-compact text-destructive">
          {error}
        </p>
      )}
      {found.errors.map((failed) => (
        <p key={failed.provider} className="text-compact text-destructive">
          <FolderError provider={failed.provider} message={failed.message} />
        </p>
      ))}
      {offered.length === 0 ? (
        <p className="text-compact text-muted-foreground">
          {added.length > 0
            ? "Every folder your agents remember is in a project already."
            : noAgent
              ? "No agent is installed, so there is nothing to import yet. You can import later from Settings."
              : "Your agents remember no folder that still exists. You can make a project from the sidebar at any time."}
        </p>
      ) : (
        <>
          <InputGroup>
            <InputGroupAddon>
              <SearchIcon />
            </InputGroupAddon>
            <InputGroupInput
              aria-label="Search folders"
              placeholder="Search by name or path"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              spellCheck={false}
            />
          </InputGroup>
          <label className="flex min-h-8 items-center gap-3 px-2 text-compact narrow:min-h-touch">
            <Checkbox
              checked={all === "all"}
              indeterminate={all === "some"}
              disabled={shown.length === 0}
              onCheckedChange={() => select(toggledAll(selection, shown, all !== "all"))}
            />
            <span className="min-w-0 flex-1">Select all{query.trim() && " that match"}</span>
            <span className="text-muted-foreground tabular-nums">
              {folders.count} of {offered.length} selected
            </span>
          </label>
          <ul aria-label="Folders" className="flex flex-col rounded-card border">
            {shown.map((folder) => (
              <li key={folder.path} className="border-b last:border-b-0">
                <label className="flex min-w-0 cursor-pointer items-start gap-3 px-2 py-2 hover:bg-muted/50">
                  <Checkbox
                    className="mt-0.5"
                    checked={selection.has(folder.path)}
                    onCheckedChange={(checked) => select(toggled(selection, folder.path, checked))}
                  />
                  <FolderRow folder={folder} home={home} />
                </label>
              </li>
            ))}
            {shown.length === 0 && <li className="px-2 py-3 text-compact text-muted-foreground">No folder matches.</li>}
          </ul>
        </>
      )}
      {added.length > 0 && (
        <details className="text-compact">
          <summary className="cursor-pointer py-1 text-muted-foreground">Already in qcc ({added.length})</summary>
          <ul aria-label="Folders already in projects" className="flex flex-col">
            {added.map((folder) => (
              <li key={folder.path} className="flex min-w-0 px-2 py-1.5">
                <FolderRow folder={folder} home={home} />
              </li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}

function FolderError({ provider, message }: { provider: string; message: string }) {
  const plugins = useApp((state) => state.allPlugins);
  return (
    <>
      {providerName(plugins, provider)} could not list its folders: {message}
    </>
  );
}

function FolderRow({ folder, home }: { folder: FoundFolder; home: string | null }) {
  const plugins = useApp((state) => state.allPlugins);
  const about = [
    folder.last_used !== null && folder.last_used !== undefined && relativeTime(folder.last_used, Date.now()),
    sessionsLabel(folder.sessions),
  ].filter(Boolean);
  return (
    <span className="flex min-w-0 flex-1 flex-col gap-0.5 text-compact">
      <span className="flex min-w-0 items-center gap-2">
        <span className="min-w-0 flex-1 truncate font-medium">{folder.name}</span>
        <span className="flex shrink-0 items-center gap-1 text-muted-foreground">
          {folder.providers.map((provider) => (
            <span key={provider} title={providerName(plugins, provider)}>
              <AgentMarkView mark={agentMark(plugins, provider)} />
            </span>
          ))}
        </span>
      </span>
      <span className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-xs text-muted-foreground">
        {/* The end of a path says which folder it is, so the start is what gets cut. */}
        <span className="min-w-0 flex-1 basis-40 truncate text-left [direction:rtl]" title={folder.path}>
          <bdi>{tildePath(folder.path, home)}</bdi>
        </span>
        {about.length > 0 && <span className="shrink-0">{about.join(" · ")}</span>}
      </span>
    </span>
  );
}
