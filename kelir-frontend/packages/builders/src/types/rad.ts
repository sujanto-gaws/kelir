/**
 * What a lookup field asks the host for and gets back (FR-RAD-007, **D-23**).
 *
 * The wire shape is the backend's `modules/rad/domain/lookup.rs`, serialized
 * `camelCase`. The application's `types/rad.ts` holds the rest of the RAD
 * surface.
 */

/**
 * The master-data sources a lookup field may name (FR-RAD-007, #161).
 *
 * The same four the backend's `LookupSource` allows. A definition naming
 * anything else is refused at save, so this is a convenience for callers rather
 * than a check the renderer performs.
 */
export type LookupSource = 'supplier' | 'customer' | 'employee' | 'facility'

/** One choice a lookup offers (`domain/lookup.rs`). */
export interface LookupOption {
  /** The record's id — what a document stores to reference it. */
  value: string
  /** What a person calls the record. */
  label: string
  /** The business identifier, where the record carries one. */
  description: string | null
}

/** What a lookup may be asked for: paging and a search, and nothing else. */
export interface LookupQuery {
  page?: number
  pageSize?: number
  search?: string
}
