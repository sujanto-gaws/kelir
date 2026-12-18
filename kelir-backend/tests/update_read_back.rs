//! An update a delete follows still answers 200 and writes its audit row
//! ([#787]).
//!
//! Each of these updates committed and then read its row back on the pool, for
//! its answer and (in most) its audit row. A delete that committed in between
//! left that read with nothing, and the request answered 500 or 404 for a
//! change that had committed. Most wrote no audit row either, since the audit
//! came after the read. Each now reads back inside its transaction, before its
//! commit, as #786 made workflow definitions do ([#785]).
//!
//! [`ReadGate`] holds the gap open: it stops the update's read after its commit,
//! and only that read, until the delete has answered (`common::gate`). One test
//! per update, each staged the same way by [`raced`], and one of the gate itself
//! (`the_read_gate_drops_a_row_deleted_while_its_read_waited`).
//!
//! **A numbering rule's set is raced the same way** ([#794]), by a clear: the
//! rule row is replaced rather than edited, and a clear deactivates it rather
//! than deleting it, so it has a test of its own.
//!
//! **A create, and a task action, read back inside its transaction too**
//! ([#794], [#1061]). The race is not extended to them: nobody can name a
//! create's id before it answers, and a task is never deleted. What they had
//! was the same gap with nothing racing it: a fault on the read after the
//! commit answered 500 for a row that was stored, and wrote no audit row.
//! [`ReadFault`] is that fault, one test per site, each staged by
//! [`faulted`], and one of the fault itself
//! (`the_read_fault_fires_on_a_pool_read_and_not_on_a_transactional_one`).
//! Each is sent with one of the router's connections free, so a transaction
//! that takes the pool, or an audit moved into one, fails it too
//! (`a_numbering_rule_set_takes_one_connection_at_a_time` does the same for
//! the set).
//!
//! [#785]: https://github.com/sujanto-gaws/kelir/issues/785
//! [#787]: https://github.com/sujanto-gaws/kelir/issues/787
//! [#794]: https://github.com/sujanto-gaws/kelir/issues/794
//! [#1061]: https://github.com/sujanto-gaws/kelir/issues/1061

mod common;

use std::future::Future;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::gate::{a_delete_follows, ReadFault, ReadGate, PATIENCE, READ_FAULT};
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

/// The value every update writes, and the gate's predicate looks for.
const RENAMED: &str = "Renamed before the delete";

/// One update and the delete that follows it.
struct Case<'a> {
    /// The table the row is in, which the gate stands in for.
    table: &'a str,
    /// The row.
    id: Uuid,
    /// The column the update writes [`RENAMED`] (or `written`) to.
    column: &'a str,
    /// What the update writes, when it is not [`RENAMED`].
    written: &'a str,
    update: (Method, String, Option<Value>),
    delete: String,
    /// The field of the update's `data` that shows the change.
    answered: &'a str,
    /// A child row the update writes in the same transaction, as a JSON
    /// pointer into the answer and the value it must hold there. The read back
    /// before the commit has to come after that write too: read before it, or
    /// on another connection, it answers the children as they were.
    child: Option<(&'a str, Value)>,
    /// The update's audit `event_type`.
    event: &'a str,
}

impl<'a> Case<'a> {
    fn new(table: &'a str, id: Uuid, column: &'a str) -> Self {
        Case {
            table,
            id,
            column,
            written: RENAMED,
            update: (Method::PUT, String::new(), None),
            delete: String::new(),
            answered: "",
            child: None,
            event: "",
        }
    }
}

/// Runs `case`'s race and asserts what it is for: the delete deleted, the
/// update answered 200 with what it wrote and wrote one audit row, and what it
/// wrote committed.
async fn raced(app: &Arc<TestApp>, token: &str, case: Case<'_>) {
    let reads = ReadGate::close(
        app,
        case.table,
        &format!("r.{} = '{}'", case.column, case.written),
        "r.deleted_at IS NOT NULL",
    )
    .await;

    let (method, uri, body) = case.update;
    let raced = a_delete_follows(
        app,
        reads,
        {
            let (app, token) = (Arc::clone(app), token.to_owned());
            async move { app.send(method, &uri, Some(&token), body).await }
        },
        {
            let (app, token, uri) = (Arc::clone(app), token.to_owned(), case.delete);
            async move { app.delete(&uri, Some(&token)).await }
        },
    )
    .await;

    assert_eq!(
        raced.deleted.status,
        StatusCode::NO_CONTENT,
        "{}",
        raced.deleted.body
    );
    assert_eq!(
        raced.updated.status,
        StatusCode::OK,
        "an update that committed answered as if it had not: {}",
        raced.updated.body
    );
    assert_eq!(
        raced.updated.body["data"][case.answered], case.written,
        "{}",
        raced.updated.body
    );
    if let Some((pointer, expected)) = &case.child {
        assert_eq!(
            raced.updated.body.pointer(pointer),
            Some(expected),
            "the answer's children are not the ones the update wrote: {}",
            raced.updated.body
        );
    }

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE object_id = $1 AND event_type = $2",
    )
    .bind(case.id)
    .bind(case.event)
    .fetch_one(&app.pool)
    .await
    .expect("count the audit rows");
    assert_eq!(audited, 1, "the update wrote {audited} {} rows", case.event);

    // The update committed: the deleted row carries what it wrote. Read from
    // the table, since the view stands in for it and hides a deleted row.
    let stored: String = sqlx::query_scalar(&format!(
        "SELECT {}::text FROM {}_stored WHERE id = $1 AND deleted_at IS NOT NULL",
        case.column, case.table
    ))
    .bind(case.id)
    .fetch_one(&app.pool)
    .await
    .expect("read the deleted row");
    assert_eq!(
        stored, case.written,
        "an update answered 200 and was rolled back"
    );
}

fn id_of(response: &common::TestResponse) -> Uuid {
    response.body["data"]["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("no id in {}", response.body))
}

async fn created(app: &TestApp, token: &str, uri: &str, body: Value) -> Uuid {
    let response = app.post(uri, Some(token), body).await;
    assert!(
        response.status == StatusCode::CREATED || response.status == StatusCode::OK,
        "creating at {uri}: {} {}",
        response.status,
        response.body
    );
    id_of(&response)
}

async fn document_type(app: &TestApp, token: &str, code: &str) -> Uuid {
    created(
        app,
        token,
        "/api/v1/document-types",
        json!({ "typeCode": code, "name": code }),
    )
    .await
}

async fn draft(app: &TestApp, token: &str, code: &str) -> Uuid {
    let type_id = document_type(app, token, code).await;
    created(
        app,
        token,
        "/api/v1/documents",
        json!({ "documentTypeId": type_id, "title": "Two standing desks" }),
    )
    .await
}

async fn form(app: &TestApp, token: &str, key: &str) -> Uuid {
    created(
        app,
        token,
        "/api/v1/rad/forms",
        json!({
            "formKey": key,
            "title": "Purchase requisition",
            "definition": {
                "formId": key,
                "version": "2.0.1",
                "title": "Purchase requisition",
                "components": [{
                    "id": "quantity",
                    "role": "data",
                    "type": "number",
                    "key": "quantity",
                    "label": "Quantity",
                    "validation": { "type": "number" }
                }]
            },
        }),
    )
    .await
}

fn put(uri: String, body: Value) -> (Method, String, Option<Value>) {
    (Method::PUT, uri, Some(body))
}

async fn staged() -> (Arc<TestApp>, String) {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    (app, token)
}

#[tokio::test]
async fn a_document_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = draft(&app, &token, "doc_read_back").await;
    let uri = format!("/api/v1/documents/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "title": RENAMED })),
            delete: uri,
            answered: "title",
            event: "Document.Updated",
            ..Case::new("documents", id, "title")
        },
    )
    .await;
}

#[tokio::test]
async fn a_comment_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let document = draft(&app, &token, "comment_read_back").await;
    let id = created(
        &app,
        &token,
        &format!("/api/v1/documents/{document}/comments"),
        json!({ "body": "Please add the delivery date" }),
    )
    .await;
    let uri = format!("/api/v1/documents/{document}/comments/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "body": RENAMED })),
            delete: uri,
            answered: "body",
            event: "Comment.Edited",
            ..Case::new("comments", id, "body")
        },
    )
    .await;
}

#[tokio::test]
async fn a_document_type_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = document_type(&app, &token, "type_read_back").await;
    let uri = format!("/api/v1/document-types/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "name": RENAMED })),
            delete: uri,
            answered: "name",
            event: "DocumentType.Updated",
            ..Case::new("document_types", id, "name")
        },
    )
    .await;
}

#[tokio::test]
async fn a_department_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/organization/departments",
        json!({ "departmentId": "DEPT-READ-BACK", "name": "Procurement" }),
    )
    .await;
    let uri = format!("/api/v1/organization/departments/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "name": RENAMED })),
            delete: uri,
            answered: "name",
            event: "Department.Updated",
            ..Case::new("departments", id, "name")
        },
    )
    .await;
}

#[tokio::test]
async fn a_list_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/rad/lists",
        json!({
            "listKey": "list-read-back",
            "title": "Purchase requisitions",
            "columns": [
                {"columnKey": "document_number", "label": "Number", "dataType": "STRING"}
            ],
        }),
    )
    .await;
    let uri = format!("/api/v1/rad/lists/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "title": RENAMED })),
            delete: uri,
            answered: "title",
            event: "RadList.Updated",
            ..Case::new("rad_lists", id, "title")
        },
    )
    .await;
}

#[tokio::test]
async fn a_facility_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/master-data/facilities",
        json!({ "facilityId": "FAC-READ-BACK", "name": "North warehouse", "facilityTypeId": "BUILDING" }),
    )
    .await;
    let uri = format!("/api/v1/master-data/facilities/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "name": RENAMED })),
            delete: uri,
            answered: "name",
            event: "Facility.Updated",
            ..Case::new("mdm_facilities", id, "name")
        },
    )
    .await;
}

#[tokio::test]
async fn a_party_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/master-data/parties",
        json!({
            "partyId": "PARTY-READ-BACK",
            "partyTypeId": "PARTY_GROUP",
            "partyGroup": { "groupName": "Acme Supplies" },
        }),
    )
    .await;
    let uri = format!("/api/v1/master-data/parties/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "description": RENAMED })),
            delete: uri,
            answered: "description",
            event: "Party.Updated",
            ..Case::new("mdm_parties", id, "description")
        },
    )
    .await;
}

#[tokio::test]
async fn a_credential_edit_a_delete_follows_answers_and_audits() {
    const MOVED: &str = "vault://moved";

    let (app, token) = staged().await;
    let base = "/api/v1/integration/external-systems";
    let system = created(
        &app,
        &token,
        base,
        json!({ "systemCode": "SYS_READ_BACK", "systemName": "Read-back system" }),
    )
    .await;
    let id = created(
        &app,
        &token,
        &format!("{base}/{system}/credentials"),
        json!({ "credentialType": "API_KEY", "secretReference": "vault://in" }),
    )
    .await;
    let uri = format!("{base}/{system}/credentials/{id}");

    raced(
        &app,
        &token,
        Case {
            written: MOVED,
            update: put(uri.clone(), json!({ "secretReference": MOVED })),
            delete: uri,
            answered: "secretReference",
            event: "IntegrationCredential.Updated",
            ..Case::new("integration_credentials", id, "secret_reference")
        },
    )
    .await;
}

#[tokio::test]
async fn a_form_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = form(&app, &token, "form_edit_read_back").await;
    let uri = format!("/api/v1/rad/forms/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "title": RENAMED })),
            delete: uri,
            answered: "title",
            event: "RadForm.Updated",
            ..Case::new("rad_forms", id, "title")
        },
    )
    .await;
}

#[tokio::test]
async fn a_form_publish_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = form(&app, &token, "form_publish_read_back").await;
    let uri = format!("/api/v1/rad/forms/{id}");

    raced(
        &app,
        &token,
        Case {
            written: "PUBLISHED",
            update: (Method::POST, format!("{uri}/publish"), None),
            delete: uri,
            answered: "status",
            event: "RadForm.Published",
            ..Case::new("rad_forms", id, "status")
        },
    )
    .await;
}

#[tokio::test]
async fn a_menu_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/rad/menus",
        json!({ "menuKey": "menu-read-back", "label": "Documents", "routePath": "/documents" }),
    )
    .await;
    let uri = format!("/api/v1/rad/menus/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "label": RENAMED })),
            delete: uri,
            answered: "label",
            event: "RadMenu.Updated",
            ..Case::new("rad_menus", id, "label")
        },
    )
    .await;
}

#[tokio::test]
async fn a_tenant_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = fixtures::create_tenant(&app.pool, "READ-BACK", "Read-back tenant").await;
    let uri = format!("/api/v1/organization/tenants/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "name": RENAMED })),
            delete: uri,
            answered: "name",
            event: "Tenant.Updated",
            ..Case::new("tenants", id, "name")
        },
    )
    .await;
}

#[tokio::test]
async fn a_role_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/identity/roles",
        json!({ "roleCode": "ROLE-READ-BACK", "name": "Temporary" }),
    )
    .await;
    let uri = format!("/api/v1/identity/roles/{id}");
    let permission: Uuid = sqlx::query_scalar(
        "SELECT id FROM permissions WHERE permission_code = 'identity:user:read'",
    )
    .fetch_one(&app.pool)
    .await
    .expect("identity:user:read is in the seeded catalogue");

    raced(
        &app,
        &token,
        Case {
            update: put(
                uri.clone(),
                json!({ "name": RENAMED, "permissionIds": [permission] }),
            ),
            delete: uri,
            answered: "name",
            // No other test reads the permissions an update answers with.
            child: Some((
                "/data/permissions/0/permissionCode",
                json!("identity:user:read"),
            )),
            event: "Role.Updated",
            ..Case::new("roles", id, "name")
        },
    )
    .await;
}

#[tokio::test]
async fn a_user_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "read.back",
        "read.back@example.test",
        "a long enough password",
        &[],
    )
    .await;
    let uri = format!("/api/v1/identity/users/{id}");
    let role = created(
        &app,
        &token,
        "/api/v1/identity/roles",
        json!({ "roleCode": "ROLE-USER-READ-BACK", "name": "Granted on the update" }),
    )
    .await;

    raced(
        &app,
        &token,
        Case {
            update: put(
                uri.clone(),
                json!({ "displayName": RENAMED, "roleIds": [role] }),
            ),
            delete: uri,
            answered: "displayName",
            // No other test reads the roles an update answers with.
            child: Some(("/data/roles/0/roleCode", json!("ROLE-USER-READ-BACK"))),
            event: "User.Updated",
            ..Case::new("users", id, "display_name")
        },
    )
    .await;
}

#[tokio::test]
async fn a_service_account_edit_a_delete_follows_answers_and_audits() {
    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/identity/service-accounts",
        json!({ "username": "ci.read.back", "displayName": "Before" }),
    )
    .await;
    let uri = format!("/api/v1/identity/service-accounts/{id}");

    raced(
        &app,
        &token,
        Case {
            update: put(uri.clone(), json!({ "displayName": RENAMED })),
            delete: uri,
            answered: "displayName",
            event: "ServiceAccount.Updated",
            ..Case::new("users", id, "display_name")
        },
    )
    .await;
}

/// **The gate the races above stand on drops a row deleted while its read
/// waited.** Each race proves its update only while [`ReadGate`] holds the gap
/// open the way a delete landing in it would. Without the fresh look the gate
/// takes once it opens, a read stopped after the commit returns the row as its
/// snapshot saw it, so an update that reads back after its commit answers 200
/// with its audit row, and all but one of the races pass against the code
/// #787 fixed. This drives the gate directly, so that a gate left
/// toothless goes red here rather than turning those races green.
///
/// It also shows the one-shot claim: a second plain read of the row, as a
/// delete's own read is, is not stopped behind the first. Without it the
/// races still fail against the old code, but as "the delete never answered"
/// after the patience runs out, not as the 500 or 404 they are for.
#[tokio::test]
async fn the_read_gate_drops_a_row_deleted_while_its_read_waited() {
    const READ: &str = "SELECT label FROM rad_menus WHERE id = $1 AND deleted_at IS NULL";

    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/rad/menus",
        json!({ "menuKey": "menu-gate-self-test", "label": "Documents", "routePath": "/documents" }),
    )
    .await;

    let mut reads = ReadGate::close(
        &app,
        "rad_menus",
        &format!("r.label = '{RENAMED}'"),
        "r.deleted_at IS NOT NULL",
    )
    .await;

    // A write that committed, and a plain read of its row after the commit.
    sqlx::query("UPDATE rad_menus SET label = $2 WHERE id = $1")
        .bind(id)
        .bind(RENAMED)
        .execute(&app.pool)
        .await
        .expect("the write");
    let reading = {
        let pool = app.pool.clone();
        tokio::spawn(async move {
            sqlx::query_scalar::<_, String>(READ)
                .bind(id)
                .fetch_optional(&pool)
                .await
                .expect("the stopped read")
        })
    };

    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !reads.holds_a_waiter(&app).await {
        assert!(
            !reading.is_finished(),
            "a plain read after the commit was not stopped"
        );
        assert!(
            tokio::time::Instant::now() < deadline,
            "a plain read after the commit never reached the gate"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let second: Option<String> = tokio::time::timeout(
        PATIENCE,
        sqlx::query_scalar(READ).bind(id).fetch_optional(&app.pool),
    )
    .await
    .expect("a second read was stopped behind the first")
    .expect("the second read");
    assert_eq!(second.as_deref(), Some(RENAMED));

    tokio::time::timeout(
        PATIENCE,
        sqlx::query("UPDATE rad_menus SET deleted_at = now() WHERE id = $1")
            .bind(id)
            .execute(&app.pool),
    )
    .await
    .expect("the delete was stopped")
    .expect("the delete");
    reads.open().await;

    let stopped = tokio::time::timeout(PATIENCE, reading)
        .await
        .expect("the stopped read never answered")
        .expect("the stopped read panicked");
    assert_eq!(
        stopped, None,
        "the gate returned a row deleted while its read waited, as the read's \
         snapshot saw it"
    );
}

/// **A numbering rule set while a clear follows answers 200 and audits**
/// ([#794]).
///
/// `set_rule` replaced the rule, committed, and read it back on the pool. A
/// clear that landed between the two deactivated the new row, and the set
/// answered 500 ("numbering rule vanished after it was written") with no `Set`
/// row for a rule it had written. A clear that waits on the set's lock finds
/// the old row inactive on its recheck and deletes nothing, so the gap is the
/// one the gate holds open: after the commit, before the read.
///
/// **Seen red** on `main`: the set answers 500 with no
/// `DocumentTypeNumberingRule.Set` row.
#[tokio::test]
async fn a_numbering_rule_set_a_clear_follows_answers_and_audits() {
    const WRITTEN: &str = "RACED-{year}-{sequence}";

    let (app, token) = staged().await;
    let type_id = document_type(&app, &token, "numbering_read_back").await;
    let uri = format!("/api/v1/document-types/{type_id}/numbering-rule");

    let reads = ReadGate::close(
        &app,
        "document_type_numbering_rules",
        &format!("r.rule_template = '{WRITTEN}'"),
        "NOT r.is_active OR r.deleted_at IS NOT NULL",
    )
    .await;

    let raced = a_delete_follows(
        &app,
        reads,
        {
            let (app, token, uri) = (Arc::clone(&app), token.clone(), uri.clone());
            async move {
                app.put(
                    &uri,
                    Some(&token),
                    json!({ "ruleTemplate": WRITTEN, "sequenceScope": "YEAR", "nextSequence": 7 }),
                )
                .await
            }
        },
        {
            let (app, token) = (Arc::clone(&app), token.clone());
            async move { app.delete(&uri, Some(&token)).await }
        },
    )
    .await;

    assert_eq!(
        raced.deleted.status,
        StatusCode::NO_CONTENT,
        "{}",
        raced.deleted.body
    );
    assert_eq!(
        raced.updated.status,
        StatusCode::OK,
        "a rule that was set answered as if it had not: {}",
        raced.updated.body
    );
    assert_eq!(raced.updated.body["data"]["ruleTemplate"], WRITTEN);
    // Read after the seed, not before it.
    assert_eq!(
        raced.updated.body["data"]["nextSequence"], 7,
        "{}",
        raced.updated.body
    );

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE object_id = $1 AND event_type = 'DocumentTypeNumberingRule.Set'",
    )
    .bind(type_id)
    .fetch_one(&app.pool)
    .await
    .expect("count the audit rows");
    assert_eq!(audited, 1, "the set wrote {audited} Set rows");

    // The set committed, and the clear deactivated what it wrote.
    let cleared: bool = sqlx::query_scalar(
        "SELECT NOT is_active FROM document_type_numbering_rules_stored
         WHERE document_type_id = $1 AND rule_template = $2",
    )
    .bind(type_id)
    .bind(WRITTEN)
    .fetch_one(&app.pool)
    .await
    .expect("read the written rule");
    assert!(cleared, "the clear did not reach the rule the set wrote");
}

/// **A numbering rule set takes one connection at a time** (#794 AC7 and AC8).
///
/// The race above proves the read moved into the transaction; it does not
/// prove the audit stayed out of it. An audit written before the commit needs
/// a second connection while the transaction holds the first: with one free it
/// waits out the acquire timeout, `record_or_warn` logs the loss, and the set
/// answers 200 with no `Set` row.
#[tokio::test]
async fn a_numbering_rule_set_takes_one_connection_at_a_time() {
    let (app, token) = staged().await;
    let type_id = document_type(&app, &token, "numbering_one_connection").await;

    let set = one_connection_free(
        &app,
        app.put(
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(&token),
            json!({ "ruleTemplate": "ONE-{year}-{sequence}", "sequenceScope": "YEAR", "nextSequence": 3 }),
        ),
    )
    .await;

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE object_id = $1 AND event_type = 'DocumentTypeNumberingRule.Set'",
    )
    .bind(type_id)
    .fetch_one(&app.pool)
    .await
    .expect("count the audit rows");

    assert_eq!(
        (set.status, audited),
        (StatusCode::OK, 1),
        "(status, Set rows) with one connection free: {}",
        set.body
    );
    assert_eq!(set.body["data"]["nextSequence"], 3, "{}", set.body);
}

// ---------------------------------------------------------------------------
// Creates and task actions, under a read fault (#794, #1061)
// ---------------------------------------------------------------------------

/// What a faulted write must answer.
struct Faulted<'a> {
    /// The table the row is in, which the fault stands in for.
    table: &'a str,
    /// SQL over `r` matching the row the write writes, and no other.
    predicate: String,
    status: StatusCode,
    /// A JSON pointer into the answer, and what the write wrote there.
    answered: (&'a str, Value),
    /// The write's audit `event_type`.
    event: &'a str,
}

/// Arms a [`ReadFault`] on `case`'s row, sends `write` with one of the
/// router's connections free, and asserts what it is for: the write answered
/// `case.status` with what it wrote, the row is stored once, and one audit row
/// of `case.event` names it. Returns the answer, for a test with more to ask.
///
/// The three are asserted together, so that a red run says all three: on the
/// code #794 and #1061 fixed, `(500, 1, 0)`.
///
/// **One connection free, because the fix moved reads into transactions**, and
/// §2.5 asks that nothing between `begin()` and `commit()` take the pool. A
/// transaction opened before a pool check (`create_delegation`'s, #1061 AC5) or
/// an audit moved into one (ADR-0052 §2) needs a second connection there: the
/// write then waits out the acquire timeout and answers 500 with nothing
/// stored, or answers with no audit row. With the pool to spare, both pass.
async fn faulted<W>(app: &TestApp, case: Faulted<'_>, write: W) -> common::TestResponse
where
    W: Future<Output = common::TestResponse>,
{
    let fault = ReadFault::arm(app, case.table, &case.predicate).await;
    let response = one_connection_free(app, write).await;
    fault.disarm(app).await;

    let stored: Vec<Uuid> = sqlx::query_scalar(&format!(
        "SELECT r.id FROM {} r WHERE {}",
        case.table, case.predicate
    ))
    .fetch_all(&app.pool)
    .await
    .expect("read the stored rows");

    let audited: i64 = match stored.as_slice() {
        [id] => sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE object_id = $1 AND event_type = $2",
        )
        .bind(id)
        .bind(case.event)
        .fetch_one(&app.pool)
        .await
        .expect("count the audit rows"),
        _ => 0,
    };

    assert_eq!(
        (response.status, stored.len(), audited),
        (case.status, 1, 1),
        "(status, rows stored, {} rows) for a write that committed: {}",
        case.event,
        response.body
    );

    let (pointer, expected) = case.answered;
    assert_eq!(
        response.body.pointer(pointer),
        Some(&expected),
        "{}",
        response.body
    );
    assert_eq!(
        response.body["data"]["id"],
        json!(stored[0]),
        "{}",
        response.body
    );

    response
}

/// Sends `write` while every connection of the router's pool but one is held,
/// as `master_data_party_roles`' `assigning_a_role_takes_one_connection_at_a_time`
/// does (#118).
async fn one_connection_free<W>(app: &TestApp, write: W) -> common::TestResponse
where
    W: Future<Output = common::TestResponse>,
{
    let mut held = Vec::new();
    for _ in 1..common::TEST_POOL_MAX_CONNECTIONS {
        held.push(
            app.serving_pool
                .acquire()
                .await
                .expect("the router's pool has a connection to hold"),
        );
    }

    let response = write.await;
    drop(held);
    response
}

#[tokio::test]
async fn a_comment_added_answers_and_audits_past_a_read_fault() {
    const BODY: &str = "Faulted after its commit";

    let (app, token) = staged().await;
    let document = draft(&app, &token, "comment_fault").await;

    faulted(
        &app,
        Faulted {
            table: "comments",
            predicate: format!("r.body = '{BODY}'"),
            status: StatusCode::OK,
            answered: ("/data/body", json!(BODY)),
            event: "Comment.Added",
        },
        app.post(
            &format!("/api/v1/documents/{document}/comments"),
            Some(&token),
            json!({ "body": BODY }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_document_type_created_answers_and_audits_past_a_read_fault() {
    const CODE: &str = "TYPE_FAULT";

    let (app, token) = staged().await;

    faulted(
        &app,
        Faulted {
            table: "document_types",
            predicate: format!("r.type_code = '{CODE}'"),
            status: StatusCode::CREATED,
            answered: ("/data/name", json!("Faulted type")),
            event: "DocumentType.Created",
        },
        app.post(
            "/api/v1/document-types",
            Some(&token),
            json!({ "typeCode": CODE, "name": "  Faulted type  " }),
        ),
    )
    .await;
}

#[tokio::test]
async fn an_attachment_uploaded_answers_and_audits_past_a_read_fault() {
    const FILE_NAME: &str = "faulted quotation.pdf";
    const PDF: &[u8] = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<<>>\n%%EOF\n";

    let (app, token) = staged().await;
    let document = draft(&app, &token, "attachment_fault").await;

    faulted(
        &app,
        Faulted {
            table: "attachments",
            predicate: format!("r.original_file_name = '{FILE_NAME}'"),
            status: StatusCode::OK,
            answered: ("/data/originalFileName", json!(FILE_NAME)),
            event: "Attachment.Added",
        },
        app.post_multipart(
            &format!("/api/v1/documents/{document}/attachments"),
            Some(&token),
            FILE_NAME,
            "application/pdf",
            PDF,
            None,
        ),
    )
    .await;
}

#[tokio::test]
async fn a_reference_added_answers_and_audits_past_a_read_fault() {
    const URL: &str = "https://vendor.example.test/faulted";

    let (app, token) = staged().await;
    let document = draft(&app, &token, "reference_fault").await;

    faulted(
        &app,
        Faulted {
            table: "document_external_references",
            predicate: format!("r.url = '{URL}'"),
            status: StatusCode::OK,
            answered: ("/data/label", json!("Vendor portal")),
            event: "Reference.Added",
        },
        app.post(
            &format!("/api/v1/documents/{document}/references"),
            Some(&token),
            json!({ "label": "  Vendor portal  ", "url": URL }),
        ),
    )
    .await;
}

/// The tenant's view is read after its first administrator is provisioned, so
/// the answer counts that administrator.
#[tokio::test]
async fn a_tenant_created_answers_and_audits_past_a_read_fault() {
    const CODE: &str = "FAULTED";

    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;

    faulted(
        &app,
        Faulted {
            table: "tenants",
            predicate: format!("r.tenant_code = '{CODE}'"),
            status: StatusCode::CREATED,
            answered: ("/data/userCount", json!(1)),
            event: "Tenant.Created",
        },
        app.post(
            "/api/v1/organization/tenants",
            Some(&token),
            json!({
                "tenantCode": CODE,
                "name": "Faulted Limited",
                "administrator": {
                    "username": "faulted.admin",
                    "email": "faulted.admin@example.test",
                    "displayName": "Tenant Administrator",
                    "password": "a-sufficiently-long-password",
                },
            }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_facility_created_answers_and_audits_past_a_read_fault() {
    const CODE: &str = "FAC-FAULT";

    let (app, token) = staged().await;

    let created = faulted(
        &app,
        Faulted {
            table: "mdm_facilities",
            predicate: format!("r.facility_code = '{CODE}'"),
            status: StatusCode::CREATED,
            answered: ("/data/name", json!("North warehouse")),
            event: "Facility.Created",
        },
        app.post(
            "/api/v1/master-data/facilities",
            Some(&token),
            json!({ "facilityId": CODE, "name": "  North warehouse  ", "facilityTypeId": "BUILDING" }),
        ),
    )
    .await;

    // The audit row's values come from the read too (#1061 AC1), so it holds
    // the name as stored, trimmed, and not as the request sent it.
    assert_eq!(
        audited(&app, &created, "Facility.Created", "name").await,
        json!("North warehouse")
    );
}

/// The value at `key` in the `new_value_json` of the one `event` row naming
/// the row `response` answered with.
async fn audited(app: &TestApp, response: &common::TestResponse, event: &str, key: &str) -> Value {
    sqlx::query_scalar(
        "SELECT new_value_json -> $3 FROM audit_events WHERE object_id = $1 AND event_type = $2",
    )
    .bind(id_of(response))
    .bind(event)
    .bind(key)
    .fetch_one(&app.pool)
    .await
    .expect("the audit row's value")
}

#[tokio::test]
async fn a_department_created_answers_and_audits_past_a_read_fault() {
    const CODE: &str = "DEPT-FAULT";

    let (app, token) = staged().await;

    faulted(
        &app,
        Faulted {
            table: "departments",
            predicate: format!("r.department_code = '{CODE}'"),
            status: StatusCode::CREATED,
            answered: ("/data/departmentCode", json!(CODE)),
            event: "Department.Created",
        },
        app.post(
            "/api/v1/organization/departments",
            Some(&token),
            json!({ "departmentId": format!("  {CODE}  "), "name": "Procurement" }),
        ),
    )
    .await;
}

/// The list is read after its columns and its filters are written, so the
/// answer carries both. Filters are written last: a read between the two
/// answered no filters, and no other test reads a create's own answer for them.
#[tokio::test]
async fn a_list_created_answers_and_audits_past_a_read_fault() {
    const KEY: &str = "list-fault";

    let (app, token) = staged().await;

    let created = faulted(
        &app,
        Faulted {
            table: "rad_lists",
            predicate: format!("r.list_key = '{KEY}'"),
            status: StatusCode::CREATED,
            answered: ("/data/columns/0/columnKey", json!("document_number")),
            event: "RadList.Created",
        },
        app.post(
            "/api/v1/rad/lists",
            Some(&token),
            json!({
                "listKey": KEY,
                "title": "Purchase requisitions",
                "columns": [
                    {"columnKey": "document_number", "label": "Number", "dataType": "STRING"}
                ],
                "filters": [
                    {"filterKey": "status", "label": "Status", "filterType": "ENUM"}
                ],
            }),
        ),
    )
    .await;

    assert_eq!(
        created.body.pointer("/data/filters/0/filterKey"),
        Some(&json!("status")),
        "the list was read back before its filters were written: {}",
        created.body
    );
}

#[tokio::test]
async fn a_delegation_opened_answers_and_audits_past_a_read_fault() {
    const REASON: &str = "Faulted annual leave";

    let (app, token) = staged().await;
    let delegate = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "delegate.fault",
        "delegate.fault@example.test",
        common::ADMIN_PASSWORD,
        &[],
    )
    .await;

    faulted(
        &app,
        Faulted {
            table: "delegations",
            predicate: format!("r.reason = '{REASON}'"),
            status: StatusCode::CREATED,
            answered: ("/data/delegateUserId", json!(delegate)),
            event: "Identity.DelegationOpened",
        },
        app.post(
            "/api/v1/identity/delegations",
            Some(&token),
            json!({
                "delegateUserId": delegate,
                "startsAt": "2100-01-01T00:00:00Z",
                "endsAt": "2100-02-01T00:00:00Z",
                "reason": REASON,
            }),
        ),
    )
    .await;
}

/// A user holding `role`: the user's id and token.
async fn holder(app: &TestApp, role: Uuid, username: &str) -> (Uuid, String) {
    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;
    (id, app.sign_in(username, common::ADMIN_PASSWORD).await)
}

/// A submitted document's open task, offered to a role of its own: the task
/// and the role.
async fn offered_task(app: &TestApp, token: &str, key: &str) -> (Uuid, Uuid) {
    let role_code = key.to_uppercase().replace('_', "-");
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        &role_code,
        &[
            "workflow:task:read",
            "workflow:task:execute",
            "workflow:instance:read",
            "document:read",
        ],
    )
    .await;

    let workflow = created(
        app,
        token,
        "/api/v1/workflow/definitions",
        json!({
            "workflowKey": key,
            "name": "Standard approval",
            "definition": {
                "workflowKey": key,
                "version": "1.0.0",
                "name": "Standard approval",
                "initialState": "APPROVAL",
                "states": [
                    { "code": "APPROVAL", "name": "Approval",
                      "mapsToDocumentStatus": "PENDING_APPROVAL",
                      "task": { "taskDefinitionKey": "approval", "taskName": "Approve the request",
                                "assignment": { "assigneeType": "ROLE", "roleCode": role_code } } },
                    { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
                      "isFinal": true }
                ],
                "transitions": [
                    { "from": "APPROVAL", "to": "COMPLETED", "action": "APPROVE",
                      "allowedBy": format!("ROLE:{role_code}") }
                ]
            },
        }),
    )
    .await;
    let published = app
        .post(
            &format!("/api/v1/workflow/definitions/{workflow}/publication"),
            Some(token),
            json!({}),
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.body);

    let form = form(app, token, key).await;
    let form_published = app
        .post(
            &format!("/api/v1/rad/forms/{form}/publish"),
            Some(token),
            json!({}),
        )
        .await;
    assert_eq!(
        form_published.status,
        StatusCode::OK,
        "{}",
        form_published.body
    );

    let type_code = key.to_uppercase();
    let type_id = created(
        app,
        token,
        "/api/v1/document-types",
        json!({
            "typeCode": type_code,
            "name": type_code,
            "formId": form,
            "workflows": [{ "workflowDefinitionId": workflow }],
        }),
    )
    .await;
    let rule = app
        .put(
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(token),
            json!({ "ruleTemplate": format!("{type_code}-{{year}}-{{sequence}}"), "sequenceScope": "YEAR" }),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "{}", rule.body);

    let document = created(
        app,
        token,
        "/api/v1/documents",
        json!({ "documentTypeId": type_id, "title": "Two standing desks",
                "formData": { "quantity": 2 } }),
    )
    .await;
    let submitted = app
        .send(
            Method::POST,
            &format!("/api/v1/documents/{document}/submission"),
            Some(token),
            None,
        )
        .await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);

    let task = sqlx::query_scalar(
        "SELECT id FROM workflow_tasks WHERE document_id = $1 AND status = 'CREATED'",
    )
    .bind(document)
    .fetch_one(&app.pool)
    .await
    .expect("the submitted document's open task");

    (task, role)
}

/// A task is never deleted, so nothing races a task action: the fault is the
/// proof that each reads back before its commit.
#[tokio::test]
async fn a_task_claimed_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let (task, role) = offered_task(&app, &token, "claim_fault").await;
    let (claimant, claimant_token) = holder(&app, role, "claim.fault").await;

    faulted(
        &app,
        Faulted {
            table: "workflow_tasks",
            predicate: format!("r.id = '{task}' AND r.assignee_user_id = '{claimant}'"),
            status: StatusCode::OK,
            answered: ("/data/assigneeUserId", json!(claimant)),
            event: "Workflow.TaskClaimed",
        },
        app.post(
            &format!("/api/v1/workflow/tasks/{task}/claim"),
            Some(&claimant_token),
            json!({}),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_task_delegated_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let (task, role) = offered_task(&app, &token, "delegate_fault").await;
    let (_, holder_token) = holder(&app, role, "holder.fault").await;
    let (delegate, _) = holder(&app, role, "delegate.task.fault").await;

    let claimed = app
        .post(
            &format!("/api/v1/workflow/tasks/{task}/claim"),
            Some(&holder_token),
            json!({}),
        )
        .await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);

    faulted(
        &app,
        Faulted {
            table: "workflow_tasks",
            predicate: format!("r.id = '{task}' AND r.assignee_user_id = '{delegate}'"),
            status: StatusCode::OK,
            answered: ("/data/assigneeUserId", json!(delegate)),
            event: "Workflow.TaskDelegated",
        },
        app.post(
            &format!("/api/v1/workflow/tasks/{task}/delegation"),
            Some(&holder_token),
            json!({ "delegateUserId": delegate, "comment": "Away from tomorrow" }),
        ),
    )
    .await;
}

#[tokio::test]
async fn a_task_reassigned_answers_and_audits_past_a_read_fault() {
    let (app, token) = staged().await;
    let (task, role) = offered_task(&app, &token, "reassign_fault").await;
    let (target, _) = holder(&app, role, "reassign.fault").await;

    faulted(
        &app,
        Faulted {
            table: "workflow_tasks",
            predicate: format!("r.id = '{task}' AND r.assignee_user_id = '{target}'"),
            status: StatusCode::OK,
            answered: ("/data/assigneeUserId", json!(target)),
            event: "Workflow.TaskReassigned",
        },
        app.post(
            &format!("/api/v1/workflow/tasks/{task}/reassign"),
            Some(&token),
            json!({ "userId": target }),
        ),
    )
    .await;
}

/// **The fault the tests above stand on fires on a plain read after the
/// commit, and not on a read inside the writing transaction.** A fault that
/// never matched would turn each of them green against the code it is for;
/// one that fired inside the transaction would turn them red against the fix.
/// This drives it directly, both ways.
#[tokio::test]
async fn the_read_fault_fires_on_a_pool_read_and_not_on_a_transactional_one() {
    const READ: &str = "SELECT label FROM rad_menus WHERE id = $1 AND deleted_at IS NULL";
    const FAULTED: &str = "Faulted after its commit";

    let (app, token) = staged().await;
    let id = created(
        &app,
        &token,
        "/api/v1/rad/menus",
        json!({ "menuKey": "menu-fault-self-test", "label": "Documents", "routePath": "/documents" }),
    )
    .await;

    let fault = ReadFault::arm(&app, "rad_menus", &format!("r.label = '{FAULTED}'")).await;

    // A row the predicate does not match is read on the pool as ever.
    let unmatched: String = sqlx::query_scalar(READ)
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("a plain read of a row the fault does not match");
    assert_eq!(unmatched, "Documents");

    // The write, and its read back before the commit.
    let mut transaction = app.pool.begin().await.expect("begin");
    sqlx::query("UPDATE rad_menus SET label = $2 WHERE id = $1")
        .bind(id)
        .bind(FAULTED)
        .execute(&mut *transaction)
        .await
        .expect("the write");
    let inside: String = sqlx::query_scalar(READ)
        .bind(id)
        .fetch_one(&mut *transaction)
        .await
        .expect("a read inside the writing transaction was faulted");
    assert_eq!(inside, FAULTED);
    transaction.commit().await.expect("commit");

    // The same read on the pool, after the commit.
    let after = sqlx::query_scalar::<_, String>(READ)
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect_err("a plain read after the commit was not faulted");
    assert!(
        after.to_string().contains(READ_FAULT),
        "faulted for another reason: {after}"
    );

    fault.disarm(&app).await;
    let disarmed: String = sqlx::query_scalar(READ)
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("a read once disarmed");
    assert_eq!(disarmed, FAULTED);
}
