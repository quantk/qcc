import { BanIcon, FolderIcon, FolderOpenIcon, GitBranchIcon, HistoryIcon, InfoIcon, PlusIcon, XIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { backend } from "../../api/backend";
import { native } from "../../api/platform";
import type { IconColor, Project, ProjectIcon } from "../../api/protocol.gen";
import { defaultProjectName, expandTilde, guessHome, recentFolders, tildePath } from "../../state/folders";
import { store, useApp } from "../../state/store";
import { useUi } from "../../ui/registry";
import { ICON_COLORS, iconColorValue } from "../../ui/kit/ProjectIcon";
import { baseName } from "../../util/format";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Field, FieldDescription, FieldGroup, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { IconPicker, Swatch } from "./IconPicker";
import { useFolderFacts } from "./useFolderFacts";

export function ProjectDialog(props: {
  close: () => void;
  project?: Project;
  draft?: { name: string; folders: string[] };
  /** The id of a project section to show first instead of "General". */
  section?: string;
}) {
  const { project, close } = props;
  const sections = useUi((snapshot) => snapshot.projectSections);
  const threads = useApp((state) => state.threads);
  const [typedName, setTypedName] = useState(project?.name ?? props.draft?.name ?? "");
  const [icon, setIcon] = useState<ProjectIcon | null>(project?.icon ?? null);
  const [color, setColor] = useState<IconColor | null>(project?.color ?? null);
  const [folders, setFolders] = useState<string[]>(project?.folders ?? props.draft?.folders ?? []);
  const [typed, setTyped] = useState("");
  const [pathFocused, setPathFocused] = useState(false);
  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const facts = useFolderFacts(folders);
  const mounted = useRef(false);
  const savingNow = useRef(false);
  // Closed in any way, the sidebar goes back to the saved color, unless a save is on its
  // way: that one ends the preview itself, so the old color does not flash before the answer.
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (project && !savingNow.current) store().dropColorPreview(project.id);
    };
  }, [project?.id]);
  const pickColor = (picked: IconColor | null) => {
    setColor(picked);
    if (project) store().previewColor(project.id, picked);
  };
  const home = useMemo(
    () => guessHome([...Object.values(threads).map((thread) => thread.cwd), ...folders]),
    [threads, folders],
  );

  const add = (paths: string[]) => {
    const absolute = paths.map((path) => expandTilde(path.trim(), home).replace(/(.)\/+$/, "$1"));
    setFolders((current) => [...current, ...absolute.filter((path, index) => path && !current.includes(path) && absolute.indexOf(path) === index)]);
  };

  const browse = async () => {
    const picked = await backend?.openDialog({ directory: true, multiple: true, title: "Folders of the project" });
    if (Array.isArray(picked)) add(picked);
    else if (typeof picked === "string") add([picked]);
  };

  // A folder typed but not added yet still counts.
  const pending = expandTilde(typed.trim(), home);
  const all = pending && !folders.includes(pending) ? [...folders, pending] : folders;
  // Until the user names the project, it is named after its first folder.
  const name = typedName || defaultProjectName(all);
  const suggestions = recentFolders(Object.values(threads), all, typed, home, 4);
  const suggesting = suggestions.length > 0 && (pathFocused || typed.trim() !== "" || folders.length === 0);

  const save = async () => {
    setSaving(true);
    savingNow.current = true;
    const saved = await store().saveProject(project?.id ?? null, name, all, icon, color);
    savingNow.current = false;
    // Closed meanwhile: `close` would now close whatever dialog is open instead.
    if (!mounted.current) {
      if (project) store().dropColorPreview(project.id);
      return;
    }
    setSaving(false);
    if (saved) close();
  };

  const general = (
    <form
      className="flex flex-col gap-5"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <FieldGroup className="gap-5">
        <Field>
          <FieldLabel htmlFor="project-name">Name</FieldLabel>
          <div className="flex gap-item">
            <IconPicker value={icon} onChange={setIcon} />
            <Input
              id="project-name"
              value={name}
              onChange={(event) => setTypedName(event.target.value)}
              placeholder="Shop"
            />
          </div>
        </Field>
        <Field>
          <FieldLabel id="project-color">Color</FieldLabel>
          <div role="radiogroup" aria-labelledby="project-color" className="flex flex-wrap items-center gap-1">
            <Swatch label="No color" chosen={color === null} onPick={() => pickColor(null)}>
              <BanIcon className="size-3.5 text-muted-foreground" />
            </Swatch>
            {ICON_COLORS.map((candidate) => (
              <Swatch
                key={candidate.value}
                label={candidate.label}
                chosen={color === candidate.value}
                onPick={() => pickColor(candidate.value)}
              >
                <span className="size-3.5 rounded-full" style={{ background: iconColorValue(candidate.value) }} />
              </Swatch>
            ))}
          </div>
          <FieldDescription>The background of the project in the sidebar.</FieldDescription>
        </Field>
        <Field>
          <FieldLabel htmlFor="project-folder">Repositories &amp; folders</FieldLabel>
          {folders.length > 0 ? (
            <ul className="flex flex-col divide-y rounded-card border">
              {folders.map((folder) => {
                const fact = facts[folder];
                const Mark = fact?.git ? GitBranchIcon : FolderIcon;
                return (
                  <li key={folder} className="flex min-h-touch items-center gap-item py-1.5 pr-1.5 pl-3">
                    <Mark className="size-4 shrink-0 text-muted-foreground" />
                    <span className="flex min-w-0 flex-1 flex-col">
                      <span className="flex min-w-0 items-center gap-item">
                        <span className="truncate font-medium">{baseName(folder)}</span>
                        {fact?.git && <Badge variant="outline">Git repository</Badge>}
                        {fact && !fact.exists && <Badge variant="destructive">Not found</Badge>}
                      </span>
                      <span className="truncate text-meta text-muted-foreground" title={folder}>
                        {tildePath(folder, home)}
                      </span>
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      aria-label={`Remove ${folder}`}
                      title="Remove from the project"
                      onClick={() => setFolders(folders.filter((other) => other !== folder))}
                    >
                      <XIcon />
                    </Button>
                  </li>
                );
              })}
            </ul>
          ) : (
            <p className="rounded-card border border-dashed px-3 py-3 text-center text-meta text-muted-foreground">
              No folders yet: add a repository or any folder.
            </p>
          )}
          <div className="flex flex-wrap gap-item">
            <div className="flex min-w-0 flex-1 basis-56 gap-item">
              <Input
                id="project-folder"
                value={typed}
                onChange={(event) => setTyped(event.target.value)}
                onFocus={() => setPathFocused(true)}
                onBlur={() => setPathFocused(false)}
                onKeyDown={(event) => {
                  if (event.key !== "Enter" || !typed.trim()) return;
                  event.preventDefault();
                  add([typed]);
                  setTyped("");
                }}
                placeholder="~/path/to/repository"
                spellCheck={false}
                autoComplete="off"
              />
              <Button
                type="button"
                variant="outline"
                size="icon"
                aria-label="Add this folder"
                title="Add this folder"
                disabled={!typed.trim()}
                onClick={() => {
                  add([typed]);
                  setTyped("");
                }}
              >
                <PlusIcon />
              </Button>
            </div>
            {native && (
              <Button type="button" variant="outline" className="narrow:w-full" onClick={() => void browse()}>
                <FolderOpenIcon /> Browse folders
              </Button>
            )}
          </div>
          {suggesting && (
            <div role="group" aria-label="Recent folders" className="flex flex-col">
              <span className="px-1 pb-1 text-meta text-faint">Recent folders</span>
              {suggestions.map((folder) => (
                <Button
                  key={folder}
                  type="button"
                  variant="ghost"
                  className="h-auto min-h-8 justify-start gap-item px-2 py-1.5 font-normal narrow:min-h-touch"
                  title={folder}
                  // Keeps the field focused, so the list stays for the next pick.
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => {
                    add([folder]);
                    setTyped("");
                  }}
                >
                  <HistoryIcon className="text-faint" />
                  <span className="shrink-0">{baseName(folder)}</span>
                  <span className="min-w-0 truncate text-meta text-muted-foreground">{tildePath(folder, home)}</span>
                </Button>
              ))}
            </div>
          )}
          <p className="flex items-start gap-item text-meta text-muted-foreground">
            <InfoIcon className="mt-px size-3.5 shrink-0" />
            Existing unassigned threads in these folders will join this project.
          </p>
        </Field>
        {!project && sections.length > 0 && (
          <FieldDescription>
            {sections.map((section) => section.title).join(", ")} can be set once the project is created.
          </FieldDescription>
        )}
      </FieldGroup>
      <SheetFooter className="sm:justify-between">
        {project ? (
          <Button
            type="button"
            variant={confirmDelete ? "destructive" : "ghost"}
            onClick={() => {
              if (!confirmDelete) return setConfirmDelete(true);
              void store().deleteProject(project.id).then(close);
            }}
            title="Its threads stay, outside any project; no files are touched"
          >
            {confirmDelete ? "Really delete the project" : "Delete project"}
          </Button>
        ) : (
          <span />
        )}
        <div className="flex gap-item narrow:flex-col-reverse">
          <Button type="button" variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" disabled={saving || !name.trim() || all.length === 0}>
            {saving ? "Saving…" : project ? "Save" : "Create project"}
          </Button>
        </div>
      </SheetFooter>
    </form>
  );

  return (
    <Sheet open onOpenChange={(open) => !open && close()}>
      <SheetContent className="sm:max-w-lg">
        <SheetHeader>
          <SheetTitle>{project ? project.name || "Project" : "New project"}</SheetTitle>
          <SheetDescription>Groups the threads that work in its folders.</SheetDescription>
        </SheetHeader>
        {project && sections.length > 0 ? (
          <Tabs defaultValue={sections.some((section) => section.id === props.section) ? props.section : "general"}>
            {/* Scrolls rather than squeezes when more sections than a phone's width can show are added. */}
            <TabsList className="max-w-full justify-start overflow-x-auto [scrollbar-width:none]">
              <TabsTrigger value="general">General</TabsTrigger>
              {sections.map((section) => (
                <TabsTrigger key={section.id} value={section.id}>
                  {section.title}
                </TabsTrigger>
              ))}
            </TabsList>
            <TabsContent value="general">{general}</TabsContent>
            {sections.map((section) => (
              <TabsContent key={section.id} value={section.id} className="flex flex-col gap-4">
                <section.render project={project} />
                <SheetFooter>
                  <Button type="button" variant="outline" onClick={close}>
                    Close
                  </Button>
                </SheetFooter>
              </TabsContent>
            ))}
          </Tabs>
        ) : (
          general
        )}
      </SheetContent>
    </Sheet>
  );
}
