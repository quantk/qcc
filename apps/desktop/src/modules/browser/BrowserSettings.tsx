// Settings → Browser: whose sign-ins pages use, where links open, and what agents may do there.

import { EllipsisIcon, EraserIcon, ImportIcon, PencilIcon, PlusIcon, RotateCwIcon, StarIcon, Trash2Icon, XIcon } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import { type AgentRule, type AllowedSite, type BrowserProfile, type BrowserProfiles, type LinkRule, browser, profiles as api } from "../../api/browser";
import { EACH_PROJECT, PAGE_SIZES, cookieJar, siteName } from "../../state/browser";
import { profileName, profileSummary, projectName } from "../../state/browserProfiles";
import { store, useApp } from "../../state/store";
import { Choice, cardClass } from "../../ui/kit";
import { ui } from "../../ui/registry";
import { errorMessage } from "../../util/format";
import { Group, Setting } from "../settings/parts";
import { ImportDialog } from "./ImportDialog";
import { usePages } from "./pages";
import { lookOf } from "./profiles";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "@/components/ui/item";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";

const tell = (what: Promise<unknown>) => void what.catch((error: unknown) => store().showError(errorMessage(error)));

const RULES: readonly { value: AgentRule; label: string; detail: string }[] = [
  { value: "ask", label: "Agents ask per site", detail: "You are asked about each site; this computer's pages are free" },
  { value: "never", label: "Agents never", detail: "No page with this profile, this computer's neither" },
];

const LINKS: readonly { value: LinkRule; label: string }[] = [
  { value: "local", label: "Only this computer's" },
  { value: "all", label: "All links" },
  { value: "none", label: "None" },
];

const LINK_HINTS: Record<LinkRule, string> = {
  local: "Other links go to the system browser",
  all: "Links in a thread open beside it",
  none: "All links go to the system browser",
};

export function BrowserSettings() {
  const profiles = usePages((state) => state.profiles);
  return (
    <div className="flex flex-col gap-6">
      <Group
        title="Profiles"
        actions={
          <>
            <Button variant="outline" onClick={() => ui.showDialog(({ close }) => <NameDialog close={close} />)}>
              <PlusIcon /> New profile
            </Button>
            <Button onClick={() => ui.showDialog(({ close }) => <ImportDialog close={close} />)}>
              <ImportIcon /> Import from a browser
            </Button>
          </>
        }
      >
        <Profiles profiles={profiles} />
      </Group>
      <Group title="Pages">
        <Setting title="Open links in qcc" hint={LINK_HINTS[profiles.links]}>
          <Choice
            aria-label="Open links in qcc"
            value={profiles.links}
            options={LINKS}
            onChange={(links) => tell(api.set({ links: links as LinkRule }))}
          />
        </Setting>
        <Setting title="Page size" hint="For threads that have not chosen their own">
          <Choice
            aria-label="Page size"
            value={profiles.size}
            options={PAGE_SIZES.map(({ id, title, width }) => ({ value: id, label: width === null ? title : `${title} ${width}` }))}
            onChange={(size) => tell(api.set({ size: size as BrowserProfiles["size"] }))}
          />
        </Setting>
      </Group>
      <Group title="Agents">
        <Setting title="Agents may use the browser" hint="Pages of this computer are always allowed; other sites ask you first">
          <Switch aria-label="Agents may use the browser" checked={profiles.agents} onCheckedChange={(agents) => tell(api.set({ agents }))} />
        </Setting>
        <AllowedSites profiles={profiles} />
      </Group>
    </div>
  );
}

function Profiles({ profiles }: { profiles: BrowserProfiles }) {
  const [sites, setSites] = useState<Readonly<Record<string, number>>>({});
  const count = useCallback(() => tell(api.sites().then(setSites)), []);
  useEffect(count, [count, profiles.named]);
  return (
    <div role="list" className="mt-3 flex flex-col gap-2">
      <ProfileRow profiles={profiles} id={EACH_PROJECT} summary="Every project keeps its own cookies and sign-ins" />
      {profiles.named.map((profile) => (
        <ProfileRow
          key={profile.id}
          profiles={profiles}
          id={profile.id}
          profile={profile}
          summary={profileSummary(profile, sites[profile.id] ?? null)}
          cleared={count}
        />
      ))}
    </div>
  );
}

function ProfileRow(props: { profiles: BrowserProfiles; id: string; profile?: BrowserProfile; summary: string; cleared?: () => void }) {
  const { profiles, id, profile, summary } = props;
  const { Icon, text, tint } = lookOf(profiles, id);
  const name = profileName(profiles, id);
  const from = profile?.imported?.from;
  return (
    <Item role="listitem" aria-label={name} variant="outline" size="sm" className={cn("flex-nowrap narrow:flex-wrap", cardClass)}>
      <ItemMedia className={cn("size-8 translate-y-0! self-center! rounded-md", tint, text)}>
        <Icon className="size-4" />
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle className="flex w-full min-w-0 flex-wrap gap-x-2 gap-y-1">
          <span className="min-w-0 truncate font-semibold">{name}</span>
          {from && (
            <Badge variant="outline" className="min-w-0 text-muted-foreground">
              <span className="truncate">
                {from.browserName} · {from.profileName}
              </span>
            </Badge>
          )}
          {profiles.default === id && <Badge className="bg-primary/20 text-primary">Default</Badge>}
        </ItemTitle>
        <ItemDescription>{summary}</ItemDescription>
      </ItemContent>
      <ItemActions>
        {profile && (
          <Choice
            aria-label={`What agents may do with ${name}`}
            value={profile.agents}
            options={RULES}
            onChange={(agents) => tell(api.setAgents(id, agents as AgentRule))}
          />
        )}
        <DropdownMenu>
          <DropdownMenuTrigger render={<Button variant="ghost" size="icon" title="More" aria-label={`More about ${name}`} />}>
            <EllipsisIcon />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-56">
            <DropdownMenuItem disabled={profiles.default === id} onClick={() => tell(api.setDefault(id))}>
              <StarIcon /> Make default
            </DropdownMenuItem>
            {profile && (
              <>
                {from && (
                  <DropdownMenuItem onClick={() => ui.showDialog(({ close }) => <ImportDialog into={profile} close={close} />)}>
                    <RotateCwIcon /> Import again…
                  </DropdownMenuItem>
                )}
                <DropdownMenuItem onClick={() => ui.showDialog(({ close }) => <NameDialog profile={profile} close={close} />)}>
                  <PencilIcon /> Rename…
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  onClick={() =>
                    ui.showDialog(({ close }) => (
                      <Confirm
                        title={`Clear the browser data of ${name}?`}
                        text="Its sites lose their cookies, sign-ins and stored data in qcc's browser. The profile stays. Your other browsers are not touched."
                        action="Clear"
                        run={() => browser.clear(cookieJar(id, "")).then(props.cleared)}
                        close={close}
                      />
                    ))
                  }
                >
                  <EraserIcon /> Clear browser data…
                </DropdownMenuItem>
                <DropdownMenuItem
                  variant="destructive"
                  onClick={() =>
                    ui.showDialog(({ close }) => (
                      <Confirm
                        title={`Delete the profile ${name}?`}
                        text="Its cookies, sign-ins and what you allowed agents with it are erased. Threads and projects that use it go back to the default. Your other browsers are not touched."
                        action="Delete"
                        run={() => api.remove(id)}
                        close={close}
                      />
                    ))
                  }
                >
                  <Trash2Icon /> Delete…
                </DropdownMenuItem>
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      </ItemActions>
    </Item>
  );
}

function NameDialog({ profile, close }: { profile?: BrowserProfile; close: () => void }) {
  const [name, setName] = useState(profile?.name ?? "");
  const [error, setError] = useState<string | null>(null);
  const save = () =>
    (profile ? api.rename(profile.id, name) : api.add(name)).then(close, (failed: unknown) => setError(errorMessage(failed)));
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{profile ? `Rename ${profile.name}` : "New profile"}</DialogTitle>
        </DialogHeader>
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <Field data-invalid={error !== null || undefined}>
            <FieldLabel htmlFor="browser-profile-name">Name</FieldLabel>
            <Input
              id="browser-profile-name"
              autoFocus
              autoComplete="off"
              maxLength={60}
              value={name}
              aria-invalid={error !== null || undefined}
              onChange={(event) => {
                setName(event.target.value);
                setError(null);
              }}
            />
            <p role={error ? "alert" : undefined} className={cn("text-compact", error ? "text-(--red)" : "text-muted-foreground")}>
              {error ?? (profile ? "" : "It begins empty: you sign in to sites on its pages.")}
            </p>
          </Field>
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" onClick={close}>
              Cancel
            </Button>
            <Button type="submit" disabled={name.trim() === ""}>
              {profile ? "Rename" : "Create"}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function Confirm(props: { title: string; text: string; action: string; run: () => Promise<unknown>; close: () => void }) {
  return (
    <AlertDialog open onOpenChange={(open) => !open && props.close()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle className="wrap-anywhere">{props.title}</AlertDialogTitle>
          <AlertDialogDescription>{props.text}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep it</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              tell(props.run());
              props.close();
            }}
          >
            {props.action}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function AllowedSites({ profiles }: { profiles: BrowserProfiles }) {
  const projects = useApp((state) => state.projects);
  const [sites, setSites] = useState<readonly AllowedSite[] | null>(null);
  const read = useCallback(() => tell(api.allowed().then(setSites)), []);
  // A profile takes its permissions along when it is deleted.
  useEffect(read, [read, profiles.named]);
  return (
    <section className="flex flex-col pt-4 text-compact">
      <h4 className="pb-1 text-muted-foreground">Sites you always allow</h4>
      {sites?.length === 0 && <p className="text-muted-foreground">None. “Always” in an agent's question about a site puts it here.</p>}
      <ul>
        {sites?.map((each) => {
          const [project, profile] = [projectName(projects, each.project), each.profile === EACH_PROJECT ? "Each project" : profileName(profiles, each.profile)];
          return (
            <li key={`${each.site} ${each.project} ${each.profile}`} className="flex items-center gap-3 border-b py-1.5">
              <span className="min-w-0 flex-1 font-mono wrap-anywhere">{siteName(each.site)}</span>
              <span className="w-1/5 truncate text-muted-foreground" title={`In ${project}`}>
                {project}
              </span>
              <span className="w-1/5 truncate text-muted-foreground" title={`With the profile ${profileName(profiles, each.profile)}`}>
                {profile}
              </span>
              <Button
                variant="ghost"
                size="icon-xs"
                title={`Stop allowing ${siteName(each.site)}`}
                onClick={() => tell(api.disallow(each).finally(read))}
              >
                <XIcon />
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
