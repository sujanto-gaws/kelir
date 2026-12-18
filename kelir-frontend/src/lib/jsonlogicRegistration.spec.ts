import { describe, expect, it } from 'vitest'

/**
 * Where the JSON Logic engine is told about an operator: in `@kelir/builders`'s
 * `engine/jsonlogic.ts` and nowhere else, across the application and the
 * package. The module's own behaviour is specified beside it.
 */

describe('sum comes from one place', () => {
  /**
   * Calculation Rule Registry §4.3 forbids reimplementing a standard operator,
   * and #163 AC2 requires the `sum` #154 registers rather than a local one.
   *
   * **The property is about the whole source tree and not about this module**,
   * so the test discovers its subjects rather than listing them — the [Sprint 6
   * retrospective](../../../projects/retrospectives/04.%20Sprint%206%20Retrospective.md)'s
   * eighth action. A field component added next sprint that quietly totals its
   * own rows fails here, which is the cost the construction plan §5.4 priced at
   * one grep.
   */
  // The tree is the application's and `@kelir/builders`'s together, so this
  // spec stays in the application while the module it is about moved into the
  // package (ADR-0056 §2), and the paths are the Vite root's.
  const EVALUATOR = '/packages/builders/src/engine/jsonlogic.ts'

  const sources = Object.entries(
    import.meta.glob<string>(['/src/**/*.{ts,vue}', '/packages/builders/src/**/*.{ts,vue}'], {
      query: '?raw',
      import: 'default',
      eager: true,
    }),
    // Specs are excluded, and this one is why: a test that names the thing it
    // forbids would otherwise be the first thing it caught.
  ).filter(([path]) => !path.endsWith('.spec.ts'))

  /** How the engine is told about an operator, in either of its two spellings. */
  const REGISTRATION = /customOperators|addOperator/

  it('found a source tree to look at', () => {
    // Without this, the assertion below passes over an empty set — a green test
    // proving that nothing was looked at.
    expect(sources.length).toBeGreaterThan(20)
  })

  it('registers an operator in this module and nowhere else', () => {
    const elsewhere = sources
      .filter(([path]) => path !== EVALUATOR)
      .filter(([, source]) => REGISTRATION.test(source))
      .map(([path]) => path)

    expect(
      elsewhere,
      `operator registration outside the engine's jsonlogic.ts: ${elsewhere.join(', ')}`,
    ).toEqual([])
  })

  it('is the module that registers one, so the assertion above is not vacuous', () => {
    const evaluator = sources.find(([path]) => path === EVALUATOR)

    expect(evaluator, 'the evaluator module was not in the glob').toBeDefined()
    expect(REGISTRATION.test(evaluator![1])).toBe(true)
  })
})
