import { useEffect, useState } from "react";

import { pushSurroundings, pushWanted, syncPush, turnPushOff, turnPushOn } from "../../api/push";
import type { WebSocketApi } from "../../api/web";
import { pushObstacle } from "../../state/push";
import { useApp } from "../../state/store";
import { errorMessage } from "../../util/format";
import { Switch } from "@/components/ui/switch";

function look() {
  const surroundings = pushSurroundings();
  const obstacle = pushObstacle(surroundings);
  return { obstacle, on: obstacle === null && pushWanted() && surroundings.permission === "granted" };
}

/** Turns notifications to this browser on and off, or says why they cannot be had. */
export function PushSettings({ api }: { api: WebSocketApi }) {
  const connected = useApp((state) => state.daemon.status === "connected");
  const [{ obstacle, on }, setState] = useState(look);
  const [turningTo, setTurningTo] = useState<boolean | null>(null);
  const busy = turningTo !== null;
  const [error, setError] = useState<string | null>(null);

  // The user may have been to the browser's settings meanwhile.
  useEffect(() => {
    const again = () => setState(look());
    document.addEventListener("visibilitychange", again);
    window.addEventListener("focus", again);
    return () => {
      document.removeEventListener("visibilitychange", again);
      window.removeEventListener("focus", again);
    };
  }, []);

  // Said here if it does not work, where the switch would say that it does.
  useEffect(() => {
    if (!connected) return;
    syncPush(api).catch((reason: unknown) => setError(`Notifications do not work: ${errorMessage(reason)}`));
  }, [api, connected]);

  const change = async (wanted: boolean) => {
    setTurningTo(wanted);
    setError(null);
    try {
      if (wanted) await turnPushOn(api);
      else await turnPushOff(api);
    } catch (reason) {
      setError(`Could not turn notifications ${wanted ? "on" : "off"}: ${errorMessage(reason)}`);
    } finally {
      setTurningTo(null);
      setState(look());
    }
  };

  return (
    <section className="flex flex-col gap-1.5 py-2">
      <div className="flex items-center justify-between gap-6 text-compact">
        <label htmlFor="push-notifications" className="font-medium">
          Notifications on this device
        </label>
        <Switch
          id="push-notifications"
          checked={turningTo ?? on}
          disabled={busy || !connected || obstacle !== null}
          onCheckedChange={(wanted) => void change(wanted)}
        />
      </div>
      <p className="text-compact text-muted-foreground">
        {obstacle ??
          (turningTo
            ? "Turning on. The browser's push service may take half a minute."
            : "When an agent finishes, fails or waits for you, also while qcc is closed. Tap one to open its thread.")}
      </p>
      {error && (
        <p className="text-compact text-destructive" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
