import { useCallback, useEffect, useState } from "react";

import type { ProjectDiscoverResult } from "../../api/protocol.gen";
import { type Selection, importRequest, initialSelection } from "../../state/setup";
import { store } from "../../state/store";

export type Folders = {
  /** Null while the agents are being asked. */
  found: ProjectDiscoverResult | null;
  error: string | null;
  selection: Selection;
  select: (selection: Selection) => void;
  /** How many folders the selection would import. */
  count: number;
  importing: boolean;
  /** True when the chosen folders are projects now. */
  importChosen: () => Promise<boolean>;
  reload: () => void;
};

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** The folders the agents remember, asked of them once, and which of them are chosen. */
export function useFolders(): Folders {
  const [found, setFound] = useState<ProjectDiscoverResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selection, select] = useState<Selection>(new Set<string>());
  const [importing, setImporting] = useState(false);
  const [asked, setAsked] = useState(0);

  useEffect(() => {
    let stale = false;
    setFound(null);
    setError(null);
    store()
      .api.call("project.discover", {})
      .then((result) => {
        if (stale) return;
        setFound(result);
        select(initialSelection(result.folders));
      })
      .catch((failure) => !stale && setError(message(failure)));
    return () => {
      stale = true;
    };
  }, [asked]);

  const chosen = importRequest(found?.folders ?? [], selection);
  const importChosen = async () => {
    setImporting(true);
    setError(null);
    try {
      await store().api.call("project.import", { folders: chosen });
      return true;
    } catch (failure) {
      setError(message(failure));
      return false;
    } finally {
      setImporting(false);
    }
  };
  const reload = useCallback(() => setAsked((count) => count + 1), []);

  return { found, error, selection, select, count: chosen.length, importing, importChosen, reload };
}
