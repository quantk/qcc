import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import starlightLinksValidator from 'starlight-links-validator';
import { remarkDocs, repoUrl } from './src/lib/docs.mjs';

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
        {
          label: 'Getting started',
          items: ['introduction', 'installation', 'quick-start', 'concepts', 'desktop'],
        },
        {
          label: 'Guides',
          items: [
            'agents',
            'projects-and-worktrees',
            'orchestration',
            'secrets',
            'memory',
            'automations',
            'remote-access',
            'github',
            'gitlab',
          ],
        },
        { label: 'Reference', items: ['cli'] },
        { label: 'Extending', items: ['plugins'] },
        { label: 'Development', items: ['development', 'releasing'] },
      ],
      plugins: [starlightLinksValidator({ errorOnLocalLinks: true })],
    }),
  ],
});
