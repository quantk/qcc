import { ChevronRightIcon, MoreHorizontalIcon, PlusIcon, SearchIcon, ServerIcon, XIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import {
  type McpEntry,
  type McpFilter,
  MCP_FILTERS,
  filterMcpEntries,
  mcpCounts,
  mcpStateLabel,
  transportSummary,
} from "../../state/mcp";
import { agentMark, providerName } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { AgentMarkView } from "../../ui/kit/AgentMark";
import { EmptyLine, EmptyState, ScreenHeader, SectionHeading, cardClass, screenColumn } from "../../ui/kit";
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
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import { openMcpDetails, openMcpServer } from "./open";
import { McpAuthBadge, McpSignInButton, McpSignInDialog, useMcpAuth } from "./McpSignIn";
import { MCP_ROW_BUTTON, McpOverallBadge, McpRows, McpServerIcon, removeMcpServer, setMcpEnabled, useMcpEntries } from "./parts";

const counterTone: Record<McpFilter, string> = {
  ready: "text-success",
  "needs-auth": "text-info",
  disabled: "text-muted-foreground",
  failed: "text-destructive",
};

export function McpView() {
  const { managed, agents } = useMcpEntries();
  const plugins = useApp((state) => state.allPlugins);
  const [filter, setFilter] = useState<McpFilter | null>(null);
  const [query, setQuery] = useState("");

  const describe = (entry: McpEntry) =>
    [entry.server ? transportSummary(entry.server.transport) : "", ...entry.providers.map((id) => providerName(plugins, id))].join(" ");
  const shownManaged = filterMcpEntries(managed, filter, query, describe);
  const shownAgents = filterMcpEntries(agents, filter, query, describe);
  const counts = mcpCounts([...managed, ...agents]);
  const total = managed.length + agents.length;
  const narrowed = filter !== null || query.trim() !== "";

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ScreenHeader
        title="MCP servers"
        actions={
          <Button size="sm" onClick={() => openMcpServer()}>
            <PlusIcon /> Add server
          </Button>
        }
      />
      <div className="min-h-0 flex-1 overflow-auto">
        <div className={cn("flex flex-col gap-5 pt-5 pb-10 narrow:pt-4", screenColumn)}>
          {total > 0 && (
            <div className="flex flex-col gap-group">
              <div className="grid auto-cols-fr grid-flow-col gap-item" role="group" aria-label="Show servers by state">
                {MCP_FILTERS.filter((state) => state !== "failed" || counts.failed > 0).map((state) => (
                  <Counter
                    key={state}
                    state={state}
                    count={counts[state]}
                    pressed={filter === state}
                    toggle={() => setFilter(filter === state ? null : state)}
                  />
                ))}
              </div>
              <InputGroup className="narrow:h-11">
                <InputGroupAddon>
                  <SearchIcon />
                </InputGroupAddon>
                <InputGroupInput
                  placeholder="Find a server…"
                  aria-label="Find a server"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Escape" && query) {
                      event.preventDefault();
                      setQuery("");
                    }
                  }}
                />
                {query && (
                  <InputGroupAddon align="inline-end">
                    <InputGroupButton size="icon-xs" aria-label="Clear the search" onClick={() => setQuery("")}>
                      <XIcon />
                    </InputGroupButton>
                  </InputGroupAddon>
                )}
              </InputGroup>
            </div>
          )}

          {(!narrowed || shownManaged.length > 0) && (
            <Group title="Managed by qcc" info={<ManagedInfo />}>
              {managed.length === 0 ? (
                <EmptyState icon={ServerIcon} title="None yet.">
                  <button type="button" data-slot="link" className="text-primary underline underline-offset-2" onClick={() => openMcpServer()}>
                    Add one
                  </button>{" "}
                  to give it to every agent.
                </EmptyState>
              ) : (
                <McpRows>
                  {shownManaged.map((entry) => (
                    <ServerRow key={entry.name} entry={entry} />
                  ))}
                </McpRows>
              )}
            </Group>
          )}

          {shownAgents.length > 0 && (
            <Group title="From agents" count={agents.length} info={<AgentsInfo />}>
              <McpRows>
                {shownAgents.map((entry) => (
                  <ServerRow key={entry.name} entry={entry} />
                ))}
              </McpRows>
            </Group>
          )}

          {narrowed && shownManaged.length === 0 && shownAgents.length === 0 && (
            <EmptyLine className="py-6 text-center">
              No server {filter ? `is ${mcpStateLabel[filter].toLowerCase()}` : "matches"}
              {filter && query.trim() ? " and matches" : ""}.{" "}
              <button
                type="button"
                data-slot="link"
                className="text-primary underline-offset-2 hover:underline"
                onClick={() => {
                  setFilter(null);
                  setQuery("");
                }}
              >
                Show all
              </button>
            </EmptyLine>
          )}
        </div>
      </div>
    </div>
  );
}

function Counter(props: { state: McpFilter; count: number; pressed: boolean; toggle: () => void }) {
  const { state, count, pressed, toggle } = props;
  return (
    <button
      type="button"
      data-slot="mcp-counter"
      aria-pressed={pressed}
      onClick={toggle}
      className={cn(
        cardClass,
        "flex min-h-touch cursor-pointer flex-col items-start px-3 py-2 text-left transition-colors duration-(--motion-fast) ease-standard hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none narrow:items-center narrow:text-center",
        pressed && "border-primary bg-muted",
      )}
      title={pressed ? "Show every server" : `Show only the servers that are ${mcpStateLabel[state].toLowerCase()}`}
    >
      <span className={cn("text-xl leading-tight font-semibold tabular-nums", count === 0 ? "text-faint" : counterTone[state])}>
        {count}
      </span>
      <span className="text-meta text-muted-foreground">{state === "disabled" ? "Disabled" : mcpStateLabel[state]}</span>
    </button>
  );
}

function Group(props: { title: string; count?: number; info: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-item">
      <SectionHeading as="h2" count={props.count} info={{ label: `About ${props.title.toLowerCase()}`, content: props.info }}>
        {props.title}
      </SectionHeading>
      {props.children}
    </section>
  );
}

function ManagedInfo() {
  return (
    <p>
      Every agent gets these, next to its own servers. A change reaches running threads too; a thread can turn one off
      for itself in its side panel.
    </p>
  );
}

function AgentsInfo() {
  return <p>Servers that running threads report from the agent's own configuration. Change them in the agent itself.</p>;
}

function ServerRow({ entry }: { entry: McpEntry }) {
  const { name, server } = entry;
  const plugins = useApp((state) => state.allPlugins);
  const off = entry.state === "disabled";
  const sources = entry.providers.map((id) => agentMark(plugins, id));
  const auth = useMcpAuth(name);

  return (
    <li className="flex items-center gap-item pr-2">
      <button
        type="button"
        data-slot="mcp-row"
        onClick={() => openMcpDetails(name)}
        className={MCP_ROW_BUTTON}
        aria-label={`${name}: details`}
      >
        <McpServerIcon server={server} className={cn(off && "opacity-60")} />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className={cn("truncate font-mono text-sm font-medium", off && "text-muted-foreground")}>{name}</span>
          <span className="flex min-w-0 items-center gap-1 text-meta text-muted-foreground">
            <McpOverallBadge state={entry.state} />
            {/* "Needs sign-in" and the button say it already for a server never signed in. */}
            {auth && auth.state !== "signed-out" && <McpAuthBadge status={auth} className="narrow:hidden" />}
            {entry.threads > 0 && <span className="truncate">· {entry.threads === 1 ? "1 thread" : `${entry.threads} threads`}</span>}
          </span>
        </span>
        {!server && sources.length > 0 && (
          <span className="flex flex-none items-center gap-1 text-meta text-muted-foreground" title={sources.map((mark) => mark.name).join(", ")}>
            {sources.map((mark) => (
              <AgentMarkView key={mark.name} mark={mark} />
            ))}
            {sources.length === 1 && <span className="narrow:hidden">{sources[0]?.name}</span>}
          </span>
        )}
        <ChevronRightIcon className="size-4 flex-none text-faint" />
      </button>
      {server && (
        <>
          {auth && auth.state !== "signed-in" && <McpSignInButton name={name} />}
          <Switch
            aria-label={`Give agents ${name}`}
            title={off ? "Off: kept, but no thread gets it" : "On: every thread gets it"}
            checked={!off}
            onCheckedChange={(on) => setMcpEnabled(name, server, on)}
          />
          <RowMenu name={name} edit={() => openMcpServer(name, server)} />
        </>
      )}
    </li>
  );
}

function RowMenu({ name, edit }: { name: string; edit: () => void }) {
  const [confirm, setConfirm] = useState(false);
  const [signingIn, setSigningIn] = useState(false);
  const auth = useMcpAuth(name);
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger render={<Button variant="ghost" size="icon-sm" aria-label={`More for ${name}`} title="More" />}>
          <MoreHorizontalIcon />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-44">
          <DropdownMenuItem onClick={() => openMcpDetails(name)}>Details</DropdownMenuItem>
          <DropdownMenuItem onClick={edit}>Edit…</DropdownMenuItem>
          {auth &&
            (auth.state === "signed-in" ? (
              <DropdownMenuItem onClick={() => void store().mcpLogout(name)}>Sign out</DropdownMenuItem>
            ) : (
              <DropdownMenuItem onClick={() => setSigningIn(true)}>Sign in…</DropdownMenuItem>
            ))}
          <DropdownMenuSeparator />
          <DropdownMenuItem variant="destructive" onClick={() => setConfirm(true)}>
            Remove…
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove {name}?</AlertDialogTitle>
            <AlertDialogDescription>Every thread loses it, running ones included.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => {
                setConfirm(false);
                void removeMcpServer(name);
              }}>
              Remove
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      {signingIn && <McpSignInDialog name={name} close={() => setSigningIn(false)} />}
    </>
  );
}
