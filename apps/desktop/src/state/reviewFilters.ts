// What of a list of reviews is shown: the filters picked on each tab, what there is to pick,
// and how many reviews each choice would show.

import type { ReviewSummary } from "../api/protocol.gen";
import type { ReviewEntry, ReviewTab } from "./reviews";

export const FILTER_IDS = ["approvals", "myApproval", "checks", "drafts", "repository", "author"] as const;
export type FilterId = (typeof FILTER_IDS)[number];

/** What is picked; a filter with nothing picked is absent. */
export type ReviewFilters = Readonly<Partial<Record<FilterId, readonly string[]>>>;

type Choice = { value: string; label: string; chip: string };

type Filter = {
  title: string;
  /** Null when it is not known or makes no sense: then no choice of the filter shows it. */
  valueOf: (review: ReviewSummary) => string | null;
  /** Absent when any text may be one. */
  choices?: readonly Choice[];
  /** Picking one lets go of the other. */
  single?: boolean;
};

const FILTERS: Record<FilterId, Filter> = {
  approvals: {
    title: "Approvals",
    valueOf: ({ approvals }) => (approvals ? (approvals.enough ? "approved" : "waiting") : null),
    choices: [
      { value: "approved", label: "Approved", chip: "Approved" },
      { value: "waiting", label: "Not approved yet", chip: "Not approved yet" },
    ],
  },
  myApproval: {
    title: "Your approval",
    valueOf: ({ approvals, standing }) => {
      if (approvals?.by_me == null) return null;
      if (approvals.by_me) return "given";
      // Nobody waits for the author's own.
      return standing === "mine" ? null : "missing";
    },
    choices: [
      { value: "given", label: "You approved", chip: "You approved" },
      { value: "missing", label: "You did not approve", chip: "You did not approve" },
    ],
  },
  checks: {
    title: "Checks",
    valueOf: ({ checks }) => checks ?? "none",
    choices: [
      { value: "passed", label: "Passed", chip: "Checks passed" },
      { value: "failed", label: "Failed", chip: "Checks failed" },
      { value: "running", label: "Running", chip: "Checks running" },
      { value: "stopped", label: "Stopped", chip: "Checks stopped" },
      { value: "none", label: "None", chip: "No checks" },
    ],
  },
  drafts: {
    title: "Drafts",
    valueOf: ({ draft }) => (draft ? "only" : "hidden"),
    choices: [
      { value: "hidden", label: "Hide drafts", chip: "Without drafts" },
      { value: "only", label: "Only drafts", chip: "Only drafts" },
    ],
    single: true,
  },
  repository: { title: "Repository", valueOf: ({ repository }) => repository },
  author: { title: "Author", valueOf: ({ author }) => author },
};

const passes = ({ review }: ReviewEntry, filters: ReviewFilters, except?: FilterId): boolean =>
  FILTER_IDS.every((id) => {
    const picked = filters[id];
    if (!picked || id === except) return true;
    const value = FILTERS[id].valueOf(review);
    return value !== null && picked.includes(value);
  });

export const filtered = (entries: readonly ReviewEntry[], filters: ReviewFilters): ReviewEntry[] =>
  entries.filter((entry) => passes(entry, filters));

export type FilterChoice = {
  value: string;
  label: string;
  /** How many it shows together with the other filters. */
  count: number;
  picked: boolean;
};
export type FilterGroup = { id: FilterId; title: string; choices: FilterChoice[] };

/**
 * The filters worth offering for `all`, the reviews of the tab, with the values found there and
 * those picked. `found` are the ones of them the search leaves, which the counts are of.
 */
export function filterGroups(all: readonly ReviewEntry[], found: readonly ReviewEntry[], filters: ReviewFilters): FilterGroup[] {
  return FILTER_IDS.flatMap((id): FilterGroup[] => {
    const { title, valueOf, choices } = FILTERS[id];
    const picked = filters[id] ?? [];
    const values = all.map(({ review }) => valueOf(review)).filter((value) => value !== null);
    const present = new Set(values);
    const tellsApart = [...present].some((value) => values.filter((other) => other === value).length < all.length);
    if (!tellsApart && picked.length === 0) return [];
    const offered = new Set([...present, ...picked]);
    const others = found.filter((entry) => passes(entry, filters, id));
    const known = choices ?? [...offered].sort((a, b) => a.localeCompare(b)).map((value) => ({ value, label: value }));
    return [
      {
        id,
        title,
        choices: known
          .filter(({ value }) => offered.has(value))
          .map(({ value, label }) => ({
            value,
            label,
            count: others.filter(({ review }) => valueOf(review) === value).length,
            picked: picked.includes(value),
          })),
      },
    ];
  });
}

export function toggleFilter(filters: ReviewFilters, id: FilterId, value: string): ReviewFilters {
  const { [id]: picked = [], ...others } = filters;
  const rest = picked.filter((other) => other !== value);
  const next = rest.length < picked.length ? rest : FILTERS[id].single ? [value] : [...picked, value];
  return next.length > 0 ? { ...others, [id]: next } : others;
}

export type PickedFilter = {
  id: FilterId;
  value: string;
  /** What kind of name it is, when the text alone does not tell. */
  title: string | null;
  text: string;
};

export function pickedFilters(filters: ReviewFilters): PickedFilter[] {
  return FILTER_IDS.flatMap((id) => {
    const { title, choices } = FILTERS[id];
    return (filters[id] ?? []).map((value) => {
      const choice = choices?.find((known) => known.value === value);
      return { id, value, title: choice ? null : title, text: choice?.chip ?? value };
    });
  });
}

export const REVIEW_FILTERS = "qcc.review-filters";

export type FiltersByTab = Readonly<Record<ReviewTab, ReviewFilters>>;

/** What was saved, without anything this version does not know: a filter nobody sees must not hide a review. */
export function readFilters(saved: unknown): FiltersByTab {
  const of = (tab: ReviewTab): ReviewFilters => {
    const filters = fields(fields(saved)[tab]);
    return Object.fromEntries(
      FILTER_IDS.flatMap((id) => {
        const { choices, single } = FILTERS[id];
        const values = Array.isArray(filters[id]) ? (filters[id] as unknown[]) : [];
        const known = values.filter(
          (value): value is string => typeof value === "string" && (!choices || choices.some((choice) => choice.value === value)),
        );
        const picked = [...new Set(known)].slice(0, single ? 1 : undefined);
        return picked.length > 0 ? [[id, picked]] : [];
      }),
    );
  };
  return { forMe: of("forMe"), mine: of("mine"), all: of("all") };
}

const fields = (value: unknown): Record<string, unknown> =>
  typeof value === "object" && value !== null ? (value as Record<string, unknown>) : {};
