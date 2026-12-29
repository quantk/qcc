// Whether the user approves of the change under review, as the code host has it. The daemon keeps
// no copy: it is asked when the review opens or moves on, and when the user comes back to the window.

import { useCallback, useEffect, useRef, useState } from "react";

import type { ApprovalOutcome, ReviewApproval, Thread, ThreadId } from "../../api/protocol.gen";
import { store, useApp } from "../../state/store";
import { reviews } from "./reader";

export type Approval = {
  /** The code host takes approvals from here at all. */
  offered: boolean;
  /** Null until it is known. */
  now: ReviewApproval | null;
  error: string | null;
  read: () => Promise<void>;
  /** Approves of that commit, or without one takes the approval back. */
  decide: (head: string | null) => Promise<ApprovalOutcome>;
  deciding: boolean;
};

type Known = { of: ThreadId; now: ReviewApproval | null; error: string | null };

export function useApproval({ id, review, environment, review_submission: submission }: Thread): Approval {
  const connected = useApp((state) => state.daemon.status === "connected");
  const approves = useApp((state) => state.allPlugins.find((plugin) => plugin.id === review?.plugin)?.review_source?.approves === true);
  const offered = approves && environment?.state === "ready";
  const [kept, setKnown] = useState<Known>({ of: id, now: null, error: null });
  const known = kept.of === id ? kept : { of: id, now: null, error: null };
  const [deciding, setDeciding] = useState(false);
  /** An answer to an earlier question says nothing of what was done since. */
  const latest = useRef(0);

  const read = useCallback(async () => {
    const mine = ++latest.current;
    const answer = await store().reviewApproval(id);
    if (mine !== latest.current) return;
    setKnown((before) =>
      "approval" in answer
        ? { of: id, now: answer.approval, error: null }
        : { of: id, now: before.of === id ? before.now : null, error: answer.error },
    );
  }, [id]);

  const head = review?.head;
  const sent = submission?.state.kind === "sending" ? null : submission?.at;
  useEffect(() => {
    if (offered && connected && sent !== null) void read();
  }, [offered, connected, read, head, sent]);
  useEffect(() => {
    if (!offered) return;
    const back = () => document.visibilityState === "visible" && void read();
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", back);
    return () => {
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", back);
    };
  }, [offered, read]);

  const decide = async (commit: string | null) => {
    const mine = ++latest.current;
    setDeciding(true);
    const { outcome, approval } = await store().decideReview(id, commit);
    setDeciding(false);
    if (approval && mine === latest.current) setKnown({ of: id, now: approval, error: null });
    // The list tells whose move it is by the approvals.
    void reviews.refresh("involvingMe", { fresh: true });
    return outcome;
  };
  return { offered, now: known.now, error: known.error, read, decide, deciding };
}
