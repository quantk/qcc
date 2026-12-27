import { GlobeIcon } from "lucide-react";

import { browser } from "../../api/browser";
import { native } from "../../api/platform";
import { placementOf } from "../../state/blocks";
import { ONLY_PAGE, PAGE_TAB } from "../../state/openTabs";
import { opensBeside } from "../../state/browser";
import { store } from "../../state/store";
import { type ThreadBlock, type UiModule, windowShortcuts } from "../../ui/registry";
import { browserStep } from "../../state/browserSteps";
import { startAgents } from "./agent";
import { BrowserSettings } from "./BrowserSettings";
import { BrowserChip, BrowserPanel, PageTab } from "./BrowserPanel";
import { OpenFileButton, PreviewNote, offersFile } from "./OpenFile";
import { BROWSER_KEYS } from "./keys";
import { usePageHint, usePageTitle, usePagesGlance } from "./glance";
import { PageBadge, useBrowserMark, usePageMark } from "./marks";
import { PageLayer } from "./PageLayer";
import { PageStep } from "./PageStep";
import { SiteQuestionCard } from "./SiteQuestion";
import { BROWSER_BLOCK, browserProfiles, emptyTab, openLink, pageStandsElsewhere, startPages } from "./pages";
import { BROWSER_SETTINGS } from "./profiles";

/**
 * Pages beside the chat, each in a tab: the agent's dev server as it works on it. A click on an
 * element, a picture or an error of the page goes to the thread's next message, and the agent uses
 * the same pages by `qcc browser`.
 */
export const browserModule: UiModule = {
  id: "core.browser",
  activate(ui) {
    // What agents did to their pages reads the same wherever the timeline is.
    ui.itemViewer({
      id: "browser.steps",
      order: 0,
      takes: (item) => browserStep(item) !== null,
      apart: (item) => (browserStep(item)?.pictures.length ?? 0) > 0,
      render: PageStep,
    });
    // Pages live in the app's own window; a phone or another browser has tabs for that.
    if (!native) return;
    const block: ThreadBlock = {
      id: BROWSER_BLOCK,
      title: "Browser",
      hint: "A page beside the thread, such as its dev server",
      scope: "thread",
      placement: { slot: "thread.panel", order: 0 },
      icon: GlobeIcon,
      menu: { title: "Page", letter: "B", tab: emptyTab },
      useGlance: usePagesGlance,
      when: ({ thread }) => !thread.archived,
      render: BrowserPanel,
      chip: BrowserChip,
      useBadge: useBrowserMark,
    };
    ui.block(block);
    ui.tabKind({
      kind: PAGE_TAB,
      key: ({ page = ONLY_PAGE }) => String(page),
      title: () => "Page",
      useTitle: usePageTitle,
      useHint: usePageHint,
      icon: GlobeIcon,
      useBadge: usePageMark,
      hidden: pageStandsElsewhere,
      render: PageTab,
    });
    ui.block({
      id: "browser.question",
      title: "Site permission",
      hint: "Asks before an agent uses a site in the browser. Hidden, such requests go unanswered",
      scope: "thread",
      placement: { slot: "thread.dock", order: 20 },
      when: ({ thread }) => !thread.archived,
      render: SiteQuestionCard,
    });
    ui.fileAction({
      id: "browser.open-file",
      // Next to the switch between a page's preview and its source.
      order: 0,
      when: offersFile,
      render: OpenFileButton,
      previewNote: PreviewNote,
    });
    ui.settingsSection({
      id: BROWSER_SETTINGS,
      order: 40,
      title: "Browser",
      hint: "The pages beside a thread: whose sign-ins it uses and what agents may do there.",
      render: BrowserSettings,
    });
    ui.threadBadge({ id: "browser.agent", order: 0, render: PageBadge });
    ui.layer({ id: "browser.pages", order: 0, render: PageLayer });
    ui.linkTarget({
      id: "browser",
      order: 0,
      title: "Open beside the thread",
      icon: GlobeIcon,
      // Who has hidden the browser has another one for links.
      takes: (url) => opensBeside(url, browserProfiles().links) && placementOf(block, store().getState().blockLayout).slot !== null,
      open: openLink,
    });

    let told = "";
    const tellShortcuts = () => {
      const shortcuts = [...BROWSER_KEYS, ...windowShortcuts(ui.getSnapshot())];
      if (told === shortcuts.join()) return;
      told = shortcuts.join();
      browser.setShortcuts(shortcuts).catch((error) => console.error("the browser's keys:", error));
    };
    tellShortcuts();
    const stopUi = ui.subscribe(tellShortcuts);
    const stopPages = startPages();
    const stopAgents = startAgents();
    return () => {
      stopUi();
      stopPages();
      stopAgents();
    };
  },
};
