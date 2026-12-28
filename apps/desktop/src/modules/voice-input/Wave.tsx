import { useEffect, useRef } from "react";

import { cn } from "@/lib/utils";

const BAR = 3;
const GAP = 2;
const REST = 2;
const PIECE_MS = 50;

const stillWanted = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * The loudness of the last pieces of sound, the newest on the right, in the text's colour.
 * `frozen`: no more comes, and a light runs over what there is. With reduced motion the bars
 * stand still and fill up with the loudness, as on a level meter.
 */
export function Wave({ levels, frozen, className }: { levels: () => readonly number[]; frozen?: boolean; className?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    const paint = element?.getContext("2d");
    if (!element || !paint) return;
    let frame = 0;
    let last = levels().length === 0 ? null : levels();
    let lastLength = -1;
    let movedAt = performance.now();
    const still = stillWanted();
    const draw = (now: number) => {
      frame = requestAnimationFrame(draw);
      const { clientWidth: width, clientHeight: height } = element;
      const scale = window.devicePixelRatio;
      const all = levels();
      const resized = element.width !== Math.round(width * scale) || element.height !== Math.round(height * scale);
      const changed = all !== last || all.length !== lastLength || resized;
      if (still && !changed) return;
      if (resized) {
        element.width = Math.round(width * scale);
        element.height = Math.round(height * scale);
      }
      if (changed) movedAt = now;
      last = all;
      lastLength = all.length;
      paint.setTransform(scale, 0, 0, scale, 0, 0);
      paint.clearRect(0, 0, width, height);
      paint.fillStyle = getComputedStyle(element).color;
      const step = BAR + GAP;
      const count = Math.floor(width / step);
      // Between two pieces the bars glide by the time gone, so the wave does not jerk.
      const glide = still || frozen ? 0 : Math.min(1, (now - movedAt) / PIECE_MS) * step;
      const loudest = all.at(-1) ?? 0;
      for (let index = 0; index <= count; index++) {
        const x = width - (index + 1) * step + step - glide;
        const level = still && !frozen ? 0.35 : (all[all.length - 1 - index] ?? 0);
        // Steeper than the ear hears, so that syllables stand out.
        const size = Math.max(REST, level ** 1.6 * height);
        let alpha = level > 0 ? 1 : 0.4;
        if (still && !frozen) alpha = (count - index) / count <= loudest ? 1 : 0.25;
        if (frozen) alpha = still ? 0.6 : 0.35 + 0.45 * Math.max(0, Math.sin(now / 260 + index / 5));
        paint.globalAlpha = alpha;
        paint.beginPath();
        paint.roundRect(x, (height - size) / 2, BAR, size, BAR / 2);
        paint.fill();
      }
    };
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  }, [levels, frozen]);
  return <canvas ref={canvas} aria-hidden className={cn("h-6 min-w-0 flex-1", className)} />;
}
