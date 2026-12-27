// Fails when the sources step off the size scale described in README.md ("Design
// tokens and primitives"). The parser is the one Vite ships, so no dependency is
// added for it.

import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { parseSync } from "vite";

const TEXT_HINT =
  "use text-count (11, counters and times), text-meta (12), text-compact (13), text-sm (14), text-base (16) or text-lg (18)";
const RADIUS_HINT =
  "use rounded-control (8), rounded-card (12), rounded-sheet (16), or rounded-xs/rounded-sm for small marks";
const HEIGHT_HINT = "controls are h-6 (in a row), h-7 (`sm`, headers and panels) or h-8 (forms)";

/** Sizes in px that a stylesheet may spell out. */
const CSS_SIZES = [12, 13, 14, 16, 18];

/** Components whose height and text size come from their `size` and not from the caller. */
const CONTROLS = new Set([
  "Button",
  "Choice",
  "EffortPicker",
  "Input",
  "InputGroup",
  "InputGroupButton",
  "InputGroupInput",
  "ModePicker",
  "ModelPicker",
  "SelectTrigger",
  "Toggle",
  "ToggleGroup",
  "ToggleGroupItem",
]);

/**
 * What is off the scale on purpose: the file, the class or declaration exactly as
 * written, and why. An entry that matches nothing fails the check.
 */
export const EXCEPTIONS = [
  ["ui/kit/AgentMark.tsx", "text-[10px]", "two letters inside the agent's badge"],
  ["ui/kit/CodeFence.tsx", "data-language:before:text-[10px]", "the language name set into a code block's border"],
  ["ui/kit/ThreadRef.tsx", "text-[0.92em]", "follows the text it stands in, like markdown's `em`"],
  ["modules/metrics/MetricsView.tsx", "text-2xl", "the big figures of the tiles"],
  ["modules/metrics/MetricsView.tsx", "narrow:text-xl", "the same figures on a phone"],
  ["modules/mcp/McpView.tsx", "text-xl", "the big figures of the tiles"],
  ["modules/insights/Facts.tsx", "text-xl", "the figure of a stat tile"],
  ["modules/context/ContextPanel.tsx", "text-4xl", "the share of the context in use, the panel's one figure"],
  ["modules/context/ContextPanel.tsx", "text-2xl", "that figure when it is a token count"],
  ["modules/insights/ActivityPanel.tsx", "text-4xl", "the running time, the panel's one figure"],
  ["modules/insights/ActivityPanel.tsx", "text-3xl", "that figure in a narrow panel"],
  ["styles.css", "font-size: 15px", "the phone's body text"],
  ["theme.css", "font-size: 15px", "the phone's body text in the timeline"],
  ["modules/changes/ChangesDiff.tsx", "size-[16px]", "a button in a diff's gutter is no taller than its line"],
  ["modules/changes/ChangesDiff.tsx", "size-[1.45em]", "a button in a diff's gutter is no taller than its line"],
  ["ui/kit/DiffView.tsx", "size-[1.45em]", "a button in a diff's gutter is no taller than its line"],
  ["ui/kit/SourceCode.tsx", "h-5", "a button between lines of code"],
  ["ui/kit/ItemMenu.tsx", "h-5", "a button set into a line of the timeline"],
  ["modules/code-nav/UsagesTab.tsx", "h-5", "a usage is a line of code that can be clicked"],
  ["modules/code-nav/UsagesTab.tsx", "text-code", "a usage is a line of code that can be clicked"],
  ["modules/timeline/NoteMarks.tsx", "size-5", "a mark in the margin of a line of text"],
  ["modules/timeline/NoteMarks.tsx", "size-3.5", "a mark in the margin of a line of text"],
  ["modules/turn-summary/TurnSummaryLine.tsx", "size-5", "a button inside the turn's one line"],
  ["shell/ThreadRow.tsx", "size-5", "a button inside a sidebar row, whose density is fixed"],
  ["ui/kit/HtmlPreview.tsx", "h-5", "a segment of a switch that is 26px with its frame"],
  ["modules/files/FileViewer.tsx", "h-5", "a segment of a switch that is 26px with its frame"],
  ["shell/PanelStart.tsx", "h-10", "a tile of the panel's start page, not a control of a row"],
  ["modules/new-thread/NewThreadDialog.tsx", "h-10", "the cards the agent is chosen by"],
];

/** The class without its variants and `!`, and the variants. */
function parts(token) {
  const pieces = [];
  let depth = 0;
  let from = 0;
  for (let at = 0; at < token.length; at++) {
    const char = token[at];
    if (char === "[" || char === "(") depth++;
    else if (char === "]" || char === ")") depth--;
    else if (char === ":" && depth === 0) {
      pieces.push(token.slice(from, at));
      from = at + 1;
    }
  }
  return { base: token.slice(from).replace(/^!|!$/g, ""), variants: pieces };
}

function classProblem(token) {
  const { base } = parts(token);
  if (/^text-\[(-?[\d.]|calc\(|clamp\(|min\(|max\(|length:|$)/.test(base) || base.startsWith("[font-size:"))
    return `arbitrary text size: ${TEXT_HINT}`;
  if (/^rounded(-[trblse]{1,2})?-[[(]/.test(base) && !base.endsWith("[inherit]"))
    return `arbitrary radius: ${RADIUS_HINT}`;
  if (/^text-(\d?xl)(\/.*)?$/.test(base)) return `text above the scale: ${TEXT_HINT}`;
  return null;
}

function controlProblem(token) {
  const { base, variants } = parts(token);
  // `[&_svg]:size-3` and `**:…` size something inside the control.
  if (variants.some((variant) => variant.startsWith("[") || variant.startsWith("*"))) return null;
  const phone = variants.includes("narrow");
  const height = /^(h|size|min-h)-(.+)$/.exec(base);
  if (height) {
    const [, property, value] = height;
    const allowed = {
      h: ["6", "7", "8", "auto", "full"],
      size: ["6", "7", "8", "auto", "full"],
      "min-h": ["0", "8", "touch", "full"],
    }[property];
    if (allowed.includes(value) || (phone && ["9", "10", "11", "touch"].includes(value))) return null;
    return `height off the scale on a control: ${HEIGHT_HINT}`;
  }
  if (/^text-(code|lg)$/.test(base) || /^text-count$/.test(base) || (base === "text-base" && !phone))
    return "text size off the scale on a control: leave it to `size`, or use text-meta, text-compact or text-sm";
  return null;
}

const lineOf = (source, offset) => source.slice(0, offset).split("\n").length;

function walk(node, visit) {
  if (Array.isArray(node)) {
    for (const child of node) walk(child, visit);
    return;
  }
  if (!node || typeof node.type !== "string") return;
  visit(node);
  for (const key in node) {
    const child = node[key];
    if (child && typeof child === "object") walk(child, visit);
  }
}

/** Every string written in the tree, with where it starts. */
function strings(tree) {
  const found = [];
  walk(tree, (node) => {
    if (node.type === "Literal" && typeof node.value === "string") found.push([node.value, node.start]);
    if (node.type === "TemplateElement") found.push([node.value.raw, node.start]);
  });
  return found;
}

function parse(path, source) {
  const { program, errors } = parseSync(path, source);
  if (errors.length > 0) throw new Error(`${path}: ${errors[0].message}`);
  return program;
}

/** What a module declares and imports, to follow a class list kept in a constant. */
function moduleOf(path, source) {
  const program = parse(path, source);
  const constants = new Map();
  const imports = new Map();
  walk(program, (node) => {
    if (node.type === "VariableDeclarator" && node.id.type === "Identifier" && node.init)
      constants.set(node.id.name, node.init);
    if (node.type === "ImportDeclaration") {
      for (const specifier of node.specifiers) {
        if (specifier.type === "ImportSpecifier")
          imports.set(specifier.local.name, [node.source.value, specifier.imported.name]);
      }
    }
  });
  return { path, source, program, constants, imports };
}

/** The strings an expression can put into a class list, following constants. */
function classesOf(expression, module, lookup, seen = new Set()) {
  const found = strings(expression).map(([value, start]) => ({ value, start, module }));
  walk(expression, (node) => {
    if (node.type !== "Identifier") return;
    let owner = module;
    let name = node.name;
    const imported = module.imports.get(name);
    if (imported) {
      owner = lookup(module.path, imported[0]);
      name = imported[1];
    }
    const init = owner?.constants.get(name);
    if (!init || seen.has(init)) return;
    seen.add(init);
    // A component held in a constant is not a class list.
    if (["Literal", "TemplateLiteral", "CallExpression", "ConditionalExpression"].includes(init.type))
      found.push(...classesOf(init, owner, lookup, seen));
  });
  return found;
}

const elementName = (node) => (node.name.type === "JSXIdentifier" ? node.name.name : null);

const attribute = (element, name) =>
  element.attributes.find((found) => found.type === "JSXAttribute" && found.name.name === name);

/** Whether the element is a control, or stands for one through `render`. */
function control(element) {
  const name = elementName(element);
  if (name && CONTROLS.has(name)) return name;
  const rendered = attribute(element, "render")?.value?.expression;
  if (rendered?.type !== "JSXElement") return null;
  return control(rendered.openingElement);
}

function sizesInStylesheet(source) {
  const found = [];
  const bare = source.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " "));
  for (const match of bare.matchAll(/(?<![-\w])(font-size|font)\s*:\s*([^;{}]+)/g)) {
    // In the `font` shorthand, what follows `/` is the line height.
    const value = match[2].replace(/\/\s*[\d.]+(px|rem)?/g, "");
    for (const [, number, unit] of value.matchAll(/(?<![-\w.])([\d.]+)(px|rem)\b/g)) {
      const px = unit === "rem" ? Number(number) * 16 : Number(number);
      if (!CSS_SIZES.includes(px)) found.push({ token: `${match[1]}: ${number}${unit}`, start: match.index });
    }
  }
  return found;
}

/**
 * The problems of a set of files, given as paths relative to `src` with their
 * contents. `exceptions` has the shape of `EXCEPTIONS`.
 */
export function check(files, exceptions = EXCEPTIONS) {
  const modules = new Map();
  for (const [path, source] of Object.entries(files)) {
    if (/\.tsx?$/.test(path)) modules.set(path, moduleOf(path, source));
  }
  const lookup = (from, specifier) => {
    let base;
    if (specifier.startsWith("@/")) base = specifier.slice(2);
    else if (specifier.startsWith(".")) base = join(dirname(from), specifier).split(sep).join("/");
    else return undefined;
    return modules.get(`${base}.ts`) ?? modules.get(`${base}.tsx`) ?? modules.get(`${base}/index.ts`);
  };

  const problems = new Map();
  const used = new Set();
  const report = (path, source, offset, token, hint) => {
    const exception = exceptions.findIndex(([file, what]) => file === path && what === token);
    if (exception !== -1) {
      used.add(exception);
      return;
    }
    const line = lineOf(source, offset);
    problems.set(`${path}:${line}:${token}`, `src/${path}:${line}: \`${token}\`: ${hint}`);
  };
  const tokens = (value, start, module, judge) => {
    for (const token of value.split(/\s+/).filter(Boolean)) {
      const hint = judge(token);
      if (!hint) continue;
      const at = module.source.indexOf(token, start);
      report(module.path, module.source, at === -1 ? start : at, token, hint);
    }
  };

  for (const module of modules.values()) {
    for (const [value, start] of strings(module.program)) tokens(value, start, module, classProblem);

    walk(module.program, (node) => {
      if (node.type === "ImportDeclaration" && /^cn(\/|$)/.test(node.source.value) && module.path !== "lib/utils.ts")
        report(
          module.path,
          module.source,
          node.start,
          node.source.value,
          "import `cn` from `@/lib/utils`: the package's own drops our `text-*` sizes next to a text color",
        );
      if (node.type === "JSXOpeningElement") {
        const name = control(node);
        const className = name && attribute(node, "className");
        if (!className?.value) return;
        for (const found of classesOf(className.value, module, lookup)) {
          tokens(found.value, found.start, found.module, (token) => {
            const hint = controlProblem(token);
            return hint && `on <${name}>, ${hint}`;
          });
        }
      }
      if (node.type === "Property" && node.key.name === "fontSize" && typeof node.value.value === "number") {
        if (!CSS_SIZES.includes(node.value.value))
          report(module.path, module.source, node.start, `fontSize: ${node.value.value}`, TEXT_HINT);
      }
    });
  }

  for (const [path, source] of Object.entries(files)) {
    if (!path.endsWith(".css")) continue;
    for (const { token, start } of sizesInStylesheet(source))
      report(path, source, start, token, `font size off the scale: ${CSS_SIZES.join(", ")}px, or a --text-* token`);
  }

  exceptions.forEach(([file, what], index) => {
    if (!used.has(index))
      problems.set(`unused:${index}`, `scripts/check-design.mjs: unused exception \`${what}\` for src/${file}: remove it`);
  });
  return [...problems.values()];
}

function main() {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "../src");
  const files = {};
  for (const entry of readdirSync(root, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile() || !/\.(tsx?|css)$/.test(entry.name) || /\.(test|gen|d)\.tsx?$/.test(entry.name)) continue;
    const path = join(entry.parentPath, entry.name);
    files[relative(root, path).split(sep).join("/")] = readFileSync(path, "utf8");
  }
  const problems = check(files);
  if (problems.length === 0) return;
  console.error(`Off the size scale (README.md, "Design tokens and primitives"):\n\n${problems.sort().join("\n")}\n`);
  process.exitCode = 1;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
