import { CircleCheckIcon, RefreshCwIcon } from "lucide-react";
import { useEffect, useState } from "react";

import type { AgentStatus } from "../../api/protocol.gen";
import { agentMark } from "../../state/selectors";
import { withProvider } from "../../state/settings";
import { store, useApp } from "../../state/store";
import { AgentMarkView, Choice, InstallHint } from "../../ui/kit";
import { Button } from "@/components/ui/button";
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field";
import { Switch } from "@/components/ui/switch";

/** Which agents are there and on, and the default one. What is changed here is saved at once. */
export function AgentsStep() {
  const all = useApp((state) => state.agents);
  const named = useApp((state) => state.settings?.settings.default_provider);
  const [looking, setLooking] = useState(false);
  const look = async () => {
    setLooking(true);
    await store().reloadAgents();
    setLooking(false);
  };
  useEffect(() => void look(), []);

  if (!all) {
    return (
      <p role="status" className="text-compact text-muted-foreground">
        Looking for your agents…
      </p>
    );
  }
  // The test agent of an example plugin is nobody's to set up.
  // The installed ones first: they are what there is to choose from.
  const agents = all.agents.filter((agent) => !agent.example).sort((a, b) => Number(b.installed) - Number(a.installed));
  const usable = agents.filter((agent) => agent.enabled && agent.installed);
  return (
    <div className="flex flex-col gap-group">
      {!agents.some((agent) => agent.installed) && (
        <p role="status" className="text-compact">
          No agent is installed yet. Install at least one of these on the computer qcc runs on, then check again.
        </p>
      )}
      <ul aria-label="Agents" className="flex flex-col rounded-card border">
        {agents.map((agent) => (
          <AgentRow key={agent.provider} agent={agent} />
        ))}
      </ul>
      <Button variant="outline" size="sm" className="self-start" disabled={looking} onClick={() => void look()}>
        <RefreshCwIcon /> Check again
      </Button>
      {usable.length > 0 && (
        <Field className="max-w-sm">
          <FieldLabel>Default agent</FieldLabel>
          <Choice
            aria-label="Default agent"
            className="w-full"
            value={usable.some((agent) => agent.provider === named) ? (named ?? null) : null}
            options={[
              { value: null, label: `The first installed (${usable[0]!.name})` },
              ...usable.map((agent) => ({ value: agent.provider, label: agent.name })),
            ]}
            onChange={(value) => void store().changeSettings((settings) => ({ ...settings, default_provider: value }))}
          />
          <FieldDescription>What a new thread starts with.</FieldDescription>
        </Field>
      )}
    </div>
  );
}

function AgentRow({ agent }: { agent: AgentStatus }) {
  const plugins = useApp((state) => state.allPlugins);
  const enable = (enabled: boolean) =>
    void store().changeSettings((settings) => withProvider(settings, agent.provider, { enabled }));
  return (
    <li className="flex flex-col gap-2 border-b px-3 py-2.5 text-compact last:border-b-0">
      <div className="flex min-w-0 items-center gap-3">
        <AgentMarkView mark={agentMark(plugins, agent.provider)} className="text-muted-foreground" />
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="font-medium">{agent.name}</span>
          <span className="flex min-w-0 items-center gap-1 text-xs text-muted-foreground">
            {agent.installed ? (
              <>
                <CircleCheckIcon className="size-3.5 shrink-0 text-(--green)" />
                <span className="truncate" title={agent.program?.path ?? undefined}>
                  Installed{agent.program?.path && ` at ${agent.program.path}`}
                </span>
              </>
            ) : (
              "Not installed"
            )}
          </span>
        </div>
        <Switch aria-label={`Offer ${agent.name}`} checked={agent.enabled} onCheckedChange={enable} />
      </div>
      {!agent.installed && agent.program && <InstallHint name={agent.name} program={agent.program} />}
    </li>
  );
}
