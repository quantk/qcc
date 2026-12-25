# Benchmark of scrolling

Scrolls the real app, a production build in the Electron prototype, over a daemon of its own
with synthetic threads, and prints what Chromium's trace says of each gesture, one JSON line each.
The window is on a headless Weston output of 144 Hz drawn by the real GPU, so nothing shows on the
screen, and paint and compositing count as they do there.

```sh
# Once: 402 threads, one of 300 turns, and a repository with a large change.
PATH=/path/with/qcc+qccd:$PATH python3 bench/scroll/seed.py /tmp/seed
# Then: `dist` and `electron` are taken from the directory given.
nix develop ../..#electron -c bash -c 'pnpm exec vite build && pnpm run build:electron'
PATH=/path/with/weston:/path/with/qcc+qccd:$PATH nix develop ../..#electron -c \
  node bench/scroll/run.mjs /tmp/seed . metrics timeline changes
```

To compare two builds, keep a copy of `dist`, `electron` and `src-tauri/tauri.conf.json` of each
and give its directory. Run nothing heavy beside it, and each comparison more than once: the first
gestures after a start also wait for the GPU to compile its shaders.

Scenarios: `metrics` (the reference: light, not virtualized), `timeline`, `sidebar`, `changes`,
`file`, `guide` (a rendered markdown file), `tree`, `settings`, `streaming` (scrolling while a
long answer grows). Gestures: `wheel` (a mouse's notches, animated), `glide` (1500 px/s, a
touchpad), `fast` (8000 px/s), each `up` and `down`; upwards in the timeline goes over rows not
drawn before.

| Variable | |
| --- | --- |
| `GESTURES` | only these, by commas: `glide up,fast up` |
| `RUNS` | how many times (1) |
| `OUT` | a directory for screenshots: at the start, at the end and in a phone's width |
| `TRACES=1`, `PROFILE=1` | also keep the traces there, for the DevTools' Performance tab; with a CPU profile |
| `EVAL` | a file of JavaScript run in the page once each scenario is on screen; what it gives is printed |
| `WATCH=blank`, `WATCH=moves` | also look for parts of the view with no rows yet, and for jumps of the content; it costs time, so not for timings |

| Key | |
| --- | --- |
| `p50` … `max` | ms between frames that reached the screen; 6.95 is every frame of 144 Hz |
| `missedPct` | frames that were due and did not |
| `partial` | frames scrolled by the compositor while the main thread was still at work: smooth, rows may come late |
| `long`, `long16`, `taskMax` | tasks of the main thread over a frame of 144 Hz, over 16.7 ms, and the longest, ms |
| `ms` | the main thread's time by kind; much `paint` and `layerize` in every frame means the scroller is repainted, not moved, by the compositor |
| `blank`, `blankPx` | scroll events that came with a hole in the view, and the largest |
