// Sections that moved to another page. A fragment never reaches the server, so links from
// outside to an old anchor are followed by a script on the page that had the section. Each
// value is a page of `docs/`, with the anchor there.
import { readFile } from 'node:fs/promises';

export const moved = {
  desktop: {
    'running-it': '/development/#running-the-desktop-app',
    'what-it-shows': '/desktop/#the-window',
    metrics: '/context-and-limits/#metrics',
    'usage-limits': '/context-and-limits/#subscription-usage-limits',
    thread: '/timeline/',
    'stopping-what-an-agent-runs': '/running-threads/#stopping-one-task',
    'replies-and-notes': '/timeline/#replies-and-notes',
    'what-agents-are-told': '/timeline/#what-agents-are-told',
    mermaid: '/timeline/#mermaid',
    pictures: '/timeline/#pictures',
    charts: '/timeline/#charts',
    'html-mockups': '/timeline/#html-mockups',
    changes: '/side-panel/#changes',
    files: '/side-panel/#files',
    'line-comments': '/side-panel/#line-comments',
    'side-panel': '/side-panel/',
    summary: '/side-panel/#summary',
    sections: '/side-panel/#sections',
    browser: '/browser/',
    'a-page-made-of-the-threads-files': '/browser/#a-page-made-of-the-threads-files',
    'windows-of-their-own': '/browser/#windows-of-their-own',
    'browser-profiles': '/browser/#browser-profiles',
    'importing-sign-ins-from-your-browser': '/browser/#importing-sign-ins-from-your-browser',
    'agents-in-the-browser': '/browser/#agents-in-the-browser',
    terminal: '/terminal/',
    'agents-in-the-terminal': '/terminal/#agents-in-the-terminal',
    'open-in-editor': '/side-panel/#open-in-editor',
    'side-panel-width': '/side-panel/#side-panel-width',
    'vim-mode': '/keyboard/#vim-mode',
    settings: '/settings/',
    secrets: '/secrets/#in-the-app',
    'remote-access': '/remote-access/#turning-it-on',
    automations: '/automations/#in-the-app',
    'mcp-servers': '/mcp/#in-the-app',
    skills: '/skills/#in-the-app',
    'block-layout': '/settings/#block-layout',
    'settings-kept-by-the-daemon': '/settings/#settings-kept-by-the-daemon',
    'backend-and-protocol-types': '/development/#backend-and-protocol-types',
  },
  agents: {
    models: '/models/#models',
    'thread-titles': '/running-threads/#thread-titles',
    effort: '/models/#effort',
    'switching-agent-and-model': '/models/#switching-agent-and-model',
    'plugin-settings': '/using-plugins/#plugin-settings',
    'mcp-servers': '/mcp/',
    'servers-that-sign-in-with-oauth': '/mcp/#servers-that-sign-in-with-oauth',
    'stdio-for-agents-without-http': '/mcp/#stdio-for-agents-without-http',
    'changes-reach-running-sessions': '/mcp/#changes-reach-running-sessions',
    status: '/mcp/#status',
    'turning-a-server-off-in-one-thread': '/mcp/#turning-a-server-off-in-one-thread',
    'permission-mode': '/permissions/#permission-mode',
    'messages-during-a-turn': '/running-threads/#messages-during-a-turn',
    'new-conversation-and-compaction': '/running-threads/#new-conversation-and-compaction',
    'task-list': '/running-threads/#task-list',
    'background-waits': '/running-threads/#background-waits',
    'stopping-one-task': '/running-threads/#stopping-one-task',
    'output-while-a-command-runs': '/running-threads/#output-while-a-command-runs',
    'sub-agents': '/running-threads/#sub-agents',
    'forking-a-thread': '/fork-and-rewind/#forking-a-thread',
    'going-back-to-the-files-of-a-turn': '/fork-and-rewind/#going-back-to-the-files-of-a-turn',
    'rewinding-a-thread': '/fork-and-rewind/#rewinding-a-thread',
    'what-the-context-is-made-of': '/context-and-limits/#what-the-context-is-made-of',
    'subscription-usage-limits': '/context-and-limits/#subscription-usage-limits',
    'resuming-after-a-limit': '/context-and-limits/#resuming-after-a-limit',
    'notes-on-a-message': '/running-threads/#notes-on-a-message',
    attachments: '/running-threads/#attachments',
    skills: '/skills/',
  },
  plugins: {
    'installing-and-permissions': '/using-plugins/#installing-and-permissions',
    'turning-plugins-on-and-off': '/using-plugins/#turning-plugins-on-and-off',
    'permission-modes-of-a-provider': '/provider-plugins/#permission-modes-of-a-provider',
    'the-agents-mark': '/provider-plugins/#the-agents-mark',
    'forking-sessions': '/provider-plugins/#forking-sessions',
    'commands-that-print-as-they-run': '/provider-plugins/#commands-that-print-as-they-run',
    'what-the-agent-waits-on': '/provider-plugins/#what-the-agent-waits-on',
    'stopping-a-task': '/provider-plugins/#stopping-a-task',
    'sub-agents': '/provider-plugins/#sub-agents',
  },
};

/** The script of a page that sections have left, as an entry of its `head`. */
export function movedScript(page) {
  if (!moved[page]) return undefined;
  return {
    tag: 'script',
    content: `(() => {
  const moved = ${JSON.stringify(moved[page])};
  const follow = () => {
    const anchor = location.hash.slice(1);
    if (Object.hasOwn(moved, anchor)) location.replace(moved[anchor]);
  };
  addEventListener('hashchange', follow);
  follow();
})();`,
  };
}

/** Fails the build if a section points nowhere, or if the page it left has it again. */
export function checkMovedSections() {
  return {
    name: 'qcc-check-moved-sections',
    hooks: {
      'astro:build:done': async ({ dir }) => {
        const pages = new Map();
        const anchors = async (page) => {
          if (!pages.has(page)) {
            const html = await readFile(new URL(`${page}/index.html`, dir), 'utf8').catch(() => null);
            pages.set(page, html && new Set([...html.matchAll(/\sid="([^"]*)"/g)].map((match) => match[1])));
          }
          return pages.get(page);
        };
        const problems = [];
        for (const [from, sections] of Object.entries(moved)) {
          const own = await anchors(from);
          if (!own) problems.push(`there is no page /${from}/`);
          for (const [anchor, target] of Object.entries(sections)) {
            const [path, hash] = target.split('#');
            const ids = await anchors(path.replaceAll('/', ''));
            if (!ids) problems.push(`/${from}/#${anchor}: there is no page ${path}`);
            else if (hash && !ids.has(hash)) problems.push(`/${from}/#${anchor}: ${path} has no #${hash}`);
            if (own?.has(anchor)) problems.push(`/${from}/#${anchor}: the page still has this anchor`);
          }
        }
        if (problems.length) throw new Error(`Moved sections (src/lib/moved.mjs):\n${problems.join('\n')}`);
      },
    },
  };
}
