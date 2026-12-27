import { existsSync, statSync } from 'node:fs'
import { dirname, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vitepress'

const site = dirname(fileURLToPath(import.meta.url))
const repo = resolve(site, '../../..')
const content = resolve(site, '../content')
const github = 'https://github.com/RONNCC/rattlekit'

// The source of truth stays where it is on GitHub: `npm run build` copies
// docs/*.md, DESIGN.md and CONTRIBUTING.md into content/ (gitignored) with
// the same layout, so every relative link between them resolves on the site
// exactly as it does on GitHub. The hand-written landing page in landing/ is
// copied over the build output last.
export default defineConfig({
  lang: 'en-US',
  title: 'RattleKit',
  description:
    'A framework for small desktop apps in the spirit of Tauri: a Rust host draws the window and the OS webview, and your commands run in the host.',
  base: '/rattlekit/',
  srcDir: 'content',

  markdown: {
    // A relative link to anything that is not another page (source file,
    // header, example) points at GitHub: it names a repo path, not a page.
    // A relative link that resolves to nothing fails the build instead of
    // shipping a 404; VitePress checks page links itself.
    config(md) {
      const linkOpen = md.renderer.rules.link_open!
      md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
        const href = tokens[idx].attrGet('href') ?? ''
        if (!/^([a-z][a-z0-9+.-]*:|[#/])/i.test(href)) {
          const [path, hash = ''] = href.split(/(?=#)/)
          // VitePress has already turned page links into .html and checks
          // them itself; only repo paths need resolving here.
          if (!path.endsWith('.md') && !path.endsWith('.html')) {
            const real = resolve(repo, env.relativePath)
            const target = resolve(dirname(real), path)
            if (!target.startsWith(repo) || !existsSync(target)) {
              throw new Error(`Dead link in ${env.relativePath}: ${href}`)
            }
            const kind = statSync(target).isDirectory() ? 'tree' : 'blob'
            tokens[idx].attrSet(
              'href',
              `${github}/${kind}/master/${relative(repo, target)}${hash}`,
            )
          }
        }
        return linkOpen(tokens, idx, options, env, self)
      }
    },
  },

  themeConfig: {
    // Raw href, not base-prefixed: spell the base out. _self because the
    // landing page is not a route in VitePress's router.
    logoLink: { link: '/rattlekit/', target: '_self' },
    nav: [
      { text: 'Docs', link: '/docs/GETTING_STARTED.html' },
      { text: 'GitHub', link: 'https://github.com/RONNCC/rattlekit' },
    ],
    sidebar: [
      {
        text: 'Getting started',
        items: [
          { text: 'Getting Started', link: '/docs/GETTING_STARTED.html' },
          { text: 'Writing apps in Rattle', link: '/docs/RATTLE.html' },
          { text: 'Guides', link: '/docs/GUIDES.html' },
        ],
      },
      {
        text: 'Reference',
        items: [
          { text: 'Architecture', link: '/docs/ARCHITECTURE.html' },
          { text: 'IPC (IPCC)', link: '/docs/IPCC.html' },
          { text: 'C ABI', link: '/docs/ABI.html' },
          { text: 'Benchmarks', link: '/docs/BENCHMARKS.html' },
        ],
      },
      {
        text: 'Project',
        items: [
          { text: 'Design (0.0.1)', link: '/DESIGN.html' },
          { text: 'Contributing', link: '/CONTRIBUTING.html' },
        ],
      },
    ],
    search: { provider: 'local' },
    socialLinks: [{ icon: 'github', link: 'https://github.com/RONNCC/rattlekit' }],
  },
})
