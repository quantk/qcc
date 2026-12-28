// The pages of the site are the Markdown files of `docs/` in the repository root,
// written to read well on GitHub: no frontmatter, a `# Title` first, links between
// files as `other.md#anchor`. This module adapts them to Starlight without
// touching them.
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { glob } from 'astro/loaders';
import { movedScript } from './moved.mjs';

export const docsDir = fileURLToPath(new URL('../../../docs/', import.meta.url));
// `src/content/docs` links to `docs/`: Starlight's tools (the link validator) look for
// pages there, while the files stay where GitHub shows them.
const linkedDocsDir = fileURLToPath(new URL('../content/docs/', import.meta.url));
const repoDir = path.dirname(docsDir.replace(/\/$/, ''));
export const repoUrl = 'https://github.com/quantk/qcc';

/** The URL of a page made from `docs/<name>.md`. `docs/README.md` is GitHub's index of the folder. */
function pageUrl(file) {
  const name = path.basename(file, '.md').toLowerCase();
  return name === 'readme' ? '/' : `/${name}/`;
}

/** The first `# ` heading and the paragraph after it, as plain text. */
function titleAndDescription(markdown) {
  const lines = markdown.split('\n');
  const headingAt = lines.findIndex((line) => line.startsWith('# '));
  const title = headingAt >= 0 ? plain(lines[headingAt].slice(2)) : undefined;
  const paragraph = [];
  for (const line of lines.slice(headingAt + 1)) {
    if (line.trim() === '') {
      if (paragraph.length) break;
      continue;
    }
    if (/^(#|```|\||!\[|<|- |\d+\. )/.test(line)) {
      if (paragraph.length) break;
      continue;
    }
    paragraph.push(line.trim());
  }
  let description = plain(paragraph.join(' '));
  if (description.length > 200) {
    const sentence = description.slice(0, 200).lastIndexOf('. ');
    description = sentence > 60 ? description.slice(0, sentence + 1) : `${description.slice(0, 197)}…`;
  }
  return { title, description: description || undefined };
}

function plain(text) {
  return text
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/[`*_]/g, '')
    .trim();
}

/** The `docs` collection: every page of `docs/` with its title taken from its heading. */
export function docsLoader() {
  const loader = glob({ base: linkedDocsDir, pattern: ['*.md', '!README.md'] });
  return {
    name: 'qcc-docs-loader',
    load: async (context) => {
      const parseData = async (entry) => {
        const markdown = await readFile(entry.filePath, 'utf8');
        const derived = titleAndDescription(markdown);
        // A generated page is changed where it is generated from, not on GitHub.
        derived.editUrl = markdown.includes('Do not edit by hand.')
          ? false
          : `${repoUrl}/edit/main/docs/${path.basename(entry.filePath)}`;
        const script = movedScript(path.basename(entry.filePath, '.md'));
        if (script) derived.head = [script];
        return context.parseData({ ...entry, data: { ...derived, ...entry.data } });
      };
      return loader.load({ ...context, parseData });
    },
  };
}

/**
 * Remark plugin for the pages of `docs/`: drops the `# Title` (Starlight prints the
 * title itself) and turns links that work on GitHub into links of the site. A link to
 * another page becomes that page's URL; a link to a file elsewhere in the repository
 * goes to the file on GitHub.
 */
export function remarkDocs() {
  return (tree, file) => {
    let source = file.path && path.resolve(file.path);
    if (source?.startsWith(linkedDocsDir)) source = path.join(docsDir, path.relative(linkedDocsDir, source));
    if (!source?.startsWith(docsDir)) return;

    const first = tree.children.findIndex((node) => node.type !== 'yaml' && node.type !== 'html');
    if (tree.children[first]?.type === 'heading' && tree.children[first].depth === 1) {
      tree.children.splice(first, 1);
    }

    const visit = (node) => {
      if ((node.type === 'link' || node.type === 'definition') && node.url) {
        node.url = siteUrl(node.url, path.dirname(source));
      }
      node.children?.forEach(visit);
    };
    visit(tree);
  };
}

function siteUrl(url, fromDir) {
  if (/^[a-z][a-z0-9+.-]*:/i.test(url) || url.startsWith('#') || url.startsWith('/')) return url;
  const hashAt = url.indexOf('#');
  const target = hashAt >= 0 ? url.slice(0, hashAt) : url;
  const hash = hashAt >= 0 ? url.slice(hashAt) : '';
  const resolved = path.resolve(fromDir, target);
  if (path.dirname(resolved) === docsDir.replace(/\/$/, '') && resolved.endsWith('.md')) {
    return pageUrl(resolved) + hash;
  }
  if (resolved.startsWith(repoDir + path.sep)) {
    return `${repoUrl}/blob/main/${path.relative(repoDir, resolved)}${hash}`;
  }
  return url;
}
