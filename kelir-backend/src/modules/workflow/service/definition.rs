//! Workflow definition use cases (FR-WF-001, 002, 003; [#174]).
//!
//! **Publishing is the shape worth reading first**, and it is
//! `rad::service::form`'s for the same reason: a published revision is what
//! running instances execute, so editing one would change the rules an approval
//! is being decided under, mid-approval, with nothing recording that it moved.
//! Editing an active definition therefore creates the *next* revision as a
//! draft, which is why [`create_revision`] exists beside [`update_definition`]
//! rather than inside it.
//!
//! # Validation runs at save and again at publish, and the second is not
//! decoration
//!
//! [#174] AC3 asks for a definition whose graph does not terminate to be
//! *"refused at save time rather than at run time"*, and JWSS §8 requires only
//! that such a definition never reach `ACTIVE`. Running at save satisfies both
//! and is stricter than either.
//!
//! The publish check is the **conformance** requirement (JWSS §1.3 clause 2) and
//! it is genuinely reachable: a row can arrive in `workflow_definitions` from a
//! migration, a restore, or a hand-written `INSERT`, and the publish is the last
//! gate before instances start running it. Coding standard §2.5 does not accept
//! a paragraph explaining why a second line exists in place of a test that
//! reaches it, so `tests/workflow_definitions.rs` writes an invalid definition
//! through the pool and publishes it through the API.
//!
//! # Publish asks one question save does not: are its roles live
//!
//! **D-111** ([#572]). Whether a role exists is a fact about the tenant, not
//! the document, so save does not ask it (ADR-0019 narrows a save by what the
//! document alone resolves), and an answer at save would be stale by the
//! publish. [`publish_definition`] reads every role the definition names, holds
//! them `FOR KEY SHARE` until it commits, and refuses one that is not live as
//! `ROLE_NOT_LIVE` at its path. Without it, the first submission routed to the
//! revision was refused as `ASSIGNMENT_UNRESOLVED`, in front of the submitter.
//!
//! **D-114** A ([#613]) narrows the publish once more, and asks no table: a
//! `departmentScope` on a `ROLE` rule is refused as `ROLE_TAKES_NO_SCOPE`
//! (`jwss::role_scope_errors`), ahead of the `ROLE_NOT_LIVE` details in the
//! same 422. A revision already published with one is not re-checked, and
//! keeps assigning tenant-wide.
//!
//! # Deprecating stops new documents and nothing else
//!
//! **D-101** B ([#573]). [`deprecate_definition`] moves an `ACTIVE` revision to
//! `DEPRECATED`, and that one column is the whole of the write. What follows
//! from it is read elsewhere, by rules that already existed:
//!
//! * **A running approval carries on.** An instance pins its revision, and
//!   nothing on the decision path asks the revision's status.
//! * **A document type bound to it stays bound**, and **its next submission is
//!   refused** as `WORKFLOW_NOT_PUBLISHED` (422) by `engine::start`, which has
//!   checked `ACTIVE` since #187 because a revision could be deprecated after
//!   it was bound. Since #712 it reads the status under a share lock, so a
//!   submit that waited on the deprecate is refused too. The submit writes
//!   nothing. The administrator rebinds the type; a binding that names a
//!   deprecated revision is refused as `NOT_PUBLISHED`
//!   (`document_type::service::check_workflow_bindings`).
//!   `WORKFLOW_NOT_PUBLISHED` always names a revision of the caller's own
//!   tenant: a binding to another tenant's revision, or to none, is refused as
//!   `WORKFLOW_NOT_FOUND` before its status is read ([#774]).
//! * **A role it names stops being held by it** once its running approvals
//!   finish (`repo::definitions_naming_role`, **D-91** (3)).
//!
//! It is not reversible: there is no route from `DEPRECATED` back to
//! `ACTIVE`. A revision is revived by revising it, which publishes a new number.
//!
//! # The locks these paths take
//!
//! **A publish, a deprecate and a delete take the revision `FOR UPDATE`
//! first, holding nothing before it** (`repo::lock_for_publish`; [#572],
//! [#573], [#712]). After it, a publish also takes the roles, then the
//! departments, it checks `FOR KEY SHARE` (D-111, D-142); a deprecate and a
//! delete take neither. Each then writes only the revision's own row and
//! projections. Nothing else is
//! locked: `repo::has_live_instances` is a plain read, and no instance,
//! document or document type is touched.
//!
//! **A path that changes a revision reads it back before it commits** ([#785]):
//! a publish, a deprecate and a draft's edit answer and audit with the row as
//! their own transaction left it. Read after the commit, a delete waiting on
//! the row's lock could remove it first, and the request answered 500 for a
//! change that had committed, with no audit row. A create and a new revision
//! read back in the transaction that inserts them too (#794, #1061).
//!
//! That is what keeps them out of a cycle with the paths that take a revision
//! later. A submit holds its document and the document's type when
//! `engine::start` takes the revision `FOR SHARE`, and a binding holds the type
//! when `repo::lock_bindable_definition` does. A path that held any of those,
//! or took one after the revision, would deadlock with them. A draft's edit is
//! one `UPDATE` of the row and a read of it, in one transaction, and a
//! decision reads the revision without a lock.
//!
//! **This says what the paths lock. It is not a complete lock order**
//! (ADR-0042 §2).
//!
//! # A dry run is the save, rolled back
//!
//! FR-API-009 ([#1140]). Under `?dryRun=true` a create, an edit and a new
//! revision run as for real, then `checked` runs `publish_refusals`, the list
//! [`publish_definition`] refuses on, in the same transaction and rolls it
//! back, before the commit and the audit record. Its locks are the save's row,
//! then the roles, then the departments: a publish's order, held only until the
//! rollback.
//!
//! [#1140]: https://github.com/sujanto-gaws/kelir/issues/1140
//! [#174]: https://github.com/sujanto-gaws/kelir/issues/174
//! [#572]: https://github.com/sujanto-gaws/kelir/issues/572
//! [#573]: https://github.com/sujanto-gaws/kelir/issues/573
//! [#613]: https://github.com/sujanto-gaws/kelir/issues/613
//! [#712]: https://github.com/sujanto-gaws/kelir/issues/712
//! [#774]: https://github.com/sujanto-gaws/kelir/issues/774
//! [#785]: https://github.com/sujanto-gaws/kelir/issues/785

use std::collections::BTreeSet;

use serde_json::{json, Value};
use sqlx::PgExecutor;
use uuid::Uuid;

use super::super::domain::{
    definition::{initial_state, jwss_version},
    validate_create, validate_update, CreateWorkflowRequest, DefinitionNamingRole, Graph,
    UpdateWorkflowRequest, WorkflowDefinition, WorkflowDefinitionQuery, WorkflowDefinitionStatus,
    WorkflowDefinitionSummary,
};
use super::super::domain::{graph, jwss};
use super::super::repository::{definition as repo, projection};
use super::super::{
    DEFINITION_CREATE, DEFINITION_DELETE, DEFINITION_DEPRECATE, DEFINITION_PUBLISH,
    DEFINITION_READ, DEFINITION_UPDATE,
};
use crate::error::{AppError, ValidationDetail};
use crate::extract::DryRun;
use crate::middleware::auth::Authenticated;
use crate::modules::audit::{self, domain::ObjectType, AuditEntry, ChangeSet};
use crate::response::{DryRunReport, PageMeta, Written};
use crate::state::AppState;
use crate::utils::search::search_term;
use crate::utils::text::non_blank;

pub async fn list_definitions(
    state: &AppState,
    caller: &Authenticated,
    query: &WorkflowDefinitionQuery,
) -> Result<(Vec<WorkflowDefinitionSummary>, PageMeta), AppError> {
    caller.require(DEFINITION_READ)?;

    let tenant_id = caller.tenant_id();
    let pagination = query.pagination();
    let filter = repo::DefinitionFilter {
        search: search_term(query.search.as_deref())?,
        status: query.status.map(WorkflowDefinitionStatus::as_db),
    };

    let total = repo::count_definitions(&state.pool, tenant_id, filter).await?;
    let definitions = repo::list_definitions(
        &state.pool,
        tenant_id,
        filter,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((definitions, pagination.meta(total.max(0) as u64)))
}

pub async fn get_definition(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<WorkflowDefinition, AppError> {
    caller.require(DEFINITION_READ)?;

    repo::find_definition(&state.pool, caller.tenant_id(), id)
        .await?
        .ok_or_else(|| AppError::not_found("Workflow definition"))
}

pub async fn create_definition(
    state: &AppState,
    caller: &Authenticated,
    request: CreateWorkflowRequest,
    dry_run: DryRun,
) -> Result<Written<WorkflowDefinition>, AppError> {
    caller.require(DEFINITION_CREATE)?;
    validate_create(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());
    let workflow_key = request.workflow_key.trim();

    // Revision 1 or nothing. A second create under a key that already has
    // revisions is a caller who means `create_revision`, and guessing which they
    // meant would silently fork a workflow's history.
    if repo::highest_version(&state.pool, tenant_id, workflow_key)
        .await?
        .is_some()
    {
        return Err(AppError::conflict(format!(
            "workflow `{workflow_key}` already exists; publish the current revision \
             and create the next one rather than creating the key again"
        )));
    }

    let id = Uuid::now_v7();

    // The insert and the read of what it wrote, in one transaction opened
    // after the read above (#1061).
    let mut transaction = state.pool.begin().await?;

    repo::insert_definition(
        &mut *transaction,
        &repo::NewDefinition {
            id,
            tenant_id,
            workflow_key,
            name: request.name.trim(),
            description: trimmed(request.description.as_deref()),
            version: 1,
            jwss_version: &jwss_version(&request.definition),
            definition_json: &request.definition,
            initial_state: &initial_state(&request.definition),
            created_by: actor,
        },
    )
    .await
    .map_err(duplicate_to_conflict)?;

    // Read back before the record is written, so the record says what the row
    // holds rather than what the request asked for (#135), and before the
    // commit, so a fault on the read stores nothing (#1061).
    let created = load(&mut *transaction, tenant_id, id).await?;

    if dry_run.0 {
        return checked(transaction, tenant_id, &created).await;
    }

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Workflow.Created",
            action: "CREATE",
            object_type: ObjectType::WorkflowDefinition,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            // The definition itself is deliberately not in the record — the
            // reasoning `rad::service::form` gives about a JFSS document, and
            // the same numbers: the trail keeps every version forever, and
            // `workflow_definitions` already keeps the document under a revision
            // that never changes once published.
            new_value: Some(json!({
                "workflowKey": created.workflow_key,
                "name": created.name,
                "version": created.version,
                "jwssVersion": created.jwss_version,
                "initialState": created.initial_state,
            })),
        },
    )
    .await;

    Ok(Written::Stored(created))
}

pub async fn update_definition(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateWorkflowRequest,
    dry_run: DryRun,
) -> Result<Written<WorkflowDefinition>, AppError> {
    caller.require(DEFINITION_UPDATE)?;
    validate_update(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let before = repo::find_definition(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Workflow definition"))?;

    if before.status != WorkflowDefinitionStatus::Draft {
        return Err(published_is_immutable(&before));
    }

    let next_initial = request.definition.as_ref().map(initial_state);
    let next_jwss = request.definition.as_ref().map(jwss_version);

    // The write and the read-back in one transaction, so the row read is the
    // row written: a delete of the draft waits on this `UPDATE`'s lock rather
    // than landing between the two (#785).
    let mut transaction = state.pool.begin().await?;

    let affected = repo::update_draft(
        &mut *transaction,
        tenant_id,
        id,
        &repo::DefinitionFields {
            name: request.name.as_deref().map(str::trim),
            description: request.description.as_deref().map(blank_as_empty),
            definition_json: request.definition.as_ref(),
            initial_state: next_initial.as_deref(),
            jwss_version: next_jwss.as_deref(),
        },
        actor,
    )
    .await?;

    // Zero rows means the revision stopped being a draft between the read above
    // and this write — a publish landing in the gap. The predicate in the
    // statement is what makes that a refusal rather than an edit to a revision
    // that had just become immutable.
    if affected == 0 {
        let now = repo::find_definition(&mut *transaction, tenant_id, id)
            .await?
            .ok_or_else(|| AppError::not_found("Workflow definition"))?;

        return Err(published_is_immutable(&now));
    }

    let after = load(&mut *transaction, tenant_id, id).await?;

    if dry_run.0 {
        return checked(transaction, tenant_id, &after).await;
    }

    transaction.commit().await?;

    let mut changes = ChangeSet::new();
    changes.field("name", &before.name, &after.name);
    changes.field("description", &before.description, &after.description);
    changes.field("initialState", &before.initial_state, &after.initial_state);
    changes.field(
        "definition",
        &definition_marker(&before.definition),
        &definition_marker(&after.definition),
    );

    let (old_value, new_value) = changes.halves();

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Workflow.Updated",
            action: "UPDATE",
            object_type: ObjectType::WorkflowDefinition,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(old_value),
            new_value: Some(new_value),
        },
    )
    .await;

    Ok(Written::Stored(after))
}

/// Publishes a draft revision, fixing it for every instance that starts against
/// it, and writing the projections in the same transaction.
pub async fn publish_definition(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<WorkflowDefinition, AppError> {
    caller.require(DEFINITION_PUBLISH)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let mut transaction = state.pool.begin().await?;

    // **The revision checked is the revision published** (#572). The row is
    // locked `FOR UPDATE` and read inside this transaction, so everything below
    // checks, projects and publishes one copy of it. Read before the
    // transaction, an edit committed in between was flipped to `ACTIVE` by the
    // `WHERE status = 'DRAFT'` below without its roles or rules being checked,
    // under the projection of the copy that was. Now `repo::update_draft` waits
    // for this commit and then matches no draft, which `update_definition`
    // refuses as `NOT_A_DRAFT`; or it committed first, and its JSON is what is read
    // here. A second publish waits too, and then finds the revision `ACTIVE`.
    //
    // **The definition row first, then its roles** (`repo::lock_live_roles`),
    // **then its departments** (`repo::lock_live_departments`, D-142).
    // `identity::service::delete_role` locks a role and reads definitions
    // without locking them, so it never waits on this row, and
    // `organization::department_service::delete_department` locks a department
    // and takes no other lock after it, so the order cannot close a cycle with
    // either.
    if !repo::lock_for_publish(&mut transaction, tenant_id, id).await? {
        return Err(AppError::not_found("Workflow definition"));
    }

    let before = repo::find_definition(&mut *transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Workflow definition"))?;

    if before.status != WorkflowDefinitionStatus::Draft {
        return Err(AppError::conflict(format!(
            "revision {} of `{}` is {:?} and only a draft can be published",
            before.version, before.workflow_key, before.status
        )));
    }

    let refused = publish_refusals(&mut transaction, tenant_id, &before.definition).await?;

    if !refused.is_empty() {
        return Err(AppError::validation(refused));
    }

    let graph = Graph::parse(&before.definition, before.version);

    if repo::publish(&mut *transaction, tenant_id, id, actor).await? == 0 {
        // Not reached while the row is locked above and was a draft; kept so
        // the statement's own predicate is never the thing standing between
        // a second publisher and a revision that is already `ACTIVE`.
        return Err(AppError::conflict(format!(
            "revision {} of `{}` was published by another request",
            before.version, before.workflow_key
        )));
    }

    // In the publish transaction, so a definition is never `ACTIVE` with a
    // projection that does not match it. The foreign key on
    // `workflow_instances.current_state` reads these rows, so a publish that
    // committed without them would produce a definition nothing could start.
    projection::replace(&mut transaction, tenant_id, id, &graph, actor).await?;

    // Read under the lock, before the commit releases it to a waiting delete
    // (#785).
    let after = load(&mut *transaction, tenant_id, id).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Workflow.Published",
            action: "UPDATE",
            object_type: ObjectType::WorkflowDefinition,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({ "status": before.status })),
            new_value: Some(json!({
                "status": after.status,
                "publishedAt": after.published_at,
                "publishedBy": after.published_by,
                "states": graph.states.len(),
                "transitions": graph.transitions.len(),
            })),
        },
    )
    .await;

    Ok(after)
}

/// What [`publish_definition`] would refuse `definition` for with a 422: its
/// details, in order, or none. Run in the publish's transaction, after the
/// row's lock; a dry run of a save runs it in the save's, before the rollback
/// (#1140), so both answer the same list.
async fn publish_refusals(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    definition: &Value,
) -> Result<Vec<ValidationDetail>, AppError> {
    // **The conformance check** (JWSS §1.3 clause 2, §8). The save path has
    // already run these rules, so this fires only for a row that reached the
    // database another way — and the publish is the last gate before instances
    // start executing it. See the module documentation for the test that
    // reaches it.
    let problems = jwss::validate_definition(definition);

    if !problems.is_empty() {
        return Ok(problems);
    }

    // **A `ROLE` rule takes no `departmentScope`** (**D-114** A, #613; JWSS
    // §5.3). The engine resolves a `ROLE` rule tenant-wide and never reads the
    // scope, so a definition saying one department would offer its tasks to the
    // whole tenant. At publish and not at save, as D-111's check is: a draft
    // stays open, and a revision cloned with the scope is told when it matters.
    // Pure, read from the locked copy, and run before the roles are taken; its
    // details lead the same 422 as D-111's, so an author learns both at once.
    let mut refused = jwss::role_scope_errors(definition);

    // **Every path a condition or a variable `source` reads is one the engine
    // builds** (**D-115** B, #706; JWSS §6.1, §6.4). An unbuilt path reads as
    // null and the condition takes another branch without a word, so it is
    // refused here, where the author is. At publish and not at save, as the
    // scope check above is, and a revision already published is not
    // re-checked: it keeps the fallback it was published with. A path worked
    // out as the condition runs cannot be checked, so it is refused here too
    // (#789, JWSS R-18). Pure, so it runs before the roles are taken, and its
    // details sit between the scope details and D-111's.
    refused.extend(jwss::condition_path_errors(definition));

    // **Every role it names is live, and stays live until this commits**
    // (**D-111**, #572; JWSS §5.3). At publish and not at save: liveness is a
    // fact about the tenant, not the document (ADR-0019), and a check at save
    // would be stale by the publish anyway. Read before the publish is written,
    // so a refusal writes nothing. `repo::lock_live_roles` says why its lock
    // holds against `identity::service::delete_role`.
    let references = graph::role_references(definition);

    if !references.is_empty() {
        let codes: BTreeSet<String> = references
            .iter()
            .map(|reference| reference.role_code.clone())
            .collect();
        let codes: Vec<String> = codes.into_iter().collect();

        let live: BTreeSet<String> = repo::lock_live_roles(transaction, tenant_id, &codes)
            .await?
            .into_iter()
            .collect();

        refused.extend(jwss::dead_role_errors(&references, &live));
    }

    // **Every department code it names is live, and stays live until this
    // commits** (**D-142**, #764; JWSS §5.3). D-111 for the literal
    // `departmentScope` on a `DEPARTMENT_ROLE` rule: a code naming no live
    // department would refuse every task and decision scoped to it as
    // `ASSIGNMENT_UNRESOLVED`. The reserved words, a `ROLE` rule's scope and an
    // escalation are not codes (`graph::department_references`). Taken after
    // the roles, so the lock order is the definition row, its roles, then its
    // departments, and before any write, so a refusal writes nothing; its
    // details follow D-111's. `repo::lock_live_departments` says why its lock
    // holds against `organization::department_service::delete_department`.
    let departments = graph::department_references(definition);

    if !departments.is_empty() {
        let codes: BTreeSet<String> = departments
            .iter()
            .map(|reference| reference.department_code.clone())
            .collect();
        let codes: Vec<String> = codes.into_iter().collect();

        let live: BTreeSet<String> = repo::lock_live_departments(transaction, tenant_id, &codes)
            .await?
            .into_iter()
            .collect();

        refused.extend(jwss::dead_department_errors(&departments, &live));
    }

    Ok(refused)
}

/// Ends a dry run (FR-API-009, #1140): the save has run whole, every check and
/// statement of it, and the revision as saved is checked as a publish would
/// check it, its roles and departments read in the same transaction, which is
/// then rolled back. Nothing is audited, because nothing happened.
async fn checked(
    mut transaction: sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    saved: &WorkflowDefinition,
) -> Result<Written<WorkflowDefinition>, AppError> {
    let refused = publish_refusals(&mut transaction, tenant_id, &saved.definition).await?;

    transaction.rollback().await?;

    Ok(Written::DryRun(DryRunReport::new(refused)))
}

/// Deprecates a published revision, so new documents stop routing to it
/// (**D-101** B, [#573]). The module documentation says what follows from it.
///
/// **The row is held `FOR UPDATE` before it is read**, as
/// [`publish_definition`] holds it, so the status checked is the status
/// changed. A deprecate sent while a publish of the same draft is in flight
/// waits for it and then deprecates the revision it published; a second
/// deprecate waits for the first and is refused. `repo::deprecate` also carries
/// `AND status = 'ACTIVE'`, which no longer decides between them.
///
/// [#573]: https://github.com/sujanto-gaws/kelir/issues/573
pub async fn deprecate_definition(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<WorkflowDefinition, AppError> {
    caller.require(DEFINITION_DEPRECATE)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let mut transaction = state.pool.begin().await?;

    if !repo::lock_for_publish(&mut transaction, tenant_id, id).await? {
        return Err(AppError::not_found("Workflow definition"));
    }

    let before = repo::find_definition(&mut *transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Workflow definition"))?;

    match before.status {
        WorkflowDefinitionStatus::Active => {}
        WorkflowDefinitionStatus::Draft => {
            return Err(AppError::conflict(format!(
                "revision {} of `{}` is a draft, and only a published revision can be \
                 deprecated; nothing routes to a draft, so delete it instead",
                before.version, before.workflow_key
            )))
        }
        WorkflowDefinitionStatus::Deprecated => {
            return Err(AppError::conflict(format!(
                "revision {} of `{}` is already deprecated",
                before.version, before.workflow_key
            )))
        }
    }

    if repo::deprecate(&mut *transaction, tenant_id, id, actor).await? == 0 {
        // Not reached while the row is locked above and was `ACTIVE`; kept for
        // `publish_definition`'s reason.
        return Err(AppError::conflict(format!(
            "revision {} of `{}` was deprecated by another request",
            before.version, before.workflow_key
        )));
    }

    // Read under the lock, before the commit releases it to a waiting delete
    // (#785).
    let after = load(&mut *transaction, tenant_id, id).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Workflow.Deprecated",
            action: "UPDATE",
            object_type: ObjectType::WorkflowDefinition,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({ "status": before.status })),
            new_value: Some(json!({
                "status": after.status,
                "workflowKey": after.workflow_key,
                "version": after.version,
            })),
        },
    )
    .await;

    Ok(after)
}

/// Creates the next revision of a workflow as a draft, from an existing one.
///
/// The path an edit to a published definition takes. It reads the revision the
/// caller names rather than the highest one, so "revise this specific version"
/// is expressible — and takes the next free number, which is the highest plus
/// one including soft-deleted revisions.
pub async fn create_revision(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateWorkflowRequest,
    dry_run: DryRun,
) -> Result<Written<WorkflowDefinition>, AppError> {
    // The permission to create a workflow, not to update one: this makes a new
    // row.
    caller.require(DEFINITION_CREATE)?;
    validate_update(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let source = repo::find_definition(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Workflow definition"))?;

    let definition = request.definition.unwrap_or(source.definition);
    let name = request
        .name
        .as_deref()
        .map(str::trim)
        .unwrap_or(&source.name);

    let next = repo::highest_version(&state.pool, tenant_id, &source.workflow_key)
        .await?
        .unwrap_or(source.version)
        + 1;

    let new_id = Uuid::now_v7();

    // As `create_definition`: one transaction, opened after the reads above.
    let mut transaction = state.pool.begin().await?;

    repo::insert_definition(
        &mut *transaction,
        &repo::NewDefinition {
            id: new_id,
            tenant_id,
            workflow_key: &source.workflow_key,
            name,
            // A blank description (#797) is the empty one whitespace already
            // gave, not the invisible characters it was made of.
            description: request
                .description
                .as_deref()
                .map(blank_as_empty)
                .or(source.description.as_deref()),
            version: next,
            jwss_version: &jwss_version(&definition),
            definition_json: &definition,
            initial_state: &initial_state(&definition),
            created_by: actor,
        },
    )
    .await
    .map_err(duplicate_to_conflict)?;

    let created = load(&mut *transaction, tenant_id, new_id).await?;

    if dry_run.0 {
        return checked(transaction, tenant_id, &created).await;
    }

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Workflow.RevisionCreated",
            action: "CREATE",
            object_type: ObjectType::WorkflowDefinition,
            object_id: new_id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            new_value: Some(json!({
                "workflowKey": created.workflow_key,
                "version": created.version,
                "fromVersion": source.version,
                "fromId": source.id,
            })),
        },
    )
    .await;

    Ok(Written::Stored(created))
}

/// Soft-deletes a revision no approval runs on ([#712]).
///
/// **The row is held `FOR UPDATE` before it is read**, as
/// [`publish_definition`] and [`deprecate_definition`] hold it, and the read,
/// the check for running approvals and the soft-delete all run in that
/// transaction. So the status the audit row records is the status the row had
/// when it was deleted, and a submit cannot start an approval on the revision
/// in between: `engine::start` holds it `FOR SHARE` before its instance
/// `INSERT`, so a delete sent while a submit is in flight waits and then
/// finds the approval, and a submit sent while a delete is in flight waits and
/// then finds the row gone. The module documentation says why nothing is
/// held before the lock.
///
/// [#712]: https://github.com/sujanto-gaws/kelir/issues/712
pub async fn delete_definition(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<(), AppError> {
    caller.require(DEFINITION_DELETE)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let mut transaction = state.pool.begin().await?;

    if !repo::lock_for_publish(&mut transaction, tenant_id, id).await? {
        return Err(AppError::not_found("Workflow definition"));
    }

    let before = repo::find_definition(&mut *transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Workflow definition"))?;

    // Refused rather than cascaded, which is `delete_type`'s decision one module
    // over and for its reason: an instance *is* its definition — the definition
    // says which transitions exist and who may fire them — so deleting one under
    // a running approval leaves that approval unable to move. Deprecating the
    // revision is how new documents stop routing to it, and the message names
    // the route that does it (#573).
    if repo::has_live_instances(&mut *transaction, tenant_id, id).await? {
        return Err(AppError::conflict(format!(
            "revision {} of `{}` has running approvals and cannot be deleted; \
             deprecate it instead (POST /api/v1/workflow/definitions/{id}/deprecation), \
             which stops new documents routing to it and lets those approvals finish",
            before.version, before.workflow_key
        )));
    }

    if repo::soft_delete(&mut *transaction, tenant_id, id, actor).await? == 0 {
        // Not reached while the row is locked above and was live; kept for
        // `publish_definition`'s reason.
        return Err(AppError::not_found("Workflow definition"));
    }

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Workflow.Deleted",
            action: "DELETE",
            object_type: ObjectType::WorkflowDefinition,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({
                "workflowKey": before.workflow_key,
                "version": before.version,
                "status": before.status,
            })),
            new_value: None,
        },
    )
    .await;

    Ok(())
}

/// The published revisions that would be left naming `role_id` if it were
/// deleted (**D-91** (3), [#510]). `repository::definition::definitions_naming_role`
/// says which revisions count and where a revision names a role.
///
/// `identity::service::delete_role` asks, under its `FOR UPDATE` on the role
/// row, once `task::open_tasks_needing_role` has answered zero, and refuses as
/// `ROLE_NAMED_BY_PUBLISHED_DEFINITION` while the answer is not empty. A
/// revision naming the role would have every submission of a type bound to it,
/// or the next step of an approval running on it, refused as
/// `ASSIGNMENT_UNRESOLVED` until somebody published another.
///
/// This refuses the delete while a published revision names the role. **The
/// other direction is [`publish_definition`]'s** ([#572], **D-111**): it
/// refuses a definition naming a role that is not live, holding the roles it
/// names `FOR KEY SHARE`, which the delete's `FOR UPDATE` conflicts with. So a
/// publish and a delete of one role do not both succeed.
///
/// [#510]: https://github.com/sujanto-gaws/kelir/issues/510
/// [#572]: https://github.com/sujanto-gaws/kelir/issues/572
pub async fn definitions_naming_role(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    role_id: Uuid,
) -> Result<Vec<DefinitionNamingRole>, AppError> {
    Ok(repo::definitions_naming_role(&mut **transaction, tenant_id, role_id).await?)
}

/// A stable stand-in for the definition in an audit record: `{bytes, states,
/// transitions, digest}`, of the stored definition before and after.
///
/// `rad::service::form::definition_marker`'s reasoning, on the other definition
/// kind. **`digest` answers *whether* it changed** ([`audit::document_digest`],
/// [#1060]): a condition threshold moved from `1000` to `5000`, or a role code
/// from `FIN` to `OPS`, keeps the length and both counts and changes the
/// digest. It does not say *what* changed; the two revisions do. Rows written
/// before #1060 have no `digest`.
///
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
fn definition_marker(definition: &Value) -> Value {
    let graph = Graph::parse(definition, 0);

    json!({
        "bytes": definition.to_string().len(),
        "states": graph.states.len(),
        "transitions": graph.transitions.len(),
        "digest": audit::document_digest(definition),
    })
}

fn published_is_immutable(definition: &WorkflowDefinition) -> AppError {
    AppError::validation(vec![ValidationDetail::new(
        "status",
        "immutable",
        "NOT_A_DRAFT",
        format!(
            "revision {} of `{}` is published and cannot be edited; create the next \
             revision instead — a running approval executes the revision it started \
             against",
            definition.version, definition.workflow_key
        ),
    )])
}

fn duplicate_to_conflict(error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            AppError::conflict("a workflow definition with this key and version already exists")
        }
        _ => error.into(),
    }
}

/// An optional create field: trimmed, and absent when blank (#797).
fn trimmed(value: Option<&str>) -> Option<&str> {
    value.and_then(non_blank)
}

/// A description sent to an edit or a revision: trimmed, and a blank one
/// (#797) is `""`, which is what a whitespace-only one already stored. The
/// value cannot read as absent here, because absent keeps the stored one.
fn blank_as_empty(value: &str) -> &str {
    non_blank(value).unwrap_or_default()
}

/// Reads a definition back, treating its absence as an error rather than a
/// `None`.
///
/// It was just written inside this request, so a miss means the row is gone —
/// which is a 500 and not a 404, and saying so keeps the two apart. A path that
/// changed an existing row passes its transaction, so nothing can remove the
/// row before this reads it (#785); the module documentation says which.
async fn load<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<WorkflowDefinition, AppError> {
    repo::find_definition(executor, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::Internal {
            source: anyhow::anyhow!("workflow definition {id} vanished after it was written"),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_description_is_empty_and_a_blank_create_field_is_absent() {
        for blank in ["   ", "\u{200B}", " \u{FEFF} "] {
            assert_eq!(blank_as_empty(blank), "", "{blank:?}");
            assert_eq!(trimmed(Some(blank)), None, "{blank:?}");
        }
        assert_eq!(blank_as_empty(" \u{200B}Raise "), "\u{200B}Raise");
        assert_eq!(trimmed(Some(" Raise ")), Some("Raise"));
    }
}
