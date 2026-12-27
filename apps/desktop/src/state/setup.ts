// Choosing which of the folders the agents remember become projects.

import type { FoundFolder, ProjectImportFolder } from "../api/protocol.gen";

export type Selection = ReadonlySet<string>;

/** Folders already in a project are listed apart and cannot be chosen. */
export function splitFolders(folders: readonly FoundFolder[]): { offered: FoundFolder[]; added: FoundFolder[] } {
  return {
    offered: folders.filter((folder) => !folder.project),
    added: folders.filter((folder) => folder.project),
  };
}

/** What was used lately is chosen to begin with. */
export function initialSelection(folders: readonly FoundFolder[]): Selection {
  return new Set(folders.filter((folder) => folder.recent && !folder.project).map((folder) => folder.path));
}

/** The folders whose name or path has every word of the search. */
export function searchFolders(folders: readonly FoundFolder[], query: string): FoundFolder[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return folders.filter((folder) => {
    const text = `${folder.name}\n${folder.path}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}

export function toggled(selection: Selection, path: string, chosen: boolean): Selection {
  const next = new Set(selection);
  if (chosen) next.add(path);
  else next.delete(path);
  return next;
}

/** Chooses or drops every folder on screen; those a search hides keep their mark. */
export function toggledAll(selection: Selection, shown: readonly FoundFolder[], chosen: boolean): Selection {
  return shown.reduce((next, folder) => toggled(next, folder.path, chosen), selection);
}

/** How the "Select all" box stands for the folders on screen. */
export function allState(selection: Selection, shown: readonly FoundFolder[]): "all" | "some" | "none" {
  const chosen = shown.filter((folder) => selection.has(folder.path)).length;
  if (chosen === 0) return "none";
  return chosen === shown.length ? "all" : "some";
}

export function importRequest(folders: readonly FoundFolder[], selection: Selection): ProjectImportFolder[] {
  return folders
    .filter((folder) => !folder.project && selection.has(folder.path))
    .map(({ path, name }) => ({ path, name }));
}

export function sessionsLabel(sessions: number | null | undefined): string | null {
  if (sessions === null || sessions === undefined) return null;
  return sessions === 1 ? "1 session" : `${sessions} sessions`;
}
