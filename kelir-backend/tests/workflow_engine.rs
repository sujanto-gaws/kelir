//! The engine: an instance starts, a task is generated, somebody decides it,
//! and the document's status follows (#175, #176, #177, #178, #187).
//!
//! **This file is about the seam as much as the engine.** Every test below
//! asserts on the *row* rather than the response where it can, because what
//! these items are about is what is durable: a document whose status disagrees
//! with the process driving it is the defect #178 exists to prevent, and it is
//! invisible from a response body that reports what the caller asked for.
//!
//! Every test that names a control has been seen to fail against a build with
//! that control removed (coding standard §2.9), and the doc comment on each says
//! what the mutation was and what it produced.

mod common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

/// Above the test pool's ceiling (`TEST_POOL_MAX_CONNECTIONS` is 5), which is
/// the concurrency [#118] taught this project a harness has to actually reach:
/// its own tests could not, so a fix that closed a race and opened a
/// pool-exhaustion deadlock passed them all.
///
/// [#118]: https://github.com/sujanto-gaws/kelir/issues/118
const CONCURRENT_CALLERS: usize = 24;

const APPROVER_ROLE: &str = "WF-APPROVER";

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

/// A workflow whose one task is offered to a **role**, which is the case
/// [#176] AC2 is about: a role task has no assignee until somebody claims it.
fn role_workflow(key: &str) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Standard approval",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
            { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") }
        ],
        "variables": [
            { "key": "amount", "dataType": "NUMBER",
              "source": { "var": "formData.amount" } }
        ]
    })
}

async fn publish_workflow(app: &TestApp, token: &str, definition: Value) -> Uuid {
    let key = definition["workflowKey"]
        .as_str()
        .expect("a key")
        .to_owned();

    let created = app
        .post(
            "/api/v1/workflow/definitions",
            Some(token),
            json!({ "workflowKey": key, "name": "Standard approval", "definition": &definition }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id = id_of(&created.body["data"]);

    // A publish refuses a definition naming a role that is not live (D-111,
    // #572). `APPROVER_ROLE` is created as [`approver`] would create it, and any
    // other role bare, which [`given_bare_role`] then takes over.
    approver_role(app).await;
    fixtures::roles_named_by(&app.pool, fixtures::SYSTEM_TENANT_ID, &definition, &[]).await;

    let publication = app
        .post(
            &format!("/api/v1/workflow/definitions/{id}/publication"),
            Some(token),
            json!({}),
        )
        .await;
    assert_eq!(publication.status, StatusCode::OK, "{}", publication.body);

    id
}

/// A form with the one field the workflow's variable reads.
///
/// A document type has to bind a published form before its documents can hold
/// any data at all — the definition is what a write is validated against — and
/// the variable `source` in [`role_workflow`] reads `formData.amount`, so this
/// is the smallest form that makes the seam observable.
async fn published_form(app: &TestApp, token: &str, key: &str) -> Uuid {
    let created = app
        .post(
            "/api/v1/rad/forms",
            Some(token),
            json!({
                "formKey": key,
                "title": "Purchase requisition",
                "definition": {
                    "formId": key,
                    "version": "2.0.1",
                    "title": "Purchase requisition",
                    "components": [{
                        "id": "amount-field", "role": "data", "type": "number",
                        "key": "amount", "label": "Amount",
                        "validation": { "type": "number", "minimum": 0 }
                    }]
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

/// A document type with a numbering rule and, optionally, a workflow binding.
///
/// **A second document type is created by every test that asserts anything is
/// scoped** — coding standard §2.9 as of Sprint 8, and [#218]'s single root
/// cause: one subject cannot distinguish *scoped* from *unscoped*.
///
/// [#218]: https://github.com/sujanto-gaws/kelir/issues/218
async fn document_type(app: &TestApp, token: &str, code: &str, workflow: Option<Uuid>) -> Uuid {
    let form = published_form(app, token, &code.to_lowercase().replace('_', "-")).await;
    let mut body = json!({ "typeCode": code, "name": code, "formId": form });

    if let Some(workflow) = workflow {
        // The role the workflow assigns to has to exist before anything submits
        // against this type — see `approver_role`.
        approver_role(app).await;
        body["workflows"] = json!([{ "workflowDefinitionId": workflow }]);
    }

    let created = app.post("/api/v1/document-types", Some(token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let type_id = id_of(&created.body["data"]);

    let rule = app
        .put(
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(token),
            json!({
                // The template carries the type code, and that is not
                // decoration. `uq_documents_tenant_id_document_number` is
                // tenant-wide while a numbering *bucket* is per type, so two
                // types sharing one template both issue `PR-2026-000001` and the
                // second submit collides — as a 500, because a unique violation
                // on this path is not mapped. Recorded as a finding of this
                // sprint's pass; the fixture works around it so that these tests
                // are about the workflow rather than about #158's surface.
                "ruleTemplate": format!("{code}-{{year}}-{{sequence}}"),
                "sequenceScope": "YEAR",
                "gapPolicy": "GAPLESS",
            }),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "{}", rule.body);

    type_id
}

async fn draft(app: &TestApp, token: &str, type_id: Uuid) -> Uuid {
    let created = app
        .post(
            "/api/v1/documents",
            Some(token),
            json!({
                "documentTypeId": type_id,
                "title": "Two standing desks",
                "formData": { "amount": 45_000_000 },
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

/// Reads a document's status from the row rather than from a response.
async fn stored_status(app: &TestApp, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("read the document's status")
}

/// The instance of a document, straight from the table.
async fn instance_of(app: &TestApp, document_id: Uuid) -> Option<(Uuid, String, String)> {
    sqlx::query_as(
        "SELECT id, current_state, status FROM workflow_instances WHERE document_id = $1",
    )
    .bind(document_id)
    .fetch_optional(&app.pool)
    .await
    .expect("read the instance")
}

async fn open_task_of(app: &TestApp, document_id: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT id FROM workflow_tasks WHERE document_id = $1 AND status IN ('CREATED','ASSIGNED','IN_PROGRESS')",
    )
    .bind(document_id)
    .fetch_one(&app.pool)
    .await
    .expect("read the open task")
}

/// The approver role, created once per database.
///
/// **It has to exist before the first submit, not before the first approver.**
/// An assignment that resolves to nobody fails the transition ([#176] AC3's
/// sibling rule), so a workflow naming a role no tenant holds cannot start at
/// all — which is the behaviour
/// `a_workflow_naming_a_role_nobody_holds_refuses_the_submit` asserts on
/// purpose, and which every other test here has to set up around.
async fn approver_role(app: &TestApp) -> Uuid {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM roles WHERE tenant_id = $1 AND role_code = $2 AND deleted_at IS NULL",
    )
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(APPROVER_ROLE)
    .fetch_optional(&app.pool)
    .await
    .expect("look the role up");

    match existing {
        Some(id) => id,
        None => {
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
    }
}

/// A user holding the approver role plus everything the workflow surface needs.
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

// ---------------------------------------------------------------------------
// #178, #187 — the seam: a submit starts the process its type binds
// ---------------------------------------------------------------------------

/// **The whole seam in one test**: the submit starts an instance, links it,
/// generates the task, and the document's status is the *workflow's* initial
/// state rather than `SUBMITTED`.
///
/// The last clause is the one that matters. `mapsToDocumentStatus` on the
/// initial state says `PENDING_APPROVAL`, so that is where the document is at
/// the end of the submit's own transaction — which is the projection being real
/// rather than described (#178 AC2, AC4).
///
/// **Seen red** against `engine::enter` with its `project_document_status` call
/// removed: the instance runs in `MANAGER_APPROVAL` while the document says
/// `SUBMITTED`, which is exactly the disagreement #178 exists to prevent.
#[tokio::test]
async fn submitting_starts_the_workflow_and_the_documents_status_follows_it() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_seam")).await;
    let type_id = document_type(&app, &token, "PR_SEAM", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;

    let submitted = submit(&app, &token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let (instance_id, state, status) = instance_of(&app, id).await.expect("an instance started");
    assert_eq!(state, "MANAGER_APPROVAL");
    assert_eq!(status, "RUNNING");

    assert_eq!(
        stored_status(&app, id).await,
        "PENDING_APPROVAL",
        "the document's status is a projection of the instance's state, not SUBMITTED"
    );

    // FR-DOC-012: the document points at the process deciding it, written in the
    // same transaction.
    let linked: Option<Uuid> =
        sqlx::query_scalar("SELECT process_instance_id FROM documents WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("read the link");
    assert_eq!(linked, Some(instance_id));

    // #176 AC1: the state declared a task, so the task exists — in the same
    // transaction, not eventually.
    let task_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM workflow_tasks WHERE document_id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("count the tasks");
    assert_eq!(task_count, 1);
}

/// **A type with no workflow submits and starts nothing** ([#187] AC4).
///
/// Not every document is approved, and a null binding is a valid configuration
/// rather than a missing one. The second type in this test is what makes the
/// assertion mean something: one type cannot tell *bound* from *unbound*.
#[tokio::test]
async fn a_document_type_with_no_workflow_still_submits() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_unbound")).await;
    let bound = document_type(&app, &token, "PR_BOUND", Some(workflow)).await;
    let unbound = document_type(&app, &token, "PR_UNBOUND", None).await;

    let routed = draft(&app, &token, bound).await;
    let plain = draft(&app, &token, unbound).await;

    assert_eq!(submit(&app, &token, routed).await.status, StatusCode::OK);
    let submitted = submit(&app, &token, plain).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    assert!(instance_of(&app, routed).await.is_some());
    assert!(
        instance_of(&app, plain).await.is_none(),
        "a type binding no workflow started one"
    );
    assert_eq!(
        stored_status(&app, plain).await,
        "SUBMITTED",
        "an unrouted document keeps the status the submit gave it"
    );
}

/// **The synchronization is one-way** ([#178] AC2).
///
/// A workflow transition sets the document's status; setting the document's
/// status does not move the workflow. So the transition route refuses a document
/// a process is deciding, naming the instance — and lets it through again once
/// the process has finished, which is not a loophole: nothing is deciding the
/// document any more.
///
/// **Seen red** against `service::status::transition` with the
/// `refuse_while_a_workflow_is_deciding` call removed: the document is moved to
/// `APPROVED` while its instance still says `MANAGER_APPROVAL`, and the next
/// decision overwrites it — a status that disagreed with its process and then
/// silently stopped disagreeing.
#[tokio::test]
async fn a_document_under_a_workflow_cannot_have_its_status_set_by_hand() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_oneway")).await;
    let type_id = document_type(&app, &token, "PR_ONEWAY", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;

    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let refused = app
        .put(
            &format!("/api/v1/documents/{id}/status"),
            Some(&token),
            json!({ "status": "APPROVED" }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::CONFLICT,
        "a manual status change moved a document a workflow was deciding: {}",
        refused.body
    );

    // The refusal names the instance in one line (#558's sweep): its literal
    // carried two runs of ten spaces, as the kind-mismatch one carried 34.
    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message");

    assert!(
        message.contains("is being decided by workflow instance"),
        "{message:?}"
    );
    assert!(
        !message.contains("  "),
        "a run of two or more spaces: {message:?}"
    );
    assert!(!message.contains('\n'), "a line break: {message:?}");

    // The sentence whole, naming the instance that is deciding. The three
    // assertions above pass a continuation that runs two words together
    // ("its statusfollows") and a word dropped from the second half: both seen
    // green with this assertion absent, and red with it.
    let instance: Uuid =
        sqlx::query_scalar("SELECT id FROM workflow_instances WHERE document_id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the instance deciding the document");

    assert_eq!(
        message,
        format!(
            "this document is being decided by workflow instance {instance}; its status \
             follows that process rather than being set directly. Act on the task instead — a \
             status written here would disagree with the process the moment it moved"
        )
    );
    assert_eq!(
        refused.body["error"]["code"], "CONFLICT",
        "{}",
        refused.body
    );
    assert_eq!(
        stored_status(&app, id).await,
        "PENDING_APPROVAL",
        "the refusal must leave the row where the process put it"
    );

    // And the other half: an unrouted document is unaffected, so the refusal is
    // about the workflow rather than about the route being broken.
    let unbound = document_type(&app, &token, "PR_ONEWAY_FREE", None).await;
    let free = draft(&app, &token, unbound).await;
    assert_eq!(submit(&app, &token, free).await.status, StatusCode::OK);

    let moved = app
        .put(
            &format!("/api/v1/documents/{free}/status"),
            Some(&token),
            json!({ "status": "APPROVED" }),
        )
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
}

// ---------------------------------------------------------------------------
// #175 — the instance, its version pin and its variables
// ---------------------------------------------------------------------------

/// **An instance runs the revision it started against** ([#175] AC1), and
/// **rebinding the type leaves it there** ([#187] AC3).
///
/// The two acceptance criteria are one test because they are one claim: the
/// instance pins a revision row, so nothing reachable through the *type* can
/// move it. Which is also why there is no `guard_rebinding` for workflows —
/// `workflow_instances.workflow_definition_id` is `NOT NULL`, so no instance can
/// be in the unpinned condition **D-30** had to guard against for forms.
#[tokio::test]
async fn rebinding_the_type_leaves_a_running_approval_on_the_revision_it_started() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let first = publish_workflow(&app, &token, role_workflow("wf_pinned")).await;
    let type_id = document_type(&app, &token, "PR_PINNED", Some(first)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let (instance_id, state_before, _) = instance_of(&app, id).await.expect("an instance");

    // A second, different workflow, and the type is re-pointed at it.
    let second = publish_workflow(&app, &token, role_workflow("wf_pinned_next")).await;
    let rebound = app
        .put(
            &format!("/api/v1/document-types/{type_id}"),
            Some(&token),
            json!({ "workflows": [{ "workflowDefinitionId": second }] }),
        )
        .await;
    assert_eq!(
        rebound.status,
        StatusCode::OK,
        "rebinding a type with a running approval was refused: {}",
        rebound.body
    );

    let pinned: Uuid =
        sqlx::query_scalar("SELECT workflow_definition_id FROM workflow_instances WHERE id = $1")
            .bind(instance_id)
            .fetch_one(&app.pool)
            .await
            .expect("read the pin");

    assert_eq!(
        pinned, first,
        "a running approval changed shape underneath itself"
    );

    let (_, state_after, _) = instance_of(&app, id).await.expect("still running");
    assert_eq!(state_after, state_before, "its state moved as well");

    // And the third move: the *next* document of that type routes to the new
    // binding, which is what "future submissions use the new binding" means.
    let next = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, next).await.status, StatusCode::OK);

    let next_pin: Uuid = sqlx::query_scalar(
        "SELECT workflow_definition_id FROM workflow_instances WHERE document_id = $1",
    )
    .bind(next)
    .fetch_one(&app.pool)
    .await
    .expect("read the second pin");

    assert_eq!(next_pin, second);
}

/// **A workflow variable is computed at start and stored with its declared
/// type** ([#175] AC2).
#[tokio::test]
async fn an_instance_carries_the_variables_its_definition_declares() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_variables")).await;
    let type_id = document_type(&app, &token, "PR_VARIABLES", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let (instance_id, _, _) = instance_of(&app, id).await.expect("an instance");

    let stored: (String, String) = sqlx::query_as(
        "SELECT variable_value, data_type FROM workflow_variables WHERE workflow_instance_id = $1 AND variable_key = 'amount'",
    )
    .bind(instance_id)
    .fetch_one(&app.pool)
    .await
    .expect("read the variable");

    assert_eq!(stored.1, "NUMBER");
    assert_eq!(stored.0, "45000000");

    // And it comes back through the API typed, rather than as the string it is
    // stored as — the whole reason `data_type` sits beside the value.
    let read = app
        .get(&format!("/api/v1/documents/{id}/workflow"), Some(&token))
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(
        read.body["data"]["instance"]["variables"][0]["key"],
        "amount"
    );
    assert_eq!(
        read.body["data"]["instance"]["variables"][0]["value"],
        json!(45_000_000.0)
    );
    assert_eq!(
        read.body["data"]["instance"]["definitionVersion"], 1,
        "the revision the approval is running, joined rather than stored twice"
    );
}

/// **A second live instance is refused** ([#178] AC1).
///
/// The service refuses it after reading; `uq_workflow_instances_live_document`
/// is what makes the refusal true under concurrency. This reaches the **index**
/// rather than the service, by starting a second process for a document that
/// already has one — which is what a second submit would do if the draft check
/// were ever relaxed.
///
/// **Seen red** against `0025_workflow.sql` with
/// `uq_workflow_instances_live_document` dropped: the insert succeeds and the
/// document has two processes deciding it.
#[tokio::test]
async fn a_document_cannot_have_two_live_processes() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_second")).await;
    let type_id = document_type(&app, &token, "PR_SECOND", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let refused = sqlx::query(
        r#"
        INSERT INTO workflow_instances
            (id, tenant_id, instance_ref, workflow_definition_id, document_id,
             status, current_state)
        VALUES ($1, $2, 'WFI-2026-999999', $3, $4, 'RUNNING', 'MANAGER_APPROVAL')
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(workflow)
    .bind(id)
    .execute(&app.pool)
    .await;

    let error = refused.expect_err("a second live instance was accepted");
    assert!(
        error
            .as_database_error()
            .is_some_and(|e| e.is_unique_violation()),
        "expected the live-instance index to refuse it, got {error}"
    );
}

/// **An instance cannot be in a state its definition does not declare**
/// ([#175] AC4), enforced by the database rather than by convention.
///
/// **Seen red** against `0025_workflow.sql` with
/// `fk_workflow_instances_current_state` dropped: the update succeeds and the
/// instance sits in a state no transition leaves.
#[tokio::test]
async fn an_instance_cannot_be_moved_to_a_state_the_definition_does_not_have() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_state_fk")).await;
    let type_id = document_type(&app, &token, "PR_STATE_FK", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let (instance_id, _, _) = instance_of(&app, id).await.expect("an instance");

    let refused =
        sqlx::query("UPDATE workflow_instances SET current_state = 'INVENTED' WHERE id = $1")
            .bind(instance_id)
            .execute(&app.pool)
            .await;

    let error = refused.expect_err("an invented state was accepted");
    assert!(
        error
            .as_database_error()
            .is_some_and(|e| e.is_foreign_key_violation()),
        "expected the state foreign key to refuse it, got {error}"
    );
}

// ---------------------------------------------------------------------------
// #176 — the task, its assignment, and the claim
// ---------------------------------------------------------------------------

/// **A role task has no assignee until somebody claims it** ([#176] AC2).
#[tokio::test]
async fn a_role_task_is_unassigned_and_names_the_role_it_is_offered_to() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let _approver = approver(&app, "wf.assignee").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_assignment")).await;
    let type_id = document_type(&app, &token, "PR_ASSIGNMENT", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let row: (Option<Uuid>, Option<Uuid>, String) = sqlx::query_as(
        "SELECT assignee_user_id, candidate_role_id, status FROM workflow_tasks WHERE document_id = $1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("read the task");

    assert!(row.0.is_none(), "a role task was written with an assignee");
    assert!(row.1.is_some(), "a role task named no role");
    assert_eq!(row.2, "CREATED");
}

/// **An assignment that resolves to nobody fails the transition** rather than
/// leaving an approval that has silently stopped.
///
/// The role the definition names does not exist in this tenant, so the submit is
/// refused with the whole transaction rolled back — no document number burned,
/// no instance, no task. It existed when the definition was published, which
/// a publish now requires (D-111, #572).
#[tokio::test]
async fn a_workflow_naming_a_role_nobody_holds_refuses_the_submit() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut definition = role_workflow("wf_no_role");
    definition["states"][0]["task"]["assignment"]["roleCode"] = json!("ROLE-THAT-IS-NOT-THERE");

    let workflow = publish_workflow(&app, &token, definition).await;
    delete_role_behind_the_apis_back(&app, "ROLE-THAT-IS-NOT-THERE").await;
    let type_id = document_type(&app, &token, "PR_NO_ROLE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;

    let refused = submit(&app, &token, id).await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a task assigned to nobody was created: {}",
        refused.body
    );
    let detail = &refused.body["error"]["details"][0];
    assert_eq!(detail["code"], "ASSIGNMENT_UNRESOLVED", "{detail}");

    // The value, then the task path's sentence, which #534 left alone: it
    // changed only the decision's.
    assert_eq!(
        detail["message"],
        "`ROLE-THAT-IS-NOT-THERE` is not a live role in this tenant. The task this transition would create would be assigned to nobody, so the transition is refused rather than leaving an approval that has silently stopped",
        "{detail}"
    );

    assert_eq!(
        stored_status(&app, id).await,
        "DRAFT",
        "the whole submit must roll back, not half of it"
    );
    assert!(instance_of(&app, id).await.is_none());
}

/// **Two simultaneous claims produce one winner and one 409** ([#176] AC3).
///
/// Driven at a concurrency **above the pool ceiling**, which is the level [#118]
/// showed a fix's own tests can fail to reach. It enumerates every status the
/// product may legitimately answer rather than asserting `409` and treating
/// anything else as a pass — the [Sprint 9 retrospective]'s second action.
///
/// **Seen red** against `repository::task::claim` with its
/// `assignee_user_id IS NULL AND status = 'CREATED'` predicate removed: every
/// one of the twenty-four callers is told it won, and the task ends up assigned
/// to whichever wrote last.
///
/// [Sprint 9 retrospective]: ../../projects/retrospectives/07.%20Sprint%209%20Retrospective.md
#[tokio::test]
async fn two_users_claiming_one_task_produce_one_owner() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_claim")).await;
    let type_id = document_type(&app, &token, "PR_CLAIM", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    // One role, many holders of it — which is the situation a queue is.
    let mut tokens = Vec::new();
    for index in 0..CONCURRENT_CALLERS {
        tokens.push(approver(&app, &format!("wf.claimant{index}")).await);
    }

    let mut handles = Vec::new();

    for token in tokens {
        let app = Arc::clone(&app);
        handles.push(tokio::spawn(async move {
            app.post(
                &format!("/api/v1/workflow/tasks/{task}/claim"),
                Some(&token),
                json!({}),
            )
            .await
        }));
    }

    let mut won = 0usize;
    let mut lost = 0usize;

    for handle in handles {
        let response = handle.await.expect("a claim finished");

        match response.status {
            StatusCode::OK => won += 1,
            StatusCode::CONFLICT => lost += 1,
            other => panic!(
                "a claim answered {other}, which is neither winning nor losing: {}",
                response.body
            ),
        }
    }

    assert_eq!(won, 1, "{won} callers were told they claimed one task");
    assert_eq!(lost, CONCURRENT_CALLERS - 1);

    let owners: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT assignee_user_id) FROM workflow_tasks WHERE id = $1",
    )
    .bind(task)
    .fetch_one(&app.pool)
    .await
    .expect("count the owners");

    assert_eq!(owners, 1, "one task ended with more than one owner");
}

// ---------------------------------------------------------------------------
// #177 — approve, reject, and the decision that must not happen twice
// ---------------------------------------------------------------------------

/// **Approving moves the instance and the document's status follows**
/// ([#177] AC1, [#178] AC2, AC3).
#[tokio::test]
async fn approving_completes_the_process_and_the_document() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver = approver(&app, "wf.approver").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_approve")).await;
    let type_id = document_type(&app, &token, "PR_APPROVE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(decided.body["data"]["previousState"], "MANAGER_APPROVAL");
    assert_eq!(decided.body["data"]["currentState"], "COMPLETED");
    assert_eq!(decided.body["data"]["documentStatus"], "COMPLETED");

    let (_, state, status) = instance_of(&app, id).await.expect("the instance");
    assert_eq!(state, "COMPLETED");
    assert_eq!(status, "COMPLETED", "a final state ends the instance");

    assert_eq!(stored_status(&app, id).await, "COMPLETED");

    // The formal record, and the task's own history, both written in that
    // transaction — and they are two rows because they answer two questions.
    let decisions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE task_id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("count the decisions");
    assert_eq!(decisions, 1);

    let history: i64 =
        sqlx::query_scalar("SELECT count(*) FROM workflow_task_history WHERE task_id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("count the history");
    assert_eq!(history, 2, "created, then completed");
}

/// **Rejecting takes the other transition**, and the document lands on the
/// status the definition mapped that state to.
#[tokio::test]
async fn rejecting_takes_the_definitions_other_edge() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver = approver(&app, "wf.rejecter").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_reject")).await;
    let type_id = document_type(&app, &token, "PR_REJECT", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "REJECT" }),
        )
        .await;

    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(decided.body["data"]["currentState"], "REJECTED");
    assert_eq!(stored_status(&app, id).await, "REJECTED");

    let outcome: Option<String> =
        sqlx::query_scalar("SELECT outcome FROM workflow_instances WHERE document_id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("read the outcome");
    assert_eq!(outcome.as_deref(), Some("REJECTED"));
}

/// **A decided task cannot be decided again** ([#177] AC2, AC4).
///
/// Twenty-four concurrent callers, half approving and half rejecting, above the
/// pool ceiling. Exactly one must win, and the instance, the document and the
/// decision record must all agree with whichever it was. It enumerates every
/// status the product may legitimately answer.
///
/// **Seen red** against `repository::task::complete` with its
/// `status IN ('CREATED','ASSIGNED','IN_PROGRESS')` predicate removed: several
/// callers are told they decided the task, `approval_decisions` holds several
/// rows for one task, and the document's status is whichever transition
/// committed last.
#[tokio::test]
async fn concurrent_decisions_on_one_task_resolve_to_exactly_one_outcome() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_race")).await;
    let type_id = document_type(&app, &token, "PR_RACE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let mut tokens = Vec::new();
    for index in 0..CONCURRENT_CALLERS {
        tokens.push(approver(&app, &format!("wf.decider{index}")).await);
    }

    let mut handles = Vec::new();

    for (index, token) in tokens.into_iter().enumerate() {
        let app = Arc::clone(&app);
        let action = if index % 2 == 0 { "APPROVE" } else { "REJECT" };

        handles.push(tokio::spawn(async move {
            app.post(
                &format!("/api/v1/workflow/tasks/{task}/decision"),
                Some(&token),
                json!({ "action": action }),
            )
            .await
        }));
    }

    let mut winners = HashSet::new();
    let mut lost = 0usize;

    for handle in handles {
        let response = handle.await.expect("a decision finished");

        match response.status {
            StatusCode::OK => {
                winners.insert(
                    response.body["data"]["currentState"]
                        .as_str()
                        .expect("a state")
                        .to_owned(),
                );
            }
            // The task was already decided, or the process moved underneath the
            // decision. Both are correct answers to losing.
            StatusCode::CONFLICT => lost += 1,
            other => panic!(
                "a decision answered {other}, which is neither winning nor losing: {}",
                response.body
            ),
        }
    }

    assert_eq!(
        winners.len(),
        1,
        "more than one caller decided one task: {winners:?}"
    );
    assert_eq!(lost, CONCURRENT_CALLERS - 1);

    let decisions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE task_id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("count the decisions");
    assert_eq!(
        decisions, 1,
        "one task collected {decisions} decision records"
    );

    // And everything agrees: the instance's state, the document's status and the
    // one decision that was recorded.
    let winning_state = winners.into_iter().next().expect("a winner");
    let (_, state, _) = instance_of(&app, id).await.expect("the instance");
    assert_eq!(state, winning_state);

    let expected_document_status = if winning_state == "COMPLETED" {
        "COMPLETED"
    } else {
        "REJECTED"
    };
    assert_eq!(stored_status(&app, id).await, expected_document_status);
}

// ---------------------------------------------------------------------------
// Workflow history (#181, FR-WF-012)
// ---------------------------------------------------------------------------

/// One document's history, as the workspace reads it.
async fn history_of(app: &TestApp, token: &str, document: Uuid) -> Value {
    let response = app
        .get(
            &format!("/api/v1/documents/{document}/workflow/history"),
            Some(token),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
    response.body.clone()
}

/// **The whole of FR-WF-012 in one process**: the submit's row, the decision's
/// row, both ends of each, who moved it and from which task.
///
/// **Seen red** against `engine::fire`'s `history::record` call removed: the
/// approval completes and the history stops at the submit, which is the gap
/// #181 AC1 is about — a transition that committed without its history.
#[tokio::test]
async fn every_transition_is_recorded_with_both_ends_and_its_actor() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.historian").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_history")).await;
    let type_id = document_type(&app, &token, "PR_HISTORY", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    // The submit's own row: into the initial state, from nowhere.
    let started = history_of(&app, &token, id).await;
    let rows = started["data"].as_array().expect("a list");
    assert_eq!(rows.len(), 1, "the submit wrote no history: {started}");
    assert_eq!(rows[0]["fromState"], Value::Null);
    assert_eq!(rows[0]["toState"], "MANAGER_APPROVAL");
    assert_eq!(rows[0]["action"], Value::Null);
    assert_eq!(rows[0]["taskId"], Value::Null);

    let task = open_task_of(&app, id).await;
    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    let after = history_of(&app, &token, id).await;
    let rows = after["data"].as_array().expect("a list");
    assert_eq!(rows.len(), 2, "the decision wrote no history: {after}");

    // Oldest first, so the decision is second — and it carries both ends, the
    // action, the task it came from and who took it.
    let moved = &rows[1];
    assert_eq!(moved["fromState"], "MANAGER_APPROVAL");
    assert_eq!(moved["toState"], "COMPLETED");
    assert_eq!(moved["action"], "APPROVE");
    assert_eq!(moved["taskId"], json!(task.to_string()));
    assert_eq!(moved["actorUsername"], "wf.historian");
    assert!(
        moved["occurredAt"].is_string(),
        "a history entry with no timestamp: {after}"
    );

    // No comment was sent, so none is recorded. The `requiresComment` tests
    // below are where the filled case is asserted.
    assert_eq!(moved["comment"], Value::Null);
}

/// The history and the transition are one transaction (#181 AC1).
///
/// A refused decision leaves no row behind: the `allowedBy` check in
/// `engine::fire` (#226) rejects *after* the transition is chosen, so a history
/// row written outside the transaction would survive the rollback and claim a
/// transition that never occurred.
#[tokio::test]
async fn a_refused_transition_records_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    given_bare_role(&app, "WF-EDGE-ONLY").await;
    let approver_token = approver(&app, "wf.refused").await;

    let workflow = publish_workflow(
        &app,
        &token,
        split_control_workflow("wf_history_refused", "WF-EDGE-ONLY"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_HIST_REFUSED", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;
    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);

    let after = history_of(&app, &token, id).await;
    assert_eq!(
        after["data"].as_array().expect("a list").len(),
        1,
        "a refused transition left a history row claiming it happened: {after}"
    );
}

/// The read is paginated (#181 AC3), and its order is total.
///
/// **The ids across the pages must be distinct rows** — an `ORDER BY
/// created_at` alone is not a total order when rows share a transaction's
/// timestamp, and the failure it produces is a row appearing on two pages while
/// another appears on none.
#[tokio::test]
async fn the_history_is_paginated_and_its_order_is_total() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.pager").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_history_paged")).await;
    let type_id = document_type(&app, &token, "PR_HIST_PAGED", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;
    app.post(
        &format!("/api/v1/workflow/tasks/{task}/decision"),
        Some(&approver_token),
        json!({ "action": "APPROVE" }),
    )
    .await;

    let whole = history_of(&app, &token, id).await;
    let total = whole["data"].as_array().expect("a list").len();
    assert_eq!(total, 2);
    assert_eq!(whole["meta"]["total"], json!(total));

    let mut seen: Vec<String> = Vec::new();
    for page in 1..=total {
        let response = app
            .get(
                &format!("/api/v1/documents/{id}/workflow/history?page={page}&pageSize=1"),
                Some(&token),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{}", response.body);

        let rows = response.body["data"].as_array().expect("a list");
        assert_eq!(
            rows.len(),
            1,
            "page {page} of a one-per-page read: {}",
            response.body
        );
        seen.push(rows[0]["id"].as_str().expect("an id").to_owned());
    }

    let mut distinct = seen.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        total,
        "paging repeated a row and skipped another — the order is not total: {seen:?}"
    );
}

/// #181 AC4: the history is **not** behind the governance permission.
///
/// An approver holds `workflow:instance:read` and no audit permission at all,
/// and they are the person the history is for. A caller holding neither is
/// refused, so the route is not simply open.
#[tokio::test]
async fn the_history_is_read_with_the_workflow_permission_not_the_audit_one() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.reader").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_history_perm")).await;
    let type_id = document_type(&app, &token, "PR_HIST_PERM", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let theirs = app
        .get(
            &format!("/api/v1/documents/{id}/workflow/history"),
            Some(&approver_token),
        )
        .await;
    assert_eq!(
        theirs.status,
        StatusCode::OK,
        "the approver was refused the history of their own approval: {}",
        theirs.body
    );

    let bare = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "WF-NO-INSTANCE",
        &["document:read"],
    )
    .await;
    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "wf.nothing",
        "wf.nothing@example.test",
        common::ADMIN_PASSWORD,
        &[bare],
    )
    .await;
    let outsider = app.sign_in("wf.nothing", common::ADMIN_PASSWORD).await;

    let refused = app
        .get(
            &format!("/api/v1/documents/{id}/workflow/history"),
            Some(&outsider),
        )
        .await;
    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "the history was readable without workflow:instance:read: {}",
        refused.body
    );
}

/// #181 AC6: a history record is never edited or deleted, and the storage is
/// shaped so that no route could.
///
/// **Asserted against the schema rather than against the router**, because a
/// route that does not exist today is a route somebody adds tomorrow. The table
/// has no `deleted_at`, no `updated_at` and no `updated_by`: a soft delete has
/// nowhere to write and an edit has nothing to stamp, which is the argument
/// `0027`'s header makes. This fails when somebody adds one back.
#[tokio::test]
async fn the_history_table_cannot_record_an_edit_or_a_deletion() {
    let app = TestApp::spawn().await;

    let mutable: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns
          WHERE table_name = 'workflow_history'
            AND column_name IN ('deleted_at', 'updated_at', 'updated_by')",
    )
    .fetch_all(&app.pool)
    .await
    .expect("read the columns");

    assert!(
        mutable.is_empty(),
        "workflow_history grew a column that lets a row be changed or hidden: {mutable:?}"
    );
}

// ---------------------------------------------------------------------------
// allowedBy — the edge's own control (#226)
// ---------------------------------------------------------------------------

/// [`role_workflow`] with its **APPROVE edge** handed to a different role than
/// the task.
///
/// The shape that separates the two controls: the state's task is offered to
/// `APPROVER_ROLE`, so a holder of that role may work the task, and the APPROVE
/// transition out of it is `allowedBy` somebody else. REJECT is left alone, so
/// one task carries one edge the caller may take and one they may not.
fn split_control_workflow(key: &str, edge_role: &str) -> Value {
    let mut definition = role_workflow(key);

    definition["transitions"][0]["allowedBy"] = json!(format!("ROLE:{edge_role}"));

    definition
}

/// Soft-deletes a role behind the API's back, after a publish that named it.
///
/// A publish refuses a definition naming a role that is not live (D-111,
/// #572), and the API refuses to delete a role a published definition names
/// (D-91 (3)). So a test of the run-time refusal publishes with the role live
/// and deletes it here, the state a role deleted before those releases is in.
async fn delete_role_behind_the_apis_back(app: &TestApp, code: &str) {
    sqlx::query(
        "UPDATE roles SET deleted_at = now() WHERE tenant_id = $1 AND role_code = $2 \
         AND deleted_at IS NULL",
    )
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("delete the role behind the API's back");
}

/// A role that exists and grants nothing, so `allowedBy` resolves and the
/// refusal is the check's rather than the resolver's.
async fn given_bare_role(app: &TestApp, code: &str) -> Uuid {
    // A publish may have created it already (D-111, #572).
    match fixtures::live_role(&app.pool, fixtures::SYSTEM_TENANT_ID, code).await {
        Some(role) => role,
        None => {
            fixtures::create_role_with_permissions(&app.pool, fixtures::SYSTEM_TENANT_ID, code, &[])
                .await
        }
    }
}

/// **A transition the task permits and `allowedBy` does not is refused** (#226).
///
/// The task's `assignment` and the transition's `allowedBy` are two controls and
/// both apply. This caller passes the first — they hold the role the task is
/// offered to, and `refuse_unless_theirs` lets them through — and fails the
/// second on the APPROVE edge only.
///
/// **REJECT from the same task still succeeds**, which is the assertion that
/// makes this about the edge rather than about the task. A check that had landed
/// on the task by mistake would refuse both.
///
/// **Seen red** (coding standard §2.9) against the `allowed_by` block removed
/// from `engine::fire`: the approver takes an edge the definition handed to
/// somebody else and the document reaches `COMPLETED`.
#[tokio::test]
async fn a_transition_the_task_permits_but_allowed_by_refuses_is_forbidden() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    given_bare_role(&app, "WF-EDGE-ONLY").await;
    let approver = approver(&app, "wf.taskonly").await;

    let workflow = publish_workflow(
        &app,
        &token,
        split_control_workflow("wf_allowed_by", "WF-EDGE-ONLY"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_ALLOWED_BY", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;
    let decision = format!("/api/v1/workflow/tasks/{task}/decision");

    let refused = app
        .post(&decision, Some(&approver), json!({ "action": "APPROVE" }))
        .await;

    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "the approver took an APPROVE edge the definition handed to another role: {}",
        refused.body
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");

    // The other edge out of the same state, which this caller *is* allowed.
    let rejected = app
        .post(&decision, Some(&approver), json!({ "action": "REJECT" }))
        .await;

    assert_eq!(
        rejected.status,
        StatusCode::OK,
        "the refusal reached an edge it was not about: {}",
        rejected.body
    );
    assert_eq!(stored_status(&app, id).await, "REJECTED");
}

/// The other half: **the role the edge names can take it.**
///
/// Without this, `a_transition_the_task_permits_but_allowed_by_refuses_is_forbidden`
/// passes against a check that refuses everybody, which would make every
/// `allowedBy` a dead end rather than a control.
#[tokio::test]
async fn a_transition_is_taken_by_the_role_its_allowed_by_names() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let edge_role = given_bare_role(&app, "WF-EDGE-ONLY").await;

    // Holds the task's role and the edge's, which is the deployment that works.
    let both = approver(&app, "wf.both").await;
    sqlx::query(
        "INSERT INTO user_roles (id, tenant_id, user_id, role_id)
         SELECT gen_random_uuid(), $1, u.id, $2 FROM users u WHERE u.username = 'wf.both'",
    )
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(edge_role)
    .execute(&app.pool)
    .await
    .expect("grant the edge role");

    let workflow = publish_workflow(
        &app,
        &token,
        split_control_workflow("wf_allowed_by_ok", "WF-EDGE-ONLY"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_ALLOWED_BY_OK", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let approved = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&both),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_eq!(
        approved.status,
        StatusCode::OK,
        "the role the edge names was refused its own transition: {}",
        approved.body
    );
    assert_eq!(stored_status(&app, id).await, "COMPLETED");
}

// ---------------------------------------------------------------------------
// A decision refused by `allowedBy` is told about the decision (#534)
// ---------------------------------------------------------------------------
//
// `assignment::permits` asks each rule *who may take this edge*, and every
// refusal it can raise on the way — a user, a role, a department code, a
// scope the document cannot supply — used to end with the task sentence of
// `resolve`. Each test below reaches one of those refusals from a decision into
// a final state, which raises no task, and was seen red against that branch
// hard-coded to `Question::Assignee`.

/// Decides `action` on the document's open task and returns the refusal's
/// message, having asserted everything that does not depend on which value
/// failed to resolve: a 422, `ASSIGNMENT_UNRESOLVED` at the edge's own field,
/// the decision sentence, no task mentioned, and the document where it was.
async fn refused_decision(
    app: &TestApp,
    approver: &str,
    document_id: Uuid,
    action: &str,
    path: &str,
) -> String {
    let task = open_task_of(app, document_id).await;
    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(approver),
            json!({ "action": action }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    let detail = &refused.body["error"]["details"][0];
    assert_eq!(detail["code"], "ASSIGNMENT_UNRESOLVED", "{detail}");
    assert_eq!(detail["path"], path, "{detail}");

    let message = detail["message"].as_str().expect("a message").to_owned();
    assert!(
        message
            .contains("Nobody satisfies this edge's `allowedBy`, so nobody may take this decision"),
        "{message}"
    );
    assert!(
        !message.contains("task"),
        "a decision raising no task was told about one: {message}"
    );

    assert_eq!(stored_status(app, document_id).await, "PENDING_APPROVAL");

    message
}

/// Publishes `definition`, binds it to a new type, and submits a draft of it.
async fn submitted(app: &TestApp, token: &str, definition: Value, type_code: &str) -> Uuid {
    let workflow = publish_workflow(app, token, definition).await;
    let type_id = document_type(app, token, type_code, Some(workflow)).await;
    let id = draft(app, token, type_id).await;

    let submitted = submit(app, token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    id
}

/// **A `ROLE` edge whose role is gone** ([#534]).
///
/// The APPROVE edge leads to `COMPLETED`, which raises no task, and its role is
/// deleted in SQL after the task was raised — the state only a pre-**D-89**
/// delete leaves, and verification record 18's probe P2. The refusal used to
/// say *"The task this transition would create would be assigned to nobody"*,
/// about a task that was never going to exist.
///
/// **Seen red** against `assignment::permits` asking `Question::Assignee`
/// instead of `Question::Decider`: the message names a task.
///
/// [#534]: https://github.com/sujanto-gaws/kelir/issues/534
#[tokio::test]
async fn a_decision_allowed_by_a_role_that_is_gone_is_refused_for_the_decision() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let edge_role = given_bare_role(&app, "WF-EDGE-GONE").await;
    let approver = approver(&app, "wf.edgegone").await;

    let id = submitted(
        &app,
        &token,
        split_control_workflow("wf_edge_gone_later", "WF-EDGE-GONE"),
        "PR_EDGE_GONE_LATER",
    )
    .await;

    sqlx::query("UPDATE roles SET deleted_at = now() WHERE id = $1")
        .bind(edge_role)
        .execute(&app.pool)
        .await
        .expect("delete the edge's role behind the API's back");

    let message = refused_decision(
        &app,
        &approver,
        id,
        "APPROVE",
        "transitions.MANAGER_APPROVAL.APPROVE.allowedBy.roleCode",
    )
    .await;
    assert!(
        message.starts_with("`WF-EDGE-GONE` is not a live role in this tenant. "),
        "{message}"
    );
}

/// **A `USER` edge whose user is deactivated** ([#534]).
///
/// Reachable through the API, unlike the role case: `hold_deciding_roles` reads
/// only `ROLE` and `DEPARTMENT_ROLE` edges, so the submit raises the task, and
/// `DELETE /identity/users/{id}` counts no open work before it deactivates. The
/// refusal is `direct`'s `User` branch.
///
/// **Seen red** against that branch's `unresolvable` hard-coded to
/// `Question::Assignee`.
///
/// [#534]: https://github.com/sujanto-gaws/kelir/issues/534
#[tokio::test]
async fn a_decision_allowed_by_a_user_who_is_gone_is_refused_for_the_decision() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let approver = approver(&app, "wf.edgeuser.approver").await;
    let edge_user = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "wf.edgeuser",
        "wf.edgeuser@example.test",
        common::ADMIN_PASSWORD,
        &[],
    )
    .await;

    let mut definition = role_workflow("wf_edge_user_gone");
    definition["transitions"][0]["allowedBy"] = json!(format!("USER:{edge_user}"));
    let id = submitted(&app, &token, definition, "PR_EDGE_USER_GONE").await;

    let deactivated = app
        .delete(&format!("/api/v1/identity/users/{edge_user}"), Some(&token))
        .await;
    assert!(
        deactivated.status.is_success(),
        "the API refused to deactivate the edge's user: {}",
        deactivated.body
    );

    let message = refused_decision(
        &app,
        &approver,
        id,
        "APPROVE",
        "transitions.MANAGER_APPROVAL.APPROVE.allowedBy.userId",
    )
    .await;
    assert!(
        message.starts_with(&format!(
            "user {edge_user} is not a live user in this tenant. "
        )),
        "{message}"
    );
}

/// **A `DEPARTMENT_ROLE` edge whose department code is gone** ([#534]).
///
/// The role is live, so `hold_deciding_roles` lets the submit through; the
/// department is looked up only when the edge is resolved. The refusal is
/// `direct`'s department-code branch.
///
/// **Seen red** against that branch's `unresolvable` hard-coded to
/// `Question::Assignee`.
///
/// [#534]: https://github.com/sujanto-gaws/kelir/issues/534
#[tokio::test]
async fn a_decision_allowed_by_a_department_that_is_gone_is_refused_for_the_decision() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let approver = approver(&app, "wf.edgedept").await;
    let department = department(&app, "DEPT-EDGE-GONE", "Gone").await;

    let mut definition = role_workflow("wf_edge_dept_gone");
    definition["transitions"][0]["allowedBy"] = json!({
        "assigneeType": "DEPARTMENT_ROLE",
        "roleCode": APPROVER_ROLE,
        "departmentScope": "DEPT-EDGE-GONE",
    });
    let id = submitted(&app, &token, definition, "PR_EDGE_DEPT_GONE").await;

    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(department)
        .execute(&app.pool)
        .await
        .expect("delete the edge's department");

    let message = refused_decision(
        &app,
        &approver,
        id,
        "APPROVE",
        "transitions.MANAGER_APPROVAL.APPROVE.allowedBy.departmentScope",
    )
    .await;
    assert!(
        message.starts_with("`DEPT-EDGE-GONE` is not a live department in this tenant. "),
        "{message}"
    );
}

/// **A `REQUESTED_DEPARTMENT` edge on a document that names none** ([#534]).
///
/// The draft sets no requested department, and nothing before the decision
/// reads the edge's scope. The refusal is `normalize`'s, before any lookup.
///
/// **Seen red** against the `REQUESTED_DEPARTMENT` arm's `unresolvable`
/// hard-coded to `Question::Assignee`.
///
/// [#534]: https://github.com/sujanto-gaws/kelir/issues/534
#[tokio::test]
async fn a_decision_allowed_by_a_requested_department_there_is_none_of_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let approver = approver(&app, "wf.edgerequested").await;

    let mut definition = role_workflow("wf_edge_requested");
    definition["transitions"][0]["allowedBy"] = json!({
        "assigneeType": "DEPARTMENT_ROLE",
        "roleCode": APPROVER_ROLE,
        "departmentScope": "REQUESTED_DEPARTMENT",
    });
    let id = submitted(&app, &token, definition, "PR_EDGE_REQUESTED").await;

    let message = refused_decision(
        &app,
        &approver,
        id,
        "APPROVE",
        "transitions.MANAGER_APPROVAL.APPROVE.allowedBy.departmentScope",
    )
    .await;
    assert!(
        message.starts_with(
            "this document names no requested department, so REQUESTED_DEPARTMENT \
             resolves to nothing. "
        ),
        "{message}"
    );
}

/// **A `REJECT` edge whose role is gone** ([#534]): the sentence is the
/// decision's whichever decision it is, and the path names the edge taken.
///
/// **Seen red** against `assignment::permits` asking `Question::Assignee`.
///
/// [#534]: https://github.com/sujanto-gaws/kelir/issues/534
#[tokio::test]
async fn a_rejection_allowed_by_a_role_that_is_gone_is_refused_for_the_decision() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let edge_role = given_bare_role(&app, "WF-REJECT-GONE").await;
    let approver = approver(&app, "wf.rejectgone").await;

    let mut definition = role_workflow("wf_reject_gone");
    definition["transitions"][1]["allowedBy"] = json!("ROLE:WF-REJECT-GONE");
    let id = submitted(&app, &token, definition, "PR_REJECT_GONE").await;

    sqlx::query("UPDATE roles SET deleted_at = now() WHERE id = $1")
        .bind(edge_role)
        .execute(&app.pool)
        .await
        .expect("delete the edge's role behind the API's back");

    let message = refused_decision(
        &app,
        &approver,
        id,
        "REJECT",
        "transitions.MANAGER_APPROVAL.REJECT.allowedBy.roleCode",
    )
    .await;
    assert!(
        message.starts_with("`WF-REJECT-GONE` is not a live role in this tenant. "),
        "{message}"
    );
}

// ---------------------------------------------------------------------------
// DEPARTMENT_ROLE — the department half of the grant
// ---------------------------------------------------------------------------

/// A workflow whose task is offered to a role **within one named department**.
fn department_workflow(key: &str, department_code: &str) -> Value {
    let mut definition = role_workflow(key);

    definition["states"][0]["task"]["assignment"] = json!({
        "assigneeType": "DEPARTMENT_ROLE",
        "roleCode": APPROVER_ROLE,
        "departmentScope": department_code,
    });

    definition
}

/// A department, by code.
async fn department(app: &TestApp, code: &str, name: &str) -> Uuid {
    let id = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(code)
    .bind(name)
    .execute(&app.pool)
    .await
    .expect("insert the department");

    id
}

/// Scopes a user's approver grant to one department.
///
/// `user_roles.department_id` is the "optional department-scoped grant" `0002`
/// created and [JSON Workflow Schema](../../docs/schema/JSON%20Workflow%20Schema.md)
/// §5.3 names as the column `DEPARTMENT_ROLE` resolves against.
async fn scope_grant_to(app: &TestApp, username: &str, department: Uuid) {
    let updated = sqlx::query(
        "UPDATE user_roles SET department_id = $1
          WHERE user_id = (SELECT id FROM users WHERE username = $2)",
    )
    .bind(department)
    .bind(username)
    .execute(&app.pool)
    .await
    .expect("scope the grant");

    assert_eq!(
        updated.rows_affected(),
        1,
        "the approver's grant was not scoped — the fixture is not testing what it says"
    );
}

/// **A `DEPARTMENT_ROLE` task is decided by an approver from another department.**
///
/// [JSON Workflow Schema](../../docs/schema/JSON%20Workflow%20Schema.md) §5.3 is
/// explicit about what this assignee type resolves against — *"`roles` plus
/// `user_roles.department_id`, which has carried a department-scoped grant since
/// `0002`"* — and §5.1's own worked example is a `FINANCE_APPROVER` scoped to
/// `REQUESTED_DEPARTMENT`.
///
/// The resolver honours it: `assignment::resolve` looks the department up,
/// refuses a code that names no live department, and stores the id on the task
/// as `candidate_department_id`. **Nothing reads it after that.**
/// `repository::task::holds_role` filters on `user_roles` by tenant, user, role
/// and validity window and not by department, and the inbox's candidate arm
/// matches `candidate_role_id` alone. So the column is written, displayed, and
/// never enforced.
///
/// A mutation campaign over `WHERE` predicates cannot find this: the defect is
/// an **absent** predicate rather than a wrong one, and there is no clause to
/// mutate. That is why 34 mutations at 68% red went past it, and why
/// [record 08](../../projects/verifications/08.%20Sprint%2010%20Independent%20Pass.md)
/// exists.
///
/// **Quarantined red for one commit, and lifted by the fix.** It was committed
/// failing so the defect was executable rather than only described — the
/// quarantine `identity_users.rs` used for the tenant boundary — and the
/// `#[ignore]` named #225 closing as the condition. That has happened;
/// `a_department_scoped_task_is_decidable_by_that_department` is the positive
/// case it asked for, so the fix cannot be "refuse everyone".
///
/// **Seen red** (coding standard §2.9) against `holds_role`'s department
/// predicate removed: the Procurement approver decides Finance's task and the
/// document reaches `COMPLETED`, which is the 200 this asserts is a 403.
#[tokio::test]
async fn a_department_scoped_task_is_not_decidable_from_another_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let finance = department(&app, "DEPT-FIN", "Finance").await;
    let procurement = department(&app, "DEPT-PROC", "Procurement").await;

    // The task is offered to the approver role *in Finance*.
    let workflow = publish_workflow(
        &app,
        &token,
        department_workflow("wf_department_scope", "DEPT-FIN"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_DEPT_SCOPE", Some(workflow)).await;

    // This approver holds the role, but their grant is Procurement's.
    let outsider = approver(&app, "wf.procurement").await;
    scope_grant_to(&app, "wf.procurement", procurement).await;

    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    // The resolver did its half: the task carries Finance.
    let carried: Option<Uuid> =
        sqlx::query_scalar("SELECT candidate_department_id FROM workflow_tasks WHERE id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("read the task's department");
    assert_eq!(
        carried,
        Some(finance),
        "the assignment did not record the department it resolved"
    );

    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&outsider),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "an approver whose grant is Procurement's decided a task scoped to Finance: {}",
        refused.body
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");
}

/// The other half of [#225](https://github.com/sujanto-gaws/kelir/issues/225):
/// **the approver the definition meant can still decide.**
///
/// Without this the fix passes its own negative test by refusing everybody,
/// which would turn an authorization gap into a stalled process — the outcome
/// [JWSS §5.3](../../docs/schema/JSON%20Workflow%20Schema.md) refuses assignee
/// types at *save* time to avoid.
#[tokio::test]
async fn a_department_scoped_task_is_decidable_by_that_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let finance = department(&app, "DEPT-FIN", "Finance").await;

    let workflow = publish_workflow(
        &app,
        &token,
        department_workflow("wf_department_right", "DEPT-FIN"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_DEPT_RIGHT", Some(workflow)).await;

    let insider = approver(&app, "wf.finance").await;
    scope_grant_to(&app, "wf.finance", finance).await;

    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&insider),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_eq!(
        decided.status,
        StatusCode::OK,
        "the department's own approver was refused their task: {}",
        decided.body
    );
    assert_eq!(stored_status(&app, id).await, "COMPLETED");
}

/// **A department an open task is offered within is refused rather than
/// retired, and retires once the task is decided** ([#902], the product
/// owner's ruling of 2026-12-09).
///
/// The task carries Finance as `candidate_department_id`. Before the fix the
/// delete counted only sub-departments, users and employee profiles, so it
/// answered 204 and left an open task offered within a department no read
/// returns. The approver's grant is tenant-wide, which `holds_role` lets decide
/// a department's task, so no grant names Finance and the task is the only
/// thing the refusal can be counting.
///
/// **Seen red** before the fix: `204 No Content` where the 409 is asserted.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_department_an_open_task_names_is_refused_until_the_task_is_closed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let finance = department(&app, "DEPT-FIN-OPEN", "Finance").await;

    let workflow = publish_workflow(
        &app,
        &token,
        department_workflow("wf_department_open", "DEPT-FIN-OPEN"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_DEPT_OPEN", Some(workflow)).await;
    let approver = approver(&app, "wf.anywhere").await;

    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    let uri = format!("/api/v1/organization/departments/{finance}");

    let refused = app.send(Method::DELETE, &uri, Some(&token), None).await;
    assert_eq!(
        refused.status,
        StatusCode::CONFLICT,
        "retiring it would strand the open task offered within it; body {}",
        refused.body
    );
    assert_eq!(refused.error_code(), Some("CONFLICT"));
    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message");
    assert!(
        message.contains("0 live department-scoped role grant(s)")
            && message.contains("1 open task(s)"),
        "the refusal names what still points at it: {message}"
    );

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    let retired = app.send(Method::DELETE, &uri, Some(&token), None).await;
    assert_eq!(retired.status, StatusCode::NO_CONTENT, "{}", retired.body);
}

/// **A cancelled task does not block the delete** ([#902] criterion 3). The
/// task offered within Finance is set `CANCELLED` in the row, since nothing in
/// this build cancels a task through the API; only `CREATED`, `ASSIGNED` and
/// `IN_PROGRESS` count as open (`uq_workflow_tasks_open_per_instance`), so the
/// department retires.
///
/// Not red before the fix: nothing blocked the delete then. It is the other
/// half of the open-task test above, holding the statuses that do not count.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_department_whose_only_task_is_cancelled_is_retired() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let finance = department(&app, "DEPT-FIN-CANCEL", "Finance").await;
    let workflow = publish_workflow(
        &app,
        &token,
        department_workflow("wf_department_cancel", "DEPT-FIN-CANCEL"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_DEPT_CANCEL", Some(workflow)).await;
    approver(&app, "wf.cancelled").await;

    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    sqlx::query("UPDATE workflow_tasks SET status = 'CANCELLED' WHERE id = $1")
        .bind(task)
        .execute(&app.pool)
        .await
        .expect("cancel the task");

    let retired = app
        .send(
            Method::DELETE,
            &format!("/api/v1/organization/departments/{finance}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(retired.status, StatusCode::NO_CONTENT, "{}", retired.body);
}

/// **Each open task status blocks the delete, and each other status does
/// not** ([#902] criteria 2 and 3). The open set is `CREATED`, `ASSIGNED` and
/// `IN_PROGRESS`, the set `0025_workflow.sql`'s
/// `uq_workflow_tasks_open_per_instance` calls open; `COMPLETED`, `DELEGATED`,
/// `ESCALATED` and `CANCELLED` are not. One task offered within Finance is
/// moved through every status in the row. An open one is refused with the
/// task counted; a closed one retires the department, which is then restored
/// in the row for the next status.
///
/// test-engineer, gate 6: **seen red** against the open set with `ASSIGNED`
/// dropped, with `IN_PROGRESS` dropped, and with `DELEGATED` added (a 204 or a
/// 409 where the other is asserted). The builder's tests held only the
/// submitted task's own status, `COMPLETED` and `CANCELLED`.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn every_open_task_status_blocks_the_delete_and_no_other_does() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let finance = department(&app, "DEPT-FIN-STATUS", "Finance").await;
    let workflow = publish_workflow(
        &app,
        &token,
        department_workflow("wf_department_status", "DEPT-FIN-STATUS"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_DEPT_STATUS", Some(workflow)).await;
    approver(&app, "wf.status").await;

    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;
    let uri = format!("/api/v1/organization/departments/{finance}");

    for (status, open) in [
        ("CREATED", true),
        ("ASSIGNED", true),
        ("IN_PROGRESS", true),
        ("COMPLETED", false),
        ("DELEGATED", false),
        ("ESCALATED", false),
        ("CANCELLED", false),
    ] {
        sqlx::query("UPDATE workflow_tasks SET status = $2 WHERE id = $1")
            .bind(task)
            .bind(status)
            .execute(&app.pool)
            .await
            .expect("set the task's status");

        let answered = app.send(Method::DELETE, &uri, Some(&token), None).await;

        if open {
            assert_eq!(
                answered.status,
                StatusCode::CONFLICT,
                "{status}: an open task did not block the delete: {}",
                answered.body
            );
            let message = answered.body["error"]["message"]
                .as_str()
                .unwrap_or_default();
            assert!(message.contains("1 open task(s)"), "{status}: {message}");
        } else {
            assert_eq!(
                answered.status,
                StatusCode::NO_CONTENT,
                "{status}: a closed task blocked the delete: {}",
                answered.body
            );
            sqlx::query("UPDATE departments SET deleted_at = NULL WHERE id = $1")
                .bind(finance)
                .execute(&app.pool)
                .await
                .expect("restore the department for the next status");
        }
    }
}

/// **The inbox and the decision answer the same question** (#225 AC2).
///
/// A queue that lists work the API then refuses is its own defect, so the
/// department predicate has to reach both. This asserts the listing half: the
/// outsider's inbox does not carry a task they could not decide, and the
/// insider's does.
///
/// **Seen red** against the `candidate_department_id` clause removed from
/// `repository::inbox`'s candidate arm: the Procurement approver's inbox lists
/// Finance's task.
#[tokio::test]
async fn a_department_scoped_task_is_listed_only_to_that_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let finance = department(&app, "DEPT-FIN", "Finance").await;
    let procurement = department(&app, "DEPT-PROC", "Procurement").await;

    let workflow = publish_workflow(
        &app,
        &token,
        department_workflow("wf_department_inbox", "DEPT-FIN"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_DEPT_INBOX", Some(workflow)).await;

    let insider = approver(&app, "wf.fin.inbox").await;
    scope_grant_to(&app, "wf.fin.inbox", finance).await;
    let outsider = approver(&app, "wf.proc.inbox").await;
    scope_grant_to(&app, "wf.proc.inbox", procurement).await;

    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    let listed = |body: &Value| -> bool {
        body["data"]
            .as_array()
            .expect("the inbox is a list")
            .iter()
            .any(|row| row["id"] == json!(task.to_string()))
    };

    let theirs = app.get("/api/v1/tasks", Some(&outsider)).await;
    assert_eq!(theirs.status, StatusCode::OK, "{}", theirs.body);
    assert!(
        !listed(&theirs.body),
        "Procurement's approver was offered Finance's task: {}",
        theirs.body
    );

    let ours = app.get("/api/v1/tasks", Some(&insider)).await;
    assert_eq!(ours.status, StatusCode::OK, "{}", ours.body);
    assert!(
        listed(&ours.body),
        "Finance's approver was not offered their own task: {}",
        ours.body
    );
}

/// **Only the task's assignee, or a holder of the role it is offered to, may
/// decide it** ([#177] AC5).
///
/// The third party below holds `workflow:task:execute` and not the role, which
/// is the distinction that matters: the permission says they may work tasks at
/// all, and the row says whether *this* one is theirs.
///
/// **Seen red** against `domain::task::refuse_unless_theirs` returning `Ok(())`
/// unconditionally: the stranger decides somebody else's approval and the
/// permission test in this file stays green, because a suite that only ever
/// calls with the assignee cannot tell the two apart.
#[tokio::test]
async fn a_third_party_holding_the_permission_cannot_decide_somebody_elses_task() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver = approver(&app, "wf.rightful").await;

    // Everything the approver has, except the approver role.
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "WF-BYSTANDER",
        &[
            "workflow:task:read",
            "workflow:task:execute",
            "workflow:instance:read",
            "document:read",
        ],
    )
    .await;
    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "wf.bystander",
        "wf.bystander@example.test",
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;
    let bystander = app.sign_in("wf.bystander", common::ADMIN_PASSWORD).await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_third_party")).await;
    let type_id = document_type(&app, &token, "PR_THIRD_PARTY", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&bystander),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "a third party decided somebody else's approval: {}",
        refused.body
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");

    // And the rightful holder can, so the refusal above is about the row rather
    // than about the endpoint refusing everybody — the gate §2.9 warns about.
    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
}

/// **An action the definition does not offer is a 422, not a 409.**
///
/// The request names something the process cannot do *from where it is*, which
/// is a property of the payload against the resource; a 409 is what a concurrent
/// change earns. The same split `DocumentStatus::check_move_to` makes one module
/// over, and a caller fixes the two differently.
#[tokio::test]
async fn an_action_the_definition_does_not_offer_names_the_ones_it_does() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver = approver(&app, "wf.limited").await;

    // A workflow that can only be rejected from its first state.
    let definition = json!({
        "workflowKey": "wf_reject_only",
        "version": "1.0.0",
        "name": "Reject only",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Decide",
                        "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } } },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true },
            { "code": "CANCELLED", "name": "Cancelled", "mapsToDocumentStatus": "CANCELLED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
            { "from": "MANAGER_APPROVAL", "to": "CANCELLED", "action": "CANCEL",
              "allowedBy": "OWNER" }
        ]
    });

    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_REJECT_ONLY", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );

    let body = refused.body.to_string();
    assert!(body.contains("NO_SUCH_TRANSITION"), "{body}");
    assert!(
        body.contains("REJECT"),
        "the refusal must name what is possible from here: {body}"
    );
}

// ---------------------------------------------------------------------------
// #187 — the binding, checked against a definition that exists and is published
// ---------------------------------------------------------------------------

/// **A binding must name a definition that exists and is `ACTIVE`**
/// ([#187] AC2).
///
/// Both refusals, because they are different problems: an id that names nothing
/// is a typo, and a draft is a workflow somebody has not finished. A draft bound
/// to a type could still change under documents already routed by it, which is
/// what publication exists to prevent — `check_bindings`' `NOT_PUBLISHED` arm,
/// restated for the other artefact.
///
/// **Seen red** against `service::check_workflow_bindings` returning `Ok(())`
/// before its loop: a document type is bound to a workflow that does not exist,
/// and the failure surfaces at somebody's submit as a 500.
#[tokio::test]
async fn a_type_cannot_bind_a_workflow_that_does_not_exist_or_is_a_draft() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let missing = app
        .post(
            "/api/v1/document-types",
            Some(&token),
            json!({
                "typeCode": "PR_BAD_BINDING",
                "name": "PR_BAD_BINDING",
                "workflows": [{ "workflowDefinitionId": Uuid::now_v7() }],
            }),
        )
        .await;

    assert_eq!(
        missing.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        missing.body
    );
    assert_eq!(
        missing.body["error"]["details"][0]["code"], "NOT_FOUND",
        "{}",
        missing.body
    );
    assert_eq!(
        missing.body["error"]["details"][0]["path"], "workflows.0.workflowDefinitionId",
        "{}",
        missing.body
    );

    // A draft: it exists, and binding it would bind a definition that can still
    // change under documents already routed by it.
    let created = app
        .post(
            "/api/v1/workflow/definitions",
            Some(&token),
            json!({
                "workflowKey": "wf_draft_binding",
                "name": "Draft",
                "definition": role_workflow("wf_draft_binding"),
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let draft_id = id_of(&created.body["data"]);

    let refused = app
        .post(
            "/api/v1/document-types",
            Some(&token),
            json!({
                "typeCode": "PR_DRAFT_BINDING",
                "name": "PR_DRAFT_BINDING",
                "workflows": [{ "workflowDefinitionId": draft_id }],
            }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a draft workflow was bound to a document type: {}",
        refused.body
    );
    assert_eq!(
        refused.body["error"]["details"][0]["code"], "NOT_PUBLISHED",
        "{}",
        refused.body
    );

    // And a published one binds, so the two refusals above are not green because
    // every binding is refused.
    let published = publish_workflow(&app, &token, role_workflow("wf_good_binding")).await;
    let accepted = app
        .post(
            "/api/v1/document-types",
            Some(&token),
            json!({
                "typeCode": "PR_GOOD_BINDING",
                "name": "PR_GOOD_BINDING",
                "workflows": [{ "workflowDefinitionId": published }],
            }),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::CREATED, "{}", accepted.body);
}

/// **A definition with running approvals cannot be retired.**
///
/// `delete_type`'s decision one module over, and for its reason: an instance
/// *is* its definition, so retiring one under a running approval leaves that
/// approval unable to move.
#[tokio::test]
async fn a_workflow_with_running_approvals_cannot_be_retired() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_in_use")).await;
    let spare = publish_workflow(&app, &token, role_workflow("wf_spare")).await;
    let type_id = document_type(&app, &token, "PR_IN_USE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let refused = app
        .delete(
            &format!("/api/v1/workflow/definitions/{workflow}"),
            Some(&token),
        )
        .await;

    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);

    // The unused one retires, so the refusal is about the running approval
    // rather than about deletion being broken.
    let deleted = app
        .delete(
            &format!("/api/v1/workflow/definitions/{spare}"),
            Some(&token),
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);
}

// ---------------------------------------------------------------------------
// Closing what the mutation campaign found nothing held
// ---------------------------------------------------------------------------

/// **A stale move writes nothing** (M11).
///
/// `move_state` carries `AND current_state = $3` so that two callers who both
/// chose a transition from one state produce one update of one row and one
/// update of none. The campaign found the predicate unheld, and the reason is a
/// **gate**: every decision reaches it through `workflow_tasks`' own
/// `status IN (…)` guard, which refuses the loser one statement earlier. One
/// test appeared to cover both and covered the first.
///
/// So this drives the repository, where the task guard is not in the way — the
/// shape `documents_status.rs`'s `a_stale_transition_writes_nothing` uses one
/// module over, and for the identical reason.
///
/// **Seen red** against the predicate defeated: the stale move updates one row
/// and the instance is put into a state the definition does not reach from where
/// it actually was.
#[tokio::test]
async fn a_stale_move_writes_nothing() {
    use kelir_backend::modules::workflow::domain::InstanceOutcome;
    use kelir_backend::modules::workflow::repository::instance as instance_repo;

    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_stale")).await;
    let type_id = document_type(&app, &token, "PR_STALE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let (instance_id, state, _) = instance_of(&app, id).await.expect("an instance");
    assert_eq!(state, "MANAGER_APPROVAL");

    let mut transaction = app.pool.begin().await.expect("a transaction");

    // The first move wins, from the state the instance is actually in.
    let won = instance_repo::move_state(
        &mut transaction,
        fixtures::SYSTEM_TENANT_ID,
        &instance_repo::StateMove {
            id: instance_id,
            from: "MANAGER_APPROVAL",
            to: "COMPLETED",
            final_state: true,
            outcome: Some(InstanceOutcome::Approved),
        },
        None,
    )
    .await
    .expect("the move runs");
    assert_eq!(won, 1);

    // The second was decided against `MANAGER_APPROVAL` too, and the process has
    // left it. It must write nothing rather than overwrite the first decision.
    let lost = instance_repo::move_state(
        &mut transaction,
        fixtures::SYSTEM_TENANT_ID,
        &instance_repo::StateMove {
            id: instance_id,
            from: "MANAGER_APPROVAL",
            to: "REJECTED",
            final_state: true,
            outcome: Some(InstanceOutcome::Rejected),
        },
        None,
    )
    .await
    .expect("the stale move runs");

    assert_eq!(
        lost, 0,
        "a decision taken against a state the process had left overwrote the one that won"
    );

    transaction.commit().await.expect("commit");

    let (_, state, _) = instance_of(&app, id).await.expect("the instance");
    assert_eq!(
        state, "COMPLETED",
        "the losing move changed the state anyway"
    );
}

/// **A final state ends the instance whatever its status maps to.**
///
/// Found by re-reading `fire` against `move_state`: `isFinal` and the outcome
/// were one argument, so a final state mapping to `IN_REVIEW` — which the JWSS
/// meta-schema permits — left the instance `RUNNING` in a state nothing can
/// leave. It would hold the one-live-instance index against its document
/// forever, and the document could never be transitioned by hand either, because
/// the seam refuses while a process is live.
///
/// **Seen red** against `move_state`'s `$5` reverted to the outcome: the
/// instance is `RUNNING` after entering a final state, and `is_live()` is true.
#[tokio::test]
async fn a_final_state_ends_the_instance_whatever_its_status_maps_to() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver = approver(&app, "wf.finality").await;

    // `REVIEWED` is final and maps to `IN_REVIEW`, which yields no outcome.
    let definition = json!({
        "workflowKey": "wf_finality",
        "version": "1.0.0",
        "name": "Ends in review",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Decide",
                        "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } } },
            { "code": "REVIEWED", "name": "Reviewed", "mapsToDocumentStatus": "IN_REVIEW",
              "isFinal": true },
            { "code": "CANCELLED", "name": "Cancelled", "mapsToDocumentStatus": "CANCELLED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "REVIEWED", "action": "APPROVE",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
            { "from": "MANAGER_APPROVAL", "to": "CANCELLED", "action": "REJECT",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") }
        ]
    });

    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_FINALITY", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    let (_, state, status) = instance_of(&app, id).await.expect("the instance");

    assert_eq!(state, "REVIEWED");
    assert_eq!(
        status, "COMPLETED",
        "an instance in a final state was left running, so nothing could ever move it \
         and its document could never be transitioned by hand either"
    );
    assert_eq!(stored_status(&app, id).await, "IN_REVIEW");
}

/// **A document type bound to a deprecated workflow refuses the submit rather
/// than starting one.**
///
/// #187 refuses a *binding* to anything but an `ACTIVE` definition, and a
/// definition can be deprecated afterwards — at which point every later
/// submission of that type would start a process against a revision nobody
/// stands behind. `engine::start`'s documentation claimed this check and the
/// code did not make it, which a re-read found.
///
/// **Approvals already running are unaffected**, and that is the other half of
/// the decision: an instance pins its revision, so refusing at the decision
/// would strand every approval in flight the moment an administrator retired the
/// workflow.
///
/// **Seen red** against `engine::start` with the status check removed: the
/// submit succeeds and a process starts against a `DEPRECATED` definition.
#[tokio::test]
async fn a_deprecated_workflow_refuses_the_submit_and_leaves_running_approvals_alone() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver = approver(&app, "wf.deprecated").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_deprecated")).await;
    let type_id = document_type(&app, &token, "PR_DEPRECATED", Some(workflow)).await;

    // One approval already running against it.
    let running = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, running).await.status, StatusCode::OK);

    sqlx::query("UPDATE workflow_definitions SET status = 'DEPRECATED' WHERE id = $1")
        .bind(workflow)
        .execute(&app.pool)
        .await
        .expect("deprecate the definition");

    // A new document of that type cannot start one.
    let next = draft(&app, &token, type_id).await;
    let refused = submit(&app, &token, next).await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a process started against a deprecated definition: {}",
        refused.body
    );
    assert!(
        refused.body.to_string().contains("WORKFLOW_NOT_PUBLISHED"),
        "{}",
        refused.body
    );
    assert_eq!(
        stored_status(&app, next).await,
        "DRAFT",
        "the whole submit must roll back"
    );

    // And the approval already in flight is still decidable, because it pinned
    // the revision it started against.
    let task = open_task_of(&app, running).await;
    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_eq!(
        decided.status,
        StatusCode::OK,
        "deprecating a workflow stranded an approval that was already running: {}",
        decided.body
    );
    assert_eq!(stored_status(&app, running).await, "COMPLETED");
}

// ---------------------------------------------------------------------------
// The decision comment (#182, FR-TASK-006), and `requiresComment` (JWSS §4.1)
// ---------------------------------------------------------------------------

/// A workflow whose `REJECT` edge demands a reason and whose `APPROVE` does not.
///
/// **The asymmetry is the subject.** A definition that marked both would let a
/// test pass against an implementation that required a comment for every
/// decision, which is the hard-coded rule JWSS §4.1 exists to avoid — so the two
/// edges differ, and the tests below assert on both.
fn comment_workflow(key: &str) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Approval with a reason",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Decide",
                        "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
            { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}"), "requiresComment": true }
        ]
    })
}

/// **One comment, three rows, one transaction** (#182 AC1, AC2).
///
/// The reason an approver gives lands on the task, on the formal decision record
/// and on the history — and the three are asserted separately rather than
/// through the response, because what this item is about is what is durable.
/// The history is the one a person reads, which is why AC2 names it.
///
/// **Seen red** against `repository::history::record` binding `None` for
/// `comment`: the task and the decision record carry the reason, the two
/// assertions above pass, and the account somebody actually opens is blank.
///
/// That mutation rather than the more obvious one — `None` in the
/// `DecisionProvenance` — because the obvious one is not isolating. `fire`
/// reads the same field to enforce `requiresComment`, so blanking it there
/// makes this test fail at the decision with a 422 and says nothing about
/// whether the history was written.
#[tokio::test]
async fn a_decision_comment_reaches_the_task_the_record_and_the_history() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.commenter").await;

    let workflow = publish_workflow(&app, &token, comment_workflow("wf_comment")).await;
    let type_id = document_type(&app, &token, "PR_COMMENT", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({
                "action": "REJECT",
                "comment": "  The figure does not match the quotation.  "
            }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    // Trimmed on the way in, so the stored value is the sentence rather than the
    // sentence plus whatever the textarea kept around it.
    let expected = "The figure does not match the quotation.";

    let on_task: Option<String> =
        sqlx::query_scalar("SELECT comment FROM workflow_tasks WHERE id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("read the task");
    assert_eq!(
        on_task.as_deref(),
        Some(expected),
        "the task kept no reason"
    );

    let on_record: Option<String> =
        sqlx::query_scalar("SELECT comment FROM approval_decisions WHERE task_id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("read the decision record");
    assert_eq!(
        on_record.as_deref(),
        Some(expected),
        "the formal decision record kept no reason"
    );

    // AC2, and the one that matters most: the reason is visible where the
    // decision is, through the API a person's screen reads.
    let history = history_of(&app, &token, id).await;
    let rows = history["data"].as_array().expect("a list");
    let moved = rows.last().expect("the decision's row");

    assert_eq!(moved["action"], "REJECT");
    assert_eq!(
        moved["comment"], expected,
        "the history does not carry the reason: {history}"
    );
}

/// **A required comment is refused, and the refusal names the field** (AC4).
///
/// A 422 rather than a 409 or a 403: nothing has changed underneath the caller
/// and they may take this edge — what is missing is something they can supply.
/// The path is `comment`, which is what makes the server's refusal and the
/// screen's the same rule expressed twice rather than two rules.
///
/// **Seen red** against `engine::fire` with the `requires_comment` check
/// removed: the rejection is recorded with no reason on it, which is precisely
/// the outcome the Sprint 10 construction plan §7.5 named as this item's cost.
#[tokio::test]
async fn a_transition_that_requires_a_reason_refuses_a_decision_without_one() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.silent").await;

    let workflow = publish_workflow(&app, &token, comment_workflow("wf_comment_required")).await;
    let type_id = document_type(&app, &token, "PR_COMMENT_REQUIRED", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "REJECT" }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a rejection was recorded with no reason on it: {}",
        refused.body
    );

    let body = refused.body.to_string();
    assert!(body.contains("COMMENT_REQUIRED"), "{body}");
    assert!(
        body.contains("MANAGER_APPROVAL") && body.contains("REJECT"),
        "the refusal must say which decision wanted a reason: {body}"
    );

    // Nothing happened. The refusal is raised inside the transaction, so the
    // task is still open and the document has not moved — a refusal that left
    // the task completed would be worse than the missing comment.
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");
    assert_eq!(open_task_of(&app, id).await, task);

    // And a whitespace-only comment is the same as none, which is the rule that
    // stops the requirement being satisfied by the space bar.
    let blank = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "REJECT", "comment": "   \n  " }),
        )
        .await;
    assert_eq!(
        blank.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a box full of spaces satisfied a required reason: {}",
        blank.body
    );

    // The same edge, with a reason, goes through — so the refusal above is about
    // the missing comment rather than about the edge refusing everybody, which
    // is the gate coding standard §2.9 warns about.
    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "REJECT", "comment": "Duplicate of PR-2026-000004." }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(stored_status(&app, id).await, "REJECTED");
}

/// **A reason that shows nothing is no reason** ([#797]).
///
/// Blank is `is_blank_text`, so a comment of U+200B or U+FEFF alone is absent,
/// as a whitespace-only one is. Before #797 such a comment satisfied the
/// `requiresComment` edge and was stored as the reason: a rejection whose
/// reason nobody can read.
///
/// **Seen red** against e695d3b: the U+200B comment answered 200 and the
/// document moved to `REJECTED`.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_required_reason_that_shows_nothing_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.invisible").await;

    let workflow = publish_workflow(&app, &token, comment_workflow("wf_comment_invisible")).await;
    let type_id = document_type(&app, &token, "PR_COMMENT_INVISIBLE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    for comment in ["\u{200B}", " \u{FEFF}\u{200B}\n"] {
        let refused = app
            .post(
                &format!("/api/v1/workflow/tasks/{task}/decision"),
                Some(&approver_token),
                json!({ "action": "REJECT", "comment": comment }),
            )
            .await;

        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{comment:?} satisfied a required reason: {}",
            refused.body
        );
        assert!(
            refused.body.to_string().contains("COMMENT_REQUIRED"),
            "{comment:?}: {}",
            refused.body
        );
        assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");
        assert_eq!(open_task_of(&app, id).await, task);
    }
}

/// **An optional reason that shows nothing is stored as no reason** ([#797]).
///
/// The unmarked `APPROVE` edge takes the decision, and the task and the
/// decision record hold NULL, not the invisible character, exactly as they do
/// for a whitespace-only comment.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn an_optional_reason_that_shows_nothing_is_stored_as_none() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.invisible.optional").await;

    let workflow = publish_workflow(
        &app,
        &token,
        comment_workflow("wf_comment_invisible_optional"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_COMMENT_INVISIBLE_OPT", Some(workflow)).await;

    for comment in ["\u{FEFF}", "  \t "] {
        let id = draft(&app, &token, type_id).await;
        assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
        let task = open_task_of(&app, id).await;

        let decided = app
            .post(
                &format!("/api/v1/workflow/tasks/{task}/decision"),
                Some(&approver_token),
                json!({ "action": "APPROVE", "comment": comment }),
            )
            .await;
        assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

        let on_task: Option<String> =
            sqlx::query_scalar("SELECT comment FROM workflow_tasks WHERE id = $1")
                .bind(task)
                .fetch_one(&app.pool)
                .await
                .expect("read the task");
        assert_eq!(on_task, None, "{comment:?} was stored on the task");

        let on_record: Option<String> =
            sqlx::query_scalar("SELECT comment FROM approval_decisions WHERE task_id = $1")
                .bind(task)
                .fetch_one(&app.pool)
                .await
                .expect("read the decision record");
        assert_eq!(on_record, None, "{comment:?} was stored on the record");
    }
}

/// **An edge the definition did not mark takes a decision with no reason** (AC4).
///
/// The other half of the asymmetry, and the reason it is a separate test: an
/// implementation that required a comment for every decision would pass the one
/// above. The `APPROVE` edge of [`comment_workflow`] is unmarked, and a comment
/// given anyway is still recorded — optional does not mean discarded.
#[tokio::test]
async fn an_unmarked_transition_needs_no_reason_and_still_keeps_one() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.optional").await;

    let workflow = publish_workflow(&app, &token, comment_workflow("wf_comment_optional")).await;
    let type_id = document_type(&app, &token, "PR_COMMENT_OPTIONAL", Some(workflow)).await;

    // No reason at all, on the edge that does not ask for one.
    let bare = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, bare).await.status, StatusCode::OK);

    let bare_task = open_task_of(&app, bare).await;
    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{bare_task}/decision"),
            Some(&approver_token),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(
        decided.status,
        StatusCode::OK,
        "an unmarked edge demanded a reason: {}",
        decided.body
    );
    assert_eq!(stored_status(&app, bare).await, "COMPLETED");

    // And one given anyway on the same edge is kept.
    let told = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, told).await.status, StatusCode::OK);

    let told_task = open_task_of(&app, told).await;
    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{told_task}/decision"),
            Some(&approver_token),
            json!({ "action": "APPROVE", "comment": "Within the department budget." }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    let history = history_of(&app, &token, told).await;
    let rows = history["data"].as_array().expect("a list");
    assert_eq!(
        rows.last().expect("the decision's row")["comment"],
        "Within the department budget.",
        "an optional reason was discarded: {history}"
    );
}

/// **The comment is bounded, and the refusal names the field** (#182).
///
/// `workflow_tasks.comment` is `TEXT`, so nothing in the schema bounds it and a
/// caller could otherwise write an unbounded row into a table [#181] AC6 makes
/// impossible to edit or delete. A 422 naming `comment`, not a `sqlx` error
/// surfacing as a 500.
#[tokio::test]
async fn a_comment_longer_than_the_limit_is_refused_before_anything_is_written() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.verbose").await;

    let workflow = publish_workflow(&app, &token, role_workflow("wf_comment_long")).await;
    let type_id = document_type(&app, &token, "PR_COMMENT_LONG", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "APPROVE", "comment": "x".repeat(4001) }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    assert!(
        refused.body.to_string().contains("TOO_LONG"),
        "{}",
        refused.body
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");
}

/// **The task detail tells the screen which decisions need a reason** (AC4).
///
/// This is what makes *both ends agree* true by construction rather than by two
/// implementations happening to match: the definition marks the edge, the detail
/// carries the mark, and the screen reads it. A client deriving the rule for
/// itself would disagree with the server the first time a workflow marked an
/// `APPROVE` — so the payload is asserted here, on the field the screen binds
/// to.
#[tokio::test]
async fn the_task_detail_says_which_decisions_require_a_reason() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.informed").await;

    let workflow = publish_workflow(&app, &token, comment_workflow("wf_comment_detail")).await;
    let type_id = document_type(&app, &token, "PR_COMMENT_DETAIL", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let detail = app
        .get(&format!("/api/v1/tasks/{task}"), Some(&approver_token))
        .await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);

    let decisions = detail.body["data"]["decisions"]
        .as_array()
        .expect("the decisions on offer");

    let approve = decisions
        .iter()
        .find(|decision| decision["action"] == "APPROVE")
        .expect("the APPROVE edge");
    let reject = decisions
        .iter()
        .find(|decision| decision["action"] == "REJECT")
        .expect("the REJECT edge");

    assert_eq!(
        approve["requiresComment"], false,
        "an unmarked edge reported as needing a reason: {}",
        detail.body
    );
    assert_eq!(
        reject["requiresComment"], true,
        "a marked edge did not reach the screen: {}",
        detail.body
    );
}

/// **`requiresComment: true` on an `AUTO` transition is refused at save** (S12).
///
/// An `AUTO` transition fires without a caller, so an edge asking one for a
/// reason is an edge that can never fire — a stalled instance nobody is told
/// about, produced by a definition that published cleanly. It is the failure
/// **D-37** refuses two assignee types at save time to avoid, and it is refused
/// the same way and for the same reason.
#[tokio::test]
async fn an_auto_transition_cannot_demand_a_reason_nobody_can_give() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let definition = json!({
        "workflowKey": "wf_auto_comment",
        "version": "1.0.0",
        "name": "Auto with a reason",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Decide",
                        "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "AUTO",
              "requiresComment": true }
        ]
    });

    let refused = app
        .post(
            "/api/v1/workflow/definitions",
            Some(&token),
            json!({ "workflowKey": "wf_auto_comment", "name": "Auto", "definition": definition }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "an AUTO edge demanding a reason was stored: {}",
        refused.body
    );

    // And the same definition without the flag is accepted, so the refusal is
    // about `requiresComment` rather than about `AUTO`.
    let mut allowed = definition.clone();
    allowed["transitions"][0]
        .as_object_mut()
        .expect("the transition")
        .remove("requiresComment");
    allowed["workflowKey"] = json!("wf_auto_plain");

    let stored = app
        .post(
            "/api/v1/workflow/definitions",
            Some(&token),
            json!({ "workflowKey": "wf_auto_plain", "name": "Auto", "definition": allowed }),
        )
        .await;
    assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.body);
}

// ---------------------------------------------------------------------------
// The return action (#183, FR-WF-008), and the resubmission that closes the loop
// ---------------------------------------------------------------------------

/// A workflow with a return target, and the resubmission that comes back up.
///
/// `RETURNED` **declares no task**, which is JWSS §10's own shape and the reason
/// this item needed a path that fires a transition without one: the document is
/// with its author, not in anybody's queue. The `RESUBMIT` edge out of it is
/// `allowedBy: "OWNER"`, so the owner is who may send it back up — and #226's
/// `permits` is what enforces that.
///
/// `RETURN` requires a comment (#182), because *"why is this back with me"* is
/// the question return exists to answer and the definition is where that is
/// said.
fn returnable_workflow(key: &str) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Approval that can send back",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Decide",
                        "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } } },
            { "code": "RETURNED", "name": "Sent back", "mapsToDocumentStatus": "RETURNED" },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
            { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}"), "requiresComment": true },
            { "from": "MANAGER_APPROVAL", "to": "RETURNED", "action": "RETURN",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}"), "requiresComment": true },
            { "from": "RETURNED", "to": "MANAGER_APPROVAL", "action": "RESUBMIT",
              "allowedBy": "OWNER" }
        ]
    })
}

/// The document's number, straight from the row.
async fn stored_number(app: &TestApp, id: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT document_number FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("read the document number")
}

/// **The whole loop** (#183 AC1, AC4, AC5): approve is not the only way out.
///
/// A document is submitted, returned with a reason, corrected by its owner,
/// sent back up, and approved. The number is captured before the return and
/// asserted after the resubmission, because **keeping it is the outcome return
/// exists to preserve** — a document that came back with a new number would have
/// lost its place in every report and every conversation about it.
///
/// **Seen red** against `repository::document::mark_submitted` with
/// `COALESCE($3, document_number)` reduced to `$3`: the resubmission writes
/// `NULL` over the number and the document comes back up anonymous.
#[tokio::test]
async fn a_returned_document_is_corrected_resubmitted_and_keeps_its_number() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.returner").await;

    let workflow = publish_workflow(&app, &token, returnable_workflow("wf_return")).await;
    let type_id = document_type(&app, &token, "PR_RETURN", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let number = stored_number(&app, id).await.expect("a number at submit");
    let task = open_task_of(&app, id).await;

    // --- The approver sends it back, with the reason -----------------------
    let returned = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "RETURN", "comment": "The quotation is for 12 chairs, not 10." }),
        )
        .await;
    assert_eq!(returned.status, StatusCode::OK, "{}", returned.body);
    assert_eq!(returned.body["data"]["currentState"], "RETURNED");
    assert_eq!(returned.body["data"]["documentStatus"], "RETURNED");
    assert_eq!(stored_status(&app, id).await, "RETURNED");

    // **The instance is still running.** That is the whole difference between a
    // return and a rejection: nothing ended, so there is something to come back
    // to.
    let (_, state, instance_status) = instance_of(&app, id).await.expect("the instance");
    assert_eq!(state, "RETURNED");
    assert_eq!(
        instance_status, "RUNNING",
        "a return ended the process, which makes it a rejection with a softer name"
    );

    // --- AC1: it is editable again -----------------------------------------
    let corrected = app
        .put(
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            json!({ "formData": { "amount": 12000 } }),
        )
        .await;
    assert_eq!(
        corrected.status,
        StatusCode::OK,
        "a returned document could not be corrected, which makes return a rejection: {}",
        corrected.body
    );

    // --- AC5: the owner sends it back up, and the number does not move ------
    let resubmitted = submit(&app, &token, id).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);

    assert_eq!(
        stored_number(&app, id).await.as_deref(),
        Some(number.as_str()),
        "the resubmission changed the document's number, which is what return exists to avoid"
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");

    let (_, state, _) = instance_of(&app, id).await.expect("the instance");
    assert_eq!(
        state, "MANAGER_APPROVAL",
        "the resubmission did not move the process"
    );

    // --- AC4: the history says how it got here, and why ---------------------
    let history = history_of(&app, &token, id).await;
    let rows = history["data"].as_array().expect("a list");

    let sent_back = rows
        .iter()
        .find(|row| row["action"] == "RETURN")
        .unwrap_or_else(|| panic!("the return is not in the history: {history}"));

    assert_eq!(sent_back["fromState"], "MANAGER_APPROVAL");
    assert_eq!(
        sent_back["toState"], "RETURNED",
        "the target is the definition's, not inferred"
    );
    assert_eq!(
        sent_back["comment"], "The quotation is for 12 chairs, not 10.",
        "the reason a document is back with its author is the question history answers"
    );

    let came_back = rows
        .iter()
        .find(|row| row["action"] == "RESUBMIT")
        .unwrap_or_else(|| panic!("the resubmission is not in the history: {history}"));

    assert_eq!(came_back["fromState"], "RETURNED");
    assert_eq!(came_back["toState"], "MANAGER_APPROVAL");

    // **Nothing to close** (#667 AC4): this `RETURNED` declares no task, so
    // the resubmit closed none, its move names none, and the decided task
    // keeps its decision.
    let (closures, named, kept): (i64, Option<Uuid>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM workflow_task_history
                 WHERE document_id = $1 AND action = 'RESUBMIT'),
                (SELECT task_id FROM workflow_history
                 WHERE document_id = $1 AND action = 'RESUBMIT'),
                (SELECT action FROM workflow_tasks WHERE id = $2)",
    )
    .bind(id)
    .bind(task)
    .fetch_one(&app.pool)
    .await
    .expect("read what the resubmit wrote");
    assert_eq!(
        (closures, named, kept.as_deref()),
        (0, None, Some("RETURN"))
    );

    // --- And the loop closes: the new task approves ------------------------
    let next_task = open_task_of(&app, id).await;
    assert_ne!(next_task, task, "the resubmission reused the decided task");

    let approved = app
        .post(
            &format!("/api/v1/workflow/tasks/{next_task}/decision"),
            Some(&approver_token),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(approved.status, StatusCode::OK, "{}", approved.body);
    assert_eq!(stored_status(&app, id).await, "COMPLETED");
    assert_eq!(
        stored_number(&app, id).await.as_deref(),
        Some(number.as_str()),
        "the number moved somewhere in the round trip"
    );
}

/// **AC6: return is refused where the definition names no return target.**
///
/// The error envelope rather than a silent no-op, and the same 422 an
/// unavailable `APPROVE` earns — the request names an action the process cannot
/// take *from where it is*, which is a property of the payload against the
/// resource.
///
/// The second half is what makes the first mean something: the same workflow
/// takes a `REJECT` from the same task, so the refusal is about the missing
/// `RETURN` edge rather than about the task refusing everything.
#[tokio::test]
async fn return_is_refused_where_the_definition_names_no_return_target() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.noreturn").await;

    // `role_workflow` offers APPROVE and REJECT and no way back.
    let workflow = publish_workflow(&app, &token, role_workflow("wf_no_return")).await;
    let type_id = document_type(&app, &token, "PR_NO_RETURN", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "RETURN" }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a return fired against a definition with no return target: {}",
        refused.body
    );

    let body = refused.body.to_string();
    assert!(body.contains("NO_SUCH_TRANSITION"), "{body}");
    assert!(
        body.contains("APPROVE") && body.contains("REJECT"),
        "the refusal must name what is possible from here: {body}"
    );

    // Nothing happened, and the task is still there to decide.
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");
    assert_eq!(open_task_of(&app, id).await, task);

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "REJECT", "comment": "No." }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
}

/// **AC3: one decision per task, and return is not an exception.**
///
/// The same compare-and-swap #177 established, at the same concurrency, with
/// `RETURN` in the mix — which is the point: a verb that reached the write
/// through a different branch would be a verb the predicate did not cover, and
/// the failure would be two decisions recorded against one task.
///
/// **Seen red** against `repository::task::complete` with its status predicate
/// removed **and** `service::task::decide`'s locked `refuse_unless_open` gone:
/// several callers win and the winners disagree about where the process went.
///
/// **Both, and the reason is the lock.** `FOR UPDATE` serialises these callers,
/// so the second one reads a `COMPLETED` task and is refused by the service
/// before it ever reaches the statement — which is the same thing `engine::fire`
/// says about its own compare-and-swap. The statement's predicate is what still
/// holds if somebody writes a second caller that forgets the check, so removing
/// only one of the two leaves a build that is still correct.
#[tokio::test]
async fn concurrent_returns_and_approvals_still_resolve_to_one_outcome() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;

    let workflow = publish_workflow(&app, &token, returnable_workflow("wf_return_race")).await;
    let type_id = document_type(&app, &token, "PR_RETURN_RACE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;

    let mut tokens = Vec::new();
    for index in 0..CONCURRENT_CALLERS {
        tokens.push(approver(&app, &format!("wf.returner{index}")).await);
    }

    let mut handles = Vec::new();

    for (index, token) in tokens.into_iter().enumerate() {
        let app = Arc::clone(&app);
        // Every third caller sends it back; the rest approve. Both verbs reach
        // the same statement, which is what this is about.
        let body = if index % 3 == 0 {
            json!({ "action": "RETURN", "comment": "Sent back." })
        } else {
            json!({ "action": "APPROVE" })
        };

        handles.push(tokio::spawn(async move {
            app.post(
                &format!("/api/v1/workflow/tasks/{task}/decision"),
                Some(&token),
                body,
            )
            .await
        }));
    }

    let mut winners = HashSet::new();
    let mut lost = 0usize;

    for handle in handles {
        let response = handle.await.expect("a decision finished");

        match response.status {
            StatusCode::OK => {
                winners.insert(
                    response.body["data"]["currentState"]
                        .as_str()
                        .expect("a state")
                        .to_owned(),
                );
            }
            StatusCode::CONFLICT => lost += 1,
            other => panic!(
                "a decision answered {other}, which is neither winning nor losing: {}",
                response.body
            ),
        }
    }

    assert_eq!(
        winners.len(),
        1,
        "more than one caller decided one task: {winners:?}"
    );
    assert_eq!(lost, CONCURRENT_CALLERS - 1, "every loser must be told");

    // And the row agrees with the one winner, whichever verb it was.
    let recorded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE task_id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("count the decisions");
    assert_eq!(recorded, 1, "one task, one formal decision");
}

/// **A returned document is corrected, not discarded** ([#183], `is_discardable`).
///
/// The half of the editable predicate that did **not** widen. A returned
/// document has a number, a status history and a live process waiting for it, so
/// deleting it would strand the instance that returned it — and the refusal says
/// so rather than repeating "only a draft" at somebody who has just been told
/// they may edit it.
///
/// **Seen red** against `is_discardable` returning `is_editable()` **and**
/// `repository::document::soft_delete`'s `WHERE` widened to match: the delete
/// succeeds and the workflow instance is left pointing at a soft-deleted
/// document.
///
/// **Both, because either alone still refuses**, which is worth knowing rather
/// than hiding behind a one-line mutation. The service checks the predicate and
/// the statement carries its own — `soft_delete` says why it is not redundant —
/// so a build with one of them opened is still correct, and only a build with
/// both opened is the defect this asserts against.
#[tokio::test]
async fn a_returned_document_may_be_edited_and_may_not_be_deleted() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.undeletable").await;

    let workflow = publish_workflow(&app, &token, returnable_workflow("wf_return_delete")).await;
    let type_id = document_type(&app, &token, "PR_RETURN_DELETE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;
    let returned = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "RETURN", "comment": "Please attach the quotation." }),
        )
        .await;
    assert_eq!(returned.status, StatusCode::OK, "{}", returned.body);

    let refused = app
        .delete(&format!("/api/v1/documents/{id}"), Some(&token))
        .await;

    assert_eq!(
        refused.status,
        StatusCode::CONFLICT,
        "a returned document was deleted, stranding the process that returned it: {}",
        refused.body
    );
    assert!(
        refused.body.to_string().contains("RETURNED"),
        "the refusal must name where the document is: {}",
        refused.body
    );

    // Still there, and still correctable — which is the pair that makes the two
    // predicates different rather than one of them simply narrower.
    assert_eq!(stored_status(&app, id).await, "RETURNED");

    let corrected = app
        .put(
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            json!({ "title": "Twelve ergonomic chairs" }),
        )
        .await;
    assert_eq!(corrected.status, StatusCode::OK, "{}", corrected.body);
}

/// **A resubmission takes no number from the sequence** ([#183] AC5).
///
/// Stronger than *the document keeps its number*, and the failure it catches is
/// different: a submit that allocated and then discarded would leave the
/// document correct and the **sequence** short by one per correction round. On a
/// gap-tolerant rule that hole is permanent.
///
/// Asserted through the next document's number rather than through the counter,
/// because the counter is an implementation detail and the number a person sees
/// is not.
#[tokio::test]
async fn a_resubmission_does_not_consume_a_number_from_the_sequence() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.sequence").await;

    let workflow = publish_workflow(&app, &token, returnable_workflow("wf_return_sequence")).await;
    let type_id = document_type(&app, &token, "PR_RETURN_SEQ", Some(workflow)).await;

    let first = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, first).await.status, StatusCode::OK);
    let first_number = stored_number(&app, first).await.expect("a number");

    // Send it back and up again, twice, so a leak would be unmistakable.
    for round in 0..2 {
        let task = open_task_of(&app, first).await;
        let returned = app
            .post(
                &format!("/api/v1/workflow/tasks/{task}/decision"),
                Some(&approver_token),
                json!({ "action": "RETURN", "comment": format!("Round {round}.") }),
            )
            .await;
        assert_eq!(returned.status, StatusCode::OK, "{}", returned.body);
        assert_eq!(submit(&app, &token, first).await.status, StatusCode::OK);
    }

    // The next document takes the number immediately after the first one's. If
    // a resubmission had allocated, this would be three higher.
    let second = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, second).await.status, StatusCode::OK);
    let second_number = stored_number(&app, second).await.expect("a number");

    let next_of = |number: &str| -> u64 {
        number
            .rsplit('-')
            .next()
            .expect("a numeric tail")
            .parse()
            .expect("a number")
    };

    assert_eq!(
        next_of(&second_number),
        next_of(&first_number) + 1,
        "two resubmissions consumed {} numbers from the sequence ({first_number} then \
         {second_number})",
        next_of(&second_number) - next_of(&first_number) - 1
    );
}

// ---------------------------------------------------------------------------
// #278 — a discard cannot strand a live approval
// ---------------------------------------------------------------------------

/// A workflow whose **non-final initial state maps to `DRAFT`**.
///
/// This is [#278]'s precondition, and it is one word in a definition rather
/// than a contrivance: `DRAFT` is in the platform enum, in the meta-schema and
/// in `jwss::DOCUMENT_STATUSES`; S9 constrains only that *some final* state
/// maps to `COMPLETED` or `CANCELLED`; and [JWSS §10]'s own worked example maps
/// its initial state to `DRAFT`. **D-46** decided that stays permitted, so this
/// definition publishes — the assertion is inside [`publish_workflow`] — and
/// what changed is the guard downstream of it.
///
/// No other definition in this repository maps a state to `DRAFT`. That is why
/// the defect survived to Sprint 12: it was a trap laid for the first author
/// reaching for the status that means *editable again* without knowing
/// `RETURNED` is the one this product was built around.
///
/// [#278]: https://github.com/sujanto-gaws/kelir/issues/278
/// [JWSS §10]: ../../docs/schema/JSON%20Workflow%20Schema.md
fn draft_mapping_workflow(key: &str) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "An approval that leaves the document editable",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "DRAFT",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
            { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
              "allowedBy": format!("ROLE:{APPROVER_ROLE}") }
        ]
    })
}

/// **A document a workflow is deciding cannot be discarded, whatever its
/// status** ([#278] AC1, AC2, AC3).
///
/// The guard `delete_document` had was `status = 'DRAFT'`, a **proxy** for *has
/// no live process*, and the projection is what makes the proxy false: this
/// document is `DRAFT` with a number, a `RUNNING` instance and an open task.
///
/// **Reproduced before it was fixed** (AC5), on 2026-09-01, because the finding
/// was traced in source rather than executed — [record 09] §7 says so in its
/// own header. What the run showed, against `main` at `3767a44`:
///
/// ```text
/// delete answered 204 No Content
/// document deleted_at = Some(…), instance status = RUNNING
/// claim answered 200 OK          <- the task is still claimable
/// decision answered 404 Not Found: "Document not found"
/// ```
///
/// The claim succeeding is the part the issue did not predict and the part that
/// makes it worst: an approver is handed the task, takes it, and only then
/// finds the document gone. Nothing could move that instance again — not the
/// approver, not an administrator — because `find_document` filters
/// `deleted_at IS NULL` and every later decision reads through it.
///
/// **Seen red, 2026-09-01**, with the `refuse_while_a_workflow_is_deciding`
/// call deleted from `service::document::delete_document`: the delete answers
/// 204 and the assertions below fail on the first one.
///
/// [#278]: https://github.com/sujanto-gaws/kelir/issues/278
/// [record 09]: ../../projects/verifications/09.%20Sprint%2011%20Independent%20Pass.md
#[tokio::test]
async fn a_document_a_workflow_is_deciding_cannot_be_discarded() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let _ = approver_role(&app).await;

    let workflow = publish_workflow(&app, &token, draft_mapping_workflow("wf_278_guard")).await;
    let type_id = document_type(&app, &token, "PR_278_GUARD", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;

    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    // The precondition, asserted rather than assumed: the projection put this
    // document back in `DRAFT` while its approval runs.
    assert_eq!(
        stored_status(&app, id).await,
        "DRAFT",
        "the precondition is gone: this test is no longer about #278"
    );
    let (instance, _, instance_status) = instance_of(&app, id).await.expect("a live instance");
    assert_eq!(instance_status, "RUNNING");
    let task = open_task_of(&app, id).await;

    let number: Option<String> =
        sqlx::query_scalar("SELECT document_number FROM documents WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the document row");
    assert!(
        number.is_some(),
        "a submitted document holds a number, which is half of what a discard would retire"
    );

    let refused = app
        .send(
            Method::DELETE,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::CONFLICT,
        "a document with a live approval was discarded: {}",
        refused.body
    );

    // AC2 — the refusal names the instance, which is the status route's shape.
    // A caller told only "no" cannot find the process they have to act on.
    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message");
    assert!(
        message.contains(&instance.to_string()),
        "the refusal does not name the instance a caller has to act on: {message}"
    );

    let deleted: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM documents WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the document row");
    assert!(deleted.is_none(), "the refusal wrote `deleted_at` anyway");

    // **And the process is unharmed**, which is the other half of the claim: a
    // refusal that left the approval undecidable would be this defect reached
    // by a different route.
    let approver_token = approver(&app, "wf-278-approver").await;
    assert_eq!(
        app.post(
            &format!("/api/v1/workflow/tasks/{task}/claim"),
            Some(&approver_token),
            json!({}),
        )
        .await
        .status,
        StatusCode::OK
    );

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "APPROVE", "comment": "Approved" }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(stored_status(&app, id).await, "COMPLETED");
}

/// The other half: **the guard is about the process, not about the delete**.
///
/// A draft under a type that binds no workflow is still discarded, so the
/// refusal above is a live instance being found rather than
/// `delete_document` having stopped working — the shape
/// `a_document_under_a_workflow_cannot_have_its_status_set_by_hand` uses for
/// the same reason one rule over.
#[tokio::test]
async fn a_draft_with_no_process_behind_it_is_still_discarded() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let type_id = document_type(&app, &token, "PR_278_FREE", None).await;
    let id = draft(&app, &token, type_id).await;

    assert!(
        instance_of(&app, id).await.is_none(),
        "this document was supposed to have no process"
    );

    let discarded = app
        .send(
            Method::DELETE,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        discarded.status,
        StatusCode::NO_CONTENT,
        "the live-instance guard refused a document with no instance: {}",
        discarded.body
    );
}

// ---------------------------------------------------------------------------
// The roles that decide a task are held when it is raised (#509, D-89)
// ---------------------------------------------------------------------------

/// **A task whose edge names a role that is gone is not raised** ([#509]).
///
/// The task is offered to `APPROVER_ROLE`, which exists, and its APPROVE edge is
/// `allowedBy` a role that does not. Before #509 the submit succeeded and the
/// approve was refused later as `ASSIGNMENT_UNRESOLVED`, on a document already
/// `PENDING_APPROVAL`. Now the submit is refused with the same code, naming the
/// edge, and rolls back whole.
///
/// The live-edge case is the second subject, and
/// `a_transition_the_task_permits_but_allowed_by_refuses_is_forbidden` already
/// raises it: the same shape with the edge's role created submits.
///
/// **Seen red** against `engine::enter_once` without its
/// `assignment::hold_deciding_roles` call: the submit answers 200.
///
/// [#509]: https://github.com/sujanto-gaws/kelir/issues/509
#[tokio::test]
async fn an_edge_naming_a_role_that_is_gone_refuses_the_submit() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    approver_role(&app).await;

    let workflow = publish_workflow(
        &app,
        &token,
        split_control_workflow("wf_edge_gone", "WF-EDGE-NOT-THERE"),
    )
    .await;
    // Live at the publish, which requires it (D-111, #572), and gone by the
    // submit.
    delete_role_behind_the_apis_back(&app, "WF-EDGE-NOT-THERE").await;
    let type_id = document_type(&app, &token, "PR_EDGE_GONE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;

    let refused = submit(&app, &token, id).await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a task nobody can approve was raised: {}",
        refused.body
    );
    let details = refused.body["error"]["details"].to_string();
    assert!(details.contains("ASSIGNMENT_UNRESOLVED"), "{details}");
    assert!(
        details.contains("transitions.MANAGER_APPROVAL.APPROVE.allowedBy.roleCode"),
        "the refusal names the edge: {details}"
    );

    // `hold_deciding_roles`'s own sentence, which is about the task it would
    // raise. #534 gave `permits` a decision's sentence and left this one alone.
    assert_eq!(
        refused.body["error"]["details"][0]["message"],
        "`WF-EDGE-NOT-THERE` is not a live role in this tenant. Every decision this edge offers on the task this transition would create would be refused, so the transition is refused rather than raising a task nobody can decide",
        "{details}"
    );

    assert_eq!(stored_status(&app, id).await, "DRAFT");
    assert!(instance_of(&app, id).await.is_none());
}

/// **A task cannot be raised while a role its edge names is being deleted**
/// ([#509], **D-89**).
///
/// `identity::service::delete_role` counts the open tasks that need a role
/// under `FOR UPDATE`, and a task whose edge names the role counts. A task
/// offered to a different role used to read nothing of this one, so it did not
/// wait for that lock, and it committed beside the delete.
///
/// The test holds the delete's half, as `task_inbox.rs`'s race test does: it
/// locks the **edge** role, starts a submission of a task offered to
/// `APPROVER_ROLE`, soft-deletes the edge role and commits. The submission must
/// have waited, and must then refuse with nothing written.
///
/// **Seen red** against `assignment::hold_deciding_roles` without its
/// `FOR KEY SHARE`: the submission does not wait.
///
/// [#509]: https://github.com/sujanto-gaws/kelir/issues/509
#[tokio::test]
async fn a_submission_racing_the_delete_of_its_edges_role_waits_and_refuses() {
    use std::time::Duration;

    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;

    approver_role(&app).await;
    let edge = given_bare_role(&app, "WF-EDGE-RACE").await;

    let workflow = publish_workflow(
        &app,
        &token,
        split_control_workflow("wf_edge_race", "WF-EDGE-RACE"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_EDGE_RACE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;

    let mut delete = app.pool.begin().await.expect("a transaction");
    sqlx::query("SELECT id FROM roles WHERE id = $1 FOR UPDATE")
        .bind(edge)
        .execute(&mut *delete)
        .await
        .expect("the delete's lock");

    let submission = {
        let app = Arc::clone(&app);
        let token = token.clone();
        tokio::spawn(async move { submit(&app, &token, id).await })
    };

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !submission.is_finished(),
        "the submission did not wait for the delete of its edge's role"
    );

    sqlx::query("UPDATE roles SET deleted_at = now() WHERE id = $1")
        .bind(edge)
        .execute(&mut *delete)
        .await
        .expect("the delete");
    delete.commit().await.expect("the delete commits");

    let submitted = submission.await.expect("the submission did not panic");

    assert_eq!(
        submitted.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a task was raised on an edge whose role was deleted under it: {}",
        submitted.body
    );
    assert!(
        submitted.body.to_string().contains("ASSIGNMENT_UNRESOLVED"),
        "{}",
        submitted.body
    );
    assert_eq!(stored_status(&app, id).await, "DRAFT");
    assert!(instance_of(&app, id).await.is_none());
}

// ---------------------------------------------------------------------------
// #579 — `OWNER_DEPARTMENT` resolves to the creator's `users.department_id`
// ---------------------------------------------------------------------------
//
// **D-99** = A, with the product owner's answers of 2026-09-30:
//
// * **Q1** — the owner is `documents.created_by` at every site, so a submit
//   of somebody else's draft routes by the creator, not the submitter.
// * **Q2** — a task snapshots the department when it is raised, and an edge's
//   `allowedBy` reads it live.
// * **Q3** — an `INACTIVE` department still resolves.
// * **Q4** — a soft-deleted owner's department still resolves.
//
// Every test below drafts as an **owner** who is not the administrator and
// submits as the administrator, unless the definition's `RESUBMIT` edge needs
// the owner, so Q1 is under every one of them.
//
// Mutations run 2026-09-30, each red against the tests named:
//
// | Mutation | Red |
// | :--- | :--- |
// | `start_workflow`'s context read back to a literal with `OwnerDepartment::Unset` | `an_owner_department_task_is_offered_to_the_creators_own_department` and every submit below |
// | `resubmit_workflow`'s the same | `a_resubmitted_owner_department_task_is_the_owners_department_again` |
// | `decide`'s the same | `a_decision_through_an_owner_department_edge_is_the_owners_departments` |
// | `reassign`'s the same | `a_reassign_through_an_owner_department_edge_needs_the_owners_department` |
// | `start_workflow` passing `actor` as the owner | `submitting_another_users_draft_routes_owner_rules_to_its_creator` |
// | The `OWNER_DEPARTMENT` arm reading `requested_department_id` | `an_owner_department_task_is_offered_to_the_creators_own_department` |
// | The reader taking the employee profile's department | the same |
// | `AND d.deleted_at IS NULL` dropped from the reader | `a_deleted_owner_department_refuses_the_submit_naming_it` |
// | `AND d.tenant_id = $1` dropped from the reader | `the_owners_department_is_read_in_this_tenant_only` |
// | `u.tenant_id = $1` dropped from the reader | the same |
// | `AND d.status = 'ACTIVE'` added to the reader | `an_inactive_owner_department_still_routes` |
// | `AND u.deleted_at IS NULL` added to the reader | `a_decision_through_an_owner_department_edge_is_the_owners_departments` |
// | `decide` measuring the edge by the task's snapshot | `the_task_keeps_the_owners_old_department_and_the_edge_reads_the_new_one`, once it had a document scoped both ways |
// | Each of `inbox.rs`'s three `candidate_department_id` clauses dropped | `every_surface_offers_an_owner_department_task_to_that_department_alone`; `is_visible_to`'s only once the test asked the gate directly |

/// The scope under test, as a `DEPARTMENT_ROLE` rule on the approver role.
fn owner_department_rule() -> Value {
    json!({
        "assigneeType": "DEPARTMENT_ROLE",
        "roleCode": APPROVER_ROLE,
        "departmentScope": "OWNER_DEPARTMENT",
    })
}

/// [`role_workflow`] with its task offered to the owner's department.
fn owner_task_workflow(key: &str) -> Value {
    let mut definition = role_workflow(key);
    definition["states"][0]["task"]["assignment"] = owner_department_rule();
    definition
}

/// [`role_workflow`] with both its decisions allowed by the owner's
/// department, and its task offered to the whole role.
fn owner_edge_workflow(key: &str) -> Value {
    let mut definition = role_workflow(key);
    definition["transitions"][0]["allowedBy"] = owner_department_rule();
    definition["transitions"][1]["allowedBy"] = owner_department_rule();
    definition
}

/// A user holding the administrator role, who drafts and owns documents,
/// placed in `department` by `users.department_id`.
async fn owner(app: &TestApp, username: &str, department: Option<Uuid>) -> (Uuid, String) {
    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[fixtures::ADMIN_ROLE_ID],
    )
    .await;
    place_in(app, id, department).await;

    (id, app.sign_in(username, common::ADMIN_PASSWORD).await)
}

/// Sets a user's `users.department_id`, which is what D-99 = A reads.
async fn place_in(app: &TestApp, user: Uuid, department: Option<Uuid>) {
    sqlx::query("UPDATE users SET department_id = $1 WHERE id = $2")
        .bind(department)
        .bind(user)
        .execute(&app.pool)
        .await
        .expect("place the user in a department");
}

/// A holder of the approver role, and optionally `extra` roles, whose approver
/// grant is scoped to `department`, or unscoped when it is `None`.
async fn holder_in(
    app: &TestApp,
    username: &str,
    department: Option<Uuid>,
    extra: &[Uuid],
) -> (Uuid, String) {
    let role = approver_role(app).await;
    let mut roles = vec![role];
    roles.extend_from_slice(extra);

    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &roles,
    )
    .await;

    if let Some(department) = department {
        let scoped = sqlx::query(
            "UPDATE user_roles SET department_id = $1 WHERE user_id = $2 AND role_id = $3",
        )
        .bind(department)
        .bind(id)
        .bind(role)
        .execute(&app.pool)
        .await
        .expect("scope the grant");
        assert_eq!(scoped.rows_affected(), 1, "the grant was not scoped");
    }

    (id, app.sign_in(username, common::ADMIN_PASSWORD).await)
}

/// The department a task was raised with, from the row.
async fn candidate_department(app: &TestApp, task: Uuid) -> Option<Uuid> {
    sqlx::query_scalar("SELECT candidate_department_id FROM workflow_tasks WHERE id = $1")
        .bind(task)
        .fetch_one(&app.pool)
        .await
        .expect("read the task's department")
}

/// Publishes `definition`, binds it to a new type, and has `owner_token` draft
/// one document of it. Returns the draft.
async fn owned_draft(
    app: &TestApp,
    token: &str,
    owner_token: &str,
    definition: Value,
    code: &str,
) -> Uuid {
    let workflow = publish_workflow(app, token, definition).await;
    let type_id = document_type(app, token, code, Some(workflow)).await;
    draft(app, owner_token, type_id).await
}

async fn claim(app: &TestApp, token: &str, task: Uuid) -> common::TestResponse {
    app.post(
        &format!("/api/v1/workflow/tasks/{task}/claim"),
        Some(token),
        json!({}),
    )
    .await
}

async fn decide(app: &TestApp, token: &str, task: Uuid, action: &str) -> common::TestResponse {
    app.post(
        &format!("/api/v1/workflow/tasks/{task}/decision"),
        Some(token),
        json!({ "action": action }),
    )
    .await
}

async fn count_rows(app: &TestApp, statement: &str, document: Uuid) -> i64 {
    sqlx::query_scalar(statement)
        .bind(document)
        .fetch_one(&app.pool)
        .await
        .expect("count the rows")
}

async fn outbox_events(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM outbox_events")
        .fetch_one(&app.pool)
        .await
        .expect("count the outbox")
}

/// A submit refused at the task's `departmentScope`, having written nothing:
/// the document is a draft, and there is no instance, task, history row or
/// outbox event. Returns the refusal's message.
async fn refused_submit(app: &TestApp, token: &str, id: Uuid) -> String {
    let outbox_before = outbox_events(app).await;

    let refused = submit(app, token, id).await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    let detail = &refused.body["error"]["details"][0];
    assert_eq!(detail["code"], "ASSIGNMENT_UNRESOLVED", "{detail}");
    assert_eq!(
        detail["path"], "states.MANAGER_APPROVAL.task.assignment.departmentScope",
        "{detail}"
    );

    assert_eq!(stored_status(app, id).await, "DRAFT");
    assert!(instance_of(app, id).await.is_none());
    assert_eq!(
        count_rows(
            app,
            "SELECT count(*) FROM workflow_tasks WHERE document_id = $1",
            id
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            app,
            "SELECT count(*) FROM workflow_history WHERE document_id = $1",
            id
        )
        .await,
        0
    );
    assert_eq!(
        outbox_events(app).await,
        outbox_before,
        "a refused submit wrote an outbox event"
    );

    detail["message"].as_str().expect("a message").to_owned()
}

/// **The task is offered to the creator's `users.department_id`, and to no
/// other department the document could name** ([#579] criterion 1).
///
/// The owner has three candidate departments: `users.department_id` (X), an
/// employee profile's (C), and the document's requested one (R). The submitter
/// is in a fourth (Z). Only X is D-99 = A's answer.
///
/// **Seen red, 2026-09-30**, against the `OWNER_DEPARTMENT` arm reading the
/// requested department (R), against the reader taking the employee profile's
/// department (C), and against `start_workflow`'s context put back to a
/// literal with no department (422).
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn an_owner_department_task_is_offered_to_the_creators_own_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-OWN", "Owner's own").await;
    let profile = department(&app, "OD-PROFILE", "Employee profile's").await;
    let requested = department(&app, "OD-REQUESTED", "Requested").await;
    let submitters = department(&app, "OD-SUBMITTER", "Submitter's").await;

    let (owner_id, owner_token) = owner(&app, "od.owner", Some(own)).await;
    let admin: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(common::ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");
    place_in(&app, admin, Some(submitters)).await;

    // The employee profile names another department, so a reader that took it
    // would route somewhere else.
    let party = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mdm_parties (id, tenant_id, party_code, party_type) VALUES ($1, $2, 'OD-OWNER', 'PERSON')",
    )
    .bind(party)
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&app.pool)
    .await
    .expect("the owner's party");
    sqlx::query(
        "INSERT INTO mdm_employee_profiles (id, tenant_id, party_id, employee_number, department_id)
         VALUES ($1, $2, $3, 'E-OD-1', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(party)
    .bind(profile)
    .execute(&app.pool)
    .await
    .expect("the owner's employee profile");
    sqlx::query("UPDATE users SET party_id = $1 WHERE id = $2")
        .bind(party)
        .bind(owner_id)
        .execute(&app.pool)
        .await
        .expect("link the owner to the party");

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_own"),
        "PR_OD_OWN",
    )
    .await;
    sqlx::query("UPDATE documents SET requested_for_department_id = $1 WHERE id = $2")
        .bind(requested)
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("request another department");

    let submitted = submit(&app, &token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let task = open_task_of(&app, id).await;
    assert_eq!(
        candidate_department(&app, task).await,
        Some(own),
        "the task is offered to the creator's users.department_id, not the employee \
         profile's, the requested one or the submitter's"
    );
}

/// **`OWNER` and `OWNER_DEPARTMENT` both follow the creator when somebody else
/// submits the draft** ([#579] criterion 3, the product owner's Q1).
///
/// `start_workflow` passed the submitter as the owner, so an `OWNER` task went
/// to whoever pressed submit. The resubmit, the decision and the reassign
/// already read `created_by`.
///
/// **Seen red, 2026-09-30**, against `start_workflow` passing `actor` as the
/// owner: the `OWNER` task is the administrator's, and the department task is
/// the administrator's department.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn submitting_another_users_draft_routes_owner_rules_to_its_creator() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-Q1-OWN", "Owner's").await;
    let submitters = department(&app, "OD-Q1-SUB", "Submitter's").await;
    let (owner_id, owner_token) = owner(&app, "od.q1.owner", Some(own)).await;
    let admin: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(common::ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");
    place_in(&app, admin, Some(submitters)).await;

    let mut owner_workflow = role_workflow("wf_od_q1_owner");
    owner_workflow["states"][0]["task"]["assignment"] = json!({ "assigneeType": "OWNER" });
    let by_owner = owned_draft(&app, &token, &owner_token, owner_workflow, "PR_OD_Q1_OWNER").await;
    let by_department = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_q1_dept"),
        "PR_OD_Q1_DEPT",
    )
    .await;

    for id in [by_owner, by_department] {
        let submitted = submit(&app, &token, id).await;
        assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    }

    let assignee: Option<Uuid> =
        sqlx::query_scalar("SELECT assignee_user_id FROM workflow_tasks WHERE document_id = $1")
            .bind(by_owner)
            .fetch_one(&app.pool)
            .await
            .expect("the OWNER task");
    assert_eq!(assignee, Some(owner_id), "OWNER went to the submitter");

    let task = open_task_of(&app, by_department).await;
    assert_eq!(
        candidate_department(&app, task).await,
        Some(own),
        "OWNER_DEPARTMENT went to the submitter's department"
    );
}

/// **An `INACTIVE` department still routes** (the product owner's Q3).
///
/// **Seen red, 2026-09-30**, against `AND d.status = 'ACTIVE'` added to the
/// reader: the submit is refused as a department that is not live.
#[tokio::test]
async fn an_inactive_owner_department_still_routes() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-INACTIVE", "Wound down").await;
    sqlx::query("UPDATE departments SET status = 'INACTIVE' WHERE id = $1")
        .bind(own)
        .execute(&app.pool)
        .await
        .expect("deactivate the department");
    let (_, owner_token) = owner(&app, "od.inactive", Some(own)).await;

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_inactive"),
        "PR_OD_INACTIVE",
    )
    .await;
    let submitted = submit(&app, &token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let task = open_task_of(&app, id).await;
    assert_eq!(candidate_department(&app, task).await, Some(own));
}

/// **An owner with no department refuses the submit, and nothing is written**
/// ([#579] criterion 5).
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn an_owner_with_no_department_refuses_the_submit_and_writes_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let (_, owner_token) = owner(&app, "od.nodept", None).await;

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_none"),
        "PR_OD_NONE",
    )
    .await;

    let message = refused_submit(&app, &token, id).await;
    assert!(
        message.starts_with(
            "the document's creator belongs to no department, so OWNER_DEPARTMENT \
             resolves to nothing. The task this transition would create"
        ),
        "{message}"
    );
}

/// **A deleted department is refused in its own words, naming it** ([#579]
/// criterion 5).
///
/// **Seen red, 2026-09-30**, against `AND d.deleted_at IS NULL` dropped from
/// the reader: the submit is a 200 and the task is offered to a deleted
/// department.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn a_deleted_owner_department_refuses_the_submit_naming_it() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let gone = department(&app, "OD-GONE", "Closed").await;
    let (_, owner_token) = owner(&app, "od.gone", Some(gone)).await;
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(gone)
        .execute(&app.pool)
        .await
        .expect("delete the department");

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_gone"),
        "PR_OD_GONE",
    )
    .await;

    let message = refused_submit(&app, &token, id).await;
    assert!(
        message.starts_with(&format!(
            "the document's creator belongs to department {gone}, which is not a live \
             department in this tenant, so OWNER_DEPARTMENT resolves to nothing. "
        )),
        "{message}"
    );
}

/// **The department is this tenant's, and so is the owner it is read from**.
///
/// Two drafts, each pointed by SQL at another tenant: one owner's
/// `users.department_id` names another tenant's department, which is not a
/// live department here; the other's `created_by` names another tenant's
/// user, who is nobody here.
///
/// **Seen red, 2026-09-30**, against `AND d.tenant_id = $1` dropped (the first
/// draft submits) and against `u.tenant_id = $1` dropped (the second is
/// refused as a department that is not live, not as no department).
#[tokio::test]
async fn the_owners_department_is_read_in_this_tenant_only() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let other_tenant = fixtures::create_tenant(&app.pool, "OD-OTHER", "Other").await;
    let foreign = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name) VALUES ($1, $2, 'OD-FOREIGN', 'Foreign')",
    )
    .bind(foreign)
    .bind(other_tenant)
    .execute(&app.pool)
    .await
    .expect("another tenant's department");
    let stranger = fixtures::create_user(
        &app.pool,
        other_tenant,
        "od.stranger",
        "od.stranger@example.test",
        common::ADMIN_PASSWORD,
        &[],
    )
    .await;
    place_in(&app, stranger, Some(foreign)).await;

    let (_, owner_token) = owner(&app, "od.crossed", Some(foreign)).await;
    let crossed = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_crossed"),
        "PR_OD_CROSSED",
    )
    .await;
    let message = refused_submit(&app, &token, crossed).await;
    assert!(
        message.starts_with(&format!(
            "the document's creator belongs to department {foreign}, which"
        )),
        "{message}"
    );

    let (_, other_token) = owner(&app, "od.adopted", None).await;
    let adopted = owned_draft(
        &app,
        &token,
        &other_token,
        owner_task_workflow("wf_od_adopted"),
        "PR_OD_ADOPTED",
    )
    .await;
    sqlx::query("UPDATE documents SET created_by = $1 WHERE id = $2")
        .bind(stranger)
        .bind(adopted)
        .execute(&app.pool)
        .await
        .expect("credit the draft to another tenant's user");
    let message = refused_submit(&app, &token, adopted).await;
    assert!(
        message.starts_with("the document's creator belongs to no department"),
        "{message}"
    );
}

/// **A decision through an `OWNER_DEPARTMENT` edge is the owner's
/// department's** ([#579] criterion 8), **and the owner may since have been
/// removed** (the product owner's Q4).
///
/// The task is offered to the whole role, so the task check passes both
/// holders and the edge is the only thing that tells them apart.
///
/// **Seen red, 2026-09-30**, against `decide`'s context put back to a literal
/// with no department (the department's holder is refused with a 422), and
/// against `AND u.deleted_at IS NULL` added to the reader (the same, after the
/// owner is deleted).
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn a_decision_through_an_owner_department_edge_is_the_owners_departments() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-EDGE-X", "Owner's").await;
    let other = department(&app, "OD-EDGE-Z", "Another").await;
    let (owner_id, owner_token) = owner(&app, "od.edge.owner", Some(own)).await;
    let (_, insider) = holder_in(&app, "od.edge.x", Some(own), &[]).await;
    let (_, outsider) = holder_in(&app, "od.edge.z", Some(other), &[]).await;

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_edge_workflow("wf_od_edge"),
        "PR_OD_EDGE",
    )
    .await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    let refused = decide(&app, &outsider, task, "APPROVE").await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");

    // Q4: the owner leaves, and their department still decides.
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(owner_id)
        .execute(&app.pool)
        .await
        .expect("remove the owner");

    let decided = decide(&app, &insider, task, "APPROVE").await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(stored_status(&app, id).await, "COMPLETED");
}

/// **At a decision, an owner with no department, or a deleted one, is refused
/// for the decision** ([#579] criterion 5). The task stays open.
///
/// Both owners are in a live department at the submit, and leave it after the
/// task is raised: since [#765] a task whose every decision edge is already
/// unresolvable is not raised, so the decision's refusal is reached by data
/// that changed after the raise.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn an_owner_department_edge_with_no_live_department_refuses_the_decision() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let gone = department(&app, "OD-DEC-GONE", "Closed").await;
    let left = department(&app, "OD-DEC-LEFT", "Left behind").await;
    let (_, approver) = holder_in(&app, "od.dec.holder", None, &[]).await;
    let (none_id, none_token) = owner(&app, "od.dec.none", Some(left)).await;
    let (_, gone_token) = owner(&app, "od.dec.gone", Some(gone)).await;

    let workflow = publish_workflow(&app, &token, owner_edge_workflow("wf_od_dec")).await;
    let type_id = document_type(&app, &token, "PR_OD_DEC", Some(workflow)).await;

    let path = "transitions.MANAGER_APPROVAL.APPROVE.allowedBy.departmentScope";

    let unplaced = draft(&app, &none_token, type_id).await;
    assert_eq!(submit(&app, &token, unplaced).await.status, StatusCode::OK);
    place_in(&app, none_id, None).await;
    let message = refused_decision(&app, &approver, unplaced, "APPROVE", path).await;
    assert!(
        message.starts_with("the document's creator belongs to no department, so "),
        "{message}"
    );

    let closed = draft(&app, &gone_token, type_id).await;
    assert_eq!(submit(&app, &token, closed).await.status, StatusCode::OK);
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(gone)
        .execute(&app.pool)
        .await
        .expect("delete the department");
    let message = refused_decision(&app, &approver, closed, "APPROVE", path).await;
    assert!(
        message.starts_with(&format!(
            "the document's creator belongs to department {gone}, which is not a live"
        )),
        "{message}"
    );

    for id in [unplaced, closed] {
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workflow_tasks WHERE document_id = $1 AND status = 'CREATED'",
        )
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the task");
        assert_eq!(open, 1, "the refused decision closed the task");
    }
}

/// [`returnable_workflow`] with `APPROVE`, `REJECT` and `RETURN` each allowed
/// by the owner's department, and no reason demanded, so that a refusal can
/// only be the edge's.
fn owner_return_workflow(key: &str) -> Value {
    let mut definition = returnable_workflow(key);
    for transition in definition["transitions"]
        .as_array_mut()
        .expect("transitions")
    {
        if transition["action"] != "RESUBMIT" {
            transition["allowedBy"] = owner_department_rule();
            transition
                .as_object_mut()
                .expect("a transition")
                .remove("requiresComment");
        }
    }
    definition
}

/// **A task whose only decision edges are scoped to an owner's department that
/// cannot resolve is not raised** ([#765], **D-141** E; [#689]'s probe).
///
/// The task's own assignment is the plain role, so the task resolves, and
/// `hold_deciding_roles` finds every edge's role live. Two owners, one with no
/// department and one whose department was deleted before the submit, each
/// have a document submitted. Until #765 both submits answered 200 and every
/// decision on the task was then refused, which #689 found and #635 hid once
/// the task was claimed. Now each submit is refused as `ASSIGNMENT_UNRESOLVED`
/// with one detail for each of `APPROVE`, `REJECT` and `RETURN`, at the edge's
/// `departmentScope`, saying why, and writes nothing. The document keeps no
/// number, and once the first owner is placed in a live department its submit
/// takes the sequence's first.
///
/// **Seen red, 2026-11-07**, against `e5859a3`: both submits answered 200.
///
/// [#689]: https://github.com/sujanto-gaws/kelir/issues/689
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn a_task_whose_owner_department_edges_cannot_resolve_is_not_raised() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let gone = department(&app, "OD-689-GONE", "Closed").await;
    let live = department(&app, "OD-689-LIVE", "Open").await;
    let (unplaced_id, unplaced) = owner(&app, "od.689.none", None).await;
    let (_, closed) = owner(&app, "od.689.gone", Some(gone)).await;
    delete_department(&app, gone).await;

    let workflow = publish_workflow(&app, &token, owner_return_workflow("wf_689")).await;
    let type_id = document_type(&app, &token, "PR_689", Some(workflow)).await;

    let mut drafts = Vec::new();
    for (owner_token, why) in [
        (
            unplaced,
            "the document's creator belongs to no department, so ".to_owned(),
        ),
        (
            closed,
            format!("the document's creator belongs to department {gone}, which is not a live "),
        ),
    ] {
        let id = draft(&app, &owner_token, type_id).await;
        let messages = refused_raise(
            &app,
            &token,
            id,
            "MANAGER_APPROVAL",
            &[
                ("APPROVE", "departmentScope"),
                ("REJECT", "departmentScope"),
                ("RETURN", "departmentScope"),
            ],
        )
        .await;
        for message in messages {
            assert!(message.starts_with(&why), "{message}");
        }
        drafts.push(id);
    }

    place_in(&app, unplaced_id, Some(live)).await;
    let submitted = submit(&app, &token, drafts[0]).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    let number = stored_number(&app, drafts[0]).await.expect("a number");
    assert!(
        number.ends_with("-000001"),
        "a refused submit used up a number: {number}"
    );
}

/// **A task stranded after its raise is not touched** ([#765] criterion 7).
///
/// The owner is in a live department at the submit, so every decision edge
/// resolves and the task is raised. The department is then deleted. Nothing
/// judges a raised task again: each of `APPROVE`, `REJECT` and `RETURN` is
/// refused at its `departmentScope` as before, and the task is the same open
/// task, offered as it was, in an instance still `RUNNING` in
/// `MANAGER_APPROVAL`. Repairing it is data (Installation and Deployment §9).
///
/// A regression case, green against `e5859a3` as it must be: the check runs
/// only where a task is raised. Mutant K10b below, which judges the task again
/// at its decision, reddens it.
///
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn a_task_stranded_after_its_raise_is_not_touched() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let later_gone = department(&app, "OD-765-LATER", "Closed later").await;
    let (_, approver) = holder_in(&app, "od.765.holder", None, &[]).await;
    let (_, placed) = owner(&app, "od.765.placed", Some(later_gone)).await;

    let workflow = publish_workflow(&app, &token, owner_return_workflow("wf_765_kept")).await;
    let type_id = document_type(&app, &token, "PR_765_KEPT", Some(workflow)).await;

    let id = draft(&app, &placed, type_id).await;
    let submitted = submit(&app, &token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    let task = open_task_of(&app, id).await;
    let before = task_row(&app, task).await;

    delete_department(&app, later_gone).await;

    for action in ["APPROVE", "REJECT", "RETURN"] {
        refused_decision(
            &app,
            &approver,
            id,
            action,
            &format!("transitions.MANAGER_APPROVAL.{action}.allowedBy.departmentScope"),
        )
        .await;
    }

    assert_eq!(open_task_of(&app, id).await, task);
    assert_eq!(
        task_row(&app, task).await,
        before,
        "a raised task was touched"
    );
    let (_, state, status) = instance_of(&app, id).await.expect("the instance");
    assert_eq!(
        (state.as_str(), status.as_str()),
        ("MANAGER_APPROVAL", "RUNNING")
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");
}

/// **A claim is the owner's department's, or an unscoped grant's** ([#579]
/// criterion 7, FR-TASK-002).
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn an_owner_department_task_is_claimed_within_the_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-CLAIM-X", "Owner's").await;
    let other = department(&app, "OD-CLAIM-Z", "Another").await;
    let (_, owner_token) = owner(&app, "od.claim.owner", Some(own)).await;
    let (_, insider) = holder_in(&app, "od.claim.x", Some(own), &[]).await;
    let (_, outsider) = holder_in(&app, "od.claim.z", Some(other), &[]).await;
    let (_, anywhere) = holder_in(&app, "od.claim.any", None, &[]).await;

    let workflow = publish_workflow(&app, &token, owner_task_workflow("wf_od_claim")).await;
    let type_id = document_type(&app, &token, "PR_OD_CLAIM", Some(workflow)).await;

    let first = draft(&app, &owner_token, type_id).await;
    assert_eq!(submit(&app, &token, first).await.status, StatusCode::OK);
    let task = open_task_of(&app, first).await;

    let refused = claim(&app, &outsider, task).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);

    let unscoped = claim(&app, &anywhere, task).await;
    assert_eq!(unscoped.status, StatusCode::OK, "{}", unscoped.body);

    let second = draft(&app, &owner_token, type_id).await;
    assert_eq!(submit(&app, &token, second).await.status, StatusCode::OK);
    let task = open_task_of(&app, second).await;

    let claimed = claim(&app, &insider, task).await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
}

/// **The task keeps the department it was raised with, and the edge reads the
/// owner's department now** ([#579] criterion 9, the product owner's Q2).
///
/// The owner moves from X to Y after each task is raised. Where the task is
/// scoped, X still claims and decides it and Y does not. Where the edge is
/// scoped, Y decides and X does not. **Where both are, nobody decides**: X
/// passes the task and not the edge, and Y the edge and not the task. That is
/// the known limit JWSS §5.3 states.
///
/// **Seen red, 2026-09-30**, against `decide` measuring the edge by the task's
/// `candidate_department_id` in place of the live read: X's decision on the
/// third document is a 200. The same mutation left the second document green,
/// because a task offered to the whole role has no department to read.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn the_task_keeps_the_owners_old_department_and_the_edge_reads_the_new_one() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let before = department(&app, "OD-DRIFT-X", "Before").await;
    let after = department(&app, "OD-DRIFT-Y", "After").await;
    let (owner_id, owner_token) = owner(&app, "od.drift.owner", Some(before)).await;
    let (_, old_side) = holder_in(&app, "od.drift.x", Some(before), &[]).await;
    let (_, new_side) = holder_in(&app, "od.drift.y", Some(after), &[]).await;

    let scoped_task = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_drift_task"),
        "PR_OD_DRIFT_T",
    )
    .await;
    let scoped_edge = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_edge_workflow("wf_od_drift_edge"),
        "PR_OD_DRIFT_E",
    )
    .await;
    let mut both = owner_task_workflow("wf_od_drift_both");
    both["transitions"] = owner_edge_workflow("wf_od_drift_both")["transitions"].clone();
    let scoped_both = owned_draft(&app, &token, &owner_token, both, "PR_OD_DRIFT_B").await;
    for id in [scoped_task, scoped_edge, scoped_both] {
        assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    }

    place_in(&app, owner_id, Some(after)).await;

    // The task's own check reads its snapshot.
    let task = open_task_of(&app, scoped_task).await;
    assert_eq!(candidate_department(&app, task).await, Some(before));
    let refused = claim(&app, &new_side, task).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    let decided = decide(&app, &old_side, task, "APPROVE").await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    // The edge reads the owner's department as it is now.
    let task = open_task_of(&app, scoped_edge).await;
    let refused = decide(&app, &old_side, task, "APPROVE").await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    let decided = decide(&app, &new_side, task, "APPROVE").await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(stored_status(&app, scoped_edge).await, "COMPLETED");

    // Both: the task says X and the edge says Y.
    let task = open_task_of(&app, scoped_both).await;
    for side in [&old_side, &new_side] {
        let refused = decide(&app, side, task, "APPROVE").await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    }
    assert_eq!(stored_status(&app, scoped_both).await, "PENDING_APPROVAL");
}

/// **A reassign target must be in the owner's department to pass an
/// `OWNER_DEPARTMENT` edge** ([#579] criterion 10, FR-WF-017).
///
/// The refusal is `TARGET_CANNOT_DECIDE`, which [ADR-0042] names for every
/// target that passes no decision edge. The criterion's `ASSIGNMENT_UNRESOLVED`
/// is the code of an edge that resolves to nobody, which this one does not.
///
/// **Seen red, 2026-09-30**, against `reassign`'s context put back to a
/// literal with no department: the department's own holder is refused.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
/// [ADR-0042]: ../../docs/architectures/adr/0042.%20An%20Administrator%20Reassigns%20an%20Open%20Task%20and%20Nothing%20Cancels%20One.md
#[tokio::test]
async fn a_reassign_through_an_owner_department_edge_needs_the_owners_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-RA-X", "Owner's").await;
    let other = department(&app, "OD-RA-Z", "Another").await;
    let (_, owner_token) = owner(&app, "od.ra.owner", Some(own)).await;
    let (insider, _) = holder_in(&app, "od.ra.x", Some(own), &[]).await;
    let (outsider, _) = holder_in(&app, "od.ra.z", Some(other), &[]).await;

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_edge_workflow("wf_od_ra"),
        "PR_OD_RA",
    )
    .await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    let reassign_uri = format!("/api/v1/workflow/tasks/{task}/reassign");

    let moved = app
        .post(&reassign_uri, Some(&token), json!({ "userId": insider }))
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);

    let refused = app
        .post(&reassign_uri, Some(&token), json!({ "userId": outsider }))
        .await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    assert_eq!(
        refused.body["error"]["details"][0]["code"], "TARGET_CANNOT_DECIDE",
        "{}",
        refused.body
    );

    let holder: Option<Uuid> =
        sqlx::query_scalar("SELECT assignee_user_id FROM workflow_tasks WHERE id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("the task");
    assert_eq!(holder, Some(insider), "the refused reassign moved the task");
}

/// **A resubmission raises its task in the owner's department again**
/// ([#579] criterion 11).
///
/// **Seen red, 2026-09-30**, against `resubmit_workflow`'s context put back to
/// a literal with no department: the resubmission is a 422.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn a_resubmitted_owner_department_task_is_the_owners_department_again() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-RS-X", "Owner's").await;
    let (_, owner_token) = owner(&app, "od.rs.owner", Some(own)).await;
    let (_, insider) = holder_in(&app, "od.rs.x", Some(own), &[]).await;

    let mut definition = returnable_workflow("wf_od_rs");
    definition["states"][0]["task"]["assignment"] = owner_department_rule();
    let id = owned_draft(&app, &token, &owner_token, definition, "PR_OD_RS").await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;
    let returned = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&insider),
            json!({ "action": "RETURN", "comment": "Attach the quotation." }),
        )
        .await;
    assert_eq!(returned.status, StatusCode::OK, "{}", returned.body);

    // `RESUBMIT` is allowed by `OWNER`, so the owner sends it.
    let resubmitted = submit(&app, &owner_token, id).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);

    let task = open_task_of(&app, id).await;
    assert_eq!(candidate_department(&app, task).await, Some(own));
}

/// **A definition using the scope publishes as it did** ([#579] criterion 6).
///
/// D-99's other answer refused the scope at publish. Under A it resolves, so
/// the publish is unchanged, and this pins it in both places a rule can sit.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn a_definition_using_the_owner_department_scope_still_publishes() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut definition = owner_task_workflow("wf_od_publish");
    definition["transitions"][0]["allowedBy"] = owner_department_rule();

    let id = publish_workflow(&app, &token, definition).await;

    let status: String =
        sqlx::query_scalar("SELECT status FROM workflow_definitions WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the definition");
    assert_eq!(status, "ACTIVE");
}

/// **Every surface offers an `OWNER_DEPARTMENT` task to that department
/// alone** ([#579] criterion 12, FR-TASK-001/002/003).
///
/// The inbox page, its count, the detail gate, the dashboard's widgets and
/// the task's notifications agree for the department's holder, and show a
/// holder in another department nothing. `inbox.rs` is unchanged: the task
/// carries an ordinary `candidate_department_id`.
///
/// **Seen red, 2026-09-30**, against each of `inbox.rs`'s three
/// `candidate_department_id` clauses dropped in turn: `list_for_caller` (Z's
/// page lists the task) and `count_for_caller` (Z's total is 1).
/// `is_visible_to`'s clause dropped left the HTTP detail a 404, because the
/// detail reads the row through `list_for_caller` after the gate, so the gate
/// is also asked directly below. With its clause dropped that answer is
/// `true` for Z (seen red, 2026-09-30).
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn every_surface_offers_an_owner_department_task_to_that_department_alone() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let dashboard = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "OD-DASHBOARD",
        &["reporting:dashboard:read"],
    )
    .await;

    let own = department(&app, "OD-SURF-X", "Owner's").await;
    let other = department(&app, "OD-SURF-Z", "Another").await;
    let (_, owner_token) = owner(&app, "od.surf.owner", Some(own)).await;
    let (insider_id, insider) = holder_in(&app, "od.surf.x", Some(own), &[dashboard]).await;
    let (outsider_id, outsider) = holder_in(&app, "od.surf.z", Some(other), &[dashboard]).await;

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_surf"),
        "PR_OD_SURF",
    )
    .await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await.to_string();

    let ids = |body: &Value| -> Vec<String> {
        body["data"]
            .as_array()
            .expect("a page")
            .iter()
            .map(|row| row["id"].as_str().expect("an id").to_owned())
            .collect()
    };
    let pending = |summary: &Value| -> Vec<String> {
        summary["data"]["pendingTasks"]
            .as_array()
            .expect("the widget's rows")
            .iter()
            .map(|row| row["id"].as_str().expect("an id").to_owned())
            .collect()
    };

    for (caller, expected) in [(&insider, vec![task.clone()]), (&outsider, Vec::new())] {
        let inbox = app.get("/api/v1/tasks", Some(caller)).await;
        assert_eq!(inbox.status, StatusCode::OK, "{}", inbox.body);
        assert_eq!(ids(&inbox.body), expected, "the page: {}", inbox.body);
        assert_eq!(
            inbox.body["meta"]["total"],
            json!(expected.len()),
            "the count: {}",
            inbox.body
        );

        let detail = app
            .get(&format!("/api/v1/tasks/{task}"), Some(caller))
            .await;
        let visible = if expected.is_empty() {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::OK
        };
        assert_eq!(detail.status, visible, "the detail: {}", detail.body);

        let summary = app.get("/api/v1/dashboard/summary", Some(caller)).await;
        assert_eq!(summary.status, StatusCode::OK, "{}", summary.body);
        assert_eq!(
            pending(&summary.body),
            expected,
            "the widget: {}",
            summary.body
        );
        assert_eq!(
            summary.body["data"]["tasksWaiting"],
            json!(expected.len()),
            "the widget's count: {}",
            summary.body
        );
    }

    // The gate itself, which the detail route puts in front of a read that
    // would also refuse.
    let task_id: Uuid = task.parse().expect("a uuid");
    for (user, expected) in [(insider_id, true), (outsider_id, false)] {
        let visible = kelir_backend::modules::workflow::repository::inbox::is_visible_to(
            &app.pool,
            fixtures::SYSTEM_TENANT_ID,
            user,
            task_id,
        )
        .await
        .expect("ask the gate");
        assert_eq!(visible, expected, "the gate for {user}");
    }

    let told: Vec<Uuid> = sqlx::query_scalar(
        "SELECT n.recipient_user_id FROM notifications n
           JOIN workflow_instances i ON i.id = n.workflow_instance_id
          WHERE i.document_id = $1 AND n.notification_type = 'TASK_ASSIGNED'",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .expect("the task's notifications");
    assert_eq!(
        told,
        vec![insider_id],
        "only the department's holder is told"
    );
}

// ---------------------------------------------------------------------------
// #579 — the `test-engineer` campaign's gaps (PR #628)
// ---------------------------------------------------------------------------
//
// Each test below was written against a mutation the builder did not list and
// that left the suite above green, or red only because a fixture left every
// holder outside any `users.department_id`. Each is seen red against its
// mutation, run 2026-10-01.

/// The administrator's id, placed in `department` by `users.department_id`.
async fn administrator_in(app: &TestApp, department: Option<Uuid>) -> Uuid {
    let admin: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(common::ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");
    place_in(app, admin, department).await;
    admin
}

/// The users a document's `TASK_ASSIGNED` notifications went to, sorted.
async fn told_about(app: &TestApp, document: Uuid) -> Vec<Uuid> {
    let mut told: Vec<Uuid> = sqlx::query_scalar(
        "SELECT n.recipient_user_id FROM notifications n
           JOIN workflow_instances i ON i.id = n.workflow_instance_id
          WHERE i.document_id = $1 AND n.notification_type = 'TASK_ASSIGNED'",
    )
    .bind(document)
    .fetch_all(&app.pool)
    .await
    .expect("the document's notifications");
    told.sort();
    told
}

/// A submitted document, sent back by `approver` and now `RETURNED`.
async fn returned(app: &TestApp, token: &str, approver: &str, id: Uuid) {
    assert_eq!(submit(app, token, id).await.status, StatusCode::OK);
    let task = open_task_of(app, id).await;
    let sent_back = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(approver),
            json!({ "action": "RETURN", "comment": "Attach the quotation." }),
        )
        .await;
    assert_eq!(sent_back.status, StatusCode::OK, "{}", sent_back.body);
    assert_eq!(stored_status(app, id).await, "RETURNED");
}

/// **A decision and a reassign through an `OWNER_DEPARTMENT` edge are measured
/// by the owner's department, never by the caller's** ([#579] criteria 8 and
/// 10, the product owner's Q1).
///
/// Everyone here sits in a department by `users.department_id` as well as by
/// grant, as people do: the owner and the insider in X, and the outsider and
/// the administrator in Z. So a reader handed the decider, or the
/// administrator who reassigns, finds a live department, and only the owner's
/// is the right one.
///
/// **Seen red, 2026-10-01**, against `decide` passing the decider
/// (`Some(user_id)`) to the reader: Z's holder decides with a 200. And against
/// `reassign` passing the administrator: the reassign to Z's holder is a 200.
/// The builder's tests went red under both only because their holders had no
/// `users.department_id`, so the wrong reader answered `Unset`.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn an_owner_department_edge_is_the_owners_whoever_decides_or_reassigns() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-TE-X", "Owner's").await;
    let other = department(&app, "OD-TE-Z", "Another").await;
    administrator_in(&app, Some(other)).await;
    let (_, owner_token) = owner(&app, "od.te.owner", Some(own)).await;
    let (insider_id, insider) = holder_in(&app, "od.te.x", Some(own), &[]).await;
    place_in(&app, insider_id, Some(own)).await;
    let (outsider_id, outsider) = holder_in(&app, "od.te.z", Some(other), &[]).await;
    place_in(&app, outsider_id, Some(other)).await;

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_edge_workflow("wf_od_te_edge"),
        "PR_OD_TE_EDGE",
    )
    .await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    let refused = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/reassign"),
            Some(&token),
            json!({ "userId": outsider_id }),
        )
        .await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a reassign by an administrator in Z let Z's holder through: {}",
        refused.body
    );
    assert_eq!(
        refused.body["error"]["details"][0]["code"], "TARGET_CANNOT_DECIDE",
        "{}",
        refused.body
    );

    let refused = decide(&app, &outsider, task, "APPROVE").await;
    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "Z's holder decided through the owner's department edge: {}",
        refused.body
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");

    let decided = decide(&app, &insider, task, "APPROVE").await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(stored_status(&app, id).await, "COMPLETED");
}

/// **A resubmission is the creator's, whoever sends it** ([#579] criterion
/// 11, the product owner's Q1 at the resubmit).
///
/// Two returned documents, both drafted by the owner in X. On the first,
/// `RESUBMIT` is allowed by `OWNER`, and the administrator, in Z, may not send
/// it. On the second it is allowed by the approver role, and a clerk in Z who
/// holds it sends it: the task comes back to X, not to the clerk's Z.
///
/// **Seen red, 2026-10-01**, against `resubmit_workflow` passing `actor` to
/// the reader in place of `subject.created_by`: the administrator's
/// resubmission of the owner's document through `RESUBMIT: OWNER` is a 200.
/// The builder's resubmit test resubmits as the owner, so `actor` and the
/// creator were one person.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn a_resubmission_by_another_user_is_measured_by_the_creator() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-TE-RS-X", "Owner's").await;
    let other = department(&app, "OD-TE-RS-Z", "Another").await;
    administrator_in(&app, Some(other)).await;
    let (_, owner_token) = owner(&app, "od.te.rs.owner", Some(own)).await;
    let (_, insider) = holder_in(&app, "od.te.rs.x", Some(own), &[]).await;
    let (clerk_id, clerk) =
        holder_in(&app, "od.te.rs.clerk", None, &[fixtures::ADMIN_ROLE_ID]).await;
    place_in(&app, clerk_id, Some(other)).await;

    let mut by_owner = returnable_workflow("wf_od_te_rs_owner");
    by_owner["states"][0]["task"]["assignment"] = owner_department_rule();
    let owners_only = owned_draft(&app, &token, &owner_token, by_owner, "PR_OD_TE_RS_O").await;
    returned(&app, &token, &insider, owners_only).await;

    let refused = submit(&app, &token, owners_only).await;
    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "the administrator resubmitted the owner's document through `RESUBMIT: OWNER`: {}",
        refused.body
    );
    assert_eq!(stored_status(&app, owners_only).await, "RETURNED");

    let mut by_role = returnable_workflow("wf_od_te_rs_role");
    by_role["states"][0]["task"]["assignment"] = owner_department_rule();
    by_role["transitions"][3]["allowedBy"] = json!(format!("ROLE:{APPROVER_ROLE}"));
    let anyones = owned_draft(&app, &token, &owner_token, by_role, "PR_OD_TE_RS_R").await;
    returned(&app, &token, &insider, anyones).await;

    let resubmitted = submit(&app, &clerk, anyones).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);
    let task = open_task_of(&app, anyones).await;
    assert_eq!(
        candidate_department(&app, task).await,
        Some(own),
        "the resubmitted task went to the resubmitter's department"
    );
}

/// **A document with no creator is refused as no department** ([#579]
/// criterion 5).
///
/// `documents.created_by` is nullable, and `OwnerDepartment::Unset` is
/// documented as covering it.
///
/// **Seen red, 2026-10-01**, against `of_document` mapping a missing creator to
/// `OwnerDepartment::Gone(Uuid::nil())`: the refusal names department
/// `00000000-…` as not live.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn a_document_with_no_creator_is_refused_as_no_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-TE-NC", "Owner's").await;
    let (_, owner_token) = owner(&app, "od.te.nc", Some(own)).await;
    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_te_nc"),
        "PR_OD_TE_NC",
    )
    .await;
    sqlx::query("UPDATE documents SET created_by = NULL WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("forget the creator");

    let message = refused_submit(&app, &token, id).await;
    assert!(
        message.starts_with("the document's creator belongs to no department"),
        "{message}"
    );
}

/// **A reassign after the owner moves reads the edge live, as a decision
/// does** ([#579] criterion 9 at the reassign, the product owner's Q2).
///
/// The task and the edge are both scoped. The owner moves from X to Y after
/// the task is raised, so the edge now admits Y alone: a reassign to X's
/// holder is refused even though the task was raised for X, and one to Y's
/// holder goes through.
///
/// **Seen red, 2026-10-01**, against `reassign` measuring the edge by the
/// task's `candidate_department_id` when it has one: the reassign to X's
/// holder is a 200. The builder's drift test drives `decide` only.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn a_reassign_after_the_owner_moves_reads_the_edge_live() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let before = department(&app, "OD-TE-RD-X", "Before").await;
    let after = department(&app, "OD-TE-RD-Y", "After").await;
    let (owner_id, owner_token) = owner(&app, "od.te.rd.owner", Some(before)).await;
    let (old_side, _) = holder_in(&app, "od.te.rd.x", Some(before), &[]).await;
    let (new_side, _) = holder_in(&app, "od.te.rd.y", Some(after), &[]).await;

    let mut both = owner_task_workflow("wf_od_te_rd");
    both["transitions"] = owner_edge_workflow("wf_od_te_rd")["transitions"].clone();
    let id = owned_draft(&app, &token, &owner_token, both, "PR_OD_TE_RD").await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;
    assert_eq!(candidate_department(&app, task).await, Some(before));

    place_in(&app, owner_id, Some(after)).await;

    let reassign_uri = format!("/api/v1/workflow/tasks/{task}/reassign");
    let refused = app
        .post(&reassign_uri, Some(&token), json!({ "userId": old_side }))
        .await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the reassign measured the edge by the task's old department: {}",
        refused.body
    );
    assert_eq!(
        refused.body["error"]["details"][0]["code"], "TARGET_CANNOT_DECIDE",
        "{}",
        refused.body
    );

    let moved = app
        .post(&reassign_uri, Some(&token), json!({ "userId": new_side }))
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
}

/// **An unscoped holder of the role is offered an `OWNER_DEPARTMENT` task and
/// told about it** ([#579] criterion 12 with criterion 7, **D-48**).
///
/// The inbox offers a department task to an unscoped grant, and a claim by one
/// succeeds, so the notification reaches it too: a role task reaches
/// everybody the inbox offers it to.
///
/// **Seen red, 2026-10-01**, against `OR ur.department_id IS NULL` dropped
/// from `notification::repository::holders_of_role`: the unscoped holder sees
/// the task and is not told. The builder's surfaces test has no unscoped
/// holder, and neither `notifications` nor `task_inbox` went red.
///
/// [#579]: https://github.com/sujanto-gaws/kelir/issues/579
#[tokio::test]
async fn an_owner_department_task_reaches_an_unscoped_holder_on_every_surface() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let own = department(&app, "OD-TE-UN-X", "Owner's").await;
    let (_, owner_token) = owner(&app, "od.te.un.owner", Some(own)).await;
    let (insider_id, _) = holder_in(&app, "od.te.un.x", Some(own), &[]).await;
    let (anywhere_id, anywhere) = holder_in(&app, "od.te.un.any", None, &[]).await;

    let id = owned_draft(
        &app,
        &token,
        &owner_token,
        owner_task_workflow("wf_od_te_un"),
        "PR_OD_TE_UN",
    )
    .await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    let inbox = app.get("/api/v1/tasks", Some(&anywhere)).await;
    assert_eq!(inbox.status, StatusCode::OK, "{}", inbox.body);
    assert_eq!(inbox.body["meta"]["total"], json!(1), "{}", inbox.body);
    assert_eq!(
        inbox.body["data"][0]["id"],
        json!(task.to_string()),
        "{}",
        inbox.body
    );

    let mut expected = vec![insider_id, anywhere_id];
    expected.sort();
    assert_eq!(
        told_about(&app, id).await,
        expected,
        "the unscoped holder is offered the task and must be told"
    );
}

// ---------------------------------------------------------------------------
// D-114 (#613) — a revision published with a scoped `ROLE` rule keeps running
// ---------------------------------------------------------------------------

/// Writes `value` at `pointer` (a `{a,b,c}` text path) of a published
/// definition, behind the API's back, and reads it back so the fixture is known
/// to hold. The engine reads `definition_json`, and nothing re-checks a
/// published revision, so this is the shape a revision published before D-114
/// has.
async fn published_with(app: &TestApp, id: Uuid, pointer: &str, value: Value) {
    let updated = sqlx::query(
        "UPDATE workflow_definitions SET definition_json = jsonb_set(definition_json, $2::text[], $3) \
         WHERE id = $1 AND status = 'ACTIVE'",
    )
    .bind(id)
    .bind(pointer)
    .bind(&value)
    .execute(&app.pool)
    .await
    .expect("write the definition behind the API's back");
    assert_eq!(updated.rows_affected(), 1, "the revision is not ACTIVE");

    let stored: Value = sqlx::query_scalar(
        "SELECT definition_json #> $2::text[] FROM workflow_definitions WHERE id = $1",
    )
    .bind(id)
    .bind(pointer)
    .fetch_one(&app.pool)
    .await
    .expect("read the definition back");
    assert_eq!(stored, value, "the fixture did not store the scope");
}

/// **A revision published with a scoped `ROLE` rule keeps assigning
/// tenant-wide** (**D-114** A, #613; JWSS §5.3). The publish refuses the scope
/// from now on, and nothing re-checks a revision already `ACTIVE`, so the
/// engine must go on doing what it did: offer the task to the role in the
/// whole tenant, and let any holder decide it, rather than start reading a
/// scope nobody's revision was published with.
///
/// Three placements: a department code on the task's assignment, where an
/// approver of another department sees and decides the task; a code naming no
/// department, which a `DEPARTMENT_ROLE` would refuse as `ASSIGNMENT_UNRESOLVED`
/// and this submits; and a scope on the edge's `allowedBy`.
#[tokio::test]
async fn a_published_role_rule_with_a_scope_keeps_assigning_tenant_wide() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    department(&app, "DEPT-FIN", "Finance").await;
    let procurement = department(&app, "DEPT-PROC", "Procurement").await;

    let outsider = approver(&app, "wf.proc.rolescope").await;
    scope_grant_to(&app, "wf.proc.rolescope", procurement).await;

    let candidate_department = |task: Uuid| {
        let pool = app.pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT candidate_department_id FROM workflow_tasks WHERE id = $1",
            )
            .bind(task)
            .fetch_one(&pool)
            .await
            .expect("read the task's department")
        }
    };

    // The task's assignment, scoped to Finance after the publish.
    let workflow = publish_workflow(&app, &token, role_workflow("wf_kept_scope")).await;
    published_with(
        &app,
        workflow,
        "{states,0,task,assignment,departmentScope}",
        json!("DEPT-FIN"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_KEPT_SCOPE", Some(workflow)).await;

    let id = draft(&app, &token, type_id).await;
    let submitted = submit(&app, &token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    let task = open_task_of(&app, id).await;

    assert_eq!(
        candidate_department(task).await,
        None,
        "a ROLE rule's scope was read: the task is offered to one department"
    );

    let inbox = app.get("/api/v1/tasks", Some(&outsider)).await;
    assert_eq!(inbox.status, StatusCode::OK, "{}", inbox.body);
    assert!(
        inbox.body["data"]
            .as_array()
            .expect("the inbox is a list")
            .iter()
            .any(|row| row["id"] == json!(task.to_string())),
        "Procurement's approver was not offered a tenant-wide task: {}",
        inbox.body
    );

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&outsider),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(
        decided.status,
        StatusCode::OK,
        "a tenant-wide task was refused to an approver of another department: {}",
        decided.body
    );
    assert_eq!(stored_status(&app, id).await, "COMPLETED");

    // A code naming no department: a scope that is read would refuse the submit.
    let workflow = publish_workflow(&app, &token, role_workflow("wf_kept_nowhere")).await;
    published_with(
        &app,
        workflow,
        "{states,0,task,assignment,departmentScope}",
        json!("DEPT-NOWHERE"),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_KEPT_NOWHERE", Some(workflow)).await;

    let id = draft(&app, &token, type_id).await;
    let submitted = submit(&app, &token, id).await;
    assert_eq!(
        submitted.status,
        StatusCode::OK,
        "a ROLE rule's scope was read and refused the submit: {}",
        submitted.body
    );
    assert!(
        !submitted.body.to_string().contains("ASSIGNMENT_UNRESOLVED"),
        "{}",
        submitted.body
    );
    assert_eq!(
        candidate_department(open_task_of(&app, id).await).await,
        None
    );

    // The edge's `allowedBy`, scoped to Finance after the publish.
    let workflow = publish_workflow(&app, &token, role_workflow("wf_kept_edge")).await;
    published_with(
        &app,
        workflow,
        "{transitions,0,allowedBy}",
        json!({ "assigneeType": "ROLE", "roleCode": APPROVER_ROLE, "departmentScope": "DEPT-FIN" }),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_KEPT_EDGE", Some(workflow)).await;

    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let task = open_task_of(&app, id).await;

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&outsider),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(
        decided.status,
        StatusCode::OK,
        "a ROLE edge's scope was read and refused another department's approver: {}",
        decided.body
    );
    assert_eq!(stored_status(&app, id).await, "COMPLETED");
}

// ---------------------------------------------------------------------------
// #706 — `actor.roles` and `actor.departmentId` at a decision
// ---------------------------------------------------------------------------

/// [`role_workflow`] whose approval goes to `MATCHED` where `condition` holds
/// and to `UNMATCHED` where it does not. Both are final and `COMPLETED`, so
/// the instance's state is the only thing that says which edge was taken.
fn routed_decision(key: &str, condition: Value) -> Value {
    let mut definition = role_workflow(key);
    let states = definition["states"].as_array_mut().expect("states");
    // `COMPLETED` is reached by nothing here, which S6 refuses.
    states.retain(|state| state["code"] != "COMPLETED");

    for code in ["MATCHED", "UNMATCHED"] {
        states.push(json!({
            "code": code, "name": code, "mapsToDocumentStatus": "COMPLETED", "isFinal": true
        }));
    }

    definition["transitions"] = json!([
        { "from": "MANAGER_APPROVAL", "to": "MATCHED", "action": "APPROVE",
          "allowedBy": format!("ROLE:{APPROVER_ROLE}"), "condition": condition },
        { "from": "MANAGER_APPROVAL", "to": "UNMATCHED", "action": "APPROVE",
          "allowedBy": format!("ROLE:{APPROVER_ROLE}") },
        { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
          "allowedBy": format!("ROLE:{APPROVER_ROLE}") }
    ]);

    definition
}

/// A document of `type_id`, drafted and submitted by `token` and approved by
/// `decider`. Gives the state the approval reached, after asserting it was
/// not refused: a condition that could not be evaluated is a 422, and a
/// fallback taken because of one would be a different defect.
async fn decided_state(app: &TestApp, token: &str, decider: &str, type_id: Uuid) -> String {
    let id = draft(app, token, type_id).await;
    let submitted = submit(app, token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let task = open_task_of(app, id).await;
    let decided = decide(app, decider, task, "APPROVE").await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    instance_of(app, id).await.expect("an instance").1
}

/// **#706 AC2: `actor.roles` is the decider's role codes, read at the
/// decision.** A condition asking for `WF-SENIOR` routes its holder to
/// `MATCHED` and an approver without it to `UNMATCHED`. Then the holder's
/// grant is soft-deleted and they decide again **with the same token**, whose
/// `roles` claim still names `WF-SENIOR`: the decision routes to `UNMATCHED`,
/// so the roles are read fresh and not taken from the token.
#[tokio::test]
async fn a_condition_on_the_actors_roles_reads_the_deciders_roles_fresh() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let senior = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "WF-SENIOR",
        &[],
    )
    .await;
    let (senior_id, senior_token) = holder_in(&app, "wf.roles.senior", None, &[senior]).await;
    let (_, plain_token) = holder_in(&app, "wf.roles.plain", None, &[]).await;

    let workflow = publish_workflow(
        &app,
        &token,
        routed_decision(
            "wf_routed_roles",
            json!({ "in": ["WF-SENIOR", { "var": "actor.roles" }] }),
        ),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_ROUTED_ROLES", Some(workflow)).await;

    assert_eq!(
        decided_state(&app, &token, &senior_token, type_id).await,
        "MATCHED",
        "the holder of WF-SENIOR was not seen to hold it"
    );
    assert_eq!(
        decided_state(&app, &token, &plain_token, type_id).await,
        "UNMATCHED",
        "an approver without WF-SENIOR was seen to hold it"
    );

    let removed =
        sqlx::query("UPDATE user_roles SET deleted_at = now() WHERE user_id = $1 AND role_id = $2")
            .bind(senior_id)
            .bind(senior)
            .execute(&app.pool)
            .await
            .expect("remove the grant");
    assert_eq!(removed.rows_affected(), 1, "the grant was not removed");

    assert_eq!(
        decided_state(&app, &token, &senior_token, type_id).await,
        "UNMATCHED",
        "a removed role still matched: the roles were not read at the decision"
    );
}

/// **#706 AC2: a grant past its `valid_to` is not in `actor.roles`.** The
/// grant's window is the one `holds_role` and the permissions read apply:
/// `valid_to` before today is a role the user no longer holds.
#[tokio::test]
async fn a_role_grant_past_its_valid_to_is_not_among_the_actors_roles() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let senior = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "WF-SENIOR",
        &[],
    )
    .await;
    let (senior_id, senior_token) = holder_in(&app, "wf.roles.lapsed", None, &[senior]).await;

    let workflow = publish_workflow(
        &app,
        &token,
        routed_decision(
            "wf_routed_lapsed",
            json!({ "in": ["WF-SENIOR", { "var": "actor.roles" }] }),
        ),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_ROUTED_LAPSED", Some(workflow)).await;

    assert_eq!(
        decided_state(&app, &token, &senior_token, type_id).await,
        "MATCHED"
    );

    let lapsed = sqlx::query(
        "UPDATE user_roles SET valid_to = current_date - 1 WHERE user_id = $1 AND role_id = $2",
    )
    .bind(senior_id)
    .bind(senior)
    .execute(&app.pool)
    .await
    .expect("end the grant");
    assert_eq!(lapsed.rows_affected(), 1, "the grant was not ended");

    assert_eq!(
        decided_state(&app, &token, &senior_token, type_id).await,
        "UNMATCHED",
        "a grant past its valid_to still matched"
    );
}

/// **#706 AC3: `actor.departmentId` is the decider's `users.department_id`.**
/// A condition naming departments X and W routes a decider in X to
/// `MATCHED`, and one in Y, or in none, to `UNMATCHED`. The one in none reads
/// `null`, and the decision is a 200: the condition is false, not an error.
///
/// **No liveness check**: W is soft-deleted before its member decides, and
/// the stored id still matches. A condition reads a fact about the user, which
/// stays true while the department is deleted; `OwnerDepartment` refuses a
/// deleted department because assignment cannot resolve it, and this does not.
#[tokio::test]
async fn a_condition_on_the_actors_department_reads_the_deciders_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let x = department(&app, "WF-ROUTE-X", "Routed X").await;
    let y = department(&app, "WF-ROUTE-Y", "Routed Y").await;
    let w = department(&app, "WF-ROUTE-W", "Routed W").await;

    let (in_x, in_x_token) = holder_in(&app, "wf.dept.x", None, &[]).await;
    let (in_y, in_y_token) = holder_in(&app, "wf.dept.y", None, &[]).await;
    let (_, nowhere_token) = holder_in(&app, "wf.dept.none", None, &[]).await;
    let (in_w, in_w_token) = holder_in(&app, "wf.dept.w", None, &[]).await;
    place_in(&app, in_x, Some(x)).await;
    place_in(&app, in_y, Some(y)).await;
    place_in(&app, in_w, Some(w)).await;

    let workflow = publish_workflow(
        &app,
        &token,
        routed_decision(
            "wf_routed_department",
            json!({ "or": [
                { "==": [{ "var": "actor.departmentId" }, x.to_string()] },
                { "==": [{ "var": "actor.departmentId" }, w.to_string()] }
            ] }),
        ),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_ROUTED_DEPT", Some(workflow)).await;

    assert_eq!(
        decided_state(&app, &token, &in_x_token, type_id).await,
        "MATCHED",
        "a decider in X was not seen in X"
    );
    assert_eq!(
        decided_state(&app, &token, &in_y_token, type_id).await,
        "UNMATCHED",
        "a decider in Y was seen in X"
    );
    assert_eq!(
        decided_state(&app, &token, &nowhere_token, type_id).await,
        "UNMATCHED",
        "a decider in no department matched"
    );

    let deleted = sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(w)
        .execute(&app.pool)
        .await
        .expect("delete W");
    assert_eq!(deleted.rows_affected(), 1);

    assert_eq!(
        decided_state(&app, &token, &in_w_token, type_id).await,
        "MATCHED",
        "a deleted department's member was not given its stored id"
    );
}

/// **#706 AC9: a revision already published is not re-checked.** One whose
/// condition reads `document.amount`, which the publish now refuses, is
/// written behind the API's back, the shape a revision published before #706
/// has. It starts, and its decision routes as it did: `document.amount` reads
/// as nothing, the condition is false, and the fallback is taken, silently.
#[tokio::test]
async fn a_published_revision_reading_document_amount_keeps_its_silent_fallback() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let decider = approver(&app, "wf.amount.kept").await;

    let workflow = publish_workflow(
        &app,
        &token,
        routed_decision(
            "wf_kept_amount",
            json!({ ">": [{ "var": "formData.amount" }, 0] }),
        ),
    )
    .await;
    published_with(
        &app,
        workflow,
        "{transitions,0,condition}",
        json!({ ">": [{ "var": "document.amount" }, 0] }),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_KEPT_AMOUNT", Some(workflow)).await;

    assert_eq!(
        decided_state(&app, &token, &decider, type_id).await,
        "UNMATCHED",
        "document.amount is not built, so the condition is false and the fallback is taken"
    );
}

// ---------------------------------------------------------------------------
// #706 — the `test-engineer` campaign on row 14: the actor through delegation
// and through an index
// ---------------------------------------------------------------------------

/// **#706: a delegated decision's actor is the delegate who decides, never the
/// delegator** (JWSS §6.1; the actor is the person acting). The holder of the
/// task, who alone holds `WF-HANDING`, claims it and hands it to a colleague,
/// and the colleague approves. The condition holds only for the colleague's
/// own facts: their `userId`, and no `WF-HANDING` among their roles. An actor
/// built from the task's `delegated_from_user_id` routes to `UNMATCHED`.
///
/// Found by the `test-engineer` campaign on row 14: every other actor test
/// decides an undelegated task, where the delegator is `None` and a build from
/// it falls back to the decider.
#[tokio::test]
async fn a_delegated_decisions_actor_is_the_delegate_and_not_the_delegator() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let handing = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "WF-HANDING",
        &[],
    )
    .await;
    let (holder_id, holder_token) = holder_in(&app, "wf.delegated.holder", None, &[handing]).await;
    let (delegate_id, delegate_token) = holder_in(&app, "wf.delegated.delegate", None, &[]).await;

    let workflow = publish_workflow(
        &app,
        &token,
        routed_decision(
            "wf_routed_delegated",
            json!({ "and": [
                { "==": [{ "var": "actor.userId" }, delegate_id.to_string()] },
                { "!": [{ "in": ["WF-HANDING", { "var": "actor.roles" }] }] }
            ] }),
        ),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_ROUTED_DELEGATED", Some(workflow)).await;

    let id = draft(&app, &token, type_id).await;
    let submitted = submit(&app, &token, id).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    let task = open_task_of(&app, id).await;

    let claimed = claim(&app, &holder_token, task).await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    let handed = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/delegation"),
            Some(&holder_token),
            json!({ "delegateUserId": delegate_id }),
        )
        .await;
    assert_eq!(handed.status, StatusCode::OK, "{}", handed.body);

    let delegator: Option<Uuid> =
        sqlx::query_scalar("SELECT delegated_from_user_id FROM workflow_tasks WHERE id = $1")
            .bind(task)
            .fetch_one(&app.pool)
            .await
            .expect("read the task's delegator");
    assert_eq!(delegator, Some(holder_id), "the task was not delegated");

    let decided = decide(&app, &delegate_token, task, "APPROVE").await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    assert_eq!(
        instance_of(&app, id).await.expect("an instance").1,
        "MATCHED",
        "the delegated decision's actor was not the delegate who decided"
    );
}

/// **#706: `actor.roles.<index>`, which a publish accepts, reads the role at
/// that place in code order** through the engine's evaluator. A decider holding
/// `WF-AA-FIRST` and the approver role reads `WF-AA-FIRST` at `0` and
/// `WF-APPROVER` at `1`, and routes to `MATCHED`; an approver holding nothing
/// else reads `WF-APPROVER` at `0` and routes to `UNMATCHED`, and the decision
/// is a 200, not a refusal.
///
/// Found by the `test-engineer` campaign on row 14: the publish check accepts
/// an index after `actor.roles`, and no test read one through `RuleEvaluator`,
/// so a path the publish accepts and the engine reads as null would have been
/// the silent fallback #706 ends.
#[tokio::test]
async fn an_index_into_the_actors_roles_reads_them_in_code_order() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let first = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "WF-AA-FIRST",
        &[],
    )
    .await;
    let (_, first_token) = holder_in(&app, "wf.roles.indexed", None, &[first]).await;
    let (_, plain_token) = holder_in(&app, "wf.roles.unindexed", None, &[]).await;

    let workflow = publish_workflow(
        &app,
        &token,
        routed_decision(
            "wf_routed_indexed",
            json!({ "and": [
                { "==": [{ "var": "actor.roles.0" }, "WF-AA-FIRST"] },
                { "==": [{ "var": "actor.roles.1" }, APPROVER_ROLE] }
            ] }),
        ),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_ROUTED_INDEXED", Some(workflow)).await;

    assert_eq!(
        decided_state(&app, &token, &first_token, type_id).await,
        "MATCHED",
        "actor.roles.0 and actor.roles.1 did not read the roles in code order"
    );
    assert_eq!(
        decided_state(&app, &token, &plain_token, type_id).await,
        "UNMATCHED",
        "an approver holding no WF-AA-FIRST matched"
    );
}

// ---------------------------------------------------------------------------
// #763 — a requested department must be a live department of the tenant
// ---------------------------------------------------------------------------
//
// The product owner's answer of 2026-11-06 (option A): `REQUESTED_DEPARTMENT`
// resolves as `OWNER_DEPARTMENT` does (**D-99**). `direct` asks, once, for a
// department of this tenant with that id and `deleted_at IS NULL`, so a
// deleted one and another tenant's are refused as `ASSIGNMENT_UNRESOLVED`,
// and an `INACTIVE` one still resolves. Each test below holds an `INACTIVE`
// control beside the refused case.
//
// **Seen red, 2026-11-06**, against `7fa2ae2`, whose `direct` took the id as
// it was: every submit, resubmit and decision below that is refused here was
// a 200 there.

/// The scope under test, as a `DEPARTMENT_ROLE` rule on the approver role.
fn requested_department_rule() -> Value {
    json!({
        "assigneeType": "DEPARTMENT_ROLE",
        "roleCode": APPROVER_ROLE,
        "departmentScope": "REQUESTED_DEPARTMENT",
    })
}

/// Sets a draft's `requested_for_department_id` by SQL, which reaches a
/// department the API would not offer: another tenant's.
async fn request_for(app: &TestApp, document: Uuid, department: Uuid) {
    let updated =
        sqlx::query("UPDATE documents SET requested_for_department_id = $1 WHERE id = $2")
            .bind(department)
            .bind(document)
            .execute(&app.pool)
            .await
            .expect("set the requested department");
    assert_eq!(updated.rows_affected(), 1, "the document was not found");
}

async fn deactivate_department(app: &TestApp, department: Uuid) {
    sqlx::query("UPDATE departments SET status = 'INACTIVE' WHERE id = $1")
        .bind(department)
        .execute(&app.pool)
        .await
        .expect("deactivate the department");
}

async fn delete_department(app: &TestApp, department: Uuid) {
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(department)
        .execute(&app.pool)
        .await
        .expect("delete the department");
}

/// The refusal's first sentence for a requested department that is not live.
fn requested_not_live(department: Uuid) -> String {
    format!(
        "the document is requested for department {department}, which is not a live \
         department in this tenant, so REQUESTED_DEPARTMENT resolves to nothing. "
    )
}

/// **A requested department that is deleted refuses the submit, naming it, and
/// an `INACTIVE` one routes** ([#763] criteria 1, 3 and 5).
///
/// [#763]: https://github.com/sujanto-gaws/kelir/issues/763
#[tokio::test]
async fn a_deleted_requested_department_refuses_the_submit_and_an_inactive_one_routes() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let gone = department(&app, "RD-GONE", "Closed").await;
    let asleep = department(&app, "RD-ASLEEP", "Wound down").await;
    delete_department(&app, gone).await;
    deactivate_department(&app, asleep).await;

    let mut definition = role_workflow("wf_rd_submit");
    definition["states"][0]["task"]["assignment"] = requested_department_rule();
    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_RD_SUBMIT", Some(workflow)).await;

    let refused = draft(&app, &token, type_id).await;
    request_for(&app, refused, gone).await;
    let message = refused_submit(&app, &token, refused).await;
    assert!(message.starts_with(&requested_not_live(gone)), "{message}");

    let routed = draft(&app, &token, type_id).await;
    request_for(&app, routed, asleep).await;
    let submitted = submit(&app, &token, routed).await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    let task = open_task_of(&app, routed).await;
    assert_eq!(candidate_department(&app, task).await, Some(asleep));
}

/// **Another tenant's department, written by SQL, refuses the submit as a
/// deleted one does** ([#763] criterion 4). `documents` has no tenant key on
/// the column, so its foreign key admits the department; `direct` does not.
///
/// [#763]: https://github.com/sujanto-gaws/kelir/issues/763
#[tokio::test]
async fn a_requested_department_is_read_in_this_tenant_only() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let other_tenant = fixtures::create_tenant(&app.pool, "RD-OTHER", "Other").await;
    let foreign = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name)
         VALUES ($1, $2, 'RD-FOREIGN', 'Foreign')",
    )
    .bind(foreign)
    .bind(other_tenant)
    .execute(&app.pool)
    .await
    .expect("another tenant's department");

    let mut definition = role_workflow("wf_rd_abroad");
    definition["states"][0]["task"]["assignment"] = requested_department_rule();
    let id = owned_draft(&app, &token, &token, definition, "PR_RD_ABROAD").await;
    request_for(&app, id, foreign).await;

    let message = refused_submit(&app, &token, id).await;
    assert!(
        message.starts_with(&requested_not_live(foreign)),
        "{message}"
    );
}

/// **A draft already naming a department that is then deleted is not
/// rewritten, and its submit is refused as #763 refuses it** ([#902]
/// criterion 6). The department is named through the API while it is live,
/// then retired through the API, which a document naming it does not refuse.
/// The draft still reads the department, an edit that does not send the field
/// saves and keeps it, and the submit answers #763's `ASSIGNMENT_UNRESOLVED`.
///
/// Not red before the fix: #902 adds a refusal when a draft *names* a deleted
/// department, and this holds that a draft already naming one is untouched.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_draft_naming_a_department_deleted_later_keeps_it_and_its_submit_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let later_gone = department(&app, "RD-LATER-GONE", "Closed later").await;

    let mut definition = role_workflow("wf_rd_later");
    definition["states"][0]["task"]["assignment"] = requested_department_rule();
    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_RD_LATER", Some(workflow)).await;

    let created = app
        .post(
            "/api/v1/documents",
            Some(&token),
            json!({
                "documentTypeId": type_id,
                "title": "Requested while live",
                "formData": { "amount": 45_000_000 },
                "requestedForDepartmentId": later_gone,
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id: Uuid = created.body["data"]["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid");

    let retired = app
        .send(
            Method::DELETE,
            &format!("/api/v1/organization/departments/{later_gone}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(retired.status, StatusCode::NO_CONTENT, "{}", retired.body);

    let uri = format!("/api/v1/documents/{id}");
    let read = app.get(&uri, Some(&token)).await;
    assert_eq!(
        read.body["data"]["requestedForDepartmentId"],
        json!(later_gone)
    );

    let edited = app
        .put(&uri, Some(&token), json!({ "title": "Edited after" }))
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(
        edited.body["data"]["requestedForDepartmentId"],
        json!(later_gone)
    );

    let message = refused_submit(&app, &token, id).await;
    assert!(
        message.starts_with(&requested_not_live(later_gone)),
        "{message}"
    );
}

/// **A resubmit whose requested department was deleted since the submit is
/// refused, and the document stays returned** ([#763] criterion 3).
///
/// [#763]: https://github.com/sujanto-gaws/kelir/issues/763
#[tokio::test]
async fn a_resubmit_whose_requested_department_was_deleted_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let gone = department(&app, "RD-RS-GONE", "Closed").await;
    let asleep = department(&app, "RD-RS-ASLEEP", "Wound down").await;
    let (_, returner) = holder_in(&app, "rd.rs.holder", None, &[]).await;

    let mut definition = returnable_workflow("wf_rd_rs");
    definition["states"][0]["task"]["assignment"] = requested_department_rule();
    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_RD_RS", Some(workflow)).await;

    let mut returned = Vec::new();
    for department in [gone, asleep] {
        let id = draft(&app, &token, type_id).await;
        request_for(&app, id, department).await;
        assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
        let task = open_task_of(&app, id).await;
        let sent_back = app
            .post(
                &format!("/api/v1/workflow/tasks/{task}/decision"),
                Some(&returner),
                json!({ "action": "RETURN", "comment": "Name the cost centre." }),
            )
            .await;
        assert_eq!(sent_back.status, StatusCode::OK, "{}", sent_back.body);
        returned.push(id);
    }
    delete_department(&app, gone).await;
    deactivate_department(&app, asleep).await;

    let tasks = "SELECT count(*) FROM workflow_tasks WHERE document_id = $1";
    let tasks_before = count_rows(&app, tasks, returned[0]).await;
    let refused = submit(&app, &token, returned[0]).await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    let detail = &refused.body["error"]["details"][0];
    assert_eq!(detail["code"], "ASSIGNMENT_UNRESOLVED", "{detail}");
    assert_eq!(
        detail["path"], "states.MANAGER_APPROVAL.task.assignment.departmentScope",
        "{detail}"
    );
    assert!(
        detail["message"]
            .as_str()
            .expect("a message")
            .starts_with(&requested_not_live(gone)),
        "{detail}"
    );
    assert_eq!(stored_status(&app, returned[0]).await, "RETURNED");
    let (_, state, _) = instance_of(&app, returned[0]).await.expect("the instance");
    assert_eq!(state, "RETURNED");
    assert_eq!(
        count_rows(&app, tasks, returned[0]).await,
        tasks_before,
        "a refused resubmit raised a task"
    );

    let resubmitted = submit(&app, &token, returned[1]).await;
    assert_eq!(resubmitted.status, StatusCode::OK, "{}", resubmitted.body);
    let task = open_task_of(&app, returned[1]).await;
    assert_eq!(candidate_department(&app, task).await, Some(asleep));
}

/// **A decision through a requested department deleted since the raise is
/// refused, and nothing is written; the task keeps the department it was
/// raised with** ([#763] criteria 3 and 8), **and since [#761] its claim is
/// refused too**.
///
/// The task is offered to the role in the requested department, and both
/// edges are scoped to it. After the delete, the department's own holder
/// still holds the task's role in its stored `candidate_department_id`, which
/// no delete rewrites ([#902]'s), so their claim passed until #761. Now no
/// decision edge resolves, so the claim answers 422 `ASSIGNMENT_UNRESOLVED`
/// and the task stays unclaimed. The holder may still ask for the decision,
/// as any holder of the role may on an unclaimed task, and the decision reads
/// the edge live and is refused. The control's department is `INACTIVE`, and
/// an unscoped holder decides it.
///
/// [#761]: https://github.com/sujanto-gaws/kelir/issues/761
/// [#763]: https://github.com/sujanto-gaws/kelir/issues/763
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_decision_through_a_deleted_requested_department_is_refused_and_writes_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let gone = department(&app, "RD-DEC-GONE", "Closed").await;
    let asleep = department(&app, "RD-DEC-ASLEEP", "Wound down").await;
    let (_, insider) = holder_in(&app, "rd.dec.insider", Some(gone), &[]).await;
    let (_, anywhere) = holder_in(&app, "rd.dec.any", None, &[]).await;

    let mut definition = role_workflow("wf_rd_dec");
    definition["states"][0]["task"]["assignment"] = requested_department_rule();
    definition["transitions"][0]["allowedBy"] = requested_department_rule();
    definition["transitions"][1]["allowedBy"] = requested_department_rule();
    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_RD_DEC", Some(workflow)).await;

    let closed = draft(&app, &token, type_id).await;
    let control = draft(&app, &token, type_id).await;
    request_for(&app, closed, gone).await;
    request_for(&app, control, asleep).await;
    for id in [closed, control] {
        assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    }
    delete_department(&app, gone).await;
    deactivate_department(&app, asleep).await;

    let task = open_task_of(&app, closed).await;
    assert_eq!(candidate_department(&app, task).await, Some(gone));
    let refused = claim(&app, &insider, task).await;
    assert_eq!(
        (
            refused.status,
            refused.body["error"]["details"][0]["code"].as_str()
        ),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("ASSIGNMENT_UNRESOLVED")
        ),
        "{}",
        refused.body
    );

    let history = "SELECT count(*) FROM workflow_history WHERE document_id = $1";
    let history_before = count_rows(&app, history, closed).await;
    let outbox_before = outbox_events(&app).await;
    for action in ["APPROVE", "REJECT"] {
        let message = refused_decision(
            &app,
            &insider,
            closed,
            action,
            &format!("transitions.MANAGER_APPROVAL.{action}.allowedBy.departmentScope"),
        )
        .await;
        assert!(message.starts_with(&requested_not_live(gone)), "{message}");
    }
    assert_eq!(open_task_of(&app, closed).await, task);
    assert_eq!(candidate_department(&app, task).await, Some(gone));
    assert_eq!(
        count_rows(&app, history, closed).await,
        history_before,
        "a refused decision wrote history"
    );
    assert_eq!(
        outbox_events(&app).await,
        outbox_before,
        "a refused decision wrote an outbox event"
    );

    let task = open_task_of(&app, control).await;
    let decided = decide(&app, &anywhere, task, "APPROVE").await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);
    assert_eq!(stored_status(&app, control).await, "COMPLETED");
}

// ---------------------------------------------------------------------------
// #765 — a task none of whose decision edges resolves is not raised
// ---------------------------------------------------------------------------
//
// **D-141**, option E (the product owner, 2026-11-06): where a task is raised,
// the `APPROVE`, `REJECT` and `RETURN` edges out of its state are judged
// against the document's `AssignmentContext`. When there is at least one and
// none resolves, the transition is refused as `ASSIGNMENT_UNRESOLVED`, one
// detail per edge at `transitions.<from>.<action>.allowedBy.<field>`, and
// writes nothing. One edge that resolves is enough, and a state with no
// decision edge raises its task as before. The submit, the resubmit and a
// decision all raise in `engine::enter_once`, which asks
// `assignment::refuse_unless_an_edge_resolves`.
//
// **Seen red, 2026-11-07**, against `e5859a3`'s behaviour (`engine.rs` put
// back to `e5859a3`, so the new check was never called): four tests here,
// `a_submit_none_of_whose_decision_edges_resolves_is_refused` (its first row
// answered 200), `a_task_whose_owner_department_edges_cannot_resolve_is_not_raised`
// (200), `a_resubmit_into_a_state_nobody_can_decide_is_refused` (200) and
// `a_decision_raising_a_task_nobody_can_decide_is_refused` (200);
// `task_inbox.rs`'s `the_raise_and_the_inbox_agree_on_every_edge_kind` (every
// row the inbox hides but `ROLE deleted` was raised with 200); and
// `assignment.rs`'s `the_raise_is_judged_in_one_place` (no call found).
// `one_decision_edge_that_resolves_raises_the_task`,
// `a_state_with_no_decision_edge_raises_its_task_as_before` and
// `a_task_stranded_after_its_raise_is_not_touched` were green there, as
// regression cases must be; the mutants below redden them.
//
// Each mutant was applied alone to the fixed `src/` and reverted. The seven
// #765 tests here, `task_inbox.rs`'s agreement test and `--lib assignment::`
// were run against each:
//
// | Mutant | Reddened |
// |---|---|
// | K1 the new check skipped (its call removed from `enter_once`) | the four red-first tests, the agreement test, `the_raise_is_judged_in_one_place` |
// | K2 every decision edge must resolve, not one | `one_decision_edge_that_resolves_raises_the_task`, the agreement test |
// | K3 a state with no decision edge judged (none counted as none resolving) | `a_state_with_no_decision_edge_raises_its_task_as_before` |
// | K3b every edge judged, not the decision edges only | `a_state_with_no_decision_edge_raises_its_task_as_before` |
// | K4 the resubmit path skipped (`fire` strips the decision edges of a `RESUBMIT`'s target before entering it) | `a_resubmit_into_a_state_nobody_can_decide_is_refused` |
// | K5 the check reads `documents.status`, judging only a `DRAFT` (which no raise sees: the submit marks the document `SUBMITTED` first, so this skips every raise) | the four red-first tests, the agreement test |
// | K5b the same, judging only a `SUBMITTED` document, so the submit and the resubmit are judged and a decision is not | `a_decision_raising_a_task_nobody_can_decide_is_refused` |
// | K6 `USER` edges skipped | `a_submit_none_of_whose_decision_edges_resolves_is_refused`, `a_decision_raising_a_task_nobody_can_decide_is_refused`, `one_decision_edge_that_resolves_raises_the_task`, the agreement test |
// | K7 `OWNER` edges skipped | `a_submit_none_of_whose_decision_edges_resolves_is_refused`, `one_decision_edge_that_resolves_raises_the_task`, the agreement test |
// | K8 `ROLE` edges skipped | `one_decision_edge_that_resolves_raises_the_task`, the agreement test |
// | K9 `DEPARTMENT_ROLE` edges skipped | the four red-first tests, `one_decision_edge_that_resolves_raises_the_task`, the agreement test |
// | K10 a raised task judged again at its decision (`fire` asks the check of its `from` state after `permits`) | `the_raise_is_judged_in_one_place` only: after `permits` it is equivalent, since `permits` refuses the chosen edge first and the check passes when it resolves |
// | K10b the same, before `permits` | `a_task_stranded_after_its_raise_is_not_touched`, `an_owner_department_edge_with_no_live_department_refuses_the_decision` |
// | M1 (test-engineer) a `USER` or `OWNER` edge refused when `users.status` is not `ACTIVE` | `the_raise_and_the_inbox_agree_beyond_deletion` (task_inbox) |
// | M2 (test-engineer) a department scope refused when `departments.status` is not `ACTIVE` | `the_raise_and_the_inbox_agree_beyond_deletion` |
// | M3 (test-engineer) `OWNER_DEPARTMENT` reads the creator's `deleted_at` | `the_raise_and_the_inbox_agree_beyond_deletion` |
// | M6 (test-engineer) conditioned decision edges skipped | `the_raise_and_the_inbox_agree_beyond_deletion` |
// | S1 (test-engineer) `insert_task` named outside the engine as a function value | `a_task_row_is_written_by_one_statement_reached_from_the_engine_alone` |
// | M10 (test-engineer) an edge with no `allowedBy` skipped instead of resolving | equivalent: no published decision edge fails to parse (meta-schema S5, D-37) |
//
// K5 and K5b read `documents.status`; M1 and M2 are the other reading of the
// required mutant "make the check read `status`": criterion 2 reads no
// `users.status` or `departments.status`, and the builder's suite passed both.
//
// K6–K9 skip an edge of that kind as if it were not a decision edge. A
// skipped `ROLE` edge that names a deleted role is still refused, by
// `hold_deciding_roles`, which runs first, so K8 is reddened only where a
// live `ROLE` edge is the one that resolves.

/// The sentence every raise refusal ends with.
const UNDECIDABLE: &str = "No APPROVE, REJECT or RETURN edge out of this state resolves, so \
                           nobody could ever decide the task this transition would create, and \
                           the transition is refused rather than raising it";

/// A `USER` rule naming `user_id` as written.
fn user_rule(user_id: &str) -> Value {
    json!({ "assigneeType": "USER", "userId": user_id })
}

/// A `ROLE` rule on `role_code`.
fn role_rule(role_code: &str) -> Value {
    json!({ "assigneeType": "ROLE", "roleCode": role_code })
}

/// A `DEPARTMENT_ROLE` rule on the approver role, scoped to `scope` or to
/// nothing.
fn department_role_rule(scope: Option<&str>) -> Value {
    let mut rule = json!({ "assigneeType": "DEPARTMENT_ROLE", "roleCode": APPROVER_ROLE });
    if let Some(scope) = scope {
        rule["departmentScope"] = json!(scope);
    }
    rule
}

/// [`role_workflow`], offered to the approver role, with `APPROVE` and
/// `REJECT` allowed by the two rules given.
fn decided_by(key: &str, approve: Value, reject: Value) -> Value {
    let mut definition = role_workflow(key);
    definition["transitions"][0]["allowedBy"] = approve;
    definition["transitions"][1]["allowedBy"] = reject;
    definition
}

/// A task's status and holders, from the row.
async fn task_row(app: &TestApp, task: Uuid) -> (String, Option<Uuid>, Option<Uuid>) {
    sqlx::query_as(
        "SELECT status, assignee_user_id, candidate_role_id FROM workflow_tasks WHERE id = $1",
    )
    .bind(task)
    .fetch_one(&app.pool)
    .await
    .expect("read the task")
}

/// Soft-deletes a user by SQL, as a user removed after the publish.
async fn delete_user(app: &TestApp, user: Uuid) {
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(user)
        .execute(&app.pool)
        .await
        .expect("delete the user");
}

/// The details of a raise refused for its decision edges, having asserted
/// their shape: one per `(action, field)` in `edges`, in that order, each
/// `ASSIGNMENT_UNRESOLVED` at `transitions.<from>.<action>.allowedBy.<field>`
/// with [`UNDECIDABLE`] as its last sentence. Returns each detail's message.
fn undecidable_details(
    refused: &common::TestResponse,
    from: &str,
    edges: &[(&str, &str)],
) -> Vec<String> {
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    let details = refused.body["error"]["details"]
        .as_array()
        .unwrap_or_else(|| panic!("details: {}", refused.body));
    assert_eq!(details.len(), edges.len(), "{}", refused.body);

    edges
        .iter()
        .zip(details)
        .map(|((action, field), detail)| {
            assert_eq!(detail["code"], "ASSIGNMENT_UNRESOLVED", "{detail}");
            assert_eq!(
                detail["path"],
                format!("transitions.{from}.{action}.allowedBy.{field}"),
                "{detail}"
            );
            let message = detail["message"].as_str().expect("a message").to_owned();
            assert!(message.ends_with(UNDECIDABLE), "{message}");
            message
        })
        .collect()
}

/// Submits a draft the raise refuses for its decision edges
/// ([`undecidable_details`]), and asserts that nothing was written: the
/// document is a `DRAFT` with no number, and there is no instance, task,
/// history row or outbox event. Returns each detail's message.
async fn refused_raise(
    app: &TestApp,
    token: &str,
    id: Uuid,
    from: &str,
    edges: &[(&str, &str)],
) -> Vec<String> {
    let outbox_before = outbox_events(app).await;

    let refused = submit(app, token, id).await;
    let messages = undecidable_details(&refused, from, edges);

    assert_eq!(stored_status(app, id).await, "DRAFT");
    assert_eq!(stored_number(app, id).await, None, "a number was kept");
    assert!(instance_of(app, id).await.is_none());
    for table in ["workflow_tasks", "workflow_history"] {
        assert_eq!(
            count_rows(
                app,
                &format!("SELECT count(*) FROM {table} WHERE document_id = $1"),
                id
            )
            .await,
            0,
            "a refused submit wrote to {table}"
        );
    }
    assert_eq!(
        outbox_events(app).await,
        outbox_before,
        "a refused submit wrote an outbox event"
    );

    messages
}

/// **A submit none of whose decision edges resolves is refused, for every edge
/// kind, and writes nothing** ([#765] criteria 1, 2 and 5).
///
/// One row per way an edge fails to resolve, with both edges failing. Each
/// detail names its edge in its path and says why in its message. `ROLE` is
/// the row where the dead-role rule ([#509]) refuses first, with its own
/// sentence, at the first edge naming the deleted role: one detail. The last
/// row mixes two kinds.
///
/// **Seen red, 2026-11-07**, against `e5859a3`: its first row's submit
/// answered 200, where the test stopped. The `ROLE` row is refused there too,
/// by the dead-role rule.
///
/// [#509]: https://github.com/sujanto-gaws/kelir/issues/509
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn a_submit_none_of_whose_decision_edges_resolves_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let nobody = Uuid::now_v7().to_string();
    let (removed_user, _) = owner(&app, "wf.765.removed", None).await;
    let (removed_owner, removed_owner_token) = owner(&app, "wf.765.gone.owner", None).await;
    let (_, unplaced_token) = owner(&app, "wf.765.unplaced", None).await;
    let doomed = department(&app, "WF-765-DOOMED", "Doomed").await;

    let not_live_user = |id: &str| format!("user {id} is not a live user in this tenant");
    let removed_user_message = not_live_user(&removed_user.to_string());
    let removed_owner_message = not_live_user(&removed_owner.to_string());
    let no_requested = "this document names no requested department";
    let no_owner_department = "the document's creator belongs to no department";
    let doomed_code = "`WF-765-DOOMED` is not a live department in this tenant";

    /// The row, its two rules, whose token drafts, and the expected details,
    /// each an edge's field and the start of its message.
    type Row<'a> = (&'a str, Value, Value, &'a str, [(&'a str, String); 2]);
    let rows: Vec<Row> = vec![
        (
            "USER, a user nobody is, and not a user id",
            user_rule(&nobody),
            user_rule("not-a-user-id"),
            &token,
            [
                ("userId", not_live_user(&nobody)),
                ("userId", "`not-a-user-id` is not a user id".to_owned()),
            ],
        ),
        (
            "USER, a deleted user",
            user_rule(&removed_user.to_string()),
            user_rule(&removed_user.to_string()),
            &token,
            [
                ("userId", removed_user_message.clone()),
                ("userId", removed_user_message.clone()),
            ],
        ),
        (
            "OWNER, a deleted creator",
            json!("OWNER"),
            json!("OWNER"),
            &removed_owner_token,
            [
                ("userId", removed_owner_message.clone()),
                ("userId", removed_owner_message.clone()),
            ],
        ),
        (
            "DEPARTMENT_ROLE, no requested department",
            requested_department_rule(),
            requested_department_rule(),
            &token,
            [
                ("departmentScope", no_requested.to_owned()),
                ("departmentScope", no_requested.to_owned()),
            ],
        ),
        (
            "DEPARTMENT_ROLE, an owner with no department",
            owner_department_rule(),
            owner_department_rule(),
            &unplaced_token,
            [
                ("departmentScope", no_owner_department.to_owned()),
                ("departmentScope", no_owner_department.to_owned()),
            ],
        ),
        (
            "DEPARTMENT_ROLE, a deleted department code",
            department_role_rule(Some("WF-765-DOOMED")),
            department_role_rule(Some("WF-765-DOOMED")),
            &token,
            [
                ("departmentScope", doomed_code.to_owned()),
                ("departmentScope", doomed_code.to_owned()),
            ],
        ),
        (
            "two kinds, a user nobody is and no requested department",
            user_rule(&nobody),
            requested_department_rule(),
            &token,
            [
                ("userId", not_live_user(&nobody)),
                ("departmentScope", no_requested.to_owned()),
            ],
        ),
    ];

    let mut drafts = Vec::new();
    for (index, (_, approve, reject, drafter, _)) in rows.iter().enumerate() {
        let workflow = publish_workflow(
            &app,
            &token,
            decided_by(&format!("wf_765_n{index}"), approve.clone(), reject.clone()),
        )
        .await;
        let type_id =
            document_type(&app, &token, &format!("PR_765_N{index}"), Some(workflow)).await;
        drafts.push(draft(&app, drafter, type_id).await);
    }

    // What was live at the publish and the draft is gone by the submit.
    delete_user(&app, removed_user).await;
    delete_user(&app, removed_owner).await;
    delete_department(&app, doomed).await;

    for ((row, _, _, _, expected), id) in rows.iter().zip(drafts) {
        let edges = [("APPROVE", expected[0].0), ("REJECT", expected[1].0)];
        let messages = refused_raise(&app, &token, id, "MANAGER_APPROVAL", &edges).await;
        for (message, (_, start)) in messages.iter().zip(expected) {
            assert!(message.starts_with(start.as_str()), "{row}: {message}");
        }
    }

    // `ROLE`: the dead-role rule is asked first, and refuses at one edge.
    given_bare_role(&app, "WF-765-EDGE-GONE").await;
    let workflow = publish_workflow(
        &app,
        &token,
        decided_by(
            "wf_765_n_role",
            role_rule("WF-765-EDGE-GONE"),
            role_rule("WF-765-EDGE-GONE"),
        ),
    )
    .await;
    let type_id = document_type(&app, &token, "PR_765_N_ROLE", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    delete_role_behind_the_apis_back(&app, "WF-765-EDGE-GONE").await;
    let refused = submit(&app, &token, id).await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    let detail = &refused.body["error"]["details"][0];
    assert_eq!(detail["code"], "ASSIGNMENT_UNRESOLVED", "{detail}");
    assert_eq!(
        detail["path"], "transitions.MANAGER_APPROVAL.APPROVE.allowedBy.roleCode",
        "{detail}"
    );
    assert_eq!(stored_status(&app, id).await, "DRAFT");
    assert!(instance_of(&app, id).await.is_none());
}

/// **One decision edge that resolves raises the task, for every edge kind**
/// ([#765] criteria 2 and 3).
///
/// Each row's resolving edge is of the kind it names, and its other edge does
/// not resolve. The resolving edge is `APPROVE` in some rows and `REJECT` in
/// others, so neither position decides. Each submit answers 200 and raises
/// the task.
///
/// A regression case, green against `e5859a3`; K2 and K6–K9 redden it.
///
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn one_decision_edge_that_resolves_raises_the_task() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let nobody = Uuid::now_v7().to_string();
    let (someone, _) = owner(&app, "wf.765.someone", None).await;
    let placed_in = department(&app, "WF-765-PLACED", "Placed").await;
    let (_, placed_token) = owner(&app, "wf.765.placed", Some(placed_in)).await;

    /// The row, the two rules, and whose token drafts.
    type Row<'a> = (&'a str, Value, Value, &'a str);
    let rows: Vec<Row> = vec![
        (
            "USER resolves",
            user_rule(&someone.to_string()),
            requested_department_rule(),
            &token,
        ),
        (
            "OWNER resolves",
            requested_department_rule(),
            json!("OWNER"),
            &token,
        ),
        (
            "ROLE resolves",
            role_rule(APPROVER_ROLE),
            user_rule(&nobody),
            &token,
        ),
        (
            "DEPARTMENT_ROLE resolves through the owner's department",
            user_rule(&nobody),
            owner_department_rule(),
            &placed_token,
        ),
        (
            "DEPARTMENT_ROLE resolves with no scope",
            department_role_rule(None),
            user_rule(&nobody),
            &token,
        ),
    ];

    for (index, (row, approve, reject, drafter)) in rows.into_iter().enumerate() {
        let workflow = publish_workflow(
            &app,
            &token,
            decided_by(&format!("wf_765_y{index}"), approve, reject),
        )
        .await;
        let type_id =
            document_type(&app, &token, &format!("PR_765_Y{index}"), Some(workflow)).await;
        let id = draft(&app, drafter, type_id).await;

        let submitted = submit(&app, &token, id).await;
        assert_eq!(
            submitted.status,
            StatusCode::OK,
            "{row}: {}",
            submitted.body
        );
        assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL", "{row}");
        open_task_of(&app, id).await;
    }
}

/// **A state with no decision edge raises its task as before** ([#765]
/// criterion 4).
///
/// The `RETURNED` state carries the owner's correction task, and its only
/// edge is `RESUBMIT`, allowed by a user nobody is. With no `APPROVE`,
/// `REJECT` or `RETURN` to judge, the return raises the correction task,
/// assigned to the creator, and the document is `RETURNED`.
///
/// A regression case, green against `e5859a3`; K3 and K3b redden it.
///
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn a_state_with_no_decision_edge_raises_its_task_as_before() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.765.returner").await;
    let (creator, creator_token) = owner(&app, "wf.765.creator", None).await;

    let mut definition = returnable_workflow("wf_765_corr");
    definition["states"][1]["task"] = json!({
        "taskDefinitionKey": "correction", "taskName": "Correct the request",
        "assignment": { "assigneeType": "OWNER" }
    });
    definition["transitions"][3]["allowedBy"] = user_rule(&Uuid::now_v7().to_string());
    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_765_CORR", Some(workflow)).await;
    let id = draft(&app, &creator_token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;
    let returned = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&approver_token),
            json!({ "action": "RETURN", "comment": "The quote is missing." }),
        )
        .await;
    assert_eq!(returned.status, StatusCode::OK, "{}", returned.body);

    assert_eq!(stored_status(&app, id).await, "RETURNED");
    let correction = open_task_of(&app, id).await;
    assert_ne!(correction, task);
    assert_eq!(task_row(&app, correction).await.1, Some(creator));
}

/// **A resubmit into a state nobody can decide is refused, and the document
/// stays returned** ([#765] criteria 1, 5 and 6).
///
/// The owner is in a department at the submit, so the task is raised, and the
/// approver returns it. The owner then leaves the department, and the
/// resubmit, which would raise the task again, finds none of its three edges
/// resolving. The document stays `RETURNED` with its number, in a `RETURNED`
/// instance, with no open task, and nothing is written.
///
/// **Seen red, 2026-11-07**, against `e5859a3`: the resubmit answered 200.
///
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn a_resubmit_into_a_state_nobody_can_decide_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let placed_in = department(&app, "WF-765-RESUB", "Left").await;
    let (_, approver) = holder_in(&app, "wf.765.resub.holder", None, &[]).await;
    let (owner_id, owner_token) = owner(&app, "wf.765.resub.owner", Some(placed_in)).await;

    let workflow = publish_workflow(&app, &token, owner_return_workflow("wf_765_resub")).await;
    let type_id = document_type(&app, &token, "PR_765_RESUB", Some(workflow)).await;
    let id = draft(&app, &owner_token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);
    let number = stored_number(&app, id).await;

    let task = open_task_of(&app, id).await;
    let returned = decide(&app, &approver, task, "RETURN").await;
    assert_eq!(returned.status, StatusCode::OK, "{}", returned.body);
    assert_eq!(stored_status(&app, id).await, "RETURNED");

    place_in(&app, owner_id, None).await;
    let outbox_before = outbox_events(&app).await;
    let history = "SELECT count(*) FROM workflow_history WHERE document_id = $1";
    let history_before = count_rows(&app, history, id).await;

    let refused = submit(&app, &owner_token, id).await;
    undecidable_details(
        &refused,
        "MANAGER_APPROVAL",
        &[
            ("APPROVE", "departmentScope"),
            ("REJECT", "departmentScope"),
            ("RETURN", "departmentScope"),
        ],
    );

    assert_eq!(stored_status(&app, id).await, "RETURNED");
    assert_eq!(stored_number(&app, id).await, number);
    let (_, state, status) = instance_of(&app, id).await.expect("the instance");
    assert_eq!((state.as_str(), status.as_str()), ("RETURNED", "RUNNING"));
    assert_eq!(
        count_rows(
            &app,
            "SELECT count(*) FROM workflow_tasks WHERE document_id = $1 \
             AND status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')",
            id
        )
        .await,
        0
    );
    assert_eq!(count_rows(&app, history, id).await, history_before);
    assert_eq!(outbox_events(&app).await, outbox_before);
}

/// **A decision that would raise a task nobody can decide is refused, and the
/// task it decides stays open** ([#765] criteria 1 and 6).
///
/// Two approvals. The manager's edges are the approver role's, so the submit
/// raises the manager's task. Finance's `APPROVE` names a user nobody is and
/// its `REJECT` the requested department, which the document does not name.
/// The manager's approval would raise finance's task, and is refused for
/// finance's edges: the manager's task is still the open one, the instance is
/// still in `MANAGER_APPROVAL`, and nothing is written.
///
/// **Seen red, 2026-11-07**, against `e5859a3`: the approval answered 200.
///
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[tokio::test]
async fn a_decision_raising_a_task_nobody_can_decide_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let approver_token = approver(&app, "wf.765.manager").await;

    let mut definition = role_workflow("wf_765_two");
    definition["states"]
        .as_array_mut()
        .expect("states")
        .push(json!({
            "code": "FINANCE_APPROVAL", "name": "Finance approval",
            "mapsToDocumentStatus": "PENDING_APPROVAL",
            "task": { "taskDefinitionKey": "finance_approval", "taskName": "Approve the spend",
                      "assignment": { "assigneeType": "ROLE", "roleCode": APPROVER_ROLE } }
        }));
    definition["transitions"][0]["to"] = json!("FINANCE_APPROVAL");
    let transitions = definition["transitions"]
        .as_array_mut()
        .expect("transitions");
    transitions.push(json!({
        "from": "FINANCE_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
        "allowedBy": user_rule(&Uuid::now_v7().to_string())
    }));
    transitions.push(json!({
        "from": "FINANCE_APPROVAL", "to": "REJECTED", "action": "REJECT",
        "allowedBy": requested_department_rule()
    }));
    let workflow = publish_workflow(&app, &token, definition).await;
    let type_id = document_type(&app, &token, "PR_765_TWO", Some(workflow)).await;
    let id = draft(&app, &token, type_id).await;
    assert_eq!(submit(&app, &token, id).await.status, StatusCode::OK);

    let task = open_task_of(&app, id).await;
    let outbox_before = outbox_events(&app).await;
    let history = "SELECT count(*) FROM workflow_history WHERE document_id = $1";
    let history_before = count_rows(&app, history, id).await;

    let refused = decide(&app, &approver_token, task, "APPROVE").await;
    undecidable_details(
        &refused,
        "FINANCE_APPROVAL",
        &[("APPROVE", "userId"), ("REJECT", "departmentScope")],
    );

    assert_eq!(open_task_of(&app, id).await, task);
    let (_, state, status) = instance_of(&app, id).await.expect("the instance");
    assert_eq!(
        (state.as_str(), status.as_str()),
        ("MANAGER_APPROVAL", "RUNNING")
    );
    assert_eq!(stored_status(&app, id).await, "PENDING_APPROVAL");
    assert_eq!(
        count_rows(
            &app,
            "SELECT count(*) FROM workflow_tasks WHERE document_id = $1",
            id
        )
        .await,
        1,
        "finance's task was raised"
    );
    assert_eq!(count_rows(&app, history, id).await, history_before);
    assert_eq!(outbox_events(&app).await, outbox_before);
}

/// **A task row is written by one statement, reached from one place**
/// (test-engineer, [#765] criterion 6).
///
/// `assignment.rs`'s `the_raise_is_judged_in_one_place` counts the calls
/// spelled `insert_task(`. A raise written another way is not counted there:
/// a second `INSERT INTO workflow_tasks`, or `insert_task` imported under
/// another name, or passed as a value. Either would raise a task the check
/// never judged. So the source is read for the statement and for the name,
/// in any spelling: the statement is in `repository/task.rs` alone, and the
/// name appears nowhere but its definition and `engine.rs`.
///
/// [#765]: https://github.com/sujanto-gaws/kelir/issues/765
#[test]
fn a_task_row_is_written_by_one_statement_reached_from_the_engine_alone() {
    fn visit(directory: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(directory).expect("the directory reads") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                visit(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push((
                    path.to_string_lossy().replace('\\', "/"),
                    std::fs::read_to_string(&path).expect("the source reads"),
                ));
            }
        }
    }
    let mut sources = Vec::new();
    visit(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    assert!(sources.len() > 50, "the scan is not reading the crate");

    let mut statements = Vec::new();
    let mut names = Vec::new();
    for (path, text) in &sources {
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let upper = words.to_uppercase();
        for _ in upper.matches("INSERT INTO WORKFLOW_TASKS") {
            statements.push(path.clone());
        }
        // The definition's file, the engine, and `assignment.rs`, whose own
        // source test names the function in strings, may name it.
        if [
            "workflow/repository/task.rs",
            "workflow/service/engine.rs",
            "workflow/service/assignment.rs",
        ]
        .iter()
        .any(|allowed| path.ends_with(allowed))
        {
            continue;
        }
        let named = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .any(|line| line.contains("insert_task"));
        if named {
            names.push(path.clone());
        }
    }

    assert!(
        statements.len() == 1 && statements[0].ends_with("workflow/repository/task.rs"),
        "a task row is inserted by one statement, in the task repository: {statements:?}"
    );
    assert!(
        names.is_empty(),
        "`insert_task` is reached from somewhere other than the engine: {names:?}"
    );
}
