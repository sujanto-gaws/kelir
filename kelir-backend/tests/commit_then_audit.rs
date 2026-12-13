//! Nothing that can fail stands between a write's commit and its audit row
//! ([#1061]).
//!
//! A write that committed and then ran another statement before
//! `record_or_warn` lost its audit row whenever that statement failed: the
//! change was stored, the request answered 500, and no row said who made it.
//! Two shapes had it, and this file holds one test per site of each.
//!
//! **A read back on the pool after the commit**, for the answer and the
//! audit's values. Each site now reads in its writing transaction, before the
//! commit. [`ReadFault`] fails the read after the commit and passes one inside
//! the transaction, so a site that still reads on the pool answers 500 with
//! its row stored and no audit row, and a fixed one answers as written with
//! one audit row ([`faulted`]). **No race arm is needed for these**: each is a
//! create, or a write of a row nobody deletes in the gap, and nobody can name
//! a create's id before it answers. `update_read_back.rs` races the updates a
//! delete can follow. Each is sent with one of the router's connections free,
//! so a transaction opened before a pool read, or an audit moved into one,
//! fails it too. A deactivation or an activation that lost its race wrote
//! nothing, and answers from the pool once its transaction is dropped; a
//! trigger that skips its `UPDATE` stages the loss.
//!
//! **A statement that is part of the change, run as a second autocommit**: a
//! revoke of refresh tokens, and a party's history row. Each now joins the
//! change's transaction, so a fault in it rolls the whole change back: 500,
//! nothing stored, and no audit row. [`WriteFault`] is that fault, and each
//! test also sends the change unfaulted, to see it stored and audited.
//!
//! **One statement stays after the commit on purpose**: a sign-in's reset of
//! its failure count. Inside the transaction it would upgrade the `FOR SHARE`
//! the sign-in holds on the user's row, and two sign-ins of one user would
//! deadlock (the product owner, 2026-12-12); a test holds two there at once.
//! A fault in it is logged at `warn` and the sign-in succeeds, audited.
//!
//! [`ReadFault`]: common::gate::ReadFault
//! [`WriteFault`]: common::gate::WriteFault
//! [#1061]: https://github.com/sujanto-gaws/kelir/issues/1061

mod common;

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

use common::gate::{ReadFault, WriteFault, WriteOp, PATIENCE, WRITE_FAULT};
use common::{fixtures, TestApp, TestResponse, ADMIN_PASSWORD, ADMIN_USERNAME};

async fn staged() -> (TestApp, String) {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    (app, token)
}

fn id_of(response: &TestResponse) -> Uuid {
    response.body["data"]["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("no id in {}", response.body))
}

async fn created(app: &TestApp, token: &str, uri: &str, body: Value) -> Uuid {
    let response = app.post(uri, Some(token), body).await;
    assert!(
        response.status == StatusCode::CREATED || response.status == StatusCode::OK,
        "creating at {uri}: {} {}",
        response.status,
        response.body
    );
    id_of(&response)
}

/// How many `event` rows name `object_id`.
async fn audited(app: &TestApp, object_id: Uuid, event: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE object_id = $1 AND event_type = $2")
        .bind(object_id)
        .bind(event)
        .fetch_one(&app.pool)
        .await
        .expect("count the audit rows")
}

// ---------------------------------------------------------------------------
// Read backs, under a read fault
// ---------------------------------------------------------------------------

/// What a faulted write must answer.
struct Faulted<'a> {
    /// The table the row is in, which the fault stands in for.
    table: &'a str,
    /// SQL over `r` matching the row the write writes, and no row any read
    /// before the write reads.
    predicate: String,
    status: StatusCode,
    /// A JSON pointer into the answer, and what the write wrote there.
    answered: (&'a str, Value),
    /// The write's audit `event_type`.
    event: &'a str,
}

/// Arms a [`ReadFault`] on `case`'s row, sends `write` with one of the
/// router's connections free, and asserts that the write answered
/// `case.status` with what it wrote, that the row is stored once, and that one
/// audit row of `case.event` names it. On the code #1061 fixed, `(500, 1, 0)`.
async fn faulted<W>(app: &TestApp, case: Faulted<'_>, write: W) -> TestResponse
where
    W: Future<Output = TestResponse>,
{
    let fault = ReadFault::arm(app, case.table, &case.predicate).await;
    let response = one_connection_free(app, write).await;
    fault.disarm(app).await;

    let stored: Vec<Uuid> = sqlx::query_scalar(&format!(
        "SELECT r.id FROM {} r WHERE {}",
        case.table, case.predicate
    ))
    .fetch_all(&app.pool)
    .await
    .expect("read the stored rows");

    let rows = match stored.as_slice() {
        [id] => audited(app, *id, case.event).await,
        _ => 0,
    };

    assert_eq!(
        (response.status, stored.len(), rows),
        (case.status, 1, 1),
        "(status, rows stored, {} rows) for a write that committed: {}",
        case.event,
        response.body
    );

    let (pointer, expected) = case.answered;
    assert_eq!(
        response.body.pointer(pointer),
        Some(&expected),
        "{}",
        response.body
    );
    assert_eq!(
        response.body["data"]["id"],
        json!(stored[0]),
        "{}",
        response.body
    );

    response
}

/// Sends `write` while every connection of the router's pool but one is held
/// (#118).
async fn one_connection_free<W>(app: &TestApp, write: W) -> TestResponse
where
    W: Future<Output = TestResponse>,
{
    let mut held = Vec::new();
    for _ in 1..common::TEST_POOL_MAX_CONNECTIONS {
        held.push(
            app.serving_pool
                .acquire()
                .await
                .expect("the router's pool has a connection to hold"),
        );
    }

    let response = write.await;
    drop(held);
    response
}

async fn document_type(app: &TestApp, token: &str, code: &str) -> Uuid {
    created(
        app,
        token,
        "/api/v1/document-types",
        json!({ "typeCode": code, "name": code }),
    )
    .await
}

#[tokio::test]
async fn a_document_created_answers_and_audits_past_a_read_fault() {
    const TITLE: &str = "Faulted after its commit";

    let (app, token) = staged().await;
    let type_id = document_type(&app, &token, "DOC_FAULT").await;

    faulted(
        &app,
        Faulted {
            table: "documents",
            predicate: format!("r.title = '{TITLE}'"),
            status: StatusCode::CREATED,
            answered: ("/data/status", json!("DRAFT")),
            event: "Document.Created",
        },
        app.post(
            "/api/v1/documents",
            Some(&token),
            json!({ "documentTypeId": type_id, "title": format!("  {TITLE}  ") }),
        ),
    )
    .await;
}

/// **A governed submit**, so that the rows written after the document's are
/// lost with it on the old code: the record's `Party.ChangeRequested` is
/// written after `Document.Submitted`, and a fault on the read between the
/// commit and both answered 500 with neither. The answer's status is the
/// workflow's initial state, not `SUBMITTED`: the read is after the engine's.
#[tokio::test]
async fn a_governed_document_submitted_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let admin = user_id(&app, ADMIN_USERNAME).await;

    let workflow =
        published_workflow(&app, &token, &approval_workflow("wf_submit_fault", admin)).await;
    let form = change_form(&app, &token, "submit-fault-change").await;
    let type_id = created(
        &app,
        &token,
        "/api/v1/document-types",
        json!({
            "typeCode": "SUBMIT_FAULT",
            "name": "Supplier change",
            "formId": form,
            "workflows": [{ "workflowDefinitionId": workflow }],
            "targetEntityType": "PARTY",
        }),
    )
    .await;
    let rule = app
        .put(
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(&token),
            json!({ "ruleTemplate": "SF-{year}-{sequence}", "sequenceScope": "YEAR" }),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "{}", rule.body);

    let supplier = created(
        &app,
        &token,
        "/api/v1/master-data/parties",
        json!({
            "partyId": "SUBMIT-FAULT-1",
            "partyTypeId": "PARTY_GROUP",
            "partyGroup": { "groupName": "Faulted Supplies" },
        }),
    )
    .await;
    let activated = app
        .post(
            &format!("/api/v1/master-data/parties/{supplier}/transition"),
            Some(&token),
            json!({ "recordStatusId": "ACTIVE" }),
        )
        .await;
    assert_eq!(activated.status, StatusCode::OK, "{}", activated.body);

    let document = created(
        &app,
        &token,
        "/api/v1/documents",
        json!({
            "documentTypeId": type_id,
            "title": "Change of supplier details",
            "entityType": "PARTY",
            "entityId": supplier,
            "formData": { "externalId": "SUP-9001" },
        }),
    )
    .await;

    // Only the submitted row: the submit reads its draft on the pool before
    // its transaction opens.
    faulted(
        &app,
        Faulted {
            table: "documents",
            predicate: format!("r.id = '{document}' AND r.submitted_at IS NOT NULL"),
            status: StatusCode::OK,
            answered: ("/data/status", json!("PENDING_APPROVAL")),
            event: "Document.Submitted",
        },
        app.send(
            Method::POST,
            &format!("/api/v1/documents/{document}/submission"),
            Some(&token),
            None,
        ),
    )
    .await;

    assert_eq!(
        audited(&app, supplier, "Party.ChangeRequested").await,
        1,
        "the governed raise's row, written after the document's"
    );
}

async fn user_id(app: &TestApp, username: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(username)
        .fetch_one(&app.pool)
        .await
        .expect("the user")
}

/// One approval by `assignee`, approve or reject.
fn approval_workflow(key: &str, assignee: Uuid) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Change approval",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review the change",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "review", "taskName": "Review the change",
                        "assignment": { "assigneeType": "USER", "userId": assignee.to_string() } } },
            { "code": "APPROVED", "name": "Approved", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "REVIEW", "to": "APPROVED", "action": "APPROVE",
              "allowedBy": { "assigneeType": "USER", "userId": assignee.to_string() } },
            { "from": "REVIEW", "to": "REJECTED", "action": "REJECT",
              "allowedBy": { "assigneeType": "USER", "userId": assignee.to_string() } }
        ]
    })
}

fn workflow_body(definition: &Value) -> Value {
    json!({
        "workflowKey": definition["workflowKey"],
        "name": definition["name"],
        "definition": definition,
    })
}

async fn published_workflow(app: &TestApp, token: &str, definition: &Value) -> Uuid {
    let id = created(
        app,
        token,
        "/api/v1/workflow/definitions",
        workflow_body(definition),
    )
    .await;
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

/// A published form whose fields are a party's, so a document of it is a
/// change to one.
async fn change_form(app: &TestApp, token: &str, key: &str) -> Uuid {
    let id = form(
        app,
        token,
        key,
        json!([
            { "id": "external-id", "role": "data", "type": "textfield",
              "key": "externalId", "label": "External id",
              "validation": { "type": "string" } }
        ]),
    )
    .await;
    publish_form(app, token, id).await;
    id
}

async fn form(app: &TestApp, token: &str, key: &str, components: Value) -> Uuid {
    created(
        app,
        token,
        "/api/v1/rad/forms",
        json!({
            "formKey": key,
            "title": "Purchase requisition",
            "definition": {
                "formId": key,
                "version": "2.0.1",
                "title": "Purchase requisition",
                "components": components,
            },
        }),
    )
    .await
}

async fn publish_form(app: &TestApp, token: &str, id: Uuid) {
    let published = app
        .post(
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(token),
            json!({}),
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.body);
}

fn quantity() -> Value {
    json!([{
        "id": "quantity", "role": "data", "type": "number", "key": "quantity",
        "label": "Quantity", "validation": { "type": "number" }
    }])
}

#[tokio::test]
async fn a_workflow_created_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let admin = user_id(&app, ADMIN_USERNAME).await;

    faulted(
        &app,
        Faulted {
            table: "workflow_definitions",
            predicate: "r.workflow_key = 'wf_create_fault'".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/version", json!(1)),
            event: "Workflow.Created",
        },
        app.post(
            "/api/v1/workflow/definitions",
            Some(&token),
            workflow_body(&approval_workflow("wf_create_fault", admin)),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_workflow_revision_created_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let admin = user_id(&app, ADMIN_USERNAME).await;
    let source =
        published_workflow(&app, &token, &approval_workflow("wf_revision_fault", admin)).await;

    // Only the new revision: the source is read on the pool first.
    faulted(
        &app,
        Faulted {
            table: "workflow_definitions",
            predicate: "r.workflow_key = 'wf_revision_fault' AND r.version = 2".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/name", json!("Revised approval")),
            event: "Workflow.RevisionCreated",
        },
        app.post(
            &format!("/api/v1/workflow/definitions/{source}/revisions"),
            Some(&token),
            json!({ "name": "  Revised approval  " }),
        ),
    )
    .await;
}

const SYSTEMS: &str = "/api/v1/integration/external-systems";

async fn system(app: &TestApp, token: &str, code: &str) -> Uuid {
    created(
        app,
        token,
        SYSTEMS,
        json!({ "systemCode": code, "systemName": "Vendor portal" }),
    )
    .await
}

#[tokio::test]
async fn an_external_system_registered_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;

    faulted(
        &app,
        Faulted {
            table: "external_systems",
            predicate: "r.system_code = 'SYS_REGISTER_FAULT'".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/systemName", json!("Vendor portal")),
            event: "ExternalSystem.Registered",
        },
        app.post(
            SYSTEMS,
            Some(&token),
            json!({ "systemCode": "SYS_REGISTER_FAULT", "systemName": "  Vendor portal  " }),
        ),
    )
    .await;
}

#[tokio::test]
async fn an_external_system_edited_answers_and_audits_past_a_read_fault() {
    const RENAMED: &str = "Renamed after its commit";

    let (app, token) = staged().await;
    let id = system(&app, &token, "SYS_UPDATE_FAULT").await;

    // Only the edited row: the edit reads its "before" on the pool first.
    faulted(
        &app,
        Faulted {
            table: "external_systems",
            predicate: format!("r.system_name = '{RENAMED}'"),
            status: StatusCode::OK,
            answered: ("/data/systemName", json!(RENAMED)),
            event: "ExternalSystem.Updated",
        },
        app.put(
            &format!("{SYSTEMS}/{id}"),
            Some(&token),
            json!({ "systemName": RENAMED }),
        ),
    )
    .await;
}

#[tokio::test]
async fn an_external_system_deactivated_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let id = system(&app, &token, "SYS_DEACTIVATE_FAULT").await;

    faulted(
        &app,
        Faulted {
            table: "external_systems",
            predicate: format!("r.id = '{id}' AND r.status = 'INACTIVE'"),
            status: StatusCode::OK,
            answered: ("/data/status", json!("INACTIVE")),
            event: "ExternalSystem.Deactivated",
        },
        app.post(
            &format!("{SYSTEMS}/{id}/deactivate"),
            Some(&token),
            json!({}),
        ),
    )
    .await;
}

#[tokio::test]
async fn an_external_system_activated_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let id = system(&app, &token, "SYS_ACTIVATE_FAULT").await;
    let deactivated = app
        .post(
            &format!("{SYSTEMS}/{id}/deactivate"),
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(deactivated.status, StatusCode::OK, "{}", deactivated.body);

    faulted(
        &app,
        Faulted {
            table: "external_systems",
            predicate: format!("r.id = '{id}' AND r.status = 'ACTIVE'"),
            status: StatusCode::OK,
            answered: ("/data/status", json!("ACTIVE")),
            event: "ExternalSystem.Activated",
        },
        app.post(&format!("{SYSTEMS}/{id}/activate"), Some(&token), json!({})),
    )
    .await;
}

/// Sends `write` with one of the router's connections free, while a
/// `BEFORE UPDATE` trigger skips every row of `external_systems`: the write's
/// `UPDATE` affects none, as it would had a concurrent write won.
async fn lost_race<W>(app: &TestApp, write: W) -> TestResponse
where
    W: Future<Output = TestResponse>,
{
    for statement in [
        "CREATE FUNCTION test_lost_race() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RETURN NULL; END $$",
        "CREATE TRIGGER test_lost_race BEFORE UPDATE ON external_systems
         FOR EACH ROW EXECUTE FUNCTION test_lost_race()",
    ] {
        sqlx::query(statement)
            .execute(&app.pool)
            .await
            .expect("arm the lost race");
    }

    let response = one_connection_free(app, write).await;

    for statement in [
        "DROP TRIGGER test_lost_race ON external_systems",
        "DROP FUNCTION test_lost_race",
    ] {
        sqlx::query(statement)
            .execute(&app.pool)
            .await
            .expect("disarm the lost race");
    }
    response
}

/// **A deactivation that lost its race answers with one connection free.** It
/// wrote nothing, so it may answer from the pool, but only once its
/// transaction is dropped: a read on the pool with the transaction still open
/// waits for the connection the transaction holds, and answers 500 after the
/// acquire timeout (#118). Pins the mutation that reads before the `drop`.
#[tokio::test]
async fn a_deactivation_that_lost_its_race_answers_with_one_connection() {
    let (app, token) = staged().await;
    let id = system(&app, &token, "SYS_DEACTIVATE_LOST").await;

    let answered = lost_race(
        &app,
        app.post(
            &format!("{SYSTEMS}/{id}/deactivate"),
            Some(&token),
            json!({}),
        ),
    )
    .await;

    assert_eq!(
        (
            answered.status,
            answered.body["data"]["id"].clone(),
            audited(&app, id, "ExternalSystem.Deactivated").await
        ),
        (StatusCode::OK, json!(id), 0),
        "(status, id, ExternalSystem.Deactivated rows): {}",
        answered.body
    );
}

/// **An activation that lost its race answers with one connection free**, as a
/// deactivation does. Pins the same mutation in `activate_external_system`.
#[tokio::test]
async fn an_activation_that_lost_its_race_answers_with_one_connection() {
    let (app, token) = staged().await;
    let id = system(&app, &token, "SYS_ACTIVATE_LOST").await;
    let deactivated = app
        .post(
            &format!("{SYSTEMS}/{id}/deactivate"),
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(deactivated.status, StatusCode::OK, "{}", deactivated.body);

    let answered = lost_race(
        &app,
        app.post(&format!("{SYSTEMS}/{id}/activate"), Some(&token), json!({})),
    )
    .await;

    assert_eq!(
        (
            answered.status,
            answered.body["data"]["id"].clone(),
            audited(&app, id, "ExternalSystem.Activated").await
        ),
        (StatusCode::OK, json!(id), 0),
        "(status, id, ExternalSystem.Activated rows): {}",
        answered.body
    );
}

#[tokio::test]
async fn an_endpoint_created_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let id = system(&app, &token, "SYS_ENDPOINT_CREATE").await;

    faulted(
        &app,
        Faulted {
            table: "integration_endpoints",
            predicate: "r.endpoint_code = 'PUSH_FAULT'".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/path", json!("/orders")),
            event: "IntegrationEndpoint.Created",
        },
        app.post(
            &format!("{SYSTEMS}/{id}/endpoints"),
            Some(&token),
            json!({ "endpointCode": "PUSH_FAULT", "name": "Push", "method": "POST", "path": "  /orders  " }),
        ),
    )
    .await;
}

#[tokio::test]
async fn an_endpoint_edited_answers_and_audits_past_a_read_fault() {
    const RENAMED: &str = "Renamed after its commit";

    let (app, token) = staged().await;
    let system_id = system(&app, &token, "SYS_ENDPOINT_UPDATE").await;
    let id = created(
        &app,
        &token,
        &format!("{SYSTEMS}/{system_id}/endpoints"),
        json!({ "endpointCode": "PUSH", "name": "Push", "method": "POST", "path": "/orders" }),
    )
    .await;

    faulted(
        &app,
        Faulted {
            table: "integration_endpoints",
            predicate: format!("r.name = '{RENAMED}'"),
            status: StatusCode::OK,
            answered: ("/data/name", json!(RENAMED)),
            event: "IntegrationEndpoint.Updated",
        },
        app.put(
            &format!("{SYSTEMS}/{system_id}/endpoints/{id}"),
            Some(&token),
            json!({ "name": RENAMED }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_credential_created_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let id = system(&app, &token, "SYS_CREDENTIAL_CREATE").await;

    faulted(
        &app,
        Faulted {
            table: "integration_credentials",
            predicate: "r.secret_reference = 'vault://faulted'".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/secretReference", json!("vault://faulted")),
            event: "IntegrationCredential.Created",
        },
        app.post(
            &format!("{SYSTEMS}/{id}/credentials"),
            Some(&token),
            json!({ "credentialType": "API_KEY", "secretReference": "  vault://faulted  " }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_form_created_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;

    faulted(
        &app,
        Faulted {
            table: "rad_forms",
            predicate: "r.form_key = 'form-create-fault'".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/title", json!("Purchase requisition")),
            event: "RadForm.Created",
        },
        app.post(
            "/api/v1/rad/forms",
            Some(&token),
            json!({
                "formKey": "form-create-fault",
                "title": "  Purchase requisition  ",
                "definition": {
                    "formId": "form-create-fault",
                    "version": "2.0.1",
                    "title": "Purchase requisition",
                    "components": quantity(),
                },
            }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_form_revision_created_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let source = form(&app, &token, "form-revision-fault", quantity()).await;
    publish_form(&app, &token, source).await;

    // Only the new revision: the source is read on the pool first.
    faulted(
        &app,
        Faulted {
            table: "rad_forms",
            predicate: "r.form_key = 'form-revision-fault' AND r.revision = 2".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/title", json!("Revised requisition")),
            event: "RadForm.RevisionCreated",
        },
        app.post(
            &format!("/api/v1/rad/forms/{source}/revisions"),
            Some(&token),
            json!({ "title": "  Revised requisition  " }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_menu_created_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;

    faulted(
        &app,
        Faulted {
            table: "rad_menus",
            predicate: "r.menu_key = 'menu-create-fault'".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/label", json!("Documents")),
            event: "RadMenu.Created",
        },
        app.post(
            "/api/v1/rad/menus",
            Some(&token),
            json!({ "menuKey": "menu-create-fault", "label": "  Documents  ", "routePath": "/documents" }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_form_submission_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let id = form(&app, &token, "form-submission-fault", quantity()).await;
    publish_form(&app, &token, id).await;

    faulted(
        &app,
        Faulted {
            table: "rad_form_submissions",
            predicate: format!("r.form_id = '{id}'"),
            status: StatusCode::CREATED,
            answered: ("/data/payload/quantity", json!(3)),
            event: "RadForm.Submitted",
        },
        app.post(
            &format!("/api/v1/rad/forms/{id}/submissions"),
            Some(&token),
            json!({ "payload": { "quantity": 3 } }),
        ),
    )
    .await;
}

/// **The answer is read in the transaction too** (#1061, the product owner's
/// Q2). On the old code the audit row survived, written before a read on the
/// pool that answered 500 for a party that was stored: `(500, 1, 1)`.
#[tokio::test]
async fn a_party_created_answers_past_a_read_fault() {
    let (app, token) = staged().await;

    faulted(
        &app,
        Faulted {
            table: "mdm_parties",
            predicate: "r.party_code = 'PARTY-FAULT'".to_owned(),
            status: StatusCode::CREATED,
            answered: ("/data/partyId", json!("PARTY-FAULT")),
            event: "Party.Created",
        },
        app.post(
            "/api/v1/master-data/parties",
            Some(&token),
            json!({
                "partyId": "PARTY-FAULT",
                "partyTypeId": "PARTY_GROUP",
                "partyGroup": { "groupName": "Faulted Supplies" },
            }),
        ),
    )
    .await;
}

// ---------------------------------------------------------------------------
// Statements that are part of the change, under a write fault
// ---------------------------------------------------------------------------

/// **The write fault fails the statement it matches, and no other.**
#[tokio::test]
async fn the_write_fault_fires_on_a_matching_write_and_not_on_another() {
    let (app, _) = staged().await;
    let menu = |key: &'static str| {
        sqlx::query(
            "INSERT INTO rad_menus (id, tenant_id, menu_key, label) VALUES ($1, $2, $3, $3)",
        )
        .bind(Uuid::now_v7())
        .bind(fixtures::SYSTEM_TENANT_ID)
        .bind(key)
    };

    let fault = WriteFault::arm(&app, "rad_menus", WriteOp::Insert, "NEW.label = 'faulted'").await;

    menu("unmatched")
        .execute(&app.pool)
        .await
        .expect("an insert the predicate does not match");
    let refused = menu("faulted")
        .execute(&app.pool)
        .await
        .expect_err("an insert the predicate matches");
    assert!(
        refused.to_string().contains(WRITE_FAULT),
        "refused for another reason: {refused}"
    );
    // Another statement than the one armed, matching the predicate.
    sqlx::query("UPDATE rad_menus SET label = 'faulted' WHERE menu_key = 'unmatched'")
        .execute(&app.pool)
        .await
        .expect("an update, when the insert is armed");

    fault.disarm(&app).await;
    menu("faulted")
        .execute(&app.pool)
        .await
        .expect("an insert once disarmed");

    let fault = WriteFault::arm(
        &app,
        "rad_menus",
        WriteOp::Update,
        "NEW.label IS DISTINCT FROM OLD.label",
    )
    .await;
    sqlx::query("UPDATE rad_menus SET menu_key = menu_key || '-kept'")
        .execute(&app.pool)
        .await
        .expect("an update the predicate does not match");
    let refused = sqlx::query("UPDATE rad_menus SET label = 'moved'")
        .execute(&app.pool)
        .await
        .expect_err("an update the predicate matches");
    assert!(refused.to_string().contains(WRITE_FAULT), "{refused}");
    fault.disarm(&app).await;
}

/// A user of the system tenant with a live refresh token, signed in once.
async fn signed_in_user(app: &TestApp, username: &str) -> Uuid {
    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        ADMIN_PASSWORD,
        &[],
    )
    .await;
    app.sign_in(username, ADMIN_PASSWORD).await;
    assert_eq!(live_tokens_of_user(app, id).await, 1);
    id
}

async fn live_tokens_of_user(app: &TestApp, user: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user)
    .fetch_one(&app.pool)
    .await
    .expect("count the live tokens")
}

async fn user_row(app: &TestApp, id: Uuid) -> (String, bool) {
    sqlx::query_as("SELECT status, deleted_at IS NULL FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the user row")
}

fn revoked_for(reason: &str) -> String {
    format!("NEW.revoked_reason = '{reason}'")
}

/// **A deactivating edit and its revoke are one transaction.** On the old code
/// the revoke ran after the commit: a fault in it left the user `INACTIVE`
/// with renewable sessions, answered 500, and wrote no `User.Updated`.
#[tokio::test]
async fn a_deactivating_edit_whose_revoke_fails_stores_nothing() {
    let (app, token) = staged().await;
    let id = signed_in_user(&app, "edit.revoke").await;
    let uri = format!("/api/v1/identity/users/{id}");
    let body = json!({ "status": "INACTIVE" });

    let fault = WriteFault::arm(
        &app,
        "refresh_tokens",
        WriteOp::Update,
        &revoked_for("account deactivated"),
    )
    .await;
    let answered = app.put(&uri, Some(&token), body.clone()).await;
    fault.disarm(&app).await;

    assert_eq!(
        (
            answered.status,
            user_row(&app, id).await,
            live_tokens_of_user(&app, id).await,
            audited(&app, id, "User.Updated").await,
        ),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            ("ACTIVE".to_owned(), true),
            1,
            0
        ),
        "(status, (status, live), live tokens, User.Updated rows): {}",
        answered.body
    );

    // The control: unfaulted, the edit is stored, revoked and audited.
    let answered = app.put(&uri, Some(&token), body).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    assert_eq!(user_row(&app, id).await, ("INACTIVE".to_owned(), true));
    assert_eq!(live_tokens_of_user(&app, id).await, 0);
    assert_eq!(audited(&app, id, "User.Updated").await, 1);
}

/// **A user's delete and its revoke are one transaction**, where they were two
/// autocommits: a fault in the revoke left the user deleted with renewable
/// sessions, answered 500, and wrote no `User.Deactivated`.
#[tokio::test]
async fn a_user_delete_whose_revoke_fails_stores_nothing() {
    let (app, token) = staged().await;
    let id = signed_in_user(&app, "delete.revoke").await;
    let uri = format!("/api/v1/identity/users/{id}");

    let fault = WriteFault::arm(
        &app,
        "refresh_tokens",
        WriteOp::Update,
        &revoked_for("account deleted"),
    )
    .await;
    let answered = app.delete(&uri, Some(&token)).await;
    fault.disarm(&app).await;

    assert_eq!(
        (
            answered.status,
            user_row(&app, id).await,
            live_tokens_of_user(&app, id).await,
            audited(&app, id, "User.Deactivated").await,
        ),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            ("ACTIVE".to_owned(), true),
            1,
            0
        ),
        "(status, (status, live), live tokens, User.Deactivated rows): {}",
        answered.body
    );

    let answered = app.delete(&uri, Some(&token)).await;
    assert_eq!(answered.status, StatusCode::NO_CONTENT, "{}", answered.body);
    assert_eq!(user_row(&app, id).await, ("INACTIVE".to_owned(), false));
    assert_eq!(live_tokens_of_user(&app, id).await, 0);
    assert_eq!(audited(&app, id, "User.Deactivated").await, 1);
}

/// A tenant with its first administrator, signed in once, and the system
/// administrator's token.
async fn tenant_with_a_session(app: &TestApp, code: &str) -> (Uuid, String) {
    let token = app
        .sign_in_to("SYSTEM", ADMIN_USERNAME, ADMIN_PASSWORD)
        .await;
    let tenant = created(
        app,
        &token,
        "/api/v1/organization/tenants",
        json!({
            "tenantCode": code,
            "name": "Revoked Limited",
            "administrator": {
                "username": "tenant.admin",
                "email": "tenant.admin@example.test",
                "displayName": "Tenant Administrator",
                "password": "a-sufficiently-long-password",
            },
        }),
    )
    .await;
    app.sign_in_to(code, "tenant.admin", "a-sufficiently-long-password")
        .await;
    assert_eq!(live_tokens_of_tenant(app, tenant).await, 1);
    (tenant, token)
}

async fn live_tokens_of_tenant(app: &TestApp, tenant: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM refresh_tokens WHERE tenant_id = $1 AND revoked_at IS NULL",
    )
    .bind(tenant)
    .fetch_one(&app.pool)
    .await
    .expect("count the live tokens")
}

async fn tenant_row(app: &TestApp, id: Uuid) -> (String, bool) {
    sqlx::query_as("SELECT status, deleted_at IS NULL FROM tenants WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the tenant row")
}

#[tokio::test]
async fn a_tenant_suspension_whose_revoke_fails_stores_nothing() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let (tenant, token) = tenant_with_a_session(&app, "SUSPEND_REVOKE").await;
    let uri = format!("/api/v1/organization/tenants/{tenant}");
    let body = json!({ "status": "SUSPENDED" });

    let fault = WriteFault::arm(
        &app,
        "refresh_tokens",
        WriteOp::Update,
        &revoked_for("tenant suspended"),
    )
    .await;
    let answered = app.put(&uri, Some(&token), body.clone()).await;
    fault.disarm(&app).await;

    assert_eq!(
        (
            answered.status,
            tenant_row(&app, tenant).await,
            live_tokens_of_tenant(&app, tenant).await,
            audited(&app, tenant, "Tenant.Updated").await,
        ),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            ("ACTIVE".to_owned(), true),
            1,
            0
        ),
        "(status, (status, live), live tokens, Tenant.Updated rows): {}",
        answered.body
    );

    let answered = app.put(&uri, Some(&token), body).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    assert_eq!(
        tenant_row(&app, tenant).await,
        ("SUSPENDED".to_owned(), true)
    );
    assert_eq!(live_tokens_of_tenant(&app, tenant).await, 0);
    assert_eq!(audited(&app, tenant, "Tenant.Updated").await, 1);
}

#[tokio::test]
async fn a_tenant_delete_whose_revoke_fails_stores_nothing() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let (tenant, token) = tenant_with_a_session(&app, "DELETE_REVOKE").await;
    let uri = format!("/api/v1/organization/tenants/{tenant}");

    let fault = WriteFault::arm(
        &app,
        "refresh_tokens",
        WriteOp::Update,
        &revoked_for("tenant deleted"),
    )
    .await;
    let answered = app.delete(&uri, Some(&token)).await;
    fault.disarm(&app).await;

    assert_eq!(
        (
            answered.status,
            tenant_row(&app, tenant).await,
            live_tokens_of_tenant(&app, tenant).await,
            audited(&app, tenant, "Tenant.Deleted").await,
        ),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            ("ACTIVE".to_owned(), true),
            1,
            0
        ),
        "(status, (status, live), live tokens, Tenant.Deleted rows): {}",
        answered.body
    );

    let answered = app.delete(&uri, Some(&token)).await;
    assert_eq!(answered.status, StatusCode::NO_CONTENT, "{}", answered.body);
    assert_eq!(
        tenant_row(&app, tenant).await,
        ("INACTIVE".to_owned(), false)
    );
    assert_eq!(live_tokens_of_tenant(&app, tenant).await, 0);
    assert_eq!(audited(&app, tenant, "Tenant.Deleted").await, 1);
}

/// **A party's delete and its history row are one transaction.** On the old
/// code the row was written on the pool after the commit: a fault in it left
/// the party deleted with no history of it, answered 500, and wrote no
/// `Party.Deleted`.
#[tokio::test]
async fn a_party_delete_whose_history_row_fails_stores_nothing() {
    let (app, token) = staged().await;
    let party = created(
        &app,
        &token,
        "/api/v1/master-data/parties",
        json!({
            "partyId": "PARTY-HISTORY",
            "partyTypeId": "PARTY_GROUP",
            "partyGroup": { "groupName": "History Supplies" },
        }),
    )
    .await;
    let uri = format!("/api/v1/master-data/parties/{party}");
    let stored = |app: &TestApp| {
        let pool = app.pool.clone();
        async move {
            sqlx::query_as::<_, (bool, i64)>(
                "SELECT p.deleted_at IS NULL,
                        (SELECT count(*) FROM mdm_party_statuses s
                         WHERE s.party_id = p.id AND s.comments = 'party deleted')
                 FROM mdm_parties p WHERE p.id = $1",
            )
            .bind(party)
            .fetch_one(&pool)
            .await
            .expect("the party row")
        }
    };

    let fault = WriteFault::arm(
        &app,
        "mdm_party_statuses",
        WriteOp::Insert,
        "NEW.comments = 'party deleted'",
    )
    .await;
    let answered = app.delete(&uri, Some(&token)).await;
    fault.disarm(&app).await;

    assert_eq!(
        (
            answered.status,
            stored(&app).await,
            audited(&app, party, "Party.Deleted").await,
        ),
        (StatusCode::INTERNAL_SERVER_ERROR, (true, 0), 0),
        "(status, (live, history rows), Party.Deleted rows): {}",
        answered.body
    );

    let answered = app.delete(&uri, Some(&token)).await;
    assert_eq!(answered.status, StatusCode::NO_CONTENT, "{}", answered.body);
    assert_eq!(stored(&app).await, (false, 1));
    assert_eq!(audited(&app, party, "Party.Deleted").await, 1);
}

// ---------------------------------------------------------------------------
// The one statement left after the commit: a sign-in's count reset
// ---------------------------------------------------------------------------

/// Everything the backend traces from this thread.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("the capture")).into_owned()
    }
}

impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("the capture").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Captured {
    type Writer = Captured;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// **A sign-in whose count reset fails still signs in, audited, and says so
/// at `warn`.** The reset stays after the commit: inside the sign-in's
/// transaction it would upgrade the `FOR SHARE` held on the user's row, and two
/// sign-ins of one user would deadlock. On the old code its error was
/// returned: 500 for a session already stored, and no `Security.SignedIn`.
///
/// The capture is this thread's own subscriber: `#[tokio::test]` runs the
/// router on this thread, and the line is written there, not on the blocking
/// pool (`deleted_caller_campaign.rs` reads a line the same way).
#[tokio::test]
async fn a_sign_in_whose_count_reset_fails_signs_in_and_warns() {
    const USER: &str = "reset.fault";

    let app = TestApp::spawn().await;
    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        USER,
        "reset.fault@example.test",
        ADMIN_PASSWORD,
        &[],
    )
    .await;

    let fault = WriteFault::arm(
        &app,
        "users",
        WriteOp::Update,
        "NEW.last_login_at IS DISTINCT FROM OLD.last_login_at",
    )
    .await;

    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_ansi(false)
        .with_writer(captured.clone())
        .finish();
    let answered = {
        let _guard = tracing::subscriber::set_default(subscriber);
        app.post(
            "/api/v1/auth/login",
            None,
            json!({ "username": USER, "password": ADMIN_PASSWORD }),
        )
        .await
    };
    fault.disarm(&app).await;

    assert_eq!(
        (
            answered.status,
            audited(&app, id, "Security.SignedIn").await
        ),
        (StatusCode::OK, 1),
        "(status, Security.SignedIn rows): {}",
        answered.body
    );

    // The session works.
    let access = answered.data()["accessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("no access token: {}", answered.body));
    let me = app.get("/api/v1/auth/me", Some(access)).await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(live_tokens_of_user(&app, id).await, 1);

    // The reset was faulted: the attempt counted before the verify stands.
    let (count, last_login): (i32, Option<chrono::DateTime<chrono::Utc>>) =
        sqlx::query_as("SELECT failed_login_count, last_login_at FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the user row");
    assert_eq!((count, last_login), (1, None));

    let text = captured.text();
    let line = text
        .lines()
        .find(|line| line.contains("its failure count was not reset"))
        .unwrap_or_else(|| panic!("no warn line. Captured:\n{text}"));
    assert!(line.contains("WARN"), "{line}");
    assert!(line.contains(&id.to_string()), "{line}");
    assert!(line.contains(WRITE_FAULT), "{line}");
}

/// The advisory key the next test stops each session insert on; its issue's
/// number.
const SESSION_GATE: i64 = 1061;

/// **Two sign-ins of one user that hold its row at once both store their
/// session**, which is why the reset stays after the commit. Each sign-in holds
/// `FOR SHARE` on the user's row until it commits. A reset inside the
/// transaction would upgrade that to an `UPDATE`'s lock, and two at once
/// deadlock: PostgreSQL aborts one, its reset's error is logged and the
/// sign-in goes on, and `commit()` on the aborted transaction rolls back and
/// returns `Ok`, so it answers 200 for a session never stored. A trigger
/// stops each session insert, which runs under the row's lock, until both are
/// stopped. Pins the mutation that moves the reset into the transaction. If
/// the two do not both reach the trigger within `PATIENCE`, the test fails on
/// that assertion: a false red from scheduling, not a regression.
#[tokio::test]
async fn two_sign_ins_holding_the_row_at_once_both_store_their_session() {
    const USER: &str = "both.at.once";

    let app = TestApp::spawn().await;
    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        USER,
        "both.at.once@example.test",
        ADMIN_PASSWORD,
        &[],
    )
    .await;

    for statement in [
        format!(
            "CREATE FUNCTION test_session_gate() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF NEW.user_id = '{id}' THEN
                     PERFORM pg_advisory_xact_lock_shared({SESSION_GATE});
                 END IF;
                 RETURN NEW;
             END $$"
        ),
        "CREATE TRIGGER test_session_gate BEFORE INSERT ON refresh_tokens
         FOR EACH ROW EXECUTE FUNCTION test_session_gate()"
            .to_owned(),
    ] {
        sqlx::query(&statement)
            .execute(&app.pool)
            .await
            .expect("arm the session gate");
    }

    let mut gate = PgConnection::connect_with(&app.pool.connect_options())
        .await
        .expect("the session gate's connection");
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(SESSION_GATE)
        .execute(&mut gate)
        .await
        .expect("close the session gate");

    let sign_in = || {
        app.post(
            "/api/v1/auth/login",
            None,
            json!({ "username": USER, "password": ADMIN_PASSWORD }),
        )
    };
    let open = async {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        let stopped = loop {
            let stopped: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_locks
                  WHERE locktype = 'advisory' AND objid::text::bigint = $1 AND objsubid = 1
                    AND NOT granted
                    AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
            )
            .bind(SESSION_GATE)
            .fetch_one(&app.pool)
            .await
            .expect("read pg_locks");
            if stopped >= 2 || tokio::time::Instant::now() > deadline {
                break stopped;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(SESSION_GATE)
            .execute(&mut gate)
            .await
            .expect("open the session gate");
        stopped
    };
    let (first, second, stopped) = tokio::join!(sign_in(), sign_in(), open);
    gate.close().await.expect("close the gate's connection");

    for statement in [
        "DROP TRIGGER test_session_gate ON refresh_tokens",
        "DROP FUNCTION test_session_gate",
    ] {
        sqlx::query(statement)
            .execute(&app.pool)
            .await
            .expect("disarm the session gate");
    }

    assert_eq!(
        stopped, 2,
        "both sign-ins held the row at the gate together"
    );
    assert_eq!(
        (
            first.status,
            second.status,
            live_tokens_of_user(&app, id).await
        ),
        (StatusCode::OK, StatusCode::OK, 2),
        "(status, status, sessions stored): {} {}",
        first.body,
        second.body
    );
}
