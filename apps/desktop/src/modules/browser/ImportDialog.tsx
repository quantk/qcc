// Copies sign-ins from another browser. This window learns the names of sites and numbers; cookies
// are read and written by the main process (`electron/import`).

import { useVirtualizer } from "@tanstack/react-virtual";
import { CheckIcon, InfoIcon, SearchIcon, ShieldOffIcon, ShieldQuestionIcon } from "lucide-react";
import { useEffect, useId, useMemo, useRef, useState } from "react";

import { type BrowserProfile, type ImportReport, type ImportSites, type ImportSource, profiles as api } from "../../api/browser";
import { countOf, filterSites, missedLines, sourceKey, suggestedName } from "../../state/browserProfiles";
import { store } from "../../state/store";
import { errorMessage } from "../../util/format";
import { usePages } from "./pages";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { cn } from "@/lib/utils";

const ROW = 32;
const NONE: readonly string[] = [];

/** `into`: the profile to bring up to date; without it a new one is made. */
export function ImportDialog({ into, close }: { into?: BrowserProfile; close: () => void }) {
  const [sources, setSources] = useState<readonly ImportSource[] | null>(null);
  const [source, setSource] = useState<ImportSource | null>(null);
  const [done, setDone] = useState<{ report: ImportReport; browser: string; name: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const before = into?.imported ?? null;

  useEffect(() => {
    let current = true;
    api.importSources().then(
      (found) => {
        if (!current) return;
        setSources(found);
        setSource(found.find((each) => before && sourceKey(each) === sourceKey(before.from)) ?? found[0] ?? null);
      },
      (failed: unknown) => current && setError(errorMessage(failed)),
    );
    return () => {
      current = false;
    };
  }, []);

  const start = async (from: ImportSource, sites: "all" | readonly string[], name: string) => {
    setBusy(true);
    setError(null);
    try {
      const report = await api.import(from, sites, name, into?.id ?? null);
      if (report.missed.length > 0 || report.session > 0) return setDone({ report, browser: from.browserName, name });
      store().notify(`Imported ${countOf(report.sites, "site")} into ${name}.`);
      close();
    } catch (failed) {
      setError(errorMessage(failed));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && close()}>
      <DialogContent className="gap-4 sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{into ? `Import into ${into.name} again` : "Import from a browser"}</DialogTitle>
          <DialogDescription>
            {done
              ? `Imported ${countOf(done.report.sites, "site")} into ${done.name}: ${countOf(done.report.cookies, "cookie")}.`
              : "Copies the sites' cookies once. Passwords, history and extensions stay where they are."}
          </DialogDescription>
        </DialogHeader>
        {done ? (
          <Report report={done.report} browser={done.browser} close={close} />
        ) : sources === null ? (
          !error && <p className="text-muted-foreground">Looking for browsers…</p>
        ) : sources.length === 0 ? (
          <p className="text-muted-foreground">
            No browser with cookies was found on this computer. qcc can import from Firefox, Zen, Chrome, Chromium, Brave, Edge, Vivaldi and
            Opera.
          </p>
        ) : (
          <>
            <Sources sources={sources} chosen={source} disabled={busy} choose={setSource} />
            {source && <Form key={sourceKey(source)} source={source} into={into} busy={busy} start={start} close={close} />}
          </>
        )}
        {error && (
          <p role="alert" className="text-(--red) wrap-anywhere">
            {error.charAt(0).toUpperCase() + error.slice(1)}.
          </p>
        )}
      </DialogContent>
    </Dialog>
  );
}

function Report({ report, browser, close }: { report: ImportReport; browser: string; close: () => void }) {
  const lines = missedLines(report, browser);
  return (
    <>
      {report.session > 0 && (
        <p>
          {countOf(report.session, "cookie")} of these without an end date, as in {browser}: a sign-in that rests on such a cookie lasts until qcc
          closes.
        </p>
      )}
      {lines.length > 0 && (
        <section className="flex flex-col gap-1.5">
          <h3 className="font-semibold">Cookies that did not come over</h3>
          <ul className="rounded-lg border">
            {lines.map(({ count, text }) => (
              <li key={text} className="flex gap-3 border-b px-3 py-1.5 last:border-b-0">
                <span className="min-w-10 text-right tabular-nums">{count}</span>
                <span className="min-w-0 text-muted-foreground">{text}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      <div className="flex justify-end">
        <Button onClick={close}>Done</Button>
      </div>
    </>
  );
}

function Sources(props: { sources: readonly ImportSource[]; chosen: ImportSource | null; disabled: boolean; choose: (source: ImportSource) => void }) {
  return (
    <div role="radiogroup" aria-label="Browser" className="-m-1 grid max-h-48 grid-cols-2 gap-2 overflow-y-auto p-1">
      {props.sources.map((source) => {
        const chosen = props.chosen !== null && sourceKey(source) === sourceKey(props.chosen);
        return (
          <button
            key={sourceKey(source)}
            type="button"
            role="radio"
            aria-checked={chosen}
            disabled={props.disabled}
            onClick={() => props.choose(source)}
            className={cn(
              "flex min-w-0 items-center gap-2 rounded-lg border px-3 py-2 text-left outline-none focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-60",
              chosen ? "border-primary bg-primary/15" : "hover:bg-muted",
            )}
          >
            <span className="min-w-0 flex-1">
              <span className="block font-semibold">{source.browserName}</span>
              <span className="block truncate text-compact text-muted-foreground" title={source.profileName}>
                {source.profileName}
              </span>
            </span>
            {chosen && <CheckIcon className="size-4 flex-none text-primary" />}
          </button>
        );
      })}
    </div>
  );
}

function Form(props: {
  source: ImportSource;
  into: BrowserProfile | undefined;
  busy: boolean;
  start: (source: ImportSource, sites: "all" | readonly string[], name: string) => Promise<void>;
  close: () => void;
}) {
  const { source, into, busy } = props;
  const ids = useId();
  const profiles = usePages((state) => state.profiles);
  const before = into?.imported?.sites;
  const [name, setName] = useState(() => into?.name ?? suggestedName(profiles, source));
  const [found, setFound] = useState<ImportSites | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [every, setEvery] = useState(!Array.isArray(before));
  const [chosen, setChosen] = useState<ReadonlySet<string>>(() => new Set(Array.isArray(before) ? before : NONE));

  useEffect(() => {
    let current = true;
    api.importSites(source).then(
      (sites) => current && setFound(sites),
      (error: unknown) => current && setFailed(errorMessage(error)),
    );
    return () => {
      current = false;
    };
  }, [source]);

  // One the user signed out of in the other browser stays in the list, to be signed out of here too.
  const sites = useMemo(() => (found ? [...new Set([...found.sites, ...(Array.isArray(before) ? before : NONE)])].sort((a, b) => a.localeCompare(b)) : NONE), [found, before]);
  const picked = sites.filter((site) => chosen.has(site));
  const count = every ? (found?.sites.length ?? 0) : picked.length;
  const ready = !busy && count > 0 && (into !== undefined || name.trim() !== "");
  const locked = found !== null && found.sites.length === 0 && found.bound > 0;

  return (
    <form
      className="flex min-w-0 flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready) void props.start(source, every ? "all" : picked, name.trim());
      }}
    >
      {!into && (
        <Field>
          <FieldLabel htmlFor={`${ids}-name`}>Name of the profile</FieldLabel>
          <Input id={`${ids}-name`} value={name} maxLength={60} disabled={busy} autoComplete="off" onChange={(event) => setName(event.target.value)} />
        </Field>
      )}
      {failed ? (
        <p role="alert" className="text-(--red)">
          {source.browserName}: {failed}.
        </p>
      ) : found === null ? (
        <p className="text-muted-foreground">Reading the names of sites…</p>
      ) : locked ? (
        <Note>
          {source.browserName} has bound its cookies to itself (app-bound encryption): no other program can open them, qcc neither. Sign in to
          the sites in qcc's browser, or import from another browser.
        </Note>
      ) : found.sites.length === 0 && sites.length === 0 ? (
        <Note>This profile has no cookies that could be imported.</Note>
      ) : (
        <>
          <div className="flex flex-col gap-2">
            <RadioGroup
              aria-label="Sites"
              className="flex flex-wrap gap-x-5 gap-y-2"
              value={every ? "all" : "chosen"}
              disabled={busy}
              onValueChange={(value: unknown) => setEvery(value === "all")}
            >
              <label className="flex items-center gap-2">
                <RadioGroupItem value="all" /> All {countOf(found.sites.length, "site")}
              </label>
              <label className="flex items-center gap-2">
                <RadioGroupItem value="chosen" /> Only chosen
              </label>
            </RadioGroup>
            {!every && <SiteList sites={sites} chosen={chosen} count={picked.length} disabled={busy} change={setChosen} />}
          </div>
          {found.bound > 0 && (
            <Note>
              {countOf(found.bound, "more site")} cannot be imported: {source.browserName} has bound their cookies to itself.
            </Note>
          )}
        </>
      )}
      {found !== null && found.sites.length > 0 && <Rule into={into} />}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" disabled={busy} onClick={props.close}>
          Cancel
        </Button>
        <Button type="submit" disabled={!ready}>
          {busy ? "Importing…" : count > 0 ? `Import ${countOf(count, "site")}` : "Import"}
        </Button>
      </div>
    </form>
  );
}

function Note({ children }: { children: React.ReactNode }) {
  return (
    <p className="flex gap-2 text-muted-foreground">
      <InfoIcon className="mt-0.5 size-4 flex-none" />
      <span className="min-w-0">{children}</span>
    </p>
  );
}

/** What agents may do with these sign-ins, as it is set now. */
function Rule({ into }: { into: BrowserProfile | undefined }) {
  const agents = usePages((state) => state.profiles.agents);
  const closed = !agents || into?.agents === "never";
  const Icon = closed ? ShieldOffIcon : ShieldQuestionIcon;
  return (
    <p className="flex items-center gap-2">
      <Icon className={cn("size-4 flex-none", closed ? "text-muted-foreground" : "text-primary")} />
      {!agents
        ? "Agents may not use the browser"
        : closed
          ? "Agents may not use this profile"
          : into
            ? "Agents ask you before they use a site you have not allowed"
            : "Agents ask you before they use any of these sites"}
    </p>
  );
}

function SiteList(props: {
  sites: readonly string[];
  chosen: ReadonlySet<string>;
  count: number;
  disabled: boolean;
  change: (chosen: ReadonlySet<string>) => void;
}) {
  const [typed, setTyped] = useState("");
  const shown = useMemo(() => filterSites(props.sites, typed), [props.sites, typed]);
  const scroller = useRef<HTMLDivElement>(null);
  const rows = useVirtualizer({ count: shown.length, getScrollElement: () => scroller.current, estimateSize: () => ROW, overscan: 8 });
  const toggle = (site: string) => {
    const next = new Set(props.chosen);
    if (!next.delete(site)) next.add(site);
    props.change(next);
  };
  return (
    <div className="rounded-lg border bg-background">
      <InputGroup className="rounded-none border-0 border-b bg-transparent has-[[data-slot=input-group-control]:focus-visible]:ring-0 dark:bg-transparent">
        <InputGroupAddon>
          <SearchIcon />
        </InputGroupAddon>
        <InputGroupInput
          aria-label="Find a site"
          placeholder="Find a site"
          value={typed}
          spellCheck={false}
          onChange={(event) => setTyped(event.target.value)}
          // Enter would import.
          onKeyDown={(event) => event.key === "Enter" && event.preventDefault()}
        />
        <InputGroupAddon align="inline-end" className="font-normal tabular-nums">
          {props.count} chosen
        </InputGroupAddon>
      </InputGroup>
      <div ref={scroller} className="h-36 overflow-y-auto overscroll-contain">
        {shown.length === 0 && <p className="px-3 py-2 text-muted-foreground">No such site.</p>}
        <div className="relative" style={{ height: rows.getTotalSize() }}>
          {rows.getVirtualItems().map(({ index, start }) => {
            const site = shown[index]!;
            return (
              <label
                key={site}
                className="absolute inset-x-0 flex items-center gap-2.5 px-3 hover:bg-muted"
                style={{ height: ROW, transform: `translateY(${start}px)` }}
              >
                <Checkbox checked={props.chosen.has(site)} disabled={props.disabled} onCheckedChange={() => toggle(site)} />
                <span className="min-w-0 truncate font-mono text-compact">{site}</span>
              </label>
            );
          })}
        </div>
      </div>
    </div>
  );
}
