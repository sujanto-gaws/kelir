//! Document type use cases (FR-DTYPE-001, 002, 003).
//!
//! **The binding checks and the write they guard are in one transaction, under
//! a lock covering what the checks read.** That is coding standard §2.5's rule
//! and it was bought expensively: #133 found two callers each walking a path the
//! other was about to change, and #137 found a parent re-read that had happened
//! a moment too early. Here the same shape is a document type bound to a form
//! that is soft-deleted between "does this form exist?" and the insert — which
//! leaves a type pointing at a definition no read returns, and a renderer with
//! nothing to render.
//!
//! **There are two such checks on an update and they guard different things.**
//! [`check_bindings`] asks whether the form being bound *may* be bound — it
//! exists, it is live, it is published — and holds that form. [`guard_rebinding`]
//! asks what the change does to documents that already exist, and holds the type
//! row: a document's foreign key takes a `FOR KEY SHARE` on that row, which
//! `FOR UPDATE` conflicts with, so the two serialize by construction rather than
//! by anything Sprint 9 has to remember.

use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::domain::{
    changed_bindings, changed_reference, check_changed_category, normalized_type_code,
    same_bindings, validate_create, validate_update, workflows_changed, CreateDocumentTypeRequest,
    DocumentType, DocumentTypeQuery, DocumentTypeStatus, DocumentTypeSummary, SecurityLevel,
    UpdateDocumentTypeRequest, WorkflowBinding,
};
use super::repository::{self as repo, DocumentTypeFields, NewDocumentType};
use super::{TYPE_CREATE, TYPE_DELETE, TYPE_READ, TYPE_UPDATE};
use crate::error::{AppError, ValidationDetail};
use crate::middleware::auth::Authenticated;
use crate::modules::audit::{self, domain::ObjectType, AuditEntry, ChangeSet};
use crate::modules::workflow::repository::definition as workflow_repository;
use crate::response::PageMeta;
use crate::state::AppState;
use crate::utils::search::search_term;
use crate::utils::text::non_blank;

pub async fn list_types(
    state: &AppState,
    caller: &Authenticated,
    query: &DocumentTypeQuery,
) -> Result<(Vec<DocumentTypeSummary>, PageMeta), AppError> {
    caller.require(TYPE_READ)?;

    let tenant_id = caller.tenant_id();
    let pagination = query.pagination();
    let filter = repo::DocumentTypeFilter {
        search: search_term(query.search.as_deref())?,
        status: query.status.map(DocumentTypeStatus::as_db),
        workflow_definition_id: query.workflow_definition_id,
    };

    let total = repo::count_types(&state.pool, tenant_id, filter).await?;
    let types = repo::list_types(
        &state.pool,
        tenant_id,
        filter,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((types, pagination.meta(total.max(0) as u64)))
}

pub async fn get_type(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<DocumentType, AppError> {
    caller.require(TYPE_READ)?;

    repo::find_type(&state.pool, caller.tenant_id(), id)
        .await?
        .ok_or_else(|| AppError::not_found("Document type"))
}

pub async fn create_type(
    state: &AppState,
    caller: &Authenticated,
    request: CreateDocumentTypeRequest,
) -> Result<DocumentType, AppError> {
    caller.require(TYPE_CREATE)?;
    validate_create(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());
    let id = Uuid::now_v7();

    let type_code = normalized_type_code(&request.type_code);

    let mut transaction = state.pool.begin().await?;

    // **Upper-cased, and refused if a live type differs only in case** (#873).
    // The unique index is case-sensitive and there is no migration, so the
    // advisory lock is what serialises two creates of `po` and `PO`: see
    // `repo::lock_type_code`. The 409 is the one the index gives an exact
    // duplicate.
    repo::lock_type_code(&mut transaction, tenant_id, &type_code).await?;
    if repo::live_type_code_twin(&mut transaction, tenant_id, &type_code).await? {
        return Err(duplicate_type_code());
    }

    // Inside the transaction, under a share lock, and *before* the insert. The
    // ordering is the point: a check that runs on the pool answers a question
    // about a moment that has already passed.
    check_bindings(
        &mut transaction,
        tenant_id,
        request.form_id,
        request.list_id,
    )
    .await?;

    repo::insert_type(
        &mut *transaction,
        &NewDocumentType {
            id,
            tenant_id,
            type_code: &type_code,
            name: request.name.trim(),
            description: trimmed(request.description.as_deref()),
            category: trimmed(request.category.as_deref()),
            form_id: request.form_id,
            list_id: request.list_id,
            default_security_level: request
                .default_security_level
                .unwrap_or(SecurityLevel::Internal)
                .as_db(),
            retention_policy_id: request.retention_policy_id,
            target_entity_type: trimmed(request.target_entity_type.as_deref()),
            status: request.status.unwrap_or(DocumentTypeStatus::Active).as_db(),
            created_by: actor,
        },
    )
    .await
    .map_err(insert_error)?;

    // A new type has nothing stored, so every binding it is sent is checked.
    check_workflow_bindings(&mut transaction, tenant_id, &request.workflows, &[]).await?;

    repo::replace_workflows(&mut transaction, tenant_id, id, &request.workflows, actor).await?;

    // Read back before the record is written (#135), and before the commit,
    // after the bindings it answers with (#794).
    let created = load_in(&mut transaction, tenant_id, id).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "DocumentType.Created",
            action: "CREATE",
            object_type: ObjectType::DocumentType,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            new_value: Some(json!({
                "typeCode": created.type_code,
                "name": created.name,
                "formId": created.form_id,
                "listId": created.list_id,
                "status": created.status,
                "workflows": created.workflows.len(),
            })),
        },
    )
    .await;

    Ok(created)
}

pub async fn update_type(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateDocumentTypeRequest,
) -> Result<DocumentType, AppError> {
    caller.require(TYPE_UPDATE)?;
    validate_update(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let before = repo::find_type(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Document type"))?;

    let mut transaction = state.pool.begin().await?;

    // The type row is read and held before anything below decides on it. Both
    // guards that follow answer questions about state a concurrent writer could
    // move, and coding standard §2.5 puts the lock on what the *check* read.
    let held = repo::lock_type_binding(&mut transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Document type"))?;

    // The stored workflow set, read under the type row held above, which every
    // writer of these rows takes first, so it cannot move before the replace
    // below. Read only when a replacement is sent; otherwise nothing uses it.
    let stored_workflows = match &request.workflows {
        Some(_) => Some(repo::bound_workflows(&mut transaction, tenant_id, id).await?),
        None => None,
    };

    // A replacement built from a stale read is refused before anything is
    // written: not the scalar fields below, and so no audit entry either
    // (#728, D-117). The lock is what makes the comparison mean something, and
    // a caller that sends no `expectedWorkflows` is not compared at all, which
    // is the behaviour before #728 (AC5).
    if let (Some(expected), Some(stored)) = (&request.expected_workflows, &stored_workflows) {
        if !same_bindings(expected, stored) {
            return Err(workflows_changed());
        }
    }

    // Only a category this write changes is held to the grammar: one stored
    // before it was checked is sent back by every save of the dialog (#1153).
    check_changed_category(request.category.as_ref(), held.category.as_deref())?;

    // A binding is checked only when it is sent, only when it names something,
    // and only when it differs from the one stored. Re-checking an unchanged
    // binding would refuse an unrelated edit because a form was retired weeks
    // ago — which is a real state, and the fix for it is to change the binding,
    // not to be unable to rename the type.
    //
    // The form and the list are compared with the row held above (#739), so a
    // dialog or a full-body PUT that sends them back as read saves, and a value
    // another administrator moved since is a change and is checked. The
    // workflow bindings below are matched against the stored set (#716),
    // because they arrive as a whole array: a binding equal to a stored one in
    // all five fields is not re-checked, so a type bound to a revision
    // deprecated since can still be renamed, and a submission still refuses
    // that binding (#187, #713).
    check_bindings(
        &mut transaction,
        tenant_id,
        changed_reference(request.form_id, held.form_id),
        changed_reference(request.list_id, held.list_id),
    )
    .await?;

    // Keyed on the value moving, not on what was checked: clearing the form
    // checks nothing and is still a rebinding.
    if let Some(next_form) = request.form_id {
        if next_form != held.form_id {
            guard_rebinding(&mut transaction, tenant_id, id, &before.type_code).await?;
        }
    }

    let affected = repo::update_type(
        &mut *transaction,
        tenant_id,
        id,
        &DocumentTypeFields {
            name: request.name.as_deref().map(str::trim),
            description: request
                .description
                .as_ref()
                .map(|value| trimmed(value.as_deref())),
            category: request
                .category
                .as_ref()
                .map(|value| trimmed(value.as_deref())),
            form_id: request.form_id,
            list_id: request.list_id,
            default_security_level: request.default_security_level.map(SecurityLevel::as_db),
            retention_policy_id: request.retention_policy_id,
            target_entity_type: request
                .target_entity_type
                .as_ref()
                .map(|value| trimmed(value.as_deref())),
            status: request.status.map(DocumentTypeStatus::as_db),
        },
        actor,
    )
    .await?;

    if affected == 0 {
        // Retired between the read and the write; rolling back rather than
        // writing bindings onto a row that is no longer live.
        return Err(AppError::not_found("Document type"));
    }

    if let (Some(workflows), Some(stored)) = (&request.workflows, &stored_workflows) {
        check_workflow_bindings(&mut transaction, tenant_id, workflows, stored).await?;
        repo::replace_workflows(&mut transaction, tenant_id, id, workflows, actor).await?;
    }

    // Read back before the commit, while this transaction still holds the row:
    // a delete waiting on that lock would otherwise commit first and leave a
    // read after the commit with nothing, answering 500 for a change that
    // committed, with no audit row (#787).
    let after = load_in(&mut transaction, tenant_id, id).await?;

    transaction.commit().await?;

    // What changed, not what was requested (#135).
    let mut changes = ChangeSet::new();
    changes.field("name", &before.name, &after.name);
    changes.field("description", &before.description, &after.description);
    changes.field("category", &before.category, &after.category);
    changes.field("formId", &before.form_id, &after.form_id);
    changes.field("listId", &before.list_id, &after.list_id);
    changes.field(
        "defaultSecurityLevel",
        &before.default_security_level,
        &after.default_security_level,
    );
    changes.field(
        "retentionPolicyId",
        &before.retention_policy_id,
        &after.retention_policy_id,
    );
    changes.field(
        "targetEntityType",
        &before.target_entity_type,
        &after.target_entity_type,
    );
    changes.field("status", &before.status, &after.status);
    changes.field("workflows", &before.workflows, &after.workflows);

    let (old_value, new_value) = changes.halves();

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "DocumentType.Updated",
            action: "UPDATE",
            object_type: ObjectType::DocumentType,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(old_value),
            new_value: Some(new_value),
        },
    )
    .await;

    Ok(after)
}

pub async fn delete_type(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<(), AppError> {
    caller.require(TYPE_DELETE)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let mut transaction = state.pool.begin().await?;

    // The type row is held before the documents are asked about (#769). A
    // creation holds it from `lock_pinned_form` until its document commits, so
    // a check made before the lock answers "none" for a document about to
    // exist, and the delete then retires the type under it. Held here, the
    // delete waits for the creation and counts what it committed.
    //
    // No lock order changes (record 23 §5.2): the delete holds nothing before
    // the type row, and `has_documents` is a plain `EXISTS`, so it locks no
    // document, as `has_live_instances` locks no instance.
    let before = repo::lock_retiring_type(&mut transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Document type"))?;

    // Refused rather than cascaded. A document *is* its type — the type says
    // which form it renders and how it is numbered — so retiring one under
    // live documents leaves those documents pointing at something no read
    // returns. Deprecating the type is the way to stop new documents being
    // created from it, and that is an update.
    if repo::has_documents(&mut *transaction, tenant_id, id).await? {
        return Err(AppError::conflict(format!(
            "`{}` has documents created from it and cannot be retired; set its \
             status to DEPRECATED instead, which stops new ones",
            before.type_code
        )));
    }

    if repo::soft_delete(&mut *transaction, tenant_id, id, actor).await? == 0 {
        return Err(AppError::not_found("Document type"));
    }

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "DocumentType.Deleted",
            action: "DELETE",
            object_type: ObjectType::DocumentType,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({
                "typeCode": before.type_code,
                "name": before.name,
                "status": before.status,
            })),
            new_value: None,
        },
    )
    .await;

    Ok(())
}

/// Refuses a form rebinding that would re-render documents nobody filled in
/// that way (#165 AC3).
///
/// **The decision, stated where the code is rather than left to be inferred:
/// changing a type's form binding is allowed, and existing documents keep the
/// revision they were filled against.** Refusing outright was the alternative
/// and it is worse — a form definition is revised by publishing the next
/// revision, so a type that could never be re-pointed would be stuck on
/// revision 1 forever the moment one document existed, which makes the
/// revision mechanism unusable rather than safe.
///
/// **What makes "keep the revision they were filled against" true rather than
/// hoped for.** A document carries its own `form_id`, pinned at creation
/// ([Database Schema](../../../../docs/design/02.%20Database%20Schema.md) §6.6),
/// and that column is what an old document re-renders through — so moving the
/// *type's* binding cannot reach it. But §6.6 makes the column **nullable**, and
/// a document that pinned nothing has only its type's current binding to render
/// against. Those documents, and only those, are what this refuses over: it is
/// the difference between a guarantee and a comment describing one.
///
/// It is deliberately not a `NOT NULL` on `documents.form_id`. That would
/// forbid a document of a type that binds no form, which §6.2 permits, and it
/// would settle a column Sprint 9's [#167] has not written to yet — a
/// constraint reaching forward into an unbuilt surface rather than a rule about
/// this one.
///
/// [#167]: https://github.com/sujanto-gaws/kelir/issues/167
async fn guard_rebinding(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
    type_code: &str,
) -> Result<(), AppError> {
    let unpinned =
        repo::count_documents_without_a_pinned_form(&mut **transaction, tenant_id, id).await?;

    if unpinned == 0 {
        return Ok(());
    }

    Err(AppError::validation(vec![ValidationDetail::new(
        "formId",
        "reference",
        "DOCUMENTS_WITHOUT_A_PINNED_FORM",
        format!(
            "`{type_code}` has {unpinned} document(s) that pinned no form revision, so \
             they render against whatever this type is bound to; changing the \
             binding would re-render them against a definition they were not \
             filled against. Documents created against a form pin it and are \
             unaffected"
        ),
    )]))
}

/// Holds and checks the workflow definitions this write is binding
/// ([#187](https://github.com/sujanto-gaws/kelir/issues/187) AC2).
///
/// `SELECT ... FOR SHARE` inside the write's transaction, before the write, on
/// each definition a **changed** binding names — coding standard §2.5's rule
/// and [`check_bindings`]' shape for the form binding beside it. A share lock
/// blocks the retirement that would invalidate the check and does not block a
/// second type binding the same workflow, which is the normal case rather than
/// a rare one.
///
/// # A binding sent back unchanged is skipped (#716)
///
/// `stored` is the type's bindings as they are, read under the type row's
/// lock; a sent binding equal to one of them in all five fields is neither
/// checked nor locked ([`changed_bindings`]). It binds nothing the type was not
/// already bound to, so re-checking it could only refuse an unrelated edit
/// because its revision was deprecated since, which is the reasoning
/// `update_type` states, and the form and list bindings have the same
/// exemption ([`changed_reference`], #739). Nothing becomes routable by it: a
/// submission still refuses a binding whose revision is not `ACTIVE` (#187,
/// #713). Its revision is not share-locked, because nothing here decides on
/// it. A refusal names the index the binding was **sent** at.
///
/// **A draft is refused, and that is the same argument publishing settles for a
/// form.** A running approval executes the revision it started against, so
/// binding a draft would bind a definition that can still change under
/// documents already routed by it — which is what publication exists to
/// prevent.
///
/// # Rebinding, decided rather than defaulted (AC3)
///
/// > **Changing a type's workflow binding is allowed, running instances are
/// > unaffected, and future submissions of that type use the new binding.**
///
/// There is no [`guard_rebinding`] for workflows, and the reason is a real
/// difference rather than an inconsistency between two similar surfaces.
/// **D-30** needed a guard because `documents.form_id` is *nullable*: a document
/// that pinned no revision renders against whatever its type currently binds, so
/// re-pointing the type reaches backwards into documents already created.
/// `workflow_instances.workflow_definition_id` is `NOT NULL` and names a
/// revision row, so **no instance can be in that condition** — every running
/// approval has already pinned one, and nothing reaches it through the type. The
/// guard D-30 needed has nothing here to guard.
///
/// `workflow_seam.rs` holds the test that makes this checkable rather than
/// merely stated: a type bound to A, a document submitted and running, the type
/// rebound to B, and the running instance still on A with its state intact.
async fn check_workflow_bindings(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    workflows: &[WorkflowBinding],
    stored: &[WorkflowBinding],
) -> Result<(), AppError> {
    for (index, binding) in changed_bindings(workflows, stored) {
        let path = format!("workflows.{index}.workflowDefinitionId");
        let id = binding.workflow_definition_id;

        match workflow_repository::lock_bindable_definition(transaction, tenant_id, id).await? {
            None => {
                return Err(binding_error(
                    &path,
                    "NOT_FOUND",
                    format!("no workflow definition {id} in this tenant"),
                ))
            }
            Some(status) if status != "ACTIVE" => {
                return Err(binding_error(
                    &path,
                    "NOT_PUBLISHED",
                    format!(
                        "workflow definition {id} is {status} and only a published \
                         revision may be bound — a running approval executes the \
                         revision it started against"
                    ),
                ))
            }
            Some(_) => {}
        }
    }

    Ok(())
}

/// Holds and checks whichever bindings this write is setting.
///
/// A form has to exist, be live, and be **published**. The last is the one
/// worth arguing: `documents.form_id` pins the type's form at creation, so
/// binding a draft means pinning a definition that can still change under every
/// document already created from it — which is exactly the thing publication
/// exists to prevent (#156).
///
/// On an update it is handed only a form or list that differs from the one the
/// type row stores ([`changed_reference`], #739). One sent back as stored is
/// neither checked nor share-locked: nothing here decides on it.
async fn check_bindings(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    form_id: Option<Uuid>,
    list_id: Option<Uuid>,
) -> Result<(), AppError> {
    if let Some(form_id) = form_id {
        match repo::lock_bindable_form(transaction, tenant_id, form_id).await? {
            None => {
                return Err(binding_error(
                    "formId",
                    "NOT_FOUND",
                    format!("no form definition {form_id} in this tenant"),
                ))
            }
            Some(form) if form.status != "PUBLISHED" => {
                return Err(binding_error(
                    "formId",
                    "NOT_PUBLISHED",
                    format!(
                        "form definition {form_id} is {} and only a published \
                         revision may be bound — a document pins the revision it \
                         was created against",
                        form.status
                    ),
                ))
            }
            Some(_) => {}
        }
    }

    if let Some(list_id) = list_id {
        if !repo::lock_bindable_list(transaction, tenant_id, list_id).await? {
            return Err(binding_error(
                "listId",
                "NOT_FOUND",
                format!("no list definition {list_id} in this tenant"),
            ));
        }
    }

    Ok(())
}

fn binding_error(path: &str, code: &str, message: String) -> AppError {
    AppError::validation(vec![ValidationDetail::new(
        path,
        "reference",
        code,
        message,
    )])
}

fn trimmed(value: Option<&str>) -> Option<&str> {
    value.and_then(non_blank)
}

fn duplicate_type_code() -> AppError {
    AppError::conflict("a document type with this typeCode already exists")
}

fn insert_error(error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => duplicate_type_code(),
        // A retention policy that does not exist arrives as a foreign-key
        // violation rather than through `check_bindings`: unlike a form, it is
        // not a RAD definition this module locks, and a 422 naming the field is
        // still better than a 500.
        sqlx::Error::Database(database) if database.is_foreign_key_violation() => {
            AppError::validation(vec![ValidationDetail::new(
                "retentionPolicyId",
                "reference",
                "NOT_FOUND",
                "a reference on this document type names a row that does not exist",
            )])
        }
        _ => error.into(),
    }
}

/// A type just written, read on the writer's transaction before it commits
/// (#787, #794).
async fn load_in(
    connection: &mut PgConnection,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<DocumentType, AppError> {
    repo::find_type_in(connection, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::Internal {
            source: anyhow::anyhow!("document type {id} vanished after it was written"),
        })
}
