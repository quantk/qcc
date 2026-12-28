// To add a feature, write a module that registers its contributions and list it here.

import type { UiModule } from "../ui/registry";
import { activityModule } from "./activity";
import { automationsModule } from "./automations";
import { browserModule } from "./browser";
import { changesModule } from "./changes";
import { codeNavModule } from "./code-nav";
import { contextModule } from "./context";
import { filesModule } from "./files";
import { forkModule } from "./fork";
import { insightsModule } from "./insights";
import { lineageModule } from "./lineage";
import { limitsModule } from "./limits";
import { mcpModule } from "./mcp";
import { mentionsModule } from "./mentions";
import { metricsModule } from "./metrics";
import { navigationModule } from "./navigation";
import { newThreadModule } from "./new-thread";
import { notificationsModule } from "./notifications";
import { onboardingModule } from "./onboarding";
import { openInEditorModule } from "./open-in-editor";
import { pluginCommandsModule } from "./plugin-commands";
import { pluginUiModule } from "./plugin-ui";
import { projectsModule } from "./projects";
import { resumeModule } from "./resume";
import { reviewsModule } from "./reviews";
import { rewindModule } from "./rewind";
import { remoteModule } from "./remote";
import { secretsModule } from "./secrets";
import { settingsModule } from "./settings";
import { skillsModule } from "./skills";
import { tabsModule } from "./tabs";
import { terminalModule } from "./terminal";
import { threadControlsModule } from "./thread-controls";
import { threadListModule } from "./thread-list";
import { threadMenuModule } from "./thread-menu";
import { timelineModule } from "./timeline";
import { todosModule } from "./todos";
import { turnSummaryModule } from "./turn-summary";
import { updatesModule } from "./updates";
import { vimModule } from "./vim";
import { voiceInputModule } from "./voice-input";
import { waitsModule } from "./waits";

export const builtinModules: UiModule[] = [
  timelineModule,
  todosModule,
  waitsModule,
  resumeModule,
  activityModule,
  tabsModule,
  changesModule,
  filesModule,
  codeNavModule,
  lineageModule,
  forkModule,
  rewindModule,
  turnSummaryModule,
  threadControlsModule,
  voiceInputModule,
  threadMenuModule,
  threadListModule,
  openInEditorModule,
  newThreadModule,
  navigationModule,
  projectsModule,
  onboardingModule,
  pluginUiModule,
  pluginCommandsModule,
  mcpModule,
  automationsModule,
  reviewsModule,
  skillsModule,
  mentionsModule,
  browserModule,
  terminalModule,
  contextModule,
  insightsModule,
  metricsModule,
  limitsModule,
  notificationsModule,
  secretsModule,
  remoteModule,
  settingsModule,
  vimModule,
  updatesModule,
];
