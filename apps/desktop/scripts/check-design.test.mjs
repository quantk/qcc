import { describe, expect, it } from "vitest";

import { check } from "./check-design.mjs";

const problems = (files, exceptions = []) => check(files, exceptions);

describe("check-design", () => {
  it("names the file, the line and what to take instead", () => {
    const [found] = problems({ "a.tsx": 'const a = 1;\nconst b = <p className="text-[13px]" />;\n' });
    expect(found).toContain("src/a.tsx:2: `text-[13px]`");
    expect(found).toContain("text-compact");
  });

  it.each(["text-[0.8rem]", "sm:text-[13px]", "text-2xl", "rounded-[6px]", "rounded-t-[min(var(--radius),12px)]"])(
    "rejects %s",
    (token) => {
      expect(problems({ "a.ts": `export const a = "${token}";` })).toHaveLength(1);
    },
  );

  it.each(["text-meta", "text-(length:--timeline-mono-text)", "rounded-control", "rounded-[inherit]", "text-(--x)"])(
    "accepts %s",
    (token) => {
      expect(problems({ "a.ts": `export const a = "${token}";` })).toEqual([]);
    },
  );

  it("rejects a height given to a control, also through a constant of another module", () => {
    const found = problems({
      "chips.ts": 'export const CHIP = "h-9 gap-1";\nexport const WIDE = `${CHIP} w-full`;',
      "a.tsx": 'import { WIDE } from "./chips";\nconst a = <Button className={cn(WIDE, x && "text-lg")} />;',
    });
    expect(found.map((line) => line.split(": ").slice(0, 2).join(" ")).sort()).toEqual([
      "src/a.tsx:2 `text-lg`",
      "src/chips.ts:1 `h-9`",
    ]);
  });

  it("sees the control behind `render`", () => {
    const source = 'const a = <PopoverTrigger className="h-9" render={<Button />} />;';
    expect(problems({ "a.tsx": source })).toHaveLength(1);
  });

  it("lets a phone have taller controls, and leaves other elements alone", () => {
    const source = `
      const a = <Button className="h-8 narrow:h-11 narrow:min-h-touch [&_svg]:size-3 touch-hit" />;
      const b = <InputGroup className="narrow:h-11" />;
      const c = <div className="h-9" />;
    `;
    expect(problems({ "a.tsx": source })).toEqual([]);
  });

  it("reads the sizes of stylesheets, without line heights and ems", () => {
    const css = "a { font: 14px/1.5 var(--sans); }\nb { font-size: 0.9em; }\n/* font-size: 11px */\nc { font-size: 11px; }";
    expect(problems({ "a.css": css })).toEqual([expect.stringContaining("src/a.css:4: `font-size: 11px`")]);
  });

  it("keeps `cn` to the one that knows our sizes", () => {
    expect(problems({ "a.ts": 'import { cn } from "cn";' })).toHaveLength(1);
    expect(problems({ "lib/utils.ts": 'import { createCn } from "cn/config";' })).toEqual([]);
  });

  it("fails on an exception nothing needs", () => {
    const exceptions = [["a.ts", "text-[10px]", "why"]];
    expect(problems({ "a.ts": 'export const a = "text-[10px]";' }, exceptions)).toEqual([]);
    expect(problems({ "a.ts": "export const a = 1;" }, exceptions)).toEqual([expect.stringContaining("unused")]);
  });
});
