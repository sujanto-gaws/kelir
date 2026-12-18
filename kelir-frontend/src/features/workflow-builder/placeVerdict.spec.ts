import { describe, expect, it } from 'vitest'

import { ApiError } from '@/api/error'
import type { JwssDefinition, ValidationDetail } from '@kelir/builders/types'

import { placeVerdict } from './placeVerdict'

/**
 * The refusal the editor reports, rebuilt with its details placed (#426 AC3).
 * `placeDetails`, which decides where each one goes, is specified beside it in
 * `@kelir/builders`'s `workflowVerdict.spec.ts`; this half stays with the page
 * because it rebuilds the application's `ApiError` (ADR-0056 §2).
 */

const DEFINITION = {
  workflowKey: 'w',
  version: '1.0.0',
  name: 'W',
  initialState: 'REVIEW',
  states: [
    { code: 'REVIEW', name: 'Review', mapsToDocumentStatus: 'PENDING_APPROVAL' },
    { code: 'ORPHAN', name: 'Orphan', mapsToDocumentStatus: 'IN_REVIEW' },
    { code: 'DONE', name: 'Done', mapsToDocumentStatus: 'COMPLETED', isFinal: true },
  ],
  transitions: [],
} as unknown as JwssDefinition

function detail(path: string, message: string, code = 'INVALID_DEFINITION'): ValidationDetail {
  return { path, rule: 'S6', code, message }
}

describe('placeVerdict', () => {
  it('rebuilds a refusal with its details placed, keeping its code, message and status', () => {
    const refused = new ApiError('VALIDATION_ERROR', 'Invalid', 422, [
      detail('definition.states', '`ORPHAN` cannot be reached'),
    ])

    const placed = placeVerdict(refused, DEFINITION) as ApiError

    expect(placed).toBeInstanceOf(ApiError)
    expect(placed.code).toBe('VALIDATION_ERROR')
    expect(placed.status).toBe(422)
    expect(placed.fieldErrors()).toEqual({ 'definition.states.1': '`ORPHAN` cannot be reached' })
  })

  it('passes through anything that is not a refusal with details', () => {
    const conflict = new ApiError('CONFLICT', 'Already exists', 409)
    const crash = new Error('boom')

    expect(placeVerdict(conflict, DEFINITION)).toBe(conflict)
    expect(placeVerdict(crash, DEFINITION)).toBe(crash)
  })
})
