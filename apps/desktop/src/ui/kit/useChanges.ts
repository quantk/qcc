// One reader per thread, shared by every view of its changes.

import { useEffect, useMemo, useSyncExternalStore } from "react";

import type { ChangeScope, Thread } from "../../api/protocol.gen";
import { type ChangesApi, ChangesReaders, type ChangesState, EMPTY, ThreadChangesReader, totals } from "../../state/changes";
import { settledEdits } from "../../state/stats";
import { store, useApp } from "../../state/store";
import { errorMessage } from "../../util/format";

/** Edits in a burst land within moments of each other; one read covers them. */
const SETTLE_MS = 800;

/** A view that opens within this of the last read shows what that read found. */
const FRESH_MS = 2000;

const api: ChangesApi = {
  changes: (id, scope) =>
    store()
      .api.call("thread.changes", { thread_id: id, renames: true, ...(scope.kind === "all" ? {} : { scope }) })
      .then(({ changes }) => changes),
  diff: (params) => store().api.call("thread.diff", params),
};

const readers = new ChangesReaders((threadId) => new ThreadChangesReader(threadId, api, errorMessage));

/** Of what is new since a commit, by the thread and the commit. */
const sinceReaders = new ChangesReaders((key) => {
  const [threadId, revision] = key.split(" ") as [string, string];
  const reader = new ThreadChangesReader(threadId, api, errorMessage);
  reader.setScope({ kind: "since", revision });
  return reader;
});

const never = () => () => {};
const nothing = () => EMPTY;

/** The part of the change that is new since that commit, read as long as there is one. */
export function useChangesSince(thread: Thread, revision: string | null): { reader: ThreadChangesReader; state: ChangesState } | null {
  const key = revision && `${thread.id} ${revision}`;
  const reader = key ? sinceReaders.get(key) : null;
  useEffect(() => (key ? sinceReaders.hold(key)[1] : undefined), [key]);
  const state = useSyncExternalStore(reader?.subscribe ?? never, reader?.getState ?? nothing);
  const head = thread.review?.head ?? "";
  useEffect(() => reader?.follow(head, SETTLE_MS), [reader, head]);
  return useMemo(() => reader && { reader, state }, [reader, state]);
}

function useReader(threadId: string): ThreadChangesReader {
  const reader = readers.get(threadId);
  useEffect(() => readers.hold(threadId)[1], [threadId]);
  return reader;
}

/** What was read of the thread's changes already, null before; reads nothing itself. */
export function useKnownChanges(threadId: string) {
  const reader = readers.get(threadId);
  return useSyncExternalStore(reader.subscribe, reader.getState).changes;
}

/**
 * The list of files is read again when the agent settles an edit or a command, when a turn
 * ends, when a review moves to another commit, and on `reload`; each file's diff is read when a view shows it (`reader.want`).
 */
export function useChanges(thread: Thread) {
  const reader = useReader(thread.id);
  const state = useSyncExternalStore(reader.subscribe, reader.getState);
  const active = thread.status === "active";
  const entries = useApp((app) => app.timelines[thread.id]?.entries);
  const steps = useApp((app) => app.timelines[thread.id]?.steps);
  // A sub-agent's edits change the files too.
  const edits = useMemo(
    () => settledEdits(entries ?? []) + settledEdits(Object.values(steps ?? {}).flat()),
    [entries, steps],
  );

  // A view opening reads the list afresh, unless another view just did.
  useEffect(() => reader.refresh(FRESH_MS), [reader]);
  // Later reads wait for a burst of edits to pass; views that saw the same edits read once.
  const head = thread.review?.head ?? "";
  useEffect(() => reader.follow(`${active}:${edits}:${head}`, SETTLE_MS), [reader, active, edits, head]);

  const sum = useMemo(() => totals(state.changes), [state.changes]);
  return {
    reader,
    state,
    changes: state.changes,
    error: state.error,
    loading: state.loading,
    active,
    totals: sum,
    reload: () => reader.reload(),
    setScope: (scope: ChangeScope) => reader.setScope(scope),
  };
}
