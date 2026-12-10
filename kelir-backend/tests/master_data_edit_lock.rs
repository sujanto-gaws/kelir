//! A direct party or facility edit decides on the row it locks
//! ([#1062](https://github.com/sujanto-gaws/kelir/issues/1062), FR-MDM-010,
//! D-60).
//!
//! `update_party` and `update_facility` read the record on the pool, checked
//! *awaiting approval* on that read, and then updated with no `record_status`
//! predicate. A change parked in between did not stop the edit, and the same
//! unlocked read was the audit row's `old_value`. Each test here holds the row
//! in a transaction of its own, starts the edit, waits until PostgreSQL shows
//! the edit waiting on that transaction, and then commits what a concurrent
//! writer would have: the edit must decide on what the holder committed.
//!
//! **Seen red on main**, each test but the 404 and the deadlock one; the
//! deadlock test was seen red with `lock_party_row` taking `FOR UPDATE`.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use common::{TestApp, TestResponse};

const PARTIES: &str = "/api/v1/master-data/parties";
const FACILITIES: &str = "/api/v1/master-data/facilities";

async fn party(app: &TestApp, token: &str, code: &str) -> Uuid {
    let created = app
        .post(
            PARTIES,
            Some(token),
            json!({
                "partyId": code,
                "partyTypeId": "PARTY_GROUP",
                "description": "Original",
                "partyGroup": { "groupName": format!("{code} Supplies") },
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    created.body["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn facility(app: &TestApp, token: &str, code: &str) -> Uuid {
    let created = app
        .post(
            FACILITIES,
            Some(token),
            json!({ "facilityId": code, "name": "Original", "facilityTypeId": "BUILDING" }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    created.body["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// A transaction holding `table`'s row `id` as a concurrent writer would, and
/// its backend's pid.
async fn hold(app: &TestApp, table: &str, id: Uuid) -> (Transaction<'static, Postgres>, i32) {
    let mut holder = app.pool.begin().await.expect("a transaction");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .expect("the holder's pid");
    sqlx::query(&format!(
        "SELECT 1 FROM {table} WHERE id = $1 FOR NO KEY UPDATE"
    ))
    .bind(id)
    .execute(&mut *holder)
    .await
    .expect("hold the row");
    (holder, pid)
}

/// Sends `PUT uri` in a task of its own and returns once it waits on `pid`.
async fn edit_waiting_on(
    app: &Arc<TestApp>,
    token: &str,
    uri: String,
    body: Value,
    pid: i32,
) -> tokio::task::JoinHandle<TestResponse> {
    let edit = {
        let app = Arc::clone(app);
        let token = token.to_owned();
        tokio::spawn(async move { app.put(&uri, Some(&token), body).await })
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while common::lock_wait(&app.pool, pid).await.is_none() {
        assert!(!edit.is_finished(), "the edit finished without waiting");
        assert!(Instant::now() < deadline, "the edit was never seen waiting");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    edit
}

async fn execute(holder: &mut Transaction<'static, Postgres>, sql: &str, id: Uuid) {
    sqlx::query(sql)
        .bind(id)
        .execute(&mut **holder)
        .await
        .expect("the holder's write");
}

/// The last audit row on the record.
async fn last_audit(app: &TestApp, token: &str, object_type: &str, id: Uuid) -> Value {
    let read = app
        .get(
            &format!("/api/v1/audit?objectType={object_type}&objectId={id}"),
            Some(token),
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    let rows = read.body["data"].as_array().expect("a page");
    rows.iter()
        .max_by_key(|row| row["occurredAt"].as_str().unwrap().to_owned())
        .expect("a row")
        .clone()
}

fn assert_awaiting_approval(refused: &TestResponse) {
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("awaiting approval"), "{message}");
}

/// **A record parked after the edit's pool read refuses the edit** (criterion
/// 1): 409 awaiting approval, and nothing written. Main answered 200 over the
/// parked record.
#[tokio::test]
async fn a_party_parked_during_the_edit_refuses_it() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = party(&app, &token, "LOCK-PARK").await;

    let (mut holder, pid) = hold(&app, "mdm_parties", id).await;
    let uri = format!("{PARTIES}/{id}");
    let body = json!({ "description": "Edited" });
    let edit = edit_waiting_on(&app, &token, uri, body, pid).await;
    let parks = "UPDATE mdm_parties SET record_status = 'PENDING_APPROVAL' WHERE id = $1";
    execute(&mut holder, parks, id).await;
    holder.commit().await.expect("the park commits");

    assert_awaiting_approval(&edit.await.expect("the edit runs"));
    let description: Option<String> =
        sqlx::query_scalar("SELECT description FROM mdm_parties WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(description.as_deref(), Some("Original"), "nothing written");
}

/// **`before` is the locked row's** (criterion 3): the second of two edits of
/// one field records the first's value as its `old_value`. Main recorded the
/// value its unlocked read saw, `Original`.
#[tokio::test]
async fn a_party_edit_audits_the_value_it_replaced() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = party(&app, &token, "LOCK-BEFORE").await;

    let (mut holder, pid) = hold(&app, "mdm_parties", id).await;
    let first = "UPDATE mdm_parties SET description = 'First' WHERE id = $1";
    execute(&mut holder, first, id).await;
    let uri = format!("{PARTIES}/{id}");
    let body = json!({ "description": "Second" });
    let edit = edit_waiting_on(&app, &token, uri, body, pid).await;
    holder.commit().await.expect("the first edit commits");

    let edited = edit.await.expect("the edit runs");
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    let row = last_audit(&app, &token, "PARTY", id).await;
    assert_eq!(row["oldValue"], json!({ "description": "First" }));
    assert_eq!(row["newValue"], json!({ "description": "Second" }));
}

/// **A status edit follows the status committed before it** (criterion 3):
/// the first edit disabled the party, so a second asking for the same status
/// changes nothing, writes no history row, and is audited as an update. Main
/// read `PARTY_ENABLED` unlocked and wrote a second history row.
#[tokio::test]
async fn a_party_status_edit_follows_the_committed_status() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = party(&app, &token, "LOCK-STATUS").await;
    let history = |app: Arc<TestApp>| async move {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mdm_party_statuses WHERE party_id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .unwrap()
    };
    let rows_before = history(Arc::clone(&app)).await;

    let (mut holder, pid) = hold(&app, "mdm_parties", id).await;
    let first = "UPDATE mdm_parties SET status = 'PARTY_DISABLED' WHERE id = $1";
    execute(&mut holder, first, id).await;
    let uri = format!("{PARTIES}/{id}");
    let body = json!({ "statusId": "PARTY_DISABLED" });
    let edit = edit_waiting_on(&app, &token, uri, body, pid).await;
    holder.commit().await.expect("the first edit commits");

    let edited = edit.await.expect("the edit runs");
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(
        history(Arc::clone(&app)).await,
        rows_before,
        "no history row"
    );
    let row = last_audit(&app, &token, "PARTY", id).await;
    assert_eq!(row["action"], "UPDATE");
}

/// **A party deleted in between answers 404 from the locked read**
/// (criterion 6).
#[tokio::test]
async fn a_party_deleted_during_the_edit_is_not_found() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = party(&app, &token, "LOCK-GONE").await;

    let (mut holder, pid) = hold(&app, "mdm_parties", id).await;
    let uri = format!("{PARTIES}/{id}");
    let edit = edit_waiting_on(&app, &token, uri, json!({ "description": "x" }), pid).await;
    let gone = "UPDATE mdm_parties SET deleted_at = now() WHERE id = $1";
    execute(&mut holder, gone, id).await;
    holder.commit().await.expect("the delete commits");

    let edited = edit.await.expect("the edit runs");
    assert_eq!(edited.status, StatusCode::NOT_FOUND, "{}", edited.body);
}

/// **Two edits naming each other do not deadlock** (criterion 4): A names B
/// and B names A, each relationship's foreign keys take `FOR KEY SHARE` on
/// both parties, and that does not conflict with `FOR NO KEY UPDATE`. Both
/// edits are held at their group rows, after each has locked its own party,
/// so both reach their inserts holding their party.
///
/// **Seen red with `FOR UPDATE`**: PostgreSQL aborted one edit as a deadlock.
#[tokio::test]
async fn edits_naming_each_other_do_not_deadlock() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let a = party(&app, &token, "LOCK-A").await;
    let b = party(&app, &token, "LOCK-B").await;
    let deadlocks = common::deadlocks_so_far(&app).await;

    let mut holder = app.pool.begin().await.expect("a transaction");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .unwrap();
    sqlx::query("SELECT 1 FROM mdm_party_groups WHERE party_id IN ($1, $2) FOR UPDATE")
        .bind(a)
        .bind(b)
        .execute(&mut *holder)
        .await
        .expect("hold both groups");

    let names = |id: Uuid, from: &'static str, to: &'static str| {
        let app = Arc::clone(&app);
        let token = token.clone();
        tokio::spawn(async move {
            let body = json!({
                "partyGroup": { "groupName": format!("{from} renamed") },
                "relationshipsFrom": [{
                    "partyIdFrom": from,
                    "partyIdTo": to,
                    "partyRelationshipTypeId": "EMPLOYMENT",
                    "fromDate": "2026-01-01T00:00:00Z",
                }],
            });
            app.put(&format!("{PARTIES}/{id}"), Some(&token), body)
                .await
        })
    };
    let first = names(a, "LOCK-A", "LOCK-B");
    let second = names(b, "LOCK-B", "LOCK-A");

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity
             WHERE datname = current_database() AND $1 = ANY(pg_blocking_pids(pid))",
        )
        .bind(pid)
        .fetch_one(&app.pool)
        .await
        .unwrap();
        if waiting == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "both edits were never seen waiting"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    holder.commit().await.expect("release the groups");

    for edit in [first, second] {
        let edited = edit.await.expect("the edit runs");
        assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    }
    assert_eq!(
        common::deadlocks_so_far(&app).await,
        deadlocks,
        "no deadlock"
    );
}

/// **A facility parked after the edit's pool read refuses it** (criteria 1
/// and 8).
#[tokio::test]
async fn a_facility_parked_during_the_edit_refuses_it() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = facility(&app, &token, "LOCK-FAC-PARK").await;

    let (mut holder, pid) = hold(&app, "mdm_facilities", id).await;
    let uri = format!("{FACILITIES}/{id}");
    let edit = edit_waiting_on(&app, &token, uri, json!({ "name": "Edited" }), pid).await;
    let parks = "UPDATE mdm_facilities SET record_status = 'PENDING_APPROVAL' WHERE id = $1";
    execute(&mut holder, parks, id).await;
    holder.commit().await.expect("the park commits");

    assert_awaiting_approval(&edit.await.expect("the edit runs"));
    let name: String = sqlx::query_scalar("SELECT name FROM mdm_facilities WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(name, "Original", "nothing written");
}

/// **A facility edit audits the value it replaced** (criteria 3 and 8).
#[tokio::test]
async fn a_facility_edit_audits_the_value_it_replaced() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = facility(&app, &token, "LOCK-FAC-BEFORE").await;

    let (mut holder, pid) = hold(&app, "mdm_facilities", id).await;
    execute(
        &mut holder,
        "UPDATE mdm_facilities SET name = 'First' WHERE id = $1",
        id,
    )
    .await;
    let uri = format!("{FACILITIES}/{id}");
    let edit = edit_waiting_on(&app, &token, uri, json!({ "name": "Second" }), pid).await;
    holder.commit().await.expect("the first edit commits");

    let edited = edit.await.expect("the edit runs");
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    let row = last_audit(&app, &token, "FACILITY", id).await;
    assert_eq!(row["oldValue"], json!({ "name": "First" }));
    assert_eq!(row["newValue"], json!({ "name": "Second" }));
}

/// **A facility deleted in between answers 404 from the locked read**
/// (criteria 6 and 8).
#[tokio::test]
async fn a_facility_deleted_during_the_edit_is_not_found() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = facility(&app, &token, "LOCK-FAC-GONE").await;

    let (mut holder, pid) = hold(&app, "mdm_facilities", id).await;
    let uri = format!("{FACILITIES}/{id}");
    let edit = edit_waiting_on(&app, &token, uri, json!({ "name": "x" }), pid).await;
    let gone = "UPDATE mdm_facilities SET deleted_at = now() WHERE id = $1";
    execute(&mut holder, gone, id).await;
    holder.commit().await.expect("the delete commits");

    let edited = edit.await.expect("the edit runs");
    assert_eq!(edited.status, StatusCode::NOT_FOUND, "{}", edited.body);
}
