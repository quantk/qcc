import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import starlightLinksValidator from 'starlight-links-validator';
import { remarkDocs, repoUrl } from './src/lib/docs.mjs';
import { checkMovedSections } from './src/lib/moved.mjs';

export default defineConfig({
  site: 'https://qcc.quantick.dev',
  markdown: {
    // The pages are full of `--flags` written outside code spans; no en dashes there.
    smartypants: false,
    remarkPlugins: [remarkDocs],
  },
  // The pages and their pictures live in ../docs, outside this project.
  vite: {
    server: { fs: { allow: ['..'] } },
  },
  integrations: [
    starlight({
      title: 'qcc',
      description:
        'A control center for coding agents: run Claude Code, Codex, opencode, Antigravity, Cursor and DeepSeek Harness side by side, watch them in one place and let agents delegate to agents.',
      logo: { src: './src/assets/logo.svg', alt: 'qcc' },
      favicon: '/favicon.svg',
      social: [{ icon: 'github', label: 'GitHub', href: repoUrl }],
      lastUpdated: false,
      disable404Route: true,
      customCss: [
        '@fontsource-variable/inter',
        '@fontsource-variable/jetbrains-mono',
        './src/styles/theme.css',
      ],
      sidebar: [
        { label: 'Start here', items: ['introduction', 'installation', 'quick-start', 'concepts'] },
        {
          label: 'Desktop app',
          items: ['desktop', 'timeline', 'side-panel', 'browser', 'terminal', 'keyboard', 'settings'],
        },
        {
          label: 'Agents',
          items: [
            'agents',
            'models',
            'permissions',
            'running-threads',
            'fork-and-rewind',
            'context-and-limits',
            'mcp',
            'skills',
          ],
        },
        {
          label: 'Workflows',
          items: [
            'projects-and-worktrees',
            'reviews',
            'orchestration',
            'automations',
            'memory',
            'secrets',
            'remote-access',
          ],
        },
        { label: 'Integrations', items: ['github', 'gitlab'] },
        { label: 'Plugins', items: ['using-plugins', 'plugins', 'provider-plugins'] },
        { label: 'Reference', collapsed: true, items: ['cli'] },
        { label: 'Development', collapsed: true, items: ['development', 'releasing'] },
      ],
      plugins: [starlightLinksValidator({ errorOnLocalLinks: true })],
    }),
    checkMovedSections(),
  ],
});
