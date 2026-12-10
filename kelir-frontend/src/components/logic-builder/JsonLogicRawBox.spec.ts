import { mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'

import JsonLogicRawBox from './JsonLogicRawBox.vue'

/**
 * The raw box's input path against #861's criteria, mounted alone so what it
 * emits is read directly (test-engineer campaign, B13, 2026-12-09).
 *
 * `JsonLogicBuilder.spec.ts` proves the three shapes through the builder. What
 * it did not reach, each seen red against the mutation beside it:
 *
 * | Mutation | Reddened |
 * |---|---|
 * | the walk recurses on the call stack | *reads a finite value nested 20,000 deep …* |
 * | the walk stops after 50 values | the same |
 * | the walk spreads an array into `push` | *reads a finite array 500,000 long …* |
 * | `-0` is refused as well | *emits a finite value as it parsed, -0 included* |
 * | the parsed value is emitted through a JSON round trip | the same, and *… nested 20,000 deep …* |
 */

let mounted: VueWrapper | undefined

afterEach(() => {
  mounted?.unmount()
  mounted = undefined
})

function mountBox(modelValue: unknown = { var: 'a' }) {
  mounted = mount(JsonLogicRawBox, { props: { modelValue, label: 'Raw' } })

  return mounted
}

function parsed(wrapper: VueWrapper): unknown[] {
  return (wrapper.emitted('parsed') ?? []).map(([value]) => value)
}

function unparsed(wrapper: VueWrapper): unknown[] {
  return (wrapper.emitted('unparsed') ?? []).map(([text]) => text)
}

describe('JsonLogicRawBox, a number JSON cannot hold (#861)', () => {
  it('emits a finite value as it parsed, -0 included (AC3)', async () => {
    const wrapper = mountBox()
    const box = wrapper.get('textarea')

    for (const text of ['-0', '{"*": [-0, 1e308]}', '0', '[-1e308, 5e-324]']) {
      await box.setValue(text)
    }

    const values = parsed(wrapper)

    expect(values).toHaveLength(4)
    expect(Object.is(values[0], -0)).toBe(true)
    expect(Object.is((values[1] as { '*': number[] })['*'][0], -0)).toBe(true)
    expect(values[1]).toEqual({ '*': [-0, 1e308] })
    expect(values[2]).toBe(0)
    expect(values[3]).toEqual([-1e308, 5e-324])
    expect(unparsed(wrapper)).toEqual([])
    expect(box.attributes('aria-invalid')).toBe('false')
  })

  it('clears the invalid state, and its hint, when the text next parses finite (AC4)', async () => {
    const wrapper = mountBox()
    const box = wrapper.get('textarea')
    const hint = () => wrapper.get(`#${box.attributes('aria-describedby')}`).text()

    await box.setValue('{"a": [1e400]}')

    expect(parsed(wrapper)).toEqual([])
    expect(unparsed(wrapper)).toEqual(['{"a": [1e400]}'])
    expect(box.attributes('aria-invalid')).toBe('true')
    expect(hint()).not.toContain('Not valid JSON yet.')
    expect(hint()).toContain('A number here is too large for JSON to hold')
    expect(hint()).toContain('saved as null')

    await box.setValue('{"a": [1e300]}')

    expect(parsed(wrapper)).toEqual([{ a: [1e300] }])
    expect(box.attributes('aria-invalid')).toBe('false')
    expect(hint()).toContain('Kept exactly as written.')
  })

  it('says a syntax error is not valid JSON yet, apart from a number out of range (AC4)', async () => {
    const wrapper = mountBox()
    const box = wrapper.get('textarea')
    const hint = () => wrapper.get(`#${box.attributes('aria-describedby')}`).text()

    await box.setValue('{"a": [1e400]}')

    const outOfRange = hint()

    await box.setValue('{"a": [1,')

    expect(unparsed(wrapper)).toEqual(['{"a": [1e400]}', '{"a": [1,'])
    expect(box.attributes('aria-invalid')).toBe('true')
    expect(hint()).toBe(
      'Not valid JSON yet. The expression keeps its last valid value until it is.',
    )
    expect(hint()).not.toBe(outOfRange)

    await box.setValue('-1e400')

    expect(hint()).toBe(outOfRange)
  })

  it('reads a finite value nested 20,000 deep, and refuses one with 1e400 at the bottom (AC2)', async () => {
    const depth = 20_000
    const wrapper = mountBox()
    const box = wrapper.get('textarea')
    const nested = (leaf: string) => `${'['.repeat(depth)}${leaf}${']'.repeat(depth)}`

    await box.setValue(nested('1e400'))

    expect(parsed(wrapper)).toEqual([])
    expect(unparsed(wrapper)).toHaveLength(1)

    await box.setValue(nested('1'))

    expect(parsed(wrapper)).toHaveLength(1)
    expect(box.attributes('aria-invalid')).toBe('false')
  })

  it('reads a finite array 500,000 long, and refuses one with -1e400 at its end (AC2)', async () => {
    const wrapper = mountBox()
    const box = wrapper.get('textarea')
    const long = new Array<string>(500_000).fill('1').join(',')

    await box.setValue(`{"max": [${long}, -1e400]}`)

    expect(parsed(wrapper)).toEqual([])
    expect(unparsed(wrapper)).toHaveLength(1)

    await box.setValue(`{"max": [${long}, 2]}`)

    expect(parsed(wrapper)).toHaveLength(1)
    expect((parsed(wrapper)[0] as { max: number[] }).max).toHaveLength(500_001)
    expect(box.attributes('aria-invalid')).toBe('false')
  })
})
