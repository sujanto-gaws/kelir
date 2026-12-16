//! The seams around deprecating a form revision ([#1139], FR-RAD-014), from
//! `test-engineer`'s campaign (plan 23 §4) rather than the builder's suite.
//!
//! `rad_form_deprecation.rs` proves the route and its refusals. These prove what
//! it reaches across module boundaries: a document pinned to the revision going
//! through submit and approval; a type rebound to the next published revision
//! taking documents again, with the reference sequence left gapless by the
//! refusals in between; which types a deprecate of revision 1 stops while
//! revision 2 is published; a deprecate and a binding serialised on the
//! revision's row; and the error envelope and audit silence of each refusal.
//!
//! Criteria are trace T's on #1139 and the product owner's rulings of
//! 2026-12-16; each test names the one it proves.
//!
//! [#1139]: https://github.com/sujanto-gaws/kelir/issues/1139

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use common::{fixtures, TestApp, TestResponse};
use kelir_backend::modules::rad::repository::form as form_repo;
use serde_json::{json, Value};
use uuid::Uuid;

const FORMS: &str = "/api/v1/rad/forms";
const APPROVER_ROLE: &str = "FDC-APPROVER";

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

/// JFSS 2.0.1, one non-negative `amount`.
fn definition(key: &str) -> Value {
    json!({
        "formId": key,
        "version": "2.0.1",
        "title": "Purchase requisition",
        "components": [{
            "id": "amount-field", "role": "data", "type": "number",
            "key": "amount", "label": "Amount",
            "validation": { "type": "number", "minimum": 0 }
        }]
    })
}

async fn published_form(app: &TestApp, token: &str, key: &str) -> Uuid {
    let created = app
        .post(
            FORMS,
            Some(token),
            json!({ "formKey": key, "title": "Purchase requisition",
                    "definition": definition(key) }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = id_of(&created.body["data"]);

    publish_form(app, token, id).await;

    id
}

async fn publish_form(app: &TestApp, token: &str, id: Uuid) {
    let published = app
        .post(&format!("{FORMS}/{id}/publish"), Some(token), json!({}))
        .await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.body);
}

/// The next revision of `from`, published.
async fn next_published_revision(app: &TestApp, token: &str, from: Uuid) -> Uuid {
    let next = app
        .post(&format!("{FORMS}/{from}/revisions"), Some(token), json!({}))
        .await;
    assert_eq!(next.status, StatusCode::CREATED, "{}", next.body);
    let id = id_of(next.data());

    publish_form(app, token, id).await;

    id
}

async fn deprecate(app: &TestApp, token: &str, id: Uuid) -> TestResponse {
    app.send(
        Method::POST,
        &format!("{FORMS}/{id}/deprecate"),
        Some(token),
        None,
    )
    .await
}

async fn deprecated(app: &TestApp, token: &str, id: Uuid) {
    let response = deprecate(app, token, id).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
}

async fn form_status(app: &TestApp, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM rad_forms WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("read the revision's status")
}

async fn audit_rows_about(app: &TestApp, id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE object_id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("count the audit rows")
}

async fn document_type(app: &TestApp, token: &str, code: &str, body: Value) -> Uuid {
    let mut body = body;
    body["typeCode"] = json!(code);
    body["name"] = json!(code);

    let created = app.post("/api/v1/document-types", Some(token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

async fn create_document(app: &TestApp, token: &str, type_id: Uuid, amount: i64) -> TestResponse {
    app.post(
        "/api/v1/documents",
        Some(token),
        json!({ "documentTypeId": type_id, "title": "Two standing desks",
                "formData": { "amount": amount } }),
    )
    .await
}

async fn created_document(app: &TestApp, token: &str, type_id: Uuid) -> Value {
    let created = create_document(app, token, type_id, 250).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    created.data().clone()
}

/// The sequence number at the end of `DOC-2026-000123`.
fn sequence_of(document: &Value) -> i64 {
    document["documentRef"]
        .as_str()
        .expect("a reference")
        .rsplit('-')
        .next()
        .expect("a sequence")
        .parse()
        .expect("a number")
}

async fn approver_role(app: &TestApp) -> Uuid {
    if let Some(id) =
        fixtures::live_role(&app.pool, fixtures::SYSTEM_TENANT_ID, APPROVER_ROLE).await
    {
        return id;
    }

    fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        APPROVER_ROLE,
        &[
            "workflow:task:read",
            "workflow:task:execute",
            "workflow:instance:read",
            "document:read",
        ],
    )
    .await
}

/// One approval, approved or rejected, offered to [`APPROVER_ROLE`], published.
async fn published_workflow(app: &TestApp, token: &str, key: &str) -> Uuid {
    approver_role(app).await;

    let created = app
        .post(
            "/api/v1/workflow/definitions",
            Some(token),
            json!({
                "workflowKey": key,
                "name": "Standard approval",
                "definition": {
                    "workflowKey": key,
                    "version": "1.0.0",
                    "name": "Standard approval",
                    "initialState": "MANAGER_APPROVAL",
                    "states": [
                        { "code": "MANAGER_APPROVAL", "name": "Manager approval",
                          "mapsToDocumentStatus": "PENDING_APPROVAL",
                          "task": { "taskDefinitionKey": "manager_approval",
                                    "taskName": "Approve the request",
                                    "assignment": { "assigneeType": "ROLE",
                                                    "roleCode": APPROVER_ROLE } } },
                        { "code": "COMPLETED", "name": "Completed",
                          "mapsToDocumentStatus": "COMPLETED", "isFinal": true },
                        { "code": "REJECTED", "name": "Rejected",
                          "mapsToDocumentStatus": "REJECTED", "isFinal": true }
                    ],
                    "transitions": [
                        { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
                          "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
                        { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
                          "allowedBy": format!("ROLE:{APPROVER_ROLE}") }
                    ]
                },
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = id_of(&created.body["data"]);

    let published = app
        .post(
            &format!("/api/v1/workflow/definitions/{id}/publication"),
            Some(token),
            json!({}),
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.body);

    id
}

async fn approver(app: &TestApp, username: &str) -> String {
    let role = approver_role(app).await;
    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;

    app.sign_in(username, common::ADMIN_PASSWORD).await
}

async fn caller_holding(app: &TestApp, username: &str, permissions: &[&str]) -> String {
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        &format!("ROLE-{}", username.to_uppercase().replace('.', "-")),
        permissions,
    )
    .await;
    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;

    app.sign_in(username, common::ADMIN_PASSWORD).await
}

async fn document_status(app: &TestApp, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("read the document's status")
}

/// Waits until a session waits on a lock; `false` if `running` finishes first
/// or ten seconds pass.
async fn waited_on_a_lock<T>(app: &TestApp, running: &tokio::task::JoinHandle<T>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);

    while Instant::now() < deadline {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&app.pool)
        .await
        .expect("count lock waiters");

        if waiting >= 1 {
            return true;
        }
        if running.is_finished() {
            return false;
        }

        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    false
}

/// The standard error envelope: `success: false`, a code, a message and a
/// `details` array.
fn assert_envelope(response: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(response.status, status, "{}", response.body);
    assert_eq!(response.body["success"], false, "{}", response.body);
    assert_eq!(response.error_code(), Some(code), "{}", response.body);
    assert!(
        response.body["error"]["message"].is_string(),
        "{}",
        response.body
    );
    assert!(
        response.body["error"]["details"].is_array(),
        "{}",
        response.body
    );
    assert!(response.body.get("data").is_none(), "{}", response.body);
}

// ---------------------------------------------------------------------------
// Criterion 5: what already pins the revision carries on
// ---------------------------------------------------------------------------

/// **A document pinned to a revision deprecated while it was a draft is still
/// submitted, approved and completed** (criterion 5, first bullet; the ruling's
/// "documents already pinned keep reading its definition"). The submit reads
/// the pinned definition at submit strictness, so an invalid `formData` is
/// still refused against it, and the refusal leaves the document a draft.
#[tokio::test]
async fn a_draft_pinned_to_a_deprecated_revision_is_submitted_and_approved() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver = approver(&app, "fdc.approver").await;

    let form = published_form(&app, &token, "fdc-submit").await;
    let workflow = published_workflow(&app, &token, "fdc_submit").await;
    let type_id = document_type(
        &app,
        &token,
        "FDC_SUBMIT",
        json!({ "formId": form, "workflows": [{ "workflowDefinitionId": workflow }] }),
    )
    .await;
    let rule = app
        .put(
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(&token),
            json!({ "ruleTemplate": "FDC-{year}-{sequence}", "sequenceScope": "YEAR",
                    "gapPolicy": "GAPLESS" }),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "{}", rule.body);
    let document = id_of(&created_document(&app, &token, type_id).await);

    deprecated(&app, &token, form).await;

    // The pinned definition still governs: `minimum: 0`.
    let invalid = app
        .put(
            &format!("/api/v1/documents/{document}"),
            Some(&token),
            json!({ "formData": { "amount": -5 } }),
        )
        .await;
    assert_envelope(
        &invalid,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );

    let submitted = app
        .send(
            Method::POST,
            &format!("/api/v1/documents/{document}/submission"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    assert_eq!(document_status(&app, document).await, "PENDING_APPROVAL");

    let task: Uuid = sqlx::query_scalar(
        "SELECT id FROM workflow_tasks \
         WHERE document_id = $1 AND status IN ('CREATED','ASSIGNED','IN_PROGRESS')",
    )
    .bind(document)
    .fetch_one(&app.pool)
    .await
    .expect("the open task");

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(document_status(&app, document).await, "COMPLETED");

    let pinned: Option<Uuid> = sqlx::query_scalar("SELECT form_id FROM documents WHERE id = $1")
        .bind(document)
        .fetch_one(&app.pool)
        .await
        .expect("read the pin");
    assert_eq!(pinned, Some(form), "the pin did not move");
    assert_eq!(form_status(&app, form).await, "DEPRECATED");
}

// ---------------------------------------------------------------------------
// Criterion 5 and the ruling: what a deprecate of one revision stops
// ---------------------------------------------------------------------------

/// **Deprecating revision 1 while revision 2 is published stops only the types
/// still bound to revision 1**; a type bound to revision 2 creates as before,
/// and a document pinned to revision 1 is still edited against revision 1.
/// Rebinding the stopped type to revision 2 lets it create again, pinned to
/// revision 2 (the ruling: "until the type is bound to a published revision").
///
/// **The refusals consume no reference.** `refuse_unpublished` runs before
/// `allocate_reference` in the same transaction, so the sequence across two
/// refusals stays gapless (hit list: a refusal rolls back the number
/// assignment).
#[tokio::test]
async fn deprecating_revision_one_stops_only_its_types_and_a_rebinding_restores_creation() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let first = published_form(&app, &token, "fdc-revisions").await;
    let second = next_published_revision(&app, &token, first).await;
    assert_eq!(form_status(&app, first).await, "PUBLISHED");

    let on_first = document_type(&app, &token, "FDC_ON_FIRST", json!({ "formId": first })).await;
    let on_second = document_type(&app, &token, "FDC_ON_SECOND", json!({ "formId": second })).await;
    let pinned_to_first = created_document(&app, &token, on_first).await;
    let before = sequence_of(&pinned_to_first);

    deprecated(&app, &token, first).await;
    assert_eq!(form_status(&app, second).await, "PUBLISHED");

    for _ in 0..2 {
        create_document(&app, &token, on_first, 250)
            .await
            .assert_refused_at("documentTypeId", "NOT_PUBLISHED");
    }

    let on_second_document = created_document(&app, &token, on_second).await;
    assert_eq!(on_second_document["formId"], json!(second));
    assert_eq!(
        sequence_of(&on_second_document),
        before + 1,
        "a refused creation consumed a reference"
    );

    let edited = app
        .put(
            &format!("/api/v1/documents/{}", id_of(&pinned_to_first)),
            Some(&token),
            json!({ "formData": { "amount": 300 } }),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.data()["formId"], json!(first));

    let rebound = app
        .put(
            &format!("/api/v1/document-types/{on_first}"),
            Some(&token),
            json!({ "formId": second }),
        )
        .await;
    assert_eq!(rebound.status, StatusCode::OK, "{}", rebound.body);

    let after_rebinding = created_document(&app, &token, on_first).await;
    assert_eq!(after_rebinding["formId"], json!(second));
    assert_eq!(sequence_of(&after_rebinding), before + 2);
}

// ---------------------------------------------------------------------------
// Criterion 4 and 5: a deprecate and a binding of the same revision
// ---------------------------------------------------------------------------

/// **A binding sent while a deprecate of its revision is in flight waits for
/// it and is refused 422 `NOT_PUBLISHED`**: `lock_bindable_form`'s `FOR SHARE`
/// queues behind the deprecate's row lock and reads `DEPRECATED`. No type is
/// left bound to a revision deprecated before the binding committed.
#[tokio::test]
async fn a_binding_waiting_on_a_deprecate_is_refused() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let form = published_form(&app, &token, "fdc-bind-after").await;

    let mut deprecating = app.pool.begin().await.expect("a transaction");
    assert!(
        form_repo::lock_for_publish(&mut deprecating, fixtures::SYSTEM_TENANT_ID, form)
            .await
            .expect("the deprecate's lock")
    );
    let moved = form_repo::deprecate(&mut *deprecating, fixtures::SYSTEM_TENANT_ID, form, None)
        .await
        .expect("the deprecate runs");
    assert_eq!(moved, 1);

    let binding = {
        let (app, token) = (Arc::clone(&app), token.clone());
        tokio::spawn(async move {
            app.post(
                "/api/v1/document-types",
                Some(&token),
                json!({ "typeCode": "FDC_BIND_AFTER", "name": "FDC_BIND_AFTER",
                        "formId": form }),
            )
            .await
        })
    };
    let waited = waited_on_a_lock(&app, &binding).await;

    deprecating.commit().await.expect("the deprecate commits");
    let response = binding.await.expect("the binding finished");

    assert!(
        waited,
        "the binding did not wait on the deprecate in flight"
    );
    response.assert_refused_at("formId", "NOT_PUBLISHED");
    let bound: i64 = sqlx::query_scalar("SELECT count(*) FROM document_types WHERE form_id = $1")
        .bind(form)
        .fetch_one(&app.pool)
        .await
        .expect("count the bindings");
    assert_eq!(bound, 0);
}

/// **A deprecate sent while a binding of its revision is in flight waits for
/// it, then deprecates**; the type the binding committed is then refused new
/// documents, which is the outcome the ruling asks for rather than a type
/// silently taking documents against a deprecated revision.
#[tokio::test]
async fn a_deprecate_waiting_on_a_binding_deprecates_and_the_new_type_is_refused() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let form = published_form(&app, &token, "fdc-bind-before").await;

    // A binding in flight: what `check_bindings` holds, then the type's
    // insert, uncommitted.
    let mut binding = app.pool.begin().await.expect("a transaction");
    let status: String = sqlx::query_scalar("SELECT status FROM rad_forms WHERE id = $1 FOR SHARE")
        .bind(form)
        .fetch_one(&mut *binding)
        .await
        .expect("the binding's share lock");
    assert_eq!(status, "PUBLISHED");
    let type_id: Uuid = sqlx::query_scalar(
        "INSERT INTO document_types (id, tenant_id, type_code, name, form_id) \
         VALUES ($1, $2, 'FDC_BOUND_BEFORE', 'FDC_BOUND_BEFORE', $3) RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(form)
    .fetch_one(&mut *binding)
    .await
    .expect("the type the binding writes");

    let deprecating = {
        let (app, token) = (Arc::clone(&app), token.clone());
        tokio::spawn(async move { deprecate(&app, &token, form).await })
    };
    let waited = waited_on_a_lock(&app, &deprecating).await;
    binding.commit().await.expect("the binding commits");
    let response = deprecating.await.expect("the deprecate finished");

    assert!(
        waited,
        "the deprecate did not wait on the binding in flight"
    );
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);

    // The type bound before the deprecate committed takes no new document.
    create_document(&app, &token, type_id, 250)
        .await
        .assert_refused_at("documentTypeId", "NOT_PUBLISHED");
}

// ---------------------------------------------------------------------------
// Criteria 2, 3 and 6: refusals, their envelope, and their silence
// ---------------------------------------------------------------------------

/// **Every refusal is in the standard envelope and writes no audit row**: 403
/// for a caller lacking the code, 404 for a soft-deleted *deprecated* revision
/// (not 409: a deleted row is not found before its status is read), 409 for a
/// draft, and 422 `NOT_PUBLISHED` for a creation against it. A refused
/// creation writes no document and no `Document.*` audit row either.
#[tokio::test]
async fn refusals_answer_in_the_envelope_and_write_no_audit_row() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "fdc-envelope").await;
    let type_id = document_type(&app, &token, "FDC_ENVELOPE", json!({ "formId": form })).await;

    let lacking = caller_holding(&app, "fdc.lacking", &["rad:form:read", "rad:form:publish"]).await;
    assert_envelope(
        &deprecate(&app, &lacking, form).await,
        StatusCode::FORBIDDEN,
        "FORBIDDEN",
    );
    assert_eq!(form_status(&app, form).await, "PUBLISHED");
    assert_eq!(
        audit_rows_about(&app, form).await,
        2,
        "the create's and the publish's"
    );

    deprecated(&app, &token, form).await;
    assert_eq!(audit_rows_about(&app, form).await, 3);

    let audited_before: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(&app.pool)
        .await
        .expect("count the audit rows");
    let refused = create_document(&app, &token, type_id, 250).await;
    assert_envelope(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
    refused.assert_refused_at("documentTypeId", "NOT_PUBLISHED");
    let detail = &refused.body["error"]["details"][0];
    assert_eq!(detail["rule"], "reference", "{}", refused.body);
    assert!(
        detail["message"]
            .as_str()
            .is_some_and(|message| message.contains("fdc-envelope")),
        "{}",
        refused.body
    );
    let audited_after: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(&app.pool)
        .await
        .expect("count the audit rows");
    assert_eq!(audited_after, audited_before, "a refused creation audited");

    let draft = app
        .post(
            FORMS,
            Some(&token),
            json!({ "formKey": "fdc-envelope-draft", "title": "Draft",
                    "definition": definition("fdc-envelope-draft") }),
        )
        .await;
    let draft = id_of(draft.data());
    assert_envelope(
        &deprecate(&app, &token, draft).await,
        StatusCode::CONFLICT,
        "CONFLICT",
    );

    sqlx::query("UPDATE rad_forms SET deleted_at = now() WHERE id = $1")
        .bind(form)
        .execute(&app.pool)
        .await
        .expect("soft-delete the deprecated revision");
    assert_envelope(
        &deprecate(&app, &token, form).await,
        StatusCode::NOT_FOUND,
        "NOT_FOUND",
    );

    assert_eq!(audit_rows_about(&app, form).await, 3);
    assert_eq!(audit_rows_about(&app, draft).await, 1, "the create's alone");
}
