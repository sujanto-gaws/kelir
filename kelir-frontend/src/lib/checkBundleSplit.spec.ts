// @vitest-environment node
// Node's types are pulled in for this file alone, as `jsonlogic.parity.spec.ts`
// does: it runs a script and writes a build's metadata to a scratch directory.
/// <reference types="node" />
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'

import { afterEach, beforeEach, describe, expect, it } from 'vitest'

/**
 * `scripts/check-bundle-split.mjs` against builds made to break it (#687,
 * ADR-0046 §5): the test-engineer campaign over PR #719.
 *
 * **The script is the only thing holding Vue Flow and dagre off first load,
 * and until now it was seen red only by hand**, on the builds its author
 * thought to try. Here it runs against `.vite` metadata written to a scratch
 * directory — a manifest, `chunk-packages.json` and `stylesheet-packages.json`
 * shaped as the real build writes them (2026-10-10), and since #749 the text
 * of each CSS file and `index.html`, which the third check searches — once
 * clean, and once
 * for each way the graph's subject can reach first load. Each case names the
 * check it expects to fail by that check's own words, so a check that stops
 * failing is seen even when another one catches the build.
 *
 * The script finds the build at `../kelir-frontend/dist/.vite` from its own
 * folder, so it is copied into the same layout under the scratch directory.
 * It is copied on every run, so an edit to the script is what is tested.
 * This file lives in `src/` because that is what Vitest runs.
 */

const SCRIPT = resolve(__dirname, '../../../scripts/check-bundle-split.mjs')

type Manifest = Record<
  string,
  {
    file: string
    isEntry?: boolean
    isDynamicEntry?: boolean
    name?: string
    imports?: string[]
    dynamicImports?: string[]
    css?: string[]
    assets?: string[]
  }
>

interface Build {
  manifest: Manifest
  carried: Record<string, string[]>
  styled: Record<string, string[]> | null
  /**
   * `chunk-package-modules.json` (#688): how many of each package's modules a
   * chunk carries, which the icon-set check counts.
   */
  modules: Record<string, Record<string, number>>
  /**
   * The text of each CSS file under `dist/`, and `dist/index.html` (#749): the
   * script searches first-load stylesheets for a subject's marker.
   */
  stylesheetText: Record<string, string>
  html: string
}

const ENTRY = 'assets/index-CQaDf5LZ.js'
const ENTRY_CSS = 'assets/index-Q-iWR29A.css'
const LAYOUT = 'assets/AppLayout-CXiqFNvo.js'
const DASHBOARD = 'assets/DashboardPage-Cuw3tNRG.js'
const GRAPH = 'assets/graph-Jmrvbe9i.js'
const GRAPH_CSS = 'assets/graph-C2GtfgTO.css'
const VUE_FLOW_CSS = ['@vue-flow/controls', '@vue-flow/core']

/** Minified rules of the shape each built stylesheet holds, 2026-11-05. */
const TAILWIND_RULES = '.flex{display:flex}.hidden{display:none}'
const VUE_FLOW_RULES =
  '.vue-flow{position:relative;width:100%}.vue-flow__container{position:absolute}' +
  '.vue-flow__controls{box-shadow:0 0 2px 1px #00000014}'
const SCOPED_GRAPH_RULES = '[data-v-1a2b3c4d] .vue-flow__handle{opacity:0}'
const CDN_STYLE = 'https://unpkg.com/@vue-flow/core@1.48.2/dist/style.css'

/**
 * `dist/index.html`, linking each `href` as a stylesheet, as Vite writes it,
 * with any further `head` markup after the links.
 */
function page(hrefs: string[], head: string[] = []): string {
  return [
    '<!doctype html>',
    '<html lang="en">',
    '  <head>',
    `    <script type="module" crossorigin src="/${ENTRY}"></script>`,
    ...hrefs.map((href) => `    <link rel="stylesheet" crossorigin href="${href}">`),
    ...head.map((markup) => `    ${markup}`),
    '  </head>',
    '  <body><div id="app"></div></body>',
    '</html>',
    '',
  ].join('\n')
}

/** A clean build, as `npm run build` wrote it on this branch: every subject off first load. */
function clean(): Build {
  return {
    manifest: {
      'index.html': {
        file: ENTRY,
        isEntry: true,
        css: [ENTRY_CSS],
        dynamicImports: [
          'src/layouts/AppLayout.vue',
          'src/features/dashboard/DashboardPage.vue',
          '_WorkflowEditorPage-Bc_YsB1j.js',
          'src/features/admin/FormBuilderPage.vue',
          'src/layouts/menuIconModules.ts',
        ],
      },
      // #688: the form builder's page carries the drag library, and the
      // menu-icon map reaches one chunk per icon, both off first load.
      'src/features/admin/FormBuilderPage.vue': {
        file: 'assets/FormBuilderPage-Cl3sNbA1.js',
        imports: ['index.html'],
      },
      'src/layouts/menuIconModules.ts': {
        file: 'assets/menuIconModules-Bjo7U9BT.js',
        imports: ['index.html'],
      },
      'src/layouts/AppLayout.vue': { file: LAYOUT, imports: ['index.html'] },
      'src/features/dashboard/DashboardPage.vue': {
        file: DASHBOARD,
        imports: ['index.html'],
        dynamicImports: ['src/features/dashboard/DocumentStatusChart.vue'],
      },
      'src/features/dashboard/DocumentStatusChart.vue': {
        file: 'assets/DocumentStatusChart-BtcyQ087.js',
        imports: ['index.html'],
      },
      'node_modules/@goplasmatic/datalogic-wasm/web/datalogic_wasm.js': {
        file: 'assets/datalogic_wasm-DNVD5O3Z.js',
        assets: ['assets/datalogic_wasm_bg-BaXwXh77.wasm'],
      },
      'node_modules/@goplasmatic/datalogic-wasm/web/datalogic_wasm_bg.wasm': {
        file: 'assets/datalogic_wasm_bg-BaXwXh77.wasm',
      },
      '_WorkflowEditorPage-Bc_YsB1j.js': {
        file: 'assets/WorkflowEditorPage-Bc_YsB1j.js',
        imports: ['index.html'],
        dynamicImports: ['packages/builders/src/workflow-builder/graph.ts'],
      },
      'packages/builders/src/workflow-builder/graph.ts': {
        file: GRAPH,
        imports: ['index.html'],
        css: [GRAPH_CSS],
      },
    },
    carried: {
      [ENTRY]: ['@vue/runtime-core', 'axios', 'pinia', 'vue-router'],
      [LAYOUT]: ['@lucide/vue'],
      'assets/FormBuilderPage-Cl3sNbA1.js': ['vue-draggable-plus'],
      'assets/menuIconModules-Bjo7U9BT.js': [],
      [DASHBOARD]: [],
      'assets/DocumentStatusChart-BtcyQ087.js': ['@unovis/ts', '@unovis/vue', 'd3-selection'],
      'assets/datalogic_wasm-DNVD5O3Z.js': ['@goplasmatic/datalogic-wasm'],
      'assets/WorkflowEditorPage-Bc_YsB1j.js': [],
      [GRAPH]: ['@dagrejs/dagre', '@vue-flow/controls', '@vue-flow/core'],
    },
    styled: { [ENTRY_CSS]: [], [GRAPH_CSS]: VUE_FLOW_CSS },
    // The layout's own icons on first load; the set, one per chunk, off it.
    modules: { [LAYOUT]: { '@lucide/vue': 28 }, 'assets/file-cog-Dx1.js': { '@lucide/vue': 1851 } },
    stylesheetText: {
      [ENTRY_CSS]: TAILWIND_RULES,
      // Vue Flow's rules, and Kelir's own scoped ones against its classes.
      [GRAPH_CSS]: `${VUE_FLOW_RULES}${SCOPED_GRAPH_RULES}`,
    },
    html: page([`/${ENTRY_CSS}`]),
  }
}

const GRAPH_SUBJECT = 'the workflow graph (Vue Flow and dagre)'
const CHECK_1 = `${GRAPH_SUBJECT} has no chunk of its own`
const CHECK_2 = `${GRAPH_SUBJECT} is on the first-load path`
const CHECK_3 = `${GRAPH_SUBJECT}'s payload is attached to a first-load chunk`
const NO_STYLESHEET = `no stylesheet in the build carries ${GRAPH_SUBJECT}'s CSS`

describe('check-bundle-split.mjs, the workflow graph’s subject', () => {
  let scratch: string

  beforeEach(() => {
    scratch = mkdtempSync(join(tmpdir(), 'kelir-bundle-split-'))
    mkdirSync(join(scratch, 'scripts'))
    mkdirSync(join(scratch, 'kelir-frontend', 'dist', '.vite'), { recursive: true })
    copyFileSync(SCRIPT, join(scratch, 'scripts', 'check-bundle-split.mjs'))
  })

  afterEach(() => {
    rmSync(scratch, { recursive: true, force: true })
  })

  function check(build: Build): { status: number | null; output: string } {
    const vite = join(scratch, 'kelir-frontend', 'dist', '.vite')

    writeFileSync(join(vite, 'manifest.json'), JSON.stringify(build.manifest))
    writeFileSync(join(vite, 'chunk-packages.json'), JSON.stringify(build.carried))
    writeFileSync(join(vite, 'chunk-package-modules.json'), JSON.stringify(build.modules))

    const dist = join(scratch, 'kelir-frontend', 'dist')

    writeFileSync(join(dist, 'index.html'), build.html)

    for (const [file, text] of Object.entries(build.stylesheetText)) {
      mkdirSync(dirname(join(dist, file)), { recursive: true })
      writeFileSync(join(dist, file), text)
    }

    if (build.styled) {
      writeFileSync(join(vite, 'stylesheet-packages.json'), JSON.stringify(build.styled))
    }

    const run = spawnSync(process.execPath, [join(scratch, 'scripts', 'check-bundle-split.mjs')], {
      encoding: 'utf8',
    })

    return { status: run.status, output: `${run.stdout}${run.stderr}` }
  }

  it('passes the build as it is, naming the graph’s split chunk and its stylesheet', () => {
    const run = check(clean())

    expect(run.output).toContain(
      `✓ ${GRAPH_SUBJECT} is off the first-load path — 1 split chunk(s), 0 payload asset(s), 1 stylesheet(s)`,
    )
    expect(run.status).toBe(0)
  })

  describe('check 1: it has a chunk of its own', () => {
    it('fails a build that folded Vue Flow and dagre into the entry', () => {
      const build = clean()

      delete build.manifest['packages/builders/src/workflow-builder/graph.ts']
      delete build.carried[GRAPH]
      build.carried[ENTRY].push('@dagrejs/dagre', '@vue-flow/controls', '@vue-flow/core')
      build.styled = { [ENTRY_CSS]: VUE_FLOW_CSS }

      const run = check(build)

      expect(run.output).toContain(CHECK_1)
      expect(run.output).toContain(`    ${ENTRY}`)
      expect(run.status).toBe(1)
    })
  })

  describe('check 2: nothing on first load carries it', () => {
    it.each([
      ['dagre, in the layout', LAYOUT, '@dagrejs/dagre'],
      ['graphlib, in the dashboard', DASHBOARD, '@dagrejs/graphlib'],
      ['@vueuse/core, in the entry', ENTRY, '@vueuse/core'],
      ['the controls, in the entry', ENTRY, '@vue-flow/controls'],
    ])('fails a build with %s, while the split chunk survives', (_, file, name) => {
      const build = clean()

      build.carried[file] = [...build.carried[file], name]

      const run = check(build)

      expect(run.output).toContain(CHECK_2)
      expect(run.output).toContain(`    ${file}`)
      expect(run.output).not.toContain(CHECK_1)
      expect(run.status).toBe(1)
    })

    it('fails a chunk the home route reaches only through a chain of static imports', () => {
      const build = clean()

      build.manifest['_shared-Xy.js'] = { file: 'assets/shared-Xy.js', imports: ['_deeper-Zz.js'] }
      build.manifest['_deeper-Zz.js'] = { file: 'assets/deeper-Zz.js' }
      build.manifest['src/layouts/AppLayout.vue'].imports = ['index.html', '_shared-Xy.js']
      build.carried['assets/shared-Xy.js'] = []
      build.carried['assets/deeper-Zz.js'] = ['@vue-flow/core']

      const run = check(build)

      expect(run.output).toContain(CHECK_2)
      expect(run.output).toContain('    assets/deeper-Zz.js')
      expect(run.status).toBe(1)
    })

    it('passes a chunk reached only by a dynamic import, the edge the decision paid for', () => {
      const build = clean()

      build.manifest['src/layouts/AppLayout.vue'].dynamicImports = [
        'packages/builders/src/workflow-builder/graph.ts',
      ]

      expect(check(build).status).toBe(0)
    })
  })

  // ADR-0056 §5: `WorkflowGraph.vue` re-exported from `@kelir/builders/workflow-builder`
  // folds Vue Flow into the lazy editor page's chunk, off first load, so checks
  // 1 and 2 pass it. Seen red against a real build, 2026-12-18.
  describe('check 2b: only the chunk split at the graph’s subpath carries it', () => {
    const SPLIT_AT = 'packages/builders/src/workflow-builder/graph.ts'

    it('fails a build whose editor page chunk carries Vue Flow beside the split chunk', () => {
      const build = clean()

      build.carried['assets/WorkflowEditorPage-Bc_YsB1j.js'] = ['@vue-flow/core']

      const run = check(build)

      expect(run.output).toContain(`is carried by a chunk besides the one split at ${SPLIT_AT}`)
      expect(run.output).toContain('    assets/WorkflowEditorPage-Bc_YsB1j.js')
      expect(run.output).not.toContain(CHECK_2)
      expect(run.status).toBe(1)
    })

    it('fails a build whose manifest has no chunk split at the subpath, rather than passing it', () => {
      const build = clean()

      build.manifest['_graph-Elsewhere.js'] = build.manifest[SPLIT_AT]
      delete build.manifest[SPLIT_AT]
      build.manifest['_WorkflowEditorPage-Bc_YsB1j.js'].dynamicImports = ['_graph-Elsewhere.js']

      const run = check(build)

      expect(run.output).toContain(`is split at ${SPLIT_AT}, which the manifest does not hold`)
      expect(run.status).toBe(1)
    })
  })

  describe('check 3: no first-load chunk carries its stylesheets', () => {
    it('fails Vue Flow’s stylesheets folded into the entry’s CSS, the gap ADR-0046 §5 named', () => {
      const build = clean()

      build.styled = { [ENTRY_CSS]: ['@vue-flow/core'], [GRAPH_CSS]: VUE_FLOW_CSS }

      const run = check(build)

      expect(run.output).toContain(CHECK_3)
      expect(run.output).toContain(`    ${ENTRY_CSS}`)
      expect(run.output).not.toContain(CHECK_1)
      expect(run.output).not.toContain(CHECK_2)
      expect(run.status).toBe(1)
    })

    it('fails them in a CSS file of any name a home-route chunk lists', () => {
      const build = clean()
      const renamed = 'assets/style-0a1b2c3d.css'

      build.manifest['src/layouts/AppLayout.vue'].css = [renamed]
      build.styled = { ...build.styled, [renamed]: ['@vue-flow/controls'] }
      build.stylesheetText[renamed] = '.vue-flow__controls{display:flex}'

      const run = check(build)

      expect(run.output).toContain(CHECK_3)
      expect(run.output).toContain(`    ${renamed}`)
      expect(run.status).toBe(1)
    })

    it('passes them in a CSS file of any name that only the graph’s chunk lists', () => {
      const build = clean()
      const renamed = 'assets/vue-flow-9f8e7d6c.css'

      build.manifest['packages/builders/src/workflow-builder/graph.ts'].css = [renamed]
      build.styled = { [ENTRY_CSS]: [], [renamed]: VUE_FLOW_CSS }
      build.stylesheetText = { [ENTRY_CSS]: TAILWIND_RULES, [renamed]: VUE_FLOW_RULES }

      const run = check(build)

      expect(run.output).toContain('1 split chunk(s), 0 payload asset(s), 1 stylesheet(s)')
      expect(run.status).toBe(0)
    })

    it('reads a stylesheet off first load only from `css`, not from `assets`', () => {
      const build = clean()

      // Listed as an asset of the entry and as nothing's CSS: not first-load CSS.
      build.manifest['index.html'].assets = [GRAPH_CSS]

      expect(check(build).status).toBe(0)
    })
  })

  describe('check 3, by the text of a first-load stylesheet, whatever route (#749)', () => {
    it('fails Vue Flow’s rules inlined into the entry’s CSS by a CSS `@import`, which the map never sees', () => {
      const build = clean()

      // What `@import '@vue-flow/core/dist/style.css'` in main.css built,
      // 2026-11-05: the rules in index-*.css, and the map's entry for it empty.
      build.stylesheetText[ENTRY_CSS] = `${VUE_FLOW_RULES}${TAILWIND_RULES}`

      const run = check(build)

      expect(build.styled![ENTRY_CSS]).toEqual([])
      expect(run.output).toContain(CHECK_3)
      expect(run.output).toContain(`    ${ENTRY_CSS}`)
      expect(run.output).not.toContain(CHECK_1)
      expect(run.output).not.toContain(CHECK_2)
      expect(run.status).toBe(1)
    })

    it('fails them in a stylesheet only `index.html` links, as a file copied from `public/` is', () => {
      const build = clean()

      build.stylesheetText['vendor/vue-flow.css'] = VUE_FLOW_RULES
      build.html = page([`/${ENTRY_CSS}`, '/vendor/vue-flow.css'])

      const run = check(build)

      expect(run.output).toContain(CHECK_3)
      expect(run.output).toContain('    vendor/vue-flow.css')
      expect(run.status).toBe(1)
    })

    it('fails them in a file a first-load stylesheet `@import`s, followed through the build', () => {
      const build = clean()

      build.stylesheetText[ENTRY_CSS] = `@import url("./vendor-1a2b.css");${TAILWIND_RULES}`
      build.stylesheetText['assets/vendor-1a2b.css'] = `@import"/deeper.css";`
      build.stylesheetText['deeper.css'] = VUE_FLOW_RULES

      const run = check(build)

      expect(run.output).toContain(CHECK_3)
      expect(run.output).toContain('    deeper.css')
      expect(run.output).not.toContain(`    ${ENTRY_CSS}\n`)
      expect(run.status).toBe(1)
    })

    it.each([
      ['an `@import` the build left as written', 'import'],
      ['a `<link>` in index.html', 'link'],
    ])(
      'fails a CDN stylesheet of a guarded package named by %s, whose text it cannot read',
      (_, route) => {
        const build = clean()

        if (route === 'import') {
          build.stylesheetText[ENTRY_CSS] = `@import"${CDN_STYLE}";${TAILWIND_RULES}`
        } else {
          build.html = page([`/${ENTRY_CSS}`, CDN_STYLE])
        }

        const run = check(build)

        expect(run.output).toContain(CHECK_3)
        expect(run.output).toContain(`    ${CDN_STYLE} (named by `)
        expect(run.status).toBe(1)
      },
    )

    it('passes a CDN stylesheet that names no guarded package, which it does not read', () => {
      const build = clean()

      build.stylesheetText[ENTRY_CSS] =
        `@import url(https://fonts.googleapis.com/css2?family=Inter);${TAILWIND_RULES}`

      expect(check(build).status).toBe(0)
    })

    it('fails them in a `<style>` element of index.html, which Vite leaves as written (F7)', () => {
      const build = clean()

      build.html = page(
        [`/${ENTRY_CSS}`],
        ['<style>', '  .vue-flow__pane { cursor: grab; }', '</style>'],
      )

      const run = check(build)

      expect(run.output).toContain(CHECK_3)
      expect(run.output).toContain('    index.html <style> 1 — ')
      expect(run.output).toContain('.vue-flow__pane')
      expect(run.status).toBe(1)
    })

    it.each([
      ['a CDN URL', CDN_STYLE, `    ${CDN_STYLE} (named by index.html, not in the build)`],
      ['a file of the build', '/vendor/vue-flow.css', '    vendor/vue-flow.css — '],
    ])(
      'fails a style preload of %s, which first load fetches whether or not its onload runs (F9)',
      (_, href, listed) => {
        const build = clean()

        build.stylesheetText['vendor/vue-flow.css'] = VUE_FLOW_RULES
        build.html = page(
          [`/${ENTRY_CSS}`],
          [`<link rel="preload" as="style" href="${href}" onload="this.rel='stylesheet'">`],
        )

        const run = check(build)

        expect(run.output).toContain(CHECK_3)
        expect(run.output).toContain(listed)
        expect(run.status).toBe(1)
      },
    )

    it('passes a preload that is not a stylesheet, and an attribute that only ends in `rel`', () => {
      const build = clean()

      build.stylesheetText['vendor/vue-flow.css'] = VUE_FLOW_RULES
      build.html = page(
        [`/${ENTRY_CSS}`],
        [
          '<link rel="preload" as="font" href="/vendor/vue-flow.css" crossorigin>',
          '<link data-rel="stylesheet" rel="icon" href="/vendor/vue-flow.css">',
        ],
      )

      expect(check(build).status).toBe(0)
    })

    it('says a marker found by text may be a Tailwind utility a lazy component asked for (F6)', () => {
      const build = clean()

      // What an arbitrary variant naming `.vue-flow__edge-path` in
      // WorkflowGraph.vue makes Tailwind write into the entry's CSS. The class
      // is assembled from parts, never written whole in a source file:
      // Tailwind scans this file too, and a whole one here put the rule on the
      // real build's first load (seen 2026-11-05).
      const variant = ['[&_', '.vue-flow__edge-path]', ':stroke-primary'].join('')
      const escaped = variant.replace(/[[\]&.:]/g, (character) => `\\${character}`)
      build.stylesheetText[ENTRY_CSS] =
        `${TAILWIND_RULES}.${escaped} .vue-flow__edge-path{stroke:var(--color-primary)}`

      const run = check(build)

      expect(run.output).toContain(CHECK_3)
      expect(run.output).toContain(`    ${ENTRY_CSS} — …`)
      expect(run.output).toContain('a utility class Tailwind wrote for a lazy component')
      expect(run.output).toContain("move it into the component's scoped <style>")
      expect(run.status).toBe(1)
    })

    it('does not name the Tailwind cause when only the map found the stylesheet', () => {
      const build = clean()

      build.styled = { [ENTRY_CSS]: ['@vue-flow/core'], [GRAPH_CSS]: VUE_FLOW_CSS }

      const run = check(build)

      expect(run.output).toContain(CHECK_3)
      expect(run.output).not.toContain('a utility class Tailwind wrote')
      expect(run.status).toBe(1)
    })

    it('passes the graph’s lazy stylesheet carrying the marker, Kelir’s scoped rules with it', () => {
      const run = check(clean())

      expect(run.output).toContain(
        `✓ ${GRAPH_SUBJECT} is off the first-load path — 1 split chunk(s), 0 payload asset(s), ` +
          '1 stylesheet(s); `.vue-flow__` in none of 1 first-load stylesheet(s)',
      )
      expect(run.status).toBe(0)
    })

    it('fails a first-load stylesheet the manifest names and the build lacks, rather than skipping it', () => {
      const build = clean()

      delete build.stylesheetText[ENTRY_CSS]

      const run = check(build)

      expect(run.output).toContain(`dist/${ENTRY_CSS} is not readable (ENOENT)`)
      expect(run.output).toContain('the build is stale or partial')
      expect(run.status).toBe(1)
    })
  })

  describe('a marker must be found, and a subject that ships CSS must have one (#749)', () => {
    it('fails a marker in none of the stylesheets the map credits to the subject', () => {
      const build = clean()

      // The library renamed its classes, and only rules that are not its own
      // remain: the marker would then be searched for on first load in vain.
      build.stylesheetText[GRAPH_CSS] = '.vf__container{position:absolute}'

      const run = check(build)

      expect(run.output).toContain(
        `${GRAPH_SUBJECT}'s stylesheet marker \`.vue-flow__\` is in none of the stylesheets`,
      )
      expect(run.output).toContain(`    ${GRAPH_CSS}`)
      expect(run.status).toBe(1)
    })

    it('does not count the marker in a stylesheet the map does not credit to the subject', () => {
      const build = clean()

      // Off first load and carrying the marker, but not one of the graph's.
      build.stylesheetText[GRAPH_CSS] = '.vf__container{position:absolute}'
      build.stylesheetText['assets/other-9z.css'] = VUE_FLOW_RULES

      const run = check(build)

      expect(run.output).toContain('is in none of the stylesheets that')
      expect(run.status).toBe(1)
    })

    it('fails a subject whose package now ships a stylesheet and that names no marker', () => {
      const build = clean()
      const builderCss = 'assets/FormBuilderPage-Ab12.css'

      build.manifest['src/features/admin/FormBuilderPage.vue'].css = [builderCss]
      build.styled = { ...build.styled, [builderCss]: ['vue-draggable-plus'] }
      build.stylesheetText[builderCss] = '.sortable-ghost{opacity:.5}'

      const run = check(build)

      expect(run.output).toContain(
        "the form builder's drag-and-drop library ships a stylesheet now, and its subject names no stylesheetMarker",
      )
      expect(run.output).toContain(`    ${builderCss}`)
      expect(run.status).toBe(1)
    })
  })

  describe('a subject that ships a stylesheet must be seen in one', () => {
    it('fails a build whose stylesheet map records none of Vue Flow’s', () => {
      const build = clean()

      build.styled = { [ENTRY_CSS]: [], [GRAPH_CSS]: [] }

      const run = check(build)

      expect(run.output).toContain(NO_STYLESHEET)
      expect(run.status).toBe(1)
    })

    it('fails a build whose stylesheet map is empty', () => {
      const build = clean()

      build.styled = {}

      const run = check(build)

      expect(run.output).toContain(NO_STYLESHEET)
      expect(run.status).toBe(1)
    })

    it('fails a build with no stylesheet map at all, and says what writes it', () => {
      const build = clean()

      build.styled = null

      const run = check(build)

      expect(run.output).toContain('stylesheet-packages.json is not readable')
      expect(run.output).toContain('`kelir-chunk-packages` plugin')
      expect(run.status).toBe(1)
    })

    it('asks no stylesheet of a subject that ships none', () => {
      const build = clean()

      // Unovis and the evaluator have no stylesheet in the map; the build passes.
      expect(Object.values(build.styled!).flat()).not.toContain('@unovis/ts')
      expect(check(build).output).toContain(
        '✓ the Unovis chart library is off the first-load path — 1 split chunk(s), 0 payload asset(s), 0 stylesheet(s)',
      )
    })
  })

  describe('the icon set (#688, after #698)', () => {
    it('passes the layout’s own icons on first load, naming the count', () => {
      const run = check(clean())

      expect(run.output).toContain(
        '✓ the @lucide/vue icon set is off the first-load path — 28 of its 1879 module(s) on first load (limit 100)',
      )
      expect(run.status).toBe(0)
    })

    it('fails a build whose layout carries the whole set, as `import * as` put it there', () => {
      const build = clean()

      build.modules = { [LAYOUT]: { '@lucide/vue': 1879 } }

      const run = check(build)

      expect(run.output).toContain(
        'first load carries 1879 @lucide/vue modules, over the limit of 100',
      )
      expect(run.output).toContain(`    ${LAYOUT} (1879)`)
      expect(run.status).toBe(1)
    })

    it('fails a build that carries no more of the set than the limit, rather than passing on nothing', () => {
      const build = clean()

      build.modules = { [LAYOUT]: { '@lucide/vue': 28 } }

      const run = check(build)

      expect(run.output).toContain('so the check below would pass by not finding')
      expect(run.status).toBe(1)
    })

    it('finds the layout by its name when Vite keys its chunk `_AppLayout-…`', () => {
      const build = clean()
      const { file, imports } = build.manifest['src/layouts/AppLayout.vue']

      delete build.manifest['src/layouts/AppLayout.vue']
      build.manifest['_AppLayout-CXiqFNvo.js'] = {
        file,
        imports,
        name: 'AppLayout',
        isDynamicEntry: true,
      }
      build.modules = { [LAYOUT]: { '@lucide/vue': 1879 } }

      // Found, so its 1,879 icons are counted as first load, and the build fails.
      const run = check(build)

      expect(run.output).not.toContain('the home route has no chunk')
      expect(run.output).toContain('first load carries 1879 @lucide/vue modules')
      expect(run.status).toBe(1)
    })
  })

  it('fails a build where no chunk carries the graph at all, rather than passing on nothing', () => {
    const build = clean()

    delete build.carried[GRAPH]

    const run = check(build)

    expect(run.output).toContain(
      'no chunk in the build carries @vue-flow/core or @vue-flow/controls or @dagrejs/dagre or @dagrejs/graphlib or @vueuse/core',
    )
    expect(run.status).toBe(1)
  })
})
