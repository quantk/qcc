import { AppWindowIcon, EllipsisIcon, MessagesSquareIcon } from "lucide-react";
import { type ComponentType, useState } from "react";

import { MORE_TAB, THREADS_TAB, type PhoneTabs as Tabs, type TabPress, tabPress } from "../state/phoneTabs";
import { store } from "../state/store";
import { CornerMark, badgeLines } from "../ui/badges";
import type { AppBlock, ViewBadge } from "../ui/registry";
import { Sheet, SheetContent, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { cn } from "@/lib/utils";

/**
 * A phone's bottom bar: Threads, then the screens at the sidebar's foot (`views.foot`), with
 * the ones that do not fit behind More. It stays under the list and every screen, not in a thread.
 */
export function PhoneTabs({
  views,
  tabs,
  active,
  onPress,
}: {
  views: readonly AppBlock[];
  tabs: Tabs;
  active: string | null;
  onPress: (press: TabPress) => void;
}) {
  const [moreOpen, setMoreOpen] = useState(false);
  const byId = new Map(views.map((view) => [view.id, view]));
  const press = (tab: string) => {
    const action = tabPress(tab, active);
    if (action.kind === "more") setMoreOpen(true);
    else onPress(action);
  };
  const more = tabs.more.flatMap((id) => byId.get(id) ?? []);
  return (
    <>
      <nav
        aria-label="Sections"
        className="flex flex-none items-stretch border-t border-border bg-secondary px-1 pb-[env(safe-area-inset-bottom,0px)]"
      >
        <Tab title="Threads" icon={MessagesSquareIcon} active={active === THREADS_TAB} onPress={() => press(THREADS_TAB)} />
        {tabs.shown.map((id) => {
          const view = byId.get(id);
          return view ? <ViewTab key={id} view={view} active={active === id} onPress={() => press(id)} /> : null;
        })}
        {more.length > 0 && <Tab title="More" icon={EllipsisIcon} active={active === MORE_TAB} onPress={() => press(MORE_TAB)} />}
      </nav>
      {moreOpen && (
        <Sheet open onOpenChange={(open) => !open && setMoreOpen(false)}>
          <SheetContent>
            <SheetHeader>
              <SheetTitle>More</SheetTitle>
            </SheetHeader>
            <ul className="-mx-2 flex flex-col">
              {more.map((view) => {
                const Icon = view.icon ?? AppWindowIcon;
                return (
                  <li key={view.id}>
                    <button
                      type="button"
                      className="flex min-h-touch w-full items-center gap-group rounded-control border-0 bg-transparent px-2 text-left hover:bg-card"
                      onClick={() => {
                        setMoreOpen(false);
                        store().openView(view.id);
                      }}
                    >
                      <Icon className="size-5 text-muted-foreground" />
                      {view.title}
                    </button>
                  </li>
                );
              })}
            </ul>
          </SheetContent>
        </Sheet>
      )}
    </>
  );
}

/** A screen that counts something reads its count here, as its sidebar button does. */
function ViewTab({ view, active, onPress }: { view: AppBlock; active: boolean; onPress: () => void }) {
  const props = { title: view.title, icon: view.icon ?? AppWindowIcon, active, onPress };
  return view.useBadge ? <CountedTab {...props} useBadge={view.useBadge} /> : <Tab {...props} />;
}

function CountedTab({ useBadge, ...props }: TabProps & { useBadge: () => ViewBadge | null }) {
  return <Tab {...props} badge={useBadge()} />;
}

type TabProps = {
  title: string;
  icon: ComponentType<{ className?: string }>;
  active: boolean;
  onPress: () => void;
  badge?: ViewBadge | null;
};

function Tab({ title, icon: Icon, active, onPress, badge }: TabProps) {
  const lines = badgeLines(badge ?? null);
  const count = badge && badge.count > 0 ? (badge.count > 99 ? "99+" : String(badge.count)) : null;
  return (
    <button
      type="button"
      aria-current={active ? "page" : undefined}
      aria-label={lines.length > 0 ? `${title}: ${lines.join(". ")}` : title}
      className={cn(
        "flex min-h-touch min-w-0 flex-1 flex-col items-center justify-center gap-0.5 rounded-none border-0 bg-transparent px-0.5 pt-1.5 pb-1 text-count leading-tight",
        "transition-colors duration-(--motion-fast)",
        active ? "text-primary" : "text-muted-foreground",
      )}
      onClick={onPress}
    >
      <span className="relative">
        <Icon className="size-5" />
        {count && (
          <span
            aria-hidden
            className={cn(
              "absolute -top-1.5 -right-2.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-primary px-1 text-count text-primary-foreground tabular-nums ring-2 ring-secondary",
              badge?.tone === "attention" && "bg-info text-background",
            )}
          >
            {count}
          </span>
        )}
        {badge?.mark && <CornerMark tone={badge.mark.tone} />}
      </span>
      <span className={cn("max-w-full truncate", active && "font-medium")}>{title}</span>
    </button>
  );
}
