import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

import { describe, expect, it } from 'vitest'

/**
 * What the form builder must not bring in, and where its one new dependency
 * may be reached from (#688 E4, F1, G1, G2; **D-86**; ADR-0046).
 *
 * Read from the source and the manifests, not from the bundle: `check:bundle`
 * holds the bundle, and ESLint's `no-restricted-imports` holds the imports.
 * This holds the things neither sees — a name that is not an import, a
 * manifest pin, and which files may import the drag-and-drop library.
 *
 * # Seen to fail (coding standard §2.9)
 *
 * Run 2026-10-10: `vue-draggable-plus` imported from `FormBuilderPage.vue`
 * reddens *imports the drag library from the two canvas components only*;
 * `"^0.6.1"` in `package.json` reddens *pins vue-draggable-plus exactly*.
 *
 * Run 2026-10-15 (#688 part 2, AC11): `loadEvaluator` imported into
 * `ExpressionProperties.vue` reddens *evaluates nothing in the properties
 * panel …*; a `new RegExp(pattern)` in `ValidationLimitsFields.vue` reddens it
 * too; `JsonLogicBuilder` imported from `FormBuilderPage.vue` reddens *reaches
 * the logic builder from the panel's expressions …*; the panel imported into
 * `JfssRenderer.spec.ts` reddens *keeps the renderer, its specs included, …*.
 *
 * **The builders live in `@kelir/builders`** (ADR-0056), so the tree read here
 * is the application's and the package's together, and each subject is named
 * at its package path. An application file reaches a builder by its subpath,
 * `@kelir/builders/form-builder`, which the patterns below read as well as a
 * file name.
 */

const sources = import.meta.glob<string>(
  ['/src/**/*.{ts,vue}', '/packages/builders/src/**/*.{ts,vue}'],
  {
    query: '?raw',
    import: 'default',
    eager: true,
  },
)

/** Application and package code: no spec, nothing under `lib/testing` or the package's `testing`. */
const application = Object.entries(sources).filter(
  ([path]) =>
    !path.endsWith('.spec.ts') &&
    !path.startsWith('/src/lib/testing/') &&
    !path.startsWith('/packages/builders/src/testing/'),
)

const PKG = '/packages/builders/src'

/** An import of `name` by its subpath's entry: `import { name } from '@kelir/builders/<subpath>'`. */
function bySubpath(name: string, subpath: string): RegExp {
  return new RegExp(
    `import\\s*(?:type\\s*)?\\{[^}]*\\b${name}\\b[^}]*\\}\\s*from\\s*['"]@kelir/builders/${subpath}['"]`,
  )
}

const manifest = JSON.parse(readFileSync(resolve(process.cwd(), 'package.json'), 'utf8')) as {
  dependencies: Record<string, string>
  devDependencies: Record<string, string>
}
const lockfile = JSON.parse(readFileSync(resolve(process.cwd(), 'package-lock.json'), 'utf8')) as {
  packages: Record<string, { version?: string; dependencies?: Record<string, string> }>
}

function importers(pattern: RegExp): string[] {
  return application.filter(([, text]) => pattern.test(text)).map(([path]) => path)
}

describe('the form builder’s boundaries', () => {
  it('reads some application source, so the checks below are not vacuous', () => {
    expect(application.length).toBeGreaterThan(100)
    expect(application.some(([path]) => path.endsWith('FormBuilderPage.vue'))).toBe(true)
  })

  it('imports @kelir/builders/testing from specs alone (ADR-0056 §5)', () => {
    expect(importers(/['"]@kelir\/builders\/testing['"]/)).toEqual([])
  })

  it('imports the E3 meta-schema helper from tests alone (E4, ADR-0035)', () => {
    expect(importers(/testing\/jfss-meta-schema|@kelir\/builders\/testing/)).toEqual([])
    expect(importers(/from ['"]ajv['"]/)).toEqual([])
  })

  it.each([
    ['zod', /from ['"]zod['"]/],
    ['json-logic-js', /json-logic-js['"]/],
    ['customEndpoint', /customEndpoint/],
    ['maxFileSize', /maxFileSize/],
    ['matchesField.targetField', /targetField/],
    ['a `unique` rule name', /['"]unique['"]/],
    ['a re-registered map', /add_operation|addOperation/],
  ])('has no %s in application source (F1, D-86)', (_name, pattern) => {
    expect(importers(pattern)).toEqual([])
  })

  it.each(['zod', 'json-logic-js', 'vuedraggable', 'lucide-vue-next', 'elkjs', 'dagre'])(
    'declares no %s dependency (F1, H1)',
    (name) => {
      expect(manifest.dependencies).not.toHaveProperty(name)
      expect(manifest.devDependencies).not.toHaveProperty(name)
    },
  )

  it('pins vue-draggable-plus exactly at 0.6.1, and the lockfile agrees (G1)', () => {
    expect(manifest.dependencies['vue-draggable-plus']).toBe('0.6.1')
    expect(lockfile.packages[''].dependencies?.['vue-draggable-plus']).toBe('0.6.1')
    expect(lockfile.packages['node_modules/vue-draggable-plus']?.version).toBe('0.6.1')
  })

  it('pins @lucide/vue exactly, and the lockfile carries no lucide-vue-next (H1)', () => {
    const pin = manifest.dependencies['@lucide/vue']

    expect(pin).toMatch(/^\d+\.\d+\.\d+$/)
    expect(lockfile.packages['node_modules/@lucide/vue']?.version).toBe(pin)
    expect(lockfile.packages).not.toHaveProperty('node_modules/lucide-vue-next')
    expect(importers(/lucide-vue-next/)).toEqual([])
  })

  it('imports the drag library from the two canvas components only (G2)', () => {
    expect(importers(/from ['"]vue-draggable-plus['"]/)).toEqual([
      `${PKG}/form-builder/FormBuilderPalette.vue`,
      `${PKG}/form-builder/FormCanvasList.vue`,
    ])
  })

  it('evaluates nothing in the properties panel or the logic builder: no engine, no pattern compiled (D-10, AC11)', () => {
    const panel = application.filter(
      ([path]) =>
        path.startsWith(`${PKG}/form-builder/`) ||
        path.startsWith(`${PKG}/logic-builder/`) ||
        path === '/src/features/admin/FormBuilderPage.vue',
    )

    expect(panel.length).toBeGreaterThan(15)

    for (const [path, text] of panel) {
      expect(text, path).not.toMatch(
        /(?:from |import\()['"](?:@\/lib|(?:\.\.?\/)+engine)\/jsonlogic['"]/,
      )
      expect(text, path).not.toMatch(/datalogic|json-logic-js/)
      expect(text, path).not.toMatch(/new RegExp\(|RegExp\(\s*(props\.|validation)/)
    }
  })

  it('reaches the logic builder from the panel’s expressions and the workflow editor alone (AC12)', () => {
    // The logic builder's own entry re-exports it, as the subpath an
    // application reaches it by, which the second pattern reads.
    const reachers = new RegExp(
      `JsonLogicBuilder\\.vue['"]|${bySubpath('JsonLogicBuilder', 'logic-builder').source}`,
    )

    expect(importers(reachers).filter((path) => path !== `${PKG}/logic-builder/index.ts`)).toEqual([
      `${PKG}/form-builder/ExpressionProperties.vue`,
      `${PKG}/workflow-builder/AssignmentRuleEditor.vue`,
      `${PKG}/workflow-builder/WorkflowTransitionRow.vue`,
    ])
  })

  it('keeps the renderer, its specs included, from importing the form builder', () => {
    const renderer = Object.entries(sources).filter(
      ([path]) => path.startsWith('/src/features/rad/') || path.startsWith(`${PKG}/renderer/`),
    )

    expect(renderer.length).toBeGreaterThan(20)
    expect(
      renderer
        .filter(([, text]) => /form-builder|FormPropertiesPanel/.test(text))
        .map(([path]) => path),
    ).toEqual([])
  })

  it('reaches the canvas components from the form builder page alone (G2)', () => {
    const outside = (name: string) =>
      importers(new RegExp(`${name}\\.vue['"]|${bySubpath(name, 'form-builder').source}`)).filter(
        (path) => !path.startsWith(`${PKG}/form-builder/`),
      )

    expect(outside('FormBuilderPalette')).toEqual(['/src/features/admin/FormBuilderPage.vue'])
    expect(outside('FormBuilderCanvas')).toEqual(['/src/features/admin/FormBuilderPage.vue'])
    expect(outside('FormCanvasList')).toEqual([])
    expect(outside('FormCanvasNode')).toEqual([])
  })

  // #952 AC1: the save-time registry check (#950) refuses `cat` in a
  // `calculate`, so a fixture building one is a form the server would refuse.
  // Reverting any of the four fixtures #952 moved reddens this, and no other
  // case (test-engineer campaign, B13).
  it('builds no fixture with `cat` in a calculate (#952)', () => {
    const fixtures = {
      ...Object.fromEntries(Object.entries(sources).filter(([path]) => path.endsWith('.spec.ts'))),
      ...import.meta.glob<string>(['/src/**/*.json', '/packages/builders/src/**/*.json'], {
        query: '?raw',
        import: 'default',
        eager: true,
      }),
    }
    const catInCalculate = /["']?calculate["']?\s*:\s*\{\s*["']?cat["']?\s*:/

    expect(Object.keys(fixtures).length).toBeGreaterThan(100)
    expect(
      Object.entries(fixtures)
        .filter(([, text]) => catInCalculate.test(text))
        .map(([path]) => path),
    ).toEqual([])
  })
})
