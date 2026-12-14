//! **A same-length definition edit is audited as a change** ([#1060], S1).
//!
//! `RadForm.Updated` and `Workflow.Updated` record a marker of the stored
//! definition before and after, not the definition: `{bytes, components}` and
//! `{bytes, states, transitions}`. An edit that kept the length and every
//! count, such as a label typo, a threshold moved from `1000` to `5000` or a
//! role code moved from `FIN` to `OPS`, gave equal markers, and `ChangeSet`
//! drops a field whose two sides are equal, so the row said `{}` and `{}`.
//! The marker now carries `digest`, the SHA-256 of the stored text, so the
//! row says the definition changed. It still does not say what changed.
//!
//! Each test sends a resend of the stored definition too, which changes
//! nothing and is audited as nothing.
//!
//! **Seen red on `main`** (6b60454): each edit's row had no `definition` key.
//!
//! [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060

mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::{json, Value};
use uuid::Uuid;

fn id_of(response: &common::TestResponse) -> Uuid {
    response.body["data"]["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("no id in {}", response.body))
}

/// The latest row of `event` on `id`, as `(old_value, new_value)`.
async fn latest(app: &TestApp, event: &str, id: Uuid) -> (Value, Value) {
    let (old, new): (Option<Value>, Option<Value>) = sqlx::query_as(
        "SELECT old_value_json, new_value_json FROM audit_events
         WHERE event_type = $1 AND object_id = $2
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(event)
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .unwrap_or_else(|error| panic!("no {event} row on {id}: {error}"));
    (old.unwrap_or_default(), new.unwrap_or_default())
}

/// PUTs `body` to `uri` and returns the row `event` it wrote on `id`.
async fn edited(
    app: &TestApp,
    token: &str,
    uri: &str,
    body: Value,
    event: &str,
    id: Uuid,
) -> (Value, Value) {
    let response = app.put(uri, Some(token), body).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
    latest(app, event, id).await
}

/// The row changed the definition: a `definition` key in both halves, the
/// same length and counts, and different digests.
fn a_definition_change(old: &Value, new: &Value, what: &str) {
    let (before, after) = (&old["definition"], &new["definition"]);
    assert!(
        before.is_object() && after.is_object(),
        "{what} is audited as no change: {old} {new}"
    );
    let digest = |marker: &Value| marker["digest"].as_str().map(str::to_owned);
    assert!(
        digest(before).is_some_and(|d| d.len() == 64),
        "{what}: {before}"
    );
    assert_ne!(digest(before), digest(after), "{what}: {before} {after}");
    let mut same = before.clone();
    same["digest"] = after["digest"].clone();
    assert_eq!(&same, after, "{what}: only the digest moved");
}

/// The stored definition's digest is what the row carries: SHA-256 of
/// `jsonb`'s text, computed by PostgreSQL, not by the code under test.
async fn stored_digest(app: &TestApp, table: &str, column: &str, id: Uuid) -> String {
    sqlx::query_scalar(&format!(
        "SELECT encode(sha256(convert_to({column}::text, 'UTF8')), 'hex') FROM {table} WHERE id = $1"
    ))
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the stored definition's digest")
}

fn form_definition(label: &str) -> Value {
    json!({
        "formId": "digest_form",
        "version": "2.0.1",
        "title": "Purchase requisition",
        "components": [{
            "id": "quantity", "role": "data", "type": "number",
            "key": "quantity", "label": label,
            "validation": { "type": "number" }
        }]
    })
}

#[tokio::test]
async fn a_same_length_form_label_edit_is_audited_as_a_change() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let created = app
        .post(
            "/api/v1/rad/forms",
            Some(&token),
            json!({ "formKey": "digest_form", "title": "Purchase requisition",
                    "definition": form_definition("Quantity") }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = id_of(&created);
    let uri = format!("/api/v1/rad/forms/{id}");
    let before = stored_digest(&app, "rad_forms", "definition_json", id).await;

    let body = json!({ "definition": form_definition("Quantitz") });
    let (old, new) = edited(&app, &token, &uri, body, "RadForm.Updated", id).await;
    a_definition_change(&old, &new, "a label typo");
    assert_eq!(old["definition"]["digest"], before.as_str());
    let after = stored_digest(&app, "rad_forms", "definition_json", id).await;
    assert_eq!(new["definition"]["digest"], after.as_str());

    // The same document again, its keys in another order: no change.
    let resend: Value = serde_json::from_str(&format!(
        r#"{{ "definition": {{ "components": {}, "title": "Purchase requisition",
              "version": "2.0.1", "formId": "digest_form" }} }}"#,
        form_definition("Quantitz")["components"]
    ))
    .expect("json");
    let (old, new) = edited(&app, &token, &uri, resend, "RadForm.Updated", id).await;
    assert_eq!(
        (old, new),
        (json!({}), json!({})),
        "a resend changed nothing"
    );
}

fn workflow_definition(threshold: i64, role: &str) -> Value {
    json!({
        "workflowKey": "digest_workflow", "version": "1.0.0", "name": "Digested",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review", "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "review", "taskName": "Review",
                        "assignment": { "assigneeType": "ROLE", "roleCode": role } } },
            { "code": "DONE", "name": "Done", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "LARGE", "name": "Large", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "REVIEW", "to": "LARGE", "action": "APPROVE", "allowedBy": "OWNER",
              "condition": { ">": [{ "var": "variables.amount" }, threshold] } },
            { "from": "REVIEW", "to": "DONE", "action": "APPROVE", "allowedBy": "OWNER" }
        ],
        "variables": [
            { "key": "amount", "dataType": "NUMBER", "source": { "var": "formData.amount" } }
        ]
    })
}

#[tokio::test]
async fn a_same_length_workflow_edit_is_audited_as_a_change() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let created = app
        .post(
            "/api/v1/workflow/definitions",
            Some(&token),
            json!({ "workflowKey": "digest_workflow", "name": "Digested",
                    "definition": workflow_definition(1000, "FIN") }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = id_of(&created);
    let uri = format!("/api/v1/workflow/definitions/{id}");
    let digest = || stored_digest(&app, "workflow_definitions", "definition_json", id);

    for (definition, what) in [
        (workflow_definition(5000, "FIN"), "a threshold 1000 to 5000"),
        (workflow_definition(5000, "OPS"), "a role code FIN to OPS"),
    ] {
        let before = digest().await;
        let body = json!({ "definition": definition });
        let (old, new) = edited(&app, &token, &uri, body, "Workflow.Updated", id).await;
        a_definition_change(&old, &new, what);
        assert_eq!(old["definition"]["digest"], before.as_str(), "{what}");
        assert_eq!(
            new["definition"]["digest"],
            digest().await.as_str(),
            "{what}"
        );
    }

    let body = json!({ "definition": workflow_definition(5000, "OPS") });
    let (old, new) = edited(&app, &token, &uri, body, "Workflow.Updated", id).await;
    assert_eq!(
        (old, new),
        (json!({}), json!({})),
        "a resend changed nothing"
    );
}
