// What a trace of one gesture says: how evenly frames reached the screen and where the main
// thread's time went.

const quantile = (sorted, q) => (sorted.length === 0 ? 0 : sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))]);
const round = (value) => Math.round(value * 100) / 100;

const GROUPS = {
  script: ["FunctionCall", "EvaluateScript", "FireAnimationFrame", "EventDispatch", "RunMicrotasks", "TimerFire", "v8.callFunction", "MinorGC", "MajorGC", "V8.GC_MC_INCREMENTAL_MARKING"],
  style: ["UpdateLayoutTree"],
  layout: ["Layout"],
  prepaint: ["PrePaint"],
  paint: ["Paint", "PaintImage"],
  layerize: ["Layerize", "UpdateLayer", "UpdateLayerTree"],
  commit: ["Commit"],
};
const GROUP = new Map(Object.entries(GROUPS).flatMap(([group, names]) => names.map((name) => [name, group])));

export function summarize(events, hz) {
  const mark = (name) => events.find((event) => event.name === name);
  const start = mark("bench-start");
  const end = mark("bench-end")?.ts ?? Infinity;
  const { pid, tid } = start;
  const inside = events.filter((event) => event.ts >= start.ts && event.ts <= end);

  // Each frame the compositor began, and what became of it.
  const open = new Map();
  const frames = [];
  for (const event of events) {
    if (event.name !== "PipelineReporter" || event.pid !== pid) continue;
    const id = JSON.stringify(event.id2 ?? event.id);
    if (event.ph === "b") open.set(id, event);
    else if (event.ph === "e" && open.has(id)) {
      const begin = open.get(id);
      open.delete(id);
      const args = begin.args?.chrome_frame_reporter ?? begin.args?.frame_reporter ?? event.args?.chrome_frame_reporter ?? {};
      if (begin.ts >= start.ts && begin.ts <= end) frames.push({ begin: begin.ts, end: event.ts, ...args });
    }
  }
  const count = (state) => frames.filter((frame) => frame.state === state).length;
  // Two reporters may share a frame (the compositor's part and a late main one).
  const shown = [...new Set(frames.filter((f) => /PRESENTED/.test(f.state)).map((f) => f.end))].sort((a, b) => a - b);
  const gaps = shown.slice(1).map((ts, i) => (ts - shown[i]) / 1000);
  // The pauses between separate movements are not missed frames.
  const intervals = gaps.filter((gap) => gap < 150).sort((a, b) => a - b);
  const budget = 1000 / hz;
  const due = intervals.reduce((sum, gap) => sum + Math.max(1, Math.round(gap / budget)), 0);

  // The main thread: whole tasks, and self time by kind.
  const main = inside.filter((event) => event.pid === pid && event.tid === tid && event.ph === "X");
  const tasks = main.filter((event) => event.name === "RunTask").map((event) => event.dur / 1000).sort((a, b) => a - b);
  const self = Object.fromEntries(Object.keys(GROUPS).map((group) => [group, 0]));
  const stack = [];
  for (const event of main.filter((event) => GROUP.has(event.name)).sort((a, b) => a.ts - b.ts || b.dur - a.dur)) {
    while (stack.length > 0 && stack.at(-1).end <= event.ts) stack.pop();
    const group = GROUP.get(event.name);
    if (stack.length > 0) self[stack.at(-1).group] -= event.dur / 1000;
    self[group] += event.dur / 1000;
    stack.push({ end: event.ts + event.dur, group });
  }
  const all = (name) => inside.filter((event) => event.ph === "X" && event.name === name);
  const spent = (list) => list.reduce((sum, event) => sum + event.dur / 1000, 0);
  const gpu = all("GPUTask");
  const raster = all("RasterTask");
  return {
    // Per frame shown: a layer the compositor only moves needs next to no tiles.
    tiles: round(raster.length / shown.length),
    gpuMs: round(spent(gpu) / shown.length),
    gpuMax: round(Math.max(0, ...gpu.map((event) => event.dur / 1000))),
    frames: shown.length,
    p50: round(quantile(intervals, 0.5)),
    p95: round(quantile(intervals, 0.95)),
    p99: round(quantile(intervals, 0.99)),
    max: round(intervals.at(-1) ?? 0),
    // A pause left out above that the GPU process was at work through: the picture froze.
    stalls: gpu.filter((event) => event.dur >= 150_000).length,
    missedPct: round(due === 0 ? 0 : (100 * (due - intervals.length)) / due),
    // Frames shown without the main thread's part (rows late), dropped, or with holes in the content.
    partial: count("STATE_PRESENTED_PARTIAL"),
    dropped: count("STATE_DROPPED"),
    holes: frames.filter((frame) => frame.has_missing_content || frame.checkerboarded_needs_raster || frame.checkerboarded_needs_record).length,
    long: tasks.filter((ms) => ms > budget).length,
    long16: tasks.filter((ms) => ms > 16.7).length,
    task99: round(quantile(tasks, 0.99)),
    taskMax: round(tasks.at(-1) ?? 0),
    ms: Object.fromEntries(Object.entries(self).map(([group, ms]) => [group, Math.round(ms)])),
  };
}
