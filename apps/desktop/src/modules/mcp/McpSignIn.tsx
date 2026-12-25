import { ExternalLinkIcon, LogInIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { backend } from "../../api/backend";
import type { McpAuthState, McpAuthStatus, McpLoginResult } from "../../api/protocol.gen";
import { mcpAuthLabel } from "../../state/mcp";
import type { StatusTone } from "../../state/status";
import { store, useApp } from "../../state/store";
import { CopyButton } from "../../ui/kit/CopyButton";
import { StatusBadge } from "../../ui/kit/StatusMark";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";

const authTone: Record<McpAuthState, StatusTone> = {
  "signed-in": "ready",
  "signed-out": "waiting",
  expired: "failed",
};

/** How signing in to a server stands; undefined for one that does not sign in. */
export function useMcpAuth(name: string): McpAuthStatus | undefined {
  return useApp((state) => state.mcpAuth[name]);
}

export function McpAuthBadge({ status, className }: { status: McpAuthStatus; className?: string }) {
  return (
    <StatusBadge tone={authTone[status.state]} className={className}>
      {mcpAuthLabel[status.state]}
    </StatusBadge>
  );
}

function openPage(url: string) {
  if (backend) backend.openUrl(url).catch((error) => store().showError(`Cannot open the browser: ${error}`));
  else window.open(url, "_blank", "noopener,noreferrer");
}

/** "Sign in" for a server that is not signed in, "Sign out" for one that is. */
export function McpSignInButton({ name, size = "sm" }: { name: string; size?: "sm" | "xs" }) {
  const status = useMcpAuth(name);
  const [signingIn, setSigningIn] = useState(false);
  if (!status) return null;
  if (status.state === "signed-in") {
    return (
      <Button variant="ghost" size={size} onClick={() => void store().mcpLogout(name)} title="Forget the tokens: threads lose the server">
        Sign out
      </Button>
    );
  }
  return (
    <>
      <Button variant="outline" size={size} onClick={() => setSigningIn(true)} title="Sign in in the browser; every agent gets the server">
        <LogInIcon /> Sign in
      </Button>
      {signingIn && <McpSignInDialog name={name} close={() => setSigningIn(false)} />}
    </>
  );
}

/**
 * Opens the authorization page and waits for the browser to come back to the daemon. A
 * browser on another machine cannot reach it, nor can a redirect URI off this machine: the
 * address it ends on is pasted instead.
 */
export function McpSignInDialog({ name, close }: { name: string; close: () => void }) {
  const [login, setLogin] = useState<McpLoginResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pasted, setPasted] = useState("");
  const [finishing, setFinishing] = useState(false);
  // Nothing listens for the browser: after the redirect URI's port turned out busy.
  const [pasteOnly, setPasteOnly] = useState(false);
  const open = useRef(true);
  const closeRef = useRef(close);
  closeRef.current = close;

  useEffect(() => {
    open.current = true;
    setError(null);
    setLogin(null);
    void store()
      .mcpLogin(name, pasteOnly)
      .then(async (started) => {
        if (!open.current) return;
        if ("error" in started) {
          setError(started.error);
          return;
        }
        setLogin(started);
        openPage(started.authorization_url);
        if (!started.listening) return;
        const finished = await store().mcpLoginFinish(started.login_id);
        if (!open.current) return;
        if (finished) setError(finished.error);
        else closeRef.current();
      });
    return () => {
      open.current = false;
    };
  }, [name, pasteOnly]);

  const finishWithPasted = async () => {
    if (!login || !pasted.trim()) return;
    setFinishing(true);
    const finished = await store().mcpLoginFinish(login.login_id, pasted.trim());
    if (!open.current) return;
    setFinishing(false);
    if (finished) setError(finished.error);
    else close();
  };

  return (
    <Dialog open onOpenChange={(next) => !next && close()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Sign in to {name}</DialogTitle>
          <DialogDescription>
            {login
              ? login.listening
                ? "Finish signing in in the browser. qcc keeps the token and every agent gets the server."
                : `Sign in in the browser. It then goes to ${login.redirect_uri}, where qcc does not listen: paste the address it ends on below.`
              : error
                ? "Signing in could not start."
                : "Finding where the server signs in…"}
          </DialogDescription>
        </DialogHeader>
        {error && <p className="text-sm text-destructive">{error}</p>}
        {login && (
          <form
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              void finishWithPasted();
            }}
          >
            <div className="flex items-center gap-2">
              <Button type="button" variant="outline" size="sm" onClick={() => openPage(login.authorization_url)}>
                <ExternalLinkIcon /> Open the page again
              </Button>
              <CopyButton text={login.authorization_url} label="Copy the page's address" />
            </div>
            <Field>
              <FieldLabel htmlFor="mcp-sign-in-pasted">
                {login.listening ? "Browser on another computer?" : "The address the browser ends on"}
              </FieldLabel>
              <Input
                id="mcp-sign-in-pasted"
                value={pasted}
                onChange={(event) => setPasted(event.target.value)}
                placeholder={`${login.redirect_uri}?code=…`}
                spellCheck={false}
                className="font-mono text-xs"
              />
              <FieldDescription>
                After signing in, the page may not load: paste its address here.
              </FieldDescription>
            </Field>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={close}>
                Cancel
              </Button>
              <Button type="submit" disabled={finishing || !pasted.trim()}>
                {finishing ? "Signing in…" : "Use this address"}
              </Button>
            </DialogFooter>
          </form>
        )}
        {!login && (
          <DialogFooter>
            <Button variant="outline" onClick={close}>
              {error ? "Close" : "Cancel"}
            </Button>
            {error && !pasteOnly && (
              <Button onClick={() => setPasteOnly(true)} title="Sign in without qcc listening for the browser">
                Paste the address instead
              </Button>
            )}
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
