//! Queries for `document_types` and its workflow bindings (§6.2, §6.4).
//!
//! Tenant-scoped and soft-delete aware throughout, for the reasons the RAD
//! repository states.

use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

use crate::utils::search::like_contains;
use crate::utils::text::non_blank;

use super::domain::{
    DocumentType, DocumentTypeStatus, DocumentTypeSummary, SecurityLevel, WorkflowBinding,
};

pub struct NewDocumentType<'a> {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub type_code: &'a str,
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub category: Option<&'a str>,
    pub form_id: Option<Uuid>,
    pub list_id: Option<Uuid>,
    pub default_security_level: &'a str,
    pub retention_policy_id: Option<Uuid>,
    pub target_entity_type: Option<&'a str>,
    pub status: &'a str,
    pub created_by: Option<Uuid>,
}

/// What an update may change. `None` leaves the column alone; the nested
/// `Option` on a nullable column distinguishes "leave it" from "clear it",
/// which `COALESCE` alone cannot express.
pub struct DocumentTypeFields<'a> {
    pub name: Option<&'a str>,
    pub description: Option<Option<&'a str>>,
    pub category: Option<Option<&'a str>>,
    pub form_id: Option<Option<Uuid>>,
    pub list_id: Option<Option<Uuid>>,
    pub default_security_level: Option<&'a str>,
    pub retention_policy_id: Option<Option<Uuid>>,
    pub target_entity_type: Option<Option<&'a str>>,
    pub status: Option<&'a str>,
}

/// What a form has to be for a document type to bind it.
///
/// Returned rather than a bare boolean so the service can say *why* a binding
/// was refused — "no such form" and "that form is a draft" are different
/// mistakes and a caller fixes them differently.
pub struct BindableForm {
    pub status: String,
}

/// A type's form and list bindings and its category as its row stores them,
/// read by [`lock_type_binding`] under the row's `FOR UPDATE` (#739, #1153).
pub struct HeldBindings {
    pub form_id: Option<Uuid>,
    pub list_id: Option<Uuid>,
    /// What an update's `category` is compared with, since only a changed one
    /// is held to the grammar (#1153).
    pub category: Option<String>,
}

/// The type list's filters: a search term already trimmed (blank is `None`), a
/// status already reduced to its column value (#525), and a workflow revision
/// the type must be bound to (#713).
///
/// **A binding counts when it is live**: filed under the caller's tenant, not
/// soft-deleted and `ACTIVE` — the conditions [`workflow_binding`] puts on the
/// row itself. Its validity window is not one of them, because the filter
/// answers "what still names this revision", which a binding whose window has
/// not opened yet does; `workflow_binding` answers "what routes today". The
/// binding's `tenant_id` is matched as well as the type's, because neither of
/// the row's foreign keys is composite and a row filed under another tenant can
/// name this tenant's type.
///
/// **The count and the page take the same one**: a `meta.total` counted over a
/// different population than the rows is not a smaller version of the same
/// answer.
#[derive(Debug, Clone, Copy, Default)]
pub struct DocumentTypeFilter<'a> {
    pub search: Option<&'a str>,
    pub status: Option<&'a str>,
    pub workflow_definition_id: Option<Uuid>,
}

/// How many types the list's filters match.
pub async fn count_types(
    pool: &PgPool,
    tenant_id: Uuid,
    filter: DocumentTypeFilter<'_>,
) -> Result<i64, sqlx::Error> {
    let search = filter.search.map(like_contains);

    sqlx::query_scalar!(
        r#"
        SELECT count(*)
        FROM document_types
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND ($2::text IS NULL OR type_code ILIKE $2 OR name ILIKE $2)
          AND ($3::text IS NULL OR status = $3)
          AND ($4::uuid IS NULL OR EXISTS (
                SELECT 1
                FROM document_type_workflows w
                WHERE w.tenant_id = $1
                  AND w.document_type_id = document_types.id
                  AND w.workflow_definition_id = $4
                  AND w.deleted_at IS NULL
                  AND w.status = 'ACTIVE'
              ))
        "#,
        tenant_id,
        search,
        filter.status,
        filter.workflow_definition_id,
    )
    .fetch_one(pool)
    .await
    .map(|count| count.unwrap_or(0))
}

/// One page of types, ordered by code.
pub async fn list_types(
    pool: &PgPool,
    tenant_id: Uuid,
    filter: DocumentTypeFilter<'_>,
    limit: i64,
    offset: i64,
) -> Result<Vec<DocumentTypeSummary>, sqlx::Error> {
    let search = filter.search.map(like_contains);

    let rows = sqlx::query!(
        r#"
        SELECT id, type_code, name, category, form_id, status, created_at, updated_at
        FROM document_types
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND ($2::text IS NULL OR type_code ILIKE $2 OR name ILIKE $2)
          AND ($3::text IS NULL OR status = $3)
          AND ($4::uuid IS NULL OR EXISTS (
                SELECT 1
                FROM document_type_workflows w
                WHERE w.tenant_id = $1
                  AND w.document_type_id = document_types.id
                  AND w.workflow_definition_id = $4
                  AND w.deleted_at IS NULL
                  AND w.status = 'ACTIVE'
              ))
        ORDER BY type_code
        LIMIT $5 OFFSET $6
        "#,
        tenant_id,
        search,
        filter.status,
        filter.workflow_definition_id,
        limit,
        offset
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| DocumentTypeSummary {
            id: row.id,
            type_code: row.type_code,
            name: row.name,
            category: row.category,
            form_id: row.form_id,
            status: DocumentTypeStatus::from_db(&row.status),
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect())
}

/// A type with its workflow bindings.
pub async fn find_type(
    pool: &PgPool,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<DocumentType>, sqlx::Error> {
    find_type_in(&mut *pool.acquire().await?, tenant_id, id).await
}

/// [`find_type`] on the caller's connection, such as its transaction ([#787]): a
/// write reads back the row it answers with before it commits, so a delete
/// waiting on its lock cannot leave that read with nothing.
///
/// [#787]: https://github.com/sujanto-gaws/kelir/issues/787
pub async fn find_type_in(
    connection: &mut PgConnection,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<DocumentType>, sqlx::Error> {
    let Some(row) = sqlx::query!(
        r#"
        SELECT id, type_code, name, description, category, form_id, list_id,
               default_security_level, retention_policy_id, target_entity_type,
               status, created_at, updated_at
        FROM document_types
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut *connection)
    .await?
    else {
        return Ok(None);
    };

    Ok(Some(DocumentType {
        id: row.id,
        type_code: row.type_code,
        name: row.name,
        description: row.description,
        category: row.category,
        form_id: row.form_id,
        list_id: row.list_id,
        default_security_level: SecurityLevel::from_db(&row.default_security_level),
        retention_policy_id: row.retention_policy_id,
        target_entity_type: row.target_entity_type,
        status: DocumentTypeStatus::from_db(&row.status),
        workflows: workflows_of(&mut *connection, tenant_id, id).await?,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

async fn workflows_of<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<Vec<WorkflowBinding>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT workflow_definition_id, condition_expression, priority, valid_from, valid_to
        FROM document_type_workflows
        WHERE tenant_id = $1 AND document_type_id = $2 AND deleted_at IS NULL
        ORDER BY priority, workflow_definition_id
        "#,
        tenant_id,
        document_type_id
    )
    .fetch_all(executor)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| WorkflowBinding {
            workflow_definition_id: row.workflow_definition_id,
            condition_expression: row.condition_expression,
            priority: row.priority,
            valid_from: row.valid_from,
            valid_to: row.valid_to,
        })
        .collect())
}

/// A type's stored workflow bindings, read in the write's transaction (#716).
///
/// Called by `update_type` after [`lock_type_binding`], and that order is what
/// makes the read safe to decide on without a lock of its own: the only writer
/// of these rows is [`replace_workflows`], and an update reaches it only through
/// the same `FOR UPDATE` on the type row. The same statement as the read that
/// returns a type's bindings, so it shares that query's offline entry.
pub async fn bound_workflows(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<Vec<WorkflowBinding>, sqlx::Error> {
    workflows_of(&mut **transaction, tenant_id, document_type_id).await
}

/// Reads a type's current form and list bindings **and holds the type row** for
/// the rest of the transaction.
///
/// `FOR UPDATE` rather than `FOR SHARE`, and the strength is load-bearing.
/// [`count_documents_without_a_pinned_form`] counts rows a concurrent document
/// creation adds to, and coding standard §2.5 puts the lock on what the *check*
/// read — so the question is what both sides of that race go through.
///
/// **The answer is the foreign key, not a convention.** Inserting a row into
/// `documents` takes a `FOR KEY SHARE` on the `document_types` row its
/// `document_type_id` names, and PostgreSQL's lock matrix makes `FOR UPDATE`
/// conflict with `FOR KEY SHARE` while `FOR NO KEY UPDATE` does not. A rebinding
/// therefore serializes against a document being created **whatever Sprint 9's
/// [#167] does** — which is the difference between a rule and a note left for
/// somebody to remember. `a_document_created_during_the_rebinding_is_not_missed`
/// holds it, and goes green the moment the lock is weakened by one step.
///
/// The bindings it returns are what a sent `formId` or `listId` is compared
/// with (#739): read here, under the lock, rather than before it, so a
/// rebinding committed ahead of this write is what "unchanged" means. `None` is
/// "no such type"; a binding of `None` is "bound to no form" or "to no list",
/// which is a real state — §6.2 makes both columns nullable.
///
/// [#167]: https://github.com/sujanto-gaws/kelir/issues/167
pub async fn lock_type_binding(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<HeldBindings>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT form_id, list_id, category FROM document_types
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR UPDATE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(row.map(|row| HeldBindings {
        form_id: row.form_id,
        list_id: row.list_id,
        category: row.category,
    }))
}

/// How many live documents of this type pinned **no** form revision.
///
/// These are the only documents a rebinding could damage. A document that
/// pinned one renders against that one forever, whatever the type is later
/// pointed at (§6.2's comment on `documents.form_id`, and the whole reason a
/// published revision is immutable); a document that pinned none has nothing to
/// render against but its type's *current* binding, so moving that binding
/// silently re-renders it against a definition nobody filled in.
///
/// Counted rather than tested for existence, because the refusal says how many
/// — an administrator who is told "some documents" cannot tell a stray test row
/// from a year of production.
pub async fn count_documents_without_a_pinned_form<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "count!" FROM documents
        WHERE tenant_id = $1
          AND document_type_id = $2
          AND form_id IS NULL
          AND deleted_at IS NULL
        "#,
        tenant_id,
        document_type_id
    )
    .fetch_one(executor)
    .await
}

/// Reads a form **and holds it** for the rest of the transaction.
///
/// `FOR SHARE` rather than a plain read, and that is the whole point of this
/// function. Checking that a form exists on the pool and then writing the
/// binding is check-then-act: a soft delete landing in between leaves a
/// document type pointing at a retired definition, which is the shape #133 and
/// #137 fixed on facilities. A share lock blocks the `UPDATE` a soft delete
/// performs until this transaction commits, and blocks nothing else — two types
/// binding the same form do not contend.
pub async fn lock_bindable_form(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    form_id: Uuid,
) -> Result<Option<BindableForm>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT status FROM rad_forms
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR SHARE
        "#,
        tenant_id,
        form_id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(row.map(|row| BindableForm { status: row.status }))
}

/// The same for a list definition, which has no published state to check.
pub async fn lock_bindable_list(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    list_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let row = sqlx::query_scalar!(
        r#"
        SELECT id FROM rad_lists
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR SHARE
        "#,
        tenant_id,
        list_id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(row.is_some())
}

/// Serialises the creation of one `type_code` within a tenant, whatever its
/// case, for the rest of the transaction ([#873]).
///
/// **Why a lock and not the index.** `uq_document_types_tenant_id_type_code`
/// compares codes as stored, so `PO` and `po` are two codes to it, and the
/// ruling of 2026-12-10 forbids two live types differing only in case with no
/// migration and no index change. [`live_type_code_twin`] reads the case twin;
/// two creates of `po` and `PO` that each read before either inserted would
/// both find none. This transaction-scoped advisory lock, keyed on the tenant
/// and the code as it will be stored (upper-cased), makes the second wait until
/// the first commits or rolls back, and its read then sees the first's row and
/// answers the 409. Two creates through this code both store the upper-cased
/// form, so the index would also refuse the second; the lock is what makes the
/// case-insensitive check itself sound rather than leaning on that, and the
/// index stays the backstop.
/// Creates of different codes, and of one code in different tenants, hash to
/// different keys and do not wait on each other; a hash collision costs a
/// little waiting and no correctness.
///
/// Two-argument form under its own class, as `lock_department_hierarchy`
/// explains, so it cannot meet the bootstrap's single-argument lock or another
/// class. It is taken before any row lock the create takes, and nothing else
/// takes it, so it closes no cycle.
///
/// [#873]: https://github.com/sujanto-gaws/kelir/issues/873
pub async fn lock_type_code(
    connection: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    stored_code: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock($1, hashtext($2::text))",
        TYPE_CODE_LOCK_CLASS,
        format!("{tenant_id}:{stored_code}")
    )
    .execute(connection)
    .await
    .map(|_| ())
}

/// Lock class for [`lock_type_code`]. The ASCII of `DTYP`, carrying no meaning
/// beyond being unlikely to collide with another class.
const TYPE_CODE_LOCK_CLASS: i32 = 0x4454_5950;

/// Whether a live type of the tenant has `stored_code` once its own code is
/// upper-cased in ASCII: the same code, or a case twin of it ([#873]).
///
/// `translate` rather than `upper()`, because [`super::domain::normalized_type_code`]
/// upper-cases ASCII only and `upper()` follows the database's collation. A
/// lower-case row stored before the fix is found by its upper-cased form, and
/// is not changed. Read under [`lock_type_code`].
///
/// [#873]: https://github.com/sujanto-gaws/kelir/issues/873
pub async fn live_type_code_twin(
    connection: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    stored_code: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM document_types
            WHERE tenant_id = $1 AND deleted_at IS NULL
              AND translate(type_code, 'abcdefghijklmnopqrstuvwxyz',
                                       'ABCDEFGHIJKLMNOPQRSTUVWXYZ') = $2
        ) AS "taken!"
        "#,
        tenant_id,
        stored_code
    )
    .fetch_one(connection)
    .await
}

pub async fn insert_type<'e, E: PgExecutor<'e>>(
    executor: E,
    document_type: &NewDocumentType<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO document_types
            (id, tenant_id, type_code, name, description, category, form_id, list_id,
             default_security_level, retention_policy_id, target_entity_type, status, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
        "#,
        document_type.id,
        document_type.tenant_id,
        document_type.type_code,
        document_type.name,
        document_type.description,
        document_type.category,
        document_type.form_id,
        document_type.list_id,
        document_type.default_security_level,
        document_type.retention_policy_id,
        document_type.target_entity_type,
        document_type.status,
        document_type.created_by,
    )
    .execute(executor)
    .await
    .map(|_| ())
}

pub async fn update_type<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
    fields: &DocumentTypeFields<'_>,
    updated_by: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let (description_set, description) = split(fields.description);
    let (category_set, category) = split(fields.category);
    let (form_set, form_id) = split(fields.form_id);
    let (list_set, list_id) = split(fields.list_id);
    let (retention_set, retention_policy_id) = split(fields.retention_policy_id);
    let (entity_set, target_entity_type) = split(fields.target_entity_type);

    sqlx::query!(
        r#"
        UPDATE document_types
        SET name = COALESCE($3, name),
            description = CASE WHEN $4 THEN $5 ELSE description END,
            category = CASE WHEN $6 THEN $7 ELSE category END,
            form_id = CASE WHEN $8 THEN $9 ELSE form_id END,
            list_id = CASE WHEN $10 THEN $11 ELSE list_id END,
            default_security_level = COALESCE($12, default_security_level),
            retention_policy_id = CASE WHEN $13 THEN $14 ELSE retention_policy_id END,
            target_entity_type = CASE WHEN $15 THEN $16 ELSE target_entity_type END,
            status = COALESCE($17, status),
            updated_by = $18,
            updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id,
        fields.name,
        description_set,
        description,
        category_set,
        category,
        form_set,
        form_id,
        list_set,
        list_id,
        fields.default_security_level,
        retention_set,
        retention_policy_id,
        entity_set,
        target_entity_type,
        fields.status,
        updated_by,
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

/// `Option<Option<T>>` as the two values a `CASE WHEN` needs.
fn split<T>(field: Option<Option<T>>) -> (bool, Option<T>) {
    match field {
        None => (false, None),
        Some(value) => (true, value),
    }
}

/// Replaces a type's workflow bindings wholesale.
///
/// A hard delete, and the exception coding standard §4 allows rather than the
/// practice it forbids — the same reasoning as the list's columns: these rows
/// are the stored form of an array the caller just sent, and soft-deleting them
/// would leave a dead row per binding per edit that every read has to filter
/// around.
pub async fn replace_workflows(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    document_type_id: Uuid,
    workflows: &[WorkflowBinding],
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM document_type_workflows WHERE tenant_id = $1 AND document_type_id = $2",
        tenant_id,
        document_type_id
    )
    .execute(&mut **transaction)
    .await?;

    for binding in workflows {
        sqlx::query!(
            r#"
            INSERT INTO document_type_workflows
                (id, tenant_id, document_type_id, workflow_definition_id,
                 condition_expression, priority, valid_from, valid_to, created_by)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            "#,
            Uuid::now_v7(),
            tenant_id,
            document_type_id,
            binding.workflow_definition_id,
            // A blank condition is no condition (#970): stored null, it is
            // the default binding, and a submission starts its approval.
            binding.condition_expression.as_deref().and_then(non_blank),
            binding.priority,
            binding.valid_from,
            binding.valid_to,
            actor,
        )
        .execute(&mut **transaction)
        .await?;
    }

    Ok(())
}

/// What a delete reads of the type it retires, under the row's `FOR UPDATE`
/// (#769): the refusal names the code, and the audit entry records all three.
pub struct RetiringType {
    pub type_code: String,
    pub name: String,
    pub status: DocumentTypeStatus,
}

/// Reads the type a delete retires **and holds its row** for the rest of the
/// transaction, so [`has_documents`] is asked after every creation of the type
/// has committed or rolled back ([#769]).
///
/// `FOR UPDATE` for the reason [`lock_type_binding`] gives: a document creation
/// takes the same lock (`lock_pinned_form`), and its insert's foreign key takes
/// `FOR KEY SHARE` on this row, which `FOR UPDATE` conflicts with and `FOR NO
/// KEY UPDATE` does not. `None` is "no such type", or one a delete ahead of
/// this one retired while it waited.
///
/// [#769]: https://github.com/sujanto-gaws/kelir/issues/769
pub async fn lock_retiring_type(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<RetiringType>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT type_code, name, status FROM document_types
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR UPDATE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(row.map(|row| RetiringType {
        type_code: row.type_code,
        name: row.name,
        status: DocumentTypeStatus::from_db(&row.status),
    }))
}

/// Retires a document type by soft delete.
pub async fn soft_delete<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
    deleted_by: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE document_types
        SET deleted_at = now(), updated_by = $3, updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id,
        deleted_by,
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

/// Whether any document was created from this type.
///
/// Read before a delete: retiring a type that documents were created from would
/// leave those documents pointing at something no read returns. A plain read,
/// and safe to decide on only after [`lock_retiring_type`] (#769): a creation
/// holds the type row until its document commits, so a delete that asked first
/// would answer `false` for a document about to exist. An `EXISTS` takes no row
/// lock, so the delete still locks no document.
pub async fn has_documents<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM documents
            WHERE tenant_id = $1 AND document_type_id = $2 AND deleted_at IS NULL
        ) AS "exists!"
        "#,
        tenant_id,
        document_type_id
    )
    .fetch_one(executor)
    .await
}

/// The workflow a submitted document of this type routes to, or `None`
/// ([#187](https://github.com/sujanto-gaws/kelir/issues/187) AC4).
///
/// `document_type_workflows` in `priority` order, **first match wins** — the
/// ordering §6.4 documents and `check_workflows` refuses duplicates at, so the
/// order is a decision an administrator made rather than a row order.
///
/// Three conditions narrow it and each is the column's own:
///
/// * `status = 'ACTIVE'`, so a binding can be turned off without deleting it;
/// * the `valid_from` / `valid_to` window, evaluated against today;
/// * `condition_expression IS NULL`, or [blank](non_blank), which is the
///   same thing (#970).
///
/// **The third is the one worth arguing.** That column holds the *superseded*
/// string form of a condition (`'amount <= 10000000'`) — JWSS §1.1 replaces it
/// with JSON Logic — and evaluating a binding-selection condition is FR-WF-015's
/// territory ([#186](https://github.com/sujanto-gaws/kelir/issues/186), Sprint
/// 11). A binding carrying one is therefore **skipped rather than treated as
/// unconditional**, because treating it as unconditional would route a document
/// by a rule nobody wrote — and the skip is visible: `select_workflow` warns.
///
/// Read on the pool before the submit's transaction opens, which is coding
/// standard §2.5's "resolve what the request points at first": nothing about
/// this answer needs to be held, because a binding changed a microsecond later
/// is a binding that applies to the *next* document.
/// What entity a type governs, if any (FR-MDM-010, [#255] AC3).
///
/// **The configuration, read as one column.** `target_entity_type` has been on
/// `document_types` since `0015_document.sql` — *set for master-data change
/// document types*, in its own comment — and was read by nothing until #255.
/// Whether the value means anything is
/// `master_data::service::governance::governed_entity`'s question, not this
/// one's: a repository returns what is stored.
///
/// [#255]: https://github.com/sujanto-gaws/kelir/issues/255
pub async fn target_entity_type<'e, E: sqlx::PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query_scalar!(
        r#"
        SELECT target_entity_type
        FROM document_types
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        document_type_id
    )
    .fetch_optional(executor)
    .await?;

    Ok(row.flatten())
}

/// A type's `type_code`, exactly as stored: the `document.documentTypeKey` a
/// workflow condition reads and the `documentTypeKey` a guard is given
/// ([#706](https://github.com/sujanto-gaws/kelir/issues/706),
/// [#755](https://github.com/sujanto-gaws/kelir/issues/755)).
///
/// **Not filtered on `deleted_at`**, as `hook::repository::hook_subject`'s
/// join is not: the code is a fact about a document of the type, and the
/// after-chain is given the same value. A plain read, which takes no lock.
pub async fn type_code_of<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT type_code
        FROM document_types
        WHERE tenant_id = $1 AND id = $2
        "#,
        tenant_id,
        document_type_id
    )
    .fetch_optional(executor)
    .await
}

pub async fn workflow_binding<'e, E: sqlx::PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<Option<(Uuid, bool)>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT workflow_definition_id, condition_expression
        FROM document_type_workflows
        WHERE tenant_id = $1 AND document_type_id = $2 AND deleted_at IS NULL
          AND status = 'ACTIVE'
          AND (valid_from IS NULL OR valid_from <= current_date)
          AND (valid_to   IS NULL OR valid_to   >= current_date)
        ORDER BY priority, created_at
        LIMIT 1
        "#,
        tenant_id,
        document_type_id
    )
    .fetch_optional(executor)
    .await?;

    Ok(row.map(|row| {
        (
            row.workflow_definition_id,
            // One stored blank before #970 is no condition either.
            row.condition_expression
                .as_deref()
                .and_then(non_blank)
                .is_some(),
        )
    }))
}
