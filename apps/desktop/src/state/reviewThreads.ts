// The threads of a review: what the pre-review found, what the user asked or wrote to the author and
// what people say on the code host. A finding or a question whose comment was sent is one thread with the discussion
// the comment began.

import type {
  AskedFinding,
  CheckRun,
  CodePlace,
  DiscussionNote,
  Finding,
  KeptDiscussion,
  KeptDiscussions,
  OwnSeverity,
  ReviewComment,
  ReviewCommentAbout,
  Severity,
  Thread,
  ThreadCheck,
  ThreadId,
} from "../api/protocol.gen";
import { type FindingFilter, type Level, passes } from "./findingFilter";
import { isLive, talkState } from "./reviewTalks";
import { dismissedFindings, findingsOf, isDismissed, isUnderWay, plainTitle, prereviewPhase, prereviewStatus, severities } from "./prereview";
import { checkOf, checkRunOf, isChecking } from "./reviewChecks";
import { isBlank, isDecided, isOwn, needsUser } from "./reviewComments";
import type { QuestionState } from "./reviewQuestions";
import { threadTitle } from "./selectors";

/** Who can read it: everybody on the code host, or the user alone, who may have begun a comment. */
export type Where = "host" | "draft" | "here";

/** What is said in a thread: on the code host, and between the user and the agent. One of them is in sight. */
export type ThreadTab = "host" | "agent";

/** `note`: a plain comment on the code host, which nobody can resolve. */
export type ThreadStatus = "open" | "closed" | "note";

/** What came of a closed thread since. */
export type Since = "changed" | "replied";

/**
 * Who began it, by which it is known while it has no severity. `you`: in words for the author,
 * under a name that is known once the code host was seen to call the user by it.
 */
export type Beginning = { by: "agent" } | { by: "question" } | { by: "you"; name?: string } | { by: "person"; name: string };

export type ReviewThread = {
  /** Of its card; the same once a comment sent from it became a discussion. */
  id: string;
  /** Whatever is kept of it with the review is under one of these. */
  names: readonly string[];
  /** What the user is said to have looked at. */
  about: ReviewCommentAbout;
  finding?: Finding;
  /** The finding a later pre-review does not have, of which nothing but this is left. */
  asked?: AskedFinding;
  /** The comment it began with, which the user wrote by themselves. */
  own?: ReviewComment;
  /** The latest pre-review does not have the finding. */
  gone: boolean;
  questions: readonly Thread[];
  discussion?: KeptDiscussion;
  /** Begun by the user and not sent, or not known to have arrived. */
  drafts: readonly ReviewComment[];
  /** Sent, and not in the discussion as it was last read. */
  sent: readonly ReviewComment[];
  place: CodePlace | null;
  title: string;
  begun: Beginning;
  /** How serious it is: as the user says, or else as the agent does of a finding. */
  severity?: Severity;
  /** The user said so, or that it has none. */
  rated: boolean;
  /** What the agent says or said of the finding. */
  agents?: Severity;
  /** It is a discussion that was not begun by a finding or a question of the user. */
  foreign: boolean;
  /** Whose words the title is, if they are not the user's or their agent's. */
  author?: string;
  status: ThreadStatus;
  where: Where;
  /** Of a closed one. */
  since: readonly Since[];
  /** What an agent last said of it, having compared it with the code. */
  check?: ThreadCheck;
  /** That was at a commit before the one shown. */
  stale: boolean;
  /** An agent is to say it anew. */
  checking: boolean;
  /** It stands otherwise than before by that, and the user has not looked since. */
  turned: boolean;
  /** A check of this thread alone that is under way, or came to nothing. */
  run?: CheckRun;
  /** Something in it the user has not seen, in one of its parts or in the card itself. */
  news: boolean;
  /** Which of its parts has it: what others wrote, and what the agent answered. */
  newsIn: Readonly<Record<ThreadTab, boolean>>;
  /** Closed, and what came of it since was not looked at, or that it is relevant after all. */
  unlooked: boolean;
  /** It is to be told to the daemon that the user looks at it, with that part in sight. */
  unmarked: Readonly<Record<ThreadTab, boolean>>;
};

const NO_THREADS: readonly Thread[] = [];
export const NOTHING_KEPT: KeptDiscussions = {};

const findingKey = (id: string) => `finding:${id}`;
const questionKey = (id: ThreadId) => `question:${id}`;
const discussionKey = (id: string) => `discussion:${id}`;
const commentKey = (id: string) => `comment:${id}`;

/** The thread a comment of the user begins. */
export const ownThread = commentKey;

/** The code host lists a new comment some moments after it took it. */
const LISTED_MS = 60_000;

type Group = {
  key: string;
  finding?: Finding;
  asked?: AskedFinding;
  own?: ReviewComment;
  gone: boolean;
  /** By the user, who does not lose it when the agent has it no more. */
  rated?: boolean;
  questions: Thread[];
  comments: ReviewComment[];
  discussion?: KeptDiscussion;
};

type Reviewed = Pick<Thread, "prereview" | "review_comments" | "review">;

const postedIn = ({ state }: ReviewComment): string | null => (state.kind === "sent" ? (state.posted.discussion ?? null) : null);

/** Every thread there is. `peeked`: gone to, so it is there whatever is left of it. */
export function reviewThreads(props: {
  review: Reviewed;
  questions: readonly Thread[];
  kept: KeptDiscussions;
  peeked?: string | null;
}): ReviewThread[] {
  const { review, questions, kept, peeked = null } = props;
  const { prereview, review_comments: all = [] } = review;
  const comments = all.filter((comment) => !isBlank(comment));
  const discussions = new Map(kept.discussions?.map((one) => [one.discussion.id, one]));
  const groups = new Map<string, Group>();
  const group = (key: string): Group => {
    const known = groups.get(key) ?? { key, gone: false, questions: [], comments: [] };
    groups.set(key, known);
    return known;
  };
  for (const finding of findingsOf(prereview)) group(findingKey(finding.id)).finding = finding;
  const ofFinding = (id: string, asked?: AskedFinding, finding?: Finding): Group => {
    const known = group(findingKey(id));
    if (known.finding) return known;
    known.gone = true;
    known.asked ??= asked;
    known.finding = finding;
    return known;
  };

  // A discussion stands in one thread: with what the user sent it from, else with the finding the
  // agent says it is about, else by itself.
  const owners = new Map<string, Group>();
  const take = (discussion: string | null | undefined, owner: Group) => {
    const found = discussion ? discussions.get(discussion) : undefined;
    if (!discussion || !found || owner.discussion || owners.has(discussion)) return;
    owner.discussion = found;
    owners.set(discussion, owner);
  };
  const asked = new Map<ThreadId, Group>();
  const begun = new Set(comments.filter(isOwn).map(({ id }) => id));
  for (const question of questions) {
    const { finding, discussion, about_comment: comment } = question.question ?? {};
    if (!finding && discussion && discussions.has(discussion)) continue;
    const into = finding ? ofFinding(finding.id, finding) : group(comment && begun.has(comment) ? commentKey(comment) : questionKey(question.id));
    into.questions.push(question);
    asked.set(question.id, into);
  }
  for (const comment of comments) {
    const { subject } = comment;
    if (subject.kind === "discussion") continue;
    if (subject.kind === "own") {
      const key = commentKey(comment.id);
      // Put aside, or deleted on the code host, it leaves what was asked about it.
      if (!groups.has(key) && (!isDecided(comment) || isDeleted(comment, kept))) continue;
      const into = group(key);
      into.own = comment;
      if (isDecided(comment)) into.comments.push(comment);
      take(postedIn(comment), into);
      continue;
    }
    if (!isDecided(comment)) {
      // Put aside just now: its card is not to go from under the hand.
      if (subject.kind === "finding" && subject.finding.id === peeked) ofFinding(peeked, undefined, subject.finding);
      continue;
    }
    const into = subject.kind === "finding" ? ofFinding(subject.finding.id, undefined, subject.finding) : (asked.get(subject.thread) ?? group(questionKey(subject.thread)));
    into.comments.push(comment);
    take(postedIn(comment), into);
  }
  for (const { finding } of Object.values(kept.severities ?? {})) {
    // Where it is about a discussion, that is what stays, and it has the severity too.
    if (finding && !(finding.discussion && discussions.has(finding.discussion))) ofFinding(finding.id, undefined, finding).rated = true;
  }
  for (const finding of findingsOf(prereview)) take(finding.discussion, group(findingKey(finding.id)));
  const ofDiscussion = (id: string): Group => {
    const owner = owners.get(id) ?? group(discussionKey(id));
    owner.discussion ??= discussions.get(id);
    return owner;
  };
  for (const id of discussions.keys()) ofDiscussion(id);
  for (const question of questions) {
    const { finding, discussion } = question.question ?? {};
    if (!finding && discussion && discussions.has(discussion)) ofDiscussion(discussion).questions.push(question);
  }
  for (const comment of comments) {
    if (comment.subject.kind !== "discussion" || !isDecided(comment)) continue;
    // Of one deleted on the code host only what was not sent is left to the user.
    if (!discussions.has(comment.subject.discussion) && comment.state.kind === "sent") continue;
    ofDiscussion(comment.subject.discussion).comments.push(comment);
  }

  return [...groups.values()].flatMap((one) => (isLeftOver(one, review, peeked) ? [] : [threadOf(one, review, kept)]));
}

/** Not where it was put, by a reading long enough after. */
function isDeleted(comment: ReviewComment, { read_at: readAt, cut, discussions = [] }: KeptDiscussions): boolean {
  const { state } = comment;
  const posted = postedIn(comment);
  if (state.kind !== "sent" || posted === null || cut || readAt == null) return false;
  return readAt > state.at + LISTED_MS && !discussions.some(({ discussion }) => discussion.id === posted);
}

/** A finding that is no more and that the user was through with. */
function isLeftOver({ key, gone, rated, questions, comments, discussion }: Group, { prereview }: Reviewed, peeked: string | null): boolean {
  if (!gone || rated || comments.length > 0 || discussion) return false;
  const id = key.slice(findingKey("").length);
  return id !== peeked && (questions.length === 0 || (isDismissed(prereview, id) && talkState(questions) === "done"));
}

function threadOf(group: Group, review: Reviewed, kept: KeptDiscussions): ReviewThread {
  const { key, finding, asked, own: written, gone, questions, discussion } = group;
  const foreign = key.startsWith(discussionKey(""));
  const id = foreign || written ? key : key.slice(key.indexOf(":") + 1);
  const said = discussion?.discussion;
  const notes = said?.notes ?? [];
  const sent = group.comments.filter(({ state }) => state.kind === "sent" && !notes.some(({ id }) => id === state.posted.id));
  const drafts = group.comments.filter((comment) => comment.state.kind !== "sent");
  const isPublic = said !== undefined || group.comments.some(({ state }) => state.kind !== "draft");
  const where = isPublic ? "host" : drafts.length > 0 ? "draft" : "here";

  const findingId = finding?.id ?? asked?.id;
  const own = foreign ? undefined : key;
  const canClose = said?.resolution != null;
  const closed = canClose
    ? said.resolution?.resolved === true
    : findingId !== undefined
      ? isDismissed(review.prereview, findingId)
      : !foreign && talkState(questions) === "done";
  const status = closed ? "closed" : said && !canClose && foreign ? "note" : "open";

  const looks = [said && discussionKey(said.id), own].flatMap((name) => (name && kept.seen?.[name] ? [kept.seen[name]] : []));
  const looked = Math.max(0, ...looks.map(({ at = 0 }) => at));
  const heard = Math.max(0, ...looks.map(({ at = 0, agent_at }) => agent_at ?? at));
  const until = (said && kept.seen?.[discussionKey(said.id)]?.until) ?? 0;
  const answered = Math.max(0, ...questions.map((question) => (question.last_turn_status ? (question.last_turn_at ?? 0) : 0)));
  const theirs = notes.findLast((note) => !note.mine)?.at ?? 0;
  const mine = notes.findLast((note) => note.mine)?.at ?? 0;
  const names = [...new Set([key, ...questions.map(({ id }) => questionKey(id)), ...(said ? [discussionKey(said.id)] : [])])];
  const check = checkOf(kept, names);
  const run = checkRunOf(kept, names);
  const newAnswer = looked > 0 && answered > heard && !isLive(talkState(questions));
  const how = closed ? kept.closed?.[canClose ? discussionKey(said!.id) : (own ?? "")] : undefined;
  // Closing it is an answer to all that was known by then.
  const turned = (check?.turned_at ?? 0) > Math.max(looked, how?.at ?? 0);
  const newsIn = { host: theirs > until, agent: newAnswer };
  const isNew = (turned && !closed) || (!gone && finding !== undefined && looked === 0 && !closed && isLater(finding));
  const news = newsIn.host || newsIn.agent || isNew;

  const replied = how !== undefined && theirs > Math.max(how.at, mine);
  const since: Since[] = [...(how?.changed ? (["changed"] as const) : []), ...(replied ? (["replied"] as const) : [])];
  const again = closed && turned && check?.verdict === "relevant";
  const unlooked = (replied && theirs > until) || again;
  const head = review.review?.head;
  const lastSeen = looks.toSorted((a, b) => (b.at ?? 0) - (a.at ?? 0))[0];
  const seenHere = looked > 0 && lastSeen?.head === head;

  // One deleted on the code host is known to nobody but its draft.
  const isMarkable = said !== undefined || !foreign;
  const unseen = isNew || again || !seenHere;

  const [first] = group.comments;
  const place =
    finding?.place ??
    questions.find(({ question }) => question?.place)?.question?.place ??
    (written?.subject.kind === "own" ? written.subject.place : null) ??
    (first && first.subject.kind !== "finding" ? first.subject.place : null) ??
    discussion?.code ??
    null;
  const opening = notes[0];
  const title = titleOf(group);
  const begun = begunBy(group, opening, kept.me ?? undefined);
  const rating = ownSeverity(kept, names);
  const severity = rating ? (rating.severity ?? undefined) : finding?.severity;
  const agents = finding?.severity ?? rating?.finding?.severity;
  return {
    id,
    names,
    about: said
      ? { discussion: said.id }
      : findingId !== undefined
        ? { finding: findingId }
        : foreign
          ? { discussion: key.slice(discussionKey("").length) }
          : written
            ? { comment: written.id }
            : { question: id },
    finding,
    asked,
    own: written,
    gone,
    questions: questions.length > 0 ? questions : NO_THREADS,
    discussion,
    drafts,
    sent,
    place,
    title,
    begun,
    ...(severity ? { severity } : {}),
    rated: rating !== undefined,
    ...(agents ? { agents } : {}),
    foreign,
    ...(begun.by === "person" ? { author: begun.name } : {}),
    status,
    where,
    since,
    ...(check ? { check } : {}),
    stale: check !== undefined && check.head !== head,
    checking: isChecking(kept, names),
    turned,
    ...(run ? { run } : {}),
    news,
    newsIn,
    unlooked: unlooked || (how?.changed === true && !seenHere),
    unmarked: { host: isMarkable && (unseen || newsIn.host), agent: isMarkable && (unseen || newsIn.agent) },
  };
}

/** What is kept under any of the names; the latest, if it was said more than once. */
function ownSeverity({ severities = {} }: KeptDiscussions, names: readonly string[]): OwnSeverity | undefined {
  return names.flatMap((name) => severities[name] ?? []).toSorted((a, b) => b.at - a.at)[0];
}

function begunBy({ key, own }: Group, opening: DiscussionNote | undefined, me: string | undefined): Beginning {
  if (key.startsWith(findingKey(""))) return { by: "agent" };
  if (own) return { by: "you", name: me };
  if (key.startsWith(questionKey(""))) return { by: "question" };
  return opening && !opening.mine ? { by: "person", name: opening.author } : { by: "you", name: opening?.author ?? me };
}

/**
 * Of the first pre-review everything is new. The number of the run is what its id begins with,
 * and `c` what a check added.
 */
const isLater = ({ id }: Finding): boolean => id.startsWith("c") || Number.parseInt(id, 10) > 1;

function titleOf({ finding, asked, own, questions, comments, discussion }: Group): string {
  const named = finding ?? asked;
  if (named) return plainTitle(named);
  if (own) return firstLine(discussion?.discussion.notes[0]?.text ?? own.text ?? "") || "Your comment";
  if (questions[0] && questions[0].question?.discussion == null) return threadTitle(questions[0]);
  return firstLine(discussion?.discussion.notes[0]?.text ?? comments[0]?.text ?? "") || "Your comment";
}

/** The first line that says something, without its Markdown. */
export function firstLine(text: string): string {
  const line = text.split("\n").find((line) => /[\p{L}\p{N}]/u.test(line) && !line.startsWith("```")) ?? text.trim();
  return line
    .replace(/^[\s>#*+-]+/, "")
    .replaceAll(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replaceAll(/[`*]/g, "")
    .trim();
}

/**
 * What the user has not dealt with: the next word in it is theirs. What was said to the author
 * comes back to them once a check says that nothing is left to wait for.
 */
export function isLeft(thread: ReviewThread): boolean {
  const { status, where, discussion, finding, news, check, turned } = thread;
  if (status !== "open") return false;
  if (thread.drafts.length > 0) return turned;
  if (where === "host") {
    if (thread.sent.length > 0) return turned;
    const settled = check?.verdict != null && check.verdict !== "relevant" && closingOf(thread) !== null;
    return turned || settled || discussion?.discussion.notes.at(-1)?.mine === false;
  }
  return (finding !== undefined && !thread.gone) || news;
}

/** The severity it is counted and hidden by. What an agent said of a finding that is no more does not count. */
export const levelOf = ({ severity, gone, rated }: ReviewThread): Severity | undefined => (gone && !rated ? undefined : severity);

/**
 * A severity the agent gave hides only findings nothing else is said of. One the user gave hides
 * the thread whatever it is, unless something in it waits for them.
 */
export function isShown(thread: ReviewThread, filter: FindingFilter, peeked: string | null): boolean {
  const { status, where, questions, drafts, news, unlooked, rated } = thread;
  const level = levelOf(thread);
  if (!level || thread.id === peeked || passes(filter, level)) return true;
  const state = talkState(questions);
  if (rated) return drafts.length > 0 || news || unlooked || isLive(state) || state === "failed" || (where === "host" && isLeft(thread));
  return status === "closed" ? isLive(state) : where !== "here" || state !== null;
}

/** The severities there are, with how many threads have each, closed ones too, which stay in the code. */
export function levelsOf(threads: readonly ReviewThread[]): Level[] {
  const all = threads.map(levelOf);
  return severities.flatMap((severity) => {
    const count = all.filter((level) => level === severity).length;
    return count > 0 ? [{ severity, count }] : [];
  });
}

/** Who spoke last where everybody reads it, and when; null while nobody did. */
export function lastSaid({ discussion, sent }: Pick<ReviewThread, "discussion" | "sent">): { name: string | null; at: number } | null {
  const last = discussion?.discussion.notes.at(-1);
  const mine = Math.max(0, ...sent.flatMap(({ state }) => (state.kind === "sent" ? [state.at] : [])));
  if (mine > (last?.at ?? 0)) return { name: null, at: mine };
  return last ? { name: last.mine ? null : last.author, at: last.at } : null;
}

/** The last one who wrote there but for the user: whom an answer is to. */
export function answersTo({ discussion }: ReviewThread): string | undefined {
  return discussion?.discussion.notes.findLast((note) => !note.mine)?.author;
}

/** How many messages the code host has. */
export const messagesThere = ({ discussion, sent }: Pick<ReviewThread, "discussion" | "sent">): number => (discussion?.discussion.notes.length ?? 0) + sent.length;

/** How many the user and the agent wrote to each other. */
export function messagesHere(questions: readonly Thread[]): number {
  return questions.reduce((sum, { usage, status, queued_inputs: queued = 0 }) => {
    const { turns_completed: answered = 0, turns_failed: failed = 0, turns_interrupted: stopped = 0 } = usage ?? {};
    const asked = answered + failed + stopped + (status === "active" ? 1 : 0) + queued;
    return sum + Math.max(1, asked) + answered;
  }, 0);
}

/** `resolve`: everybody sees it closed. `skip`: only the user does. */
export type Closing = { how: "resolve" | "skip"; closed: boolean; blocked?: string };

const NOT_YET: Partial<Record<QuestionState, string>> = {
  working: "The agent is still answering: skip it after that",
  waiting: "The agent waits for your answer: answer or stop it first",
  limited: "The agent goes on when the usage limit resets: skip it after that",
};

/** Null when there is nothing the user can close it by. */
export function closingOf(thread: ReviewThread): Closing | null {
  const { discussion, status, questions, finding, where } = thread;
  const closed = status === "closed";
  if (discussion?.discussion.resolution) return discussion.discussion.may_resolve ? { how: "resolve", closed } : null;
  if (!closed && where === "host" && !discussion) return null;
  if (thread.foreign || (!finding && !thread.asked && questions.length === 0)) return null;
  const state = talkState(questions);
  return { how: "skip", closed, ...(closed || state === null || !NOT_YET[state] ? {} : { blocked: NOT_YET[state] }) };
}

/** Unfolded before the user folds or unfolds it: something in it waits for them. */
export const opensByItself = ({ drafts, questions, status }: ReviewThread): boolean =>
  drafts.some(needsUser) || (status !== "closed" && talkState(questions) === "waiting");

export type PlaceFilter = "all" | "host" | "here";

export const isIn = (filter: PlaceFilter, { where }: ReviewThread): boolean => filter === "all" || (filter === "host") === (where === "host");

/** How the review stands, in a word or two. */
export function reviewStatus(review: Thread, threads: readonly ReviewThread[]): string {
  const phase = prereviewPhase(review);
  if (isUnderWay(phase) || phase === "limited") return prereviewStatus(review);
  const open = threads.filter(({ status }) => status === "open").length;
  return open > 0 ? `${open} open` : threads.length > 0 ? "none open" : "";
}

export type FileMark = {
  count: number;
  /** Where a press leads: what is new, then the most serious. */
  first: ReviewThread;
  worst?: Severity;
  state: QuestionState | null;
  news: boolean;
};

/** What each file has of the open threads. */
export function fileMarks(threads: readonly { thread: ReviewThread; path: string | null }[]): Map<string, FileMark> {
  const files = new Map<string, ReviewThread[]>();
  for (const { thread, path } of threads) {
    if (path === null || (thread.status !== "open" && !thread.news)) continue;
    files.set(path, [...(files.get(path) ?? []), thread]);
  }
  const rank = ({ news, severity }: ReviewThread) => (news ? 0 : 10) + (severity ? severities.indexOf(severity) : 5);
  return new Map(
    [...files].map(([path, here]) => {
      // What the agent said counts until the user decides on it, what the user said as long as it is open.
      const undecided = here.flatMap((thread) => (thread.severity && (thread.rated || isLeft(thread)) ? [thread.severity] : []));
      return [
        path,
        {
          count: here.length,
          first: here.toSorted((a, b) => rank(a) - rank(b))[0]!,
          worst: severities.find((severity) => undecided.includes(severity)),
          state: talkState(here.flatMap(({ questions }) => questions)),
          news: here.some(({ news }) => news),
        },
      ];
    }),
  );
}

/** Findings of the latest result the user put aside: a thread for each. */
export function skippedFindings(threads: readonly ReviewThread[], review: Pick<Thread, "prereview">): readonly ReviewThread[] {
  const skipped = new Set(dismissedFindings(review.prereview).map(({ id }) => id));
  return threads.filter(({ finding, status, where }) => status === "closed" && where !== "host" && finding && skipped.has(finding.id));
}
