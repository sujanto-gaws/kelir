//! **An API token passes authentication on every bearer route while it is live,
//! and on none of them once it is not** (FR-AUTH-009,
//! [#1143](https://github.com/sujanto-gaws/kelir/issues/1143); ADR-0054 §5).
//!
//! `deleted_caller_refusals.rs` walks the same operations with access tokens,
//! and its guard holds the operations walked equal to the handlers that take
//! `Authenticated`. This walk reads the same document and names no route.
//!
//! **A live token is sent first and must not be answered 401**, so a route that
//! refused every caller cannot pass the rest. Each other token was served on
//! one route before it was spoilt.
//!
//! **Every request comes from its own address.** Ten refusals from one would be
//! a 429 (`service_accounts.rs` holds that), and the rest of the walk with it.
//!
//! **A refusal writes one audit row and nothing else**, in any table.
//!
//! # Seen to fail under mutation
//!
//! Each mutation was made alone in a copy of the backend, and reverted.
//! **Seen red, 2026-12-17**, in Rust 1.89. The binary holds one test; the count
//! is of the 919 cells it sends.
//!
//! | Mutation | Wrong cells |
//! |---|---|
//! | a revoked token is live | 153 |
//! | an expired token is live | 153 |
//! | the account is not judged | 306: the disabled one's and the deleted one's |
//! | the account's `status` is not read | 153 |
//! | the tenant is not judged | 153 |

mod common;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use common::operations::{every_operation, Operation};
use common::{fixtures, TestApp, ADMIN_PASSWORD, ADMIN_USERNAME};
use kelir_backend::modules::identity::repository::list_permissions;

const ACCOUNTS: &str = "/api/v1/identity/service-accounts";

/// An address nothing else in the walk uses.
fn peer(number: u32) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + number)), 40_000)
}

async fn send(
    app: &TestApp,
    operation: &Operation,
    number: u32,
    token: &str,
) -> (StatusCode, Value) {
    let body =
        matches!(operation.method, Method::POST | Method::PUT | Method::PATCH).then(|| json!({}));
    let response = app
        .send_from(
            peer(number),
            operation.method.clone(),
            &operation.path,
            Some(token),
            body,
        )
        .await;

    (response.status, response.body)
}

/// An account of the tenant and its live token, through the routes.
async fn account(
    app: &TestApp,
    admin: &str,
    name: &str,
    role: Uuid,
    codes: &[&str],
) -> (Uuid, String) {
    let created = app
        .post(
            ACCOUNTS,
            Some(admin),
            json!({ "username": name, "displayName": name, "roleIds": [role] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id: Uuid = created.data()["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid");

    let issued = app
        .post(
            &format!("{ACCOUNTS}/{id}/tokens"),
            Some(admin),
            json!({ "name": "walk", "permissionCodes": codes, "expiresInDays": 1 }),
        )
        .await;
    assert_eq!(issued.status, StatusCode::CREATED, "{}", issued.body);

    (
        id,
        issued.data()["secret"]
            .as_str()
            .expect("a secret")
            .to_owned(),
    )
}

async fn row_counts(app: &TestApp) -> BTreeMap<String, i64> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'",
    )
    .fetch_all(&app.pool)
    .await
    .expect("list the tables");

    let mut counts = BTreeMap::new();
    for table in tables {
        let count: i64 = sqlx::query_scalar(&format!(r#"SELECT count(*) FROM "{table}""#))
            .fetch_one(&app.pool)
            .await
            .expect("count");
        counts.insert(table, count);
    }
    counts
}

#[tokio::test]
async fn only_a_live_api_token_passes_authentication_on_any_bearer_route() {
    let operations: Vec<Operation> = every_operation()
        .into_iter()
        .filter(|operation| operation.declares_bearer)
        .collect();
    assert!(operations.len() > 150, "walked {}", operations.len());

    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let admin = app
        .sign_in_to("SYSTEM", ADMIN_USERNAME, ADMIN_PASSWORD)
        .await;

    // Everything a scope may hold, so that a live token reaches as far into
    // each route as an API token can.
    let catalogue = list_permissions(&app.pool).await.expect("the catalogue");
    let codes: Vec<&str> = catalogue
        .iter()
        .map(|permission| permission.permission_code.as_str())
        .filter(|code| !code.starts_with("identity:service-account:"))
        .collect();
    let role = fixtures::ADMIN_ROLE_ID;

    let (_, live) = account(&app, &admin, "walk.live", role, &codes).await;
    let (_, revoked) = account(&app, &admin, "walk.revoked", role, &codes).await;
    let (_, expired) = account(&app, &admin, "walk.expired", role, &codes).await;
    let (disabled_id, disabled) = account(&app, &admin, "walk.disabled", role, &codes).await;
    let (deleted_id, deleted) = account(&app, &admin, "walk.deleted", role, &codes).await;

    let tenant = fixtures::create_tenant(&app.pool, "WALK", "Walk Limited").await;
    let mut held = vec![
        "identity:service-account:create",
        "identity:service-account:issue-token",
    ];
    held.extend(&codes);
    let tenant_role =
        fixtures::create_role_with_permissions(&app.pool, tenant, "WALK-ALL", &held).await;
    fixtures::create_user(
        &app.pool,
        tenant,
        "walk.admin",
        "walk.admin@example.test",
        ADMIN_PASSWORD,
        &[tenant_role],
    )
    .await;
    let tenant_admin = app.sign_in_to("WALK", "walk.admin", ADMIN_PASSWORD).await;
    let (_, suspended) = account(&app, &tenant_admin, "walk.suspended", tenant_role, &codes).await;

    for token in [&live, &revoked, &expired, &disabled, &deleted, &suspended] {
        let served = app.get("/api/v1/auth/me", Some(token)).await;
        assert_eq!(served.status, StatusCode::OK, "{}", served.body);
    }

    let spoil = |sql: &'static str| sqlx::query(sql).execute(&app.pool);
    spoil(
        "UPDATE api_tokens SET revoked_at = now() WHERE user_id = \
         (SELECT id FROM users WHERE username = 'walk.revoked')",
    )
    .await
    .expect("revoke");
    spoil(
        "UPDATE api_tokens SET expires_at = now() WHERE user_id = \
         (SELECT id FROM users WHERE username = 'walk.expired')",
    )
    .await
    .expect("expire");
    spoil("UPDATE tenants SET status = 'SUSPENDED' WHERE tenant_code = 'WALK'")
        .await
        .expect("suspend");
    let response = app
        .put(
            &format!("{ACCOUNTS}/{disabled_id}"),
            Some(&admin),
            json!({ "status": "INACTIVE" }),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
    let response = app
        .delete(&format!("{ACCOUNTS}/{deleted_id}"), Some(&admin))
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{}", response.body);

    let mut number = 1;
    let mut failures = Vec::new();

    for operation in &operations {
        number += 1;
        let (status, body) = send(&app, operation, number, &live).await;
        if status == StatusCode::UNAUTHORIZED || status.is_server_error() {
            failures.push(format!(
                "{}: a live token got {status} {body}",
                operation.name()
            ));
        }
    }

    let before = row_counts(&app).await;
    let mut refused = 0;
    for (whose, token) in [
        ("a revoked token", &revoked),
        ("an expired token", &expired),
        ("a disabled account's token", &disabled),
        ("a deleted account's token", &deleted),
        ("a suspended tenant's token", &suspended),
    ] {
        for operation in &operations {
            number += 1;
            refused += 1;
            let (status, body) = send(&app, operation, number, token).await;
            if status != StatusCode::UNAUTHORIZED || body["error"]["code"] != "UNAUTHORIZED" {
                failures.push(format!("{}: {whose} got {status} {body}", operation.name()));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} of {number} cells over {} operations failed:\n{}",
        failures.len(),
        operations.len(),
        failures.join("\n")
    );

    let mut expected = before.clone();
    *expected.get_mut("audit_events").expect("the table") += refused;
    assert_eq!(row_counts(&app).await, expected);
}
