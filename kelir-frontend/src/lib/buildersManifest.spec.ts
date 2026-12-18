import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

import { describe, expect, it } from 'vitest'

/**
 * `@kelir/builders`'s manifest against kelir-frontend's (ADR-0056 §2, §5).
 *
 * **The package carries Kelir's release version**, as `kelir-schema` does
 * (ADR-0053), and the release PR bumps the three together. **Each peer range is
 * the application's own**, so one copy of each library resolves and the
 * studio installs what Kelir runs.
 */

interface Manifest {
  version: string
  private?: boolean
  dependencies?: Record<string, string>
  devDependencies?: Record<string, string>
  peerDependencies?: Record<string, string>
  peerDependenciesMeta?: Record<string, { optional?: boolean }>
  workspaces?: string[]
}

const read = (path: string) =>
  JSON.parse(readFileSync(resolve(process.cwd(), path), 'utf8')) as Manifest

const application = read('package.json')
const builders = read('packages/builders/package.json')

describe('the builders package’s manifest', () => {
  it('is a workspace of kelir-frontend', () => {
    expect(application.workspaces).toEqual(['packages/builders'])
    expect(builders.private).toBe(true)
  })

  it('carries kelir-frontend’s version', () => {
    expect(builders.version).toBe(application.version)
  })

  it('declares each peer at exactly kelir-frontend’s range, and nothing else', () => {
    const peers = Object.entries(builders.peerDependencies ?? {})
    const optional = (name: string) => builders.peerDependenciesMeta?.[name]?.optional === true

    expect(peers.length).toBe(11)

    // A required peer is one the application ships; an optional one, `ajv`
    // for `./testing`'s meta-schema helpers, one it tests with.
    for (const [name, range] of peers) {
      const declared = optional(name)
        ? application.devDependencies?.[name]
        : application.dependencies?.[name]

      expect(declared, name).toBe(range)
    }

    expect(
      Object.keys(builders.peerDependenciesMeta ?? {}).every(
        (name) => name in (builders.peerDependencies ?? {}),
      ),
    ).toBe(true)

    expect(builders.dependencies).toBeUndefined()
    expect(builders.devDependencies).toBeUndefined()
  })
})
