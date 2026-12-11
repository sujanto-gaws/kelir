//! A definition is executed only for the tenant that pointed at it ([#260]).
//!
//! Finding 2 of the [Sprint 11 independent pass][pass].
//! `repository::definition::definition_of_instance` is the one read in the
//! module without a tenant predicate, deliberately — and its doc comment
//! defended that by naming **one** caller where there were five.
//!
//! **The pass found no leak, and there was none**: every caller passes an id it
//! read from a row already scoped to its tenant. What had failed was the guard.
//! A call-site count goes stale the first time somebody adds a caller, and it
//! had, four times in one sprint.
//!
//! So the property is checked rather than promised, and this is the test that
//! the check is load-bearing. It builds the state the comment reasons about and
//! cannot otherwise occur — an instance in one tenant pointing at a definition
//! in another — and asserts the definition is **not** executed.
//!
//! **The planted definition is deliberately one that would work.** Same graph,
//! same state codes, same role. Without the check the decision succeeds, on
//! another tenant's rules; with it, the caller reports a definition it cannot
//! find. The test would prove nothing against a definition that could not have
//! run anyway.
//!
//! [#260]: https://github.com/sujanto-gaws/kelir/issues/260
//! [pass]: ../../projects/verifications/09.%20Sprint%2011%20Independent%20Pass.md

mod common;

use axum::http::{Method, StatusCode};
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

const REVIEWER_ROLE: &str = "SCOPE-REVIEWER";

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

fn workflow(key: &str) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Review",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review", "mapsToDocumentStatus": "IN_REVIEW",
              "task": { "taskDefinitionKey": "review", "taskName": "Review the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": REVIEWER_ROLE } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "REVIEW", "to": "COMPLETED", "action": "APPROVE",
              "allowedBy": format!("ROLE:{REVIEWER_ROLE}") }
        ]
    })
}

async fn published_workflow(app: &TestApp, token: &str, key: &str) -> Uuid {
    let created = app
        .post(
            "/api/v1/workflow/definitions",
            Some(token),
            json!({ "workflowKey": key, "name": "Review", "definition": workflow(key) }),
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

async fn document_type(app: &TestApp, token: &str, code: &str, workflow: Uuid) -> Uuid {
    let form = published_form(app, token, &code.to_lowercase().replace('_', "-")).await;

    let created = app
        .post(
            "/api/v1/document-types",
            Some(token),
            json!({
                "typeCode": code,
                "name": code,
                "formId": form,
                "workflows": [{ "workflowDefinitionId": workflow }],
            }),
        )
        .await;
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

async fn reviewer(app: &TestApp, username: &str) -> String {
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        REVIEWER_ROLE,
        &[
            "workflow:task:read",
            "workflow:task:execute",
            "workflow:instance:read",
            "document:read",
            "reporting:dashboard:read",
        ],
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

/// Copies a published definition into another tenant, with its projection, and
/// returns its id.
///
/// **Direct SQL, because the API cannot produce this and should not.** The rows
/// are faithful copies but for `id` and `tenant_id`, so the planted definition
/// is executable in every respect except whose it is.
///
/// **The projection has to come too, and the database is what says so.** `0025`
/// carries `fk_workflow_instances_current_state`, a composite foreign key from
/// `(workflow_definition_id, current_state)` into `workflow_states` — #175 AC4,
/// enforced rather than assumed. Pointing an instance at a bare definition row
/// is refused by it, which is worth knowing: **the database already stops the
/// crudest version of this**, and stops it for reasons that have nothing to do
/// with tenancy. What it does not stop is a definition in another tenant whose
/// states happen to line up, which is what is planted here.
async fn planted_in_another_tenant(app: &TestApp, source: Uuid, tenant: Uuid) -> Uuid {
    let id = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO workflow_definitions
             (id, tenant_id, workflow_key, name, description, version, jwss_version,
              definition_json, initial_state, status, published_at)
         SELECT $1, $2, workflow_key, name, description, version, jwss_version,
                definition_json, initial_state, status, published_at
         FROM workflow_definitions WHERE id = $3",
    )
    .bind(id)
    .bind(tenant)
    .bind(source)
    .execute(&app.pool)
    .await
    .expect("plant the other tenant's definition");

    sqlx::query(
        "INSERT INTO workflow_states
             (id, tenant_id, workflow_definition_id, state_code, name,
              maps_to_document_status, is_initial, is_final, sort_order)
         SELECT gen_random_uuid(), $1, $2, state_code, name,
                maps_to_document_status, is_initial, is_final, sort_order
         FROM workflow_states WHERE workflow_definition_id = $3",
    )
    .bind(tenant)
    .bind(id)
    .bind(source)
    .execute(&app.pool)
    .await
    .expect("plant the other tenant's states");

    sqlx::query(
        "INSERT INTO workflow_transitions
             (id, tenant_id, workflow_definition_id, from_state, to_state, action,
              allowed_by_json, condition_json, sort_order)
         SELECT gen_random_uuid(), $1, $2, from_state, to_state, action,
                allowed_by_json, condition_json, sort_order
         FROM workflow_transitions WHERE workflow_definition_id = $3",
    )
    .bind(tenant)
    .bind(id)
    .bind(source)
    .execute(&app.pool)
    .await
    .expect("plant the other tenant's transitions");

    id
}

/// A decision does not execute a definition belonging to another tenant.
///
/// **Seen red** against the `in_tenant` comparison removed: the decision returns
/// 200 and the document completes, moved by rules that belong to somebody else.
#[tokio::test]
async fn a_definition_in_another_tenant_is_not_executed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let holder = reviewer(&app, "scope-holder").await;

    let workflow_id = published_workflow(&app, &token, "wf_scope").await;
    let type_id = document_type(&app, &token, "PR_SCOPE", workflow_id).await;

    let created = app
        .post(
            "/api/v1/documents",
            Some(&token),
            json!({
                "documentTypeId": type_id,
                "title": "Two standing desks",
                "formData": { "amount": 250 },
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let document = id_of(&created.body["data"]);

    let submitted = app
        .send(
            Method::POST,
            &format!("/api/v1/documents/{document}/submission"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    // The state the comment reasons about, which nothing in the API can reach:
    // the instance now names a definition belonging to somebody else.
    let other = fixtures::create_tenant(&app.pool, "SCOPE-OTHER", "Another tenant").await;
    let planted = planted_in_another_tenant(&app, workflow_id, other).await;

    sqlx::query("UPDATE workflow_instances SET workflow_definition_id = $1 WHERE document_id = $2")
        .bind(planted)
        .bind(document)
        .execute(&app.pool)
        .await
        .expect("point the instance at the other tenant's definition");

    let task: Uuid = sqlx::query_scalar(
        "SELECT id FROM workflow_tasks \
         WHERE document_id = $1 AND status IN ('CREATED','ASSIGNED','IN_PROGRESS')",
    )
    .bind(document)
    .fetch_one(&app.pool)
    .await
    .expect("read the open task");

    let decided = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/decision"),
            Some(&holder),
            json!({ "action": "APPROVE" }),
        )
        .await;

    assert_ne!(
        decided.status,
        StatusCode::OK,
        "a decision executed another tenant's definition: {}",
        decided.body
    );

    // And the process did not move, which is the half that matters more than
    // the status code: the planted definition would have completed it.
    let state: String =
        sqlx::query_scalar("SELECT current_state FROM workflow_instances WHERE document_id = $1")
            .bind(document)
            .fetch_one(&app.pool)
            .await
            .expect("read the instance state");

    assert_eq!(
        state, "REVIEW",
        "the instance moved on rules belonging to another tenant"
    );
}

// ---------------------------------------------------------------------------
// #918: a read joining another tenant's row withholds the row
// ---------------------------------------------------------------------------

/// What the foreign definition is renamed to, so a body carrying it is seen.
const FOREIGN_NAME: &str = "Foreign tenant review";
const FOREIGN_KEY: &str = "wf_foreign_tenant";

/// A submitted document, its open task held by `scope-holder`, and its
/// instance, on a definition of the caller's own tenant.
struct Submitted {
    app: TestApp,
    token: String,
    holder: String,
    holder_id: Uuid,
    workflow: Uuid,
    document: Uuid,
    instance: Uuid,
    task: Uuid,
}

async fn submitted(key: &str, code: &str) -> Submitted {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let holder = reviewer(&app, "scope-holder").await;
    let holder_id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE username = 'scope-holder'")
            .fetch_one(&app.pool)
            .await
            .expect("read the holder");

    let workflow = published_workflow(&app, &token, key).await;
    let type_id = document_type(&app, &token, code, workflow).await;
    let created = app
        .post(
            "/api/v1/documents",
            Some(&token),
            json!({ "documentTypeId": type_id, "title": "Two standing desks",
                    "formData": { "amount": 250 } }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let document = id_of(&created.body["data"]);

    let submission = format!("/api/v1/documents/{document}/submission");
    let sent = app
        .send(Method::POST, &submission, Some(&token), None)
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{}", sent.body);

    let (instance, task): (Uuid, Uuid) = sqlx::query_as(
        "SELECT workflow_instance_id, id FROM workflow_tasks WHERE document_id = $1",
    )
    .bind(document)
    .fetch_one(&app.pool)
    .await
    .expect("read the open task");

    Submitted {
        app,
        token,
        holder,
        holder_id,
        workflow,
        document,
        instance,
        task,
    }
}

impl Submitted {
    /// Points the instance at a copy of its definition in another tenant,
    /// with a name, key and version of its own (`key` may be the caller's).
    async fn pin_to_another_tenant(&self, key: &str) {
        let other = fixtures::create_tenant(&self.app.pool, "SCOPE-OTHER", "Another").await;
        let planted = planted_in_another_tenant(&self.app, self.workflow, other).await;

        sqlx::query(
            "UPDATE workflow_definitions SET name = $2, workflow_key = $3, version = 7 \
             WHERE id = $1",
        )
        .bind(planted)
        .bind(FOREIGN_NAME)
        .bind(key)
        .execute(&self.app.pool)
        .await
        .expect("rename the foreign definition");

        sqlx::query("UPDATE workflow_instances SET workflow_definition_id = $1 WHERE id = $2")
            .bind(planted)
            .bind(self.instance)
            .execute(&self.app.pool)
            .await
            .expect("pin the instance to the foreign definition");
    }

    /// The task ids of the holder's inbox under `scope`, and the dashboard's
    /// `tasksWaiting`, each body having been checked for the foreign names.
    async fn inbox(&self, scope: &str) -> (Vec<String>, Value) {
        let listed = self.get(&format!("/api/v1/tasks?scope={scope}")).await;
        let summary = self.get("/api/v1/dashboard/summary").await;
        let ids = listed["data"].as_array().expect("a list").iter();

        (
            ids.map(|task| task["id"].as_str().unwrap_or_default().to_owned())
                .collect(),
            summary["data"]["tasksWaiting"].clone(),
        )
    }

    /// The length of the holder's inbox page under `scope`, and its
    /// `meta.total`.
    async fn total(&self, scope: &str) -> (usize, Value) {
        let listed = self.get(&format!("/api/v1/tasks?scope={scope}")).await;

        (
            listed["data"].as_array().expect("a list").len(),
            listed["meta"]["total"].clone(),
        )
    }

    async fn get(&self, uri: &str) -> Value {
        let response = self.app.get(uri, Some(&self.holder)).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}: {}", response.body);
        assert_names_nothing_foreign(&response.body);
        response.body
    }
}

fn assert_names_nothing_foreign(body: &Value) {
    let raw = body.to_string();
    assert!(
        !raw.contains(FOREIGN_NAME),
        "the foreign name was served: {raw}"
    );
    assert!(
        !raw.contains(FOREIGN_KEY),
        "the foreign key was served: {raw}"
    );
}

fn assert_not_found(response: &common::TestResponse, resource: &str) {
    assert_eq!(response.status, StatusCode::NOT_FOUND, "{}", response.body);
    assert_eq!(response.body["error"]["code"], "NOT_FOUND");
    assert_eq!(
        response.body["error"]["message"],
        format!("{resource} not found")
    );
    assert_names_nothing_foreign(&response.body);
}

/// **#918 AC1, AC2: the inbox withholds a task whose instance runs another
/// tenant's definition**, under every scope, from the list, its `matching`
/// count (the dashboard's `tasksWaiting`) and the detail, which answers 404
/// `Task`. The task is first shown, so the absence is the predicate's.
///
/// **Seen red** on main: the list served the task under the foreign name,
/// `tasksWaiting` was 1, and the detail answered 200.
#[tokio::test]
async fn a_task_on_another_tenants_definition_is_withheld_from_the_inbox() {
    let s = submitted("wf_scope_inbox", "PR_SCOPE_INBOX").await;
    let task = s.task.to_string();

    assert_eq!(s.inbox("open").await, (vec![task.clone()], json!(1)));

    s.pin_to_another_tenant(FOREIGN_KEY).await;

    for scope in ["open", "all", "overdue"] {
        assert_eq!(s.inbox(scope).await, (vec![], json!(0)), "{scope}");
    }
    let detail = s
        .app
        .get(&format!("/api/v1/tasks/{task}"), Some(&s.holder))
        .await;
    assert_not_found(&detail, "Task");

    // Finished, the task is still withheld.
    sqlx::query(
        "UPDATE workflow_tasks SET status = 'COMPLETED', completed_at = now() WHERE id = $1",
    )
    .bind(s.task)
    .execute(&s.app.pool)
    .await
    .expect("complete the task");
    for scope in ["completed", "all"] {
        assert_eq!(s.inbox(scope).await, (vec![], json!(0)), "{scope}");
    }
}

/// **#918 AC3, AC4: an instance on another tenant's definition is not read**:
/// `GET /workflow/instances/{id}` and `GET /documents/{id}/workflow` answer
/// 404 `Workflow instance` and name nothing of it, here with the foreign
/// definition sharing the caller's `workflowKey`. On the caller's own
/// definition both serve its name, key and version.
///
/// **Seen red** on main: both answered 200 with the foreign name and 7.
#[tokio::test]
async fn an_instance_on_another_tenants_definition_is_not_read() {
    let s = submitted("wf_scope_read", "PR_SCOPE_READ").await;
    let reads = [
        format!("/api/v1/workflow/instances/{}", s.instance),
        format!("/api/v1/documents/{}/workflow", s.document),
    ];

    for uri in &reads {
        let read = s.app.get(uri, Some(&s.token)).await;
        assert_eq!(read.status, StatusCode::OK, "{uri}: {}", read.body);
        let data = &read.body["data"];
        let instance = if data["instance"].is_object() {
            &data["instance"]
        } else {
            data
        };
        assert_eq!(instance["workflowName"], "Review", "{uri}");
        assert_eq!(instance["workflowKey"], "wf_scope_read", "{uri}");
        assert_eq!(instance["definitionVersion"], 1, "{uri}");
    }

    s.pin_to_another_tenant("wf_scope_read").await;

    for uri in &reads {
        let read = s.app.get(uri, Some(&s.token)).await;
        assert_not_found(&read, "Workflow instance");
        let raw = read.body.to_string();
        assert!(
            !raw.contains("wf_scope_read") && !raw.contains("definitionVersion"),
            "{raw}"
        );
    }
}

/// **#918 AC5: a reassign under another tenant's definition answers 404
/// `Workflow instance`**, where it answered 500 from the definition read.
///
/// **Seen red** on main: 500 `INTERNAL_ERROR`.
#[tokio::test]
async fn a_reassign_on_another_tenants_definition_answers_404() {
    let s = submitted("wf_scope_reassign", "PR_SCOPE_REASSIGN").await;
    s.pin_to_another_tenant(FOREIGN_KEY).await;

    let reassigned = s
        .app
        .post(
            &format!("/api/v1/workflow/tasks/{}/reassign", s.task),
            Some(&s.token),
            json!({ "userId": s.holder_id }),
        )
        .await;

    assert_not_found(&reassigned, "Workflow instance");
}

/// **#918 AC7: the inbox's instance and document joins carry the tenant
/// predicate.** A task of the caller's tenant whose document, and then whose
/// instance, is another tenant's is withheld from the list and from
/// `tasksWaiting`, and shown again once the row is back.
///
/// **Seen red** on main: the task was listed with either row moved away.
#[tokio::test]
async fn a_task_whose_document_or_instance_is_another_tenants_is_withheld() {
    let s = submitted("wf_scope_rows", "PR_SCOPE_ROWS").await;
    let other = fixtures::create_tenant(&s.app.pool, "SCOPE-ROWS", "Another").await;
    let shown = (vec![s.task.to_string()], json!(1));

    for (table, id) in [
        ("documents", s.document),
        ("workflow_instances", s.instance),
    ] {
        let moved = format!("UPDATE {table} SET tenant_id = $1 WHERE id = $2");
        for (tenant, expected) in [
            (other, (vec![], json!(0))),
            (fixtures::SYSTEM_TENANT_ID, shown.clone()),
        ] {
            sqlx::query(&moved)
                .bind(tenant)
                .bind(id)
                .execute(&s.app.pool)
                .await
                .expect("move the row");
            assert_eq!(s.inbox("open").await, expected, "{table}");
        }
    }
}

/// **#918 AC7: the inbox's instance join compares the task's tenant itself.**
/// The instance is moved to another tenant **with** its definition, pinned to
/// that tenant's copy, so the definition join's `w.tenant_id = i.tenant_id`
/// holds and only `i.tenant_id = t.tenant_id` can withhold the task.
///
/// Found by the `test-engineer` campaign on #918: with that predicate dropped
/// every test stayed green, since moving the instance alone left its
/// definition in the caller's tenant and the definition join withheld it.
#[tokio::test]
async fn a_task_whose_instance_and_definition_are_another_tenants_is_withheld() {
    let s = submitted("wf_scope_pair", "PR_SCOPE_PAIR").await;
    assert_eq!(s.inbox("open").await, (vec![s.task.to_string()], json!(1)));

    let other = fixtures::create_tenant(&s.app.pool, "SCOPE-PAIR", "Another").await;
    let planted = planted_in_another_tenant(&s.app, s.workflow, other).await;
    sqlx::query(
        "UPDATE workflow_instances SET tenant_id = $1, workflow_definition_id = $2 WHERE id = $3",
    )
    .bind(other)
    .bind(planted)
    .bind(s.instance)
    .execute(&s.app.pool)
    .await
    .expect("move the instance and pin it to its tenant's copy");

    for scope in ["open", "all"] {
        assert_eq!(s.inbox(scope).await, (vec![], json!(0)), "{scope}");
    }
}

/// **#918 AC5: a `Workflow.Transitioned` event whose instance now runs another
/// tenant's definition is settled `Delivered` with nothing run.** The task is
/// decided on the caller's own definition, so the event is written; the
/// instance is then pinned away before the worker delivers it. A tenant-wide
/// after-hook naming a plugin this build does not run is registered, so a
/// chain that was resolved and run would fail and hold the event for a retry
/// (`outbox.rs` pins that), and a hook execution would be logged.
///
/// Found by the `test-engineer` campaign on #918: no test reached
/// `after_hooks::deliver` with a foreign pin, and its "no instance" and "no
/// definition" settlements could answer a retry with every test green.
#[tokio::test]
async fn an_event_on_another_tenants_definition_is_settled_with_nothing_run() {
    let s = submitted("wf_scope_after", "PR_SCOPE_AFTER").await;

    sqlx::query(
        "INSERT INTO document_lifecycle_hooks
             (id, tenant_id, document_type_id, hook_name, handler_reference,
              priority, config_json, is_enabled)
         VALUES ($1, $2, NULL, 'after_workflow_transition',
                 'plugin:absent-plugin:deliver', 150, '{}', true)",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&s.app.pool)
    .await
    .expect("register an after-hook that would fail");

    let decided = s
        .app
        .post(
            &format!("/api/v1/workflow/tasks/{}/decision", s.task),
            Some(&s.holder),
            json!({ "action": "APPROVE" }),
        )
        .await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    s.pin_to_another_tenant(FOREIGN_KEY).await;
    s.app.deliver_outbox().await;

    let settled: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT status, last_error FROM outbox_events
         WHERE event_type = 'Workflow.Transitioned'
           AND payload_json->'payload'->>'instanceId' = $1::text",
    )
    .bind(s.instance)
    .fetch_all(&s.app.pool)
    .await
    .expect("read the instance's events");
    assert_eq!(settled, [("PROCESSED".to_owned(), None)]);

    let runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM document_hook_executions
         WHERE document_id = $1 AND hook_name = 'after_workflow_transition'",
    )
    .bind(s.document)
    .fetch_one(&s.app.pool)
    .await
    .expect("read the hook log");
    assert_eq!(runs, 0, "an after-hook ran on another tenant's definition");
}

/// **#918 AC1: the inbox's `meta.total` agrees with its page** for a task on
/// another tenant's definition, and for a task whose document or instance is
/// another tenant's. `count_for_caller` is the page's predicate written once
/// more (`repository/inbox.rs`), and its documentation forbids a total over a
/// wider rule than the page's.
///
/// Found by the `test-engineer` campaign on #918: every withholding test read
/// the page and the dashboard's `matching`, and none the list's `meta.total`.
///
/// **Seen red** on the branch before the ruling: with the document moved away
/// the page was empty and `meta.total` was 1.
#[tokio::test]
async fn the_inbox_total_withholds_what_the_page_withholds() {
    let s = submitted("wf_scope_total", "PR_SCOPE_TOTAL").await;
    assert_eq!(s.total("open").await, (1, json!(1)));

    let other = fixtures::create_tenant(&s.app.pool, "SCOPE-TOTAL", "Another").await;
    for (table, id) in [
        ("documents", s.document),
        ("workflow_instances", s.instance),
    ] {
        let moved = format!("UPDATE {table} SET tenant_id = $1 WHERE id = $2");
        for (tenant, expected) in [
            (other, (0, json!(0))),
            (fixtures::SYSTEM_TENANT_ID, (1, json!(1))),
        ] {
            sqlx::query(&moved)
                .bind(tenant)
                .bind(id)
                .execute(&s.app.pool)
                .await
                .expect("move the row");
            assert_eq!(s.total("open").await, expected, "{table}");
        }
    }

    s.pin_to_another_tenant(FOREIGN_KEY).await;
    for scope in ["open", "all", "overdue"] {
        assert_eq!(s.total(scope).await, (0, json!(0)), "{scope}");
    }
}

/// **#918 AC1, the product owner's ruling of 2026-12-10: the inbox's gates
/// read the page's tenant predicates.** With the instance pinned to another
/// tenant's definition, `is_visible_to` (the detail's gate) and
/// `can_be_decided` (the claim's) answer `false`, and a claim by a holder of
/// the task's role is refused 422 `ASSIGNMENT_UNRESOLVED`, as a task
/// nobody can decide is, and the task is left unclaimed. The clause they
/// splice reads `workflow_transitions` of the caller's tenant only, so a
/// foreign pin had no decision edge to judge and passed it.
///
/// Both are asked directly as well as through the claim, because the detail
/// read behind `is_visible_to` answers 404 on its own and would hide the gate.
///
/// **Seen red** on the branch before the ruling: both answered `true`, and the
/// claim answered 200 and assigned the task.
#[tokio::test]
async fn the_inbox_gates_refuse_a_task_on_another_tenants_definition() {
    use kelir_backend::modules::workflow::repository::inbox;

    let s = submitted("wf_scope_gates", "PR_SCOPE_GATES").await;
    let tenant = fixtures::SYSTEM_TENANT_ID;
    let pool = &s.app.pool;
    let gates = (
        inbox::is_visible_to(pool, tenant, s.holder_id, s.task).await,
        inbox::can_be_decided(pool, tenant, s.task).await,
    );
    assert_eq!((gates.0.unwrap(), gates.1.unwrap()), (true, true));

    s.pin_to_another_tenant(FOREIGN_KEY).await;
    let gates = (
        inbox::is_visible_to(pool, tenant, s.holder_id, s.task).await,
        inbox::can_be_decided(pool, tenant, s.task).await,
    );
    assert_eq!((gates.0.unwrap(), gates.1.unwrap()), (false, false));

    let claimed = s
        .app
        .post(
            &format!("/api/v1/workflow/tasks/{}/claim", s.task),
            Some(&s.holder),
            json!({}),
        )
        .await;
    assert_eq!(
        claimed.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a task on another tenant's definition was claimed: {}",
        claimed.body
    );
    assert_eq!(claimed.body["error"]["code"], "VALIDATION_ERROR");
    assert_eq!(
        claimed.body["error"]["details"][0]["code"],
        "ASSIGNMENT_UNRESOLVED"
    );
    assert_names_nothing_foreign(&claimed.body);

    let assignee: Option<Uuid> =
        sqlx::query_scalar("SELECT assignee_user_id FROM workflow_tasks WHERE id = $1")
            .bind(s.task)
            .fetch_one(&s.app.pool)
            .await
            .expect("read the task");
    assert_eq!(assignee, None, "the claim assigned the task");
}
