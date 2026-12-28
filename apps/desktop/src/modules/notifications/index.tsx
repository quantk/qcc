// Notifications plugins ask for. What to tell is the plugin's call; the app only knows what the
// user is looking at. In the desktop app they are shown as the system's own, in a browser the
// daemon pushes them (`api/push.ts`), and either tells the daemon which thread is before the user.

import { onNotificationClicked, showNotification } from "../../api/notifications";
import { native } from "../../api/platform";
import { closeNotifications, onPushClicked, syncPush } from "../../api/push";
import { WebSocketApi } from "../../api/web";
import { Attention } from "../../state/attention";
import { worthShowing } from "../../state/notifications";
import { threadInHash } from "../../state/push";
import { type AppStore, store } from "../../state/store";
import type { UiModule } from "../../ui/registry";
import { PushSettings } from "./PushSettings";

const INPUT = ["pointerdown", "pointermove", "keydown", "wheel", "touchmove"] as const;

function windowFocused(): boolean {
  return document.visibilityState === "visible" && document.hasFocus();
}

function tellAttention(app: AppStore): () => void {
  const attention = new Attention(
    () => ({ shown: app.getState().shown, focused: windowFocused() }),
    (thread) => {
      // Not connected: it is told once the connection is back.
      app.api.call("attention.set", thread === null ? {} : { thread_id: thread }).catch(() => {});
      if (!native && thread !== null) closeNotifications(thread).catch(() => {});
    },
  );
  const stops = [
    app.subscribe(attention.check),
    app.api.onDaemonState((state) => state.status === "connected" && attention.reconnected()),
    attention.stop,
  ];
  const listen = (target: EventTarget, type: string, handler: () => void) => {
    target.addEventListener(type, handler, { capture: true, passive: true });
    stops.push(() => target.removeEventListener(type, handler, { capture: true }));
  };
  listen(window, "blur", attention.check);
  listen(window, "focus", attention.input);
  listen(document, "visibilitychange", () => {
    if (document.visibilityState === "visible") attention.input();
    attention.check();
  });
  for (const type of INPUT) listen(window, type, attention.input);
  return () => stops.forEach((stop) => stop());
}

function showNotifications(app: AppStore): () => void {
  const stopShowing = app.api.onNotification((notification) => {
    if (notification.method !== "notification.show") return;
    const params = notification.params;
    const looking = { focused: windowFocused(), selected: app.getState().selected };
    if (!worthShowing(params, looking)) return;
    showNotification(params.title, params.body, params.thread_id ?? null).catch((error: unknown) => {
      console.warn("cannot show a notification", error);
    });
  });
  const stopClicks = onNotificationClicked((thread) => app.select(thread));
  return () => {
    stopShowing();
    stopClicks();
  };
}

function receivePushes(app: AppStore, api: WebSocketApi): () => void {
  const thread = threadInHash(location.hash);
  if (thread) {
    history.replaceState(history.state, "", location.pathname + location.search);
    app.select(thread);
  }
  const sync = () => {
    syncPush(api).catch((error: unknown) => console.warn("cannot renew the push subscription", error));
  };
  const stops = [
    onPushClicked((clicked) => app.select(clicked)),
    api.onDaemonState((state) => state.status === "connected" && sync()),
  ];
  return () => stops.forEach((stop) => stop());
}

export const notificationsModule: UiModule = {
  id: "core.notifications",
  activate(ui) {
    const app = store();
    const { api } = app;
    const stopAttention = tellAttention(app);
    let stopRest = () => {};
    if (native) stopRest = showNotifications(app);
    else if (api instanceof WebSocketApi) {
      ui.settingsSection({
        id: "notifications",
        order: -10,
        title: "Notifications",
        hint: "On this device, also while qcc is closed.",
        render: () => <PushSettings api={api} />,
      });
      stopRest = receivePushes(app, api);
    }
    return () => {
      stopAttention();
      stopRest();
    };
  },
};
