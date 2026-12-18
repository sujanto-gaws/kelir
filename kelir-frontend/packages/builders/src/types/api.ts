/**
 * The envelope types the builders read (ADR-0056 §2).
 *
 * They mirror `kelir-backend/src/response.rs`, as the application's
 * `types/api.ts` does for the rest of the envelope, which imports these.
 */

/** A single field-level validation failure (JSON Form Schema S10.3). */
export interface ValidationDetail {
  path: string
  rule: string
  code: string
  message: string
}

/** Pagination metadata returned with every list response. */
export interface PageMeta {
  page: number
  pageSize: number
  total: number
}

/** A list result after unwrapping: rows plus their pagination metadata. */
export interface Page<T> {
  items: T[]
  meta: PageMeta
}
