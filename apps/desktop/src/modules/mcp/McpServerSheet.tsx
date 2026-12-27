import { PencilIcon } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import type { McpState } from "../../api/protocol.gen";
import { type McpEntry, type McpToolUse, mcpToolsOf, transportSummary } from "../../state/mcp";
import { pickableProviders, providerName } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { CopyButton } from "../../ui/kit/CopyButton";
import { McpStateMark } from "./McpState";
import { errorMessage, plural } from "../../util/format";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { Switch } from "@/components/ui/switch";
import { agentMcpConfig } from "./agentConfig";
import { openMcpServer } from "./open";
import { McpAuthBadge, McpSignInButton, useMcpAuth } from "./McpSignIn";
import { McpOverallBadge, McpServerIcon, setMcpEnabled, useMcpEntries } from "./parts";

const ORDER: McpState[] = ["failed", "needs-auth", "starting", "ready", "disabled"];

export function McpServerSheet({ close, name }: { close: () => void; name: string }) {
  const { managed, agents } = useMcpEntries();
  const entry = managed.find((candidate) => candidate.name === name) ?? agents.find((candidate) => candidate.name === name);
  const gone = entry === undefined;
  useEffect(() => {
    if (gone) close();
  }, [gone, close]);
  if (!entry) return null;
  const { server } = entry;

  return (
    <Sheet open onOpenChange={(open) => !open && close()}>
      <SheetContent className="sm:max-w-lg">
        <SheetHeader className="flex-row items-center gap-3 pr-8">
          <McpServerIcon server={server} className="size-10 [&_svg]:size-5" />
          <div className="flex min-w-0 flex-col gap-0.5">
            <SheetTitle className="truncate font-mono">{name}</SheetTitle>
            <SheetDescription className="flex items-center gap-1.5">
              <McpOverallBadge state={entry.state} />
              <span className="text-meta">· {server ? "Managed by qcc" : "From agents"}</span>
            </SheetDescription>
          </div>
        </SheetHeader>

        <dl className="flex flex-col gap-group">
          <StateSection entry={entry} />
          {server ? (
            <>
              <Detail term="Transport">{server.transport.type === "stdio" ? "Runs a program (stdio)" : "Streamable HTTP"}</Detail>
              <Detail term={server.transport.type === "stdio" ? "Command" : "Endpoint"}>
                <span className="flex items-start gap-1">
                  <code className="min-w-0 flex-1 rounded-control bg-muted px-2 py-1 font-mono text-meta [overflow-wrap:anywhere]">
                    {transportSummary(server.transport)}
                  </code>
                  <CopyButton text={transportSummary(server.transport)} />
                </span>
              </Detail>
              {server.oauth && <SignIn name={name} />}
              <Secrets
                label={server.transport.type === "stdio" ? "Environment" : "Headers"}
                names={Object.keys((server.transport.type === "stdio" ? server.transport.env : server.transport.headers) ?? {})}
              />
              <Detail term="Configured in">qcc settings, for every agent</Detail>
              <Detail term="Available to">
                <ManagedAgents off={!!server.disabled} />
              </Detail>
            </>
          ) : (
            <>
              <Detail term="Transport">Not known to qcc: the agent starts it from its own configuration</Detail>
              <Detail term="Configured in">
                <AgentConfigs providers={entry.providers} />
              </Detail>
            </>
          )}
          <Detail term="Tools">
            <Tools name={name} />
          </Detail>
        </dl>

        {server && (
          <SheetFooter className="sm:items-center sm:justify-between">
            <label className="flex min-h-touch items-center gap-2 text-sm">
              <Switch checked={!server.disabled} onCheckedChange={(on) => setMcpEnabled(name, server, on)} />
              Give it to agents
            </label>
            <Button
              variant="outline"
              onClick={() => {
                close();
                openMcpServer(name, server);
              }}
            >
              <PencilIcon /> Edit
            </Button>
          </SheetFooter>
        )}
      </SheetContent>
    </Sheet>
  );
}

function SignIn({ name }: { name: string }) {
  const auth = useMcpAuth(name);
  return (
    <Detail term="Sign-in">
      <span className="flex flex-col items-start gap-1.5">
        <span className="flex flex-wrap items-center gap-2">
          {auth ? <McpAuthBadge status={auth} /> : <span className="text-muted-foreground">Not known yet</span>}
          <McpSignInButton name={name} size="xs" />
        </span>
        {auth?.error && <span className="text-meta text-destructive [overflow-wrap:anywhere]">{auth.error}</span>}
        <span className="text-meta text-muted-foreground">
          OAuth: qcc signs in once and keeps the token; agents reach the server through qcc.
        </span>
      </span>
    </Detail>
  );
}

function Detail({ term, children }: { term: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[8rem_minmax(0,1fr)] items-baseline gap-x-3 gap-y-1 narrow:grid-cols-1">
      <dt className="text-meta text-muted-foreground">{term}</dt>
      <dd className="min-w-0 text-sm">{children}</dd>
    </div>
  );
}

function StateSection({ entry }: { entry: McpEntry }) {
  const states = ORDER.filter((state) => entry.usage.counts[state]);
  const needsAuth = (entry.usage.counts["needs-auth"] ?? 0) > 0;
  return (
    <Detail term="State">
      {states.length === 0 ? (
        <span className="text-muted-foreground">
          {entry.state === "disabled" ? "Off: kept in the settings, no thread gets it" : "No running thread has reported it yet"}
        </span>
      ) : (
        <span className="flex flex-col gap-1">
          <span className="flex flex-wrap gap-x-4 gap-y-1">
            {states.map((state) => (
              <McpStateMark key={state} state={state} suffix={` in ${plural(entry.usage.counts[state] ?? 0, "thread")}`} />
            ))}
          </span>
          {entry.usage.errors.map((error) => (
            <code
              key={error}
              className="line-clamp-4 rounded-control bg-destructive/10 px-2 py-1 font-mono text-meta break-all text-destructive"
              title={error}
            >
              {error}
            </code>
          ))}
          {needsAuth && !entry.server?.oauth && (
            <span className="text-meta text-muted-foreground">Sign in to it in the agent itself; its next session picks it up.</span>
          )}
        </span>
      )}
    </Detail>
  );
}

/** Only the names: values are often tokens. */
function Secrets({ label, names }: { label: string; names: string[] }) {
  if (names.length === 0) return null;
  return (
    <Detail term={label}>
      <span className="flex flex-wrap gap-1">
        {names.map((name) => (
          <code key={name} className="rounded-control bg-muted px-1.5 py-0.5 font-mono text-meta">
            {name}
          </code>
        ))}
      </span>
    </Detail>
  );
}

function ManagedAgents({ off }: { off: boolean }) {
  const plugins = useApp((state) => state.allPlugins);
  const agents = useApp((state) => state.agents);
  if (off) return <span className="text-muted-foreground">None while it is off</span>;
  const names = pickableProviders(plugins, agents).map((provider) => provider.name);
  return <span>{names.length ? `Every agent: ${names.join(", ")}` : "Every agent"}</span>;
}

function AgentConfigs({ providers }: { providers: string[] }) {
  const plugins = useApp((state) => state.allPlugins);
  return (
    <span className="flex flex-col gap-2">
      {providers.map((id) => {
        const config = agentMcpConfig(id);
        const name = providerName(plugins, id);
        return (
          <span key={id} className="flex flex-col gap-0.5">
            <span className="font-medium">{name}</span>
            {config ? (
              <span className="flex flex-wrap items-center gap-1 text-meta text-muted-foreground">
                {config.files.map((file) => (
                  <code key={file} className="rounded-control bg-muted px-1.5 py-0.5 font-mono">
                    {file}
                  </code>
                ))}
                {config.command && (
                  <>
                    or <code className="rounded-control bg-muted px-1.5 py-0.5 font-mono">{config.command}</code>
                  </>
                )}
              </span>
            ) : (
              <span className="text-meta text-muted-foreground">In {name}'s own configuration</span>
            )}
          </span>
        );
      })}
    </span>
  );
}

function Tools({ name }: { name: string }) {
  const [tools, setTools] = useState<McpToolUse[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    store()
      .api.call("usage.tools", {})
      .then((result) => live && setTools(mcpToolsOf(result.buckets, name)))
      .catch((failure: unknown) => live && setError(errorMessage(failure)));
    return () => {
      live = false;
    };
  }, [name]);

  if (error) return <span className="text-muted-foreground">Could not load: {error}</span>;
  if (!tools) return <span className="text-muted-foreground">Loading…</span>;
  if (tools.length === 0) return <span className="text-muted-foreground">None called yet: qcc learns of a tool when an agent calls it</span>;
  return (
    <ul className="flex flex-col gap-0.5">
      {tools.map((tool) => (
        <li key={tool.name} className="flex items-baseline gap-2">
          <code className="min-w-0 truncate font-mono text-meta">{tool.name}</code>
          <span className="flex-1" />
          <span className="text-meta text-faint tabular-nums">
            {plural(tool.calls, "call")}
            {tool.failed > 0 && <span className="text-destructive"> · {tool.failed} failed</span>}
          </span>
        </li>
      ))}
    </ul>
  );
}
