import type { AgentProgramStatus } from "../../api/protocol.gen";
import { CopyButton } from "./CopyButton";
import { ExternalLink } from "./ExternalLink";

/** How to install a missing agent, as its provider says. */
export function InstallHint({ name, program }: { name: string; program: AgentProgramStatus }) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div className="flex min-w-0 items-center gap-1 rounded-control bg-muted py-1 pr-1 pl-2.5">
        <code className="min-w-0 flex-1 overflow-x-auto font-mono text-xs whitespace-nowrap">{program.install}</code>
        <CopyButton text={program.install} label={`Copy the command that installs ${name}`} />
      </div>
      {program.url && (
        <p className="text-xs text-muted-foreground">
          <ExternalLink href={program.url}>How to install {name}</ExternalLink>
        </p>
      )}
    </div>
  );
}
