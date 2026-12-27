import {
  ArrowLeftIcon,
  ArrowRightIcon,
  AppWindowIcon,
  CameraIcon,
  ChevronDownIcon,
  CodeXmlIcon,
  CopyIcon,
  EllipsisVerticalIcon,
  EraserIcon,
  ExternalLinkIcon,
  FrownIcon,
  GlobeIcon,
  LinkIcon,
  MonitorIcon,
  PlusIcon,
  RotateCwIcon,
  SearchIcon,
  ShieldCheckIcon,
  SquareMousePointerIcon,
  SunMoonIcon,
  TerminalIcon,
  UnplugIcon,
  XIcon,
} from "lucide-react";
import { type CSSProperties, type ReactNode, useLayoutEffect, useMemo, useRef, useState } from "react";

import { type ColorScheme, type PageState, browser, pageOf } from "../../api/browser";
import type { Thread } from "../../api/protocol.gen";
import { PAGE_SIZES, type PageId, type PageSize, hostOf, mentionedPages, pageId, pageRef, servedOrigin, shortAddress, sizeLabel, toAddress } from "../../state/browser";
import { attachToComposer, insertIntoComposer } from "../../state/composerInput";
import { store, useApp } from "../../state/store";
import type { Timeline } from "../../state/timeline";
import { openExternal } from "../../ui/kit/openExternal";
import { type TabProps, type ThreadContext, ui } from "../../ui/registry";
import { copyText } from "../../util/clipboard";
import { errorMessage, plural } from "../../util/format";
import { AgentPlate } from "./AgentOverlay";
import { takePicture } from "./capture";
import { usePageName } from "./glance";
import { AllowedSites } from "./SiteQuestion";
import { ProfileTag, useProfile } from "./profiles";
import { ADDRESS_FIELD, DEV_TOOLS_KEY, FIND_KEY, focusPage, useBrowserKeys } from "./keys";
import {
  addressOf,
  agentOf,
  clearData,
  currentPage,
  emptyTab,
  fittedIn,
  getPages,
  hasView,
  isApart,
  leavePlace,
  openPage,
  pageStandsElsewhere,
  pagesOf,
  savedPage,
  serveAnew,
  setScheme,
  setSize,
  setTools,
  showPage,
  showPlace,
  shownSize,
  toolsOf,
  usePages,
} from "./pages";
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
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group";
import { cn } from "@/lib/utils";

/** Where the page is to stand; `PageLayer` puts it there by this name. */
export const PAGE_ANCHOR = "--qcc-browser-page";

/** The bar has room for everything from this width of its own on; below it the menu has the rest. */
const WIDE_ONLY = "@max-[480px]/browser:hidden";

const SCHEMES: Record<ColorScheme, string> = { system: "System", light: "Light", dark: "Dark" };

export function countProblems(page: PageState | undefined): number {
  return page?.problems.reduce((sum, problem) => sum + problem.count, 0) ?? 0;
}

/** A tab of the side panel with its page. */
export function PageTab({ thread, timeline, tab }: TabProps) {
  const id = pageId({ thread: thread.id, page: tab.key });
  return <PageView key={id} id={id} thread={thread} timeline={timeline} />;
}

/** The browser where the user has placed it by itself: there the tabs are not shown, and its menu has the other pages. */
export function BrowserPanel({ thread, timeline }: ThreadContext) {
  useApp((state) => state.threadTabs[thread.id]);
  const id = usePages((state) => currentPage(state, thread.id));
  return <PageView key={id} id={id} thread={thread} timeline={timeline} />;
}

type ViewProps = { id: PageId; thread: Thread };

function PageView({ id, thread, timeline }: ViewProps & { timeline: Timeline | undefined }) {
  const url = usePages((state) => addressOf(state, id));
  const page = usePages((state) => state.pages[id]);
  const apart = usePages((state) => isApart(state, id));
  const unserved = usePages((state) => state.unserved[id]);
  const expanded = useApp((state) => state.expanded[thread.id] ?? false);
  const keys = useBrowserKeys(id);
  if (apart) return <ApartView id={id} thread={thread} url={url} />;
  return (
    <div className={cn("flex min-w-0 flex-1 flex-col", expanded ? "min-h-0" : "min-h-80")} onKeyDown={keys}>
      <Bar id={id} thread={thread} page={page} url={url} />
      <PagePlace id={id} thread={thread}>
        {url === "" ? (
          <NoPage id={id} timeline={timeline} />
        ) : unserved ? (
          <Unserved id={id} reason={unserved} />
        ) : page?.crashed ? (
          <Crashed id={id} />
        ) : page?.failure ? (
          <Failed id={id} failure={page.failure} />
        ) : null}
      </PagePlace>
    </div>
  );
}

/** A page that goes on speaking with the one that opened it has a window: a tab could not keep them together. */
function ApartView({ id, thread, url }: ViewProps & { url: string }) {
  const agent = usePages((state) => agentOf(state, id));
  return (
    <div className="relative flex min-h-80 min-w-0 flex-1 flex-col bg-background">
      <Empty>
        <EmptyHeader>
          <EmptyMedia>
            <AppWindowIcon className="size-6 text-muted-foreground" />
          </EmptyMedia>
          <EmptyTitle className="wrap-anywhere">{/^https?:/.test(url) ? hostOf(url) : "This page"} has a window of its own</EmptyTitle>
          <EmptyDescription className="wrap-anywhere">
            The page that opened it goes on speaking with it, as a sign-in does. The window closes with that page or with this tab.
          </EmptyDescription>
        </EmptyHeader>
        {/^https?:/.test(url) && <p className="max-w-full truncate px-4 font-mono text-xs text-muted-foreground" title={url}>{shortAddress(url)}</p>}
        <EmptyContent className="flex-row flex-wrap justify-center gap-2">
          <Button
            variant="outline"
            size="sm"
            onClick={() => browser.showWindow(pageRef(id)).catch((error: unknown) => store().showError(errorMessage(error)))}
          >
            <AppWindowIcon /> Show the window
          </Button>
        </EmptyContent>
      </Empty>
      {agent && <AgentPlate thread={thread.id} id={id} agent={agent} touched={0} />}
    </div>
  );
}

/** Beside the composer there is no room for a page: the chip opens it in the side panel. */
export function BrowserChip({ thread }: ThreadContext) {
  return (
    <Button
      type="button"
      variant="outline"
      size="xs"
      title="Open the browser in the side panel"
      className="bg-card text-muted-foreground"
      onClick={() => showPage(currentPage(getPages(), thread.id))}
    >
      <GlobeIcon /> Browser
    </Button>
  );
}

/** The room the page has. What it holds is seen while the page is not. */
function PagePlace({ id, thread, children }: ViewProps & { children: ReactNode }) {
  const place = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = place.current!;
    const measure = () => {
      const { width, height } = element.getBoundingClientRect();
      showPlace(thread, id, { width, height });
    };
    measure();
    const resized = new ResizeObserver(measure);
    resized.observe(element);
    return () => {
      resized.disconnect();
      leavePlace(id);
    };
  }, [id, thread.project]);
  return (
    <div ref={place} className="flex min-h-0 flex-1 flex-col bg-background" style={{ anchorName: PAGE_ANCHOR } as CSSProperties}>
      {children}
    </div>
  );
}

function Bar({ id, thread, page, url }: ViewProps & { page: PageState | undefined; url: string }) {
  const expanded = useApp((state) => state.expanded[thread.id] ?? false);
  const size = usePages((state) => shownSize(state, id, expanded));
  const tools = usePages((state) => toolsOf(state, id));
  const place = usePages((state) => state.place);
  const control = pageOf(pageRef(id));
  const viewed = hasView(page);
  const problems = countProblems(page);
  const label = sizeLabel(size, fittedIn(place, size).scale);
  const small = size === "phone" || size === "tablet";
  return (
    <div className="@container/browser relative flex-none border-b bg-muted">
      <div role="toolbar" aria-label="Browser" className="flex items-center gap-1 px-2 py-1.5">
        <Button variant="ghost" size="icon-sm" title="Back" disabled={!page?.canGoBack} onClick={() => void control.go("back")}>
          <ArrowLeftIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          title="Forward"
          className={WIDE_ONLY}
          disabled={!page?.canGoForward}
          onClick={() => void control.go("forward")}
        >
          <ArrowRightIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          title={page?.loading ? "Stop loading" : "Reload (Ctrl+R)"}
          disabled={!page}
          onClick={() => void control.go(page?.loading ? "stop" : "reload")}
        >
          {page?.loading ? <XIcon /> : <RotateCwIcon />}
        </Button>
        <Address id={id} thread={thread} url={url}>
          {url !== "" && (
            <DropdownMenu>
              <DropdownMenuTrigger
                render={
                  <InputGroupButton
                    variant="ghost"
                    title="Page size"
                    className={cn("font-normal text-muted-foreground tabular-nums", !small && WIDE_ONLY)}
                  />
                }
              >
                <MonitorIcon className={WIDE_ONLY} />
                <span className="@max-[640px]/browser:hidden">{label}</span>
                <span className="@min-[641px]/browser:hidden">{label.split(" · ")[0]}</span>
                <ChevronDownIcon className={WIDE_ONLY} />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-44">
                <SizeChoice id={id} size={size} expanded={expanded} />
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </Address>
        <Button
          variant="ghost"
          size="icon-sm"
          title="Pick an element for the message"
          aria-pressed={tools.picking}
          className={cn(tools.picking && PRESSED)}
          disabled={!viewed}
          onClick={() => setTools(id, { picking: !tools.picking })}
        >
          <SquareMousePointerIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          title="Screenshot to message"
          className={WIDE_ONLY}
          disabled={!viewed}
          onClick={() => void screenshot(id)}
        >
          <CameraIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          title={problems > 0 ? `Console: ${plural(problems, "error")}` : "Console"}
          aria-pressed={tools.errors}
          className={cn(WIDE_ONLY, tools.errors && PRESSED)}
          disabled={!viewed}
          onClick={() => setTools(id, { errors: !tools.errors })}
        >
          <TerminalIcon />
          {problems > 0 && (
            <Badge className="pointer-events-none absolute -top-1 -right-1 h-4 min-w-4 bg-(--red) px-1 text-count text-background tabular-nums">
              {problems > 99 ? "99+" : problems}
            </Badge>
          )}
        </Button>
        <PageMenu id={id} thread={thread} page={page} url={url} size={size} expanded={expanded} problems={problems} />
      </div>
      {page?.loading && <span className="absolute inset-x-0 -bottom-px h-0.5 animate-pulse bg-primary" role="status" aria-label="Loading" />}
    </div>
  );
}

const PRESSED = "bg-primary/20 text-primary hover:bg-primary/25 hover:text-primary dark:hover:bg-primary/25";

async function screenshot(id: PageId): Promise<void> {
  try {
    const { mime, data } = await takePicture(id);
    attachToComposer(pageRef(id).thread, { name: "page.png", mime, data });
  } catch (error) {
    store().showError(`Cannot take a screenshot: ${errorMessage(error)}`);
  }
}

function Address({ id, thread, url, children }: ViewProps & { url: string; children: ReactNode }) {
  // Null while nobody types: the field shows where the page is.
  const [typed, setTyped] = useState<string | null>(null);
  const [wrong, setWrong] = useState(false);
  return (
    <form
      className="min-w-0 flex-1"
      onSubmit={(event) => {
        event.preventDefault();
        const address = toAddress(typed ?? url);
        if (address === null) return setWrong(true);
        openPage(id, address);
        event.currentTarget.querySelector("input")?.blur();
        focusPage(id);
      }}
    >
      <InputGroup className="h-7 bg-background">
        <InputGroupAddon align="inline-start" className="min-w-0 py-0 pl-1.5">
          <ProfileTag thread={thread} />
        </InputGroupAddon>
        <InputGroupInput
          {...{ [ADDRESS_FIELD]: id }}
          aria-label="Address"
          aria-invalid={wrong || undefined}
          title={wrong ? "Not a web address" : url || undefined}
          className="h-7 px-2 text-ellipsis"
          placeholder="Enter an address"
          spellCheck={false}
          autoComplete="off"
          value={typed ?? shortAddress(url)}
          onFocus={(event) => {
            setTyped(url === "about:blank" ? "" : url);
            const field = event.currentTarget;
            requestAnimationFrame(() => field.select());
          }}
          onChange={(event) => {
            setTyped(event.target.value);
            setWrong(false);
          }}
          onBlur={() => {
            setTyped(null);
            setWrong(false);
          }}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            event.currentTarget.blur();
            focusPage(id);
          }}
        />
        {children && (
          <InputGroupAddon align="inline-end" className="py-0 has-[>button]:-mr-1.5">
            {children}
          </InputGroupAddon>
        )}
      </InputGroup>
    </form>
  );
}

function SizeChoice({ id, size, expanded }: { id: PageId; size: PageSize; expanded: boolean }) {
  return (
    <DropdownMenuRadioGroup value={size} onValueChange={(value: unknown) => setSize(id, value as PageSize, expanded)}>
      {PAGE_SIZES.map(({ id: named, title, width }) => (
        <DropdownMenuRadioItem key={named} value={named} closeOnClick>
          {title}
          {width !== null && <span className="ml-auto text-xs text-muted-foreground tabular-nums">{width}</span>}
        </DropdownMenuRadioItem>
      ))}
    </DropdownMenuRadioGroup>
  );
}

function PageMenu(props: ViewProps & {
  page: PageState | undefined;
  url: string;
  size: PageSize;
  expanded: boolean;
  problems: number;
}) {
  const { id, thread, page, url, size, expanded, problems } = props;
  const scheme = usePages((state) => savedPage(state, id).scheme);
  // The app's file servers answer its own browser alone.
  const served = usePages((state) => savedPage(state, id).served?.origin === servedOrigin(url));
  const { name, own } = useProfile(thread);
  const viewed = hasView(page);
  const chosen = PAGE_SIZES.find((each) => each.id === size)!;
  const value = "ml-auto pl-4 text-xs text-muted-foreground";
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="ghost" size="icon-sm" title="More" aria-label="More" />}>
        <EllipsisVerticalIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-72">
        {pageStandsElsewhere() && <OtherPages id={id} />}
        <DropdownMenuSub>
          <DropdownMenuSubTrigger className="[&>svg:last-child]:ml-1">
            <MonitorIcon /> Page size <span className={value}>{chosen.width ?? chosen.title}</span>
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="w-40">
            <SizeChoice id={id} size={size} expanded={expanded} />
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuSub>
          <DropdownMenuSubTrigger className="[&>svg:last-child]:ml-1">
            <SunMoonIcon /> Color scheme <span className={value}>{SCHEMES[scheme]}</span>
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="w-36">
            <DropdownMenuRadioGroup
              value={scheme}
              onValueChange={(next: unknown) => setScheme(id, next as ColorScheme)}
            >
              {Object.entries(SCHEMES).map(([named, title]) => (
                <DropdownMenuRadioItem key={named} value={named} closeOnClick>
                  {title}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuSeparator />
        <DropdownMenuItem disabled={!viewed} onClick={() => void screenshot(id)}>
          <CameraIcon /> Screenshot to message
        </DropdownMenuItem>
        <DropdownMenuItem disabled={!viewed} onClick={() => setTools(id, { errors: true })}>
          <TerminalIcon /> Console {problems > 0 && <span className={value}>{plural(problems, "error")}</span>}
        </DropdownMenuItem>
        <DropdownMenuItem disabled={!viewed} onClick={() => setTools(id, { finding: true })}>
          <SearchIcon /> Find on page <DropdownMenuShortcut>{FIND_KEY}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem disabled={!page} onClick={() => void pageOf(pageRef(id)).toggleDevTools()}>
          <CodeXmlIcon /> {page?.devTools ? "Close developer tools" : "Developer tools"}
          <DropdownMenuShortcut>{DEV_TOOLS_KEY}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          disabled={served || !/^https?:/.test(url)}
          title={served ? "qcc serves this file to its own browser only" : undefined}
          onClick={() => openExternal(url)}
        >
          <ExternalLinkIcon /> Open in the system browser
        </DropdownMenuItem>
        <DropdownMenuItem disabled={url === ""} onClick={() => void copyText(url)}>
          <CopyIcon /> Copy address
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={() => ui.showDialog(({ close }) => <AllowedSites thread={thread} close={close} />)}>
          <ShieldCheckIcon /> Sites agents may use
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => ui.showDialog(({ close }) => <ClearData thread={thread} close={close} />)}>
          <EraserIcon /> {own ? `Clear the browser data of ${name}` : "Clear this project's browser data"}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The pages of the thread, where no strip of tabs has them. */
function OtherPages({ id }: { id: PageId }) {
  const { thread } = pageRef(id);
  return (
    <>
      <DropdownMenuRadioGroup value={id} onValueChange={(next: unknown) => showPage(next as PageId)}>
        {pagesOf(thread).map((each) => (
          <DropdownMenuRadioItem key={each} value={each} closeOnClick>
            <PageName id={each} />
          </DropdownMenuRadioItem>
        ))}
      </DropdownMenuRadioGroup>
      <DropdownMenuItem onClick={() => showPage(pageId({ thread, page: emptyTab(thread).key }))}>
        <PlusIcon /> New page
      </DropdownMenuItem>
      <DropdownMenuSeparator />
    </>
  );
}

function PageName({ id }: { id: PageId }) {
  return <span className="truncate">{usePageName(id)}</span>;
}

function ClearData({ thread, close }: { thread: Thread; close: () => void }) {
  const { name, own } = useProfile(thread);
  return (
    <AlertDialog open onOpenChange={(open) => !open && close()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{own ? `Clear the browser data of ${name}?` : "Clear this project's browser data?"}</AlertDialogTitle>
          <AlertDialogDescription>
            {own ? "In every project, pages with this profile" : "Its pages"} lose their cookies, sign-ins and stored data in qcc's browser.
            Your system browser is not touched.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep it</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              clearData(thread);
              close();
            }}
          >
            Clear
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function NoPage({ id, timeline }: { id: PageId; timeline: Timeline | undefined }) {
  const mentioned = useMemo(() => mentionedPages(timeline), [timeline]);
  return (
    <Empty>
      <EmptyHeader>
        <EmptyMedia>
          <GlobeIcon className="size-6 text-muted-foreground" />
        </EmptyMedia>
        <EmptyTitle>No page yet</EmptyTitle>
        <EmptyDescription>
          {mentioned.length > 0 ? "Pages this thread mentioned" : "Enter an address, or click a link to localhost in the timeline."}
        </EmptyDescription>
      </EmptyHeader>
      {mentioned.length > 0 && (
        <EmptyContent className="items-stretch gap-0.5">
          {mentioned.map((url) => (
            <Button
              key={url}
              variant="ghost"
              className="w-full min-w-0 justify-start gap-2 font-mono text-xs font-normal"
              title={url}
              onClick={() => openPage(id, url)}
            >
              <LinkIcon className="size-3.5 text-muted-foreground" />
              <span className="truncate">{shortAddress(url)}</span>
            </Button>
          ))}
        </EmptyContent>
      )}
    </Empty>
  );
}

function Failed({ id, failure }: { id: PageId; failure: NonNullable<PageState["failure"]> }) {
  const host = hostOf(failure.url);
  const { retrying, noAnswer, text } = failure;
  return (
    <Empty>
      <EmptyHeader>
        <EmptyMedia>
          <UnplugIcon className="size-6 text-(--red)" />
        </EmptyMedia>
        <EmptyTitle className="wrap-anywhere">{noAnswer ? `${host} does not answer` : `Cannot open ${host}`}</EmptyTitle>
        <EmptyDescription className="wrap-anywhere">
          {retrying ? "The page comes back by itself once the server is up." : text}
        </EmptyDescription>
      </EmptyHeader>
      <EmptyContent className="flex-row flex-wrap justify-center gap-2">
        <Button variant="outline" size="sm" onClick={() => void pageOf(pageRef(id)).go("reload")}>
          <RotateCwIcon /> Try again
        </Button>
        {retrying && (
          <Button
            variant="outline"
            size="sm"
            onClick={() => insertIntoComposer(pageRef(id).thread, `${host} does not answer. Start its server, please.`)}
          >
            Ask the agent to start it
          </Button>
        )}
      </EmptyContent>
    </Empty>
  );
}

/** A page of a file the app served, after it cannot serve it again. */
function Unserved({ id, reason }: { id: PageId; reason: string }) {
  const file = usePages((state) => savedPage(state, id).served?.file);
  return (
    <Empty>
      <EmptyHeader>
        <EmptyMedia>
          <UnplugIcon className="size-6 text-(--red)" />
        </EmptyMedia>
        <EmptyTitle className="wrap-anywhere">{file} is not served any more</EmptyTitle>
        <EmptyDescription className="wrap-anywhere">
          qcc serves a file of the thread's folder for as long as it runs, and could not start again: {reason}
        </EmptyDescription>
      </EmptyHeader>
      <EmptyContent>
        <Button variant="outline" size="sm" onClick={() => serveAnew(id)}>
          <RotateCwIcon /> Try again
        </Button>
      </EmptyContent>
    </Empty>
  );
}

function Crashed({ id }: { id: PageId }) {
  return (
    <Empty>
      <EmptyHeader>
        <EmptyMedia>
          <FrownIcon className="size-6 text-(--red)" />
        </EmptyMedia>
        <EmptyTitle>The page crashed</EmptyTitle>
        <EmptyDescription>Its process ended. Reload to open it again.</EmptyDescription>
      </EmptyHeader>
      <EmptyContent>
        <Button variant="outline" size="sm" onClick={() => void pageOf(pageRef(id)).go("reload")}>
          <RotateCwIcon /> Reload
        </Button>
      </EmptyContent>
    </Empty>
  );
}
