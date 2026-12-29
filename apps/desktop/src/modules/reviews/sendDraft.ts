// Sends one comment as it reads on the screen, from its card or right from the field it was typed in.

import type { CommentTarget, Thread, ThreadId } from "../../api/protocol.gen";
import { talkDraft, talkKey, updateTalkDraft, useTalkDraft } from "../../state/askDrafts";
import { store } from "../../state/store";

const sendKey = (review: ThreadId, comment: string): string => `${talkKey(review, comment)}/send`;

/** Why it did not leave, if qcc itself refused; what came of it on the code host is in the comment. */
export function useSendState(review: ThreadId, comment: string): { sending: boolean; refused: string | undefined } {
  const { sending = false, error } = useTalkDraft(sendKey(review, comment));
  return { sending, refused: error };
}

/** `before`: saves what is still in a field; false when that failed. */
export async function sendDraft(review: Thread, comment: string, target: CommentTarget, before?: () => Promise<boolean>): Promise<void> {
  const key = sendKey(review.id, comment);
  const head = review.review?.head;
  if (!head || talkDraft(key).sending) return;
  updateTalkDraft(key, { sending: true, error: undefined });
  let refused: string | null = null;
  if (!before || (await before())) {
    const kept = store().getState().threads[review.id]?.review_comments?.find(({ id }) => id === comment);
    refused = await store().sendComment({ thread_id: review.id, comment, head, text: kept?.text ?? "", target });
  }
  updateTalkDraft(key, { sending: false, error: refused ?? undefined });
}
