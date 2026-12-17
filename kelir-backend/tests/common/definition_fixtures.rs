//! Definitions the save path refuses, shared by the suites that assert each
//! refusal and by the dry-run parity tests that replay them all ([#1140]).
//!
//! Each refusal is built here once, so a suite that sharpens a fixture changes
//! what `rad_form_dry_run.rs` and `workflow_definition_dry_run.rs` replay too.
//! The tests that assert the refusal itself stay where they were, and name the
//! builder they take.
//!
//! [#1140]: https://github.com/sujanto-gaws/kelir/issues/1140

use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// Forms: `rad_jfss_fixtures.rs`
// ---------------------------------------------------------------------------

/// A JFSS definition the save refuses: `pow` is an operator the engine
/// supports and the Calculation Rule Registry does not approve, which is the
/// distinction §2.1 draws.
pub fn unapproved_form() -> Value {
    json!({
        "formId": "not-storable",
        "version": "2.0.1",
        "components": [{
            "id": "t",
            "role": "data",
            "type": "number",
            "key": "t",
            "label": "T",
            "calculate": {"pow": [{"var": "a"}, 2]},
            "validation": {"type": "number"}
        }]
    })
}

// ---------------------------------------------------------------------------
// Workflows: `workflow_definitions.rs` and `workflow_conditions.rs`
// ---------------------------------------------------------------------------

/// The workflow every test in `workflow_definitions.rs` is a mutation of:
/// submitted, approved or rejected, both ends final.
pub fn approval_workflow(key: &str) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Standard approval",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": "WF-APPROVER" } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
              "allowedBy": "ROLE:WF-APPROVER" },
            { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
              "allowedBy": "ROLE:WF-APPROVER" }
        ]
    })
}

/// The role `workflow_conditions.rs`'s [`branching_workflow`] assigns.
pub const COND_APPROVER_ROLE: &str = "COND-APPROVER";

/// A workflow that branches on the amount: over the threshold goes to the
/// director, under it completes. The shape FR-WF-015 exists for, and JWSS
/// §10's own worked example.
pub fn branching_workflow(key: &str, threshold: i64, fallback: bool) -> Value {
    let mut transitions = vec![json!({
        "from": "MANAGER_APPROVAL", "to": "DIRECTOR_APPROVAL", "action": "APPROVE",
        "allowedBy": format!("ROLE:{COND_APPROVER_ROLE}"),
        "condition": { ">": [{ "var": "variables.amount" }, threshold] }
    })];

    if fallback {
        // The unconditioned edge. S7 evaluates it last whatever its document
        // position, which is why it is written first here.
        transitions.push(json!({
            "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
            "allowedBy": format!("ROLE:{COND_APPROVER_ROLE}")
        }));
    }

    transitions.push(json!({
        "from": "DIRECTOR_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
        "allowedBy": format!("ROLE:{COND_APPROVER_ROLE}")
    }));

    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Threshold approval",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": COND_APPROVER_ROLE } } },
            { "code": "DIRECTOR_APPROVAL", "name": "Director approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "director_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": COND_APPROVER_ROLE } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true }
        ],
        "transitions": transitions,
        "variables": [
            { "key": "amount", "dataType": "NUMBER", "source": { "var": "formData.amount" } }
        ]
    })
}

/// Not JWSS at all.
pub fn not_jwss() -> Value {
    json!({ "states": "several" })
}

/// `cat` on the first edge: real in `datalogic-rs`, absent from the registry,
/// which is the gap JWSS §6.2's bound closes (`OPERATOR_NOT_REGISTERED`).
pub fn with_unregistered_operator(mut definition: Value) -> Value {
    definition["transitions"][0]["condition"] = json!({ "cat": ["a", "b"] });
    definition
}

/// S6's second half: `STUCK` is reachable, has no way out and is not final
/// (`DEAD_END_STATE`).
pub fn with_dead_end(mut definition: Value) -> Value {
    push(
        &mut definition,
        "states",
        json!({
            "code": "STUCK", "name": "Stuck", "mapsToDocumentStatus": "IN_REVIEW"
        }),
    );
    push(
        &mut definition,
        "transitions",
        json!({
            "from": "MANAGER_APPROVAL", "to": "STUCK", "action": "RETURN",
            "allowedBy": "ROLE:WF-APPROVER"
        }),
    );
    definition
}

/// S6's first half: a final state nothing routes to (`UNREACHABLE_STATE`).
pub fn with_unreachable_state(mut definition: Value) -> Value {
    push(
        &mut definition,
        "states",
        json!({
            "code": "ARCHIVED", "name": "Archived", "mapsToDocumentStatus": "ARCHIVED",
            "isFinal": true
        }),
    );
    definition
}

/// S4: an edge out of a final state (`TRANSITION_FROM_FINAL`).
pub fn with_transition_from_final(mut definition: Value) -> Value {
    push(
        &mut definition,
        "transitions",
        json!({
            "from": "COMPLETED", "to": "MANAGER_APPROVAL", "action": "RESUBMIT",
            "allowedBy": "OWNER"
        }),
    );
    definition
}

/// S7: two unconditioned edges on one action (`AMBIGUOUS_FALLBACK`).
pub fn with_ambiguous_fallback(mut definition: Value) -> Value {
    push(
        &mut definition,
        "transitions",
        json!({
            "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "APPROVE",
            "allowedBy": "ROLE:WF-APPROVER"
        }),
    );
    definition
}

/// S9's second half: no state maps to COMPLETED or CANCELLED
/// (`NO_TERMINAL_STATUS`).
pub fn endless_workflow() -> Value {
    json!({
        "workflowKey": "wf_endless",
        "version": "1.0.0",
        "name": "Endless",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review", "mapsToDocumentStatus": "IN_REVIEW" },
            { "code": "APPROVED", "name": "Approved", "mapsToDocumentStatus": "APPROVED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "REVIEW", "to": "APPROVED", "action": "APPROVE", "allowedBy": "OWNER" }
        ]
    })
}

/// JWSS §5.3: an assignee type this engine cannot resolve
/// (`ASSIGNEE_TYPE_NOT_RESOLVABLE`).
pub fn with_unresolvable_assignee(mut definition: Value) -> Value {
    definition["states"][0]["task"]["assignment"] = json!({ "assigneeType": "MANAGER_OF_OWNER" });
    definition
}

/// Every workflow definition a save refuses, named for the test that asserts
/// the refusal. The dry-run parity test sends each to all three writes.
pub fn workflow_save_refusals() -> Vec<(&'static str, Value)> {
    let approval = || approval_workflow("wf_refused");

    vec![
        ("a_document_that_is_not_jwss_is_refused_at_save", not_jwss()),
        (
            "an_operator_no_registry_approves_is_refused_in_a_condition",
            with_unregistered_operator(approval()),
        ),
        (
            "an_operator_outside_the_registry_is_refused_before_it_is_stored",
            with_unregistered_operator(branching_workflow("wf_refused", 10, true)),
        ),
        (
            "a_workflow_that_can_deadlock_is_refused_at_save",
            with_dead_end(approval()),
        ),
        (
            "a_state_nothing_routes_to_is_refused_at_save",
            with_unreachable_state(approval()),
        ),
        (
            "a_transition_out_of_a_final_state_is_refused",
            with_transition_from_final(approval()),
        ),
        (
            "two_unconditioned_transitions_on_one_action_are_refused",
            with_ambiguous_fallback(approval()),
        ),
        (
            "a_workflow_nothing_can_finish_is_refused",
            endless_workflow(),
        ),
        (
            "an_assignment_this_engine_cannot_resolve_is_refused_at_save",
            with_unresolvable_assignee(approval()),
        ),
    ]
}

fn push(definition: &mut Value, list: &str, item: Value) {
    definition[list]
        .as_array_mut()
        .unwrap_or_else(|| panic!("`{list}` is a list"))
        .push(item);
}

// ---------------------------------------------------------------------------
// Dry runs (#1140)
// ---------------------------------------------------------------------------

/// Every table a definition write, its audit record or anything after it could
/// touch, and every numbering counter: a dry run leaves each count as it was.
pub const LEDGERS: [&str; 10] = [
    "rad_forms",
    "workflow_definitions",
    "workflow_states",
    "workflow_transitions",
    "audit_events",
    "activity_events",
    "outbox_events",
    "document_ref_sequences",
    "document_type_sequence_buckets",
    "workflow_ref_sequences",
];

/// The row count of every table in [`LEDGERS`].
pub async fn ledger(app: &super::TestApp) -> Vec<(&'static str, i64)> {
    let mut counts = Vec::new();
    for table in LEDGERS {
        let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&app.pool)
            .await
            .unwrap_or_else(|error| panic!("count {table}: {error}"));
        counts.push((table, count));
    }
    counts
}

/// Signs in a new user holding only `permissions`: in the system tenant, or in
/// a new tenant `OTHER` when `elsewhere`.
pub async fn caller_holding(app: &super::TestApp, elsewhere: bool, permissions: &[&str]) -> String {
    use super::fixtures;

    let tenant = if elsewhere {
        fixtures::create_tenant(&app.pool, "OTHER", "Other tenant").await
    } else {
        fixtures::SYSTEM_TENANT_ID
    };
    let role =
        fixtures::create_role_with_permissions(&app.pool, tenant, "DRY-RUN-CALLER", permissions)
            .await;
    let (user, email, password) = (
        "dry.caller",
        "dry.caller@example.test",
        super::ADMIN_PASSWORD,
    );
    fixtures::create_user(&app.pool, tenant, user, email, password, &[role]).await;

    if elsewhere {
        app.sign_in_to("OTHER", user, password).await
    } else {
        app.sign_in(user, password).await
    }
}

/// One write, as `(method, uri, body)`.
pub type Write = (axum::http::Method, String, Value);

pub fn post(uri: impl Into<String>, body: Value) -> Write {
    (axum::http::Method::POST, uri.into(), body)
}

pub fn put(uri: impl Into<String>, body: Value) -> Write {
    (axum::http::Method::PUT, uri.into(), body)
}

/// A kind's three writes as `(method, uri, body)`: a create under `base`
/// sending `create`, then an edit and a new revision of `id` sending `edit`.
pub fn three_writes(base: &str, create: Value, id: uuid::Uuid, edit: Value) -> [Write; 3] {
    [
        post(base, create),
        put(format!("{base}/{id}"), edit.clone()),
        post(format!("{base}/{id}/revisions"), edit),
    ]
}

/// `uri` with `?dryRun=true`.
pub fn dry(uri: &str) -> String {
    format!("{uri}?dryRun=true")
}

/// Sends one write as a dry run and then for real, and requires both to be the
/// same refusal: one status, one `error`, `details` included. The dry run must
/// change no count in [`LEDGERS`]. Returns the real answer.
pub async fn assert_same_refusal(
    app: &super::TestApp,
    token: &str,
    method: axum::http::Method,
    uri: &str,
    body: Value,
    case: &str,
) -> super::TestResponse {
    let before = ledger(app).await;
    let checked = app
        .send(method.clone(), &dry(uri), Some(token), Some(body.clone()))
        .await;
    assert_eq!(ledger(app).await, before, "{case}: the dry run wrote");

    let written = app.send(method, uri, Some(token), Some(body)).await;

    assert!(
        written.status.is_client_error(),
        "{case}: the fixture is not refused: {} {}",
        written.status,
        written.body
    );
    assert_eq!(checked.status, written.status, "{case}: {}", checked.body);
    assert_eq!(checked.body, written.body, "{case}: the refusals differ");
    written
}

/// The 200 a dry run answers when the save would succeed: `valid`, and the
/// publish details it reports. Fails on anything else.
pub fn reported(response: &super::TestResponse, case: &str) -> Vec<Value> {
    assert_eq!(
        response.status,
        axum::http::StatusCode::OK,
        "{case}: {}",
        response.body
    );
    let data = &response.body["data"];
    assert_eq!(data["valid"], true, "{case}: {data}");
    let details = data["publishDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("{case}: publishDetails is a list: {data}"))
        .clone();
    assert_eq!(data["publishable"], details.is_empty(), "{case}: {data}");
    assert_eq!(
        data.as_object().map(|members| members.len()),
        Some(3),
        "{case}: the report holds no resource: {data}"
    );
    details
}

/// A row as PostgreSQL holds it, every column, for a byte-for-byte comparison.
pub async fn row_text(app: &super::TestApp, table: &str, id: uuid::Uuid) -> String {
    sqlx::query_scalar(&format!(
        "SELECT row_to_json(t)::text FROM {table} t WHERE id = $1"
    ))
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .unwrap_or_else(|error| panic!("read {table} {id}: {error}"))
}

/// The six writes' documentation (FR-API-004): a `dryRun` boolean in the
/// query, and a 200 whose body is, or may be, a `DryRunReport`.
pub fn assert_documented(operations: &[(&str, &str)]) {
    use utoipa::OpenApi;

    let document = serde_json::to_value(kelir_backend::router::ApiDoc::openapi())
        .expect("the document serialises");
    for (method, path) in operations {
        let operation = &document["paths"][path][method];
        let flag = operation["parameters"]
            .as_array()
            .and_then(|parameters| parameters.iter().find(|p| p["name"] == "dryRun"))
            .unwrap_or_else(|| panic!("{method} {path} documents no dryRun: {operation}"));
        assert_eq!(flag["in"], "query", "{method} {path}");
        assert_ne!(flag["required"], true, "{method} {path}");
        assert!(
            flag["schema"].to_string().contains("boolean"),
            "{method} {path}: {flag}"
        );

        let mut ok = operation["responses"]["200"].to_string();
        // An update's 200 is either the revision or the report: `Written<T>`,
        // a component of its own, whose members are read here.
        if let Some(name) = operation["responses"]["200"]["content"]["application/json"]["schema"]
            ["$ref"]
            .as_str()
            .and_then(|reference| reference.strip_prefix("#/components/schemas/Written"))
        {
            ok = document["components"]["schemas"][format!("Written{name}")].to_string();
            assert!(ok.contains("oneOf"), "{method} {path}: {ok}");
        }
        assert!(
            ok.contains("#/components/schemas/DryRunReport"),
            "{method} {path}: the 200 is not a DryRunReport: {ok}"
        );
    }

    let report = &document["components"]["schemas"]["DryRunReport"];
    assert_eq!(
        report["required"],
        serde_json::json!(["valid", "publishable", "publishDetails"]),
        "{report}"
    );
}
