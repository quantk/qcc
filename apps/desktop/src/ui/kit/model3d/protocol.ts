// What the window and the worker that draws a model say to each other.

import type { ModelFormat } from "../../../state/model3d";
import type { Orbit } from "../../../state/orbit";

export type Ask =
  | { kind: "load"; format: ModelFormat; data: ArrayBuffer }
  /** One picture of the model from the home view, `width` × `height` device pixels. */
  | { kind: "still"; width: number; height: number }
  /** The canvas the views asked for afterwards are drawn on. */
  | { kind: "attach"; canvas: OffscreenCanvas }
  | { kind: "draw"; width: number; height: number; view: Orbit };

export type Answer =
  | { kind: "loaded"; triangles: number }
  | { kind: "still"; image: Blob }
  | { kind: "drawn" }
  /** `reason` finishes "Model not shown: …". */
  | { kind: "failed"; reason: string };
