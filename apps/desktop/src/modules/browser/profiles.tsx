// The mark of a profile, and the menu that gives a thread another one.

import { BriefcaseIcon, FlaskConicalIcon, FolderCogIcon, FolderGit2Icon, HouseIcon, type LucideIcon, RocketIcon, SettingsIcon, StarIcon, UserIcon } from "lucide-react";

import type { BrowserProfiles } from "../../api/browser";
import type { Thread } from "../../api/protocol.gen";
import { EACH_PROJECT, chosenProfile, projectKey } from "../../state/browser";
import { profileName, projectName } from "../../state/browserProfiles";
import { useApp } from "../../state/store";
import { openSettings } from "../settings/tabs";
import { chooseProfile, profileFor, usePages } from "./pages";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { InputGroupButton } from "@/components/ui/input-group";
import { cn } from "@/lib/utils";

export const BROWSER_SETTINGS = "browser";

type Look = { Icon: LucideIcon; text: string; tint: string };

const BRAND = { text: "text-primary", tint: "bg-primary/15" };
const BLUE = { text: "text-(--blue)", tint: "bg-(--blue)/15" };
const GREEN = { text: "text-(--green)", tint: "bg-(--green)/15" };
const RED = { text: "text-(--red)", tint: "bg-(--red)/15" };

const LOOKS: readonly Look[] = [
  { Icon: UserIcon, ...BLUE },
  { Icon: BriefcaseIcon, ...GREEN },
  { Icon: FlaskConicalIcon, ...RED },
  { Icon: StarIcon, ...BRAND },
  { Icon: HouseIcon, ...BLUE },
  { Icon: RocketIcon, ...GREEN },
];

export function lookOf(profiles: BrowserProfiles, id: string): Look {
  const look = profiles.named.find((profile) => profile.id === id)?.look;
  return look === undefined ? { Icon: FolderGit2Icon, ...BRAND } : LOOKS[look % LOOKS.length]!;
}

/** The profile of the thread's pages; `own`: one with a name, which other projects may use too. */
export function useProfile(thread: Thread): { name: string; own: boolean } {
  const threads = useApp((state) => state.threads);
  const name = usePages((state) => profileName(state.profiles, profileFor(state, thread, threads)));
  const own = usePages((state) => profileFor(state, thread, threads) !== EACH_PROJECT);
  return { name, own };
}

/** In the address field: a name and a color once the page has a profile of its own, else only an icon. */
export function ProfileTag({ thread }: { thread: Thread }) {
  const profiles = usePages((state) => state.profiles);
  const threads = useApp((state) => state.threads);
  const projects = useApp((state) => state.projects);
  const chosen = usePages((state) => profileFor(state, thread, threads));
  const key = projectKey(thread, threads);
  const project = projectName(projects, key);
  const { Icon, text, tint } = lookOf(profiles, chosen);
  const name = profileName(profiles, chosen);
  const own = chosen !== EACH_PROJECT;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <InputGroupButton
            aria-label={`Browser profile: ${name}`}
            title={own ? `Profile “${name}”: its cookies and sign-ins` : `Cookies and sign-ins of ${project} only`}
            className="h-6 min-w-0 p-0 font-normal"
          />
        }
      >
        <span className={cn("flex h-full min-w-0 items-center gap-1 rounded-sm px-1", own ? [text, tint, "px-1.5"] : "text-muted-foreground")}>
          <Icon />
          {own && <span className="max-w-28 truncate @max-[340px]/browser:hidden">{name}</span>}
        </span>
      </DropdownMenuTrigger>
      {/* A click in the address field, where the menu hangs, would put the cursor there. */}
      <DropdownMenuContent align="start" className="w-64" onClick={(event) => event.stopPropagation()}>
        <DropdownMenuGroup>
          <DropdownMenuLabel>Profile of this thread's pages</DropdownMenuLabel>
          <DropdownMenuRadioGroup value={chosen} onValueChange={(id: unknown) => chooseProfile(thread, id as string, "thread")}>
            {[EACH_PROJECT, ...profiles.named.map(({ id }) => id)].map((id) => {
              const look = lookOf(profiles, id);
              return (
                <DropdownMenuRadioItem key={id} value={id} closeOnClick>
                  <look.Icon className={look.text} />
                  <span className="truncate">{profileName(profiles, id)}</span>
                </DropdownMenuRadioItem>
              );
            })}
          </DropdownMenuRadioGroup>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        {chosenProfile(profiles, null, key) !== chosen && (
          <DropdownMenuItem onClick={() => chooseProfile(thread, chosen, "project")}>
            <FolderCogIcon />
            <span className="wrap-anywhere">{own ? `Use ${name} for all of ${project}` : `Separate cookies for all of ${project}`}</span>
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onClick={() => openSettings(BROWSER_SETTINGS)}>
          <SettingsIcon /> Manage profiles…
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
