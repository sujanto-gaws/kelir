//! `?dryRun=true` at the seams the builder's suites do not reach (FR-API-009,
//! [#1140]): a caller who may publish but not write, a key held only by a
//! soft-deleted revision, a large definition, and a dry run racing a real
//! write on the same key or row. Independent verification, plan 23 §4.
//!
//! [#1140]: https://github.com/sujanto-gaws/kelir/issues/1140

mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::definition_fixtures::{
    approval_workflow, assert_same_refusal, caller_holding, dry, ledger, reported, row_text,
    three_writes,
};
use common::TestApp;
use serde_json::{json, Value};
use uuid::Uuid;

const FORMS: &str = "/api/v1/rad/forms";
const DEFINITIONS: &str = "/api/v1/workflow/definitions";

fn form(key: &str, components: usize) -> Value {
    let components: Vec<Value> = (0..components)
        .map(|n| {
            json!({ "id": format!("c{n}"), "role": "data", "type": "number",
                         "key": format!("c{n}"), "label": format!("C {n}"),
                         "validation": {"type": "number"} })
        })
        .collect();
    let definition = json!({ "formId": key, "version": "2.0.1", "components": components });
    json!({ "formKey": key, "title": key, "definition": definition })
}

fn workflow(key: &str) -> Value {
    json!({ "workflowKey": key, "name": key, "definition": approval_workflow(key) })
}

async fn stored(app: &TestApp, token: &str, base: &str, body: Value) -> Uuid {
    let created = app.post(base, Some(token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    created.body["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// A dry run answers 200 exactly where the write answers 2xx, and the write's
/// own refusal otherwise; the dry run itself writes nothing.
async fn assert_dry_run_agrees(app: &TestApp, token: &str, method: Method, uri: &str, body: Value) {
    let before = ledger(app).await;
    let checked = app
        .send(method.clone(), &dry(uri), Some(token), Some(body.clone()))
        .await;
    assert_eq!(ledger(app).await, before, "{uri}: the dry run wrote");
    let written = app.send(method, uri, Some(token), Some(body)).await;
    if written.status.is_success() {
        reported(&checked, uri);
    } else {
        assert_eq!(
            (checked.status, &checked.body),
            (written.status, &written.body),
            "{uri}"
        );
    }
}

/// **Criterion 4, the publish permission is not the write's.** A caller holding
/// read and publish on both kinds gets the write's 403 on all six dry runs.
#[tokio::test]
async fn a_caller_who_may_publish_but_not_write_is_refused_every_dry_run() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let form_id = stored(&app, &token, FORMS, form("sx_form", 1)).await;
    let flow_id = stored(&app, &token, DEFINITIONS, workflow("sx_flow")).await;

    let publisher = caller_holding(
        &app,
        false,
        &[
            "rad:form:read",
            "rad:form:publish",
            "workflow:definition:read",
            "workflow:definition:publish",
        ],
    )
    .await;

    let forms = three_writes(FORMS, form("sx_new", 1), form_id, json!({ "title": "P" }));
    let flows = three_writes(
        DEFINITIONS,
        workflow("sx_new"),
        flow_id,
        json!({ "name": "P" }),
    );
    for (method, uri, body) in forms.into_iter().chain(flows) {
        let refused = assert_same_refusal(&app, &publisher, method, &uri, body, &uri).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{uri}");
    }
}

/// **A key whose only revision is soft-deleted, and a large definition**: the
/// dry run agrees with the write on each, whatever the write answers.
#[tokio::test]
async fn a_dry_run_agrees_with_the_write_on_a_soft_deleted_key_and_a_large_form() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (base, body) in [
        (FORMS, form("sx_gone", 1)),
        (DEFINITIONS, workflow("sx_gone")),
    ] {
        let id = stored(&app, &token, base, body.clone()).await;
        let deleted = app.delete(&format!("{base}/{id}"), Some(&token)).await;
        assert!(deleted.status.is_success(), "{}", deleted.body);
        assert_dry_run_agrees(&app, &token, Method::POST, base, body).await;
    }

    assert_dry_run_agrees(&app, &token, Method::POST, FORMS, form("sx_large", 400)).await;
}

/// **A dry run racing a real write on one key, or one row, neither deadlocks
/// nor stores.** A dry create beside a real create of the same key: the real
/// one stores revision 1 once. A dry edit beside a publish of the same draft:
/// the publish succeeds either way, and the stored row is unedited.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dry_run_racing_a_real_write_neither_deadlocks_nor_stores() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let limit = Duration::from_secs(30);
    common::fixtures::create_role_with_permissions(
        &app.pool,
        common::fixtures::SYSTEM_TENANT_ID,
        "WF-APPROVER",
        &[],
    )
    .await;

    for round in 0..8 {
        let key = format!("sx_race_{round}");
        let dry_forms = dry(FORMS);
        let (checked, written) = tokio::time::timeout(limit, async {
            tokio::join!(
                app.post(&dry_forms, Some(&token), form(&key, 1)),
                app.post(FORMS, Some(&token), form(&key, 1)),
            )
        })
        .await
        .expect("a dry create and a real create of one key deadlocked");
        assert_eq!(written.status, StatusCode::CREATED, "{}", written.body);
        assert!(
            matches!(checked.status.as_u16(), 200 | 409),
            "{}: {}",
            checked.status,
            checked.body
        );
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM rad_forms WHERE form_key = $1")
            .bind(&key)
            .fetch_one(&app.pool)
            .await
            .unwrap();
        assert_eq!(rows, 1, "{key}");

        let id = stored(&app, &token, DEFINITIONS, workflow(&key)).await;
        let edit = json!({ "name": "Edited by a dry run" });
        let (edit_uri, publish_uri) = (
            dry(&format!("{DEFINITIONS}/{id}")),
            format!("{DEFINITIONS}/{id}/publication"),
        );
        let (checked, published) = tokio::time::timeout(limit, async {
            tokio::join!(
                app.put(&edit_uri, Some(&token), edit),
                app.post(&publish_uri, Some(&token), json!({})),
            )
        })
        .await
        .expect("a dry edit and a publish of one draft deadlocked");
        assert!(
            matches!(checked.status.as_u16(), 200 | 422),
            "{}: {}",
            checked.status,
            checked.body
        );
        let row = row_text(&app, "workflow_definitions", id).await;
        assert!(!row.contains("Edited by a dry run"), "{row}");
        assert_eq!(published.status, StatusCode::OK, "{}", published.body);
        assert_eq!(published.body["data"]["status"], "ACTIVE");
    }
}

/// One refusal: 422, naming the key as it was sent, `NOT_ALLOWED`.
fn refused_as_stray(response: &common::TestResponse, key: &str, what: &str) {
    assert_eq!(response.status, 422, "{what}: {}", response.body);
    let details = response.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(details.len(), 1, "{what}: {}", response.body);
    assert_eq!(details[0]["path"], key, "{what}");
    assert_eq!(details[0]["code"], "NOT_ALLOWED", "{what}");
}

/// [#1196](https://github.com/sujanto-gaws/kelir/issues/1196): a caller who
/// asked only to check never writes. The flag misspelt on a route that takes
/// it, and the flag spelt right on a route that does not, are both refused
/// with nothing done; the flag where it is taken still checks.
#[tokio::test]
async fn a_dry_run_flag_that_would_be_ignored_is_refused_and_nothing_is_written() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let form_id = stored(&app, &token, FORMS, form("stray_form", 1)).await;
    let workflow_id = stored(&app, &token, DEFINITIONS, workflow("stray_flow")).await;
    let before = ledger(&app).await;
    let lists: i64 = sqlx::query_scalar("SELECT count(*) FROM rad_lists")
        .fetch_one(&app.pool)
        .await
        .expect("count lists");

    // Misspelt on the six, with a body the write would have stored.
    for key in ["dryrun", "DryRun", "dry_run", "dry-run"] {
        for (method, uri, body) in [
            (Method::POST, FORMS.to_owned(), form("stray_other", 1)),
            (
                Method::PUT,
                format!("{FORMS}/{form_id}"),
                form("stray_form", 2),
            ),
            (
                Method::POST,
                format!("{FORMS}/{form_id}/revisions"),
                form("stray_form", 2),
            ),
            (
                Method::POST,
                DEFINITIONS.to_owned(),
                workflow("stray_flow_other"),
            ),
            (
                Method::PUT,
                format!("{DEFINITIONS}/{workflow_id}"),
                workflow("stray_flow"),
            ),
            (
                Method::POST,
                format!("{DEFINITIONS}/{workflow_id}/revisions"),
                workflow("stray_flow"),
            ),
        ] {
            let uri = format!("{uri}?{key}=true");
            let answer = app.send(method, &uri, Some(&token), Some(body)).await;
            refused_as_stray(&answer, key, &uri);
        }
    }
    // The right one beside a wrong one is still refused, for the wrong one.
    let uri = format!("{FORMS}?dryRun=true&dryrun=true");
    let answer = app
        .send(
            Method::POST,
            &uri,
            Some(&token),
            Some(form("stray_other", 1)),
        )
        .await;
    refused_as_stray(&answer, "dryrun", &uri);

    // Spelt right where it is not taken: a publish, a delete, another module.
    for (method, uri, body) in [
        (Method::POST, format!("{FORMS}/{form_id}/publish"), None),
        (Method::DELETE, format!("{FORMS}/{form_id}"), None),
        (
            Method::POST,
            format!("{DEFINITIONS}/{workflow_id}/publish"),
            None,
        ),
        (Method::DELETE, format!("{DEFINITIONS}/{workflow_id}"), None),
        (
            Method::POST,
            "/api/v1/rad/lists".to_owned(),
            Some(json!({})),
        ),
    ] {
        let uri = dry(&uri);
        let answer = app.send(method, &uri, Some(&token), body).await;
        refused_as_stray(&answer, "dryRun", &uri);
    }
    // Whoever sent it: refused before the token is read.
    let answer = app
        .send(
            Method::POST,
            &dry("/api/v1/rad/lists"),
            None,
            Some(json!({})),
        )
        .await;
    refused_as_stray(&answer, "dryRun", "no token");

    assert_eq!(ledger(&app).await, before, "a refused write wrote");
    let lists_after: i64 = sqlx::query_scalar("SELECT count(*) FROM rad_lists")
        .fetch_one(&app.pool)
        .await
        .expect("count lists");
    assert_eq!(lists_after, lists);
    for uri in [
        format!("{FORMS}/{form_id}"),
        format!("{DEFINITIONS}/{workflow_id}"),
    ] {
        let read = app.send(Method::GET, &uri, Some(&token), None).await;
        assert_eq!(read.status, 200, "{uri}: {}", read.body);
        assert_eq!(read.body["data"]["status"], "DRAFT", "{uri}");
    }

    // The flag where it is taken still checks and stores nothing, and a read
    // is not this rule's to refuse.
    let checked = app
        .send(
            Method::POST,
            &dry(FORMS),
            Some(&token),
            Some(form("stray_other", 1)),
        )
        .await;
    reported(&checked, FORMS);
    assert_eq!(ledger(&app).await, before);
    let read = app
        .send(
            Method::GET,
            &format!("{FORMS}/{form_id}?dryrun=true"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(read.status, 200, "{}", read.body);
}
