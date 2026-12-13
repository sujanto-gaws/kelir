//! **An update reads its "before" under the lock it writes under** ([#1132]).
//!
//! Six updates read the row their audit row's `old_value` is built from on
//! the pool, before the transaction that wrote the change. Another write that
//! committed between that read and this request's write left `old_value`
//! naming a value the row no longer held when this change replaced it: the
//! shape of [#1062]. Each now locks the row `FOR UPDATE` and reads it in the
//! writing transaction.
//!
//! [`ReadGate`] holds the gap open: it stops the first plain read of the row,
//! which only a read outside a transaction is, until a second write has
//! answered. [`a_delete_follows`] stages it; its second request is a write
//! here, not a delete. A request that reads under its lock is not stopped,
//! and answers before the second write is sent.
//!
//! **What each test asserts is a chain**: the rows the two writes audited, in
//! the order they were written, each `old_value` naming the field as the
//! previous row's `new_value` left it, the first naming it as it was stored
//! before the race. Whichever write wins, a stale "before" breaks the chain.
//!
//! **A first set of a numbering rule has no rule row to lock.** It locks the
//! document type's row, which every set takes first, so a second set waits
//! and audits the first set's rule as the one it replaced: an `UPDATE`, not a
//! second `CREATE` with a null before. The last test races two first sets
//! after a clear, holding the gap open at the bucket the set reads next.
//!
//! **Seen red on `main`** (6b60454): each chain broke at the stopped write,
//! whose `old_value` named the value it read before the other write.
//!
//! [#1062]: https://github.com/sujanto-gaws/kelir/issues/1062
//! [#1132]: https://github.com/sujanto-gaws/kelir/issues/1132

mod common;

use std::future::Future;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::gate::{a_delete_follows, ReadGate};
use common::{TestApp, TestResponse};
use serde_json::{json, Value};
use uuid::Uuid;

/// One request, to be sent from a spawned task.
type Request = (Method, String, Option<Value>);

fn send(app: &Arc<TestApp>, token: &str, request: Request) -> impl Future<Output = TestResponse> {
    let (app, token) = (Arc::clone(app), token.to_owned());
    let (method, uri, body) = request;
    async move { app.send(method, &uri, Some(&token), body).await }
}

/// One race: the row, the field both writes move, and the two writes.
struct Race<'a> {
    table: &'a str,
    /// SQL over `r` matching the row the gate stops a plain read of.
    row: String,
    object_id: Uuid,
    events: &'a [&'a str],
    field: &'a str,
    /// The field as stored before the race.
    stored: Value,
    first: Request,
    second: Request,
}

/// Runs `race` and asserts the chain of its audit rows.
async fn raced(app: &Arc<TestApp>, token: &str, race: Race<'_>) {
    let earlier: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM audit_events WHERE object_id = $1")
        .bind(race.object_id)
        .fetch_all(&app.pool)
        .await
        .expect("the rows before the race");

    let reads = ReadGate::close(app, race.table, &race.row, "false").await;
    let answered = a_delete_follows(
        app,
        reads,
        send(app, token, race.first),
        send(app, token, race.second),
    )
    .await;
    assert_eq!(
        answered.updated.status,
        StatusCode::OK,
        "{}",
        answered.updated.body
    );

    let rows: Vec<(String, Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT event_type, old_value_json, new_value_json FROM audit_events
         WHERE object_id = $1 AND event_type = ANY($2) AND NOT id = ANY($3)
         ORDER BY created_at, id",
    )
    .bind(race.object_id)
    .bind(race.events)
    .bind(&earlier)
    .fetch_all(&app.pool)
    .await
    .expect("the race's rows");
    assert!(!rows.is_empty(), "the race wrote no row");

    let mut held = race.stored;
    for (event, old, new) in &rows {
        let (old, new) = (
            old.clone().unwrap_or_default(),
            new.clone().unwrap_or_default(),
        );
        assert_eq!(
            old[race.field], held,
            "{event}'s old_value is not what the row held when it wrote: {old} {new}\n{rows:?}"
        );
        held = new[race.field].clone();
    }
}

async fn staged() -> (Arc<TestApp>, String) {
    let app = Arc::new(TestApp::spawn().await);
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
    assert_eq!(response.status, StatusCode::CREATED, "{}", response.body);
    id_of(&response)
}

const SYSTEMS: &str = "/api/v1/integration/external-systems";

async fn system(app: &TestApp, token: &str) -> Uuid {
    created(
        app,
        token,
        SYSTEMS,
        json!({ "systemCode": "SYS_BEFORE", "systemName": "Stored" }),
    )
    .await
}

fn put(uri: &str, body: Value) -> Request {
    (Method::PUT, uri.to_owned(), Some(body))
}

fn post(uri: &str) -> Request {
    (Method::POST, uri.to_owned(), None)
}

const SYSTEM_EVENTS: &[&str] = &[
    "ExternalSystem.Updated",
    "ExternalSystem.Deactivated",
    "ExternalSystem.Activated",
];

#[tokio::test]
async fn an_external_system_edit_audits_the_name_it_replaced() {
    let (app, token) = staged().await;
    let id = system(&app, &token).await;
    let uri = format!("{SYSTEMS}/{id}");

    raced(
        &app,
        &token,
        Race {
            table: "external_systems",
            row: format!("r.id = '{id}'"),
            object_id: id,
            events: SYSTEM_EVENTS,
            field: "systemName",
            stored: json!("Stored"),
            first: put(&uri, json!({ "systemName": "First" })),
            second: put(&uri, json!({ "systemName": "Second" })),
        },
    )
    .await;
}

/// The second write puts the system in `MAINTENANCE`; once the deactivation
/// has committed it is refused, as an edit out of `INACTIVE`, and writes no
/// row.
#[tokio::test]
async fn an_external_system_deactivation_audits_the_status_it_replaced() {
    let (app, token) = staged().await;
    let id = system(&app, &token).await;
    let uri = format!("{SYSTEMS}/{id}");

    raced(
        &app,
        &token,
        Race {
            table: "external_systems",
            row: format!("r.id = '{id}'"),
            object_id: id,
            events: SYSTEM_EVENTS,
            field: "status",
            stored: json!("ACTIVE"),
            first: post(&format!("{uri}/deactivate")),
            second: put(&uri, json!({ "status": "MAINTENANCE" })),
        },
    )
    .await;
}

#[tokio::test]
async fn an_external_system_activation_audits_the_status_it_replaced() {
    let (app, token) = staged().await;
    let id = system(&app, &token).await;
    let uri = format!("{SYSTEMS}/{id}");
    let parked = app
        .put(&uri, Some(&token), json!({ "status": "MAINTENANCE" }))
        .await;
    assert_eq!(parked.status, StatusCode::OK, "{}", parked.body);

    raced(
        &app,
        &token,
        Race {
            table: "external_systems",
            row: format!("r.id = '{id}'"),
            object_id: id,
            events: SYSTEM_EVENTS,
            field: "status",
            stored: json!("MAINTENANCE"),
            first: post(&format!("{uri}/activate")),
            second: post(&format!("{uri}/deactivate")),
        },
    )
    .await;
}

#[tokio::test]
async fn an_endpoint_edit_audits_the_name_it_replaced() {
    let (app, token) = staged().await;
    let system = system(&app, &token).await;
    let id = created(
        &app,
        &token,
        &format!("{SYSTEMS}/{system}/endpoints"),
        json!({ "endpointCode": "EP_BEFORE", "name": "Stored", "method": "GET", "path": "/x" }),
    )
    .await;
    let uri = format!("{SYSTEMS}/{system}/endpoints/{id}");

    raced(
        &app,
        &token,
        Race {
            table: "integration_endpoints",
            row: format!("r.id = '{id}'"),
            object_id: id,
            events: &["IntegrationEndpoint.Updated"],
            field: "name",
            stored: json!("Stored"),
            first: put(&uri, json!({ "name": "First" })),
            second: put(&uri, json!({ "name": "Second" })),
        },
    )
    .await;
}

#[tokio::test]
async fn a_credential_edit_audits_the_reference_it_replaced() {
    let (app, token) = staged().await;
    let system = system(&app, &token).await;
    let id = created(
        &app,
        &token,
        &format!("{SYSTEMS}/{system}/credentials"),
        json!({ "credentialType": "API_KEY", "secretReference": "vault://stored" }),
    )
    .await;
    let uri = format!("{SYSTEMS}/{system}/credentials/{id}");

    raced(
        &app,
        &token,
        Race {
            table: "integration_credentials",
            row: format!("r.id = '{id}'"),
            object_id: id,
            events: &["IntegrationCredential.Updated"],
            field: "secretReference",
            stored: json!("vault://stored"),
            first: put(&uri, json!({ "secretReference": "vault://first" })),
            second: put(&uri, json!({ "secretReference": "vault://second" })),
        },
    )
    .await;
}

/// A document type with a rule set to `template`, and its rule's URI.
async fn numbered(app: &TestApp, token: &str, template: &str) -> (Uuid, String) {
    let type_id = created(
        app,
        token,
        "/api/v1/document-types",
        json!({ "typeCode": "BEFORE_RULE", "name": "Before rule" }),
    )
    .await;
    let uri = format!("/api/v1/document-types/{type_id}/numbering-rule");
    let set = app
        .put(
            &uri,
            Some(token),
            json!({ "ruleTemplate": template, "sequenceScope": "YEAR", "nextSequence": 7 }),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    (type_id, uri)
}

fn rule(uri: &str, template: &str) -> Request {
    put(
        uri,
        json!({ "ruleTemplate": template, "sequenceScope": "YEAR" }),
    )
}

#[tokio::test]
async fn a_numbering_rule_set_audits_the_rule_it_replaced() {
    let (app, token) = staged().await;
    let (type_id, uri) = numbered(&app, &token, "STORED-{sequence}").await;

    raced(
        &app,
        &token,
        Race {
            table: "document_type_numbering_rules",
            row: format!("r.document_type_id = '{type_id}'"),
            object_id: type_id,
            events: &["DocumentTypeNumberingRule.Set"],
            field: "ruleTemplate",
            stored: json!("STORED-{sequence}"),
            first: rule(&uri, "FIRST-{sequence}"),
            second: rule(&uri, "SECOND-{sequence}"),
        },
    )
    .await;
}

/// **Two first sets after a clear**: neither has a rule row to lock, and the
/// gate holds the first at the bucket the clear left, which it reads next.
/// The second set waits on the type row the first holds, and replaces the
/// first's rule: its row is an `UPDATE` whose `old_value` is that rule.
#[tokio::test]
async fn a_first_numbering_rule_set_audits_a_set_that_landed_first() {
    let (app, token) = staged().await;
    let (type_id, uri) = numbered(&app, &token, "CLEARED-{sequence}").await;
    let cleared = app.delete(&uri, Some(&token)).await;
    assert_eq!(cleared.status, StatusCode::NO_CONTENT, "{}", cleared.body);

    raced(
        &app,
        &token,
        Race {
            table: "document_type_sequence_buckets",
            row: format!("r.document_type_id = '{type_id}'"),
            object_id: type_id,
            events: &["DocumentTypeNumberingRule.Set"],
            field: "ruleTemplate",
            stored: Value::Null,
            first: rule(&uri, "FIRST-{sequence}"),
            second: rule(&uri, "SECOND-{sequence}"),
        },
    )
    .await;

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events
         WHERE object_id = $1 AND event_type = 'DocumentTypeNumberingRule.Set'
         ORDER BY created_at, id",
    )
    .bind(type_id)
    .fetch_all(&app.pool)
    .await
    .expect("the Set rows");
    assert_eq!(
        actions,
        ["CREATE", "CREATE", "UPDATE"],
        "the first set, then the race"
    );
}
