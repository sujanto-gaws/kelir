import { describe, expect, it } from 'vitest'

import {
  detailPathToPointer,
  escapeToken,
  formatPointer,
  parentPointer,
  parsePointer,
  unescapeToken,
} from './pointer'

/**
 * RFC 6901 pointers and the dotted detail paths Kelir's API keeps (ADR-0056 §2).
 *
 * Seen red, 2026-12-18: unescaping `~0` before `~1` reddens *unescapes `~1`
 * before `~0`*; a prefix stripped without its dot reddens *refuses a path
 * outside the prefix*.
 */
describe('JSON Pointer tokens', () => {
  it('escapes `~` as `~0` and `/` as `~1`', () => {
    expect(escapeToken('a/b~c')).toBe('a~1b~0c')
  })

  it('unescapes `~1` before `~0`, so `~01` reads `~1`', () => {
    expect(unescapeToken('~01')).toBe('~1')
    expect(unescapeToken('a~1b~0c')).toBe('a/b~c')
  })

  it('formats and parses a pointer as each other’s inverse', () => {
    const tokens = ['line_items', '2', 'a/b', '~x', '']

    expect(formatPointer(tokens)).toBe('/line_items/2/a~1b/~0x/')
    expect(parsePointer(formatPointer(tokens))).toEqual(tokens)
    expect(formatPointer([])).toBe('')
    expect(parsePointer('')).toEqual([])
  })

  it('refuses a pointer that is neither empty nor starts with `/`', () => {
    expect(() => parsePointer('states/1')).toThrow(/Not a JSON Pointer/)
  })

  it('names the parent, and none above the whole document', () => {
    expect(parentPointer('/line_items/2/qty')).toBe('/line_items/2')
    expect(parentPointer('/amount')).toBe('')
    expect(parentPointer('')).toBeNull()
  })
})

describe('detailPathToPointer', () => {
  it('converts a JFSS §10.3 path, a datagrid row included', () => {
    expect(detailPathToPointer('line_items.2.product_sku')).toBe('/line_items/2/product_sku')
    expect(detailPathToPointer('amount')).toBe('/amount')
    expect(detailPathToPointer('')).toBe('')
  })

  it('strips the request-body prefix a host names', () => {
    expect(detailPathToPointer('definition.states.1.task.assignment.roleCode', 'definition')).toBe(
      '/states/1/task/assignment/roleCode',
    )
    expect(detailPathToPointer('definition', 'definition')).toBe('')
  })

  it('refuses a path outside the prefix, so it is listed as unplaced', () => {
    expect(detailPathToPointer('name', 'definition')).toBeNull()
    expect(detailPathToPointer('definitions.states', 'definition')).toBeNull()
  })

  it('escapes a segment holding `/` or `~`', () => {
    expect(detailPathToPointer('settings.a/b~c')).toBe('/settings/a~1b~0c')
  })
})
