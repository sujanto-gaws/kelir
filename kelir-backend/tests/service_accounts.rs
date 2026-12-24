//! **Service accounts and their API tokens** (FR-AUTH-009,
//! [#1143](https://github.com/sujanto-gaws/kelir/issues/1143); ADR-0054).
//!
//! What a token is refused for on every route is `api_token_walk.rs`. This file
//! holds the rest of ADR-0054 §5: the scope, the issue, the account as
//! something that is not a person, the rate limit and the secret.
//!
//! # Seen to fail under mutation
//!
//! Each mutation was made alone in a copy of the backend, this file run, and
//! the mutation reverted. **Seen red, 2026-12-17**, in Rust 1.89. The binary
//! holds 21 tests. `;` separates mutations, each of which reddened the tests
//! beside it.
//!
//! | Mutation | Reddened |
//! |---|---|
//! | the scope dropped from the presented token's query; or the account's grants; or a grant's dates; or a deleted role; or a deleted permission | `a_token_does_what_its_scope_and_its_accounts_roles_both_grant_at_the_request` |
//! | the account's grants not checked at the issue; or the issuer's; or the family grantable; or no maximum life | `a_token_is_refused_without_an_expiry_in_range_or_with_a_scope_either_side_lacks` |
//! | the issuer's status not read; or the right to issue taken from the access token | `an_issuer_who_has_lost_the_right_cannot_issue_on_an_access_token_that_still_says_so` |
//! | a revoked token live | `a_token_is_rotated_with_both_live_and_the_old_one_stops_when_it_is_revoked`, `refused_tokens_block_every_api_token_of_their_address_and_nobodys_sign_in` |
//! | a second revoke audited | `a_token_is_rotated_with_both_live_and_the_old_one_stops_when_it_is_revoked` |
//! | `find_token` without its account | `a_persons_id_and_another_tenants_account_are_both_404_on_every_route` |
//! | the account's `deleted_at` not read | `an_account_or_a_tenant_with_only_its_deleted_at_set_has_its_token_refused` |
//! | a refusal not counted; or a block not read; or one bucket with the sign-in's | `refused_tokens_block_every_api_token_of_their_address_and_nobodys_sign_in`, `a_stale_api_token_on_the_password_route_does_not_block_a_sign_in` |
//! | a live token forgives a refusal | `refused_tokens_block_every_api_token_of_their_address_and_nobodys_sign_in` |
//! | the password route meters an API token; or meters nobody | `a_stale_api_token_on_the_password_route_does_not_block_a_sign_in` |
//! | a failed lookup counted; or answered 401 | `a_lookup_that_fails_is_a_500_and_neither_a_pass_nor_a_401` |
//! | the prefix and the secret matched in any case | `a_secret_is_matched_exactly_and_takes_no_other_credential_with_it` |
//! | a refused token not audited | `a_refusal_is_audited_under_the_account_and_no_row_or_later_answer_holds_the_secret`, `a_token_is_rotated_with_both_live_and_the_old_one_stops_when_it_is_revoked` |
//! | the secret stored as the token's name | `a_refusal_is_audited_under_the_account_and_no_row_or_later_answer_holds_the_secret`, `a_token_is_refused_without_an_expiry_in_range_or_with_a_scope_either_side_lacks` |
//! | `require_person` admits everybody | `a_service_account_cannot_sign_in_refresh_or_reset_even_with_a_known_password`, `a_service_account_holding_a_role_is_neither_told_of_its_tasks_nor_offered_them`, `a_token_that_may_update_users_cannot_set_a_persons_password` |
//! | `set_password` without `require_person` | `a_token_that_may_update_users_cannot_set_a_persons_password` |
//! | `create_user` or `update_user` without its `require_person`; or one that refuses a token every create or edit | `a_token_that_may_create_or_update_users_cannot_give_a_person_a_role` |
//! | the withheld list without the family | `a_provisioned_tenants_administrator_is_created_without_the_family` |
//! | `PERSON` dropped from `find_credentials_by_username`; or `set_password_hash` | `a_service_account_cannot_sign_in_refresh_or_reset_even_with_a_known_password` |
//! | `PERSON` dropped from the email search of `list_users`; or `count_users` | `an_account_is_created_read_changed_and_deleted_and_each_is_audited_with_its_values` |
//! | `PERSON` dropped from `count_live_holders`; or either tenant `userCount` | `a_service_account_is_counted_where_a_reference_is_protected_and_not_where_people_are` |
//! | `PERSON` dropped from `holders_of_role`, `claim_deliveries`, `user_is_available`, `holds_role`, `list_for_caller` or `count_for_caller` | `a_service_account_holding_a_role_is_neither_told_of_its_tasks_nor_offered_them` |
//! | a reset that wrote no password answered as one | `a_service_account_cannot_sign_in_refresh_or_reset_even_with_a_known_password` |
//! | `notifications` inserted whatever the recipient's kind | `a_service_account_is_not_told_what_was_decided_about_its_document` |
//! | `PERSON` dropped from `active_delegate_of`; or the kind not read in `assignment::direct` | `a_rule_that_resolves_to_a_service_account_assigns_it_no_task` |
//! | `PERSON` dropped from either user edge of the inbox's waiting clause | `a_task_only_a_service_account_could_decide_is_not_waiting_for_anybody` |
//!
//! **Five survive alone, and each stands behind another check.** `PERSON` in
//! `find_credentials_by_id`, `lock_password_hash_for_session` and
//! `find_user_email` runs after `find_credentials_by_username` has refused, in
//! `is_visible_to` before a read that filters as the list does, and the account
//! in `repo::revoke_token` before `find_token`, whose 404 rolls it back. With
//! `is_visible_to` and `list_for_caller` both dropped,
//! `a_service_account_holding_a_role_is_neither_told_of_its_tasks_nor_offered_them`
//! reddens.

mod common;

use std::net::SocketAddr;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use common::{fixtures, TestApp, TestResponse, ADMIN_PASSWORD, ADMIN_USERNAME};
use fixtures::SYSTEM_TENANT_ID;
use kelir_backend::modules::auth::password::hash_password;
use kelir_backend::modules::auth::token::hash_refresh_token;

const ACCOUNTS: &str = "/api/v1/identity/service-accounts";
const ROLES: &str = "/api/v1/identity/roles";
const USERS: &str = "/api/v1/identity/users";
const WINDOWS: &str = "/api/v1/identity/delegations";
const LOGIN: &str = "/api/v1/auth/login";
const CHANGE_PASSWORD: &str = "/api/v1/auth/change-password";
const READ_ROLES: &str = "identity:role:read";
const ISSUE: &str = "identity:service-account:issue-token";

const GET: Method = Method::GET;
const POST: Method = Method::POST;
const PUT: Method = Method::PUT;
const DELETE: Method = Method::DELETE;

const OK: u16 = 200;
const CREATED: u16 = 201;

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

async fn total(app: &TestApp, uri: &str, token: &str) -> i64 {
    let listed = app.get(uri, Some(token)).await;
    let rows = listed.data().as_array().expect("a list").len();
    let total = listed.body["meta"]["total"].as_i64().expect("a total");
    assert_eq!(total, rows as i64, "one page: {}", listed.body);
    total
}

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

async fn role(app: &TestApp, code: &str, permissions: &[&str]) -> Uuid {
    fixtures::create_role_with_permissions(&app.pool, SYSTEM_TENANT_ID, code, permissions).await
}

async fn person(app: &TestApp, tenant: Uuid, name: &str, roles: &[Uuid]) -> Uuid {
    let email = format!("{name}@example.test");
    fixtures::create_user(&app.pool, tenant, name, &email, ADMIN_PASSWORD, roles).await
}

async fn account(app: &TestApp, admin: &str, username: &str, roles: &[Uuid]) -> Uuid {
    let body = json!({ "username": username, "displayName": "Pipeline", "roleIds": roles });
    id_of(&must(app, admin, POST, ACCOUNTS, body, CREATED).await)
}

fn tokens_of(account: Uuid) -> String {
    format!("{ACCOUNTS}/{account}/tokens")
}

fn asks(codes: &[&str]) -> Value {
    json!({ "name": "deploy", "permissionCodes": codes, "expiresInDays": 1 })
}

/// A new token of the account: its id and its secret.
async fn token(app: &TestApp, admin: &str, account: Uuid, codes: &[&str]) -> (Uuid, String) {
    let issued = must(app, admin, POST, &tokens_of(account), asks(codes), CREATED).await;
    let secret = issued["secret"].as_str().expect("a secret").to_owned();
    (id_of(&issued), secret)
}

/// A running application, its administrator, and an account `name` with a live
/// token to read roles.
async fn ready(name: &str) -> (TestApp, String, Uuid, (Uuid, String)) {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let held = role(&app, "SA-HELD", &[READ_ROLES]).await;
    let id = account(&app, &admin, name, &[held]).await;
    let issued = token(&app, &admin, id, &[READ_ROLES]).await;
    (app, admin, id, issued)
}

async fn sql(app: &TestApp, statement: &str, id: Uuid) {
    let done = sqlx::query(statement).bind(id).execute(&app.pool).await;
    let changed = done.expect("the statement runs").rows_affected();
    assert!(changed > 0, "changed nothing: {statement}");
}

async fn one<T>(app: &TestApp, query: &str, id: Uuid) -> T
where
    T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    let read = sqlx::query_scalar(query)
        .bind(id)
        .fetch_one(&app.pool)
        .await;
    read.unwrap_or_else(|error| panic!("{query}: {error}"))
}

/// Event, actor, old value and new value.
type AuditRow = (String, Option<Uuid>, Option<Value>, Option<Value>);

/// The audit rows of an object, oldest first.
async fn trail(app: &TestApp, object: Uuid) -> Vec<AuditRow> {
    sqlx::query_as(
        "SELECT event_type, actor_user_id, old_value_json, new_value_json FROM audit_events \
         WHERE object_id = $1 ORDER BY created_at, id",
    )
    .bind(object)
    .fetch_all(&app.pool)
    .await
    .expect("read the trail")
}

fn events(rows: &[AuditRow]) -> Vec<&str> {
    rows.iter().map(|row| row.0.as_str()).collect()
}

// ---------------------------------------------------------------------------
// The routes
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_account_is_created_read_changed_and_deleted_and_each_is_audited_with_its_values() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let reader = role(&app, "SA-READER", &[READ_ROLES]).await;
    let id = account(&app, &admin, "ci.staging", &[reader]).await;
    let uri = format!("{ACCOUNTS}/{id}");

    let read = must(&app, &admin, GET, &uri, Value::Null, OK).await;
    assert_eq!(read["username"], "ci.staging");
    assert_eq!(read["status"], "ACTIVE");
    assert_eq!(read["roles"][0]["roleCode"], "SA-READER");
    assert!(read.get("email").is_none() && read.get("passwordHash").is_none());

    let search = format!("{ACCOUNTS}?search=STAGING&status=ACTIVE");
    assert_eq!(total(&app, &search, &admin).await, 1);
    // The generated address is not searched: the list does not show it.
    let search = format!("{ACCOUNTS}?search=invalid");
    assert_eq!(total(&app, &search, &admin).await, 0);

    let change = json!({ "displayName": "Staging", "status": "INACTIVE", "roleIds": [] });
    let updated = must(&app, &admin, PUT, &uri, change, OK).await;
    assert_eq!(updated["status"], "INACTIVE");
    must(&app, &admin, DELETE, &uri, Value::Null, 204).await;
    must(&app, &admin, GET, &uri, Value::Null, 404).await;
    assert_eq!(total(&app, ACCOUNTS, &admin).await, 0);

    let rows = trail(&app, id).await;
    assert_eq!(
        events(&rows),
        [
            "ServiceAccount.Created",
            "ServiceAccount.Updated",
            "ServiceAccount.Deleted"
        ]
    );
    let value = |name, status, roles: &[Uuid]| {
        Some(
            json!({ "username": "ci.staging", "displayName": name, "status": status,
                     "departmentId": null, "roleIds": roles }),
        )
    };
    let first = value("Pipeline", "ACTIVE", &[reader]);
    let second = value("Staging", "INACTIVE", &[]);
    assert_eq!((&rows[0].2, &rows[0].3), (&None, &first));
    assert_eq!((&rows[1].2, &rows[1].3), (&first, &second));
    assert_eq!((&rows[2].2, &rows[2].3), (&second, &None));
}

#[tokio::test]
async fn a_username_is_one_actors_whichever_kind_holds_it() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;

    let taken = json!({ "username": ADMIN_USERNAME, "displayName": "Impostor" });
    must(&app, &admin, POST, ACCOUNTS, taken, 409).await;

    account(&app, &admin, "ci.first", &[]).await;
    let taken = json!({ "username": "ci.first", "email": "p@example.test", "displayName": "P",
                        "password": ADMIN_PASSWORD });
    must(&app, &admin, POST, USERS, taken, 409).await;
}

/// Every route that takes an account's id, on an id that is not one here.
#[tokio::test]
async fn a_persons_id_and_another_tenants_account_are_both_404_on_every_route() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let admin = app
        .sign_in_to("SYSTEM", ADMIN_USERNAME, ADMIN_PASSWORD)
        .await;
    let someone = person(&app, SYSTEM_TENANT_ID, "a.person", &[]).await;

    let other = fixtures::create_tenant(&app.pool, "OTHER", "Other").await;
    let codes = ["identity:service-account:create", ISSUE, READ_ROLES];
    let held = fixtures::create_role_with_permissions(&app.pool, other, "THEIRS", &codes).await;
    person(&app, other, "other.admin", &[held]).await;
    let other_admin = app.sign_in_to("OTHER", "other.admin", ADMIN_PASSWORD).await;
    let theirs = account(&app, &other_admin, "ci.theirs", &[held]).await;
    let (their_token, secret) = token(&app, &other_admin, theirs, &[READ_ROLES]).await;
    let mine = account(&app, &admin, "ci.mine", &[]).await;

    for (id, token_id) in [(someone, Uuid::now_v7()), (theirs, their_token)] {
        let uri = format!("{ACCOUNTS}/{id}");
        let disable = json!({ "status": "INACTIVE" });
        for (how, uri, body) in [
            (GET, uri.clone(), Value::Null),
            (PUT, uri.clone(), disable),
            (DELETE, uri, Value::Null),
            (GET, tokens_of(id), Value::Null),
            (POST, tokens_of(id), asks(&[READ_ROLES])),
            (
                POST,
                format!("{}/{token_id}/revoke", tokens_of(id)),
                Value::Null,
            ),
        ] {
            must(&app, &admin, how, &uri, body, 404).await;
        }
    }

    // A token is its own account's: named under another of the tenant's, it is
    // not found.
    let reads = role(&app, "SA-READS", &[READ_ROLES]).await;
    let beside = account(&app, &admin, "ci.beside", &[reads]).await;
    let (own_token, own) = token(&app, &admin, beside, &[READ_ROLES]).await;
    let uri = format!("{}/{own_token}/revoke", tokens_of(mine));
    must(&app, &admin, POST, &uri, Value::Null, 404).await;
    assert_eq!(status(&app, ROLES, &own).await, OK);

    assert_eq!(status(&app, ROLES, &secret).await, OK);
    assert_eq!(
        status(&app, &format!("{USERS}/{someone}"), &admin).await,
        OK
    );
}

#[tokio::test]
async fn a_provisioned_tenants_administrator_is_created_without_the_family() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let admin = app
        .sign_in_to("SYSTEM", ADMIN_USERNAME, ADMIN_PASSWORD)
        .await;
    let tenant = json!({ "tenantCode": "NEW", "name": "New", "administrator": {
        "username": "new.admin", "email": "new.admin@example.test", "displayName": "N",
        "password": ADMIN_PASSWORD } });
    must(
        &app,
        &admin,
        POST,
        "/api/v1/organization/tenants",
        tenant,
        CREATED,
    )
    .await;

    let theirs = app.sign_in_to("NEW", "new.admin", ADMIN_PASSWORD).await;
    assert_eq!(status(&app, USERS, &theirs).await, OK);
    assert_eq!(status(&app, ACCOUNTS, &theirs).await, 403);
}

// ---------------------------------------------------------------------------
// The issue
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_token_is_refused_without_an_expiry_in_range_or_with_a_scope_either_side_lacks() {
    const FAMILY: &str = "identity:service-account:read";
    const READ_USERS: &str = "identity:user:read";

    let app = TestApp::spawn_with(|config| config.api_token_max_life_days = 30).await;
    let admin = app.administrator_token().await;
    let held = role(&app, "SA-HELD", &[READ_ROLES, READ_USERS, FAMILY]).await;
    let id = account(&app, &admin, "ci.issue", &[held]).await;
    let uri = tokens_of(id);

    // An issuer who holds one of the account's codes.
    let issuing = role(&app, "SA-ISSUER", &[ISSUE, READ_ROLES]).await;
    person(&app, SYSTEM_TENANT_ID, "an.issuer", &[issuing]).await;
    let issuer = app.sign_in("an.issuer", ADMIN_PASSWORD).await;

    let one = vec![READ_ROLES];
    let two = vec![READ_ROLES, "identity:user:delete"];
    for (by, codes, days, path, code) in [
        (
            &admin,
            one.clone(),
            json!(null),
            "expiresInDays",
            "REQUIRED",
        ),
        (&admin, one.clone(), json!(0), "expiresInDays", "TOO_SMALL"),
        (&admin, one.clone(), json!(31), "expiresInDays", "TOO_LARGE"),
        (&admin, vec![], json!(1), "permissionCodes", "REQUIRED"),
        (
            &admin,
            two,
            json!(1),
            "permissionCodes.1",
            "NOT_HELD_BY_ACCOUNT",
        ),
        (
            &admin,
            vec!["no:such"],
            json!(1),
            "permissionCodes.0",
            "NOT_HELD_BY_ACCOUNT",
        ),
        (
            &admin,
            vec![FAMILY],
            json!(1),
            "permissionCodes.0",
            "NOT_GRANTABLE",
        ),
        (
            &issuer,
            vec![READ_USERS],
            json!(1),
            "permissionCodes.0",
            "NOT_HELD_BY_ISSUER",
        ),
    ] {
        let body = json!({ "name": "n", "permissionCodes": codes, "expiresInDays": days });
        app.post(&uri, Some(by), body)
            .await
            .assert_refused_at(path, code);
    }
    let body = json!({ "name": "n", "permissionCodes": one });
    let absent = app.post(&uri, Some(&admin), body).await;
    absent.assert_refused_at("expiresInDays", "REQUIRED");
    assert_eq!(
        total(&app, &uri, &admin).await,
        0,
        "a refused issue stored a token"
    );

    let body = json!({ "name": " n ", "permissionCodes": one, "expiresInDays": 30 });
    let issued = must(&app, &issuer, POST, &uri, body, CREATED).await;
    assert_eq!(issued["name"], "n");
    let at = |field: &str| -> DateTime<Utc> {
        issued[field]
            .as_str()
            .expect("set")
            .parse()
            .expect("a time")
    };
    assert_eq!(at("expiresAt") - at("createdAt"), TimeDelta::days(30));
}

/// D-104 lets an access token outlive its holder's rights by 15 minutes. Those
/// minutes must not buy a token that lasts for months.
#[tokio::test]
async fn an_issuer_who_has_lost_the_right_cannot_issue_on_an_access_token_that_still_says_so() {
    let (app, _, id, _) = ready("ci.live").await;
    let issuing = role(&app, "SA-ISSUER", &[ISSUE, READ_ROLES]).await;

    for (name, spoil) in [
        (
            "deactivated",
            "UPDATE users SET status = 'INACTIVE' WHERE id = $1",
        ),
        (
            "demoted",
            "UPDATE user_roles SET deleted_at = now() WHERE user_id = $1",
        ),
    ] {
        let issuer = person(&app, SYSTEM_TENANT_ID, name, &[issuing]).await;
        let by = app.sign_in(name, ADMIN_PASSWORD).await;
        must(
            &app,
            &by,
            POST,
            &tokens_of(id),
            asks(&[READ_ROLES]),
            CREATED,
        )
        .await;

        sql(&app, spoil, issuer).await;

        assert_eq!(status(&app, ROLES, &by).await, OK, "{name}");
        must(&app, &by, POST, &tokens_of(id), asks(&[READ_ROLES]), 403).await;
    }
}

// ---------------------------------------------------------------------------
// What a token may do
// ---------------------------------------------------------------------------

/// A pipeline learns when its token expires from `/auth/me`, which is all it
/// can ask: the token's record is under `identity:service-account:read`
/// ([#1182](https://github.com/sujanto-gaws/kelir/issues/1182)).
#[tokio::test]
async fn auth_me_tells_an_api_token_when_it_expires_and_a_person_nothing() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let held = role(&app, "SA-EXPIRY", &[READ_ROLES]).await;
    let id = account(&app, &admin, "ci.expiry", &[held]).await;
    let body = json!({ "name": "n", "permissionCodes": [READ_ROLES], "expiresInDays": 7 });
    let issued = must(&app, &admin, POST, &tokens_of(id), body, CREATED).await;
    let secret = issued["secret"].as_str().expect("a secret");

    let me = must(&app, secret, GET, "/api/v1/auth/me", Value::Null, OK).await;
    assert!(me["tokenExpiresAt"].is_string(), "{me}");
    assert_eq!(
        me["tokenExpiresAt"], issued["expiresAt"],
        "`/auth/me` and the token's own record name different times"
    );
    assert_eq!(
        status(&app, &tokens_of(id), secret).await,
        403,
        "the token read its own record, so it did not need `/auth/me` to"
    );

    // A person's access token expires too, and that is not this.
    let person = must(&app, &admin, GET, "/api/v1/auth/me", Value::Null, OK).await;
    let members = person.as_object().expect("an object");
    assert!(members.contains_key("tokenExpiresAt"), "{person}");
    assert!(person["tokenExpiresAt"].is_null(), "{person}");
}

#[tokio::test]
async fn a_token_does_what_its_scope_and_its_accounts_roles_both_grant_at_the_request() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let held = role(&app, "SA-ROLES", &[READ_ROLES]).await;
    let wider = role(&app, "SA-USERS", &["identity:user:read"]).await;
    let id = account(&app, &admin, "ci.scope", &[held]).await;
    let (_, secret) = token(&app, &admin, id, &[READ_ROLES]).await;

    // What `/auth/me` says and what a route does agree, whichever it is.
    let may = async || {
        let me = must(&app, &secret, GET, "/api/v1/auth/me", Value::Null, OK).await;
        assert_eq!(me["id"], json!(id));
        let seen = me["permissions"] == json!([READ_ROLES]);
        assert_eq!(
            status(&app, ROLES, &secret).await,
            if seen { OK } else { 403 }
        );
        seen
    };
    let grant = async |roles: &[Uuid]| {
        let uri = format!("{ACCOUNTS}/{id}");
        must(&app, &admin, PUT, &uri, json!({ "roleIds": roles }), OK).await;
    };
    assert!(may().await);

    // A role added does not widen it.
    grant(&[held, wider]).await;
    assert!(may().await);
    assert_eq!(status(&app, USERS, &secret).await, 403);

    // A role removed narrows it at once, and one given back restores it.
    grant(&[wider]).await;
    assert!(!may().await);
    grant(&[held]).await;
    assert!(may().await);

    // So does every other way a grant stops holding.
    for (set, spoilt, mended, row, at) in [
        (
            "user_roles SET valid_to =",
            "current_date - 1",
            "current_date",
            "user_id",
            id,
        ),
        (
            "user_roles SET valid_from =",
            "current_date + 1",
            "current_date",
            "user_id",
            id,
        ),
        ("roles SET deleted_at =", "now()", "NULL", "id", held),
        (
            "role_permissions SET deleted_at =",
            "now()",
            "NULL",
            "role_id",
            held,
        ),
    ] {
        sql(&app, &format!("UPDATE {set} {spoilt} WHERE {row} = $1"), at).await;
        assert!(!may().await, "{set} {spoilt}");
        sql(&app, &format!("UPDATE {set} {mended} WHERE {row} = $1"), at).await;
        assert!(may().await, "{set} {mended}");
    }
    let permission = one(
        &app,
        "SELECT permission_id FROM role_permissions WHERE role_id = $1",
        held,
    )
    .await;
    sql(
        &app,
        "UPDATE permissions SET deleted_at = now() WHERE id = $1",
        permission,
    )
    .await;
    assert!(!may().await, "a deleted permission");
}

#[tokio::test]
async fn a_token_is_rotated_with_both_live_and_the_old_one_stops_when_it_is_revoked() {
    let (app, admin, id, (old_id, old)) = ready("ci.rotate").await;
    let (_, new) = token(&app, &admin, id, &[READ_ROLES]).await;
    assert_eq!(status(&app, ROLES, &old).await, OK);
    assert_eq!(status(&app, ROLES, &new).await, OK);

    let revoke = format!("{}/{old_id}/revoke", tokens_of(id));
    let first = must(&app, &admin, POST, &revoke, Value::Null, OK).await;
    assert!(first["revokedAt"].is_string());

    let refused = app.get(ROLES, Some(&old)).await;
    let stale_jwt = app.get(ROLES, Some("not.a.token")).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused.body, stale_jwt.body, "a refusal gives no reason");
    assert_eq!(status(&app, ROLES, &new).await, OK);

    // Revoked once, however often it is asked.
    assert_eq!(
        must(&app, &admin, POST, &revoke, Value::Null, OK).await,
        first
    );

    let rows = trail(&app, old_id).await;
    assert_eq!(
        events(&rows),
        [
            "ApiToken.Issued",
            "ApiToken.Revoked",
            "Security.ApiTokenRefused"
        ]
    );
    assert_eq!(
        rows[1].2.as_ref().expect("before")["revokedAt"],
        Value::Null
    );
    let after = rows[1].3.as_ref().expect("after");
    assert_eq!(after["revokedAt"], first["revokedAt"]);
    assert_eq!(rows[2].1, Some(id), "a refusal is under the account");
    assert_eq!(total(&app, &tokens_of(id), &admin).await, 2);
}

/// The delete routes also write `INACTIVE`, so the walk cannot tell the two
/// columns apart. `deleted_at` is the one that says deleted.
#[tokio::test]
async fn an_account_or_a_tenant_with_only_its_deleted_at_set_has_its_token_refused() {
    let (app, _, id, (_, secret)) = ready("ci.deleted").await;

    for (table, row) in [("users", id), ("tenants", SYSTEM_TENANT_ID)] {
        assert_eq!(status(&app, ROLES, &secret).await, OK, "{table}");
        let set = format!("UPDATE {table} SET deleted_at = now() WHERE id = $1");
        sql(&app, &set, row).await;
        assert_eq!(status(&app, ROLES, &secret).await, 401, "{table}");
        let set = format!("UPDATE {table} SET deleted_at = NULL WHERE id = $1");
        sql(&app, &set, row).await;
    }
}

#[tokio::test]
async fn what_a_pipeline_writes_names_the_account() {
    const CREATE_ROLES: &str = "identity:role:create";

    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let maker = role(&app, "SA-MAKER", &[CREATE_ROLES]).await;
    let id = account(&app, &admin, "ci.writes", &[maker]).await;
    let (_, secret) = token(&app, &admin, id, &[CREATE_ROLES]).await;

    let body = json!({ "roleCode": "MADE-BY-CI", "name": "Made" });
    let made = id_of(&must(&app, &secret, POST, ROLES, body, CREATED).await);

    let by: Uuid = one(&app, "SELECT created_by FROM roles WHERE id = $1", made).await;
    assert_eq!(by, id);
    assert_eq!(trail(&app, made).await[0].1, Some(id));
    let query = "SELECT ip_address FROM audit_events WHERE object_id = $1";
    let address: Option<String> = one(&app, query, made).await;
    assert!(address.is_some());
}

/// Only the exact secret is the token. The scheme's case and the space around
/// the credential are read as they are for an access token.
#[tokio::test]
async fn a_secret_is_matched_exactly_and_takes_no_other_credential_with_it() {
    let (app, admin, id, (_, secret)) = ready("ci.exact").await;
    let hex = secret.strip_prefix("kelir_sat_").expect("the prefix");
    let query = "SELECT token_hash FROM api_tokens WHERE user_id = $1";
    let digest: String = one(&app, query, id).await;

    let with = async |value: String, address: Option<[u8; 4]>| {
        let request = Request::get(ROLES).header(header::AUTHORIZATION, value);
        let mut request = request.body(Body::empty()).expect("a request");
        if let Some(address) = address {
            let peer = axum::extract::ConnectInfo(SocketAddr::from((address, 1)));
            request.extensions_mut().insert(peer);
        }
        let response = app.router().oneshot(request).await.expect("answers");
        response.status().as_u16()
    };
    let here = Some([10, 1, 1, 1]);

    for served in [
        format!("Bearer {secret}"),
        format!("bearer   {secret}  "),
        format!("Bearer {admin}"),
    ] {
        assert_eq!(with(served, here).await, OK);
    }
    for refused in [
        format!("Bearer KELIR_SAT_{hex}"),
        format!("Bearer kelir_sat_{}", hex.to_uppercase()),
        format!("Bearer {hex}"),
        "Bearer kelir_sat_".to_owned(),
        format!("Bearer {secret}0"),
        format!("Bearer {digest}"),
        format!("Bearer kelir_sat_{digest}"),
        format!("Bearer {secret} {secret}"),
    ] {
        assert_eq!(with(refused.clone(), here).await, 401, "{refused}");
    }

    // Without an address there is nothing to limit by, so it is not judged.
    assert_eq!(with(format!("Bearer {secret}"), None).await, 500);
}

#[tokio::test]
async fn a_lookup_that_fails_is_a_500_and_neither_a_pass_nor_a_401() {
    let (app, _, _, (_, secret)) = ready("ci.broken").await;
    let rename = async |from: &str, to: &str| {
        let statement = format!("ALTER TABLE {from} RENAME TO {to}");
        sqlx::query(&statement)
            .execute(&app.pool)
            .await
            .expect("rename");
    };

    rename("api_tokens", "api_tokens_away").await;
    for _ in 0..11 {
        assert_eq!(status(&app, ROLES, &secret).await, 500);
    }
    rename("api_tokens_away", "api_tokens").await;

    // And the failures were nobody's refusal, so none of them was counted.
    assert_eq!(status(&app, ROLES, &secret).await, OK);
}

// ---------------------------------------------------------------------------
// Not a person
// ---------------------------------------------------------------------------

/// **The account is given a password this test knows**, a real address and a
/// refresh token, so what refuses it is its kind and not the secret nobody has.
#[tokio::test]
async fn a_service_account_cannot_sign_in_refresh_or_reset_even_with_a_known_password() {
    let (app, admin, id, (_, secret)) = ready("ci.person").await;
    sqlx::query("UPDATE users SET password_hash = $2, email = 'ci@example.test' WHERE id = $1")
        .bind(id)
        .bind(hash_password(ADMIN_PASSWORD).expect("hashes"))
        .execute(&app.pool)
        .await
        .expect("give it a password");
    sqlx::query(
        "INSERT INTO refresh_tokens (id, tenant_id, user_id, token_hash, expires_at) \
         VALUES (gen_random_uuid(), $1, $2, $3, now() + interval '1 day')",
    )
    .bind(SYSTEM_TENANT_ID)
    .bind(id)
    .bind(hash_refresh_token("planted"))
    .execute(&app.pool)
    .await
    .expect("plant a refresh token");

    for name in ["ci.person", "ci@example.test"] {
        let body = json!({ "username": name, "password": ADMIN_PASSWORD });
        assert_eq!(app.post(LOGIN, None, body).await.status, 401, "{name}");
        let body = json!({ "username": name });
        let asked = app.post("/api/v1/auth/forgot-password", None, body).await;
        assert_eq!(asked.status, 202, "{}", asked.body);
    }
    assert!(app.mail_settled().await.is_empty(), "a reset link was sent");
    // Refused as no account, not as one whose sign-in failed later on.
    let untouched = "UPDATE users SET updated_at = now() \
                     WHERE id = $1 AND failed_login_count = 0";
    sql(&app, untouched, id).await;
    let body = json!({ "refreshToken": "planted" });
    assert_eq!(
        app.post("/api/v1/auth/refresh", None, body).await.status,
        401
    );

    // A link the previous release sent it after a rollback resets nothing, and
    // no audit row says it did.
    sqlx::query(
        "INSERT INTO password_reset_tokens (id, tenant_id, user_id, token_hash, expires_at) \
         VALUES (gen_random_uuid(), $1, $2, $3, now() + interval '1 hour')",
    )
    .bind(SYSTEM_TENANT_ID)
    .bind(id)
    .bind(hash_refresh_token("a-planted-link"))
    .execute(&app.pool)
    .await
    .expect("plant a reset link");
    let body = json!({ "token": "a-planted-link", "newPassword": "a-second-password" });
    let reset = app.post("/api/v1/auth/reset-password", None, body).await;
    assert_eq!(reset.status, 422, "{}", reset.body);
    let resets = "SELECT count(*) FROM audit_events \
                  WHERE object_id = $1 AND event_type = 'User.PasswordReset'";
    assert_eq!(one::<i64>(&app, resets, id).await, 0);

    // Its own route to a password, with a token that is good.
    let body = json!({ "currentPassword": ADMIN_PASSWORD, "newPassword": "a-second-password" });
    must(&app, &secret, POST, CHANGE_PASSWORD, body, 403).await;

    // And the user routes do not find it, so none can give it one.
    let uri = format!("{USERS}/{id}");
    for (how, uri, body) in [
        (GET, uri.clone(), Value::Null),
        (PUT, uri.clone(), json!({ "email": "ci2@example.test" })),
        (DELETE, uri.clone(), Value::Null),
        (
            POST,
            format!("{uri}/password"),
            json!({ "password": "a-second-password" }),
        ),
    ] {
        must(&app, &admin, how, &uri, body, 404).await;
    }
    assert_eq!(total(&app, &format!("{USERS}?search=ci"), &admin).await, 0);
    assert_eq!(status(&app, ROLES, &secret).await, OK);
}

#[tokio::test]
async fn a_service_account_is_counted_where_a_reference_is_protected_and_not_where_people_are() {
    const DEPARTMENTS: &str = "/api/v1/organization/departments";

    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let held = role(&app, "SA-COUNTED", &[READ_ROLES]).await;
    let body = json!({ "departmentId": "OPS", "name": "Operations" });
    let department = id_of(&must(&app, &admin, POST, DEPARTMENTS, body, CREATED).await);
    let tenants = "/api/v1/organization/tenants";
    let tenant = format!("{tenants}/{SYSTEM_TENANT_ID}");
    let users = async || {
        let read = must(&app, &admin, GET, &tenant, Value::Null, OK).await;
        let listed = must(&app, &admin, GET, tenants, Value::Null, OK).await;
        // The only tenant of this installation.
        [&read, &listed[0]].map(|tenant| tenant["userCount"].as_i64().expect("a count"))
    };
    let before = users().await;

    let body = json!({ "username": "ci.counted", "displayName": "C", "roleIds": [held],
                       "departmentId": department });
    must(&app, &admin, POST, ACCOUNTS, body, CREATED).await;

    assert_eq!(users().await, before);
    let search = format!("{ROLES}?search=SA-COUNTED");
    let found = must(&app, &admin, GET, &search, Value::Null, OK).await;
    assert_eq!(found[0]["liveHolders"], 0, "{found}");
    let uri = format!("{DEPARTMENTS}/{department}");
    must(&app, &admin, DELETE, &uri, Value::Null, 409).await;
}

/// One approval, assigned as `assignment` says, and a document submitted into
/// it by `submitter`. The submission's answer and the document's id.
/// [#1194](https://github.com/sujanto-gaws/kelir/issues/1194): the permission
/// is not enough when a token holds it. The password it was refused is not the
/// administrator's, the one they had still is, and nothing was audited. A
/// person holding the same permission still sets one.
#[tokio::test]
async fn a_token_that_may_update_users_cannot_set_a_persons_password() {
    let (app, admin, _, _) = ready("ci.reset").await;
    let updater = role(&app, "ROLE-USER-UPDATER", &["identity:user:update"]).await;
    let ci = account(&app, &admin, "ci.updater", &[updater]).await;
    let (_, secret) = token(&app, &admin, ci, &["identity:user:update"]).await;
    let target = person(&app, SYSTEM_TENANT_ID, "set.target", &[]).await;
    let named = "SELECT id FROM users WHERE tenant_id = $1 AND username = $2";
    let administrator: Uuid = sqlx::query_scalar(named)
        .bind(SYSTEM_TENANT_ID)
        .bind(ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");

    let changed = "SELECT count(*) FROM audit_events \
                   WHERE object_id = $1 AND event_type = 'User.PasswordChanged'";
    for id in [administrator, target] {
        let uri = format!("{USERS}/{id}/password");
        let body = json!({ "password": "a-password-from-a-token" });
        must(&app, &secret, POST, &uri, body, 403).await;
        assert_eq!(one::<i64>(&app, changed, id).await, 0, "{id}");
    }
    let body = json!({ "username": ADMIN_USERNAME, "password": "a-password-from-a-token" });
    assert_eq!(app.post(LOGIN, None, body).await.status, 401);
    let body = json!({ "username": ADMIN_USERNAME, "password": ADMIN_PASSWORD });
    assert_eq!(app.post(LOGIN, None, body).await.status, 200);

    // The token is live and its scope is read: what it may do, it does.
    let uri = format!("{USERS}/{target}");
    let body = json!({ "displayName": "Renamed By A Pipeline" });
    must(&app, &secret, PUT, &uri, body, 200).await;

    // A person with the permission is not refused.
    let uri = format!("{USERS}/{target}/password");
    let body = json!({ "password": "a-password-from-a-person" });
    must(&app, &admin, POST, &uri, body, 204).await;
    assert_eq!(one::<i64>(&app, changed, target).await, 1);
}

/// [#1222](https://github.com/sujanto-gaws/kelir/issues/1222): neither user
/// permission lets a token give a person a role. A create that names a role
/// and an edit that carries `roleIds`, the empty list and the person's own
/// roles included, answer 403, and nothing is stored or audited. What a token
/// may still do, it does: create a person who holds no role, and edit one
/// without the member. A person holding the same permissions is not refused.
#[tokio::test]
async fn a_token_that_may_create_or_update_users_cannot_give_a_person_a_role() {
    let (app, admin, _, _) = ready("ci.roles").await;
    let codes = ["identity:user:create", "identity:user:update"];
    let manager = role(&app, "ROLE-USER-MANAGER", &codes).await;
    let harmless = role(&app, "ROLE-HARMLESS", &[]).await;
    let ci = account(&app, &admin, "ci.manager", &[manager]).await;
    let (_, secret) = token(&app, &admin, ci, &codes).await;
    let target = person(&app, SYSTEM_TENANT_ID, "role.target", &[harmless]).await;

    let roles_of = "SELECT count(*) FROM user_roles WHERE user_id = $1";
    let audited = "SELECT count(*) FROM audit_events WHERE object_id = $1";
    let named = "SELECT count(*) FROM users WHERE tenant_id = $1 AND username = 'made.by.token'";
    let new = |roles: Value| {
        json!({ "username": "made.by.token", "email": "made@example.test",
                "password": "a-password-from-a-token", "displayName": "Made",
                "roleIds": roles })
    };

    // A create that names a role: refused, and no person is made.
    for roles in [json!([manager]), json!([harmless]), json!([Uuid::now_v7()])] {
        must(&app, &secret, POST, USERS, new(roles), 403).await;
    }
    assert_eq!(one::<i64>(&app, named, SYSTEM_TENANT_ID).await, 0);

    // An edit that carries the member: refused whatever it lists.
    let uri = format!("{USERS}/{target}");
    let before = one::<i64>(&app, audited, target).await;
    for roles in [json!([manager]), json!([]), json!([harmless])] {
        let body = json!({ "displayName": "Raised", "roleIds": roles });
        must(&app, &secret, PUT, &uri, body, 403).await;
    }
    assert_eq!(one::<i64>(&app, roles_of, target).await, 1);
    assert_eq!(one::<i64>(&app, audited, target).await, before);
    let read = must(&app, &admin, GET, &uri, Value::Null, 200).await;
    assert_ne!(read["displayName"], "Raised");

    // The token is live and its scope is read: what it may do, it does.
    must(
        &app,
        &secret,
        PUT,
        &uri,
        json!({ "displayName": "Renamed" }),
        200,
    )
    .await;
    assert_eq!(one::<i64>(&app, roles_of, target).await, 1);
    let made = id_of(&must(&app, &secret, POST, USERS, new(json!([])), CREATED).await);
    assert_eq!(one::<i64>(&app, roles_of, made).await, 0);

    // A person with the permissions is not refused, on either write.
    let body = json!({ "roleIds": [harmless, manager] });
    must(&app, &admin, PUT, &uri, body, 200).await;
    assert_eq!(one::<i64>(&app, roles_of, target).await, 2);
    let mut body = new(json!([harmless]));
    body["username"] = json!("made.by.person");
    body["email"] = json!("person@example.test");
    let made = id_of(&must(&app, &admin, POST, USERS, body, CREATED).await);
    assert_eq!(one::<i64>(&app, roles_of, made).await, 1);
}

async fn submitted(
    app: &TestApp,
    admin: &str,
    key: &str,
    assignment: Value,
    submitter: &str,
) -> (TestResponse, Uuid) {
    let make = async |by: &str, uri: &str, body: Value| {
        id_of(&must(app, by, POST, uri, body, CREATED).await)
    };

    let workflow = json!({ "workflowKey": key, "name": key, "definition": {
        "workflowKey": key, "version": "1.0.0", "name": key, "initialState": "APPROVAL",
        "states": [
            { "code": "APPROVAL", "name": "Approval", "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "approval", "taskName": "Approve",
                        "assignment": assignment } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true }
        ],
        "transitions": [{ "from": "APPROVAL", "to": "COMPLETED", "action": "APPROVE",
                          "allowedBy": assignment }] } });
    let workflow = make(admin, "/api/v1/workflow/definitions", workflow).await;
    let publish = format!("/api/v1/workflow/definitions/{workflow}/publication");
    must(app, admin, POST, &publish, json!({}), OK).await;

    let form = json!({ "formKey": key, "title": key, "definition": {
        "formId": key, "version": "2.0.1", "title": key,
        "components": [{ "id": "amount-field", "role": "data", "type": "number", "key": "amount",
                         "label": "Amount", "validation": { "type": "number" } }] } });
    let form = make(admin, "/api/v1/rad/forms", form).await;
    let publish = format!("/api/v1/rad/forms/{form}/publish");
    must(app, admin, POST, &publish, json!({}), OK).await;

    let code = key.to_uppercase();
    let kind = json!({ "typeCode": code, "name": key, "formId": form,
                       "workflows": [{ "workflowDefinitionId": workflow }] });
    let kind = make(admin, "/api/v1/document-types", kind).await;
    let rule = json!({ "ruleTemplate": format!("{code}-{{sequence}}"), "sequenceScope": "YEAR",
                       "gapPolicy": "GAPLESS" });
    let uri = format!("/api/v1/document-types/{kind}/numbering-rule");
    must(app, admin, PUT, &uri, rule, OK).await;

    let draft = json!({ "documentTypeId": kind, "title": key, "formData": { "amount": 1 } });
    let document = make(submitter, "/api/v1/documents", draft).await;
    let uri = format!("/api/v1/documents/{document}/submission");
    (app.send(POST, &uri, Some(submitter), None).await, document)
}

const WORKS_TASKS: [&str; 6] = [
    "workflow:task:read",
    "workflow:task:execute",
    "document:create",
    "document:read",
    "document:submit",
    "identity:delegation:create",
];

fn window(delegate: Uuid) -> Value {
    let now = Utc::now();
    json!({ "delegateUserId": delegate, "startsAt": now, "endsAt": now + TimeDelta::days(1) })
}

#[tokio::test]
async fn a_service_account_holding_a_role_is_neither_told_of_its_tasks_nor_offered_them() {
    const TASK: &str = "SELECT id FROM workflow_tasks WHERE document_id = $1";
    const HOLDER: &str = "SELECT assignee_user_id FROM workflow_tasks WHERE id = $1";
    const TOLD: &str = "SELECT array_agg(n.recipient_user_id) FROM notifications n \
                        WHERE n.notification_type = 'TASK_ASSIGNED' AND n.tenant_id = $1";

    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let approver = role(&app, "SA-APPROVER", &WORKS_TASKS).await;
    let human = person(&app, SYSTEM_TENANT_ID, "an.approver", &[approver]).await;
    let by_human = app.sign_in("an.approver", ADMIN_PASSWORD).await;
    let id = account(&app, &admin, "ci.approver", &[approver]).await;
    let (_, secret) = token(&app, &admin, id, &WORKS_TASKS).await;

    let rule = json!({ "assigneeType": "ROLE", "roleCode": "SA-APPROVER" });
    let (answer, document) = submitted(&app, &admin, "wf_role", rule, &admin).await;
    assert_eq!(answer.status, 200, "{}", answer.body);

    assert_eq!(
        one::<Vec<Uuid>>(&app, TOLD, SYSTEM_TENANT_ID).await,
        [human]
    );
    // A row the previous release wrote to the account after a rollback is not
    // mailed to its made-up address.
    let moved = "UPDATE notifications SET recipient_user_id = $1 WHERE status = 'PENDING'";
    sql(&app, moved, id).await;
    app.deliver_notifications().await;
    assert!(app.sent_mail().is_empty(), "mailed a service account");

    assert_eq!(total(&app, "/api/v1/tasks", &by_human).await, 1);
    assert_eq!(total(&app, "/api/v1/tasks", &secret).await, 0);
    let task: Uuid = one(&app, TASK, document).await;
    assert_eq!(
        status(&app, &format!("/api/v1/tasks/{task}"), &by_human).await,
        OK
    );
    assert_eq!(
        status(&app, &format!("/api/v1/tasks/{task}"), &secret).await,
        404
    );
    let task_uri = format!("/api/v1/workflow/tasks/{task}");
    let claim = format!("{task_uri}/claim");
    let claimed = app.post(&claim, Some(&secret), json!({})).await;
    assert!(claimed.status.is_client_error(), "{}", claimed.body);

    // Nor may a person hand it the task, for a while or for good.
    must(&app, &by_human, POST, &claim, json!({}), OK).await;
    for (uri, by, body) in [
        (
            format!("{task_uri}/reassign"),
            &admin,
            json!({ "userId": id }),
        ),
        (
            format!("{task_uri}/delegation"),
            &by_human,
            json!({ "delegateUserId": id }),
        ),
        (WINDOWS.to_owned(), &by_human, window(id)),
    ] {
        must(&app, by, POST, &uri, body, 422).await;
    }
    assert_eq!(one::<Uuid>(&app, HOLDER, task).await, human);

    // And it has no approvals of its own to hand over.
    must(&app, &secret, POST, WINDOWS, window(human), 403).await;
}

/// The owner of a document is told what was decided about it, unless the owner
/// is a service account, which has nobody to tell.
#[tokio::test]
async fn a_service_account_is_not_told_what_was_decided_about_its_document() {
    const TOLD: &str = "SELECT count(*) FROM notifications WHERE recipient_user_id = $1";

    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let worker = role(&app, "SA-SUBMITTER", &WORKS_TASKS).await;
    let human = person(&app, SYSTEM_TENANT_ID, "a.decider", &[worker]).await;
    let by_human = app.sign_in("a.decider", ADMIN_PASSWORD).await;
    let id = account(&app, &admin, "ci.submitter", &[worker]).await;
    let (_, secret) = token(&app, &admin, id, &WORKS_TASKS).await;

    let rule = json!({ "assigneeType": "USER", "userId": human });
    let (answer, document) = submitted(&app, &admin, "wf_decided", rule, &secret).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(one::<i64>(&app, TOLD, human).await, 1);

    let query = "SELECT id FROM workflow_tasks WHERE document_id = $1";
    let task: Uuid = one(&app, query, document).await;
    let uri = format!("/api/v1/workflow/tasks/{task}/decision");
    must(
        &app,
        &by_human,
        POST,
        &uri,
        json!({ "action": "APPROVE" }),
        OK,
    )
    .await;
    let query = "SELECT status FROM documents WHERE id = $1";
    assert_eq!(one::<String>(&app, query, document).await, "COMPLETED");
    assert_eq!(one::<i64>(&app, TOLD, id).await, 0);
}

/// A rule naming the account, a document it owns, and a window left pointing
/// at it, as the previous release can write one after a rollback.
#[tokio::test]
async fn a_rule_that_resolves_to_a_service_account_assigns_it_no_task() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let worker = role(&app, "SA-WORKER", &WORKS_TASKS).await;
    let id = account(&app, &admin, "ci.owner", &[worker]).await;
    let (_, secret) = token(&app, &admin, id, &WORKS_TASKS).await;
    let human = person(&app, SYSTEM_TENANT_ID, "a.delegator", &[worker]).await;

    let named = json!({ "assigneeType": "USER", "userId": id });
    let owner = json!({ "assigneeType": "OWNER" });
    for (key, rule, by) in [("wf_user", named, &admin), ("wf_owner", owner, &secret)] {
        let (answer, document) = submitted(&app, &admin, key, rule, by).await;
        assert!(answer.status.is_client_error(), "{key}: {}", answer.body);
        let said = answer.body.to_string();
        assert!(said.contains("is a service account"), "{key}: {said}");
        let query = "SELECT status FROM documents WHERE id = $1";
        assert_eq!(one::<String>(&app, query, document).await, "DRAFT", "{key}");
    }

    sqlx::query(
        "INSERT INTO delegations (id, tenant_id, delegator_user_id, delegate_user_id, \
                                  starts_at, ends_at) \
         VALUES (gen_random_uuid(), $1, $2, $3, now() - interval '1 day', now() + interval '1 day')",
    )
    .bind(SYSTEM_TENANT_ID)
    .bind(human)
    .bind(id)
    .execute(&app.pool)
    .await
    .expect("plant a window");
    let rule = json!({ "assigneeType": "USER", "userId": human });
    let (answer, document) = submitted(&app, &admin, "wf_window", rule, &admin).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let query = "SELECT assignee_user_id FROM workflow_tasks WHERE document_id = $1";
    assert_eq!(one::<Uuid>(&app, query, document).await, human);
}

/// An open task whose only decision is a service account's is a task nobody
/// can decide, so the inbox does not offer it (#530). No release that knows the
/// kind raises one; the edge is turned round after the task exists.
#[tokio::test]
async fn a_task_only_a_service_account_could_decide_is_not_waiting_for_anybody() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let id = account(&app, &admin, "ci.edge", &[]).await;
    let query = "SELECT id FROM users WHERE tenant_id = $1 AND kind = 'PERSON'";
    let human: Uuid = one(&app, query, SYSTEM_TENANT_ID).await;

    let rule = json!({ "assigneeType": "USER", "userId": human });
    let (answer, _) = submitted(&app, &admin, "wf_edge", rule, &admin).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(total(&app, "/api/v1/tasks", &admin).await, 1);

    let edge = "UPDATE workflow_transitions SET allowed_by_json = \
                jsonb_set(allowed_by_json, '{userId}', to_jsonb($1::uuid::text))";
    sql(&app, edge, id).await;
    assert_eq!(total(&app, "/api/v1/tasks", &admin).await, 0);

    let edge = "UPDATE workflow_transitions SET allowed_by_json = \
                '{\"assigneeType\": \"OWNER\"}' WHERE $1::uuid IS NOT NULL";
    sql(&app, edge, id).await;
    assert_eq!(total(&app, "/api/v1/tasks", &admin).await, 1);
    sql(&app, "UPDATE documents SET created_by = $1", id).await;
    assert_eq!(total(&app, "/api/v1/tasks", &admin).await, 0);
}

// ---------------------------------------------------------------------------
// The rate limit
// ---------------------------------------------------------------------------

fn peer(last: u8) -> SocketAddr {
    SocketAddr::from(([10, 9, 0, last], 1000))
}

async fn from(app: &TestApp, peer: SocketAddr, uri: &str, token: &str) -> u16 {
    let response = app.send_from(peer, GET, uri, Some(token), None).await;
    response.status.as_u16()
}

async fn sign_in(app: &TestApp, peer: SocketAddr, username: &str) -> u16 {
    let body = json!({ "username": username, "password": ADMIN_PASSWORD });
    let response = app.send_from(peer, POST, LOGIN, None, Some(body)).await;
    response.status.as_u16()
}

async fn change_password(app: &TestApp, peer: SocketAddr, token: &str) -> u16 {
    let body = json!({ "currentPassword": "not-the-password", "newPassword": "a-new-password" });
    let response = app
        .send_from(peer, POST, CHANGE_PASSWORD, Some(token), Some(body))
        .await;
    response.status.as_u16()
}

#[tokio::test]
async fn refused_tokens_block_every_api_token_of_their_address_and_nobodys_sign_in() {
    let (app, admin, id, (_, live)) = ready("ci.limited").await;
    let (stale_id, stale) = token(&app, &admin, id, &[READ_ROLES]).await;
    sql(
        &app,
        "UPDATE api_tokens SET revoked_at = now() WHERE id = $1",
        stale_id,
    )
    .await;
    let (here, elsewhere) = (peer(1), peer(2));

    // A valid token's 403s count for nothing.
    for _ in 0..15 {
        assert_eq!(from(&app, here, USERS, &live).await, 403);
    }
    // Nine refusals, with served requests among them that forgive none.
    for number in 0..9 {
        assert_eq!(from(&app, here, ROLES, &stale).await, 401, "{number}");
        assert_eq!(from(&app, here, ROLES, &live).await, OK, "{number}");
    }
    // The tenth is on the sign-in's metered route, and counts here.
    assert_eq!(change_password(&app, here, "kelir_sat_unknown").await, 401);

    let rows = trail(&app, stale_id).await.len();
    assert_eq!(from(&app, here, ROLES, &live).await, 429);
    assert_eq!(from(&app, here, ROLES, &stale).await, 429);
    assert_eq!(
        trail(&app, stale_id).await.len(),
        rows,
        "a blocked token is not judged"
    );

    assert_eq!(from(&app, elsewhere, ROLES, &live).await, OK);
    assert_eq!(from(&app, here, ROLES, &admin).await, OK);
    assert_eq!(sign_in(&app, here, ADMIN_USERNAME).await, OK);

    // Nor does the sign-in's limit stop a pipeline.
    for _ in 0..10 {
        sign_in(&app, elsewhere, "nobody").await;
    }
    assert_eq!(sign_in(&app, elsewhere, ADMIN_USERNAME).await, 429);
    assert_eq!(from(&app, elsewhere, ROLES, &live).await, OK);
}

/// A pipeline with a stale token on the sign-in's metered route does not block
/// the people behind its address, and an access token there counts as before.
#[tokio::test]
async fn a_stale_api_token_on_the_password_route_does_not_block_a_sign_in() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;
    let (pipeline, guesser) = (peer(3), peer(4));

    for _ in 0..10 {
        assert_eq!(
            change_password(&app, pipeline, "kelir_sat_unknown").await,
            401
        );
    }
    assert_eq!(
        change_password(&app, pipeline, "kelir_sat_unknown").await,
        429
    );
    assert_eq!(sign_in(&app, pipeline, ADMIN_USERNAME).await, OK);

    for _ in 0..10 {
        assert_eq!(change_password(&app, guesser, &admin).await, 422);
    }
    assert_eq!(sign_in(&app, guesser, ADMIN_USERNAME).await, 429);
}

// ---------------------------------------------------------------------------
// The secret, and the refusals' trail
// ---------------------------------------------------------------------------

/// The logs are `auth_log_capture.rs`.
#[tokio::test]
async fn a_refusal_is_audited_under_the_account_and_no_row_or_later_answer_holds_the_secret() {
    const EVENTS: &str = "SELECT count(*) FROM audit_events WHERE tenant_id = $1";

    let (app, admin, id, (token_id, secret)) = ready("ci.secret").await;
    let uri = format!("{ACCOUNTS}/{id}");

    let before: i64 = one(&app, EVENTS, SYSTEM_TENANT_ID).await;
    let unknown = format!("kelir_sat_{}", "a".repeat(64));
    assert_eq!(status(&app, ROLES, &unknown).await, 401);
    let after: i64 = one(&app, EVENTS, SYSTEM_TENANT_ID).await;
    assert_eq!(
        after, before,
        "an unknown token names no tenant to audit under"
    );

    must(&app, &admin, PUT, &uri, json!({ "status": "INACTIVE" }), OK).await;
    assert_eq!(status(&app, ROLES, &secret).await, 401);
    let row: Value = one(
        &app,
        "SELECT to_jsonb(a) FROM audit_events a WHERE object_id = $1 \
         ORDER BY created_at DESC LIMIT 1",
        token_id,
    )
    .await;
    assert_eq!(row["event_type"], "Security.ApiTokenRefused");
    assert_eq!(row["object_type"], "API_TOKEN");
    assert_eq!(row["tenant_id"], json!(SYSTEM_TENANT_ID));
    assert_eq!(row["actor_user_id"], json!(id));
    assert!(row["ip_address"].is_string());
    assert_eq!(row["reason"], "the service account is disabled or deleted");

    let hex = secret.strip_prefix("kelir_sat_").expect("the prefix");
    for uri in [&uri, ACCOUNTS, &tokens_of(id), "/api/v1/audit?pageSize=100"] {
        let text = must(&app, &admin, GET, uri, Value::Null, OK)
            .await
            .to_string();
        assert!(
            !text.contains(hex) && !text.contains("sha256:"),
            "{uri} shows it"
        );
    }

    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'",
    )
    .fetch_all(&app.pool)
    .await
    .expect("list the tables");
    let holding = async |needle: &str| {
        let mut found = Vec::new();
        for table in &tables {
            let count =
                format!(r#"SELECT count(*) FROM "{table}" t WHERE strpos(t::text, $1) > 0"#);
            let count: i64 = sqlx::query_scalar(&count)
                .bind(needle)
                .fetch_one(&app.pool)
                .await
                .expect("search");
            if count > 0 {
                found.push(table.clone());
            }
        }
        found
    };
    assert_eq!(holding(hex).await, Vec::<String>::new());
    // The control: the same search finds the digest, where it belongs.
    assert_eq!(holding(&hash_refresh_token(&secret)).await, ["api_tokens"]);
}
