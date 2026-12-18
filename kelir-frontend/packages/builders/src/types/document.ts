/**
 * Where a document is in its own life (`domain/status.rs`).
 *
 * **Not `recordStatus`.** That is the governance lifecycle of a *master-data
 * record* — a supplier is drafted, approved, suspended — and it is a property
 * of a thing that keeps existing. A document is an event: it happens once, ends,
 * and is then history. The two never appear on the same row.
 */
export type DocumentStatus =
  | 'DRAFT'
  | 'SUBMITTED'
  | 'IN_REVIEW'
  | 'PENDING_APPROVAL'
  | 'APPROVED'
  | 'REJECTED'
  | 'RETURNED'
  | 'COMPLETED'
  | 'ARCHIVED'
  | 'CANCELLED'
