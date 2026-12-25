import { backend } from "../../api/backend";
import { type Scale, fromPercent, toPercent } from "../../state/scale";
import { store, useApp } from "../../state/store";
import { timelineTextScale, zoomScale } from "../../state/zoom";
import { zoomsThroughViewport, zoomViewport } from "../../ui/viewportZoom";

type Key = "zoom" | "timeline_text";

export interface ScaleSetting {
  readonly scale: Scale;
  get(): number;
  set(value: number): void;
  /** Applies the setting now and whenever it changes, here or elsewhere (`qcc desktop set`). */
  start(): void;
  use(): number;
}

function scaleSetting(scale: Scale, key: Key, apply: (value: number) => void): ScaleSetting {
  const get = () => fromPercent(scale, store().getState().desktop[key]);
  return {
    scale,
    get,
    set(value) {
      const next = scale.clamp(value);
      if (next !== get()) store().setDesktop({ [key]: toPercent(next) });
    },
    start() {
      let applied = 1;
      const follow = () => {
        const value = get();
        if (value === applied) return;
        applied = value;
        apply(value);
      };
      follow();
      store().subscribe(follow);
    },
    use() {
      return useApp((state) => fromPercent(scale, state.desktop[key]));
    },
  };
}

/**
 * Scales the whole webview like a browser's zoom, plugin frames included. Outside the app's window a phone's
 * browser zooms through the viewport and a desktop browser scales the root element.
 */
export const zoom = scaleSetting(zoomScale, "zoom", (value) => {
  if (backend) {
    backend
      .setZoom(value)
      .catch((error: unknown) => console.warn("cannot set the zoom", error));
  } else if (zoomsThroughViewport()) {
    zoomViewport(value);
  } else {
    document.documentElement.style.setProperty("zoom", String(value));
  }
});

/** Read by the `timeline-text` styles in `theme.css`. */
export const timelineText = scaleSetting(timelineTextScale, "timeline_text", (value) => {
  document.documentElement.style.setProperty("--timeline-text", String(value));
});
