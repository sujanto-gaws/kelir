//! Master-data changes routed through the document workflow (FR-MDM-010;
//! [#255], **D-55**).
//!
//! # What these tests are about
//!
//! A supplier's details are changed by raising a **document**, not by a `PUT`.
//! The record parks at `PENDING_APPROVAL` while the change is decided, direct
//! edits are refused while it is parked, an approval applies the change in the
//! transaction that closes the process, and a rejection leaves the record
//! exactly as it was.
//!
//! **And when the record is not where its change parked it**
//! ([#322](https://github.com/sujanto-gaws/kelir/issues/322)), the approval is
//! refused by name and the rejection still closes the task — the two directions
//! of *either refuses cleanly or completes*.
//!
//! # Seen to fail (coding standard §2.9)
//!
//! Four mutations, run 2026-09-02:
//!
//! | Mutation | Reddened |
//! |---|---|
//! | `governance::raise` not called from the submit | **six of the nine** — nothing parks, so nothing is refused, applied or put back |
//! | `refuse_if_awaiting_approval` forced to `Ok` | *a direct edit is refused while a change is awaiting approval* |
//! | `settle` returning before it applies | *an approval applies the change…* |
//! | The rejection branch putting the record at `DRAFT` rather than back | *a rejected change leaves an active record active* |
//!
//! **Two more, run 2026-09-03 with the delete guard (**D-60**, record 13
//! finding 1):**
//!
//! | Mutation | Reddened |
//! |---|---|
//! | `refuse_if_awaiting_approval` removed from `delete_party` | *a parked record is not deleted while its change awaits approval*, *an approval still settles after a delete was refused* |
//! | `refuse_if_awaiting_approval` removed from `delete_facility` | *a parked facility is not deleted either* |
//!
//! **And three more, run 2026-09-06 with the settle refusal
//! ([#322](https://github.com/sujanto-gaws/kelir/issues/322), record 13
//! finding 3):**
//!
//! | Mutation | Reddened |
//! |---|---|
//! | `moved_on`'s approval arm returning the `AppError::Internal` this issue removed — the defect itself | *an approval is refused by name when the record moved since it parked*, on a 500 where a 409 belongs |
//! | `moved_on`'s `if approved` guard widened to refuse both decisions | *a rejection closes the task the refused approval left open* — every decision refuses, which is a task nobody can close |
//! | `resolve_change_request` removed from `moved_on`'s rejection path | the same test, on the record's history: the process ended and the attempt still reads as open |
//!
//! **And one thing a mutation could not reach.** Swapping
//! `repo::lock_record_status` for an unlocked read on the pool leaves all three
//! green: the guard still refuses the case, and what the lock buys is the
//! *race* — a delete and a submit arriving together. No test here drives two
//! transactions at once, so the placement rests on the argument rather than on
//! a red run: `governance::raise` takes the same `FOR UPDATE` read before it
//! parks a record, so the two serialise on that row. Stated because a green
//! mutation is a finding rather than a nuisance, and this one names an
//! uncovered guarantee rather than an untested statement.
//!
//! [#255]: https://github.com/sujanto-gaws/kelir/issues/255

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use common::{fixtures, TestApp};

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

/// An approver, and a token for them.
struct Approver {
    id: Uuid,
    token: String,
}

async fn approver(app: &TestApp, username: &str) -> Approver {
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        &format!("ROLE-{}", username.to_uppercase()),
        &[
            "document:read",
            "workflow:task:read",
            "workflow:task:execute",
            "workflow:instance:read",
        ],
    )
    .await;

    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;

    let token = app.sign_in(username, common::ADMIN_PASSWORD).await;

    Approver { id, token }
}

/// The workflow a change document runs: one approval, approve or reject.
fn approval_workflow(key: &str, assignee: Uuid) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Master-data change approval",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review the change",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "review", "taskName": "Review the change",
                        "assignment": { "assigneeType": "USER", "userId": assignee.to_string() } } },
            // `COMPLETED` rather than `APPROVED`: JWSS S9 requires a state
            // mapping to COMPLETED or CANCELLED, and the document module treats
            // both terminal-approval statuses the same way.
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

async fn publish_workflow(app: &TestApp, token: &str, definition: Value) -> Uuid {
    let created = app
        .post(
            "/api/v1/workflow/definitions",
            Some(token),
            json!({
                "workflowKey": definition["workflowKey"],
                "name": definition["name"],
                "definition": definition,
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

/// A form whose fields **are** the record's fields, which is what makes a
/// change document a change: the payload the person fills in is deserialized
/// into the record's own update shape.
/// The change form, shaped by the entity it proposes changes to.
///
/// **A facility change form does not carry `externalId`.** The submit reads the
/// document's form data as a change to the *record*, so a form declaring a
/// field the target entity has no column for is refused at submit with
/// `CHANGE_NOT_READABLE` — which is the governance layer working, and is why
/// this fixture cannot be one shape for both entities.
async fn change_form(app: &TestApp, token: &str, key: &str, entity: Option<&str>) -> Uuid {
    let components = if entity == Some("FACILITY") {
        json!([
            { "id": "name", "role": "data", "type": "textfield",
              "key": "name", "label": "Name",
              "validation": { "type": "string" } }
        ])
    } else {
        json!([
            { "id": "external-id", "role": "data", "type": "textfield",
              "key": "externalId", "label": "External id",
              "validation": { "type": "string" } },
            { "id": "description", "role": "data", "type": "textfield",
              "key": "description", "label": "Description",
              "validation": { "type": "string" } }
        ])
    };

    let created = app
        .post(
            "/api/v1/rad/forms",
            Some(token),
            json!({
                "formKey": key,
                "title": "Supplier change",
                "definition": {
                    "formId": key,
                    "version": "2.0.1",
                    "title": "Supplier change",
                    "components": components
                },
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id = id_of(&created.body["data"]);

    let published = app
        .post(
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(token),
            json!({}),
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.body);

    id
}

/// A document type that governs a party's changes: a form, a workflow, and
/// `targetEntityType` — which is the whole of the configuration (#255 AC3).
async fn governed_type(
    app: &TestApp,
    token: &str,
    code: &str,
    workflow: Uuid,
    entity: Option<&str>,
) -> Uuid {
    let form = change_form(app, token, &code.to_lowercase().replace('_', "-"), entity).await;
    let mut body = json!({
        "typeCode": code,
        "name": code,
        "formId": form,
        "workflows": [{ "workflowDefinitionId": workflow }],
    });

    if let Some(entity) = entity {
        body["targetEntityType"] = json!(entity);
    }

    let created = app.post("/api/v1/document-types", Some(token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let type_id = id_of(&created.body["data"]);

    let rule = app
        .put(
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(token),
            json!({
                "ruleTemplate": format!("{code}-{{year}}-{{sequence}}"),
                "sequenceScope": "YEAR",
                "gapPolicy": "GAPLESS",
            }),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "{}", rule.body);

    type_id
}

async fn party(app: &TestApp, token: &str, code: &str) -> Uuid {
    let created = app
        .post(
            "/api/v1/master-data/parties",
            Some(token),
            json!({
                "partyId": code,
                "partyTypeId": "PARTY_GROUP",
                "partyGroup": { "groupName": format!("{code} Supplies") },
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

/// A change document: linked to the record, carrying the proposed values.
async fn change_document(
    app: &TestApp,
    token: &str,
    type_id: Uuid,
    supplier: Uuid,
    form_data: Value,
) -> Uuid {
    change_document_for(app, token, type_id, "PARTY", supplier, form_data).await
}

/// The same, for a governed entity that is not a party. Parameterised rather
/// than copied, because a second fixture that differs in one string is how the
/// first one stops being the one anybody edits.
async fn change_document_for(
    app: &TestApp,
    token: &str,
    type_id: Uuid,
    entity_type: &str,
    entity_id: Uuid,
    form_data: Value,
) -> Uuid {
    let created = app
        .post(
            "/api/v1/documents",
            Some(token),
            json!({
                "documentTypeId": type_id,
                "title": "Change of supplier details",
                "entityType": entity_type,
                "entityId": entity_id,
                "formData": form_data,
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

async fn submit(app: &TestApp, token: &str, id: Uuid) -> common::TestResponse {
    app.send(
        Method::POST,
        &format!("/api/v1/documents/{id}/submission"),
        Some(token),
        None,
    )
    .await
}

async fn record_status(app: &TestApp, supplier: Uuid) -> String {
    sqlx::query_scalar("SELECT record_status FROM mdm_parties WHERE id = $1")
        .bind(supplier)
        .fetch_one(&app.pool)
        .await
        .expect("the record")
}

async fn decide(app: &TestApp, approver: &Approver, document: Uuid, action: &str) {
    let decided = decision(app, approver, document, action).await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
}

/// The decision without the 200, for the tests that are about how it refuses
/// ([#322]).
///
/// [#322]: https://github.com/sujanto-gaws/kelir/issues/322
async fn decision(
    app: &TestApp,
    approver: &Approver,
    document: Uuid,
    action: &str,
) -> common::TestResponse {
    let task = open_task(app, document).await.expect("the open task");

    app.post(
        &format!("/api/v1/workflow/tasks/{task}/decision"),
        Some(&approver.token),
        json!({ "action": action }),
    )
    .await
}

/// The task still waiting on a decision, or `None` once the process has closed.
async fn open_task(app: &TestApp, document: Uuid) -> Option<Uuid> {
    sqlx::query_scalar(
        "SELECT id FROM workflow_tasks WHERE document_id = $1 AND status <> 'COMPLETED'",
    )
    .bind(document)
    .fetch_optional(&app.pool)
    .await
    .expect("the task query")
}

/// Puts a party at `ACTIVE`, which is where a real supplier lives.
async fn activate(app: &TestApp, token: &str, supplier: Uuid) {
    let moved = app
        .post(
            &format!("/api/v1/master-data/parties/{supplier}/transition"),
            Some(token),
            json!({ "recordStatusId": "ACTIVE" }),
        )
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
}

// ---------------------------------------------------------------------------
// AC1, AC2 — the change is raised, the record parks, and nothing is written yet
// ---------------------------------------------------------------------------

/// **The record is not altered until the approval completes** (AC1), and the
/// two statuses are not two records of one fact (AC2): the document is
/// `PENDING_APPROVAL` because a process is running, and the record is
/// `PENDING_APPROVAL` because it is not editable — one is about the change, the
/// other about the record.
#[tokio::test]
async fn a_governed_change_parks_the_record_and_writes_nothing_to_it() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-park-reviewer").await;

    let workflow =
        publish_workflow(&app, &token, approval_workflow("wf_mdm_park", reviewer.id)).await;
    let type_id = governed_type(&app, &token, "MDM_PARK", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-PARK-1").await;
    activate(&app, &token, supplier).await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-9001" }),
    )
    .await;

    assert_eq!(record_status(&app, supplier).await, "ACTIVE", "not yet");

    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    assert_eq!(
        record_status(&app, supplier).await,
        "PENDING_APPROVAL",
        "the record parks while its change is decided"
    );

    // AC1's second half: nothing is written to the record.
    let external: Option<String> =
        sqlx::query_scalar("SELECT external_id FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");

    assert!(
        external.is_none(),
        "the change is proposed, not applied: an approver has not seen it yet"
    );

    // And the change is on the record's own history as an open attempt (AC4).
    let attempts = app
        .get(
            &format!("/api/v1/master-data/parties/{supplier}/change-requests"),
            Some(&token),
        )
        .await;

    assert_eq!(attempts.status, StatusCode::OK, "{}", attempts.body);
    assert_eq!(attempts.body["data"][0]["documentId"], document.to_string());
    assert!(attempts.body["data"][0]["outcome"].is_null(), "still open");
}

/// **A direct edit is refused while a change is awaiting approval** (AC1).
///
/// Without this the governance is theatre: anybody with the update permission
/// could apply the change the approver is still looking at, or a different one.
#[tokio::test]
async fn a_direct_edit_is_refused_while_a_change_is_awaiting_approval() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-lock-reviewer").await;

    let workflow =
        publish_workflow(&app, &token, approval_workflow("wf_mdm_lock", reviewer.id)).await;
    let type_id = governed_type(&app, &token, "MDM_LOCK", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-LOCK-1").await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "description": "moved to the new estate" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let refused = app
        .put(
            &format!("/api/v1/master-data/parties/{supplier}"),
            Some(&token),
            json!({ "description": "edited around the approval" }),
        )
        .await;

    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);

    let description: Option<String> =
        sqlx::query_scalar("SELECT description FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");

    assert!(description.is_none(), "and nothing was written");
}

/// **One change at a time**, held by the partial unique index rather than by a
/// read the second submission could race.
#[tokio::test]
async fn a_second_change_over_one_record_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-second-reviewer").await;

    let workflow = publish_workflow(
        &app,
        &token,
        approval_workflow("wf_mdm_second", reviewer.id),
    )
    .await;
    let type_id = governed_type(&app, &token, "MDM_SECOND", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-SECOND-1").await;

    let first = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-1" }),
    )
    .await;
    assert_eq!(submit(&app, &token, first).await.status, StatusCode::OK);

    let second = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-2" }),
    )
    .await;

    let refused = submit(&app, &token, second).await;

    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);

    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mdm_change_requests WHERE entity_id = $1 AND resolved_at IS NULL",
    )
    .bind(supplier)
    .fetch_one(&app.pool)
    .await
    .expect("a count");

    assert_eq!(open, 1);
}

// ---------------------------------------------------------------------------
// AC5 — approving applies the change, in the transaction that closes it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_approval_applies_the_change_and_activates_the_record() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-apply-reviewer").await;

    let workflow =
        publish_workflow(&app, &token, approval_workflow("wf_mdm_apply", reviewer.id)).await;
    let type_id = governed_type(&app, &token, "MDM_APPLY", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-APPLY-1").await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-9002", "description": "approved by the manager" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    decide(&app, &reviewer, document, "APPROVE").await;

    let (external, description, status): (Option<String>, Option<String>, String) = sqlx::query_as(
        "SELECT external_id, description, record_status FROM mdm_parties WHERE id = $1",
    )
    .bind(supplier)
    .fetch_one(&app.pool)
    .await
    .expect("the record");

    assert_eq!(external.as_deref(), Some("SUP-9002"));
    assert_eq!(description.as_deref(), Some("approved by the manager"));
    assert_eq!(
        status, "ACTIVE",
        "approving a change is what makes a record active"
    );

    let (outcome, resolved): (Option<String>, bool) = sqlx::query_as(
        "SELECT outcome, resolved_at IS NOT NULL FROM mdm_change_requests WHERE document_id = $1",
    )
    .bind(document)
    .fetch_one(&app.pool)
    .await
    .expect("the change");

    assert_eq!(outcome.as_deref(), Some("APPLIED"));
    assert!(resolved);

    // And the record is editable again.
    let edited = app
        .put(
            &format!("/api/v1/master-data/parties/{supplier}"),
            Some(&token),
            json!({ "description": "corrected afterwards" }),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
}

// ---------------------------------------------------------------------------
// AC4 — a rejected change leaves the record untouched, and is on its history
// ---------------------------------------------------------------------------

/// **Back is not always `DRAFT`.** An active supplier whose change is refused is
/// still an active supplier, which is what `previous_record_status` is for.
#[tokio::test]
async fn a_rejected_change_leaves_an_active_record_active_and_unchanged() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-reject-reviewer").await;

    let workflow = publish_workflow(
        &app,
        &token,
        approval_workflow("wf_mdm_reject", reviewer.id),
    )
    .await;
    let type_id = governed_type(&app, &token, "MDM_REJECT", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-REJECT-1").await;
    activate(&app, &token, supplier).await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-REFUSED" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    decide(&app, &reviewer, document, "REJECT").await;

    let (external, status): (Option<String>, String) =
        sqlx::query_as("SELECT external_id, record_status FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");

    assert!(external.is_none(), "a refused change writes nothing");
    assert_eq!(
        status, "ACTIVE",
        "and the record goes back where it was, not to DRAFT"
    );

    // AC4: the attempt is on the record's own history, refusal included.
    let attempts = app
        .get(
            &format!("/api/v1/master-data/parties/{supplier}/change-requests"),
            Some(&token),
        )
        .await;

    assert_eq!(attempts.body["data"][0]["outcome"], "REFUSED");
    assert_eq!(attempts.body["data"][0]["previousRecordStatus"], "ACTIVE");
}

/// A rejected change over a `DRAFT` record puts it back to `DRAFT`, which is the
/// other half of the same rule.
#[tokio::test]
async fn a_rejected_change_over_a_draft_record_leaves_it_draft() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-draft-reviewer").await;

    let workflow =
        publish_workflow(&app, &token, approval_workflow("wf_mdm_draft", reviewer.id)).await;
    let type_id = governed_type(&app, &token, "MDM_DRAFT", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-DRAFT-1").await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-DRAFT" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    decide(&app, &reviewer, document, "REJECT").await;

    assert_eq!(record_status(&app, supplier).await, "DRAFT");
}

// ---------------------------------------------------------------------------
// AC3, AC6 — configuration, and what an ordinary document does
// ---------------------------------------------------------------------------

/// **An ordinary document is untouched by any of this** (AC6's observable half):
/// a type that governs nothing raises no change, and the same engine path runs.
#[tokio::test]
async fn an_ordinary_document_raises_no_change() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-plain-reviewer").await;

    let workflow =
        publish_workflow(&app, &token, approval_workflow("wf_mdm_plain", reviewer.id)).await;
    let type_id = governed_type(&app, &token, "MDM_PLAIN", workflow, None).await;
    let supplier = party(&app, &token, "MDM-PLAIN-1").await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-IGNORED" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    assert_eq!(
        record_status(&app, supplier).await,
        "DRAFT",
        "a document that governs nothing parks nothing"
    );

    decide(&app, &reviewer, document, "APPROVE").await;

    let external: Option<String> =
        sqlx::query_scalar("SELECT external_id FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");

    assert!(
        external.is_none(),
        "approving an ordinary document writes nothing to any record"
    );

    let changes: i64 = sqlx::query_scalar("SELECT count(*) FROM mdm_change_requests")
        .fetch_one(&app.pool)
        .await
        .expect("a count");

    assert_eq!(changes, 0);
}

/// **A type that governs an entity nothing can route to is refused at save**
/// (AC3), rather than producing documents that quietly govern nothing.
#[tokio::test]
async fn a_type_naming_an_ungovernable_entity_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let refused = app
        .post(
            "/api/v1/document-types",
            Some(&token),
            json!({
                "typeCode": "MDM_BAD_ENTITY",
                "name": "MDM_BAD_ENTITY",
                "targetEntityType": "SUPPLIER",
            }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    assert_eq!(
        refused.body["error"]["details"][0]["code"],
        "ENTITY_NOT_GOVERNABLE"
    );
}

/// A governed type whose document names no record is refused **at submit**: a
/// change with nothing to change would be approved by somebody and apply to
/// nothing.
#[tokio::test]
async fn a_governed_document_that_names_no_record_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-unlinked-reviewer").await;

    let workflow = publish_workflow(
        &app,
        &token,
        approval_workflow("wf_mdm_unlinked", reviewer.id),
    )
    .await;
    let type_id = governed_type(&app, &token, "MDM_UNLINKED", workflow, Some("PARTY")).await;

    let created = app
        .post(
            "/api/v1/documents",
            Some(&token),
            json!({
                "documentTypeId": type_id,
                "title": "A change to nothing",
                "formData": { "externalId": "SUP-NOWHERE" },
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let refused = submit(&app, &token, id_of(&created.body["data"])).await;

    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
}

// ---------------------------------------------------------------------------
// AC7 — a parked record is not deleted, and its approval is not stranded
// ---------------------------------------------------------------------------

/// A facility, for the delete guard's second half.
async fn facility(app: &TestApp, token: &str, code: &str) -> Uuid {
    let created = app
        .post(
            "/api/v1/master-data/facilities",
            Some(token),
            json!({
                "facilityId": code,
                "name": format!("{code} Works"),
                "facilityTypeId": "BUILDING",
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

/// **The delete is refused for the same reason the edit is** (**D-60**).
///
/// `update_party` has refused a parked record since [#255]; `delete_party` did
/// not, and the cost was not a lost edit. The record went, the change document
/// stayed, and `settle`'s `move_record_status_in` — which carries
/// `deleted_at IS NULL` and runs on the reject branch as well as the approve
/// one — then found nothing, so **both decisions answered 500 for ever** and
/// the instance stayed `RUNNING` with its task `ASSIGNED`.
///
/// That is [#278](https://github.com/sujanto-gaws/kelir/issues/278) one module
/// over: *a discard cannot strand a live approval*, restated about a record
/// rather than a document. Found by the Sprint 13 independent pass, finding 1.
#[tokio::test]
async fn a_parked_record_is_not_deleted_while_its_change_awaits_approval() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-delete-reviewer").await;

    let workflow = publish_workflow(
        &app,
        &token,
        approval_workflow("wf_mdm_delete", reviewer.id),
    )
    .await;
    let type_id = governed_type(&app, &token, "MDM_DELETE", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-DELETE-1").await;
    activate(&app, &token, supplier).await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-9100", "description": "raised, then deleted" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");

    let deleted = app
        .delete(
            &format!("/api/v1/master-data/parties/{supplier}"),
            Some(&token),
        )
        .await;

    assert_eq!(
        deleted.status,
        StatusCode::CONFLICT,
        "a record awaiting approval is not deleted: {}",
        deleted.body
    );

    // The record is still there and still parked — the refusal changed nothing.
    let alive: bool =
        sqlx::query_scalar("SELECT deleted_at IS NULL FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");
    assert!(alive, "a refused delete leaves the record alone");
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");
}

/// **And the approval still completes**, which is the half that says the defect
/// is gone rather than merely refused: the point of the guard is that nobody is
/// left holding a task no decision can close.
#[tokio::test]
async fn an_approval_still_settles_after_a_delete_was_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-strand-reviewer").await;

    let workflow = publish_workflow(
        &app,
        &token,
        approval_workflow("wf_mdm_strand", reviewer.id),
    )
    .await;
    let type_id = governed_type(&app, &token, "MDM_STRAND", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-STRAND-1").await;
    activate(&app, &token, supplier).await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-9101", "description": "survives a delete attempt" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let deleted = app
        .delete(
            &format!("/api/v1/master-data/parties/{supplier}"),
            Some(&token),
        )
        .await;
    assert_eq!(deleted.status, StatusCode::CONFLICT, "{}", deleted.body);

    // `decide` asserts a 200, which is the assertion: before the guard this was
    // a 500, and so was the REJECT that a caller would have tried next.
    decide(&app, &reviewer, document, "APPROVE").await;

    let (external, status): (Option<String>, String) =
        sqlx::query_as("SELECT external_id, record_status FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");

    assert_eq!(external.as_deref(), Some("SUP-9101"));
    assert_eq!(status, "ACTIVE");

    // And the record is deletable once nothing is waiting on it.
    let now = app
        .delete(
            &format!("/api/v1/master-data/parties/{supplier}"),
            Some(&token),
        )
        .await;
    assert_eq!(
        now.status,
        StatusCode::NO_CONTENT,
        "the guard refuses a parked record, not every record: {}",
        now.body
    );
}

/// The same rule on the other governed entity, which has its own delete path
/// and its own lock order.
#[tokio::test]
async fn a_parked_facility_is_not_deleted_either() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-facility-reviewer").await;

    let workflow =
        publish_workflow(&app, &token, approval_workflow("wf_mdm_fac", reviewer.id)).await;
    let type_id = governed_type(&app, &token, "MDM_FAC", workflow, Some("FACILITY")).await;
    let site = facility(&app, &token, "MDM-FAC-1").await;

    let document = change_document_for(
        &app,
        &token,
        type_id,
        "FACILITY",
        site,
        json!({ "name": "MDM-FAC-1 Works, renamed" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let deleted = app
        .delete(
            &format!("/api/v1/master-data/facilities/{site}"),
            Some(&token),
        )
        .await;

    assert_eq!(
        deleted.status,
        StatusCode::CONFLICT,
        "a facility awaiting approval is not deleted: {}",
        deleted.body
    );

    let alive: bool =
        sqlx::query_scalar("SELECT deleted_at IS NULL FROM mdm_facilities WHERE id = $1")
            .bind(site)
            .fetch_one(&app.pool)
            .await
            .expect("the facility");
    assert!(alive);
}

// ---------------------------------------------------------------------------
// #322 — the record moved since its change parked it
// ---------------------------------------------------------------------------

/// Moves a record out of `PENDING_APPROVAL` **behind the product's back**.
///
/// # Why the statement and not an endpoint
///
/// There is no route into this state, and that is the point rather than a
/// weakness in the test. `/transition` refuses a parked record (the record
/// status module's header says parking is a process's move and not a person's),
/// the direct write refuses it ([#255] AC1), and the delete refuses it
/// (**D-60**). **D-60 closed the last route the product had and did not close
/// the class** — `settle`'s own comment names *somebody moved it by another
/// route* as what it guards against, and a later release, a plugin or an
/// operator at a `psql` prompt is that somebody.
///
/// So this reaches the branch the way the branch is actually reached. A test
/// that could only get here through a route the product still has would be
/// asserting about a defect somebody had already closed.
///
/// [#255]: https://github.com/sujanto-gaws/kelir/issues/255
async fn move_the_record_behind_the_products_back(app: &TestApp, supplier: Uuid, to: &str) {
    let moved = sqlx::query("UPDATE mdm_parties SET record_status = $2 WHERE id = $1")
        .bind(supplier)
        .bind(to)
        .execute(&app.pool)
        .await
        .expect("the out-of-band move");

    assert_eq!(moved.rows_affected(), 1, "the record to be moved exists");
}

/// **An approval is refused by name, not by 500** ([#322]).
///
/// The record is not where its change parked it, so the change cannot be
/// applied. Before this issue `settle` answered `AppError::Internal` and the
/// approver was told `INTERNAL_ERROR`: true, unhelpful, and indistinguishable
/// from the product having fallen over.
///
/// **The refusal names the state**, which is the acceptance criterion — an
/// approver told *this record is at ACTIVE rather than PENDING_APPROVAL* can go
/// and look at the record; one told *an unexpected error occurred* cannot.
///
/// **And nothing is written**, because the decision runs in one transaction:
/// the refusal rolls the document's status back alongside the change. An
/// approval that half-happened would be worse than the 500.
///
/// **The mutation:** `moved_on`'s `if approved { return Err(…) }` replaced by
/// the `AppError::Internal` this issue removed — the assertion on 409 goes red
/// against a 500. Seen red that way, 2026-09-06.
///
/// [#322]: https://github.com/sujanto-gaws/kelir/issues/322
#[tokio::test]
async fn an_approval_is_refused_by_name_when_the_record_moved_since_it_parked() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-moved-reviewer").await;

    let workflow =
        publish_workflow(&app, &token, approval_workflow("wf_mdm_moved", reviewer.id)).await;
    let type_id = governed_type(&app, &token, "MDM_MOVED", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-MOVED-1").await;
    activate(&app, &token, supplier).await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-9201", "description": "raised before the record moved" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");

    move_the_record_behind_the_products_back(&app, supplier, "ACTIVE").await;

    let refused = decision(&app, &reviewer, document, "APPROVE").await;

    assert_eq!(
        refused.status,
        StatusCode::CONFLICT,
        "an approval over a record that moved answered something other than a refusal: {}",
        refused.body
    );
    assert_eq!(refused.body["error"]["code"], "CONFLICT");

    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message")
        .to_owned();

    assert!(
        message.contains("ACTIVE"),
        "the refusal does not name the state the record is in: {message}"
    );
    assert!(
        message.contains("PENDING_APPROVAL"),
        "the refusal does not name the state the change expected: {message}"
    );

    // **Nothing was written by the attempt.** The change is not applied, the
    // document did not become APPROVED, and the change request is still open —
    // one transaction, rolled back whole.
    let (external, status): (Option<String>, String) =
        sqlx::query_as("SELECT external_id, record_status FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");

    assert_ne!(
        external.as_deref(),
        Some("SUP-9201"),
        "a refused approval wrote the change anyway"
    );
    assert_eq!(status, "ACTIVE", "a refused approval moved the record");

    let document_status: String = sqlx::query_scalar("SELECT status FROM documents WHERE id = $1")
        .bind(document)
        .fetch_one(&app.pool)
        .await
        .expect("the document");
    assert_ne!(
        document_status, "APPROVED",
        "the document was approved while its change was refused"
    );

    let open_change: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mdm_change_requests WHERE document_id = $1 AND resolved_at IS NULL",
    )
    .bind(document)
    .fetch_one(&app.pool)
    .await
    .expect("the change request");
    assert_eq!(
        open_change, 1,
        "the change request was resolved by a refusal"
    );
}

/// **And the rejection closes it**, which is the half a clean refusal alone
/// would fail ([#322] AC2).
///
/// # The asymmetry is the acceptance criterion
///
/// *The decision either refuses cleanly or completes. It does not leave a task
/// that no decision can close.* If a rejection refused for the same reason an
/// approval does, every decision on this task would refuse — the 500's own
/// failure wearing a 409, and an approver holding a task with no way out of it.
///
/// **A rejection has nothing to write and nothing to put back**, so it can
/// complete honestly: the attempt is recorded `REFUSED`, the record is left
/// exactly where whoever moved it put it, and the process ends.
///
/// **This runs the refusal first**, because the sequence is the property: the
/// approver tries to approve, is told why they cannot, and rejects. A test that
/// only rejected would not show that the first decision left the task open.
///
/// **The mutation:** `moved_on`'s `if approved` guard widened to refuse both
/// ways — the REJECT below answers 409 and the task stays open, which is the
/// defect this criterion names. Seen red that way, 2026-09-06.
///
/// [#322]: https://github.com/sujanto-gaws/kelir/issues/322
#[tokio::test]
async fn a_rejection_closes_the_task_the_refused_approval_left_open() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-wayout-reviewer").await;

    let workflow = publish_workflow(
        &app,
        &token,
        approval_workflow("wf_mdm_wayout", reviewer.id),
    )
    .await;
    let type_id = governed_type(&app, &token, "MDM_WAYOUT", workflow, Some("PARTY")).await;
    let supplier = party(&app, &token, "MDM-WAYOUT-1").await;
    activate(&app, &token, supplier).await;

    let document = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "externalId": "SUP-9202", "description": "the record moves under this" }),
    )
    .await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    move_the_record_behind_the_products_back(&app, supplier, "SUSPENDED").await;

    let refused = decision(&app, &reviewer, document, "APPROVE").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);

    assert!(
        open_task(&app, document).await.is_some(),
        "the refused approval closed the task it refused"
    );

    // **The way out, and it is the one the refusal's message names.**
    let rejected = decision(&app, &reviewer, document, "REJECT").await;
    assert_eq!(
        rejected.status,
        StatusCode::OK,
        "no decision can close this task, which is the defect the 500 produced: {}",
        rejected.body
    );

    assert!(
        open_task(&app, document).await.is_none(),
        "the rejection left the task open"
    );

    // The attempt is recorded as what it was, and the record is left where it
    // was moved to rather than put back to a status two moves ago.
    let (outcome, resolved): (Option<String>, bool) = sqlx::query_as(
        "SELECT outcome, resolved_at IS NOT NULL FROM mdm_change_requests WHERE document_id = $1",
    )
    .bind(document)
    .fetch_one(&app.pool)
    .await
    .expect("the change request");

    assert!(
        resolved,
        "the change request is still open after a rejection"
    );
    assert_eq!(outcome.as_deref(), Some("REFUSED"));

    let (external, status): (Option<String>, String) =
        sqlx::query_as("SELECT external_id, record_status FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the record");

    assert_ne!(
        external.as_deref(),
        Some("SUP-9202"),
        "a rejection wrote the change"
    );
    assert_eq!(
        status, "SUSPENDED",
        "the rejection put the record back to where the change had parked it from, overwriting a \
         status somebody else had set"
    );

    // And the trail (#1002): the refused approval wrote no row, and the
    // rejection's names the status the record was found at.
    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows)[2..],
        [
            "Party.ChangeRequested CHANGE_REQUEST",
            "Party.ChangeRejected REJECT"
        ]
    );
    assert_eq!(rows[2]["oldValue"], json!({ "recordStatusId": "ACTIVE" }));
    assert_eq!(rows[3]["actorUserId"], json!(reviewer.id));
    assert_eq!(rows[3]["oldValue"], Value::Null);
    let reason = rows[3]["reason"].as_str().expect("a reason");
    assert!(
        reason.contains("ended REJECTED") && reason.contains("SUSPENDED"),
        "{reason}"
    );
}

// ---------------------------------------------------------------------------
// #1002 — the raise and the settle are audited on the record
// ---------------------------------------------------------------------------

/// The record's trail, oldest first, read back through `GET /api/v1/audit`
/// (FR-AUD-004) as the administrator, who may read the record's values.
async fn trail(app: &TestApp, token: &str, object_type: &str, id: Uuid) -> Vec<Value> {
    let read = app
        .get(
            &format!("/api/v1/audit?objectType={object_type}&objectId={id}"),
            Some(token),
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);

    let mut rows = read.body["data"].as_array().expect("a page").clone();
    rows.sort_by_key(|row| {
        let at = row["occurredAt"].as_str().expect("a time");
        at.parse::<chrono::DateTime<chrono::Utc>>()
            .expect("RFC 3339")
    });
    rows
}

fn events(rows: &[Value]) -> Vec<String> {
    rows.iter()
        .map(|row| format!("{} {}", row["eventType"], row["action"]).replace('"', ""))
        .collect()
}

/// A party change raised through `workflow`, submitted by the administrator.
async fn raised(app: &TestApp, token: &str, code: &str, workflow: Value) -> (Uuid, Uuid) {
    let workflow = publish_workflow(app, token, workflow).await;
    let type_id = governed_type(app, token, code, workflow, Some("PARTY")).await;
    let supplier = party(app, token, &code.replace('_', "-")).await;
    let form_data = json!({ "externalId": "SUP-1002", "description": "audited" });
    let document = change_document(app, token, type_id, supplier, form_data).await;
    let submitted = submit(app, token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    (supplier, document)
}

/// **The raise is audited on the party, and the approval with the stored
/// values before and after** ([#1002]): "before" is the record parked at
/// `PENDING_APPROVAL`, and only the fields that moved are on either side.
///
/// [#1002]: https://github.com/sujanto-gaws/kelir/issues/1002
#[tokio::test]
async fn a_governed_change_is_audited_on_the_party_when_raised_and_approved() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-audit-approver").await;
    let workflow = approval_workflow("wf_mdm_audit_approve", reviewer.id);
    let (supplier, document) = raised(&app, &token, "MDM_AUDIT_APPROVE", workflow).await;

    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows),
        [
            "Party.Created CREATE",
            "Party.ChangeRequested CHANGE_REQUEST"
        ]
    );
    let administrator: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(common::ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");
    assert_eq!(rows[1]["actorUserId"], json!(administrator));
    assert_eq!(rows[1]["oldValue"], json!({ "recordStatusId": "DRAFT" }));
    assert_eq!(
        rows[1]["newValue"],
        json!({ "recordStatusId": "PENDING_APPROVAL" })
    );

    decide(&app, &reviewer, document, "APPROVE").await;

    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows)[2..],
        ["Party.ChangeApproved APPROVE"],
        "one settle row, and no update row"
    );
    assert_eq!(rows[2]["actorUserId"], json!(reviewer.id));
    assert_eq!(rows[2]["reason"], Value::Null);
    assert_eq!(
        rows[2]["oldValue"],
        json!({ "externalId": null, "description": null, "recordStatusId": "PENDING_APPROVAL" })
    );
    assert_eq!(
        rows[2]["newValue"],
        json!({ "externalId": "SUP-1002", "description": "audited", "recordStatusId": "ACTIVE" })
    );
}

/// **A rejection is audited with its reason and the status it put back**
/// ([#1002], [#1060]): no field of the change was written, and the record's
/// status went from `PENDING_APPROVAL` back to `DRAFT`, where the change
/// parked it from. The row's values are that move, as stored.
///
/// **Seen red on `main`** (6b60454) for #1060: both halves null.
///
/// [#1002]: https://github.com/sujanto-gaws/kelir/issues/1002
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
#[tokio::test]
async fn a_rejected_governed_change_is_audited_with_its_reason_and_the_status_it_restored() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-audit-rejecter").await;
    let workflow = approval_workflow("wf_mdm_audit_reject", reviewer.id);
    let (supplier, document) = raised(&app, &token, "MDM_AUDIT_REJECT", workflow).await;

    decide(&app, &reviewer, document, "REJECT").await;

    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows)[1..],
        [
            "Party.ChangeRequested CHANGE_REQUEST",
            "Party.ChangeRejected REJECT"
        ],
        "one settle row, and no update row"
    );
    assert_eq!(rows[2]["actorUserId"], json!(reviewer.id));
    restored(&rows[2], "PENDING_APPROVAL", "DRAFT");
    assert_eq!(record_status(&app, supplier).await, "DRAFT", "as stored");
    assert_eq!(rows[2]["valuesWithheld"], false, "nothing was withheld");
    let reason = rows[2]["reason"].as_str().expect("a reason");
    assert!(
        reason.contains("ended REJECTED") && reason.contains(&document.to_string()),
        "the reason names the document and how it ended: {reason}"
    );
}

/// **The same events on a facility** ([#1002]).
///
/// [#1002]: https://github.com/sujanto-gaws/kelir/issues/1002
#[tokio::test]
async fn a_governed_change_is_audited_on_the_facility_too() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-audit-facility").await;
    let workflow = approval_workflow("wf_mdm_audit_fac", reviewer.id);
    let workflow = publish_workflow(&app, &token, workflow).await;
    let type_id = governed_type(&app, &token, "MDM_AUDIT_FAC", workflow, Some("FACILITY")).await;
    let site = facility(&app, &token, "MDM-AUDIT-FAC").await;
    let form_data = json!({ "name": "Renamed" });
    let document = change_document_for(&app, &token, type_id, "FACILITY", site, form_data).await;
    assert_eq!(submit(&app, &token, document).await.status, StatusCode::OK);

    decide(&app, &reviewer, document, "APPROVE").await;

    let rows = trail(&app, &token, "FACILITY", site).await;
    assert_eq!(
        events(&rows)[1..],
        [
            "Facility.ChangeRequested CHANGE_REQUEST",
            "Facility.ChangeApproved APPROVE"
        ]
    );
    assert_eq!(
        rows[1]["actorUserId"], rows[0]["actorUserId"],
        "the submitter"
    );
    assert_eq!(rows[2]["actorUserId"], json!(reviewer.id), "the approver");
    assert_eq!(
        rows[2]["oldValue"],
        json!({ "name": "MDM-AUDIT-FAC Works", "recordStatusId": "PENDING_APPROVAL" })
    );
    assert_eq!(
        rows[2]["newValue"],
        json!({ "name": "Renamed", "recordStatusId": "ACTIVE" })
    );
}

/// **A change already settled is not audited twice** ([#1002]). The document
/// is `APPROVED` at this workflow's second state and `COMPLETED` at its last,
/// and both settle: the first applies the change, the second finds it settled.
///
/// [#1002]: https://github.com/sujanto-gaws/kelir/issues/1002
#[tokio::test]
async fn a_change_already_settled_is_not_audited_twice() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-audit-twice").await;
    let mut workflow = approval_workflow("wf_mdm_audit_twice", reviewer.id);
    let mut confirm = workflow["states"][0].clone();
    confirm["code"] = json!("CONFIRM");
    confirm["mapsToDocumentStatus"] = json!("APPROVED");
    confirm["task"]["taskDefinitionKey"] = json!("confirm");
    workflow["states"]
        .as_array_mut()
        .expect("states")
        .push(confirm);
    let mut onwards = workflow["transitions"][0].clone();
    workflow["transitions"][0]["to"] = json!("CONFIRM");
    onwards["from"] = json!("CONFIRM");
    workflow["transitions"]
        .as_array_mut()
        .expect("transitions")
        .push(onwards);
    let (supplier, document) = raised(&app, &token, "MDM_AUDIT_TWICE", workflow).await;

    decide(&app, &reviewer, document, "APPROVE").await;
    assert_eq!(record_status(&app, supplier).await, "ACTIVE", "settled");
    decide(&app, &reviewer, document, "APPROVE").await;
    assert!(
        open_task(&app, document).await.is_none(),
        "the process ended"
    );

    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows)[1..],
        [
            "Party.ChangeRequested CHANGE_REQUEST",
            "Party.ChangeApproved APPROVE"
        ],
        "the second settle found the change settled and wrote nothing"
    );
}

/// **A withdrawn change is audited as withdrawn** ([#1002]; the product owner,
/// 2026-11-24): a document ending `CANCELLED` writes `ChangeWithdrawn`, with
/// its end state as the reason, not `ChangeRejected`. Its values are the
/// status it put back, `PENDING_APPROVAL` to `DRAFT` ([#1060]).
///
/// **Seen red on `main`** (6b60454) for #1060: both halves null.
///
/// [#1002]: https://github.com/sujanto-gaws/kelir/issues/1002
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
#[tokio::test]
async fn a_cancelled_change_is_audited_as_withdrawn() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-audit-withdrawn").await;
    let mut workflow = approval_workflow("wf_mdm_audit_withdrawn", reviewer.id);
    workflow["states"][2]["mapsToDocumentStatus"] = json!("CANCELLED");
    let (supplier, document) = raised(&app, &token, "MDM_AUDIT_WITHDRAWN", workflow).await;

    decide(&app, &reviewer, document, "REJECT").await;

    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows)[1..],
        [
            "Party.ChangeRequested CHANGE_REQUEST",
            "Party.ChangeWithdrawn CANCEL"
        ]
    );
    restored(&rows[2], "PENDING_APPROVAL", "DRAFT");
    assert_eq!(record_status(&app, supplier).await, "DRAFT", "as stored");
    let reason = rows[2]["reason"].as_str().expect("a reason");
    assert!(reason.contains("ended CANCELLED"), "{reason}");
}

/// A refusal's row carries the status move it made, `from` and then `to`
/// ([#1060]).
///
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
fn restored(row: &Value, from: &str, to: &str) {
    assert_eq!(
        (&row["oldValue"], &row["newValue"]),
        (
            &json!({ "recordStatusId": from }),
            &json!({ "recordStatusId": to })
        ),
        "{row}"
    );
}

/// **A facility's refusals carry the status they put back too** ([#1060]):
/// rejected from `DRAFT`, and withdrawn from `ACTIVE`, each row's
/// `newValue` being the status the facility is stored at after the settle.
///
/// **Seen red on `main`** (6b60454): both halves null on both rows.
///
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
#[tokio::test]
async fn a_facilitys_refused_changes_are_audited_with_the_status_they_restored() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-audit-fac-refused").await;

    for (code, ends, from, event) in [
        (
            "MDM_FAC_REJECT",
            "REJECTED",
            "DRAFT",
            "Facility.ChangeRejected",
        ),
        (
            "MDM_FAC_WITHDRAW",
            "CANCELLED",
            "ACTIVE",
            "Facility.ChangeWithdrawn",
        ),
    ] {
        let mut workflow = approval_workflow(&format!("wf_{}", code.to_lowercase()), reviewer.id);
        workflow["states"][2]["mapsToDocumentStatus"] = json!(ends);
        let workflow = publish_workflow(&app, &token, workflow).await;
        let type_id = governed_type(&app, &token, code, workflow, Some("FACILITY")).await;
        let site = facility(&app, &token, &code.replace('_', "-")).await;
        if from == "ACTIVE" {
            let moved = app
                .post(
                    &format!("/api/v1/master-data/facilities/{site}/transition"),
                    Some(&token),
                    json!({ "recordStatusId": "ACTIVE" }),
                )
                .await;
            assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
        }
        let form_data = json!({ "name": "Renamed" });
        let document =
            change_document_for(&app, &token, type_id, "FACILITY", site, form_data).await;
        assert_eq!(submit(&app, &token, document).await.status, StatusCode::OK);

        decide(&app, &reviewer, document, "REJECT").await;

        let rows = trail(&app, &token, "FACILITY", site).await;
        let row = rows.last().expect("the refusal's row");
        assert_eq!(row["eventType"], event, "{row}");
        restored(row, "PENDING_APPROVAL", from);
        let stored: String =
            sqlx::query_scalar("SELECT record_status FROM mdm_facilities WHERE id = $1")
                .bind(site)
                .fetch_one(&app.pool)
                .await
                .expect("the facility");
        assert_eq!(row["newValue"]["recordStatusId"], stored.as_str(), "{code}");
    }
}

/// **A settle the submit itself reaches is audited** ([#1002]): this workflow
/// starts at a service task whose `AUTO` step ends it, so the change is raised
/// and approved in the submit's transaction, through the engine's loop.
///
/// [#1002]: https://github.com/sujanto-gaws/kelir/issues/1002
#[tokio::test]
async fn a_change_settled_inside_the_submit_is_audited() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-audit-auto").await;
    let assignee = json!({ "assigneeType": "USER", "userId": reviewer.id.to_string() });
    let workflow = json!({
        "workflowKey": "wf_mdm_audit_auto", "version": "1.0.0", "name": "Stamped",
        "initialState": "STAMP",
        "states": [
            { "code": "STAMP", "name": "Stamp", "mapsToDocumentStatus": "IN_REVIEW",
              "task": { "taskDefinitionKey": "stamp", "taskName": "Stamp",
                        "taskType": "SERVICE_TASK", "assignment": assignee } },
            { "code": "DONE", "name": "Done", "mapsToDocumentStatus": "COMPLETED", "isFinal": true }
        ],
        "transitions": [ { "from": "STAMP", "to": "DONE", "action": "AUTO", "guards": [] } ]
    });
    let (supplier, _) = raised(&app, &token, "MDM_AUDIT_AUTO", workflow).await;

    assert_eq!(
        record_status(&app, supplier).await,
        "ACTIVE",
        "settled in the submit"
    );
    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows)[1..],
        [
            "Party.ChangeRequested CHANGE_REQUEST",
            "Party.ChangeApproved APPROVE"
        ]
    );
}

// ---------------------------------------------------------------------------
// #1045 — a blank `description` or `externalId` is absent, on both sides
// ---------------------------------------------------------------------------

/// The three blank spellings #1045 names: empty, whitespace, and a lone
/// U+200B, which `str::trim` keeps and `utils::text::non_blank` does not.
const BLANKS: [&str; 3] = ["", "   ", "\u{200B}"];

/// Each field a blank is absent in, with a visible other beside it.
const BLANK_FIELDS: [(&str, &str); 2] =
    [("description", "externalId"), ("externalId", "description")];

/// A party with `description` and `externalId` stored, and a type governing
/// it through `reviewer`'s approval.
async fn described(app: &TestApp, token: &str, code: &str, reviewer: Uuid) -> (Uuid, Uuid) {
    let key = format!("wf_{}", code.to_lowercase());
    let workflow = publish_workflow(app, token, approval_workflow(&key, reviewer)).await;
    let type_id = governed_type(app, token, code, workflow, Some("PARTY")).await;
    let supplier = party(app, token, &code.replace('_', "-")).await;
    let stored = app
        .put(
            &format!("/api/v1/master-data/parties/{supplier}"),
            Some(token),
            json!({ "description": "Kept", "externalId": "EXT-KEPT" }),
        )
        .await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    (type_id, supplier)
}

/// The party's stored `description` and `externalId`, by their API names.
async fn stored_fields(app: &TestApp, supplier: Uuid) -> Value {
    let (description, external_id): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT description, external_id FROM mdm_parties WHERE id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the party");
    json!({ "description": description, "externalId": external_id })
}

/// **A blank beside another field leaves the stored value** ([#1045] criteria
/// 1 and 6): the other field is applied, the blank one keeps what was stored,
/// and `ChangeApproved` names no move of it. Each blank spelling, on each of
/// `description` and `externalId`.
///
/// **Seen red on main**: the approval wrote the blank over the stored value.
///
/// [#1045]: https://github.com/sujanto-gaws/kelir/issues/1045
#[tokio::test]
async fn a_blank_beside_another_field_leaves_the_stored_value() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-blank-beside").await;
    let (type_id, supplier) = described(&app, &token, "MDM_BLANK_BESIDE", reviewer.id).await;

    for (blank_field, other) in BLANK_FIELDS {
        for (round, blank) in BLANKS.into_iter().enumerate() {
            let kept = stored_fields(&app, supplier).await[blank_field].clone();
            let visible = format!("{other}-{round}");
            let form_data = json!({ blank_field: blank, other: visible });
            let document = change_document(&app, &token, type_id, supplier, form_data).await;
            let submitted = submit(&app, &token, document).await;
            assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
            decide(&app, &reviewer, document, "APPROVE").await;

            let stored = stored_fields(&app, supplier).await;
            assert_eq!(stored[blank_field], kept, "{blank_field} = {blank:?}");
            assert_eq!(stored[other], visible.as_str(), "{blank_field} = {blank:?}");

            let rows = trail(&app, &token, "PARTY", supplier).await;
            let approved = rows.last().expect("the approval's row");
            assert_eq!(approved["eventType"], "Party.ChangeApproved");
            assert!(
                approved["newValue"].get(blank_field).is_none()
                    && approved["oldValue"].get(blank_field).is_none(),
                "{blank_field} = {blank:?} moved in the approval: {approved}"
            );
        }
    }
}

/// **A change of only a blank is refused when it is raised** ([#1045]
/// criteria 2 and 6): 422 `CHANGE_EMPTY`, and the submit rolls back whole —
/// the document stays `DRAFT`, the record is not parked, and no change or
/// audit row is written.
///
/// **Seen red on main**: the submit answered 200 and parked the record.
///
/// [#1045]: https://github.com/sujanto-gaws/kelir/issues/1045
#[tokio::test]
async fn a_change_of_only_a_blank_is_refused_when_raised() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-blank-alone").await;
    let (type_id, supplier) = described(&app, &token, "MDM_BLANK_ALONE", reviewer.id).await;

    for (blank_field, _) in BLANK_FIELDS {
        for blank in BLANKS {
            let form_data = json!({ blank_field: blank });
            let document = change_document(&app, &token, type_id, supplier, form_data).await;
            let refused = submit(&app, &token, document).await;
            refused.assert_refused_at("formData", "CHANGE_EMPTY");

            let status: String = sqlx::query_scalar("SELECT status FROM documents WHERE id = $1")
                .bind(document)
                .fetch_one(&app.pool)
                .await
                .expect("the document");
            assert_eq!(status, "DRAFT", "{blank_field} = {blank:?}");
        }
    }

    assert_eq!(record_status(&app, supplier).await, "DRAFT", "not parked");
    let changes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mdm_change_requests WHERE entity_id = $1")
            .bind(supplier)
            .fetch_one(&app.pool)
            .await
            .expect("the change rows");
    assert_eq!(changes, 0, "no change row");
    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows),
        ["Party.Created CREATE", "Party.Updated UPDATE"],
        "no audit row from a refused raise"
    );
}

/// **Visible text is stored trimmed** ([#1045] criteria 3 and 6), and an
/// invisible character at its edge is kept, as `non_blank` keeps it.
///
/// **Seen red on main**: `"  new text  "` was stored as sent.
///
/// [#1045]: https://github.com/sujanto-gaws/kelir/issues/1045
#[tokio::test]
async fn a_visible_governed_value_is_stored_trimmed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-blank-trim").await;
    let (type_id, supplier) = described(&app, &token, "MDM_BLANK_TRIM", reviewer.id).await;

    let form_data = json!({ "description": "  new text  ", "externalId": " \u{200B}EXT-EDGE " });
    let document = change_document(&app, &token, type_id, supplier, form_data.clone()).await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    decide(&app, &reviewer, document, "APPROVE").await;

    assert_eq!(
        stored_fields(&app, supplier).await,
        json!({ "description": "new text", "externalId": "\u{200B}EXT-EDGE" })
    );
    // Criterion 8: the document is not rewritten; the approver saw it as sent.
    let stored: Value = sqlx::query_scalar("SELECT form_data_json FROM documents WHERE id = $1")
        .bind(document)
        .fetch_one(&app.pool)
        .await
        .expect("the document");
    assert_eq!(stored, form_data);
}

/// **A blank-only change raised before the fix answers 409 at approval, and
/// its rejection completes** ([#1045] criterion 7, the product owner's ruling
/// of 2026-12-10). The document is put in that state behind the product's
/// back, since the product no longer raises one.
///
/// **Seen red on main**: the approval answered 200 and stored the blank.
///
/// [#1045]: https://github.com/sujanto-gaws/kelir/issues/1045
#[tokio::test]
async fn an_old_blank_only_change_is_refused_at_approval_and_rejects() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-blank-old").await;
    let (type_id, supplier) = described(&app, &token, "MDM_BLANK_OLD", reviewer.id).await;

    let form_data = json!({ "description": "raised" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    let submitted = submit(&app, &token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    sqlx::query("UPDATE documents SET form_data_json = $2 WHERE id = $1")
        .bind(document)
        .bind(json!({ "description": "   " }))
        .execute(&app.pool)
        .await
        .expect("the stored blank-only change");

    let refused = decision(&app, &reviewer, document, "APPROVE").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message");
    assert!(message.contains("alter nothing"), "{message}");
    assert!(open_task(&app, document).await.is_some(), "not stranded");
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");

    decide(&app, &reviewer, document, "REJECT").await;
    assert_eq!(record_status(&app, supplier).await, "DRAFT", "put back");
    assert_eq!(stored_fields(&app, supplier).await["description"], "Kept");
    let outcome: Option<String> =
        sqlx::query_scalar("SELECT outcome FROM mdm_change_requests WHERE document_id = $1")
            .bind(document)
            .fetch_one(&app.pool)
            .await
            .expect("the change row");
    assert_eq!(outcome.as_deref(), Some("REFUSED"));
}

// ---------------------------------------------------------------------------
// #1017 — a returned governed document is resubmitted, and its change updated
// ---------------------------------------------------------------------------

/// [`approval_workflow`], with a return to the owner and the way back: the
/// returned state holds a correction task for `owner`, who may resubmit
/// through the submit endpoint or withdraw through the task (`REJECT` to a
/// state mapping `CANCELLED`, since a decision has no `CANCEL` verb).
fn returnable_approval(key: &str, reviewer: Uuid, owner: Uuid) -> Value {
    let mut workflow = approval_workflow(key, reviewer);
    let to_owner = json!({ "assigneeType": "USER", "userId": owner.to_string() });
    let by_reviewer = workflow["transitions"][0]["allowedBy"].clone();
    let states = workflow["states"].as_array_mut().expect("states");
    states.push(json!({
        "code": "RETURNED", "name": "Sent back", "mapsToDocumentStatus": "RETURNED",
        "task": { "taskDefinitionKey": "correct", "taskName": "Correct the change",
                  "assignment": to_owner } }));
    states.push(json!({
        "code": "CANCELLED", "name": "Withdrawn", "mapsToDocumentStatus": "CANCELLED",
        "isFinal": true }));
    let transitions = workflow["transitions"].as_array_mut().expect("transitions");
    transitions.push(
        json!({ "from": "REVIEW", "to": "RETURNED", "action": "RETURN",
                             "allowedBy": by_reviewer }),
    );
    transitions.push(
        json!({ "from": "RETURNED", "to": "REVIEW", "action": "RESUBMIT",
                             "allowedBy": "OWNER" }),
    );
    transitions.push(
        json!({ "from": "RETURNED", "to": "CANCELLED", "action": "REJECT",
                             "allowedBy": to_owner }),
    );
    workflow
}

/// A governed type over a party or facility whose change can be returned.
async fn returnable_type(
    app: &TestApp,
    token: &str,
    code: &str,
    reviewer: Uuid,
    entity: &str,
) -> Uuid {
    let owner: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(common::ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");
    let key = format!("wf_{}", code.to_lowercase());
    let workflow = publish_workflow(app, token, returnable_approval(&key, reviewer, owner)).await;
    governed_type(app, token, code, workflow, Some(entity)).await
}

/// Submits `document` and has `reviewer` return it.
async fn submitted_and_returned(app: &TestApp, token: &str, reviewer: &Approver, document: Uuid) {
    let submitted = submit(app, token, document).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    decide(app, reviewer, document, "RETURN").await;
    assert_eq!(document_status(app, document).await, "RETURNED");
}

async fn document_status(app: &TestApp, document: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM documents WHERE id = $1")
        .bind(document)
        .fetch_one(&app.pool)
        .await
        .expect("the document")
}

/// Edits a returned document's form.
async fn correct(app: &TestApp, token: &str, document: Uuid, form_data: Value) {
    let edited = app
        .put(
            &format!("/api/v1/documents/{document}"),
            Some(token),
            json!({ "formData": form_data }),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
}

/// A document's change rows: id, created_at, updated_at, updated_by,
/// previous_record_status and whether it is still open.
type ChangeRow = (
    Uuid,
    chrono::DateTime<chrono::Utc>,
    chrono::DateTime<chrono::Utc>,
    Option<Uuid>,
    String,
    bool,
);

async fn change_rows(app: &TestApp, document: Uuid) -> Vec<ChangeRow> {
    sqlx::query_as(
        "SELECT id, created_at, updated_at, updated_by, previous_record_status,
                resolved_at IS NULL
         FROM mdm_change_requests WHERE document_id = $1",
    )
    .bind(document)
    .fetch_all(&app.pool)
    .await
    .expect("the change rows")
}

/// **Submit, return, correct, resubmit, approve** ([#1017] criteria 1–4 and
/// 7): the resubmit answers 200 and updates the open change — one row, the
/// same `id` and `created_at`, `updated_at` and `updated_by` moved, the record
/// still parked from where it was — with no audit row of its own; another
/// document over the parked record is still refused; and the approval applies
/// the corrected form.
///
/// `updated_by` is cleared and `updated_at` set back an hour after the first
/// submit, so that a resubmit by the same caller is seen to move both.
///
/// **Seen red on main**: the resubmit answered 409, *already has a change
/// awaiting approval*.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_returned_change_is_resubmitted_and_the_correction_applied() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUBMIT", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUBMIT-1").await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;

    sqlx::query(
        "UPDATE mdm_change_requests
         SET updated_by = NULL, updated_at = updated_at - interval '1 hour'
         WHERE document_id = $1",
    )
    .bind(document)
    .execute(&app.pool)
    .await
    .expect("set the change row back");
    let raised = change_rows(&app, document).await;

    let other = change_document(
        &app,
        &token,
        type_id,
        supplier,
        json!({ "description": "C" }),
    )
    .await;
    let refused = submit(&app, &token, other).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);

    correct(&app, &token, document, json!({ "description": "B" })).await;
    let resubmitted = submit(&app, &token, document).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);
    assert_eq!(document_status(&app, document).await, "PENDING_APPROVAL");
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");

    let updated = change_rows(&app, document).await;
    assert_eq!(updated.len(), 1, "one change row");
    let ((id, created, before, ..), (now_id, now_created, after, by, previous, open)) =
        (&raised[0], &updated[0]);
    assert_eq!((now_id, now_created), (id, created), "the same change");
    assert!(after > before, "updated_at moved");
    assert!(by.is_some(), "updated_by moved");
    assert_eq!((previous.as_str(), *open), ("DRAFT", true));

    let attempts = app
        .get(
            &format!("/api/v1/master-data/parties/{supplier}/change-requests"),
            Some(&token),
        )
        .await;
    assert_eq!(attempts.status, StatusCode::OK, "{}", attempts.body);
    assert_eq!(attempts.body["data"].as_array().expect("a list").len(), 1);
    assert_eq!(
        events(&trail(&app, &token, "PARTY", supplier).await),
        [
            "Party.Created CREATE",
            "Party.ChangeRequested CHANGE_REQUEST"
        ],
        "no audit row from the resubmit"
    );

    decide(&app, &reviewer, document, "APPROVE").await;
    let rows = trail(&app, &token, "PARTY", supplier).await;
    assert_eq!(
        events(&rows)[1..],
        [
            "Party.ChangeRequested CHANGE_REQUEST",
            "Party.ChangeApproved APPROVE"
        ]
    );
    assert_eq!(rows[2]["newValue"]["description"], "B");
    assert_eq!(stored_fields(&app, supplier).await["description"], "B");
}

/// **A rejection after a resubmit puts the record back** ([#1017] criterion
/// 5): `ACTIVE` again, the change refused, one `ChangeRejected`, whose values
/// are that move, `PENDING_APPROVAL` to `ACTIVE` ([#1060]).
///
/// **Seen red on `main`** (6b60454) for #1060: both halves null.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
#[tokio::test]
async fn a_resubmitted_change_rejected_restores_the_record() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-reject").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_REJECT", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUB-REJECT").await;
    activate(&app, &token, supplier).await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;
    let resubmitted = submit(&app, &token, document).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);

    decide(&app, &reviewer, document, "REJECT").await;
    assert_eq!(record_status(&app, supplier).await, "ACTIVE");
    let outcome: Option<String> =
        sqlx::query_scalar("SELECT outcome FROM mdm_change_requests WHERE document_id = $1")
            .bind(document)
            .fetch_one(&app.pool)
            .await
            .expect("the change row");
    assert_eq!(outcome.as_deref(), Some("REFUSED"));
    let rows = trail(&app, &token, "PARTY", supplier).await;
    let rejected = events(&rows)
        .into_iter()
        .filter(|event| event.starts_with("Party.Change"))
        .collect::<Vec<_>>();
    assert_eq!(
        rejected,
        [
            "Party.ChangeRequested CHANGE_REQUEST",
            "Party.ChangeRejected REJECT"
        ]
    );
    restored(
        rows.last().expect("the rejection"),
        "PENDING_APPROVAL",
        "ACTIVE",
    );
}

/// **A resubmit re-validates the corrected form** ([#1017] criterion 6): an
/// empty change and a blank-only one each answer 422, and the whole submit
/// rolls back — the document stays `RETURNED`, the change row is unmoved, the
/// record stays parked, no audit row is written. (An unsupported field cannot
/// reach the raise here: the submit's `secure` keeps only the pinned form's
/// fields, so a stored `address` is dropped before `read_change` sees it.)
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_resubmit_re_validates_the_corrected_change() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-invalid").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_INVALID", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUB-INVALID").await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;
    let raised = change_rows(&app, document).await;
    let audited = trail(&app, &token, "PARTY", supplier).await.len();

    for (form_data, code) in [
        (json!({}), "CHANGE_EMPTY"),
        (json!({ "description": " \u{200B} " }), "CHANGE_EMPTY"),
    ] {
        correct(&app, &token, document, form_data).await;
        submit(&app, &token, document)
            .await
            .assert_refused_at("formData", code);
    }
    assert_eq!(document_status(&app, document).await, "RETURNED");
    assert_eq!(
        change_rows(&app, document).await,
        raised,
        "the change is unmoved"
    );
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");
    assert_eq!(trail(&app, &token, "PARTY", supplier).await.len(), audited);
}

/// **A resubmit whose document now links another record is refused**
/// ([#1017] criterion 8): 409, and neither record is touched.
///
/// **Seen red on main**: the resubmit answered 500, the second change row
/// meeting `uq_mdm_change_requests_document_id`.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_resubmit_re_pointed_at_another_record_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-repoint").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_REPOINT", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUB-FIRST").await;
    let elsewhere = party(&app, &token, "MDM-RESUB-OTHER").await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;
    let raised = change_rows(&app, document).await;

    let repointed = app
        .put(
            &format!("/api/v1/documents/{document}"),
            Some(&token),
            json!({ "entityType": "PARTY", "entityId": elsewhere }),
        )
        .await;
    assert_eq!(repointed.status, StatusCode::OK, "{}", repointed.body);
    let refused = submit(&app, &token, document).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);

    assert_eq!(document_status(&app, document).await, "RETURNED");
    assert_eq!(change_rows(&app, document).await, raised);
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");
    assert_eq!(record_status(&app, elsewhere).await, "DRAFT");
}

/// **A record that moved on while the document was returned refuses the
/// resubmit by name** ([#1017] criterion 9), through `moved_since_parked`.
///
/// **Seen red on main**: the resubmit answered 500.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_resubmit_over_a_record_that_moved_on_is_refused_by_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-moved").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_MOVED", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUB-MOVED").await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;
    move_the_record_behind_the_products_back(&app, supplier, "ACTIVE").await;

    let refused = submit(&app, &token, document).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message");
    assert!(message.contains("ACTIVE"), "{message}");
    assert_eq!(document_status(&app, document).await, "RETURNED");
}

/// **The facility twin** ([#1017] criterion 10): returned, corrected,
/// resubmitted and approved, with one `ChangeRequested`.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_returned_facility_change_is_resubmitted_and_applied() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-facility").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_FAC", reviewer.id, "FACILITY").await;
    let site = facility(&app, &token, "MDM-RESUB-FAC").await;
    let form_data = json!({ "name": "First name" });
    let document = change_document_for(&app, &token, type_id, "FACILITY", site, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;
    correct(&app, &token, document, json!({ "name": "Corrected name" })).await;
    let resubmitted = submit(&app, &token, document).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);

    decide(&app, &reviewer, document, "APPROVE").await;
    let name: String = sqlx::query_scalar("SELECT name FROM mdm_facilities WHERE id = $1")
        .bind(site)
        .fetch_one(&app.pool)
        .await
        .expect("the facility");
    assert_eq!(name, "Corrected name");
    assert_eq!(
        events(&trail(&app, &token, "FACILITY", site).await)[1..],
        [
            "Facility.ChangeRequested CHANGE_REQUEST",
            "Facility.ChangeApproved APPROVE"
        ]
    );
}

/// **Races, staged** ([#1017] criterion 12): a resubmit against the owner's
/// cancel while returned, and two resubmits of one document, over several
/// rounds. Each answers 200 or 409, never 500, with no deadlock, and no round
/// ends resubmitted with the record unparked.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn resubmits_racing_a_cancel_or_each_other_settle_cleanly() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-race").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_RACE", reviewer.id, "PARTY").await;
    let deadlocks = common::deadlocks_so_far(&app).await;

    for round in 0..6 {
        let supplier = party(&app, &token, &format!("MDM-RESUB-RACE-{round}")).await;
        let form_data = json!({ "description": format!("round {round}") });
        let document = change_document(&app, &token, type_id, supplier, form_data).await;
        submitted_and_returned(&app, &token, &reviewer, document).await;
        let task = open_task(&app, document)
            .await
            .expect("the correction task");

        let (first, second) = if round % 2 == 0 {
            let uri = format!("/api/v1/workflow/tasks/{task}/decision");
            let cancel = app.post(&uri, Some(&token), json!({ "action": "REJECT" }));
            tokio::join!(submit(&app, &token, document), cancel)
        } else {
            tokio::join!(
                submit(&app, &token, document),
                submit(&app, &token, document)
            )
        };

        let answers = [first.status, second.status];
        for (answer, body) in answers.iter().zip([&first.body, &second.body]) {
            assert!(
                [StatusCode::OK, StatusCode::CONFLICT].contains(answer),
                "round {round}: {answer} {body}"
            );
        }
        assert!(
            answers.contains(&StatusCode::OK),
            "round {round}: {answers:?}"
        );
        let parked = record_status(&app, supplier).await == "PENDING_APPROVAL";
        let in_review = document_status(&app, document).await == "PENDING_APPROVAL";
        assert_eq!(in_review, parked, "round {round}: resubmitted iff parked");
    }

    assert_eq!(
        common::deadlocks_so_far(&app).await,
        deadlocks,
        "no deadlock"
    );
}

/// **A resubmit locks the open change row before the record** ([#1017]
/// criterion 11), `settle`'s order, shown without a race. The holder takes
/// the change row, as a settlement does before the record; the resubmit
/// waits on it. While it waits it must not hold the record, or the
/// settlement's next step would close a cycle: the holder takes the party's
/// row `NOWAIT` and is granted it. The resubmit then completes.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_resubmit_locks_the_change_row_before_the_record() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-order").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_ORDER", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUB-ORDER").await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;

    let mut holder = app.pool.begin().await.expect("a transaction");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .expect("the holder's pid");
    sqlx::query("SELECT 1 FROM mdm_change_requests WHERE document_id = $1 FOR UPDATE")
        .bind(document)
        .execute(&mut *holder)
        .await
        .expect("hold the change row");

    let resubmit = {
        let app = Arc::clone(&app);
        let token = token.clone();
        tokio::spawn(async move { submit(&app, &token, document).await })
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while common::lock_wait(&app.pool, pid).await.is_none() {
        assert!(
            !resubmit.is_finished(),
            "the resubmit finished without waiting"
        );
        assert!(
            Instant::now() < deadline,
            "the resubmit was never seen waiting"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let record = sqlx::query("SELECT 1 FROM mdm_parties WHERE id = $1 FOR UPDATE NOWAIT")
        .bind(supplier)
        .execute(&mut *holder)
        .await;
    assert!(
        record.is_ok(),
        "the resubmit holds the record while it waits on the change row: {record:?}"
    );
    holder.commit().await.expect("release both");

    let resubmitted = resubmit.await.expect("the resubmit runs");
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");
}

/// **A resubmit re-pointed at a record another change has parked is refused
/// by name** ([#1017] criterion 8). The record it now names is parked, so the
/// parked check alone would pass it and update this document's change while
/// it named the other record: the re-pointing refusal is what stops it, with
/// its own message, and neither change nor record moves.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_resubmit_re_pointed_at_a_parked_record_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-parked").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_PARKED", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUB-PARKED-1").await;
    let elsewhere = party(&app, &token, "MDM-RESUB-PARKED-2").await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;

    let other = change_document(
        &app,
        &token,
        type_id,
        elsewhere,
        json!({ "description": "C" }),
    )
    .await;
    let parked = submit(&app, &token, other).await;
    assert_eq!(parked.status, StatusCode::OK, "{}", parked.body);
    let raised = change_rows(&app, document).await;
    let other_raised = change_rows(&app, other).await;

    let repointed = app
        .put(
            &format!("/api/v1/documents/{document}"),
            Some(&token),
            json!({ "entityType": "PARTY", "entityId": elsewhere }),
        )
        .await;
    assert_eq!(repointed.status, StatusCode::OK, "{}", repointed.body);
    let refused = submit(&app, &token, document).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message");
    assert!(
        message.contains("raised against another record"),
        "{message}"
    );

    assert_eq!(document_status(&app, document).await, "RETURNED");
    assert_eq!(change_rows(&app, document).await, raised);
    assert_eq!(change_rows(&app, other).await, other_raised);
    assert_eq!(record_status(&app, supplier).await, "PENDING_APPROVAL");
    assert_eq!(record_status(&app, elsewhere).await, "PENDING_APPROVAL");
}

/// **A resubmit moves `updated_by` to whoever resubmitted** ([#1017]
/// criterion 2), over a value already there: the column is set to the
/// reviewer before the resubmit, and the administrator's resubmit replaces
/// it. A write that kept a stored `updated_by` would pass a test that starts
/// from `NULL`.
///
/// [#1017]: https://github.com/sujanto-gaws/kelir/issues/1017
#[tokio::test]
async fn a_resubmit_moves_updated_by_to_the_resubmitter() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let reviewer = approver(&app, "mdm-resubmit-by").await;
    let type_id = returnable_type(&app, &token, "MDM_RESUB_BY", reviewer.id, "PARTY").await;
    let supplier = party(&app, &token, "MDM-RESUB-BY").await;
    let form_data = json!({ "description": "A" });
    let document = change_document(&app, &token, type_id, supplier, form_data).await;
    submitted_and_returned(&app, &token, &reviewer, document).await;
    sqlx::query("UPDATE mdm_change_requests SET updated_by = $2 WHERE document_id = $1")
        .bind(document)
        .bind(reviewer.id)
        .execute(&app.pool)
        .await
        .expect("another user's updated_by");

    let resubmitted = submit(&app, &token, document).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);

    let administrator: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(common::ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");
    let rows = change_rows(&app, document).await;
    assert_eq!(rows.len(), 1, "one change row");
    assert_eq!(
        rows[0].3,
        Some(administrator),
        "updated_by is the resubmitter"
    );
}
