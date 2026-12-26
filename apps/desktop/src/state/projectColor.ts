import type { IconColor, Project, ProjectId } from "../api/protocol.gen";

/** A color picked in a project's dialog and not saved yet; `null` is "no color". */
export type ColorPreview = { id: ProjectId; color: IconColor | null };

/** The color the sidebar fills the project's group with. */
export function shownColor(project: Project, preview: ColorPreview | null): IconColor | null {
  return preview?.id === project.id ? preview.color : (project.color ?? null);
}
