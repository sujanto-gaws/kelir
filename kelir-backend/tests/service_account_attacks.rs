//! **What an API token is refused when somebody works at it** (FR-AUTH-009,
//! [#1143](https://github.com/sujanto-gaws/kelir/issues/1143); ADR-0054): the
//! independent campaign of trace T's criterion 10.
//!
//! `service_accounts.rs` and `api_token_walk.rs` hold the build's own claims.
//! This file holds what they leave open: the instant of expiry and whose clock
//! says so, a withdrawal that commits while a token is being issued, a token
//! that edits the role it draws on, what one tenant can name or see of
//! another's, and a token whose account or tenant goes away and comes back.
//!
//! # Seen to fail under mutation
//!
//! Each mutation was made alone in a copy of the backend, this file run, and
//! the mutation reverted. **Seen red, 2026-12-17**, in Rust 1.89. The binary
//! holds 7 tests. Those marked + left every test of `service_accounts.rs`
//! green.
//!
//! | Mutation | Reddened |
//! |---|---|
//! | `expires_at < now()` +; or judged by `clock_timestamp()` + | `a_token_is_expired_from_its_exact_instant_by_the_databases_clock` |
//! | a deleted grant still granting +; or the account's `status` not read | `a_token_issued_while_its_account_is_withdrawn_is_worth_nothing_after` |
//! | whether it was revoked judged by a read before the `UPDATE` + | `two_revokes_at_once_revoke_it_once_and_are_audited_once` |
//! | the scope dropped from the token's query; or the two objects' audit values shown to `identity:user:read` + | `a_token_that_gives_its_own_role_the_family_cannot_use_it` |
//! | `check_references` dropped from the create +; or the update +; or a refusal audited under the system tenant +; or accounts listed whatever their tenant + | `one_tenants_accounts_and_tokens_name_and_show_nothing_of_anothers` |
//! | the tenant's `status` not read +; or a revoke refused while the account is disabled + | `a_token_returns_with_its_account_or_tenant_unless_it_was_revoked_meanwhile` |
//! | `PERSON` added to the author's join of the comments +, of a party's statuses + or of a record's trail + | `what_an_account_wrote_still_names_it_once_it_is_deleted` |

mod common;

use std::time::Duration;

use axum::http::Method;
use serde_json::{json, Value};
use uuid::Uuid;

use common::{fixtures, TestApp, ADMIN_PASSWORD, ADMIN_USERNAME};
use fixtures::SYSTEM_TENANT_ID;
use kelir_backend::modules::auth::token::hash_refresh_token;
use kelir_backend::modules::identity::repository::list_permissions;
use kelir_backend::modules::identity::service_account_repository::find_presented_token;

const ACCOUNTS: &str = "/api/v1/identity/service-accounts";
const ROLES: &str = "/api/v1/identity/roles";
const USERS: &str = "/api/v1/identity/users";
const AUDIT: &str = "/api/v1/audit";
const READ_ROLES: &str = "identity:role:read";
const FAMILY: &str = "identity:service-account:";

const GET: Method = Method::GET;
const POST: Method = Method::POST;
const PUT: Method = Method::PUT;
const DELETE: Method = Method::DELETE;

/// Sends a request, `null` for no body, requires the status and answers the
/// body's `data`.
async fn must(app: &TestApp, by: &str, how: Method, uri: &str, body: Value, code: u16) -> Value {
    let name = format!("{how} {uri} {body}");
    let body = (!body.is_null()).then_some(body);
    let response = app.send(how, uri, Some(by), body).await;
    assert_eq!(response.status.as_u16(), code, "{name}: {}", response.body);
    response.body["data"].clone()
}

async fn status(app: &TestApp, uri: &str, token: &str) -> u16 {
    app.get(uri, Some(token)).await.status.as_u16()
}

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

async fn account(app: &TestApp, by: &str, username: &str, roles: &[Uuid]) -> Uuid {
    let body = json!({ "username": username, "displayName": "Pipeline", "roleIds": roles });
    id_of(&must(app, by, POST, ACCOUNTS, body, 201).await)
}

fn tokens_of(account: Uuid) -> String {
    format!("{ACCOUNTS}/{account}/tokens")
}

fn asks(codes: &[&str]) -> Value {
    json!({ "name": "deploy", "permissionCodes": codes, "expiresInDays": 1 })
}

async fn token(app: &TestApp, by: &str, account: Uuid, codes: &[&str]) -> (Uuid, String) {
    let issued = must(app, by, POST, &tokens_of(account), asks(codes), 201).await;
    let secret = issued["secret"].as_str().expect("a secret").to_owned();
    (id_of(&issued), secret)
}

/// A role that may read roles, an account holding it, and its live token.
async fn ready(app: &TestApp, admin: &str) -> (Uuid, Uuid, (Uuid, String)) {
    let codes = [READ_ROLES];
    let role =
        fixtures::create_role_with_permissions(&app.pool, SYSTEM_TENANT_ID, "SA-READS", &codes)
            .await;
    let id = account(app, admin, "ci.target", &[role]).await;
    let issued = token(app, admin, id, &codes).await;
    (role, id, issued)
}

async fn multi_tenant() -> (TestApp, String) {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let admin = app
        .sign_in_to("SYSTEM", ADMIN_USERNAME, ADMIN_PASSWORD)
        .await;
    (app, admin)
}

/// Another tenant, a role of it that manages service accounts and reads roles
/// and the audit trail, and its administrator's access token.
async fn other_tenant(app: &TestApp) -> (Uuid, Uuid, String) {
    let tenant = fixtures::create_tenant(&app.pool, "OTHER", "Other").await;
    let mut codes = [
        "create",
        "read",
        "update",
        "delete",
        "issue-token",
        "revoke-token",
    ]
    .map(|action| format!("{FAMILY}{action}"))
    .to_vec();
    codes.extend([READ_ROLES, "audit:read"].map(str::to_owned));
    let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
    let role = fixtures::create_role_with_permissions(&app.pool, tenant, "THEIRS", &codes).await;
    let (name, email) = ("other.admin", "other.admin@example.test");
    fixtures::create_user(&app.pool, tenant, name, email, ADMIN_PASSWORD, &[role]).await;
    let admin = app.sign_in_to("OTHER", name, ADMIN_PASSWORD).await;
    (tenant, role, admin)
}

/// **Both reads share one transaction, so `now()` is one instant**, and the
/// expiry can be put exactly on it. Only the database's clock stands still
/// there, so a process clock would call the second token expired.
#[tokio::test]
async fn a_token_is_expired_from_its_exact_instant_by_the_databases_clock() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let (_, _, (token_id, secret)) = ready(&app, &admin).await;
    let digest = hash_refresh_token(&secret);

    let mut transaction = app.pool.begin().await.expect("a transaction");
    for (microseconds, refusal) in [
        (-1.0, Some("the API token has expired")),
        (0.0, Some("the API token has expired")),
        (1.0, None),
    ] {
        sqlx::query(
            "UPDATE api_tokens SET expires_at = now() + $2 * interval '1 microsecond' \
             WHERE id = $1",
        )
        .bind(token_id)
        .bind(microseconds)
        .execute(&mut *transaction)
        .await
        .expect("move the expiry");
        let found = find_presented_token(&mut *transaction, &digest)
            .await
            .expect("the lookup")
            .expect("the token");
        assert_eq!(found.refusal(), refusal, "{microseconds} microseconds");
    }
}

/// The issue takes no lock on the account, so it can read what a withdrawal
/// is about to commit away and store a token after it. What makes that safe is
/// that every request reads again.
#[tokio::test]
async fn a_token_issued_while_its_account_is_withdrawn_is_worth_nothing_after() {
    let (app, admin) = multi_tenant().await;
    let (_, id, _) = ready(&app, &admin).await;

    for (withdraw, restore, then) in [
        (
            "UPDATE user_roles SET deleted_at = now() WHERE user_id = $1",
            "UPDATE user_roles SET deleted_at = NULL WHERE user_id = $1",
            403,
        ),
        (
            "UPDATE users SET status = 'INACTIVE' WHERE id = $1",
            "UPDATE users SET status = 'ACTIVE' WHERE id = $1",
            401,
        ),
        (
            "UPDATE users SET status = 'INACTIVE', deleted_at = now() WHERE id = $1",
            "UPDATE users SET status = 'ACTIVE', deleted_at = NULL WHERE id = $1",
            401,
        ),
    ] {
        let mut withdrawal = app.pool.begin().await.expect("a transaction");
        sqlx::query(withdraw)
            .bind(id)
            .execute(&mut *withdrawal)
            .await
            .expect("withdraw");
        let issue = token(&app, &admin, id, &[READ_ROLES]);
        let (_, secret) = tokio::time::timeout(Duration::from_secs(20), issue)
            .await
            .expect("the issue does not wait for the withdrawal");
        assert_eq!(status(&app, ROLES, &secret).await, 200, "{withdraw}");

        withdrawal.commit().await.expect("commit");
        assert_eq!(status(&app, ROLES, &secret).await, then, "{withdraw}");

        sqlx::query(restore)
            .bind(id)
            .execute(&app.pool)
            .await
            .expect("restore");
    }
}

/// Two revokes held at the token's row and let go together.
#[tokio::test]
async fn two_revokes_at_once_revoke_it_once_and_are_audited_once() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let (_, id, (token_id, _)) = ready(&app, &admin).await;
    let uri = format!("{}/{token_id}/revoke", tokens_of(id));

    let mut holder = app.pool.begin().await.expect("a transaction");
    sqlx::query("SELECT 1 FROM api_tokens WHERE id = $1 FOR UPDATE")
        .bind(token_id)
        .execute(&mut *holder)
        .await
        .expect("hold the row");
    let release = async {
        let waiting = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
                       AND wait_event_type = 'Lock' AND query LIKE '%UPDATE api_tokens%'";
        for _ in 0..200 {
            let count: i64 = sqlx::query_scalar(waiting)
                .fetch_one(&app.pool)
                .await
                .expect("read the waits");
            if count == 2 {
                return holder.commit().await.expect("let go");
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("two revokes never waited on the row");
    };
    let (first, second, ()) = tokio::join!(
        must(&app, &admin, POST, &uri, Value::Null, 200),
        must(&app, &admin, POST, &uri, Value::Null, 200),
        release
    );

    assert!(first["revokedAt"].is_string());
    assert_eq!(first, second, "the later one answers it as it stands");
    let query = "SELECT count(*) FROM audit_events \
                 WHERE object_id = $1 AND event_type = 'ApiToken.Revoked'";
    let rows: i64 = sqlx::query_scalar(query)
        .bind(token_id)
        .fetch_one(&app.pool)
        .await
        .expect("count");
    assert_eq!(rows, 1);
}

/// **The widest scope there is, on a role the token itself may edit.** It puts
/// the family on that role, which an administrator may do, and still cannot
/// use it: neither its own routes nor the values of their audit rows.
#[tokio::test]
async fn a_token_that_gives_its_own_role_the_family_cannot_use_it() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let catalogue = list_permissions(&app.pool).await.expect("the catalogue");
    let codes: Vec<&str> = catalogue
        .iter()
        .map(|permission| permission.permission_code.as_str())
        .filter(|code| !code.starts_with(FAMILY))
        .collect();
    let role =
        fixtures::create_role_with_permissions(&app.pool, SYSTEM_TENANT_ID, "SA-WIDE", &codes)
            .await;
    let id = account(&app, &admin, "ci.wide", &[role]).await;
    let (token_id, secret) = token(&app, &admin, id, &codes).await;

    let all: Vec<Uuid> = catalogue.iter().map(|permission| permission.id).collect();
    let uri = format!("{ROLES}/{role}");
    must(
        &app,
        &secret,
        PUT,
        &uri,
        json!({ "permissionIds": all }),
        200,
    )
    .await;
    // The control: the role does hold the family now, for whoever else has it.
    let query = "SELECT count(*) FROM role_permissions rp JOIN permissions p \
                 ON p.id = rp.permission_id WHERE rp.role_id = $1 AND rp.deleted_at IS NULL \
                 AND p.permission_code LIKE 'identity:service-account:%'";
    let held: i64 = sqlx::query_scalar(query)
        .bind(role)
        .fetch_one(&app.pool)
        .await
        .expect("count");
    assert_eq!(held, 6);
    // Nor do the user routes reach the account, to give it another role. A
    // token is refused `roleIds` there before anything is looked up (#1222),
    // and an edit a token may make finds no user under the account's id.
    let roles = json!({ "roleIds": [fixtures::ADMIN_ROLE_ID] });
    let user = format!("{USERS}/{id}");
    must(&app, &secret, PUT, &user, roles.clone(), 403).await;
    must(&app, &admin, PUT, &user, roles.clone(), 404).await;
    let rename = json!({ "displayName": "Reached" });
    must(&app, &secret, PUT, &user, rename, 404).await;

    let one = format!("{ACCOUNTS}/{id}");
    let another = json!({ "username": "ci.successor", "displayName": "S" });
    for (how, uri, body) in [
        (GET, ACCOUNTS.to_owned(), Value::Null),
        (POST, ACCOUNTS.to_owned(), another),
        (GET, one.clone(), Value::Null),
        (PUT, one.clone(), roles),
        (DELETE, one, Value::Null),
        (GET, tokens_of(id), Value::Null),
        (POST, tokens_of(id), asks(&[READ_ROLES])),
        (
            POST,
            format!("{}/{token_id}/revoke", tokens_of(id)),
            Value::Null,
        ),
    ] {
        must(&app, &secret, how, &uri, body, 403).await;
    }

    for (by, withheld) in [(&secret, true), (&admin, false)] {
        for object in ["API_TOKEN", "SERVICE_ACCOUNT"] {
            let uri = format!("{AUDIT}?objectType={object}");
            let rows = must(&app, by, GET, &uri, Value::Null, 200).await;
            assert_eq!(rows[0]["valuesWithheld"], withheld, "{object}: {rows}");
            assert_eq!(rows[0]["newValue"].is_null(), withheld, "{object}: {rows}");
        }
    }
}

#[tokio::test]
async fn one_tenants_accounts_and_tokens_name_and_show_nothing_of_anothers() {
    let (app, admin) = multi_tenant().await;
    let (my_role, mine, (_, my_secret)) = ready(&app, &admin).await;
    let (_, their_role, their_admin) = other_tenant(&app).await;
    let department = json!({ "departmentId": "OPS", "name": "Operations" });
    let uri = "/api/v1/organization/departments";
    let my_department = id_of(&must(&app, &admin, POST, uri, department, 201).await);

    let theirs = account(&app, &their_admin, "ci.theirs", &[their_role]).await;
    let (_, their_secret) = token(&app, &their_admin, theirs, &[READ_ROLES]).await;

    // An account is given no role and no department of another tenant.
    let one = format!("{ACCOUNTS}/{theirs}");
    for (field, value, at) in [
        ("roleIds", json!([their_role, my_role]), "roleIds.1"),
        ("departmentId", json!(my_department), "departmentId"),
    ] {
        let mut made = json!({ "username": "ci.crossed", "displayName": "C" });
        made[field] = value.clone();
        let made = app.post(ACCOUNTS, Some(&their_admin), made).await;
        made.assert_refused_at(at, "NOT_FOUND");
        let mut change = json!({});
        change[field] = value;
        let changed = app.put(&one, Some(&their_admin), change).await;
        changed.assert_refused_at(at, "NOT_FOUND");
    }

    // Each lists its own, and each token reads its own tenant's roles.
    for (by, id) in [(&admin, mine), (&their_admin, theirs)] {
        let listed = must(&app, by, GET, ACCOUNTS, Value::Null, 200).await;
        let ids: Vec<Uuid> = listed
            .as_array()
            .expect("a list")
            .iter()
            .map(id_of)
            .collect();
        assert_eq!(ids, [id]);
    }
    for (by, own, other) in [
        (&my_secret, my_role, their_role),
        (&their_secret, their_role, my_role),
    ] {
        assert_eq!(status(&app, &format!("{ROLES}/{own}"), by).await, 200);
        assert_eq!(status(&app, &format!("{ROLES}/{other}"), by).await, 404);
    }

    // A refusal is in the trail of the token's tenant and of no other.
    must(
        &app,
        &their_admin,
        PUT,
        &one,
        json!({ "status": "INACTIVE" }),
        200,
    )
    .await;
    assert_eq!(status(&app, ROLES, &their_secret).await, 401);
    let uri = format!("{AUDIT}?eventType=Security.ApiTokenRefused");
    for (by, rows) in [(&admin, 0), (&their_admin, 1)] {
        let seen = must(&app, by, GET, &uri, Value::Null, 200).await;
        assert_eq!(seen.as_array().expect("a list").len(), rows, "{seen}");
    }
}

/// What comes back with the account or the tenant is what was not itself
/// withdrawn, and an account made again under the name takes nothing over.
#[tokio::test]
async fn a_token_returns_with_its_account_or_tenant_unless_it_was_revoked_meanwhile() {
    let (app, admin) = multi_tenant().await;
    let (tenant, role, theirs) = other_tenant(&app).await;
    let id = account(&app, &theirs, "ci.replay", &[role]).await;
    let (_, kept) = token(&app, &theirs, id, &[READ_ROLES]).await;
    let (revoked_id, revoked) = token(&app, &theirs, id, &[READ_ROLES]).await;
    let one = format!("{ACCOUNTS}/{id}");
    let set = |status: &str| json!({ "status": status });

    must(&app, &theirs, PUT, &one, set("INACTIVE"), 200).await;
    assert_eq!(status(&app, ROLES, &kept).await, 401);
    // Disabled first and revoked after, as somebody answering a leak would.
    let uri = format!("{}/{revoked_id}/revoke", tokens_of(id));
    must(&app, &theirs, POST, &uri, Value::Null, 200).await;
    must(&app, &theirs, PUT, &one, set("ACTIVE"), 200).await;
    assert_eq!(status(&app, ROLES, &kept).await, 200);
    assert_eq!(status(&app, ROLES, &revoked).await, 401);

    let uri = format!("/api/v1/organization/tenants/{tenant}");
    for (state, kept_is) in [("SUSPENDED", 401), ("INACTIVE", 401), ("ACTIVE", 200)] {
        must(&app, &admin, PUT, &uri, set(state), 200).await;
        assert_eq!(status(&app, ROLES, &kept).await, kept_is, "{state}");
    }
    assert_eq!(status(&app, ROLES, &revoked).await, 401);

    must(&app, &theirs, DELETE, &one, Value::Null, 204).await;
    let again = account(&app, &theirs, "ci.replay", &[role]).await;
    assert_ne!(again, id);
    assert_eq!(status(&app, ROLES, &kept).await, 401);
    let listed = must(&app, &theirs, GET, &tokens_of(again), Value::Null, 200).await;
    assert_eq!(listed, json!([]));
}

/// The reads that name an author are not among those that mean people.
#[tokio::test]
async fn what_an_account_wrote_still_names_it_once_it_is_deleted() {
    const CODES: [&str; 5] = [
        "master-data:party:create",
        "document:create",
        "document:read",
        "comment:create",
        "comment:read",
    ];

    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let role =
        fixtures::create_role_with_permissions(&app.pool, SYSTEM_TENANT_ID, "SA-WRITES", &CODES)
            .await;
    let id = account(&app, &admin, "ci.author", &[role]).await;
    let (_, secret) = token(&app, &admin, id, &CODES).await;
    let make = async |by: &str, uri: &str, body: Value, code: u16| {
        id_of(&must(&app, by, POST, uri, body, code).await)
    };

    let party = json!({ "partyId": "P-1", "partyTypeId": "PARTY_GROUP", "partyGroup": { "groupName": "Made" } });
    let party = make(&secret, "/api/v1/master-data/parties", party, 201).await;
    let kind = json!({ "typeCode": "MEMO", "name": "Memo" });
    let kind = make(&admin, "/api/v1/document-types", kind, 201).await;
    let draft = json!({ "documentTypeId": kind, "title": "Memo" });
    let document = make(&secret, "/api/v1/documents", draft, 201).await;
    let comments = format!("/api/v1/documents/{document}/comments");
    make(&secret, &comments, json!({ "body": "Built" }), 200).await;

    let one = format!("{ACCOUNTS}/{id}");
    must(&app, &admin, DELETE, &one, Value::Null, 204).await;

    let party = format!("/api/v1/master-data/parties/{party}");
    for (uri, at) in [
        (comments, "/0/authorUsername"),
        (format!("{party}/audit"), "/0/actorUsername"),
        (party, "/statuses/0/changedByUserLogin"),
    ] {
        let read = must(&app, &admin, GET, &uri, Value::Null, 200).await;
        assert_eq!(read.pointer(at), Some(&json!("ci.author")), "{at}: {read}");
    }
}
