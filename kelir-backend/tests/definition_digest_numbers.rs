//! **A definition's digest is the stored text's, whatever spelling a number
//! came in** ([#1060]).
//!
//! `audit::document_digest` hashes `canonical_json`, and the marker in
//! `RadForm.Updated` and `Workflow.Updated` claims to be the SHA-256 of the
//! stored definition's text. That holds only if the column holds
//! `canonical_json`'s text. `serde_json` renders a float with an integral
//! value, such as `1e2` or `100.0`, as `100.0`; PostgreSQL stores and prints
//! that with its scale, and `canonical_json` prints `100`. So the form and
//! workflow repositories bind the definition as canonical text, as
//! `audit::record` binds its payloads, and the column stores `100`.
//!
//! Each test creates a definition holding an integral float, edits it to
//! another, and recomputes both digests from the column in PostgreSQL, so
//! the insert and the update are each held to it.
//!
//! **Seen red on b3f0294**, which bound the definition as a `Value`: each
//! audited digest differed from the stored text's, which read `100.0`. Seen
//! red again with the fix in place and one binding put back to a `Value` at a
//! time: the workflow update failed the workflow test's after, and the form
//! insert the form test's before; the other test stayed green each time.
//!
//! [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060

mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::{json, Value};
use uuid::Uuid;

/// The stored definition's text and its SHA-256, both from PostgreSQL.
async fn stored(app: &TestApp, table: &str, id: Uuid) -> (String, String) {
    sqlx::query_as(&format!(
        r#"SELECT definition_json::text,
                  encode(sha256(convert_to(definition_json::text, 'UTF8')), 'hex')
           FROM {table} WHERE id = $1"#
    ))
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the stored definition")
}

/// Creates at `uri` and edits the definition, then asserts that the row's
/// old and new digests are the SHA-256 PostgreSQL computes over the text
/// stored by the insert and by the update.
async fn digest_after_an_edit(
    app: &TestApp,
    token: &str,
    (uri, table, event): (&str, &str, &str),
    created: Value,
    edited: Value,
) {
    let response = app.post(uri, Some(token), created).await;
    assert_eq!(response.status, StatusCode::CREATED, "{}", response.body);
    let id: Uuid = response.body["data"]["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("no id in {}", response.body));
    let (inserted_text, inserted_digest) = stored(app, table, id).await;

    let response = app
        .put(
            &format!("{uri}/{id}"),
            Some(token),
            json!({ "definition": edited }),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
    let (updated_text, updated_digest) = stored(app, table, id).await;

    let (old, new): (Option<Value>, Option<Value>) = sqlx::query_as(
        r#"SELECT old_value_json, new_value_json FROM audit_events
           WHERE event_type = $1 AND object_id = $2
           ORDER BY created_at DESC, id DESC LIMIT 1"#,
    )
    .bind(event)
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the update's audit row");
    let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());

    assert_eq!(
        old["definition"]["digest"],
        inserted_digest.as_str(),
        "the audited before is not the inserted text's: {inserted_text}"
    );
    assert_eq!(
        new["definition"]["digest"],
        updated_digest.as_str(),
        "the audited after is not the updated text's: {updated_text}"
    );
}

fn workflow_definition(threshold: f64) -> Value {
    json!({
        "workflowKey": "digest_numbers", "version": "1.0.0", "name": "Digested",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review", "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "review", "taskName": "Review",
                        "assignment": { "assigneeType": "ROLE", "roleCode": "FIN" } } },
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

fn form_definition(minimum: f64) -> Value {
    json!({
        "formId": "digest_numbers",
        "version": "2.0.1",
        "title": "Digested",
        "components": [{
            "id": "amount", "role": "data", "type": "number",
            "key": "amount", "label": "Amount",
            "validation": { "type": "number", "minimum": minimum }
        }]
    })
}

#[tokio::test]
async fn a_workflow_digest_is_the_stored_texts_for_an_integral_float() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    digest_after_an_edit(
        &app,
        &token,
        (
            "/api/v1/workflow/definitions",
            "workflow_definitions",
            "Workflow.Updated",
        ),
        json!({ "workflowKey": "digest_numbers", "name": "Digested",
                "definition": workflow_definition(100.0) }),
        workflow_definition(200.0),
    )
    .await;
}

#[tokio::test]
async fn a_form_digest_is_the_stored_texts_for_an_integral_float() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    digest_after_an_edit(
        &app,
        &token,
        ("/api/v1/rad/forms", "rad_forms", "RadForm.Updated"),
        json!({ "formKey": "digest_numbers", "title": "Digested",
                "definition": form_definition(100.0) }),
        form_definition(200.0),
    )
    .await;
}
