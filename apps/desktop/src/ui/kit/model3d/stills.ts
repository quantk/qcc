// The pictures of models, drawn once for a file as it is and kept while the window lives.

import type { ModelAbout } from "./modelFile";
import { Failure, loadModel, startWorker, tooLarge } from "./modelFile";
import { turns } from "./turns";

export type Still = { url: string; triangles: number } | { reason: string };

type Kept = ModelAbout & { still: Still };

const MOST = 40;
/** In the order last used, oldest first. */
const kept = new Map<string, Kept>();

export function keptStill(key: string, about: ModelAbout): Still | null {
  const found = kept.get(key);
  if (!found || found.size !== about.size || found.modified !== about.modified) return null;
  kept.delete(key);
  kept.set(key, found);
  return found.still;
}

function keep(key: string, entry: Kept): void {
  const drop = (name: string) => {
    const old = kept.get(name)?.still;
    if (old && "url" in old) URL.revokeObjectURL(old.url);
    kept.delete(name);
  };
  drop(key);
  kept.set(key, entry);
  for (const name of kept.keys()) {
    if (kept.size <= MOST) break;
    drop(name);
  }
}

export type StillJob = {
  threadId: string;
  path: string;
  about: ModelAbout;
  width: number;
  height: number;
};

/** Draws in its turn; calling the result gives it up, and nothing is told then. */
export function drawStill(key: string, job: StillJob, done: (still: Still) => void): () => void {
  const refused = tooLarge(job.about);
  if (refused) {
    done({ reason: refused });
    return () => {};
  }
  const turn = turns.take();
  let given = false;
  let end = () => {};
  void turn.granted.then(async () => {
    const worker = startWorker();
    end = worker.end;
    try {
      const triangles = await loadModel(worker, job.threadId, job.path, job.about);
      const drawn = worker.next("still");
      worker.tell({ kind: "still", width: job.width, height: job.height });
      const still = { url: URL.createObjectURL((await drawn).image), triangles };
      keep(key, { ...job.about, still });
      if (!given) done(still);
    } catch (error) {
      const still = { reason: error instanceof Failure ? error.message : "the file cannot be read; it may be gone" };
      // What could not be read may be there the next time; what was refused stays so.
      if (error instanceof Failure) keep(key, { ...job.about, still });
      if (!given) done(still);
    } finally {
      worker.end();
      turn.done();
    }
  });
  return () => {
    given = true;
    end();
    turn.done();
  };
}
