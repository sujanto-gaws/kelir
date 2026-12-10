//! The write-time check behind a document's requested department and facility
//! ([#906], [#902]).
//!
//! `documents.requested_for_department_id` references `departments (id)` and
//! `requested_for_facility_id` references `mdm_facilities (id)`, and neither key
//! carries the tenant. The foreign key alone accepts another tenant's row, so
//! these reads, inside the writing transaction, are the tenant half of the
//! constraint. They read existence and nothing else, for the reason
//! [`super::link`] gives for reading another module's table.
//!
//! **`FOR KEY SHARE`**, the lock the foreign key check itself takes. It
//! conflicts with the `FOR UPDATE` `organization::department_repository::
//! lock_for_delete` takes before it counts, so a department delete and a draft
//! naming the department do not interleave: the delete waits for the draft to
//! commit, or the draft waits for the delete and then finds no live department.
//! It does not block another draft naming the same department.
//!
//! [#902]: https://github.com/sujanto-gaws/kelir/issues/902
//! [#906]: https://github.com/sujanto-gaws/kelir/issues/906

use uuid::Uuid;

/// Whether `id` is a live department of the tenant, holding it for the rest of
/// the transaction.
///
/// **A soft-deleted department is refused** (#902, the product owner's ruling
/// of 2026-12-09). An `INACTIVE` one is live and is accepted.
pub async fn lock_requested_department(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar!(
        r#"
        SELECT 1 AS "found!" FROM departments
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR KEY SHARE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(found.is_some())
}

/// Whether `id` is a facility of the tenant, holding it for the rest of the
/// transaction.
///
/// **The tenant only** (#906). Whether a soft-deleted facility of the caller's
/// own tenant is refused has not been ruled on, and a draft could name one
/// before this check, so it still can.
pub async fn lock_requested_facility(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar!(
        r#"
        SELECT 1 AS "found!" FROM mdm_facilities
        WHERE tenant_id = $1 AND id = $2
        FOR KEY SHARE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(found.is_some())
}
