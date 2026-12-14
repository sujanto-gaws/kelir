//! **The row lock, not only the transaction, is what keeps a "before" fresh**
//! ([#1132]).
//!
//! `before_under_lock.rs`'s [`ReadGate`] stops the *first* plain read of the
//! row. With a lock helper's `FOR UPDATE` removed, that first read is the
//! helper's own `SELECT id FROM …`: it is stopped, the other write commits,
//! and the full read that follows in the same transaction takes a fresh
//! snapshot and sees it. The chain holds, so that file cannot tell a helper
//! that lost its lock from one that kept it.
//!
//! The gate here passes the helper's `SELECT id FROM …` and stops the first
//! plain *full-row* read instead, which is the "before" itself. Under the
//! lock, the transaction has an id by then, so the read is not stopped, and
//! the other write waits on the row. Without the lock, the read is stopped
//! holding the row as it was; the other write commits unhindered; and the
//! "before" this request audits names a value the row no longer held when it
//! wrote. The chain breaks.
//!
//! **Seen red** with `FOR UPDATE` dropped from `lock_external_system`,
//! `lock_endpoint` and `lock_credential`, one at a time, on b3f0294; each
//! other test in this file stayed green under each.
//!
//! [`ReadGate`]: common::gate::ReadGate
//! [#1132]: https://github.com/sujanto-gaws/kelir/issues/1132

mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection};
use tokio::task::JoinHandle;
use uuid::Uuid;

/// The advisory key a stopped read waits on; its issue's number.
const GATE: i64 = 1132;

/// The advisory key the first stopped read holds, so that no other read is
/// stopped while it waits.
const CLAIM: i64 = 11320;

const PATIENCE: Duration = Duration::from_secs(30);

/// A gate on the first plain full-row read of a row `predicate` matches.
///
/// As `ReadGate`'s: a `SELECT` with no transaction id that takes no row lock.
/// Unlike it, a `SELECT id FROM …`, which is what a lock helper runs, passes.
struct FullReadGate {
    connection: Option<PgConnection>,
}

impl FullReadGate {
    async fn close(app: &TestApp, table: &str, predicate: &str) -> Self {
        let stored = format!("{table}_stored");
        for statement in [
            format!("ALTER TABLE {table} RENAME TO {stored}"),
            format!(
                "CREATE FUNCTION test_full_read_gate(r {stored})
                 RETURNS boolean LANGUAGE plpgsql AS $$
                 BEGIN
                     IF ({predicate})
                        AND txid_current_if_assigned() IS NULL
                        AND current_query() ~* '^\\s*SELECT\\M'
                        AND current_query() !~* '^\\s*SELECT\\s+id\\s+FROM\\M'
                        AND current_query()
                            !~* '\\mFOR\\s+(NO\\s+KEY\\s+UPDATE|UPDATE|KEY\\s+SHARE|SHARE)\\M' THEN
                         IF pg_try_advisory_xact_lock({CLAIM}) THEN
                             PERFORM pg_advisory_xact_lock_shared({GATE});
                         END IF;
                     END IF;
                     RETURN true;
                 END
                 $$"
            ),
            format!("CREATE VIEW {table} AS SELECT * FROM {stored} s WHERE test_full_read_gate(s)"),
        ] {
            sqlx::query(&statement)
                .execute(&app.pool)
                .await
                .unwrap_or_else(|error| panic!("the gate: {error}\n{statement}"));
        }

        let mut connection = PgConnection::connect_with(&app.pool.connect_options())
            .await
            .expect("the gate's connection");
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(GATE)
            .execute(&mut connection)
            .await
            .expect("close the gate");
        FullReadGate {
            connection: Some(connection),
        }
    }

    async fn holds_a_waiter(&self, app: &TestApp) -> bool {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_locks
              WHERE locktype = 'advisory' AND objid::text::bigint = $1 AND objsubid = 1
                AND NOT granted
                AND database = (SELECT oid FROM pg_database WHERE datname = current_database()))",
        )
        .bind(GATE)
        .fetch_one(&app.pool)
        .await
        .expect("read pg_locks")
    }

    /// Opens the gate, once; opening it again does nothing.
    async fn open(&mut self) {
        let Some(mut connection) = self.connection.take() else {
            return;
        };
        sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(GATE)
            .execute(&mut connection)
            .await
            .expect("open the gate");
        connection
            .close()
            .await
            .expect("close the gate's connection");
    }
}

/// One `PUT`, to be sent from a spawned task.
fn spawn(app: &Arc<TestApp>, token: &str, uri: &str, body: Value) -> JoinHandle<TestResponse> {
    let (app, token, uri) = (Arc::clone(app), token.to_owned(), uri.to_owned());
    tokio::spawn(async move { app.put(&uri, Some(&token), body).await })
}

async fn answer(running: JoinHandle<TestResponse>, what: &str) -> TestResponse {
    let response = tokio::time::timeout(PATIENCE, running)
        .await
        .unwrap_or_else(|_| panic!("{what} never answered"))
        .unwrap_or_else(|error| panic!("{what} panicked: {error}"));
    assert_eq!(response.status, StatusCode::OK, "{what}: {}", response.body);
    response
}

/// One race: two edits of one row, and the field both move.
struct Race<'a> {
    table: &'a str,
    object_id: Uuid,
    event: &'a str,
    field: &'a str,
    /// The field as stored before the race.
    stored: Value,
    uri: String,
    first: Value,
    second: Value,
}

/// Sends the first edit; once it is stopped at the gate or has answered,
/// sends the second and waits for it; then opens the gate. Asserts the chain
/// of the two audit rows on `field`, starting from `stored`.
async fn raced(app: &Arc<TestApp>, token: &str, race: Race<'_>) {
    let mut gate =
        FullReadGate::close(app, race.table, &format!("r.id = '{}'", race.object_id)).await;

    let first = spawn(app, token, &race.uri, race.first);
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !first.is_finished() && !gate.holds_a_waiter(app).await {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the first edit neither answered nor reached the gate"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    if first.is_finished() {
        gate.open().await;
    }
    // Under the lock the first edit is not stopped, and has answered; without
    // it, the second commits while the first is stopped.
    answer(spawn(app, token, &race.uri, race.second), "the second edit").await;
    gate.open().await;
    answer(first, "the first edit").await;

    let rows: Vec<(Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT old_value_json, new_value_json FROM audit_events
         WHERE object_id = $1 AND event_type = $2 ORDER BY created_at, id",
    )
    .bind(race.object_id)
    .bind(race.event)
    .fetch_all(&app.pool)
    .await
    .expect("the race's rows");
    assert_eq!(rows.len(), 2, "{rows:?}");

    let mut held = race.stored;
    for (old, new) in &rows {
        let (old, new) = (
            old.clone().unwrap_or_default(),
            new.clone().unwrap_or_default(),
        );
        assert_eq!(
            old[race.field], held,
            "an old_value that is not what the row held when it wrote: {rows:?}"
        );
        held = new[race.field].clone();
    }
}

const SYSTEMS: &str = "/api/v1/integration/external-systems";

async fn created(app: &TestApp, token: &str, uri: &str, body: Value) -> Uuid {
    let response = app.post(uri, Some(token), body).await;
    assert_eq!(response.status, StatusCode::CREATED, "{}", response.body);
    response.body["data"]["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("no id in {}", response.body))
}

async fn staged() -> (Arc<TestApp>, String, Uuid) {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let system = created(
        &app,
        &token,
        SYSTEMS,
        json!({ "systemCode": "SYS_HELD", "systemName": "Stored" }),
    )
    .await;
    (app, token, system)
}

#[tokio::test]
async fn an_external_system_edit_holds_its_row_while_it_reads_the_before() {
    let (app, token, id) = staged().await;

    raced(
        &app,
        &token,
        Race {
            table: "external_systems",
            object_id: id,
            event: "ExternalSystem.Updated",
            field: "systemName",
            stored: json!("Stored"),
            uri: format!("{SYSTEMS}/{id}"),
            first: json!({ "systemName": "First" }),
            second: json!({ "systemName": "Second" }),
        },
    )
    .await;
}

#[tokio::test]
async fn an_endpoint_edit_holds_its_row_while_it_reads_the_before() {
    let (app, token, system) = staged().await;
    let id = created(
        &app,
        &token,
        &format!("{SYSTEMS}/{system}/endpoints"),
        json!({ "endpointCode": "EP_HELD", "name": "Stored", "method": "GET", "path": "/x" }),
    )
    .await;

    raced(
        &app,
        &token,
        Race {
            table: "integration_endpoints",
            object_id: id,
            event: "IntegrationEndpoint.Updated",
            field: "name",
            stored: json!("Stored"),
            uri: format!("{SYSTEMS}/{system}/endpoints/{id}"),
            first: json!({ "name": "First" }),
            second: json!({ "name": "Second" }),
        },
    )
    .await;
}

#[tokio::test]
async fn a_credential_edit_holds_its_row_while_it_reads_the_before() {
    let (app, token, system) = staged().await;
    let id = created(
        &app,
        &token,
        &format!("{SYSTEMS}/{system}/credentials"),
        json!({ "credentialType": "API_KEY", "secretReference": "vault://stored" }),
    )
    .await;

    raced(
        &app,
        &token,
        Race {
            table: "integration_credentials",
            object_id: id,
            event: "IntegrationCredential.Updated",
            field: "secretReference",
            stored: json!("vault://stored"),
            uri: format!("{SYSTEMS}/{system}/credentials/{id}"),
            first: json!({ "secretReference": "vault://first" }),
            second: json!({ "secretReference": "vault://second" }),
        },
    )
    .await;
}
