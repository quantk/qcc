import { ChevronRightIcon } from "lucide-react";
import { useState } from "react";

import type { Project, SecretScope } from "../../api/protocol.gen";
import { inheritedBy, secretsIn } from "../../state/secrets";
import { useApp } from "../../state/store";
import { EmptyLine } from "../../ui/kit/EmptyState";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { AddSecret, SecretList } from "./SecretList";

/** A project's Secrets tab: its own secrets, and the global ones its threads get. */
export function ProjectSecrets(props: { project: Project }) {
  const list = useApp((state) => state.secrets);
  const [inheritedOpen, setInheritedOpen] = useState(false);
  if (!list) return <EmptyLine>Not connected to the daemon.</EmptyLine>;
  const scope: SecretScope = { kind: "project", project: props.project.id };
  const inherited = inheritedBy(list.secrets, props.project.id);
  const globalNames = new Set(inherited.map(({ secret }) => secret.name));

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-start gap-3">
        <p className="min-w-0 flex-1 text-compact text-muted-foreground">
          The project's threads get these through <code>qcc secret exec</code>; one here wins over a global secret of
          the same name. Values are never shown again.
        </p>
        <div className="shrink-0">
          <AddSecret scope={scope} />
        </div>
      </div>
      <SecretList
        secrets={secretsIn(list.secrets, scope)}
        empty="No secrets of its own."
        note={(secret) => (globalNames.has(secret.name) ? "overrides the global one" : null)}
      />
      <Collapsible open={inheritedOpen} onOpenChange={setInheritedOpen}>
        <CollapsibleTrigger className="group flex items-center gap-1.5 text-compact text-muted-foreground hover:text-foreground">
          <ChevronRightIcon className="size-4 transition-transform group-data-[panel-open]:rotate-90" />
          Inherited global secrets ({inherited.length})
        </CollapsibleTrigger>
        <CollapsibleContent>
          {inherited.length === 0 ? (
            <EmptyLine className="mt-1.5 pl-5.5">None.</EmptyLine>
          ) : (
            <ul className="mt-1.5 flex flex-wrap gap-1.5 pl-5.5">
              {inherited.map(({ secret, overridden }) => (
                <li
                  key={secret.name}
                  className={`rounded-md border px-1.5 py-0.5 font-mono text-xs ${overridden ? "text-muted-foreground line-through" : ""}`}
                  title={overridden ? "This project's own secret is used instead" : "Set in Settings → Secrets"}
                >
                  {secret.name}
                </li>
              ))}
            </ul>
          )}
        </CollapsibleContent>
      </Collapsible>
    </div>
  );
}
