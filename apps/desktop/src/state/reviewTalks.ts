// The user's conversation with the agent in a thread of a review, which may be several questions
// asked apart.

import type { Thread } from "../api/protocol.gen";
import { type QuestionState, mostPressing, questionState } from "./reviewQuestions";

/** How a conversation stands, which may be several questions asked apart; null when there is none. */
export function talkState(questions: readonly Thread[]): QuestionState | null {
  return mostPressing(questions.map(questionState));
}

/** The agent is at it, or goes on by itself or once the user answers: nothing to be done with yet. */
export const isLive = (state: QuestionState | null): boolean => state === "working" || state === "waiting" || state === "limited";

/** The questions to change for all of these to be closed, or open again. An agent at work is let finish. */
export function toClose(questions: readonly Thread[], done: boolean): Thread[] {
  return questions.filter((question) => (question.question?.done ?? false) !== done && !(done && isLive(questionState(question))));
}
