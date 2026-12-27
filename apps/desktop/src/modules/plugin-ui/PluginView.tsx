import { useCallback, useEffect, useState } from "react";

import type { Thread } from "../../api/protocol.gen";
import { useMediaQuery } from "../../hooks/use-media-query";
import { NARROW } from "../../state/layout";
import { openSplit, screenHead } from "../../state/pluginNodes";
import { store, useApp } from "../../state/store";
import { uiChangeCount } from "../../state/uiChanges";
import { HeaderActions } from "../../ui/kit/NodeView";
import { NodeView, ScreenHeader } from "../../ui/kit";
import { errorMessage } from "../../util/format";
import { noteDrawn } from "./glance";

/** How deep a tree is searched for an open detail. */
const SPLIT_DEPTH = 12;

export function PluginView({ plugin, view, thread }: { plugin: string; view: string; thread?: Thread }) {
  const [tree, setTree] = useState<unknown>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const threadId = thread?.id;
  // Asked again when the thread settles: its state may have moved.
  const settled = thread ? `${thread.status}:${thread.last_turn_status ?? ""}` : "";
  // And when the plugin says the view shows something else now.
  const changed = useApp((state) => uiChangeCount(state.uiChanges, plugin, view, threadId));

  useEffect(() => {
    let stale = false;
    store()
      .api.call("ui.render", { plugin, view, thread_id: threadId ?? null })
      .then((result) => {
        if (stale) return;
        setTree(result.tree);
        setError(null);
        if (threadId) noteDrawn(plugin, view, threadId, result.tree);
      })
      .catch((error: unknown) => {
        if (!stale) setError(errorMessage(error));
      });
    return () => {
      stale = true;
    };
  }, [plugin, view, threadId, settled, changed]);

  const act = useCallback(
    (action: string, value?: string) => {
      setBusy(true);
      store()
        .api.call("ui.action", { plugin, view, thread_id: threadId ?? null, action, value: value ?? null })
        .then((result) => {
          setTree(result.tree);
          setError(null);
          if (threadId) noteDrawn(plugin, view, threadId, result.tree);
        })
        .catch((error: unknown) => setError(errorMessage(error)))
        .finally(() => setBusy(false));
    },
    [plugin, view, threadId],
  );

  // A phone shows an open detail as a screen of its own, without the one head.
  const phone = useMediaQuery(NARROW);
  const head = thread || (phone && openSplit(tree, SPLIT_DEPTH)) ? null : screenHead(tree);
  const body = (
    <div className="plugin-view" data-screen={thread ? undefined : ""}>
      {error && <div className="notice error">{error}</div>}
      {tree === null && !error ? (
        <p className="hint">Loading…</p>
      ) : (
        <NodeView tree={head ? head.body : tree} onAction={act} busy={busy} plugin={plugin} />
      )}
    </div>
  );
  if (!head) return body;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ScreenHeader
        title={head.title}
        description={head.description}
        actions={<HeaderActions nodes={head.actions} onAction={act} busy={busy} plugin={plugin} />}
      />
      {body}
    </div>
  );
}
