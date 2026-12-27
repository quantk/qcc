import { store } from "../../state/store";

/** The daemon remembers it, so no other window or browser shows the setup again. */
export async function completeSetup(): Promise<void> {
  try {
    await store().api.call("setup.complete", {});
  } catch (error) {
    store().notify(`Could not record that the setup is done: ${error instanceof Error ? error.message : String(error)}`);
  }
}

/**
 * Calls `show` once, the first time a connected daemon says the setup is due: a clean install.
 */
export function showWhenDue(app: ReturnType<typeof store>, show: () => void): () => void {
  let asked = false;
  let shown = false;
  const look = () => {
    const connected = app.getState().daemon.status === "connected";
    if (!connected) {
      asked = false;
      return;
    }
    if (asked || shown) return;
    asked = true;
    app.api
      .call("setup.status", {})
      .then((status) => {
        if (!status.pending || shown) return;
        shown = true;
        show();
      })
      // A daemon that cannot say is no reason to interrupt.
      .catch(() => {});
  };
  look();
  return app.subscribe(look);
}
