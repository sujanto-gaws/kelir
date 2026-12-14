//! Queries for `workflow_definitions` (§7.1).
//!
//! **Every statement is tenant-scoped and soft-delete aware.** Not as a style
//! rule: a read that forgets `tenant_id` returns another tenant's approval
//! chain, and one that forgets `deleted_at IS NULL` binds a retired revision to
//! a document type.

use serde_json::Value;
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use crate::utils::search::like_contains;

use crate::modules::audit::canonical_json;
use crate::modules::workflow::domain::{
    DefinitionNamingRole, WorkflowDefinition, WorkflowDefinitionStatus, WorkflowDefinitionSummary,
};

/// The columns a create writes.
///
/// `status` is absent: a new revision is always `DRAFT`, which is the column
/// default, and a create that could choose `ACTIVE` would be a way past the
/// permission publishing needs.
pub struct NewDefinition<'a> {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workflow_key: &'a str,
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub version: i32,
    pub jwss_version: &'a str,
    pub definition_json: &'a Value,
    pub initial_state: &'a str,
    pub created_by: Option<Uuid>,
}

/// What an update may change. `None` leaves the column alone.
pub struct DefinitionFields<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub definition_json: Option<&'a Value>,
    pub initial_state: Option<&'a str>,
    pub jwss_version: Option<&'a str>,
}

/// The definition list's filters: a search term already trimmed (blank is `None`) and a
/// status already reduced to its column value (#525).
///
/// **The count and the page take the same one**: a `meta.total` counted over a
/// different population than the rows is not a smaller version of the same
/// answer.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefinitionFilter<'a> {
    pub search: Option<&'a str>,
    pub status: Option<&'a str>,
}

/// How many definition revisions the list's filters match.
pub async fn count_definitions(
    pool: &PgPool,
    tenant_id: Uuid,
    filter: DefinitionFilter<'_>,
) -> Result<i64, sqlx::Error> {
    let search = filter.search.map(like_contains);

    sqlx::query_scalar!(
        r#"
        SELECT count(*)
        FROM workflow_definitions
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND ($2::text IS NULL OR workflow_key ILIKE $2 OR name ILIKE $2)
          AND ($3::text IS NULL OR status = $3)
        "#,
        tenant_id,
        search,
        filter.status,
    )
    .fetch_one(pool)
    .await
    .map(|count| count.unwrap_or(0))
}

/// One page of definition revisions, by key and then newest first.
pub async fn list_definitions(
    pool: &PgPool,
    tenant_id: Uuid,
    filter: DefinitionFilter<'_>,
    limit: i64,
    offset: i64,
) -> Result<Vec<WorkflowDefinitionSummary>, sqlx::Error> {
    let search = filter.search.map(like_contains);

    let rows = sqlx::query!(
        r#"
        SELECT id, workflow_key, name, version, jwss_version, status, initial_state,
               created_at, updated_at
        FROM workflow_definitions
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND ($2::text IS NULL OR workflow_key ILIKE $2 OR name ILIKE $2)
          AND ($3::text IS NULL OR status = $3)
        ORDER BY workflow_key, version DESC
        LIMIT $4 OFFSET $5
        "#,
        tenant_id,
        search,
        filter.status,
        limit,
        offset
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| WorkflowDefinitionSummary {
            id: row.id,
            workflow_key: row.workflow_key,
            name: row.name,
            version: row.version,
            jwss_version: row.jwss_version,
            status: WorkflowDefinitionStatus::from_db(&row.status),
            initial_state: row.initial_state,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect())
}

pub async fn find_definition<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<WorkflowDefinition>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT id, workflow_key, name, description, version, jwss_version, status,
               initial_state, definition_json, published_at, published_by,
               created_at, updated_at
        FROM workflow_definitions
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id
    )
    .fetch_optional(executor)
    .await?;

    Ok(row.map(|row| WorkflowDefinition {
        id: row.id,
        workflow_key: row.workflow_key,
        name: row.name,
        description: row.description,
        version: row.version,
        jwss_version: row.jwss_version,
        status: WorkflowDefinitionStatus::from_db(&row.status),
        initial_state: row.initial_state,
        definition: row.definition_json,
        published_at: row.published_at,
        published_by: row.published_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

/// The highest revision number under a key, **including soft-deleted ones**.
///
/// Including them is what stops the next revision colliding with a retired one:
/// the unique index is partial on `deleted_at`, so the number could be reused,
/// and reusing it would make "revision 3 of this workflow" ambiguous in an audit
/// trail that outlives both. `rad::repository::form` takes the same care for the
/// same reason.
pub async fn highest_version(
    pool: &PgPool,
    tenant_id: Uuid,
    workflow_key: &str,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT max(version) FROM workflow_definitions
        WHERE tenant_id = $1 AND workflow_key = $2
        "#,
        tenant_id,
        workflow_key
    )
    .fetch_one(pool)
    .await
}

pub async fn insert_definition<'e, E: PgExecutor<'e>>(
    executor: E,
    definition: &NewDefinition<'_>,
) -> Result<(), sqlx::Error> {
    // The definition goes in as `canonical_json`'s text, not as a `Value`, as
    // `audit::record`'s payloads do. `serde_json` renders a float with an
    // integral value as `200.0`, which `jsonb` stores and prints with that
    // scale, while `canonical_json` prints `200`; bound as a `Value`, the stored
    // text would not be the text `audit::document_digest` hashes, and the
    // digest in `Workflow.Updated` would not be the column's SHA-256 (#1060).
    // `definition_digest_numbers.rs` holds this to it.
    sqlx::query!(
        r#"
        INSERT INTO workflow_definitions
            (id, tenant_id, workflow_key, name, description, version, jwss_version,
             definition_json, initial_state, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8::text::jsonb, $9, $10)
        "#,
        definition.id,
        definition.tenant_id,
        definition.workflow_key,
        definition.name,
        definition.description,
        definition.version,
        definition.jwss_version,
        canonical_json(definition.definition_json),
        definition.initial_state,
        definition.created_by,
    )
    .execute(executor)
    .await?;

    Ok(())
}

/// Edits a draft revision, and **only** while it is one.
///
/// `AND status = 'DRAFT'` repeats a check the service has already made, which
/// makes it a second line of defence: it guards a publish landing between the
/// service's read and this write. `workflow_definitions.rs`'s
/// `a_publish_that_lands_first_makes_the_edit_apply_to_nothing` reaches it by
/// holding the row's lock in one transaction while this statement blocks on it,
/// which is the technique coding standard §2.5 names.
pub async fn update_draft<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
    fields: &DefinitionFields<'_>,
    actor: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    // Canonical text, as `insert_definition` binds it.
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_definitions SET
            name            = COALESCE($3, name),
            description     = COALESCE($4, description),
            definition_json = COALESCE($5::text::jsonb, definition_json),
            initial_state   = COALESCE($6, initial_state),
            jwss_version    = COALESCE($7, jwss_version),
            updated_by      = $8,
            updated_at      = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND status = 'DRAFT'
        "#,
        tenant_id,
        id,
        fields.name,
        fields.description,
        fields.definition_json.map(canonical_json),
        fields.initial_state,
        fields.jwss_version,
        actor,
    )
    .execute(executor)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Locks a live definition row `FOR UPDATE` for a publish, answering whether
/// there was one ([#572]).
///
/// The publish then reads, checks, projects and flips the row it holds, so an
/// edit ([`update_draft`]) or a second publish waits for it to commit. Taken
/// before the roles the definition names ([`lock_live_roles`]), which
/// `service::definition::publish_definition` says is the order.
///
/// **A deprecate and a delete take it too** ([#573], [#712]), first in their
/// transaction like the publish, and then take nothing but the row's own
/// write. A submit's [`lock_for_start`] waits for it, and it waits for one.
///
/// [#572]: https://github.com/sujanto-gaws/kelir/issues/572
/// [#573]: https://github.com/sujanto-gaws/kelir/issues/573
/// [#712]: https://github.com/sujanto-gaws/kelir/issues/712
pub async fn lock_for_publish(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar!(
        r#"
        SELECT 1 AS "found!" FROM workflow_definitions
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR UPDATE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(found.is_some())
}

/// Publishes a draft revision, conditionally on it still being one.
///
/// One statement, compare-and-swap: two callers who both read `DRAFT` produce
/// one update of one row and one update of none, and the second is told that
/// somebody else published it. Their name is on it, which is correct — the
/// second call published nothing. `publish_definition` also holds the row
/// ([`lock_for_publish`]), so its second caller is refused before it gets here.
pub async fn publish<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
    actor: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_definitions SET
            status       = 'ACTIVE',
            published_at = now(),
            published_by = $3,
            updated_by   = $3,
            updated_at   = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND status = 'DRAFT'
        "#,
        tenant_id,
        id,
        actor,
    )
    .execute(executor)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Deprecates a published revision, conditionally on it still being one
/// ([#573], **D-101** B).
///
/// `status` alone moves. `published_at` and `published_by` keep saying who
/// fixed the revision and when, the projections stay for the instances still
/// running it, and no instance or binding row is touched.
///
/// `service::definition::deprecate_definition` holds the row
/// ([`lock_for_publish`]) and has already read it `ACTIVE`, so `AND status =
/// 'ACTIVE'` is the second line, [`publish`]'s compare-and-swap reasoning: a
/// caller that reaches this without the lock changes nothing it did not read.
///
/// [#573]: https://github.com/sujanto-gaws/kelir/issues/573
pub async fn deprecate<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
    actor: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_definitions SET
            status     = 'DEPRECATED',
            updated_by = $3,
            updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND status = 'ACTIVE'
        "#,
        tenant_id,
        id,
        actor,
    )
    .execute(executor)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Holds a definition and reports whether it may be bound to a document type
/// ([#187](https://github.com/sujanto-gaws/kelir/issues/187) AC2).
///
/// `FOR SHARE` inside the caller's transaction, before the write it guards —
/// coding standard §2.5's rule, and `document_type::service::check_bindings`'
/// shape for the form binding beside it. A share lock blocks the retirement that
/// would invalidate the check and does not block a second type binding the same
/// workflow, which is the normal case rather than a rare one.
///
/// Returns the status rather than a boolean, because "no such definition" and
/// "that definition is a draft" are different refusals and the caller says so
/// differently.
pub async fn lock_bindable_definition(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT status FROM workflow_definitions
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR SHARE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await
}

/// Holds a live definition `FOR SHARE` for an instance about to start on it,
/// and reports its status; `None` when it is gone ([#712]).
///
/// `service::engine::start` takes it before the instance `INSERT`. A publish,
/// a deprecate and a delete hold the row `FOR UPDATE` ([`lock_for_publish`]),
/// which this waits for; once that commits, the row is read again, so a
/// revision deleted in the meantime no longer matches `deleted_at IS NULL`.
/// While a start holds it, their `FOR UPDATE` waits for the start to commit,
/// so the delete then sees the instance it started. Shares do not conflict
/// with one another, so concurrent submits of one revision do not wait on each
/// other. The status it reports is the one `engine::start` checks, so a
/// deprecate committed while the start waited is seen. The statement is
/// [`lock_bindable_definition`]'s.
///
/// [#712]: https://github.com/sujanto-gaws/kelir/issues/712
pub async fn lock_for_start(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT status FROM workflow_definitions
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR SHARE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await
}

pub async fn soft_delete<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
    actor: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_definitions
        SET deleted_at = now(), updated_by = $3, updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id,
        actor
    )
    .execute(executor)
    .await?
    .rows_affected();

    Ok(affected)
}

/// The published revisions that name `role_id` where the engine will resolve
/// it (**D-91** (3), [#510]), by key and revision.
///
/// **Which revisions.** `ACTIVE` ones, because every submission of a type
/// bound to one starts an instance on it. `DEPRECATED` ones **while an instance
/// is still running on them**: an instance pins its revision, `engine::start`
/// refuses a revision that is not `ACTIVE` but a decision does not, so a
/// running approval keeps raising that revision's tasks. A `DRAFT` is not
/// counted, because nothing runs it and its author can still change it.
///
/// **Where a revision names a role.** A state's `task.assignment`, read from
/// `definition_json`, since `workflow_states` does not project it; and a
/// transition's `allowedBy`, read from the `workflow_transitions` projection,
/// whose `allowed_by_json` is the **normalized** rule, so the `"ROLE:X"`
/// shorthand arrives as a `roleCode` too. Either with `assigneeType` `ROLE` or
/// `DEPARTMENT_ROLE`, matched by exact code, as `assignment::direct` resolves
/// it. A task's `escalation.assignment` is **not** counted: JWSS §3.1 says it
/// is stored and not executed, so nothing would be refused if its role were
/// gone. Whatever schedules escalations must add it here.
///
/// [#510]: https://github.com/sujanto-gaws/kelir/issues/510
pub async fn definitions_naming_role<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    role_id: Uuid,
) -> Result<Vec<DefinitionNamingRole>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT d.workflow_key, d.name, d.version, d.status
        FROM workflow_definitions d
        JOIN roles r ON r.id = $2 AND r.tenant_id = $1
        WHERE d.tenant_id = $1 AND d.deleted_at IS NULL
          AND (d.status = 'ACTIVE'
               OR (d.status = 'DEPRECATED'
                   AND EXISTS (SELECT 1 FROM workflow_instances i
                               WHERE i.tenant_id = d.tenant_id
                                 AND i.workflow_definition_id = d.id
                                 AND i.deleted_at IS NULL
                                 AND i.status IN ('STARTED', 'RUNNING', 'SUSPENDED'))))
          AND (jsonb_path_exists(
                   d.definition_json,
                   '$.states[*].task.assignment ? ((@.assigneeType == "ROLE"
                        || @.assigneeType == "DEPARTMENT_ROLE") && @.roleCode == $code)',
                   jsonb_build_object('code', r.role_code))
               OR EXISTS (SELECT 1 FROM workflow_transitions tr
                          WHERE tr.workflow_definition_id = d.id
                            AND tr.allowed_by_json->>'assigneeType' IN ('ROLE', 'DEPARTMENT_ROLE')
                            AND tr.allowed_by_json->>'roleCode' = r.role_code))
        ORDER BY d.workflow_key, d.version
        "#,
        tenant_id,
        role_id
    )
    .fetch_all(executor)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| DefinitionNamingRole {
            workflow_key: row.workflow_key,
            name: row.name,
            version: row.version,
            status: WorkflowDefinitionStatus::from_db(&row.status),
        })
        .collect())
}

/// The codes among `role_codes` that are live roles in the tenant, each row
/// held `FOR KEY SHARE` until the caller's transaction ends (**D-111**, [#572]).
///
/// Publish's one role read. `identity::service::delete_role` locks the role
/// row `FOR UPDATE`, which conflicts with this lock, before it asks
/// [`definitions_naming_role`]. So a delete that locked first makes this wait,
/// and its row no longer matches `deleted_at IS NULL` when the wait ends: the
/// code is missing from the answer and the publish is refused. A delete that
/// arrives second waits for the publish to commit, then finds the revision
/// `ACTIVE` and is refused. Key-share locks do not conflict with one another, so
/// two publishes naming one role do not wait on each other. A code with no live
/// row has nothing to lock and is simply absent.
///
/// [#572]: https://github.com/sujanto-gaws/kelir/issues/572
pub async fn lock_live_roles(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    role_codes: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT role_code FROM roles
        WHERE tenant_id = $1 AND role_code = ANY($2) AND deleted_at IS NULL
        ORDER BY id
        FOR KEY SHARE
        "#,
        tenant_id,
        role_codes
    )
    .fetch_all(&mut **transaction)
    .await
}

/// The codes among `department_codes` that are live departments in the
/// tenant, each row held `FOR KEY SHARE` until the caller's transaction ends
/// (**D-142**, [#764]).
///
/// Publish's one department read, and [`lock_live_roles`] for departments.
/// `organization::department_service::delete_department` locks the department
/// row `FOR UPDATE` before it counts dependents and soft-deletes it, which
/// conflicts with this lock. So a delete that locked first makes this wait, and
/// its row no longer matches `deleted_at IS NULL` when the wait ends: the code
/// is missing from the answer and the publish is refused. A delete that arrives
/// second waits for the publish to commit and then goes on: no delete is
/// refused over a revision naming the department, which is #902's. `status` is
/// not read: an `INACTIVE` department is live. Key-share locks do not conflict
/// with one another, nor with the key-share a foreign key takes, so two
/// publishes naming one department, or a record pointing at it, do not wait on
/// this.
///
/// **Taken after the roles**, so the order is the definition row, then its
/// roles, then its departments. The one lock on a department that conflicts
/// with this is the delete's `FOR UPDATE`, and the delete waits on no other
/// row once it holds it, so the order closes no cycle.
///
/// [#764]: https://github.com/sujanto-gaws/kelir/issues/764
pub async fn lock_live_departments(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    department_codes: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT department_code FROM departments
        WHERE tenant_id = $1 AND department_code = ANY($2) AND deleted_at IS NULL
        ORDER BY id
        FOR KEY SHARE
        "#,
        tenant_id,
        department_codes
    )
    .fetch_all(&mut **transaction)
    .await
}

/// Whether any instance is still running against this revision.
///
/// A retirement is refused over it, for `delete_type`'s reason one module over:
/// an instance *is* its definition — the definition says which transitions
/// exist and who may fire them — so retiring one under a running approval leaves
/// that approval unable to move. Deprecating the definition is how new documents
/// stop routing to it, and that is an update.
pub async fn has_live_instances<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar!(
        r#"
        SELECT 1 AS "found!"
        FROM workflow_instances
        WHERE tenant_id = $1 AND workflow_definition_id = $2 AND deleted_at IS NULL
          AND status IN ('STARTED', 'RUNNING', 'SUSPENDED')
        LIMIT 1
        "#,
        tenant_id,
        id
    )
    .fetch_optional(executor)
    .await?;

    Ok(found.is_some())
}

/// Loads a definition to execute or to name, checked against the tenant that
/// pointed at it ([#260]).
///
/// # The invariant, which is not a call-site count
///
/// **Every caller passes an id it read from a row already scoped to that
/// tenant** — an instance row, or the document type's workflow binding. There
/// were five when the comment here said there was one, and there are six:
/// [`super::super::service::engine`], [`super::super::service::task`],
/// [`super::super::service::inbox`], [`super::super::service::instance`],
/// [`super::super::service::after_hooks`] and `document::service::submit`. A
/// count is the wrong thing to write down, because it goes stale the first
/// time somebody adds a caller and reads no further than the signature — which
/// is exactly what happened, twice.
///
/// So the property is checked here instead of promised here.
///
/// # Why the row is still fetched unscoped, and then compared
///
/// **`WHERE id = $1 AND tenant_id = $2` would be worse**, and the original
/// reasoning for the unscoped read is why: a definition linked from another
/// tenant's row is a broken link, and a scoped `WHERE` turns it into *no row* —
/// indistinguishable from a definition that was never there. The link is
/// fetched, the mismatch is named in the log with both ends, and the answer
/// says which of the three it found: [`DefinitionOfInstance::Loaded`],
/// [`DefinitionOfInstance::InAnotherTenant`] or [`DefinitionOfInstance::Absent`]
/// ([#774]). Nothing of another tenant's row leaves this function.
///
/// **What each caller does with the two misses is its own.** `engine::start`
/// refuses both as one 422, `WORKFLOW_NOT_FOUND`, because the id came from the
/// type's binding and the binding is what an administrator changes; the same
/// text for both, so the answer tells nobody what exists elsewhere. Every other
/// caller reads an instance's revision, takes
/// [`DefinitionOfInstance::into_loaded`], and treats either miss as it treated
/// `None` before: an internal error on a write path, a state shown by its code
/// on a read path.
///
/// **The two reads that join a definition to an instance withhold a foreign
/// pin before it reaches here** ([#918]): `instance::find_instance` and
/// `inbox::list_for_caller` compare the definition's tenant in the join, so
/// such an instance is no row there, answered 404, and this function's miss
/// is left to the callers that hold an instance id another way.
///
/// [#918]: https://github.com/sujanto-gaws/kelir/issues/918
///
/// No route writes such a link: a binding is checked in the caller's tenant
/// when it is written, and an instance pins the revision its start loaded.
/// Only a row written directly can, which is what makes this stay true rather
/// than remain true by nobody having broken it.
///
/// # What was considered and not done
///
/// **A newtype only a tenant-scoped read can produce** — [#260] AC2 raises it.
/// Its producers span two modules, `document_type::repository::workflow_binding`
/// and this one's instance reads, so its constructor would have to be visible to
/// both; what the compiler would then keep is *somebody wrote a conversion*,
/// not *the id came from a scoped read*. The comparison below keeps the property
/// itself, and fails loudly rather than only in the places a future author
/// remembered to route through the type.
///
/// # A correction the finding did not catch
///
/// The comment this replaces opened with *"the scope is the instance's"*. On the
/// submit path there **is** no instance yet — `engine::start` is what creates
/// one, and the id comes from `document_type_workflows`, read under the
/// tenant. The scope is the row that named the definition, whichever row that
/// is.
///
/// [#260]: https://github.com/sujanto-gaws/kelir/issues/260
/// [#774]: https://github.com/sujanto-gaws/kelir/issues/774
pub async fn definition_of_instance<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    workflow_definition_id: Uuid,
) -> Result<DefinitionOfInstance, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT definition_json, workflow_key, version, name, status,
               (tenant_id = $2) AS "in_tenant!"
        FROM workflow_definitions
        WHERE id = $1
        "#,
        workflow_definition_id,
        tenant_id
    )
    .fetch_optional(executor)
    .await?;

    let Some(row) = row else {
        return Ok(DefinitionOfInstance::Absent);
    };

    if !row.in_tenant {
        // Loud, and with both ends of the broken link: the caller is told only
        // that the definition is another tenant's, and none of the row.
        tracing::error!(
            workflow_definition_id = %workflow_definition_id,
            tenant_id = %tenant_id,
            "a row in this tenant points at a workflow definition in another; \
             the definition was not loaded"
        );

        return Ok(DefinitionOfInstance::InAnotherTenant);
    }

    Ok(DefinitionOfInstance::Loaded(ExecutableDefinition {
        definition_json: row.definition_json,
        workflow_key: row.workflow_key,
        version: row.version,
        name: row.name,
        status: row.status,
    }))
}

/// What [`definition_of_instance`] found for an id ([#774]).
///
/// [#774]: https://github.com/sujanto-gaws/kelir/issues/774
pub enum DefinitionOfInstance {
    /// The definition, filed under the caller's tenant. Deleted and deprecated
    /// revisions are loaded too: the read has no `deleted_at` or status filter.
    Loaded(ExecutableDefinition),
    /// A definition with this id exists and is another tenant's. Nothing of it
    /// is carried.
    InAnotherTenant,
    /// No definition has this id.
    Absent,
}

impl DefinitionOfInstance {
    /// The definition if it was loaded, and `None` for either miss — what this
    /// function answered before it told them apart.
    pub fn into_loaded(self) -> Option<ExecutableDefinition> {
        match self {
            Self::Loaded(definition) => Some(definition),
            Self::InAnotherTenant | Self::Absent => None,
        }
    }
}

/// A definition as the engine executes it.
///
/// **It carries `status`**, which it did not until a re-read found
/// `engine::start`'s documentation claiming a check the code never made: #187
/// refuses a binding to anything but an `ACTIVE` definition, and a definition
/// can be deprecated *after* it is bound. Returning a tuple was what let the
/// field be forgotten — a fifth positional `String` beside three others is a
/// thing a reader skips.
pub struct ExecutableDefinition {
    pub definition_json: Value,
    pub workflow_key: String,
    pub version: i32,
    pub name: String,
    pub status: String,
}
