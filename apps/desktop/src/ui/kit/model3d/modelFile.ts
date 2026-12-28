// The bytes of a model, read in parts through the daemon and handed to a worker.

import { base64Bytes } from "@/lib/base64";
import { formatSize } from "../../../util/format";
import { MODEL_MAX_BYTES, modelFormat } from "../../../state/model3d";
import { store } from "../../../state/store";
import type { Answer, Ask } from "./protocol";

const PART = 4 * 1024 * 1024;

export type ModelAbout = { size: number; modified: number };

/** What the file is, without reading it. Rejects when it cannot be read. */
export async function aboutModel(threadId: string, path: string): Promise<ModelAbout> {
  const { size, modified } = await store().api.call("thread.read_file_range", { thread_id: threadId, path, length: 0 });
  return { size, modified };
}

/** Why a model of this size is not read at all; null when it is. */
export function tooLarge({ size }: ModelAbout): string | null {
  if (size <= MODEL_MAX_BYTES) return null;
  return `${formatSize(size)} is more than the ${formatSize(MODEL_MAX_BYTES)} shown`;
}

async function readModel(threadId: string, path: string, about: ModelAbout): Promise<ArrayBuffer> {
  const bytes = new Uint8Array(about.size);
  for (let offset = 0; offset < about.size; offset += PART) {
    const part = await store().api.call("thread.read_file_range", { thread_id: threadId, path, offset, length: PART });
    if (part.size !== about.size || part.modified !== about.modified) throw new Failure("it changed while it was read");
    bytes.set(base64Bytes(part.data), offset);
  }
  return bytes.buffer;
}

export class Failure extends Error {}

export type ModelWorker = {
  tell: (ask: Ask, transfer?: Transferable[]) => void;
  /** The next answer of this kind; rejects with a `Failure` when the worker gives up. */
  next: <K extends Answer["kind"]>(kind: K) => Promise<Extract<Answer, { kind: K }>>;
  /** Called with what goes wrong while nothing is waited for. */
  onFailure: (listener: (reason: string) => void) => void;
  end: () => void;
};

export function startWorker(): ModelWorker {
  const worker = new Worker(new URL("./model.worker.ts", import.meta.url), { type: "module" });
  let waiting: { kind: Answer["kind"]; resolve: (answer: Answer) => void; reject: (error: Failure) => void } | null = null;
  let failed: Failure | null = null;
  let listener: (reason: string) => void = () => {};
  const fail = (reason: string) => {
    failed = new Failure(reason);
    if (waiting) waiting.reject(failed);
    else listener(reason);
    waiting = null;
  };
  worker.onmessage = ({ data }: MessageEvent<Answer>) => {
    if (data.kind === "failed") return fail(data.reason);
    if (waiting?.kind !== data.kind) return;
    waiting.resolve(data);
    waiting = null;
  };
  worker.onerror = () => fail("it cannot be drawn here");
  return {
    tell: (ask, transfer = []) => worker.postMessage(ask, transfer),
    next: <K extends Answer["kind"]>(kind: K) =>
      new Promise<Extract<Answer, { kind: K }>>((resolve, reject) => {
        if (failed) return reject(failed);
        waiting = { kind, resolve: resolve as (answer: Answer) => void, reject };
      }),
    onFailure: (to) => (listener = to),
    end: () => worker.terminate(),
  };
}

/** Reads the file and gives it to the worker; resolves once the model is built. */
export async function loadModel(worker: ModelWorker, threadId: string, path: string, about: ModelAbout): Promise<number> {
  const data = await readModel(threadId, path, about);
  const loaded = worker.next("loaded");
  worker.tell({ kind: "load", format: modelFormat(path)!, data }, [data]);
  return (await loaded).triangles;
}
