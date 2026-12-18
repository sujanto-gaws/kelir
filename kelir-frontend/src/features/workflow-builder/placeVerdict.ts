import { ApiError } from '@/api/error'
import type { JwssDefinition } from '@kelir/builders/types'
import { placeDetails } from '@kelir/builders/workflow-builder'

/**
 * A refusal with its details placed, for `useFormErrors().report`. Anything
 * that is not an `ApiError` with details passes through as it came.
 */
export function placeVerdict(error: unknown, definition: JwssDefinition): unknown {
  if (!(error instanceof ApiError) || error.details.length === 0) {
    return error
  }

  return new ApiError(
    error.code,
    error.message,
    error.status,
    placeDetails(error.details, definition),
    error.retryAfterSeconds,
  )
}
