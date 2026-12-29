import { createContext, use } from "react";

/** The files of the review are gone with its worktree: what was said can be read, not acted on. */
export const ReadOnlyContext = createContext(false);

export const useReadOnly = (): boolean => use(ReadOnlyContext);
