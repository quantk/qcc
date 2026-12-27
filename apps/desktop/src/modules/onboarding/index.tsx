// The first run: a screen of three steps (agents, projects from the folders the agents
// remember, a first thread), shown by itself on a clean install and on request after it.

import { WandSparklesIcon } from "lucide-react";

import { store } from "../../state/store";
import type { UiModule } from "../../ui/registry";
import { SETUP, openImport, openSetup } from "./open";
import { SetupSettings } from "./SetupSettings";
import { SetupView } from "./SetupView";
import { showWhenDue } from "./setupStatus";

export const onboardingModule: UiModule = {
  id: "core.onboarding",
  activate(registry) {
    registry.block({
      id: SETUP,
      title: "Set up qcc",
      scope: "app",
      // In no slot: a screen reached on a clean install, from the settings and the palette.
      placement: { slot: null, order: 0 },
      icon: WandSparklesIcon,
      render: SetupView,
    });
    registry.command({ id: "setup.again", title: "Set up qcc again", run: openSetup });
    registry.command({ id: "projects.import", title: "Import projects…", run: openImport });
    registry.settingsSection({
      id: "setup",
      order: 50,
      title: "Setup",
      hint: "The first-run setup, and importing projects from your agents.",
      render: SetupSettings,
    });
    return showWhenDue(store(), openSetup);
  },
};
