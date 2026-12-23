// Code navigation in the file viewer and diffs, without a language server: occurrences
// of the clicked word, usages across the thread's files (Shift+F12), go to definition via
// tree-sitter tags (Ctrl+click / F12) and a file outline. Built on `ui.sourceDecorator`
// and `ui.fileAction`.

import { SearchIcon } from "lucide-react";

import { isOutsideThread } from "../../state/filePaths";
import type { UiModule } from "../../ui/registry";
import { OutlineButton, hasOutline } from "./Outline";
import { definitionSession, hasDefinitions } from "./definitionSession";
import { occurrencesSession } from "./occurrences";
import { USAGES_TAB, type UsagesTabParams, usagesSession } from "./usages";
import { UsagesTab, usagesTitle } from "./UsagesTab";

export const codeNavModule: UiModule = {
  id: "core.code-nav",
  activate(ui) {
    ui.sourceDecorator({ id: "code-nav.occurrences", order: 0, attach: occurrencesSession });
    // Before the occurrences, so it sees Escape, which they take.
    ui.sourceDecorator({
      id: "code-nav.usages",
      order: -1,
      // The search covers the thread's files, which one outside them is not among.
      when: (document) => !isOutsideThread(document.path),
      attach: (view) =>
        usagesSession(view, (threadId, params) => ui.openTab(threadId, { kind: USAGES_TAB, params })),
    });
    ui.tabKind<UsagesTabParams>({
      kind: USAGES_TAB,
      key: ({ word }) => word,
      title: usagesTitle,
      hint: ({ word }) => `Where “${word}” stands in the thread's files`,
      icon: SearchIcon,
      render: UsagesTab,
    });
    ui.sourceDecorator({ id: "code-nav.definitions", order: 10, when: hasDefinitions, attach: definitionSession });
    ui.fileAction({ id: "code-nav.outline", order: 10, when: hasOutline, render: OutlineButton });
  },
};
