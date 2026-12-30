import { GlobeIcon } from "lucide-react";

import { browserStep } from "../../state/browserSteps";
import { CommandTrace, ItemTrace } from "../../ui/kit";
import { FilePicture } from "../../ui/kit/Pictures";
import type { ItemRendererProps } from "../../ui/registry";

/** A `qcc browser` command told in words; it unfolds into the command itself. */
export function PageStep({ item, thread, timing }: ItemRendererProps) {
  const step = browserStep(item);
  if (!step || item.type !== "command") return null;
  const { tab, text, failure, pictures } = step;
  return (
    <div className="min-w-0">
      <ItemTrace
        icon={<GlobeIcon />}
        title={
          <>
            {tab ? `Page in tab ${tab}` : "Page"} <span className="ml-1 text-faint">{failure ? `${text}: ${failure}` : text}</span>
          </>
        }
        hint={item.command}
        status={item.status}
        failed={(item.exit_code ?? 0) !== 0}
        timing={timing}
      >
        <CommandTrace
          command={item.command}
          output={item.output}
          source={{ item, thread: thread.id }}
          exitCode={item.exit_code}
          status={item.status}
        />
      </ItemTrace>
      {pictures.map((path) => (
        <span key={path} className="mt-1 block pl-6">
          <FilePicture threadId={thread.id} path={path} stamp={timing?.startedAt ?? 0} size="reply" alt="Screenshot of the page" />
        </span>
      ))}
    </div>
  );
}
