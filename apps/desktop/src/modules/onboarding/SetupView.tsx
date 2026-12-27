import { PlusIcon } from "lucide-react";
import { useState } from "react";

import { isMissing } from "../../state/agents";
import { pickableProviders } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import { ProjectIconView, ScreenHeader, screenColumn } from "../../ui/kit";
import { openNewThread } from "../new-thread";
import { AgentsStep } from "./AgentsStep";
import { FolderPicker } from "./FolderPicker";
import { addLabel } from "./ImportSheet";
import { completeSetup } from "./setupStatus";
import { useFolders } from "./useFolders";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const STEPS = [
  { title: "Agents", about: "qcc runs the coding agents installed on its computer. These are the ones it knows." },
  { title: "Projects", about: "Folders you worked in with your agents. The checked ones become projects in qcc." },
  { title: "Done", about: "qcc is ready. Start a thread in one of your projects." },
] as const;

const DONE = STEPS.length - 1;

export function SetupView() {
  const [step, setStep] = useState(0);
  const go = (next: number) => {
    // Reaching the end is finishing: the setup is not shown again, wherever qcc is opened.
    if (next === DONE) void completeSetup();
    setStep(next);
  };
  const skip = async () => {
    await completeSetup();
    store().openView(null);
  };
  const { title, about } = STEPS[step]!;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ScreenHeader
        title="Set up qcc"
        description={`Step ${step + 1} of ${STEPS.length} · ${title}`}
        actions={
          step < DONE && (
            <Button variant="ghost" size="sm" onClick={() => void skip()}>
              Skip setup
            </Button>
          )
        }
      />
      {step === 1 ? (
        <ProjectsStep about={about} back={() => go(0)} next={() => go(DONE)} />
      ) : (
        <Step
          about={about}
          footer={
            step === 0 ? (
              <Button onClick={() => go(1)}>Continue</Button>
            ) : (
              <>
                <Button variant="ghost" onClick={() => go(0)}>
                  Back to agents
                </Button>
                <Button variant="outline" onClick={() => store().openView(null)}>
                  Close
                </Button>
              </>
            )
          }
        >
          {step === 0 ? <AgentsStep /> : <DoneStep />}
        </Step>
      )}
    </div>
  );
}

/** A step's content, scrolling above its buttons, which stay in reach. */
function Step(props: { about: string; footer: React.ReactNode; children: React.ReactNode }) {
  return (
    <>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className={cn("flex flex-col gap-group py-5", screenColumn)}>
          <p className="text-compact text-muted-foreground">{props.about}</p>
          {props.children}
        </div>
      </div>
      <div className="shrink-0 border-t">
        <div className={cn("flex flex-wrap justify-end gap-item py-3", screenColumn)}>{props.footer}</div>
      </div>
    </>
  );
}

function ProjectsStep({ about, back, next }: { about: string; back: () => void; next: () => void }) {
  const folders = useFolders();
  const add = async () => {
    if (await folders.importChosen()) next();
  };
  return (
    <Step
      about={about}
      footer={
        <>
          <Button variant="ghost" className="mr-auto" onClick={back}>
            Back
          </Button>
          <Button variant="outline" onClick={next}>
            Skip
          </Button>
          <Button disabled={folders.count === 0 || folders.importing} onClick={() => void add()}>
            {addLabel(folders.count, folders.importing)}
          </Button>
        </>
      }
    >
      <FolderPicker folders={folders} />
    </Step>
  );
}

function DoneStep() {
  const projects = useApp((state) => state.projects);
  const plugins = useApp((state) => state.plugins);
  const agents = useApp((state) => state.agents);
  const ready = pickableProviders(plugins, agents).some((provider) => !isMissing(agents, provider.id));
  if (!ready) {
    return (
      <p role="status" className="text-compact">
        No agent is ready yet, so a thread cannot start. Go back to install one or turn one on.
      </p>
    );
  }
  if (projects.length === 0) {
    return (
      <Button className="self-start" autoFocus onClick={() => openNewThread()}>
        <PlusIcon /> Start a thread
      </Button>
    );
  }
  return (
    <ul aria-label="Projects" className="flex flex-col rounded-card border">
      {projects.map((project) => (
        <li key={project.id} className="border-b last:border-b-0">
          <Button
            variant="ghost"
            className="h-auto w-full justify-start gap-item rounded-none px-3 py-2.5 font-normal narrow:min-h-touch"
            onClick={() => openNewThread({ project: project.id })}
            aria-label={`New thread in ${project.name}`}
          >
            <ProjectIconView icon={project.icon} className="text-muted-foreground" />
            <span className="min-w-0 flex-1 truncate text-left">{project.name}</span>
            <span className="flex shrink-0 items-center gap-1 text-muted-foreground">
              <PlusIcon /> New thread
            </span>
          </Button>
        </li>
      ))}
    </ul>
  );
}
