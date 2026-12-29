import { type ReactNode, useLayoutEffect, useRef, useState } from "react";

import type { ChangedFile } from "../../api/protocol.gen";
import { pathLabel, pathLabelIn } from "../../state/renames";
import { cn } from "@/lib/utils";

/**
 * The path of a changed file; of one that moved, both of them, written shorter when there is no
 * room for both in full. `children` is the path in full, drawn otherwise.
 */
export function ChangedPath({ file, className, children }: { file: Pick<ChangedFile, "path" | "old_path">; className?: string; children?: ReactNode }) {
  const full = useRef<HTMLSpanElement>(null);
  const label = pathLabel(file);
  const [columns, setColumns] = useState(Infinity);
  const moved = Boolean(file.old_path);
  useLayoutEffect(() => {
    const element = full.current;
    if (!moved || !element) return;
    const measure = () => {
      const { clientWidth, scrollWidth } = element;
      // Each character is as wide as another in the font of paths.
      setColumns(scrollWidth <= clientWidth ? Infinity : Math.floor((label.length * clientWidth) / scrollWidth));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [moved, label]);
  if (!moved) return <span className={cn("diff-path", className)}>{children ?? label}</span>;
  const fits = columns >= label.length;
  return (
    <span className={cn("diff-path relative", className)}>
      <span ref={full} className={cn("block overflow-hidden", !fits && "invisible")}>
        {children ?? label}
      </span>
      {!fits && (
        // The end of a long path tells more than its start.
        <span className="absolute inset-0 truncate text-left [direction:rtl]">
          <bdi>{pathLabelIn(columns, file)}</bdi>
        </span>
      )}
    </span>
  );
}
