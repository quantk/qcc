// Projects are named sets of repositories and folders that threads are grouped by; the daemon keeps them.

import { ArchiveIcon, FolderPlusIcon, Settings2Icon } from "lucide-react";

import type { ThreadId } from "../../api/protocol.gen";
import { baseName, plural } from "../../util/format";
import { showsAllArchived, showsArchived } from "../../state/selectors";
import { store } from "../../state/store";
import { type UiModule, ui } from "../../ui/registry";
import { MoveThreadDialog } from "./MoveThreadDialog";
import { openProject } from "./open";

export function openMoveThread(threadId: ThreadId) {
  ui.showDialog(({ close }) => <MoveThreadDialog threadId={threadId} close={close} />);
}

export const projectsModule: UiModule = {
  id: "core.projects",
  activate(registry) {
    const connected = () => store().getState().daemon.status === "connected";
    registry.command({ id: "project.new", title: "New project", enabled: connected, run: () => openProject() });
    registry.groupAction({
      id: "edit-project",
      order: 20,
      when: (group) => group.kind === "project",
      label: (group) => (group.kind === "project" ? `Edit ${group.project.name}` : "Edit project"),
      title: "Project settings: name, folders and more",
      icon: Settings2Icon,
      run: (group) => {
        if (group.kind === "project") openProject(group.project);
      },
    });
    registry.groupAction({
      id: "folder-to-project",
      order: 30,
      when: (group) => group.kind === "folder",
      label: (group) => (group.kind === "folder" ? `Make ${baseName(group.folder)} a project` : "Make a project"),
      title: "Make this folder a project",
      icon: FolderPlusIcon,
      onHover: true,
      run: (group) => {
        if (group.kind === "folder") openProject(undefined, { draft: { name: baseName(group.folder), folders: [group.folder] } });
      },
    });
    registry.groupAction({
      id: "group-archived",
      order: 5,
      // With every group's archived threads shown, the global toggle is the one to use.
      when: (group) => group.archived > 0 && !showsAllArchived(store().getState().archivedShown, group.key),
      pressed: (group) => showsArchived(store().getState().archivedShown, group.key),
      label: (group) =>
        `${showsArchived(store().getState().archivedShown, group.key) ? "Hide" : "Show"} ${plural(group.archived, "archived thread")} here`,
      title: "Show or hide the archived threads of this group only",
      icon: ArchiveIcon,
      onHover: true,
      run: (group) => store().toggleArchivedInGroup(group.key),
    });
    registry.threadMenuItem({
      id: "move-to-project",
      title: "Move to project…",
      order: 20,
      group: "edit",
      when: () => store().getState().projects.length > 0,
      run: (thread) => openMoveThread(thread.id),
    });
    registry.command({
      id: "project.move-thread",
      title: "Move this thread to a project…",
      enabled: () => connected() && store().getState().selected !== null,
      run: () => {
        const selected = store().getState().selected;
        if (selected) openMoveThread(selected);
      },
    });
  },
};
