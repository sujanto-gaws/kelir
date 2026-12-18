import { readdirSync, readFileSync } from 'node:fs'
import { join, posix, relative, resolve, sep } from 'node:path'

import { describe, expect, it } from 'vitest'

/**
 * `@kelir/builders` is a boundary (ADR-0056 §2, §5; #1142 trace T 2): nothing
 * in it imports the application by its `@/` alias or by a relative path out of
 * the package. A component that needs the application reads the host instead.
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
