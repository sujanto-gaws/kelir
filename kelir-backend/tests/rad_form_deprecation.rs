//! A published form revision is deprecated by a route ([#1139], FR-RAD-014).
//!
//! `POST /api/v1/rad/forms/{id}/deprecate` moves a `PUBLISHED` revision to
//! `DEPRECATED` under `rad:form:deprecate` (`0055`), keeping its publication
//! stamp (`0054`). What that does to what pins the revision is decided here and
//! elsewhere, and pinned from the route:
//!
//! * a document already pinned to it carries on;
//! * a new document of a type bound to it is refused 422 `NOT_PUBLISHED`
//!   (the product owner's ruling on criterion 5, 2026-12-16);
//! * a submission against it is refused 409, and binding it 422 `NOT_PUBLISHED`.
//!
//! **Seen red first**: `a_new_document_of_a_type_bound_to_a_deprecated_form_is_refused`
//! was written before `document::service::form::refuse_unpublished`, with the
//! status set by SQL, and the creation answered 201.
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

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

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

async fn draft_form(app: &TestApp, token: &str, key: &str) -> Uuid {
    let created = app
        .post(
            FORMS,
            Some(token),
            json!({ "formKey": key, "title": "Purchase requisition",
                    "definition": definition(key) }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

async fn publish(app: &TestApp, token: &str, id: Uuid) -> TestResponse {
    app.post(&format!("{FORMS}/{id}/publish"), Some(token), json!({}))
        .await
}

async fn published_form(app: &TestApp, token: &str, key: &str) -> Uuid {
    let id = draft_form(app, token, key).await;

    let published = publish(app, token, id).await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.body);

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

/// Status, publication stamp and definition, as stored.
type Row = (
    String,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<Uuid>,
    Value,
);

async fn row(app: &TestApp, id: Uuid) -> Row {
    sqlx::query_as(
        "SELECT status, published_at, published_by, definition_json FROM rad_forms WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("read the revision")
}

async fn status_of(app: &TestApp, id: Uuid) -> String {
    row(app, id).await.0
}

/// The `RadForm.Deprecated` rows about `id`: actor, IP, old and new value.
async fn deprecation_records(
    app: &TestApp,
    id: Uuid,
) -> Vec<(Option<Uuid>, Option<String>, Value, Value)> {
    sqlx::query_as(
        "SELECT actor_user_id, ip_address, old_value_json, new_value_json FROM audit_events \
         WHERE object_id = $1 AND event_type = 'RadForm.Deprecated' AND object_type = 'RAD_FORM'",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .expect("read the audit rows")
}

async fn document_type(app: &TestApp, token: &str, code: &str, form: Uuid) -> Uuid {
    let created = app
        .post(
            "/api/v1/document-types",
            Some(token),
            json!({ "typeCode": code, "name": code, "formId": form }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

async fn create_document(app: &TestApp, token: &str, type_id: Uuid) -> TestResponse {
    app.post(
        "/api/v1/documents",
        Some(token),
        json!({ "documentTypeId": type_id, "title": "Two standing desks",
                "formData": { "amount": 250 } }),
    )
    .await
}

async fn documents_of_type(app: &TestApp, type_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM documents WHERE document_type_id = $1")
        .bind(type_id)
        .fetch_one(&app.pool)
        .await
        .expect("count the documents")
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

// ---------------------------------------------------------------------------
// Criterion 1, 6 and 7: the transition, its record, and what stays possible
// ---------------------------------------------------------------------------

/// **A `PUBLISHED` revision becomes `DEPRECATED` and answers 200 with the
/// `Form`**; its publication stamp and its definition stay (`0054`). One audit
/// row names the actor and the peer, with old `{status}` and new `{status,
/// formKey, revision}`.
#[tokio::test]
async fn a_published_revision_is_deprecated_and_keeps_its_publication() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = published_form(&app, &token, "fd-moves").await;
    let other = published_form(&app, &token, "fd-untouched").await;
    let (_, published_at, published_by, stored) = row(&app, id).await;

    let response = deprecate(&app, &token, id).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);

    let form = response.data();
    assert_eq!(form["id"], json!(id));
    assert_eq!(form["status"], "DEPRECATED");
    assert_eq!(form["definition"], stored);
    assert!(form["publishedAt"].is_string(), "{}", response.body);

    assert_eq!(
        row(&app, id).await,
        ("DEPRECATED".into(), published_at, published_by, stored)
    );
    assert!(published_at.is_some() && published_by.is_some());
    assert_eq!(status_of(&app, other).await, "PUBLISHED");

    let records = deprecation_records(&app, id).await;
    assert_eq!(records.len(), 1);
    let (actor, ip, old, new) = &records[0];
    assert_eq!(
        *actor, published_by,
        "the administrator published and deprecated"
    );
    assert_eq!(ip.as_deref(), Some("192.0.2.1"));
    assert_eq!(*old, json!({ "status": "PUBLISHED" }));
    assert_eq!(
        *new,
        json!({ "status": "DEPRECATED", "formKey": "fd-moves", "revision": 1 })
    );
}

/// **A deprecated revision stays listed and readable, and the next revision is
/// still made from it** (criterion 7).
#[tokio::test]
async fn a_deprecated_revision_stays_listed_and_can_be_revised() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = published_form(&app, &token, "fd-listed").await;
    published_form(&app, &token, "fd-still-published").await;
    deprecated(&app, &token, id).await;

    let listed = app
        .get(&format!("{FORMS}?status=DEPRECATED"), Some(&token))
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    let ids: Vec<&Value> = listed.body["data"]
        .as_array()
        .expect("a page")
        .iter()
        .map(|form| &form["id"])
        .collect();
    assert_eq!(ids, vec![&json!(id)]);

    let read = app.get(&format!("{FORMS}/{id}"), Some(&token)).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);

    let next = app
        .post(&format!("{FORMS}/{id}/revisions"), Some(&token), json!({}))
        .await;
    assert_eq!(next.status, StatusCode::CREATED, "{}", next.body);
    assert_eq!(next.data()["revision"], 2);
    assert_eq!(next.data()["status"], "DRAFT");
}

// ---------------------------------------------------------------------------
// Criterion 2 and 3: who may, and what is refused
// ---------------------------------------------------------------------------

/// **It needs `rad:form:deprecate`**: a caller holding every other form code is
/// refused 403, before the lookup (an unknown id is 403 too), and the revision
/// does not move.
#[tokio::test]
async fn deprecating_needs_its_own_permission() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let id = published_form(&app, &token, "fd-permission").await;

    let other = caller_holding(
        &app,
        "fd.other",
        &[
            "rad:form:create",
            "rad:form:read",
            "rad:form:update",
            "rad:form:publish",
            "rad:form:delete",
            "rad:form:submit",
        ],
    )
    .await;

    for target in [id, Uuid::now_v7()] {
        let refused = deprecate(&app, &other, target).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
        assert_eq!(refused.body["success"], false);
    }
    assert_eq!(status_of(&app, id).await, "PUBLISHED");

    let holder = caller_holding(&app, "fd.holder", &["rad:form:deprecate"]).await;
    deprecated(&app, &holder, id).await;
}

/// **A draft and an already deprecated revision are 409; an unknown,
/// soft-deleted or other-tenant id is 404**, each in the standard error shape,
/// and none writes an audit row (criteria 3 and 6).
#[tokio::test]
async fn refusals_are_409_or_404_and_write_no_record() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;

    let draft = draft_form(&app, &token, "fd-draft").await;
    let twice = published_form(&app, &token, "fd-twice").await;
    deprecated(&app, &token, twice).await;
    let gone = published_form(&app, &token, "fd-gone").await;
    let deleted = app.delete(&format!("{FORMS}/{gone}"), Some(&token)).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    let provisioned = app
        .post(
            "/api/v1/organization/tenants",
            Some(&token),
            json!({
                "tenantCode": "TNT-FD",
                "name": "TNT-FD Limited",
                "administrator": {
                    "username": "tntfd.admin",
                    "email": "tntfd.admin@example.test",
                    "displayName": "Tenant Administrator",
                    "password": "a-sufficiently-long-password",
                },
            }),
        )
        .await;
    assert_eq!(
        provisioned.status,
        StatusCode::CREATED,
        "{}",
        provisioned.body
    );
    let theirs_token = app
        .sign_in_to("TNT-FD", "tntfd.admin", "a-sufficiently-long-password")
        .await;
    let theirs = published_form(&app, &theirs_token, "fd-theirs").await;

    for (id, status, code) in [
        (draft, StatusCode::CONFLICT, "CONFLICT"),
        (twice, StatusCode::CONFLICT, "CONFLICT"),
        (Uuid::now_v7(), StatusCode::NOT_FOUND, "NOT_FOUND"),
        (gone, StatusCode::NOT_FOUND, "NOT_FOUND"),
        (theirs, StatusCode::NOT_FOUND, "NOT_FOUND"),
    ] {
        let refused = deprecate(&app, &token, id).await;
        assert_eq!(refused.status, status, "{id}: {}", refused.body);
        assert_eq!(refused.body["success"], false);
        assert_eq!(refused.error_code(), Some(code), "{}", refused.body);
        assert!(refused.body["error"]["message"].is_string());
    }

    assert_eq!(status_of(&app, draft).await, "DRAFT");
    assert_eq!(status_of(&app, gone).await, "PUBLISHED");
    assert_eq!(status_of(&app, theirs).await, "PUBLISHED");
    assert_eq!(deprecation_records(&app, twice).await.len(), 1);
    for id in [draft, gone, theirs] {
        assert!(deprecation_records(&app, id).await.is_empty());
    }

    // The provisioned administrator holds the code (0055, criterion 2), and
    // deprecates in their own tenant.
    let profile = app.get("/api/v1/auth/me", Some(&theirs_token)).await;
    assert!(
        profile.body["data"]["permissions"]
            .as_array()
            .expect("permissions")
            .iter()
            .any(|code| code == "rad:form:deprecate"),
        "{}",
        profile.body
    );
    deprecated(&app, &theirs_token, theirs).await;
}

/// **`0055` seeds the code at `…0079` in module `rad` and grants it to the
/// system tenant's `ROLE-ADMIN` alone.**
#[tokio::test]
async fn migration_0055_seeds_the_code_and_grants_the_administrator() {
    let app = TestApp::spawn().await;

    let (id, module, holders): (Uuid, String, Vec<Uuid>) = sqlx::query_as(
        "SELECT p.id, p.module, \
                array(SELECT rp.role_id FROM role_permissions rp \
                      WHERE rp.permission_id = p.id AND rp.deleted_at IS NULL) \
         FROM permissions p WHERE p.permission_code = 'rad:form:deprecate'",
    )
    .fetch_one(&app.pool)
    .await
    .expect("the catalogue row");

    assert_eq!(id, uuid::uuid!("00000000-0000-0000-0001-000000000079"));
    assert_eq!(module, "rad");
    assert_eq!(holders, vec![fixtures::ADMIN_ROLE_ID]);
}

// ---------------------------------------------------------------------------
// Criterion 4: races
// ---------------------------------------------------------------------------

/// **Eight deprecations of one revision produce one deprecator** and one audit
/// row; the other seven are refused 409.
#[tokio::test]
async fn eight_deprecations_of_one_revision_produce_one_deprecator() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = published_form(&app, &token, "fd-eight").await;

    let handles: Vec<_> = (0..8)
        .map(|_| {
            let (app, token) = (Arc::clone(&app), token.clone());
            tokio::spawn(async move { deprecate(&app, &token, id).await.status })
        })
        .collect();

    let mut statuses = Vec::new();
    for handle in handles {
        statuses.push(handle.await.expect("a deprecate finished"));
    }

    let ok = statuses.iter().filter(|s| **s == StatusCode::OK).count();
    let conflict = statuses
        .iter()
        .filter(|s| **s == StatusCode::CONFLICT)
        .count();
    assert_eq!((ok, conflict), (1, 7), "{statuses:?}");
    assert_eq!(deprecation_records(&app, id).await.len(), 1);
}

/// **A deprecate sent while a publish of the same draft is in flight waits for
/// it, then deprecates what it published.** The publish is held uncommitted;
/// the deprecate's `FOR UPDATE` waits on it.
#[tokio::test]
async fn a_deprecate_sent_while_a_publish_is_in_flight_waits_and_deprecates_it() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = draft_form(&app, &token, "fd-mid-publish").await;

    let mut publishing = app.pool.begin().await.expect("a transaction");
    let flipped = form_repo::publish(&mut *publishing, fixtures::SYSTEM_TENANT_ID, id, None)
        .await
        .expect("the publish runs");
    assert_eq!(flipped, 1);

    let deprecating = {
        let (app, token) = (Arc::clone(&app), token.clone());
        tokio::spawn(async move { deprecate(&app, &token, id).await })
    };
    let waited = waited_on_a_lock(&app, &deprecating).await;

    publishing.commit().await.expect("the publish commits");
    let response = deprecating.await.expect("the deprecate finished");

    assert!(
        waited,
        "the deprecate did not wait on the publish in flight"
    );
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
    assert_eq!(status_of(&app, id).await, "DEPRECATED");
}

/// **A document creation waiting on a deprecate in flight is refused once it
/// commits**: `refuse_unpublished` reads the revision `FOR SHARE`, so it waits
/// on the deprecate's row lock and reads `DEPRECATED`.
#[tokio::test]
async fn a_creation_waiting_on_a_deprecate_is_refused() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let form = published_form(&app, &token, "fd-mid-deprecate").await;
    let type_id = document_type(&app, &token, "FD_MID_DEPRECATE", form).await;

    let mut deprecating = app.pool.begin().await.expect("a transaction");
    let moved = form_repo::deprecate(&mut *deprecating, fixtures::SYSTEM_TENANT_ID, form, None)
        .await
        .expect("the deprecate runs");
    assert_eq!(moved, 1);

    let creating = {
        let (app, token) = (Arc::clone(&app), token.clone());
        tokio::spawn(async move { create_document(&app, &token, type_id).await })
    };
    let waited = waited_on_a_lock(&app, &creating).await;

    deprecating.commit().await.expect("the deprecate commits");
    let response = creating.await.expect("the creation finished");

    assert!(
        waited,
        "the creation did not wait on the deprecate in flight"
    );
    response.assert_refused_at("documentTypeId", "NOT_PUBLISHED");
    assert_eq!(documents_of_type(&app, type_id).await, 0);
}

// ---------------------------------------------------------------------------
// Criterion 5: what pins the revision
// ---------------------------------------------------------------------------

/// **A new document of a type bound to a deprecated form is refused 422
/// `NOT_PUBLISHED`** at `documentTypeId`, as `WORKFLOW_NOT_PUBLISHED` refuses
/// one bound to a deprecated workflow (the product owner's ruling on #1139
/// criterion 5, 2026-12-16), and nothing is written.
///
/// **Seen red** before `refuse_unpublished` existed: the creation answered 201.
#[tokio::test]
async fn a_new_document_of_a_type_bound_to_a_deprecated_form_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "fd-new-document").await;
    let type_id = document_type(&app, &token, "FD_NEW_DOCUMENT", form).await;

    let before = create_document(&app, &token, type_id).await;
    assert_eq!(before.status, StatusCode::CREATED, "{}", before.body);

    deprecated(&app, &token, form).await;

    let refused = create_document(&app, &token, type_id).await;
    refused.assert_refused_at("documentTypeId", "NOT_PUBLISHED");
    assert_eq!(documents_of_type(&app, type_id).await, 1);
}

/// **A document already pinned to the revision still reads and validates
/// against it**; a submission against the revision is 409; binding it to a type
/// is 422 `NOT_PUBLISHED`.
#[tokio::test]
async fn what_already_pins_it_carries_on_and_new_pins_are_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "fd-pinned").await;
    let type_id = document_type(&app, &token, "FD_PINNED", form).await;
    let created = create_document(&app, &token, type_id).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let document = id_of(created.data());

    deprecated(&app, &token, form).await;

    let read = app
        .get(&format!("/api/v1/documents/{document}"), Some(&token))
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.data()["formId"], json!(form));

    let edited = app
        .put(
            &format!("/api/v1/documents/{document}"),
            Some(&token),
            json!({ "formData": { "amount": 300 } }),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.data()["formData"]["amount"], 300);

    let invalid = app
        .put(
            &format!("/api/v1/documents/{document}"),
            Some(&token),
            json!({ "formData": { "amount": -1 } }),
        )
        .await;
    assert_eq!(
        invalid.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the pinned definition still validates: {}",
        invalid.body
    );

    let submission = app
        .post(
            &format!("{FORMS}/{form}/submissions"),
            Some(&token),
            json!({ "payload": { "amount": 5 } }),
        )
        .await;
    assert_eq!(
        submission.status,
        StatusCode::CONFLICT,
        "{}",
        submission.body
    );

    let bound = app
        .post(
            "/api/v1/document-types",
            Some(&token),
            json!({ "typeCode": "FD_REBOUND", "name": "FD_REBOUND", "formId": form }),
        )
        .await;
    bound.assert_refused_at("formId", "NOT_PUBLISHED");
}

// ---------------------------------------------------------------------------
// Criterion 8: the contract
// ---------------------------------------------------------------------------

/// **The route is in OpenAPI with 200, 403, 404 and 409**, and the 200 is the
/// `Form`.
#[tokio::test]
async fn the_route_is_in_openapi_with_its_four_answers() {
    let app = TestApp::spawn().await;

    let spec = app
        .send(Method::GET, "/api/docs/openapi.json", None, None)
        .await;
    assert_eq!(spec.status, StatusCode::OK);

    let operation = &spec.body["paths"]["/api/v1/rad/forms/{id}/deprecate"]["post"];
    let responses = operation["responses"].as_object().expect("responses");
    let mut codes: Vec<&str> = responses.keys().map(String::as_str).collect();
    codes.sort_unstable();
    assert_eq!(codes, ["200", "403", "404", "409"]);
    assert!(
        responses["200"]
            .to_string()
            .contains("#/components/schemas/Form"),
        "{}",
        responses["200"]
    );
}
