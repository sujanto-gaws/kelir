import { readdirSync, readFileSync } from 'node:fs'
import { join, posix, relative, resolve, sep } from 'node:path'

import { describe, expect, it } from 'vitest'

/**
 * `@kelir/builders` is a boundary (ADR-0056 §2, §5; #1142 trace T 2): nothing
 * in it imports the application by its `@/` alias or by a relative path out of
 * the package. A component that needs the application reads the host instead.
 *
 * **And it imports by name only what it declares** (#1198): a peer of its
 * `package.json`, or itself. So no router, store or HTTP client, which are
 * not peers. A spec may also name the test runner and Node; `./testing` may
 * name Node and the optional peer `ajv`, which a consumer that imports
 * `./testing` must therefore install.
 *
 * Every file is read, its specs included, because a spec reaching into the
 * application would fail where the package is packed and the application is
 * not there. The package's own `tsconfig.json` has no `paths`, so a stray `@/`
 * is a type error too.
 *
 * # Seen to fail
 *
 * Run 2026-12-18: `import { listLookupOptions } from '@/api/rad'` added to
 * `renderer/fields/LookupField.vue` reddens *imports nothing by the
 * application's alias*; `import { useAuthStore } from '../../../src/stores/auth'`
 * added to `host/host.ts` reddens *reaches nothing outside the package …*.
 */

// Read with `fs`, not `import.meta.glob`: a `?raw` import of a `.css` file
// reads as `""` under Vitest, which left the stylesheet half of this checking
// nothing (#1142, test-engineer K4). Keys are relative to the package's `src/`,
// as `./renderer/JfssForm.vue`, and `../package.json` for the manifest.
const PACKAGE = resolve(process.cwd(), 'packages/builders')

function readTree(dir: string, files: Record<string, string>): Record<string, string> {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name)

    if (entry.isDirectory()) {
      readTree(path, files)
    } else if (/\.(?:ts|vue|css)$/.test(entry.name)) {
      files[`./${relative(join(PACKAGE, 'src'), path).split(sep).join('/')}`] = readFileSync(
        path,
        'utf8',
      )
    }
  }

  return files
}

const files = readTree(join(PACKAGE, 'src'), {})

// This spec names what it forbids, in its planted cases and its own titles, so
// it is left out of what it reads, as `import.meta.glob` left out its importer.
delete files['./boundary.spec.ts']

for (const manifest of ['package.json', 'tsconfig.json']) {
  files[`../${manifest}`] = readFileSync(join(PACKAGE, manifest), 'utf8')
}

/** The string literals in a call's first argument, a string or an array of them. */
function literalsIn(argument: string): string[] {
  return [...argument.matchAll(/(['"`])((?:(?!\1)[^\\$]|\\.)*)\1/g)].map((match) => match[2])
}

/**
 * Every module specifier a file names: static, dynamic, re-exported, mocked,
 * required, globbed or `@import`ed. Exported so the planted cases below run
 * through the same matcher the package is checked with.
 */
function specifiers(text: string): string[] {
  const found: string[] = []
  const single = [
    /^\s*(?:import|export)\b[^'"]*?\bfrom\s*['"]([^'"]+)['"]/gm,
    /^\s*import\s*['"]([^'"]+)['"]/gm,
    /\bimport\(\s*(['"`])([^'"`$]+)\1/g,
    /\bvi\.(?:mock|doMock|unmock|importActual)(?:<[^>]*>)?\(\s*(['"`])([^'"`$]+)\1/g,
    /\brequire(?:\.resolve)?\(\s*(['"`])([^'"`$]+)\1/g,
    /@import\s+(?:url\(\s*)?['"]([^'"]+)['"]/g,
  ]

  for (const pattern of single) {
    for (const match of text.matchAll(pattern)) {
      found.push(match[match.length - 1])
    }
  }

  // `import.meta.glob('…')` and `import.meta.glob(['…', '…'])`, typed or not.
  for (const match of text.matchAll(
    /\bimport\.meta\.glob(?:Eager)?(?:<[^>]*>)?\(\s*(\[[^\]]*\]|['"`][^'"`]*['"`])/g,
  )) {
    found.push(...literalsIn(match[1]))
  }

  return found
}

/** Whether a file names the application by its `@/` alias, in any of the forms above. */
function reachesAlias(text: string): boolean {
  return specifiers(text).some((specifier) => specifier.replace(/^!/, '').startsWith('@/'))
}

/** The package a bare specifier names: `vue`, or `@scope/name` of `@scope/name/sub/path`. */
function packageOf(specifier: string): string {
  const [first, second] = specifier.split('/')

  return first.startsWith('@') ? `${first}/${second}` : first
}

/** Whether a specifier names a package, and not a path, an alias or a URL. */
function isBare(specifier: string): boolean {
  return !/^(?:[./!]|@\/|[a-z]+:)/.test(specifier) || specifier.startsWith('node:')
}

const manifest = JSON.parse(files['../package.json']) as {
  name: string
  peerDependencies: Record<string, string>
  peerDependenciesMeta?: Record<string, { optional?: boolean }>
}

/** What a spec, and only a spec, may also import: the test runner and Node. */
const SPEC_ONLY = ['vitest', '@vue/test-utils']

/**
 * The packages a file may import by name: the declared peers and the package
 * itself; in a spec, the test runner and Node's own modules too. An optional
 * peer is for `./testing` alone, since a consumer may not have it.
 */
function mayImport(path: string, named: string): boolean {
  const name = packageOf(named)
  const spec = path.endsWith('.spec.ts')

  if (name.startsWith('node:')) {
    return spec || path.startsWith('./testing/')
  }
  if (SPEC_ONLY.includes(name)) {
    return spec
  }
  if (manifest.peerDependenciesMeta?.[name]?.optional === true) {
    return spec || path.startsWith('./testing/')
  }

  return name === manifest.name || name in manifest.peerDependencies
}

describe('@kelir/builders’s boundary', () => {
  it('reads its files, so the checks below are not vacuous', () => {
    const paths = Object.keys(files)

    expect(paths.length).toBeGreaterThan(150)
    expect(paths).toContain('../package.json')
    expect(paths).toContain('./renderer/fields/LookupField.vue')
    expect(specifiers(files['./renderer/JfssForm.vue'])).toContain('./JfssRenderer.vue')
    // The stylesheet is read for what it is, not as an empty `?raw` module.
    expect(files['./theme.css']).toContain('@theme')
  })

  // Planted, as strings, through the matcher the package is checked with: a
  // weakened `@/` check fails here even while the package itself is clean.
  it.each([
    ['a static import', "import { x } from '@/api/rad'"],
    ['a type import', "import type { X } from '@/types/api'"],
    ['a re-export', "export * from '@/lib/utils'"],
    ['a side-effect import', "import '@/styles/main.css'"],
    ['a dynamic import', "const m = await import('@/api/rad')"],
    ['a dynamic import by template', 'const m = await import(`@/api/rad`)'],
    ['a mock', "vi.mock('@/api/rad', () => ({}))"],
    ['a require', "const m = require('@/api/rad')"],
    ['a glob', "import.meta.glob('@/features/**/*.vue', { eager: true })"],
    ['a typed glob of several', "import.meta.glob<string>(['./a.ts', '@/b/**/*.ts'])"],
    ['a negated glob', "import.meta.glob(['./**/*.ts', '!@/lib/**'])"],
    ['a CSS import', "@import '@/styles/main.css';"],
  ])('catches %s by the alias', (_name, text) => {
    expect(reachesAlias(text)).toBe(true)
  })

  it('passes a file that names the alias only in prose or a package name', () => {
    expect(
      reachesAlias("// the application's `@/` alias\nimport { x } from '@kelir/builders/types'"),
    ).toBe(false)
  })

  it('imports nothing by the application’s alias', () => {
    const offenders = Object.entries(files)
      .filter(([, text]) => reachesAlias(text))
      .map(([path]) => path)

    expect(offenders).toEqual([])
  })

  // #1198: the two checks above skip a bare specifier, so nothing refused
  // `vue-router`, `pinia` or an HTTP client imported by name. A peer is what
  // the package declares; anything else it names would resolve only where
  // the application's own `node_modules` happens to hold it.
  it.each([
    ['a router', './form-builder/FormBuilder.vue', 'vue-router'],
    ['a store', './renderer/JfssForm.vue', 'pinia'],
    ['an HTTP client', './host/host.ts', 'axios'],
    ['a subpath of one', './host/host.ts', 'axios/dist/axios.js'],
    ['the test runner outside a spec', './host/host.ts', 'vitest'],
    ['Node outside a spec and ./testing', './renderer/JfssForm.vue', 'node:fs'],
    ['the optional peer outside ./testing', './renderer/JfssForm.vue', 'ajv'],
  ])('refuses %s imported by name', (_name, path, specifier) => {
    expect(isBare(specifier)).toBe(true)
    expect(mayImport(path, specifier)).toBe(false)
  })

  it.each([
    ['a peer', './renderer/JfssForm.vue', 'vue'],
    ['a scoped peer’s stylesheet', './workflow-builder/graph.ts', '@vue-flow/core/dist/style.css'],
    ['the package itself', './testing/keyboard.ts', '@kelir/builders/types'],
    ['the optional peer in ./testing', './testing/metaSchema.ts', 'ajv'],
    ['Node in ./testing', './testing/metaSchema.ts', 'node:fs'],
    ['the test runner in a spec', './renderer/JfssForm.spec.ts', 'vitest'],
  ])('admits %s imported by name', (_name, path, specifier) => {
    expect(isBare(specifier)).toBe(true)
    expect(mayImport(path, specifier)).toBe(true)
  })

  it('imports by name only its declared peers, and the optional one only from ./testing', () => {
    const offenders: string[] = []
    let bare = 0

    for (const [path, text] of Object.entries(files)) {
      if (path.startsWith('../')) {
        continue
      }
      for (const named of specifiers(text)) {
        if (!isBare(named)) {
          continue
        }
        bare += 1
        if (!mayImport(path, named)) {
          offenders.push(`${path} → ${named}`)
        }
      }
    }

    expect(offenders).toEqual([])
    // Not vacuous: `vue` alone is named in dozens of files.
    expect(bare).toBeGreaterThan(100)
  })

  it('reaches nothing outside the package by a relative path, kelir-frontend/src included', () => {
    const offenders: string[] = []

    for (const [path, text] of Object.entries(files)) {
      for (const named of specifiers(text)) {
        const specifier = named.replace(/^!/, '')

        if (!specifier.startsWith('.') && !specifier.startsWith('/')) {
          continue
        }

        // `packages/builders/src/<path>`, resolved, must stay under `packages/builders/`.
        const resolved = specifier.startsWith('/')
          ? specifier
          : posix.join('packages/builders/src', posix.dirname(path), specifier)

        if (!resolved.startsWith('packages/builders/')) {
          offenders.push(`${path} → ${named}`)
        }
      }

      if (/kelir-frontend\/src|['"]\/src\//.test(text)) {
        offenders.push(`${path} names the application's source`)
      }
    }

    expect(offenders).toEqual([])
  })
})
