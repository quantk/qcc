import { SquareTerminalIcon } from "lucide-react";
import { Suspense, lazy } from "react";

import { native } from "../../api/platform";
import { focusComposer } from "../../state/composerInput";
import { keyMode } from "../../state/keyMode";
import { store } from "../../state/store";
import { TERMINAL_TAB } from "../../state/terminals";
import type { TabProps, UiModule } from "../../ui/registry";
import { toNormal } from "../vim/dom";
import { EndDialog } from "./EndDialog";
import { NEW_KEY, TERMINAL_KEY } from "./keys";
import { currentTerminal, focusTerminal, idOf, openTerminal, showTerminal, startTerminals } from "./live";
import {
  TerminalBadge,
  TerminalList,
  TerminalMark,
  useTerminalBadge,
  useTerminalHint,
  useTerminalTitle,
  useTerminalsGlance,
} from "./marks";
import { registerTerminalKeys } from "./modeKeys";
import { TerminalQuestionCard } from "./TerminalQuestion";

/** xterm.js comes with the first terminal shown. */
const LazyTab = lazy(() => import("./TerminalTab").then(({ TerminalTab }) => ({ default: TerminalTab })));

const TerminalTab = (props: TabProps) => (
  <Suspense>
    <LazyTab {...props} />
  </Suspense>
);

/** The thread on the screen, unless it is archived. */
function thread(): string | null {
  const { selected, threads } = store().getState();
  return selected !== null && threads[selected] && !threads[selected].archived ? selected : null;
}

/** Vim's NORMAL is where its keys go on from: `H`, `gt`, and `i` for the terminal again. */
function leave(thread: string): void {
  if (keyMode.get().on) toNormal();
  else focusComposer(thread);
}

function goToOrLeave(): void {
  const here = thread();
  if (here === null) return;
  if (document.activeElement?.closest("[data-terminal]")) return leave(here);
  const terminal = currentTerminal(here);
  if (!terminal) return void openTerminal(here);
  if (!focusTerminal(terminal.id)) showTerminal(terminal);
}

/**
 * Shells beside the chat, each in a tab, for the user and the agent alike: they live in the daemon,
 * and the agent reaches the same ones by `qcc terminal`.
 */
export const terminalModule: UiModule = {
  id: "core.terminal",
  activate(ui) {
    // The daemon refuses terminals to remote devices, whose connection is not encrypted.
    if (!native) return;
    ui.block({
      id: "terminal.list",
      title: "Terminal",
      hint: "A shell in the thread's directory, which its agent sees too",
      scope: "thread",
      placement: { slot: "thread.panel", order: 1 },
      icon: SquareTerminalIcon,
      menu: { letter: "T", open: (id) => void openTerminal(id) },
      useGlance: useTerminalsGlance,
      when: (context) => !context.thread.archived,
      render: (context) => <TerminalList thread={context.thread} open={(id) => void openTerminal(id)} />,
    });
    ui.tabKind({
      kind: TERMINAL_TAB,
      key: idOf,
      title: () => "Terminal",
      useTitle: useTerminalTitle,
      useHint: useTerminalHint,
      icon: SquareTerminalIcon,
      mark: TerminalMark,
      useBadge: useTerminalBadge,
      render: TerminalTab,
    });
    ui.block({
      id: "terminal.question",
      title: "Terminal permission",
      hint: "Asks before an agent types in a terminal you opened. Hidden, such requests go unanswered",
      scope: "thread",
      placement: { slot: "thread.dock", order: 21 },
      when: (context) => !context.thread.archived,
      render: TerminalQuestionCard,
      whenCovered: TerminalQuestionCard,
    });
    registerTerminalKeys(ui);
    ui.threadBadge({ id: "terminal.question", order: 1, render: TerminalBadge });
    ui.command({
      id: "terminal.focus",
      title: "Go to the terminal, or back from it",
      shortcut: TERMINAL_KEY,
      enabled: () => thread() !== null,
      run: goToOrLeave,
    });
    ui.command({
      id: "terminal.new",
      title: "New terminal",
      shortcut: NEW_KEY,
      enabled: () => thread() !== null,
      run: () => {
        const here = thread();
        if (here !== null) void openTerminal(here);
      },
    });
    return startTerminals((busy) => ui.showDialog(({ close }) => <EndDialog closed={busy} close={close} />));
  },
};
