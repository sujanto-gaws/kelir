/**
 * The smoke consumer of `@kelir/builders` (ADR-0056 §2, §5; #1142 trace T 8).
 *
 * Packs the package with `npm pack`, as Kelir Studio does (its S-7), installs
 * the tarball into this folder's own `node_modules`, then type-checks and
 * builds a page that imports every public subpath **by package name**, with no
 * alias and no `paths`. The peers resolve from kelir-frontend's `node_modules`,
 * one level up, as they would from the studio's own.
 *
 *     cd kelir-frontend && npm run smoke:builders
 *
 * What it proves is what the workspace link cannot: the `exports` map and the
 * `files` list are enough on their own, outside Kelir's Vite config, its
 * tsconfig and its source tree. **It does not prove the declared peers are
 * enough** (#1198): kelir-frontend's `node_modules` holds every dependency of
 * the application, so an undeclared one would resolve too. That is
 * `packages/builders/src/boundary.spec.ts`'s check of the imports by name.
 */
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const frontend = join(here, '..', '..')
const modules = join(here, 'node_modules')
const installed = join(modules, '@kelir', 'builders')
const work = mkdtempSync(join(tmpdir(), 'kelir-builders-smoke-'))

function step(name) {
  console.log(`\n— ${name}`)
}

try {
  step('npm pack packages/builders')

  const [packed] = JSON.parse(
    execFileSync('npm', ['pack', '--json', '--pack-destination', work], {
      cwd: join(frontend, 'packages', 'builders'),
      encoding: 'utf8',
    }),
  )
  const shipped = packed.files.map((file) => file.path)
  const specs = shipped.filter((path) => path.endsWith('.spec.ts'))

  console.log(`${packed.filename}: ${shipped.length} files`)

  if (specs.length > 0 || !shipped.includes('src/index.ts')) {
    throw new Error(`the tarball ships specs or misses its source:\n  ${specs.join('\n  ')}`)
  }

  step('install the tarball, and nothing else')
  rmSync(modules, { recursive: true, force: true })
  mkdirSync(installed, { recursive: true })
  execFileSync('tar', [
    '-xzf',
    join(work, packed.filename),
    '-C',
    installed,
    '--strip-components=1',
  ])

  if (!existsSync(join(installed, 'package.json'))) {
    throw new Error('the tarball did not unpack into node_modules/@kelir/builders')
  }

  step('type-check, with no alias and no paths')
  execFileSync(join(frontend, 'node_modules', '.bin', 'vue-tsc'), ['--noEmit', '-p', here], {
    stdio: 'inherit',
  })

  step('build')

  const { build } = await import('vite')
  const { default: vue } = await import('@vitejs/plugin-vue')
  const { default: tailwindcss } = await import('@tailwindcss/vite')

  await build({
    root: here,
    configFile: false,
    logLevel: 'warn',
    plugins: [vue(), tailwindcss()],
    build: { outDir: join(work, 'dist'), emptyOutDir: true },
  })

  // `./testing` is for a consumer's specs, so it is loaded the way a spec
  // runner loads it, through Vite's SSR transform, **from a working directory
  // outside Kelir's checkout**: a helper that read `docs/schema/` on import
  // threw here before any test ran (#1142, test-engineer K4).
  step('load @kelir/builders/testing outside the checkout')

  const { createServer } = await import('vite')
  const server = await createServer({
    root: here,
    configFile: false,
    logLevel: 'warn',
    server: { middlewareMode: true, hmr: false },
    ssr: { noExternal: ['@kelir/builders'] },
    // No browser page is served, so nothing is scanned for pre-bundling.
    optimizeDeps: { noDiscovery: true, include: [] },
  })
  const cwd = process.cwd()

  try {
    process.chdir(work)

    const testing = await server.ssrLoadModule('/src/testing.ts')

    if (typeof testing.testing.press !== 'function') {
      throw new Error('@kelir/builders/testing loaded without `press`')
    }

    let refused = ''

    try {
      testing.testing.jfssViolations({})
    } catch (error) {
      refused = String(error)
    }

    if (!refused.includes(join(work, '..', 'docs', 'schema'))) {
      throw new Error(`jfssViolations did not name the schema path it tried: ${refused}`)
    }
  } finally {
    process.chdir(cwd)
    await server.close()
  }

  console.log('\n✓ @kelir/builders packs, installs, type-checks and builds by package name')
} finally {
  rmSync(work, { recursive: true, force: true })
  rmSync(modules, { recursive: true, force: true })
}
