//! Form definition use cases (FR-RAD-002).
//!
//! **Publishing is the shape worth reading first.** A published revision is
//! immutable, because documents pin the exact `rad_forms.id` they were created
//! against — so editing one would change what an old document renders as, years
//! later, with nothing recording that it moved. Editing a published form
//! therefore creates the *next* revision as a draft, which is why
//! [`create_revision`] exists beside [`update_form`] rather than inside it.
//!
//! # Deprecating stops new documents and nothing else
//!
//! FR-RAD-014 ([#1139]). [`deprecate_form`] moves a `PUBLISHED` revision to
//! `DEPRECATED`, and that one column is the whole of the write; the stamp of its
//! publication stays (`0054`). What follows is read elsewhere:
//!
//! * **A document already pinned to it carries on**: `document::service::form`
//!   reads a pinned definition without asking its status.
//! * **A new document of a type bound to it is refused** as `NOT_PUBLISHED`
//!   (422) by `document::service::form::refuse_unpublished`, until the type is
//!   bound to a published revision (the product owner's ruling, 2026-12-16).
//! * **A submission against it** is refused by `submission::submit_form`, and
//!   **binding it to a type** by `document_type::service::check_bindings`, as
//!   for any revision that is not published.
//!
//! It is not reversible. A deprecated revision stays listed and readable, and
//! [`create_revision`] from it makes the next draft.
//!
//! # A dry run is the save, rolled back
//!
//! FR-API-009 ([#1140]). Under `?dryRun=true`, [`create_form`], [`update_form`]
//! and [`create_revision`] run every check and statement they run for real,
//! then [`checked`] rolls the transaction back before the commit and the audit
//! record, and reports what [`publish_form`] would refuse the revision as saved
//! for (`publish_refusals`, the one list both read). A refusal is the save's own.
//!
//! [#1139]: https://github.com/sujanto-gaws/kelir/issues/1139
//! [#1140]: https://github.com/sujanto-gaws/kelir/issues/1140

use serde_json::{json, Value};
use sqlx::PgExecutor;
use uuid::Uuid;

use super::super::domain::{
    engine, jfss, validate_create_form, validate_update_form, CreateFormRequest, Form, FormQuery,
    FormStatus, FormSummary, UpdateFormRequest,
};
use super::super::repository::form::{self as repo, FormFields, NewForm};
use super::super::{
    FORM_CREATE, FORM_DELETE, FORM_DEPRECATE, FORM_PUBLISH, FORM_READ, FORM_UPDATE,
};
use crate::error::{AppError, ValidationDetail};
use crate::extract::DryRun;
use crate::middleware::auth::Authenticated;
use crate::modules::audit::{self, domain::ObjectType, AuditEntry, ChangeSet};
use crate::response::{DryRunReport, PageMeta, Written};
use crate::state::AppState;
use crate::utils::search::search_term;

/// The JFSS specification version a definition is recorded against.
///
/// Read from the document rather than assumed: `version` is required by the
/// meta-schema and is the spec version, so a document declaring `2.0.0` is
/// stored as `2.0.0` and a renderer can tell. Defaulted only if a document
/// somehow validated without one, which the meta-schema does not allow.
fn jfss_version(definition: &Value) -> String {
    definition
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("2.0.1")
        .to_owned()
}

pub async fn list_forms(
    state: &AppState,
    caller: &Authenticated,
    query: &FormQuery,
) -> Result<(Vec<FormSummary>, PageMeta), AppError> {
    caller.require(FORM_READ)?;

    let tenant_id = caller.tenant_id();
    let pagination = query.pagination();
    let filter = repo::FormFilter {
        search: search_term(query.search.as_deref())?,
        status: query.status.map(FormStatus::as_db),
    };

    let total = repo::count_forms(&state.pool, tenant_id, filter).await?;
    let forms = repo::list_forms(
        &state.pool,
        tenant_id,
        filter,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((forms, pagination.meta(total.max(0) as u64)))
}

pub async fn get_form(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<Form, AppError> {
    caller.require(FORM_READ)?;

    repo::find_form(&state.pool, caller.tenant_id(), id)
        .await?
        .ok_or_else(|| AppError::not_found("Form definition"))
}

pub async fn create_form(
    state: &AppState,
    caller: &Authenticated,
    request: CreateFormRequest,
    dry_run: DryRun,
) -> Result<Written<Form>, AppError> {
    caller.require(FORM_CREATE)?;
    validate_create_form(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());
    let form_key = request.form_key.trim();

    // Revision 1 or nothing. A second create under a key that already has
    // revisions is a caller who means `create_revision`, and guessing which
    // they meant would silently fork a form's history.
    if repo::highest_revision(&state.pool, tenant_id, form_key)
        .await?
        .is_some()
    {
        return Err(AppError::conflict(format!(
            "form `{form_key}` already exists; publish the current revision and \
             create the next one rather than creating the key again"
        )));
    }

    let id = Uuid::now_v7();

    // The insert and the read of what it wrote, in one transaction opened
    // after the check above (#1061).
    let mut transaction = state.pool.begin().await?;

    repo::insert_form(
        &mut *transaction,
        &NewForm {
            id,
            tenant_id,
            form_key,
            title: request.title.trim(),
            revision: 1,
            jfss_version: &jfss_version(&request.definition),
            definition_json: &request.definition,
            entity_id: request.entity_id,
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
        return checked(transaction, &created).await;
    }

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "RadForm.Created",
            action: "CREATE",
            object_type: ObjectType::RadForm,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            // The definition is deliberately not in the record. It is up to a
            // megabyte of JSON, the audit trail keeps every version of every
            // record forever, and `rad_forms` already keeps the definition
            // itself under a revision that never changes once published.
            new_value: Some(json!({
                "formKey": created.form_key,
                "title": created.title,
                "revision": created.revision,
                "jfssVersion": created.jfss_version,
                "entityId": created.entity_id,
            })),
        },
    )
    .await;

    Ok(Written::Stored(created))
}

pub async fn update_form(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateFormRequest,
    dry_run: DryRun,
) -> Result<Written<Form>, AppError> {
    caller.require(FORM_UPDATE)?;
    validate_update_form(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let before = repo::find_form(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Form definition"))?;

    if before.status != FormStatus::Draft {
        return Err(published_is_immutable(&before));
    }

    // The write and the read of what it wrote, in one transaction: a delete
    // sent meanwhile waits on the row the write holds rather than landing
    // between the two, which answered 500 for a change that committed, with no
    // audit row (#787).
    let mut transaction = state.pool.begin().await?;

    let affected = repo::update_draft(
        &mut *transaction,
        tenant_id,
        id,
        &FormFields {
            title: request.title.as_deref().map(str::trim),
            definition_json: request.definition.as_ref(),
            entity_id: request.entity_id,
        },
        actor,
    )
    .await?;

    // Zero rows means the revision stopped being a draft between the read above
    // and this write — a publish landing in the gap. The predicate in the
    // statement is what makes that a refusal rather than an edit to a revision
    // that had just become immutable.
    if affected == 0 {
        let now = repo::find_form(&mut *transaction, tenant_id, id)
            .await?
            .ok_or_else(|| AppError::not_found("Form definition"))?;

        return Err(published_is_immutable(&now));
    }

    let after = load(&mut *transaction, tenant_id, id).await?;

    if dry_run.0 {
        return checked(transaction, &after).await;
    }

    transaction.commit().await?;

    // What changed, not what was requested (#135). The definition is compared
    // rather than stored: a caller who resends an identical document has
    // changed nothing, and a record saying otherwise is noise in the trail
    // somebody will one day read to answer "when did this form change?".
    let mut changes = ChangeSet::new();
    changes.field("title", &before.title, &after.title);
    changes.field("entityId", &before.entity_id, &after.entity_id);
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
            event_type: "RadForm.Updated",
            action: "UPDATE",
            object_type: ObjectType::RadForm,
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

/// Publishes a draft revision, fixing it for every document that pins it.
pub async fn publish_form(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<Form, AppError> {
    caller.require(FORM_PUBLISH)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let mut transaction = state.pool.begin().await?;

    // **The revision checked is the revision published** (#822). The row is
    // locked `FOR UPDATE` and read inside this transaction, so everything below
    // checks and publishes one copy of it. Read before the transaction, a save
    // committed in between went live unread, and a save is wider than a publish,
    // so that was a way past the check below. Now a save already written is
    // waited for and its definition is what is read here; or `repo::update_draft`
    // waits for this commit and matches no draft, which `update_form` refuses as
    // `NOT_A_DRAFT`. A second publish waits too, and then finds no draft.
    //
    // Both checks are pure and the audit record is written after the commit, so
    // nothing wants a second connection while the row is held. A refusal drops
    // the transaction unwritten.
    if !repo::lock_for_publish(&mut transaction, tenant_id, id).await? {
        return Err(AppError::not_found("Form definition"));
    }

    let before = repo::find_form(&mut *transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Form definition"))?;

    if before.status != FormStatus::Draft {
        return Err(AppError::conflict(format!(
            "revision {} of `{}` is {:?} and only a draft can be published",
            before.revision, before.form_key, before.status
        )));
    }

    // **The definition is re-validated here, against what is stored** ([#338]).
    // Every write validates too, so on a draft authored by this build this is a
    // second green light — and the reason it is not redundant is that publishing
    // is a one-way door. A draft stored before a check existed keeps whatever it
    // was stored with; the checks the rule engine added in Sprint 14 are exactly
    // that case, and without this a cyclic definition written last month goes
    // live and is discovered by the first person to fill it in. **The stored
    // definition is what goes live, so the stored definition is what is
    // checked.**
    let details = publish_refusals(&before.definition);

    if !details.is_empty() {
        return Err(AppError::validation(details));
    }

    // The publish and the read of what it wrote, in one transaction: a delete
    // sent meanwhile waits on the row held rather than landing between the two,
    // which answered 500 for a change that committed, with no audit row (#787).
    if repo::publish(&mut *transaction, tenant_id, id, actor).await? == 0 {
        // The row is held and was read as a draft, so a second publish was
        // refused above. The statement keeps its predicate, and a zero here is
        // still no publish.
        return Err(AppError::conflict(format!(
            "revision {} of `{}` was published by another request",
            before.revision, before.form_key
        )));
    }

    let after = load(&mut *transaction, tenant_id, id).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "RadForm.Published",
            action: "UPDATE",
            object_type: ObjectType::RadForm,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({ "status": before.status })),
            new_value: Some(json!({
                "status": after.status,
                "publishedAt": after.published_at,
                "publishedBy": after.published_by,
            })),
        },
    )
    .await;

    Ok(after)
}

/// Deprecates a published revision, so new documents stop being created
/// against it (FR-RAD-014, [#1139]). The module documentation says what follows.
///
/// **The row is held `FOR UPDATE` before it is read**, as [`publish_form`]
/// holds it, so the status checked is the status changed: a deprecate sent while
/// a publish of the same draft is in flight waits for it and deprecates what it
/// published, and a second deprecate waits for the first and is refused.
///
/// [#1139]: https://github.com/sujanto-gaws/kelir/issues/1139
pub async fn deprecate_form(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<Form, AppError> {
    caller.require(FORM_DEPRECATE)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let mut transaction = state.pool.begin().await?;

    if !repo::lock_for_publish(&mut transaction, tenant_id, id).await? {
        return Err(AppError::not_found("Form definition"));
    }

    let before = repo::find_form(&mut *transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Form definition"))?;

    match before.status {
        FormStatus::Published => {}
        FormStatus::Draft => {
            return Err(AppError::conflict(format!(
                "revision {} of `{}` is a draft, and only a published revision can be \
                 deprecated; no document pins a draft, so delete it instead",
                before.revision, before.form_key
            )))
        }
        FormStatus::Deprecated => {
            return Err(AppError::conflict(format!(
                "revision {} of `{}` is already deprecated",
                before.revision, before.form_key
            )))
        }
    }

    if repo::deprecate(&mut *transaction, tenant_id, id, actor).await? == 0 {
        // Not reached while the row is held and was read `PUBLISHED`; kept for
        // `publish_form`'s reason.
        return Err(AppError::conflict(format!(
            "revision {} of `{}` was deprecated by another request",
            before.revision, before.form_key
        )));
    }

    let after = load(&mut *transaction, tenant_id, id).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "RadForm.Deprecated",
            action: "UPDATE",
            object_type: ObjectType::RadForm,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({ "status": before.status })),
            new_value: Some(json!({
                "status": after.status,
                "formKey": after.form_key,
                "revision": after.revision,
            })),
        },
    )
    .await;

    Ok(after)
}

/// Creates the next revision of a form as a draft, from an existing one.
///
/// The path an edit to a published form takes. It reads the revision the caller
/// names rather than the highest one, so "revise this specific version" is
/// expressible — and takes the next free number, which is the highest plus one
/// including soft-deleted revisions.
pub async fn create_revision(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateFormRequest,
    dry_run: DryRun,
) -> Result<Written<Form>, AppError> {
    // The permission to create a form, not to update one: this makes a new row.
    caller.require(FORM_CREATE)?;
    validate_update_form(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let source = repo::find_form(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Form definition"))?;

    let definition = request.definition.unwrap_or(source.definition);
    let title = request
        .title
        .as_deref()
        .map(str::trim)
        .unwrap_or(&source.title);
    let entity_id = match request.entity_id {
        None => source.entity_id,
        Some(value) => value,
    };

    let next = repo::highest_revision(&state.pool, tenant_id, &source.form_key)
        .await?
        .unwrap_or(source.revision)
        + 1;

    let new_id = Uuid::now_v7();

    // As `create_form`: one transaction, opened after the reads above.
    let mut transaction = state.pool.begin().await?;

    repo::insert_form(
        &mut *transaction,
        &NewForm {
            id: new_id,
            tenant_id,
            form_key: &source.form_key,
            title,
            revision: next,
            jfss_version: &jfss_version(&definition),
            definition_json: &definition,
            entity_id,
            created_by: actor,
        },
    )
    .await
    .map_err(duplicate_to_conflict)?;

    let created = load(&mut *transaction, tenant_id, new_id).await?;

    if dry_run.0 {
        return checked(transaction, &created).await;
    }

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "RadForm.RevisionCreated",
            action: "CREATE",
            object_type: ObjectType::RadForm,
            object_id: new_id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            new_value: Some(json!({
                "formKey": created.form_key,
                "revision": created.revision,
                "fromRevision": source.revision,
                "fromId": source.id,
            })),
        },
    )
    .await;

    Ok(Written::Stored(created))
}

pub async fn delete_form(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<(), AppError> {
    caller.require(FORM_DELETE)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let before = repo::find_form(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Form definition"))?;

    if repo::soft_delete(&state.pool, tenant_id, id, actor).await? == 0 {
        return Err(AppError::not_found("Form definition"));
    }

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "RadForm.Deleted",
            action: "DELETE",
            object_type: ObjectType::RadForm,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({
                "formKey": before.form_key,
                "revision": before.revision,
                "status": before.status,
            })),
            new_value: None,
        },
    )
    .await;

    Ok(())
}

/// What [`publish_form`] would refuse `definition` for: the details of its 422,
/// in order, or none. A dry run of a save reports the same list (#1140).
fn publish_refusals(definition: &Value) -> Vec<ValidationDetail> {
    let details = jfss::validate_definition(definition);

    // **A publish's own check, after the shared one and only when it is clean**
    // (#822, D-135; #936, D-137 B). A draft may hold a path no one can name, or
    // a `calculate` reading the whole record, until it goes live, so this cannot
    // be in the validator a save runs, and a definition that is not valid has a
    // worse fault to fix first.
    if details.is_empty() {
        engine::computed_path_errors(definition)
    } else {
        details
    }
}

/// Ends a dry run (FR-API-009, #1140): the save has run whole, every check and
/// statement of it, and is rolled back; the revision as saved is then checked
/// as a publish would check it. Nothing is audited, because nothing happened.
async fn checked(
    transaction: sqlx::PgTransaction<'_>,
    saved: &Form,
) -> Result<Written<Form>, AppError> {
    transaction.rollback().await?;

    Ok(Written::DryRun(DryRunReport::new(publish_refusals(
        &saved.definition,
    ))))
}

/// A stable stand-in for the definition in an audit record: `{bytes,
/// components, digest}`, of the stored definition before and after.
///
/// The definition itself is up to a megabyte and the trail keeps every version
/// forever, so it is not stored a second time. What a reader of the trail
/// needs is *whether* it changed, and **`digest` answers that**
/// ([`audit::document_digest`], [#1060]): a label typo keeps the length and
/// the component count and changes the digest. It does not say *what*
/// changed; the two revisions do, behind their own permission. The length and
/// the count say roughly how large the change was. Rows written before #1060
/// have no `digest`, and recorded a same-length edit as `{}` and `{}`.
///
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
fn definition_marker(definition: &Value) -> Value {
    json!({
        "bytes": definition.to_string().len(),
        "components": definition
            .get("components")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0),
        "digest": audit::document_digest(definition),
    })
}

fn published_is_immutable(form: &Form) -> AppError {
    AppError::validation(vec![ValidationDetail::new(
        "status",
        "immutable",
        "NOT_A_DRAFT",
        format!(
            "revision {} of `{}` is published and cannot be edited; create the \
             next revision instead — documents pin the revision they were \
             created against",
            form.revision, form.form_key
        ),
    )])
}

fn duplicate_to_conflict(error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            AppError::conflict("a form definition with this key and revision already exists")
        }
        _ => error.into(),
    }
}

/// Reads a form back, treating its absence as an error rather than a `None`.
///
/// It was just written inside this request, so a miss means the row is gone —
/// which is a 500 and not a 404, and saying so keeps the two apart.
async fn load<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Form, AppError> {
    repo::find_form(executor, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::Internal {
            source: anyhow::anyhow!("form {id} vanished after it was written"),
        })
}
