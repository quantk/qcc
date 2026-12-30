// Sends one comment as it reads on the screen, from its card or right from the field it was typed in.

import type { Thread, ThreadId } from "../../api/protocol.gen";
import { talkDraft, talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import type { Destination } from "../../state/reviewComments";
import { store } from "../../state/store";
import { linkOf } from "./link";

const sendKey = (review: ThreadId, comment: string): string => `${talkKey(review, comment)}/send`;

/** Why it did not leave, if qcc itself refused; what came of it on the code host is in the comment. */
export function useSendState(review: ThreadId, comment: string | undefined): { sending: boolean; refused: string | undefined } {
  const { sending = false, error } = useTalkDraft(sendKey(review, comment ?? ""));
  return { sending, refused: error };
}

export async function sendDraft(review: Thread, comment: string, to: Destination): Promise<void> {
  const key = sendKey(review.id, comment);
  const head = review.review?.head;
  const { target } = to;
  if (!head || !target || talkDraft(key).sending) return;
  updateTalkDraft(key, { sending: true, error: undefined });
  const kept = store().getState().threads[review.id]?.review_comments?.find(({ id }) => id === comment);
  const text = kept?.text ?? "";
  const link = await linkOf(review.id, { ...to, unlinked: kept?.unlinked }, text);
  const refused = await store().sendComment({ thread_id: review.id, comment, head, text, target, link });
  updateTalkDraft(key, { sending: false, error: refused ?? undefined });
}
