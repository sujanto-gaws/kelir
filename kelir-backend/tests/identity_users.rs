//! The user-administration flows Sprint 3 recorded as hand-verified (#59).
//!
//! Duplicate handling, validation reporting, the self-deactivation guard and
//! the session consequences of an administrative password reset had no
//! automated coverage. Each is a rule that reads as obviously true and holds
//! only because a specific line of code makes it so.

mod common;

use axum::http::StatusCode;
use common::{fixtures, TestApp};
use serde_json::json;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery";

/// A well-formed create-user payload, for tests that vary one thing about it.
fn payload(username: &str) -> serde_json::Value {
    json!({
        "username": username,
        "email": format!("{username}@kelir.test"),
        "password": PASSWORD,
        "displayName": "Test Person",
    })
}

async fn user_id_of(app: &TestApp, username: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(username)
        .fetch_one(&app.pool)
        .await
        .expect("the user exists")
}

#[tokio::test]
async fn creating_a_user_with_a_duplicate_username_is_a_conflict() {
    // The unique index is the thing that actually holds, and a 500 from a raw
    // constraint violation would be indistinguishable from a broken server to
    // any client trying to report "that name is taken".
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let first = app
        .post(
            "/api/v1/identity/users",
            Some(&token),
            payload("duplicate.name"),
        )
        .await;

    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);

    let second = app
        .post(
            "/api/v1/identity/users",
            Some(&token),
            json!({
                "username": "duplicate.name",
                // A different address, so the username is unambiguously what
                // collided.
                "email": "someone.else@kelir.test",
                "password": PASSWORD,
                "displayName": "Someone Else",
            }),
        )
        .await;

    assert_eq!(second.status, StatusCode::CONFLICT);
    assert_eq!(second.error_code(), Some("CONFLICT"));

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE username = $1")
        .bind("duplicate.name")
        .fetch_one(&app.pool)
        .await
        .expect("count runs");

    assert_eq!(count, 1, "the refused create must not have written a row");
}

#[tokio::test]
async fn creating_a_user_with_a_duplicate_email_is_a_conflict() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    app.post(
        "/api/v1/identity/users",
        Some(&token),
        payload("first.holder"),
    )
    .await;

    let response = app
        .post(
            "/api/v1/identity/users",
            Some(&token),
            json!({
                "username": "second.holder",
                "email": "first.holder@kelir.test",
                "password": PASSWORD,
                "displayName": "Second Holder",
            }),
        )
        .await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn creating_a_user_reports_every_invalid_field_at_once() {
    // A form marks all its bad fields in one pass (JSON Form Schema S10.3).
    // Stopping at the first would make a four-mistake payload take four
    // round trips to fix, and the validator collects rather than returns early
    // precisely so it does not.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = app
        .post(
            "/api/v1/identity/users",
            Some(&token),
            json!({
                "username": "",
                "email": "not-an-address",
                "password": "short",
                "displayName": "   ",
            }),
        )
        .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.error_code(), Some("VALIDATION_ERROR"));

    let reported: Vec<&str> = response.body["error"]["details"]
        .as_array()
        .expect("details is an array")
        .iter()
        .map(|detail| detail["path"].as_str().expect("path is a string"))
        .collect();

    for field in ["username", "email", "password", "displayName"] {
        assert!(
            reported.contains(&field),
            "`{field}` was not reported; got {reported:?}"
        );
    }
}

#[tokio::test]
async fn an_administrator_cannot_deactivate_their_own_account() {
    // The permission check passes first — an administrator holds
    // `identity:user:delete` — and the self-check is what refuses. Without it a
    // single-administrator deployment can be left with no way in, which is the
    // same failure mode the permanent lockout had (#55).
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let admin_id = user_id_of(&app, common::ADMIN_USERNAME).await;

    let response = app
        .delete(&format!("/api/v1/identity/users/{admin_id}"), Some(&token))
        .await;

    assert_eq!(
        response.status,
        StatusCode::BAD_REQUEST,
        "expected the self-deactivation guard, got {}: {}",
        response.status,
        response.body
    );

    // Still able to sign in, which is the consequence that matters.
    let deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM users WHERE id = $1")
            .bind(admin_id)
            .fetch_one(&app.pool)
            .await
            .expect("select runs");

    assert!(
        deleted_at.is_none(),
        "the administrator's account was soft-deleted by the refused request"
    );
}

#[tokio::test]
async fn an_administrator_can_deactivate_another_account() {
    // The control for the guard above: it must refuse self-deletion only, not
    // deletion generally.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "removable.user",
        "removable.user@kelir.test",
        PASSWORD,
        &[],
    )
    .await;

    let response = app
        .delete(&format!("/api/v1/identity/users/{id}"), Some(&token))
        .await;

    assert_eq!(response.status, StatusCode::NO_CONTENT);
}

/// What an administrative reset is *for*: the previous holder of the password
/// stops being able to extend their session.
///
/// It ends the refresh tokens, not the access token already issued, which
/// works until it expires, at most `ACCESS_TOKEN_TTL_MINUTES` (15) after issue
/// with no leeway (#650). That is the documented cost of carrying permissions
/// in the token (architecture 01 §18.1), and the check `middleware::auth`
/// makes on every request reads deletion, not a password. A change and a
/// self-service reset leave the same window, each pinned by its own test, and
/// since #697 (decision D-107 A) every OpenAPI 204 text of the three says so.
///
/// **The `200` on `/auth/me` pins a gap, not a guarantee.** If it ever fails,
/// the window has been closed and the set-password text can widen. Read the
/// failure as news, not as a regression.
///
/// # Seen to fail (coding standard 2.9)
///
/// 2026-10-16: a stand-in put in `Authenticated::from_request_parts`, after
/// the deletion check, refusing with `AppError::Unauthorized` a caller with no
/// unrevoked row in `refresh_tokens`. This test reddened on the target's
/// `200`. The stand-in was reverted, and it was green.
///
/// A second stand-in, refusing a token whose `iat` is before
/// `users.updated_at` (one-second grained), reddened this test in only some
/// runs: a login and a reset in the same second let the token through. The
/// sleep below closes that, and with it the stand-in reddened this test in
/// three runs of three (`test-engineer`, 2026-10-16).
#[tokio::test]
async fn setting_a_password_ends_every_refresh_token_but_not_an_issued_access_token() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;

    let id = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "reset.target",
        "reset.target@kelir.test",
        PASSWORD,
        &[],
    )
    .await;

    let signed_in = app
        .post(
            "/api/v1/auth/login",
            None,
            json!({ "username": "reset.target", "password": PASSWORD }),
        )
        .await;

    let refresh = signed_in.data()["refreshToken"]
        .as_str()
        .expect("refreshToken is a string")
        .to_owned();
    let access = signed_in.data()["accessToken"]
        .as_str()
        .expect("accessToken is a string")
        .to_owned();

    // The reset lands in a later second than the token's `iat`, so a check
    // with one-second granularity (`iat` before `users.updated_at`) would
    // refuse the token, and the `200` below would fail as news.
    tokio::time::sleep(std::time::Duration::from_millis(1_500)).await;

    let reset = app
        .post(
            &format!("/api/v1/identity/users/{id}/password"),
            Some(&admin),
            json!({ "password": "a different long password" }),
        )
        .await;

    assert_eq!(reset.status, StatusCode::NO_CONTENT, "{}", reset.body);

    // The target's access token, issued before the reset, still reads the
    // account.
    let me = app.get("/api/v1/auth/me", Some(&access)).await;

    assert_eq!(
        me.status,
        StatusCode::OK,
        "the target's pre-reset access token was refused — the window is closed, \
         so widen the set-password text in identity/handlers.rs and rewrite this \
         test; body {}",
        me.body
    );
    assert_eq!(
        me.body["data"]["id"],
        json!(id),
        "the pre-reset access token read somebody else's account"
    );

    let refreshed = app
        .post(
            "/api/v1/auth/refresh",
            None,
            json!({ "refreshToken": refresh }),
        )
        .await;

    assert_eq!(
        refreshed.status,
        StatusCode::UNAUTHORIZED,
        "the pre-reset refresh token still worked"
    );

    // And the new password is the one that works.
    let with_new = app
        .post(
            "/api/v1/auth/login",
            None,
            json!({ "username": "reset.target", "password": "a different long password" }),
        )
        .await;

    assert_eq!(with_new.status, StatusCode::OK, "{}", with_new.body);
}

/// **The tenant boundary, asserted from outside it** (#204).
///
/// Quarantined from Sprint 3 until 2026-08-27 on decision **D-7**, which
/// deferred per-request tenant resolution: sign-in resolved the configured
/// default tenant for every credential, so no token could carry another
/// tenant and the caller this test needs could not be arranged. **D-18**
/// superseded D-7 on 2026-08-25 — `resolve_for_sign_in` honours a requested
/// code on a multi-tenant deployment — so the condition the `#[ignore]` named
/// is met and the quarantine is gone.
///
/// **The caller holds `identity:user:read` deliberately, and taking that away
/// turns this into a different test.** Without it the route answers `403` at
/// the permission gate, before tenancy is consulted at all, and the assertion
/// below would be green while guarding nothing about tenants. The quarantined
/// body passed `&[]` and had exactly that defect: un-ignored as written it
/// would have read as tenant isolation and asserted the permission check.
///
/// Seen red (coding standard §2.9) against `find_user`'s `tenant_id = $1`
/// weakened to `(tenant_id = $1 OR TRUE)`: the foreign user's record comes
/// back `200` with its username and address in it.
#[tokio::test]
async fn reading_another_tenants_user_by_id_is_not_found() {
    // The tenant code has to reach sign-in, which needs the deployment mode
    // D-7 refused to let anything run in.
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Another Customer").await;
    let reader = fixtures::create_role_with_permissions(
        &app.pool,
        other_tenant,
        "OTHER-TENANT-READER",
        &["identity:user:read"],
    )
    .await;
    fixtures::create_user(
        &app.pool,
        other_tenant,
        "tenant.caller",
        "tenant.caller@other.test",
        PASSWORD,
        &[reader],
    )
    .await;

    let system_user = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "system.subject",
        "system.subject@kelir.test",
        PASSWORD,
        &[],
    )
    .await;

    let token = app.sign_in_to("TNT-002", "tenant.caller", PASSWORD).await;

    let response = app
        .get(
            &format!("/api/v1/identity/users/{system_user}"),
            Some(&token),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::NOT_FOUND,
        "another tenant's user must be invisible, not merely unreadable: {}",
        response.body
    );
}

/// **[#469], for a user's roles.** `replace_user_roles` has the same shape as
/// the role grant, and `uq_user_roles_user_id_role_id_department_id` refused a
/// repeated role the same way: 500. It is refused as a 422 at its own index,
/// on create with the other invalid fields and on update before anything is
/// written.
///
/// [#469]: https://github.com/sujanto-gaws/kelir/issues/469
#[tokio::test]
async fn a_repeated_role_id_is_refused_on_create_and_on_update() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE role_code = 'ROLE-ADMIN'")
        .fetch_one(&app.pool)
        .await
        .expect("the administrator role is seeded");

    let mut body = payload("repeated.roles");
    body["roleIds"] = json!([role.to_string(), role.to_string()]);

    let refused = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    assert_eq!(refused.body["error"]["details"][0]["path"], "roleIds.1");
    assert_eq!(
        refused.body["error"]["details"][0]["code"],
        "DUPLICATE_IN_ARRAY"
    );

    let left_behind: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE username = 'repeated.roles'")
            .fetch_one(&app.pool)
            .await
            .expect("query runs");
    assert_eq!(
        left_behind, 0,
        "a refused create must not leave a user behind"
    );

    // The second subject: the same user with the role once is created.
    let mut once = payload("repeated.roles");
    once["roleIds"] = json!([role.to_string()]);
    let created = app.post("/api/v1/identity/users", Some(&token), once).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id = user_id_of(&app, "repeated.roles").await;
    let refused_update = app
        .put(
            &format!("/api/v1/identity/users/{id}"),
            Some(&token),
            json!({ "roleIds": [role.to_string(), role.to_string()] }),
        )
        .await;
    assert_eq!(
        refused_update.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused_update.body
    );
    assert_eq!(
        refused_update.body["error"]["details"][0]["path"],
        "roleIds.1"
    );

    let grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_roles WHERE user_id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("query runs");
    assert_eq!(
        grants, 1,
        "a refused update must leave the one grant in place"
    );
}

/// The five code points #616 names. None is `char::is_whitespace`, so
/// `str::trim` kept each and a value of them alone was not blank.
const ZERO_WIDTH: [char; 5] = ['\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}', '\u{FEFF}'];

/// `(path, rule, code)` of every detail in a 422 `VALIDATION_ERROR`, in order.
fn placed_details(response: &common::TestResponse) -> Vec<(String, String, String)> {
    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        response.body
    );
    assert_eq!(response.error_code(), Some("VALIDATION_ERROR"));
    response.body["error"]["details"]
        .as_array()
        .expect("details is an array")
        .iter()
        .map(|detail| {
            let text = |key: &str| detail[key].as_str().unwrap_or_default().to_owned();
            (text("path"), text("rule"), text("code"))
        })
        .collect()
}

fn detail(path: &str, rule: &str, code: &str) -> (String, String, String) {
    (path.to_owned(), rule.to_owned(), code.to_owned())
}

/// An address of exactly `length` characters.
fn email_of(length: usize) -> String {
    let domain = "@kelir.test";
    format!("{}{domain}", "e".repeat(length - domain.len()))
}

async fn count_rows(app: &TestApp, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&app.pool)
        .await
        .expect("count runs")
}

/// Rows a refused create must not leave: users, their grants, and the
/// `User.*` audit events.
async fn written_rows(app: &TestApp) -> (i64, i64, i64) {
    (
        count_rows(app, "SELECT count(*) FROM users").await,
        count_rows(app, "SELECT count(*) FROM user_roles").await,
        count_rows(
            app,
            "SELECT count(*) FROM audit_events WHERE event_type LIKE 'User.%'",
        )
        .await,
    )
}

async fn stored_user(app: &TestApp, id: Uuid) -> (String, String, String) {
    sqlx::query_as("SELECT username, email, display_name FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the user exists")
}

/// **[#610]: a username over `users.username VARCHAR(64)` answered 500.** It
/// is a 422 at `username`, naming the bound, padded or not, and no user, no
/// grant and no audit event is written. The positive control is
/// `a_username_of_64_characters_is_created_and_stored_trimmed`.
///
/// [#610]: https://github.com/sujanto-gaws/kelir/issues/610
#[tokio::test]
async fn a_username_over_64_characters_is_refused_and_nothing_is_written() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let before = written_rows(&app).await;

    let long = "u".repeat(65);
    for username in [long.clone(), format!("  {long}  ")] {
        let mut body = payload("long.username");
        body["username"] = json!(username);
        body["roleIds"] = json!([fixtures::ADMIN_ROLE_ID.to_string()]);

        let refused = app.post("/api/v1/identity/users", Some(&token), body).await;
        assert_eq!(
            placed_details(&refused),
            [detail("username", "maxLength", "TOO_LONG")]
        );
        let message = refused.body["error"]["details"][0]["message"]
            .as_str()
            .expect("message");
        assert!(message.contains("64"), "{message}");
    }

    assert_eq!(
        written_rows(&app).await,
        before,
        "a refused create must write no user, no grant and no audit event"
    );
}

/// The positive control for #610's username: exactly 64 characters is
/// created, and 64 padded with whitespace is created and stored as the 64,
/// because the check counts what the store keeps.
#[tokio::test]
async fn a_username_of_64_characters_is_created_and_stored_trimmed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (sent, stored) in [
        ("a".repeat(64), "a".repeat(64)),
        (format!("  {}  ", "b".repeat(64)), "b".repeat(64)),
    ] {
        let mut body = payload("placeholder");
        body["username"] = json!(sent);
        body["email"] = json!(format!("{}@kelir.test", &stored[..1]));

        let created = app.post("/api/v1/identity/users", Some(&token), body).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

        let id = user_id_of(&app, &stored).await;
        assert_eq!(stored_user(&app, id).await.0, stored);
    }
}

/// **[#610]: `email` and `displayName` had no length check.** One over each
/// column is a 422 at the field and writes nothing; exactly at each column,
/// padded, is created and stored trimmed. A display name is counted in
/// characters: 200 of `é` is 400 bytes.
///
/// [#610]: https://github.com/sujanto-gaws/kelir/issues/610
#[tokio::test]
async fn an_email_or_display_name_over_its_column_is_refused_on_create() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let before = written_rows(&app).await;

    let mut long_email = payload("long.email");
    long_email["email"] = json!(email_of(321));
    assert_eq!(
        placed_details(
            &app.post("/api/v1/identity/users", Some(&token), long_email)
                .await
        ),
        [detail("email", "maxLength", "TOO_LONG")]
    );

    let mut long_name = payload("long.name");
    long_name["displayName"] = json!("é".repeat(201));
    assert_eq!(
        placed_details(
            &app.post("/api/v1/identity/users", Some(&token), long_name)
                .await
        ),
        [detail("displayName", "maxLength", "TOO_LONG")]
    );

    assert_eq!(written_rows(&app).await, before);

    let mut at_bounds = payload("at.bounds");
    at_bounds["email"] = json!(format!(" {} ", email_of(320)));
    at_bounds["displayName"] = json!(format!("\u{00A0}{}\u{00A0}", "é".repeat(200)));
    let created = app
        .post("/api/v1/identity/users", Some(&token), at_bounds)
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id = user_id_of(&app, "at.bounds").await;
    let (_, email, display_name) = stored_user(&app, id).await;
    assert_eq!(email, email_of(320));
    assert_eq!(display_name, "é".repeat(200));
}

/// **[#610]: one request, three long fields, three details** in field order,
/// as `creating_a_user_reports_every_invalid_field_at_once` holds for the
/// other refusals. A long username with a space in it is `TOO_LONG`, not
/// `INVALID_FORMAT`: blank, then length, then characters.
///
/// [#610]: https://github.com/sujanto-gaws/kelir/issues/610
#[tokio::test]
async fn every_long_user_field_is_reported_at_once_in_field_order() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let refused = app
        .post(
            "/api/v1/identity/users",
            Some(&token),
            json!({
                "username": format!("long name{}", "u".repeat(56)),
                "email": email_of(321),
                "password": PASSWORD,
                "displayName": "d".repeat(201),
            }),
        )
        .await;

    assert_eq!(
        placed_details(&refused),
        [
            detail("username", "maxLength", "TOO_LONG"),
            detail("email", "maxLength", "TOO_LONG"),
            detail("displayName", "maxLength", "TOO_LONG"),
        ]
    );
}

/// **[#610], the update route.** `PUT /identity/users/{id}` checked no field:
/// a blank display name was stored, and an over-long email or display name
/// answered 500. A present field is now held to the create rules, and a
/// refusal leaves the stored row as it was. An absent field is left alone,
/// and each bound exactly is accepted and stored trimmed.
///
/// [#610]: https://github.com/sujanto-gaws/kelir/issues/610
#[tokio::test]
async fn an_update_holds_a_present_email_and_display_name_to_the_create_rules() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = app
        .post("/api/v1/identity/users", Some(&token), payload("edited"))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = user_id_of(&app, "edited").await;
    let original = stored_user(&app, id).await;
    let uri = format!("/api/v1/identity/users/{id}");

    let mut cases = vec![
        (
            json!({ "email": email_of(321) }),
            detail("email", "maxLength", "TOO_LONG"),
        ),
        (
            json!({ "email": "" }),
            detail("email", "format", "INVALID_FORMAT"),
        ),
        (
            json!({ "displayName": "" }),
            detail("displayName", "required", "REQUIRED"),
        ),
        (
            json!({ "displayName": " \t " }),
            detail("displayName", "required", "REQUIRED"),
        ),
        (
            json!({ "displayName": "d".repeat(201) }),
            detail("displayName", "maxLength", "TOO_LONG"),
        ),
    ];
    for c in ZERO_WIDTH {
        cases.push((
            json!({ "displayName": c.to_string() }),
            detail("displayName", "required", "REQUIRED"),
        ));
    }

    for (body, expected) in cases {
        let refused = app.put(&uri, Some(&token), body.clone()).await;
        assert_eq!(placed_details(&refused), [expected], "{body}");
        assert_eq!(
            stored_user(&app, id).await,
            original,
            "a refused update must leave the user as it was: {body}"
        );
    }

    let renamed = "é".repeat(200);
    let updated = app
        .put(
            &uri,
            Some(&token),
            json!({
                "email": format!(" {} ", email_of(320)),
                "displayName": format!("\u{3000}{renamed}\u{3000}"),
            }),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    assert_eq!(
        stored_user(&app, id).await,
        (original.0.clone(), email_of(320), renamed.clone())
    );

    // Absent fields are left as they are.
    let untouched = app
        .put(&uri, Some(&token), json!({ "status": "ACTIVE" }))
        .await;
    assert_eq!(untouched.status, StatusCode::OK, "{}", untouched.body);
    assert_eq!(
        stored_user(&app, id).await,
        (original.0, email_of(320), renamed)
    );
}

/// **[#616]: a username or display name of zero-width characters alone is
/// blank.** `str::trim` kept each of the five, so the username was refused
/// for its characters rather than as missing, and the display name was
/// stored. Each is now `REQUIRED` at its own path, alone, and nothing is
/// written.
///
/// [#616]: https://github.com/sujanto-gaws/kelir/issues/616
#[tokio::test]
async fn a_username_or_display_name_of_zero_width_characters_is_required() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let before = written_rows(&app).await;

    for c in ZERO_WIDTH {
        let mut blank_username = payload("zero.width");
        blank_username["username"] = json!(format!("{c}{c}"));
        assert_eq!(
            placed_details(
                &app.post("/api/v1/identity/users", Some(&token), blank_username)
                    .await
            ),
            [detail("username", "required", "REQUIRED")],
            "U+{:04X}",
            c as u32
        );

        let mut blank_name = payload("zero.width");
        blank_name["displayName"] = json!(format!(" {c} "));
        assert_eq!(
            placed_details(
                &app.post("/api/v1/identity/users", Some(&token), blank_name)
                    .await
            ),
            [detail("displayName", "required", "REQUIRED")],
            "U+{:04X}",
            c as u32
        );
    }

    assert_eq!(written_rows(&app).await, before);
}

/// **[#610] and [#616] on the tenant route.** A tenant's first administrator
/// is created by `provision_tenant_identity`, which runs the create-user rules
/// and reports them under `administrator.*`, the paths the tenant form has.
/// The long fields and the zero-width blanks are refused there too, and the
/// tenant is not created.
///
/// [#610]: https://github.com/sujanto-gaws/kelir/issues/610
/// [#616]: https://github.com/sujanto-gaws/kelir/issues/616
#[tokio::test]
async fn the_first_administrators_fields_are_bounded_under_its_own_paths() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let tenant = |administrator: serde_json::Value| {
        json!({
            "tenantCode": "BOUNDED",
            "name": "Bounded Limited",
            "administrator": administrator,
        })
    };

    let long = app
        .post(
            "/api/v1/organization/tenants",
            Some(&token),
            tenant(json!({
                "username": "a".repeat(65),
                "email": email_of(321),
                "displayName": "d".repeat(201),
                "password": PASSWORD,
            })),
        )
        .await;
    assert_eq!(
        placed_details(&long),
        [
            detail("administrator.username", "maxLength", "TOO_LONG"),
            detail("administrator.email", "maxLength", "TOO_LONG"),
            detail("administrator.displayName", "maxLength", "TOO_LONG"),
        ]
    );

    let blank = app
        .post(
            "/api/v1/organization/tenants",
            Some(&token),
            tenant(json!({
                "username": "\u{200B}",
                "email": "bounded@kelir.test",
                "displayName": "\u{FEFF}",
                "password": PASSWORD,
            })),
        )
        .await;
    assert_eq!(
        placed_details(&blank),
        [
            detail("administrator.username", "required", "REQUIRED"),
            detail("administrator.displayName", "required", "REQUIRED"),
        ]
    );

    let tenants: i64 =
        sqlx::query_scalar("SELECT count(*) FROM tenants WHERE tenant_code = 'BOUNDED'")
            .fetch_one(&app.pool)
            .await
            .expect("count runs");
    assert_eq!(tenants, 0, "a refused tenant must not be created");
}

/// **[#610]: an update is refused for its body before the user is read.**
/// `update_user` runs `validate_update_user` before `find_user`, and the 422
/// description says "checked before the user is read": a body that would be
/// refused, sent to an id that names no user, is a 422 for the body and not a
/// 404 for the id. The control is the same id with a valid body: 404.
///
/// [#610]: https://github.com/sujanto-gaws/kelir/issues/610
#[tokio::test]
async fn an_invalid_update_is_refused_before_the_user_is_looked_up() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let uri = format!("/api/v1/identity/users/{}", Uuid::now_v7());

    let refused = app
        .put(
            &uri,
            Some(&token),
            json!({ "email": email_of(321), "displayName": "\u{200B}" }),
        )
        .await;
    assert_eq!(
        placed_details(&refused),
        [
            detail("email", "maxLength", "TOO_LONG"),
            detail("displayName", "required", "REQUIRED"),
        ]
    );

    let missing = app
        .put(&uri, Some(&token), json!({ "displayName": "Renamed" }))
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND, "{}", missing.body);
}

// ---------------------------------------------------------------------------
// #795: a user edit audits the stored row
// ---------------------------------------------------------------------------

/// A department in the administrator's tenant, for a user to be placed in.
async fn department(app: &TestApp, code: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name) VALUES ($1, $2, $3, $3)",
    )
    .bind(id)
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("insert the department");
    id
}

/// An empty role in the administrator's tenant, to be granted.
async fn grantable_role(app: &TestApp, code: &str) -> Uuid {
    fixtures::create_role_with_permissions(&app.pool, fixtures::SYSTEM_TENANT_ID, code, &[]).await
}

/// The six fields a `User.Updated` half holds, as the stored row has them,
/// for a user who is not locked out (`lockedUntil` null, #1060).
/// `roleIds` is compared as a set: [`normalized`] sorts both sides.
fn user_row(
    email: &str,
    display_name: &str,
    status: &str,
    department_id: Option<Uuid>,
    role_ids: &[Uuid],
) -> serde_json::Value {
    normalized(json!({
        "email": email,
        "displayName": display_name,
        "status": status,
        "departmentId": department_id,
        "roleIds": role_ids,
        "lockedUntil": null,
    }))
}

/// `value` with its `roleIds` sorted, so the order grants are read in does
/// not decide the comparison.
fn normalized(mut value: serde_json::Value) -> serde_json::Value {
    if let Some(roles) = value.get_mut("roleIds").and_then(|r| r.as_array_mut()) {
        roles.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
    }
    value
}

/// Every `User.Updated` row for `id`, oldest first, as `(old, new)`.
async fn user_updates(app: &TestApp, id: Uuid) -> Vec<(serde_json::Value, serde_json::Value)> {
    let rows: Vec<(Option<serde_json::Value>, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT old_value_json, new_value_json FROM audit_events
         WHERE event_type = 'User.Updated' AND object_id = $1
         ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .expect("read the audit rows");
    rows.into_iter()
        .map(|(old, new)| {
            (
                normalized(old.unwrap_or_default()),
                normalized(new.unwrap_or_default()),
            )
        })
        .collect()
}

/// PUTs `body` to the user and returns the `User.Updated` row it wrote,
/// asserting it wrote exactly one.
async fn edited(
    app: &TestApp,
    token: &str,
    id: Uuid,
    body: serde_json::Value,
) -> (serde_json::Value, serde_json::Value) {
    let before = user_updates(app, id).await.len();
    let response = app
        .put(
            &format!("/api/v1/identity/users/{id}"),
            Some(token),
            body.clone(),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{body}: {}", response.body);
    let mut rows = user_updates(app, id).await;
    assert_eq!(
        rows.len(),
        before + 1,
        "an edit writes one User.Updated row: {body}"
    );
    rows.pop().expect("the row just counted")
}

/// **[#795]: a partial edit audits the stored row, before and after.** Both
/// halves hold the five fields an edit can change, as the row has them: a
/// field the edit did not send is its stored value, not `null`, and a value
/// the edit sent padded is audited as stored, trimmed. A `new_value` built
/// from the request fails each edit here: it holds `null` for the unsent
/// fields, the untrimmed value, and no department or roles.
///
/// [#795]: https://github.com/sujanto-gaws/kelir/issues/795
#[tokio::test]
async fn a_partial_user_edit_audits_the_stored_row_before_and_after() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let place = department(&app, "AUD-795-PLACE").await;
    let role = grantable_role(&app, "ROLE-AUD-795-HELD").await;

    let mut body = payload("audited.edit");
    body["departmentId"] = json!(place);
    body["roleIds"] = json!([role]);
    let created = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = user_id_of(&app, "audited.edit").await;
    let email = "audited.edit@kelir.test";

    let (old, new) = edited(
        &app,
        &token,
        id,
        json!({ "displayName": "  Renamed Person  " }),
    )
    .await;
    assert_eq!(
        old,
        user_row(email, "Test Person", "ACTIVE", Some(place), &[role])
    );
    assert_eq!(
        new,
        user_row(email, "Renamed Person", "ACTIVE", Some(place), &[role]),
        "new_value is the stored row: the unsent fields as they are, the name trimmed"
    );

    let (old, new) = edited(
        &app,
        &token,
        id,
        json!({ "email": " moved@kelir.test ", "status": "LOCKED" }),
    )
    .await;
    assert_eq!(
        old,
        user_row(email, "Renamed Person", "ACTIVE", Some(place), &[role]),
        "old_value is the row the previous edit stored"
    );
    assert_eq!(
        new,
        user_row(
            "moved@kelir.test",
            "Renamed Person",
            "LOCKED",
            Some(place),
            &[role]
        )
    );
}

/// **[#1060]: an administrator's unlock is audited.** Setting `status` to
/// `ACTIVE` clears a failed-login lockout, and `User.Updated` had no
/// `lockedUntil`, so the unlock was audited with equal halves. The halves now
/// carry the stored `lockedUntil`, raw, as `GET` shows it: the time and then
/// null for the unlock, and the same time in both for an edit that leaves the
/// lock alone, whether it sends no status or a status other than `ACTIVE`.
///
/// **Seen red on `main`** (6b60454): no `lockedUntil` in either half.
///
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
#[tokio::test]
async fn an_unlock_audits_the_lockout_it_cleared() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let created = app
        .post(
            "/api/v1/identity/users",
            Some(&token),
            payload("audited.unlock"),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = user_id_of(&app, "audited.unlock").await;
    let uri = format!("/api/v1/identity/users/{id}");

    sqlx::query("UPDATE users SET locked_until = now() + interval '1 hour' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("lock the user out");
    let shown = app.get(&uri, Some(&token)).await.body["data"]["lockedUntil"].clone();
    assert!(shown.is_string(), "GET shows the lockout: {shown}");

    for body in [
        json!({ "displayName": "Still Locked Out" }),
        json!({ "status": "LOCKED" }),
        json!({ "status": "INACTIVE" }),
    ] {
        let (old, new) = edited(&app, &token, id, body.clone()).await;
        assert_eq!(
            (&old["lockedUntil"], &new["lockedUntil"]),
            (&shown, &shown),
            "{body} leaves the lockout"
        );
    }

    let (old, new) = edited(&app, &token, id, json!({ "status": "ACTIVE" })).await;
    assert_eq!(old["lockedUntil"], shown, "the lockout the unlock cleared");
    assert_eq!(new["lockedUntil"], serde_json::Value::Null, "{new}");
    let now = app.get(&uri, Some(&token)).await.body["data"]["lockedUntil"].clone();
    assert_eq!(now, serde_json::Value::Null, "the unlock was stored");
}

/// **[#795]: placing a user in a department, taking them out of it and
/// replacing their roles each audit.** None of the three was in the
/// `User.Updated` row before, so a role grant left no trace in the trail,
/// unlike a role's own permission change (FR-AUD-002).
///
/// [#795]: https://github.com/sujanto-gaws/kelir/issues/795
#[tokio::test]
async fn a_department_set_and_cleared_and_roles_replaced_each_audit() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let place = department(&app, "AUD-795-DEPT").await;
    let first = grantable_role(&app, "ROLE-AUD-795-FIRST").await;
    let second = grantable_role(&app, "ROLE-AUD-795-SECOND").await;
    let third = grantable_role(&app, "ROLE-AUD-795-THIRD").await;

    let mut body = payload("audited.placement");
    body["roleIds"] = json!([first]);
    let created = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = user_id_of(&app, "audited.placement").await;
    let email = "audited.placement@kelir.test";
    let row = |department: Option<Uuid>, roles: &[Uuid]| {
        user_row(email, "Test Person", "ACTIVE", department, roles)
    };

    let set = edited(&app, &token, id, json!({ "departmentId": place })).await;
    assert_eq!(
        set,
        (row(None, &[first]), row(Some(place), &[first])),
        "setting a department is audited"
    );

    let cleared = edited(&app, &token, id, json!({ "departmentId": null })).await;
    assert_eq!(
        cleared,
        (row(Some(place), &[first]), row(None, &[first])),
        "clearing a department is audited"
    );

    let replaced = edited(&app, &token, id, json!({ "roleIds": [second, third] })).await;
    assert_eq!(
        replaced,
        (row(None, &[first]), row(None, &[second, third])),
        "replacing the roles is audited"
    );

    let emptied = edited(&app, &token, id, json!({ "roleIds": [] })).await;
    assert_eq!(
        emptied,
        (row(None, &[second, third]), row(None, &[])),
        "taking every role away is audited"
    );
}

/// **[#795]: a user's creation audits the row it stored.** `User.Created`'s
/// `new_value` held the request: the address untrimmed, and no display
/// name, status or department. It is now the same five fields `User.Updated`
/// holds, as stored, with the username. A `new_value` built from the request
/// again fails here on the padded address and name and on the department.
///
/// [#795]: https://github.com/sujanto-gaws/kelir/issues/795
#[tokio::test]
async fn a_user_creation_audits_the_stored_row() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let place = department(&app, "AUD-795-CREATE").await;
    let first = grantable_role(&app, "ROLE-AUD-795-CREATE-A").await;
    let second = grantable_role(&app, "ROLE-AUD-795-CREATE-B").await;

    let mut body = payload("audited.create");
    body["email"] = json!("  audited.create@kelir.test  ");
    body["displayName"] = json!("\u{3000}Created Person\u{3000}");
    body["departmentId"] = json!(place);
    body["roleIds"] = json!([second, first]);
    let created = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = user_id_of(&app, "audited.create").await;

    let rows: Vec<(Option<serde_json::Value>, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT old_value_json, new_value_json FROM audit_events
         WHERE event_type = 'User.Created' AND object_id = $1",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .expect("read the audit rows");
    assert_eq!(rows.len(), 1, "a creation writes one User.Created row");
    let (old, new) = rows.into_iter().next().expect("the row just counted");

    let mut expected = user_row(
        "audited.create@kelir.test",
        "Created Person",
        "ACTIVE",
        Some(place),
        &[first, second],
    );
    expected["username"] = json!("audited.create");
    assert_eq!(old, None, "a creation has no before");
    assert_eq!(
        normalized(new.unwrap_or_default()),
        expected,
        "new_value is the stored row: trimmed, with its department and roles"
    );
}

// ---------------------------------------------------------------------------
// #795, the independent pass: races, refusals and the order roles are read in
// ---------------------------------------------------------------------------

/// How many requests wait on a row lock of `users` now.
async fn waiting_on_users(app: &TestApp) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity
         WHERE datname = current_database() AND wait_event_type = 'Lock'
           AND query ~* '\\musers\\M'",
    )
    .fetch_one(&app.pool)
    .await
    .expect("read pg_stat_activity")
}

/// A user created in `place` with `roles`, by its username.
async fn placed_user(app: &TestApp, token: &str, name: &str, place: Uuid, roles: &[Uuid]) -> Uuid {
    let mut body = payload(name);
    body["departmentId"] = json!(place);
    body["roleIds"] = json!(roles);
    let created = app.post("/api/v1/identity/users", Some(token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    user_id_of(app, name).await
}

/// `token`'s PUT of `body` to the user, spawned so that it can wait on a lock.
fn spawn_edit(
    app: &std::sync::Arc<TestApp>,
    token: &str,
    id: Uuid,
    body: serde_json::Value,
) -> tokio::task::JoinHandle<common::TestResponse> {
    let (app, token) = (std::sync::Arc::clone(app), token.to_owned());
    tokio::spawn(async move {
        let uri = format!("/api/v1/identity/users/{id}");
        app.put(&uri, Some(&token), body).await
    })
}

/// **#795 (a): two edits of one user at once audit one history.** The test
/// holds the user's row `FOR SHARE`, which both edits' locks conflict with,
/// until both wait on it. The edit that goes first audits the original row as
/// its "before"; the other audits exactly the row the first committed, never
/// the original and never a mix. A "before" read ahead of the lock, as it was
/// until #795, gives both edits the original.
///
/// The chain is not asserted: `audit::record` reads the tenant's last hash
/// with no lock, so two audit writes at once can link to the same row. That
/// is not #795's, and is reported with this pass.
#[tokio::test]
async fn two_edits_of_one_user_at_once_audit_one_history() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let place = department(&app, "AUD-795-RACE").await;
    let first = grantable_role(&app, "ROLE-AUD-795-RACE-A").await;
    let second = grantable_role(&app, "ROLE-AUD-795-RACE-B").await;
    let id = placed_user(&app, &token, "audited.race", place, &[first]).await;

    let mut holder = app.pool.begin().await.expect("begin the holder");
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR SHARE")
        .bind(id)
        .execute(&mut *holder)
        .await
        .expect("hold the user's row");
    let edits = [
        spawn_edit(&app, &token, id, json!({ "displayName": "Raced Name" })),
        spawn_edit(
            &app,
            &token,
            id,
            json!({ "email": "raced@kelir.test", "roleIds": [second] }),
        ),
    ];
    let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
    while waiting_on_users(&app).await < 2 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "both edits should wait on the row"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    holder.rollback().await.expect("release the user's row");
    for edit in edits {
        let answered = tokio::time::timeout(common::gate::PATIENCE, edit)
            .await
            .expect("an edit never answered")
            .expect("an edit panicked");
        assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    }

    let original = user_row(
        "audited.race@kelir.test",
        "Test Person",
        "ACTIVE",
        Some(place),
        &[first],
    );
    let rows = user_updates(&app, id).await;
    assert_eq!(rows.len(), 2, "each edit writes one User.Updated row");
    let earlier = rows
        .iter()
        .position(|(old, _)| *old == original)
        .expect("one edit's before is the original row");
    let (later_old, later_new) = &rows[1 - earlier];
    assert_eq!(
        later_old, &rows[earlier].1,
        "the later before is the earlier after"
    );
    assert_eq!(
        later_new,
        &user_row(
            "raced@kelir.test",
            "Raced Name",
            "ACTIVE",
            Some(place),
            &[second]
        ),
        "the later after holds both edits"
    );
}

/// **#795 (g): the edit's lock does not wait on a write the user is making.**
/// A write by the user stamps them as its actor, and the stamp's foreign key
/// holds their row `FOR KEY SHARE` until it commits. `FOR NO KEY UPDATE` does
/// not conflict with that; `FOR UPDATE` would (record 23 §5.1).
#[tokio::test]
async fn editing_a_user_does_not_wait_on_a_write_the_user_is_making() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let place = department(&app, "AUD-795-KEYSHARE").await;
    let id = placed_user(&app, &token, "audited.keyshare", place, &[]).await;

    let mut stamping = app.pool.begin().await.expect("begin the user's write");
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR KEY SHARE")
        .bind(id)
        .execute(&mut *stamping)
        .await
        .expect("hold the row as a stamping key does");
    let edit = spawn_edit(&app, &token, id, json!({ "displayName": "Not Held" }));
    let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
    while !edit.is_finished() {
        assert_eq!(
            waiting_on_users(&app).await,
            0,
            "the edit waits on the user's write"
        );
        assert!(
            tokio::time::Instant::now() < deadline,
            "the edit never answered"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let answered = edit.await.expect("the edit panicked");
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    stamping.rollback().await.expect("end the user's write");
}

/// **#795 (b), (c) and (f): what an edit that changes nothing, a refused edit
/// and a refused creation audit.** An edit that sends nothing, or every field
/// at its stored value, writes one row with equal halves; the catalogue does
/// not say so, and this pins today's behaviour. An unknown department, an
/// unknown role, a repeated role or another user's address is refused with
/// the address change beside it undone and no row written. A creation refused
/// for a taken username or address, or an unknown role, writes no
/// `User.Created` row and no user.
#[tokio::test]
async fn a_user_edit_that_changes_nothing_or_is_refused_audits_as_stored() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let place = department(&app, "AUD-795-REFUSED").await;
    let role = grantable_role(&app, "ROLE-AUD-795-REFUSED").await;
    let id = placed_user(&app, &token, "audited.refused", place, &[role]).await;
    placed_user(&app, &token, "audited.other", place, &[]).await;
    let email = "audited.refused@kelir.test";
    let stored = user_row(email, "Test Person", "ACTIVE", Some(place), &[role]);

    let unknown = Uuid::now_v7();
    for body in [
        json!({ "email": "moved@kelir.test", "departmentId": unknown }),
        json!({ "email": "moved@kelir.test", "roleIds": [unknown] }),
        json!({ "email": "moved@kelir.test", "roleIds": [role, role] }),
        json!({ "email": "audited.other@kelir.test", "displayName": "Moved" }),
    ] {
        let uri = format!("/api/v1/identity/users/{id}");
        let refused = app.put(&uri, Some(&token), body.clone()).await;
        assert!(!refused.status.is_success(), "{body}: {}", refused.body);
        assert!(
            user_updates(&app, id).await.is_empty(),
            "{body} was audited"
        );
    }

    // The empty edit's "before" is the stored row: none of the above changed it.
    let empty = edited(&app, &token, id, json!({})).await;
    assert_eq!(empty, (stored.clone(), stored.clone()), "an empty edit");
    let same = json!({
        "email": email, "displayName": "Test Person", "status": "ACTIVE",
        "departmentId": place, "roleIds": [role],
    });
    let resent = edited(&app, &token, id, same).await;
    assert_eq!(
        resent,
        (stored.clone(), stored),
        "every field at its stored value"
    );

    let created = "SELECT count(*) FROM audit_events WHERE event_type = 'User.Created'";
    let (audited, users) = (
        count_rows(&app, created).await,
        count_rows(&app, "SELECT count(*) FROM users").await,
    );
    let mut taken_name = payload("audited.refused");
    taken_name["email"] = json!("fresh@kelir.test");
    let mut taken_email = payload("audited.fresh");
    taken_email["email"] = json!(format!(" {email} "));
    let mut unknown_role = payload("audited.fresher");
    unknown_role["roleIds"] = json!([unknown]);
    for body in [taken_name, taken_email, unknown_role] {
        let refused = app
            .post("/api/v1/identity/users", Some(&token), body.clone())
            .await;
        assert!(!refused.status.is_success(), "{body}: {}", refused.body);
    }
    assert_eq!(
        count_rows(&app, created).await,
        audited,
        "a refused creation was audited"
    );
    assert_eq!(count_rows(&app, "SELECT count(*) FROM users").await, users);
}

/// **#795 (d): `roleIds` is the stored set in role-code order.** The roles are
/// made so that their code order, their id order and the request's order all
/// differ. A `roleIds` copied from the request, even merged over the stored
/// row and trimmed, fails here; the builder's tests sort both sides.
#[tokio::test]
async fn the_audited_roles_are_the_stored_set_in_role_code_order() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let c = grantable_role(&app, "ROLE-AUD-795-ORD-C").await;
    let b = grantable_role(&app, "ROLE-AUD-795-ORD-B").await;
    let a = grantable_role(&app, "ROLE-AUD-795-ORD-A").await;
    let place = department(&app, "AUD-795-ORDER").await;
    let id = placed_user(&app, &token, "audited.order", place, &[b, c, a]).await;
    edited(&app, &token, id, json!({ "roleIds": [c, a] })).await;

    let halves: Vec<(Option<serde_json::Value>, serde_json::Value)> = sqlx::query_as(
        "SELECT old_value_json -> 'roleIds', new_value_json -> 'roleIds' FROM audit_events
         WHERE object_id = $1 AND event_type IN ('User.Created', 'User.Updated')
         ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .expect("read the audit rows");
    assert_eq!(
        halves,
        [
            (None, json!([a, b, c])),
            (Some(json!([a, b, c])), json!([a, c]))
        ]
    );
}

// ---------------------------------------------------------------------------
// #911: a department deleted under a user's placement
// ---------------------------------------------------------------------------

/// A transaction on its own connection, and that connection's backend pid,
/// for a test to hold a lock with and to find who waits on it.
async fn holder(app: &TestApp) -> (sqlx::Transaction<'static, sqlx::Postgres>, i32) {
    let mut holder = app.pool.begin().await.expect("begin the holder");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .expect("read the holder's pid");
    (holder, pid)
}

/// The pid and statement of the request `blocker` holds up, polled until
/// there is one. A request that answers first was never made to wait, and
/// fails here saying so.
async fn held_up(
    app: &TestApp,
    blocker: i32,
    running: &tokio::task::JoinHandle<common::TestResponse>,
    what: &str,
) -> (i32, String) {
    let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
    loop {
        if let Some(blocked) = common::lock_wait(&app.pool, blocker).await {
            return blocked;
        }
        assert!(!running.is_finished(), "{what} finished without waiting");
        assert!(
            tokio::time::Instant::now() < deadline,
            "{what} was never seen waiting"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// `token`'s request, spawned so that it can wait on a lock: a POST of `body`
/// to the users, or a PUT of it to the user `edit` names.
fn spawn_placement(
    app: &std::sync::Arc<TestApp>,
    token: &str,
    edit: Option<Uuid>,
    body: serde_json::Value,
) -> tokio::task::JoinHandle<common::TestResponse> {
    let (app, token) = (std::sync::Arc::clone(app), token.to_owned());
    tokio::spawn(async move {
        match edit {
            Some(id) => {
                let uri = format!("/api/v1/identity/users/{id}");
                app.put(&uri, Some(&token), body).await
            }
            None => app.post("/api/v1/identity/users", Some(&token), body).await,
        }
    })
}

/// The department of the user by that username: `None` when there is no
/// such user, `Some(None)` when they are in none.
async fn department_of(app: &TestApp, username: &str) -> Option<Option<Uuid>> {
    sqlx::query_scalar("SELECT department_id FROM users WHERE username = $1")
        .bind(username)
        .fetch_optional(&app.pool)
        .await
        .expect("read the user's department")
}

/// The body that places a user in `department`: a whole create payload for
/// `username`, or, for an edit, the department alone.
fn placement(edit: Option<Uuid>, username: &str, department: Uuid) -> serde_json::Value {
    match edit {
        Some(_) => json!({ "departmentId": department }),
        None => {
            let mut body = payload(username);
            body["departmentId"] = json!(department);
            body
        }
    }
}

/// `token`'s DELETE of `uri`, spawned so that it can wait on a lock.
fn spawn_delete(
    app: &std::sync::Arc<TestApp>,
    token: &str,
    uri: String,
) -> tokio::task::JoinHandle<common::TestResponse> {
    let (app, token) = (std::sync::Arc::clone(app), token.to_owned());
    tokio::spawn(async move { app.delete(&uri, Some(&token)).await })
}

/// `running`'s answer, failing the test if it never comes.
async fn answer(
    running: tokio::task::JoinHandle<common::TestResponse>,
    what: &str,
) -> common::TestResponse {
    tokio::time::timeout(common::gate::PATIENCE, running)
        .await
        .unwrap_or_else(|_| panic!("{what} never answered"))
        .unwrap_or_else(|error| panic!("{what} panicked: {error}"))
}

/// A `204 No Content`: no body, so no envelope.
fn assert_no_content(response: &common::TestResponse, what: &str) {
    assert_eq!(
        response.status,
        StatusCode::NO_CONTENT,
        "{what}: {}",
        response.body
    );
    assert!(
        response.body.is_null() || response.body == json!(""),
        "{what} answered a body: {}",
        response.body
    );
}

/// The error envelope `{success: false, error: {code, message, details}}`.
fn assert_refused(response: &common::TestResponse, status: StatusCode, code: &str, what: &str) {
    assert_eq!(response.status, status, "{what}: {}", response.body);
    assert_eq!(
        response.body["success"],
        json!(false),
        "{what}: {}",
        response.body
    );
    assert_eq!(
        response.error_code(),
        Some(code),
        "{what}: {}",
        response.body
    );
    assert!(
        response.body["error"]["message"].is_string(),
        "{what}: {}",
        response.body
    );
}

async fn department_is_live(app: &TestApp, id: Uuid) -> bool {
    sqlx::query_scalar("SELECT deleted_at IS NULL FROM departments WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("read the department")
}

/// **[#911] criteria 4 and 6, Race A, the delete first, both through the
/// API.** The department delete takes its `FOR UPDATE` and is then held at
/// its count of employee profiles, which the holder has locked away. A user
/// create, and an edit, placing a user in the department then come in and
/// wait on the delete's row lock. Released, the delete counts no user and
/// answers 204, and the placement, whose `FOR KEY SHARE` read now finds the
/// department deleted, answers 422 at `departmentId` with nothing written.
///
/// **Seen red** with the check on the pool and the foreign key the only
/// lock: the key waited on the delete, then passed a department it reads no
/// `deleted_at` of, and the create answered 201 and the edit 200 with the
/// user in the deleted department.
///
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
#[tokio::test]
async fn a_placement_behind_a_department_delete_is_refused_and_the_delete_goes_through() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let staying = department(&app, "B1-911-STAYING").await;
    let edited_user = placed_user(&app, &token, "placed.911.edit", staying, &[]).await;

    for (what, edit, username) in [
        ("the create", None, "placed.911.create"),
        ("the edit", Some(edited_user), "placed.911.edit"),
    ] {
        let leaving = department(&app, &format!("B1-911-LEAVING-{username}")).await;
        let before = written_rows(&app).await;

        let (mut holding, holder_pid) = holder(&app).await;
        sqlx::query("LOCK TABLE mdm_employee_profiles IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *holding)
            .await
            .expect("hold the employee profiles");
        let deleting = spawn_delete(
            &app,
            &token,
            format!("/api/v1/organization/departments/{leaving}"),
        );
        let (deleter, counting) = held_up(&app, holder_pid, &deleting, "the delete").await;
        assert!(
            counting.contains("mdm_employee_profiles"),
            "the delete was held somewhere other than its count: {counting}"
        );

        let placing = spawn_placement(&app, &token, edit, placement(edit, username, leaving));
        let (_, waiting) = held_up(&app, deleter, &placing, what).await;
        holding
            .rollback()
            .await
            .expect("release the employee profiles");

        let deleted = answer(deleting, "the delete").await;
        let placed = answer(placing, what).await;

        assert_eq!(
            placed_details(&placed),
            [detail("departmentId", "exists", "NOT_FOUND")],
            "{what} was placed in a department deleted while it waited on {waiting}"
        );
        assert_refused(
            &placed,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
            what,
        );
        assert!(
            waiting.contains("departments") && waiting.contains("FOR KEY SHARE"),
            "{what} waited somewhere other than its department read: {waiting}"
        );
        assert_no_content(&deleted, "the delete");
        assert!(!department_is_live(&app, leaving).await);

        let expected = edit.map(|_| Some(staying));
        assert_eq!(
            department_of(&app, username).await,
            expected,
            "{what} wrote the placement"
        );
        assert_eq!(written_rows(&app).await, before, "{what} wrote a row");
    }
    assert!(
        user_updates(&app, edited_user).await.is_empty(),
        "the refused edit was audited"
    );
}

/// **[#911]: the issue's staging, with both requests through the API.** The
/// holder takes `users` in `SHARE` mode, so the placement waits at its write
/// to `users`, after its department check. A department delete then comes in.
/// The placement holds the department `FOR KEY SHARE` from its check to its
/// commit, so the delete's `FOR UPDATE` waits on it, then counts the user the
/// placement committed and is refused: the user stays in a live department.
///
/// **Seen red** with the check on the pool: the delete counted no user and
/// answered 204, and the placement then answered 201 and 200 with the user
/// in the deleted department.
///
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
#[tokio::test]
async fn a_department_delete_waits_on_a_placement_in_flight() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let home = department(&app, "B1-911-HOME").await;
    let edited_user = placed_user(&app, &token, "inflight.911.edit", home, &[]).await;

    for (what, edit, username) in [
        ("the create", None, "inflight.911.create"),
        ("the edit", Some(edited_user), "inflight.911.edit"),
    ] {
        let target = department(&app, &format!("B1-911-TARGET-{username}")).await;

        let (mut holding, holder_pid) = holder(&app).await;
        sqlx::query("LOCK TABLE users IN SHARE MODE")
            .execute(&mut *holding)
            .await
            .expect("hold the users");
        let placing = spawn_placement(&app, &token, edit, placement(edit, username, target));
        let (placer, statement) = held_up(&app, holder_pid, &placing, what).await;
        assert!(
            statement.contains("users"),
            "{what} waited somewhere other than its write to users: {statement}"
        );

        let deleting = {
            let (app, token) = (std::sync::Arc::clone(&app), token.clone());
            tokio::spawn(async move {
                let uri = format!("/api/v1/organization/departments/{target}");
                app.delete(&uri, Some(&token)).await
            })
        };
        let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
        let delete_waited = loop {
            if common::lock_wait(&app.pool, placer).await.is_some() {
                break true;
            }
            if deleting.is_finished() || tokio::time::Instant::now() >= deadline {
                break false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        };
        holding.rollback().await.expect("release the users");

        let placed = tokio::time::timeout(common::gate::PATIENCE, placing)
            .await
            .unwrap_or_else(|_| panic!("{what} never answered"))
            .expect("the request panicked");
        let deleted = tokio::time::timeout(common::gate::PATIENCE, deleting)
            .await
            .expect("the delete never answered")
            .expect("the delete panicked");

        assert!(
            delete_waited,
            "the delete did not wait on {what}: placement {} {}, delete {} {}",
            placed.status, placed.body, deleted.status, deleted.body
        );
        assert!(placed.status.is_success(), "{what}: {}", placed.body);
        assert_refused(
            &deleted,
            StatusCode::CONFLICT,
            "CONFLICT",
            &format!("a department deleted from under {what}"),
        );
        let message = deleted.body["error"]["message"]
            .as_str()
            .unwrap_or_default();
        assert!(
            message.contains(&format!("B1-911-TARGET-{username}"))
                && message.contains("0 sub-department(s), 1 user(s) and 0 employee"),
            "the refusal does not name the department and its counts: {message}"
        );
        assert_eq!(placed.body["success"], json!(true), "{}", placed.body);
        assert_eq!(placed.body["data"]["departmentId"], json!(target));
        assert_eq!(department_of(&app, username).await, Some(Some(target)));
        assert!(
            department_is_live(&app, target).await,
            "the department {what} placed the user in was deleted"
        );
    }
}

/// The table locks `pid` holds or waits for on `users` and `roles`, as
/// `(table, mode)`. A `SELECT` that only reads takes `AccessShareLock`; one
/// that locks rows, `FOR KEY SHARE` up to `FOR UPDATE`, takes `RowShareLock`
/// on the table for as long as it holds them, and a write `RowExclusiveLock`.
/// A row lock on either table therefore shows here as a mode other than
/// `AccessShareLock`, and so does a wait on one of their rows (`tuple`).
async fn locks_on_users_and_roles(app: &TestApp, pid: i32) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT c.relname::text, l.mode FROM pg_locks l
         JOIN pg_class c ON c.oid = l.relation
         WHERE l.pid = $1 AND c.relname IN ('users', 'roles')
         ORDER BY 1, 2",
    )
    .bind(pid)
    .fetch_all(&app.pool)
    .await
    .expect("read pg_locks")
}

/// Fails if `locks`, a delete's, hold or wait for anything on `users` or
/// `roles` beyond a plain read's `AccessShareLock`.
fn assert_reads_only(locks: &[(String, String)], when: &str) {
    assert!(
        locks.iter().all(|(_, mode)| mode == "AccessShareLock"),
        "the department delete took a row lock on users or roles {when}: {locks:?}"
    );
}

/// A response that is not a 500: a deadlock (`40P01`) aborts one of the two
/// transactions, and the API answers that as a server error.
fn assert_not_deadlocked(response: &common::TestResponse, what: &str) {
    assert_ne!(
        response.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{what} answered 500, as a deadlock (40P01) does: {}",
        response.body
    );
    assert!(
        !response
            .body
            .to_string()
            .to_lowercase()
            .contains("deadlock"),
        "{what} reports a deadlock: {}",
        response.body
    );
}

/// **Plan 23 §4 *Conflicts*: [#902]'s department delete against [#911]'s user
/// edit, both through the API, in both orders, never deadlock.** The edit
/// sets `departmentId` and `roleIds`, so it takes the user's row `FOR NO KEY
/// UPDATE`, then the department and its roles `FOR KEY SHARE`. The delete
/// takes the department `FOR UPDATE`, then counts its dependents with plain
/// reads that join `users` and `roles`.
///
/// - **The delete first**, held mid-count: the holder takes `workflow_tasks`
///   away, the last table the count reads, so the delete has opened `users`
///   and `roles` and waits there holding the department. The edit comes in
///   and waits on the department, holding its user's row. Released, the
///   delete reads on: it counts the user already in the department and
///   answers 409, then the edit answers 200; or, for a user moving in, it
///   counts none and answers 204, then the edit finds the department deleted
///   and answers 422.
/// - **The edit first**, held at its write to `users` with its department and
///   roles locked: the delete waits on the department, and once the edit
///   commits counts the user it placed and answers 409.
///
/// While the delete waits and while it holds, `pg_locks` shows it on `users`
/// and `roles` with `AccessShareLock` alone: no row lock on either.
///
/// **Seen red** with `dependents` counting users through `FOR UPDATE`, `FOR
/// KEY SHARE` on users, or a `FOR UPDATE` on roles: mid-count, `pg_locks`
/// showed the delete on that table with `RowShareLock`. With that check
/// set aside, the `FOR UPDATE` on users deadlocked in the delete-first round:
/// the delete waited on the user's row the edit held while the edit waited on
/// the department, Postgres broke the cycle with `40P01`, and the edit
/// answered 500. The `FOR KEY SHARE` on users and the `FOR UPDATE` on roles
/// close no cycle with this edit, which is why the `pg_locks` check is here.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
#[tokio::test]
async fn a_department_delete_and_a_user_edit_with_roles_never_deadlock() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let home = department(&app, "B2J-HOME").await;
    let first_role = grantable_role(&app, "B2J_FIRST").await;
    let second_role = grantable_role(&app, "B2J_SECOND").await;

    // The delete first: a user already in the department, and one moving in.
    for (what, already_in) in [
        ("an edit of a user in the department", true),
        ("an edit moving a user in", false),
    ] {
        let suffix = if already_in { "IN" } else { "MOVING" };
        let leaving = department(&app, &format!("B2J-LEAVING-{suffix}")).await;
        let username = format!("b2j.delete.first.{}", suffix.to_lowercase());
        let from = if already_in { leaving } else { home };
        let user = placed_user(&app, &token, &username, from, &[first_role]).await;

        let (mut holding, holder_pid) = holder(&app).await;
        sqlx::query("LOCK TABLE workflow_tasks IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *holding)
            .await
            .expect("hold the workflow tasks");
        let deleting = spawn_delete(
            &app,
            &token,
            format!("/api/v1/organization/departments/{leaving}"),
        );
        let (deleter, counting) = held_up(&app, holder_pid, &deleting, "the delete").await;
        let awaited: Vec<String> = sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_locks l JOIN pg_class c ON c.oid = l.relation
             WHERE l.pid = $1 AND NOT l.granted",
        )
        .bind(deleter)
        .fetch_all(&app.pool)
        .await
        .expect("read what the delete waits for");
        assert!(
            counting.contains("AS \"children!\"") && awaited == ["workflow_tasks"],
            "the delete was held somewhere other than its count's open tasks: \
             {awaited:?} in {counting}"
        );
        let mid_count = locks_on_users_and_roles(&app, deleter).await;
        assert_eq!(
            mid_count
                .iter()
                .map(|(table, _)| table.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            ["roles", "users"].into(),
            "the delete was held before its count opened users and roles: {mid_count:?}"
        );
        assert_reads_only(&mid_count, "mid-count");

        let body = json!({ "departmentId": leaving, "roleIds": [second_role] });
        let editing = spawn_edit(&app, &token, user, body);
        let (_, waiting) = held_up(&app, deleter, &editing, what).await;
        assert!(
            waiting.contains("departments") && waiting.contains("FOR KEY SHARE"),
            "{what} waited somewhere other than its department read: {waiting}"
        );
        assert_reads_only(
            &locks_on_users_and_roles(&app, deleter).await,
            &format!("with {what} waiting on it"),
        );
        holding
            .rollback()
            .await
            .expect("release the workflow tasks");

        let deleted = answer(deleting, "the delete").await;
        let edited = answer(editing, what).await;
        assert_not_deadlocked(&deleted, "the delete");
        assert_not_deadlocked(&edited, what);

        if already_in {
            assert_refused(&deleted, StatusCode::CONFLICT, "CONFLICT", "the delete");
            assert_eq!(edited.status, StatusCode::OK, "{what}: {}", edited.body);
            assert!(department_is_live(&app, leaving).await);
            assert_eq!(grants_of(&app, user).await, [second_role], "{what}");
        } else {
            assert_no_content(&deleted, "the delete");
            assert_eq!(
                placed_details(&edited),
                [detail("departmentId", "exists", "NOT_FOUND")],
                "{what} was placed in a department deleted while it waited"
            );
            assert!(!department_is_live(&app, leaving).await);
            assert_eq!(grants_of(&app, user).await, [first_role], "{what}");
        }
        assert_eq!(department_of(&app, &username).await, Some(Some(from)));
    }

    // The edit first, holding its user, department and role locks.
    let target = department(&app, "B2J-TARGET").await;
    let username = "b2j.edit.first";
    let user = placed_user(&app, &token, username, home, &[first_role]).await;

    let (mut holding, holder_pid) = holder(&app).await;
    sqlx::query("LOCK TABLE users IN SHARE MODE")
        .execute(&mut *holding)
        .await
        .expect("hold the users");
    let body = json!({ "departmentId": target, "roleIds": [second_role] });
    let editing = spawn_edit(&app, &token, user, body);
    let (editor, statement) = held_up(&app, holder_pid, &editing, "the edit").await;
    assert!(
        statement.contains("users"),
        "the edit waited somewhere other than its write to users: {statement}"
    );
    let deleting = spawn_delete(
        &app,
        &token,
        format!("/api/v1/organization/departments/{target}"),
    );
    let (deleter, locking) = held_up(&app, editor, &deleting, "the delete").await;
    assert!(
        locking.contains("departments") && locking.contains("FOR UPDATE"),
        "the delete waited on the edit somewhere other than its department lock: {locking}"
    );
    assert_reads_only(
        &locks_on_users_and_roles(&app, deleter).await,
        "waiting on the edit",
    );
    holding.rollback().await.expect("release the users");

    let edited = answer(editing, "the edit").await;
    let deleted = answer(deleting, "the delete").await;
    assert_not_deadlocked(&edited, "the edit");
    assert_not_deadlocked(&deleted, "the delete");
    assert_eq!(edited.status, StatusCode::OK, "the edit: {}", edited.body);
    assert_refused(
        &deleted,
        StatusCode::CONFLICT,
        "CONFLICT",
        "a department deleted from under the edit",
    );
    assert_eq!(department_of(&app, username).await, Some(Some(target)));
    assert_eq!(grants_of(&app, user).await, [second_role]);
    assert!(department_is_live(&app, target).await);
}

/// **[#911] criteria 1, 2 and 8: a department that is not live in the
/// tenant is refused on create and on edit, before anything is written; an
/// `INACTIVE` one is not.** Unknown, soft-deleted and another tenant's
/// department each answer 422 at `departmentId`, and leave no user, grant or
/// audit row, or the edited user's row, grants and audit as they were. An
/// edit that clears the department, or omits it while the user sits in a
/// department since soft-deleted, checks nothing. An unknown user is a 404
/// whatever department the body names.
///
/// **Seen red** with the department read not filtering `deleted_at`: the
/// soft-deleted department was accepted, 201 and 200.
///
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
#[tokio::test]
async fn a_department_not_live_in_the_tenant_is_refused_and_an_inactive_one_is_not() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let home = department(&app, "B1-911-HOME-REF").await;
    let deleted = department(&app, "B1-911-DELETED-REF").await;
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(deleted)
        .execute(&app.pool)
        .await
        .expect("delete the department");
    let elsewhere = fixtures::create_tenant(&app.pool, "B1-911-OTHER", "Other").await;
    let foreign = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name) VALUES ($1, $2, $3, $3)",
    )
    .bind(foreign)
    .bind(elsewhere)
    .bind("B1-911-FOREIGN")
    .execute(&app.pool)
    .await
    .expect("insert another tenant's department");
    let inactive = department(&app, "B1-911-INACTIVE-REF").await;
    sqlx::query("UPDATE departments SET status = 'INACTIVE' WHERE id = $1")
        .bind(inactive)
        .execute(&app.pool)
        .await
        .expect("make the department inactive");

    let cases = [
        ("an unknown department", Uuid::now_v7()),
        ("a soft-deleted department", deleted),
        ("another tenant's department", foreign),
    ];
    let refused_at_department = [detail("departmentId", "exists", "NOT_FOUND")];

    for (what, department_id) in cases {
        let before = written_rows(&app).await;
        let mut body = payload("dept.911.create");
        body["departmentId"] = json!(department_id);
        let refused = app.post("/api/v1/identity/users", Some(&token), body).await;
        assert_eq!(
            placed_details(&refused),
            refused_at_department,
            "{what} on create"
        );
        assert_refused(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
            what,
        );
        assert_eq!(written_rows(&app).await, before, "{what} wrote on create");
    }

    let role = grantable_role(&app, "ROLE-B1-911-REF").await;
    let id = placed_user(&app, &token, "dept.911.edit", home, &[role]).await;
    let uri = format!("/api/v1/identity/users/{id}");
    for (what, department_id) in cases {
        let body = json!({ "displayName": "Moved", "departmentId": department_id });
        let refused = app.put(&uri, Some(&token), body).await;
        assert_eq!(
            placed_details(&refused),
            refused_at_department,
            "{what} on edit"
        );
        assert_eq!(department_of(&app, "dept.911.edit").await, Some(Some(home)));
        assert_eq!(stored_user(&app, id).await.2, "Test Person", "{what}");
        assert_eq!(
            grants_of(&app, id).await,
            [role],
            "{what} changed the grants"
        );
        assert!(
            user_updates(&app, id).await.is_empty(),
            "{what} was audited"
        );
    }

    // An unknown user is a 404 first, whatever department the body names.
    let missing = format!("/api/v1/identity/users/{}", Uuid::now_v7());
    let body = json!({ "departmentId": Uuid::now_v7() });
    let unknown = app.put(&missing, Some(&token), body).await;
    assert_refused(
        &unknown,
        StatusCode::NOT_FOUND,
        "NOT_FOUND",
        "an unknown user",
    );

    // An INACTIVE department with no deleted_at is live, on edit and create.
    let (_, moved) = edited(&app, &token, id, json!({ "departmentId": inactive })).await;
    assert_eq!(moved["departmentId"], json!(inactive));
    let mut body = payload("dept.911.inactive");
    body["departmentId"] = json!(inactive);
    let created = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(
        department_of(&app, "dept.911.inactive").await,
        Some(Some(inactive))
    );

    // Omitted, nothing is checked: the user's department is soft-deleted
    // under it, and an edit of the name alone still goes through.
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(inactive)
        .execute(&app.pool)
        .await
        .expect("delete the user's department");
    let (_, renamed) = edited(&app, &token, id, json!({ "displayName": "Renamed" })).await;
    assert_eq!(renamed["displayName"], json!("Renamed"));

    // Cleared, nothing is checked either.
    let (_, cleared) = edited(&app, &token, id, json!({ "departmentId": null })).await;
    assert!(cleared["departmentId"].is_null(), "{cleared}");
    assert_eq!(department_of(&app, "dept.911.edit").await, Some(None));
}

// ---------------------------------------------------------------------------
// #996: a role id that names no live role of the tenant
// ---------------------------------------------------------------------------

/// The user's grants, as role ids.
async fn grants_of(app: &TestApp, id: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT role_id FROM user_roles WHERE user_id = $1 ORDER BY role_id")
        .bind(id)
        .fetch_all(&app.pool)
        .await
        .expect("read the user's grants")
}

/// **[#996]: a role id that is unknown, another tenant's or soft-deleted is
/// refused with a 422 at its own index, on create and on edit, and nothing is
/// written.** Every such id in one request is reported; a live role of the
/// tenant beside them is not. An unknown department is reported with them,
/// before the roles, as the fields are ordered.
///
/// **Seen red**: the unknown and the other tenant's role reached the
/// `user_roles` foreign keys and answered 500 `INTERNAL_ERROR`, and the
/// soft-deleted role was granted, 201 and 200, a row in `user_roles` that
/// neither the answer nor the audit showed.
///
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
#[tokio::test]
async fn a_role_that_is_not_live_in_the_tenant_is_refused_at_its_index() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let live = grantable_role(&app, "ROLE-B1-996-LIVE").await;
    let unknown = Uuid::now_v7();
    let elsewhere = fixtures::create_tenant(&app.pool, "B1-996-OTHER", "Other").await;
    let foreign =
        fixtures::create_role_with_permissions(&app.pool, elsewhere, "ROLE-B1-996-FOREIGN", &[])
            .await;
    let deleted = grantable_role(&app, "ROLE-B1-996-DELETED").await;
    sqlx::query("UPDATE roles SET deleted_at = now() WHERE id = $1")
        .bind(deleted)
        .execute(&app.pool)
        .await
        .expect("delete the role");

    let refused_at = |index: usize| detail(&format!("roleIds.{index}"), "exists", "NOT_FOUND");
    let cases = [
        (
            "an unknown role",
            json!([live, unknown]),
            vec![refused_at(1)],
        ),
        (
            "another tenant's role",
            json!([foreign]),
            vec![refused_at(0)],
        ),
        (
            "a soft-deleted role",
            json!([deleted, live]),
            vec![refused_at(0)],
        ),
        (
            "all three",
            json!([unknown, live, foreign, deleted]),
            vec![refused_at(0), refused_at(2), refused_at(3)],
        ),
    ];

    // On create: nothing is written, not the user, a grant or an audit row.
    for (what, role_ids, expected) in &cases {
        let before = written_rows(&app).await;
        let mut body = payload("roles.996.create");
        body["roleIds"] = role_ids.clone();
        let refused = app.post("/api/v1/identity/users", Some(&token), body).await;
        assert_eq!(placed_details(&refused), *expected, "{what} on create");
        assert_eq!(written_rows(&app).await, before, "{what} wrote on create");
    }

    let mut body = payload("roles.996.create");
    body["departmentId"] = json!(Uuid::now_v7());
    body["roleIds"] = json!([unknown]);
    let refused = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(
        placed_details(&refused),
        [detail("departmentId", "exists", "NOT_FOUND"), refused_at(0)],
        "an unknown department and role are reported together"
    );

    // On edit: the grants and the row stay as they are, and nothing is audited.
    let place = department(&app, "B1-996-PLACE").await;
    let id = placed_user(&app, &token, "roles.996.edit", place, &[live]).await;
    for (what, role_ids, expected) in &cases {
        let uri = format!("/api/v1/identity/users/{id}");
        let body = json!({ "displayName": "Renamed", "roleIds": role_ids });
        let refused = app.put(&uri, Some(&token), body).await;
        assert_eq!(placed_details(&refused), *expected, "{what} on edit");
        assert_eq!(
            grants_of(&app, id).await,
            [live],
            "{what} changed the grants"
        );
        assert_eq!(
            stored_user(&app, id).await.2,
            "Test Person",
            "{what} changed the user"
        );
        assert!(
            user_updates(&app, id).await.is_empty(),
            "{what} was audited"
        );
    }

    // The live role alone is still granted, on both.
    let (_, after) = edited(&app, &token, id, json!({ "roleIds": [live] })).await;
    assert_eq!(after["roleIds"], json!([live]));
    let mut body = payload("roles.996.create");
    body["roleIds"] = json!([live]);
    let created = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let created_id = user_id_of(&app, "roles.996.create").await;
    assert_eq!(grants_of(&app, created_id).await, [live]);
}

/// **[#996] criteria 4 and 6: what is checked, and in what order.** A body
/// without `roleIds` checks no role, even when the user holds a role since
/// soft-deleted; `roleIds: []` is valid and clears the grants. An unknown
/// user is a 404 before any role is looked up. A repeated id answers
/// `DUPLICATE_IN_ARRAY` once, before any lookup, with no `NOT_FOUND` beside
/// it.
///
/// **Seen red** with the edit checking its references before the user is
/// locked: the unknown user answered 422 at `roleIds.0`, not 404.
///
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
#[tokio::test]
async fn role_ids_omitted_check_nothing_and_an_empty_list_clears() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let place = department(&app, "B1-996-OMIT").await;
    let kept = grantable_role(&app, "ROLE-B1-996-KEPT").await;
    let id = placed_user(&app, &token, "roles.996.omit", place, &[kept]).await;
    let uri = format!("/api/v1/identity/users/{id}");

    // Omitted: the grant to a role deleted since is not looked at.
    sqlx::query("UPDATE roles SET deleted_at = now() WHERE id = $1")
        .bind(kept)
        .execute(&app.pool)
        .await
        .expect("delete the role");
    let (_, renamed) = edited(&app, &token, id, json!({ "displayName": "Renamed" })).await;
    assert_eq!(renamed["displayName"], json!("Renamed"));
    assert_eq!(
        grants_of(&app, id).await,
        [kept],
        "an omitted roleIds moved grants"
    );

    // An empty list clears.
    let cleared = app.put(&uri, Some(&token), json!({ "roleIds": [] })).await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.body);
    assert!(granted_in(&cleared).is_empty(), "{}", cleared.body);
    assert!(
        grants_of(&app, id).await.is_empty(),
        "roleIds: [] left a grant"
    );

    // An unknown user is a 404 first, whatever roles the body names.
    let missing = format!("/api/v1/identity/users/{}", Uuid::now_v7());
    let unknown = app
        .put(
            &missing,
            Some(&token),
            json!({ "roleIds": [Uuid::now_v7()] }),
        )
        .await;
    assert_refused(
        &unknown,
        StatusCode::NOT_FOUND,
        "NOT_FOUND",
        "an unknown user",
    );

    // A repeated unknown id is a duplicate, reported once, and not looked up.
    let invented = Uuid::now_v7();
    let duplicate = [detail("roleIds.1", "uniqueItems", "DUPLICATE_IN_ARRAY")];
    let mut body = payload("roles.996.repeat");
    body["roleIds"] = json!([invented, invented]);
    let refused = app.post("/api/v1/identity/users", Some(&token), body).await;
    assert_eq!(placed_details(&refused), duplicate, "on create");
    let refused = app
        .put(
            &uri,
            Some(&token),
            json!({ "roleIds": [invented, invented] }),
        )
        .await;
    assert_eq!(placed_details(&refused), duplicate, "on edit");
}

/// The ids of the roles a user answer lists, `data.roles[].id`.
fn granted_in(response: &common::TestResponse) -> Vec<Uuid> {
    response.body["data"]["roles"]
        .as_array()
        .expect("the answer lists the roles")
        .iter()
        .map(|role| {
            role["id"]
                .as_str()
                .and_then(|id| id.parse().ok())
                .expect("a role id")
        })
        .collect()
}

/// The role's grants: the users holding it, whether or not it is live.
async fn holders_of(app: &TestApp, role: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM user_roles WHERE role_id = $1")
        .bind(role)
        .fetch_one(&app.pool)
        .await
        .expect("count the role's grants")
}

async fn role_is_live(app: &TestApp, id: Uuid) -> bool {
    sqlx::query_scalar("SELECT deleted_at IS NULL FROM roles WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("read the role")
}

/// The body that grants `role`: a whole create payload for `username`, or,
/// for an edit, the roles alone.
fn grant(edit: Option<Uuid>, username: &str, role: Uuid) -> serde_json::Value {
    match edit {
        Some(_) => json!({ "roleIds": [role] }),
        None => {
            let mut body = payload(username);
            body["roleIds"] = json!([role]);
            body
        }
    }
}

/// **[#996] criterion 7, Race C, the role delete first, both through the
/// API.** The role delete takes its `FOR UPDATE` and is then held at its count
/// of open tasks, which the holder has locked away. A user create, and an
/// edit, granting the role then come in and wait on the delete's row lock.
/// Released, the delete finds no open task and answers 204, and the grant,
/// whose `FOR KEY SHARE` read now finds the role deleted, answers 422 at
/// `roleIds.0`: no grant to the deleted role is stored, and neither answer is
/// a 500.
///
/// **Seen red** with no role read in the grant's transaction: the
/// `user_roles` foreign key waited on the delete, then passed a role it reads
/// no `deleted_at` of, and the create answered 201 and the edit 200 with a
/// grant to the deleted role.
///
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
#[tokio::test]
async fn a_grant_behind_a_role_delete_is_refused_and_the_delete_goes_through() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let place = department(&app, "B1-996-RACE-C1").await;
    let edited_user = placed_user(&app, &token, "grant.996.edit", place, &[]).await;

    for (what, edit, username) in [
        ("the create", None, "grant.996.create"),
        ("the edit", Some(edited_user), "grant.996.edit"),
    ] {
        let leaving = grantable_role(&app, &format!("ROLE-B1-996-LEAVING-{username}")).await;
        let before = written_rows(&app).await;

        let (mut holding, holder_pid) = holder(&app).await;
        sqlx::query("LOCK TABLE workflow_tasks IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *holding)
            .await
            .expect("hold the tasks");
        let deleting = spawn_delete(&app, &token, format!("/api/v1/identity/roles/{leaving}"));
        let (deleter, counting) = held_up(&app, holder_pid, &deleting, "the delete").await;
        assert!(
            // `pg_stat_activity` cuts a long statement short: the open-task
            // count opens with this CTE, and names `workflow_tasks` later.
            counting.contains("WITH asked AS") || counting.contains("workflow_tasks"),
            "the delete was held somewhere other than its count: {counting}"
        );

        let granting = spawn_placement(&app, &token, edit, grant(edit, username, leaving));
        let (_, waiting) = held_up(&app, deleter, &granting, what).await;
        holding.rollback().await.expect("release the tasks");

        let deleted = answer(deleting, "the delete").await;
        let granted = answer(granting, what).await;

        assert_eq!(
            placed_details(&granted),
            [detail("roleIds.0", "exists", "NOT_FOUND")],
            "{what} granted a role deleted while it waited on {waiting}"
        );
        assert_refused(
            &granted,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
            what,
        );
        assert!(
            waiting.contains("roles") && waiting.contains("FOR KEY SHARE"),
            "{what} waited somewhere other than its role read: {waiting}"
        );
        assert_no_content(&deleted, "the delete");
        assert!(!role_is_live(&app, leaving).await);
        assert_eq!(
            holders_of(&app, leaving).await,
            0,
            "{what} granted a deleted role"
        );
        assert_eq!(written_rows(&app).await, before, "{what} wrote a row");
    }
    assert!(
        user_updates(&app, edited_user).await.is_empty(),
        "the refused edit was audited"
    );
}

/// **[#996] criterion 7, Race C, the grant first.** The holder takes `users`
/// in `SHARE` mode, so a create, and an edit, granting the role wait at their
/// write to `users`, after their role read. A role delete through the API
/// then waits on the grant's `FOR KEY SHARE`, not past it. Released, the
/// grant commits to a role live when it was written, and the delete, which
/// counted the open tasks only once the grant was in, goes on as **D-89**
/// says: there are none, and it answers 204. Neither answer is a 500.
///
/// **Seen red** with no role read in the grant's transaction: the grant took
/// no lock on the role before its write to `users`, so the delete did not
/// wait, soft-deleted the role, and the grant then committed to the role
/// already deleted, which the foreign key let through.
///
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
#[tokio::test]
async fn a_role_delete_waits_on_a_grant_in_flight() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let place = department(&app, "B1-996-RACE-C2").await;
    let edited_user = placed_user(&app, &token, "inflight.996.edit", place, &[]).await;

    for (what, edit, username) in [
        ("the create", None, "inflight.996.create"),
        ("the edit", Some(edited_user), "inflight.996.edit"),
    ] {
        let target = grantable_role(&app, &format!("ROLE-B1-996-TARGET-{username}")).await;

        let (mut holding, holder_pid) = holder(&app).await;
        sqlx::query("LOCK TABLE users IN SHARE MODE")
            .execute(&mut *holding)
            .await
            .expect("hold the users");
        let granting = spawn_placement(&app, &token, edit, grant(edit, username, target));
        let (granter, statement) = held_up(&app, holder_pid, &granting, what).await;
        assert!(
            statement.contains("users"),
            "{what} waited somewhere other than its write to users: {statement}"
        );

        let deleting = spawn_delete(&app, &token, format!("/api/v1/identity/roles/{target}"));
        let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
        let delete_waited = loop {
            if common::lock_wait(&app.pool, granter).await.is_some() {
                break true;
            }
            if deleting.is_finished() || tokio::time::Instant::now() >= deadline {
                break false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        };
        holding.rollback().await.expect("release the users");

        let granted = answer(granting, what).await;
        let deleted = answer(deleting, "the delete").await;

        assert!(
            delete_waited,
            "the delete did not wait on {what}: grant {} {}, delete {} {}",
            granted.status, granted.body, deleted.status, deleted.body
        );
        assert!(granted.status.is_success(), "{what}: {}", granted.body);
        assert_eq!(granted.body["success"], json!(true), "{}", granted.body);
        assert_eq!(granted_in(&granted), [target], "{}", granted.body);
        assert_no_content(&deleted, "the delete");
        assert!(!role_is_live(&app, target).await);
    }
}

/// **[#996] criterion 7: two users' grants of one role do not wait on each
/// other.** The holder keeps the role `FOR KEY SHARE`, as a grant in flight
/// does from its role read to its commit. A create and an edit granting the
/// same role answer without waiting on it.
///
/// **Seen red** with the grant's role read taking `FOR UPDATE`: each request
/// waited on the holder.
///
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
#[tokio::test]
async fn two_grants_of_one_role_do_not_wait_on_each_other() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let place = department(&app, "B1-996-SHARED").await;
    let shared = grantable_role(&app, "ROLE-B1-996-SHARED").await;
    let edited_user = placed_user(&app, &token, "shared.996.edit", place, &[]).await;

    let (mut holding, holder_pid) = holder(&app).await;
    sqlx::query("SELECT id FROM roles WHERE id = $1 FOR KEY SHARE")
        .bind(shared)
        .execute(&mut *holding)
        .await
        .expect("hold the role as a grant in flight does");

    for (what, edit, username) in [
        ("the create", None, "shared.996.create"),
        ("the edit", Some(edited_user), "shared.996.edit"),
    ] {
        let granting = spawn_placement(&app, &token, edit, grant(edit, username, shared));
        let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
        while !granting.is_finished() {
            assert!(
                !common::blocks_any(&app.pool, holder_pid).await,
                "{what} waited on another grant of the role"
            );
            assert!(
                tokio::time::Instant::now() < deadline,
                "{what} never answered"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let granted = answer(granting, what).await;
        assert!(granted.status.is_success(), "{what}: {}", granted.body);
        assert_eq!(granted_in(&granted), [shared], "{}", granted.body);
    }
    holding.rollback().await.expect("release the role");
    assert_eq!(holders_of(&app, shared).await, 2);
}

// ---------------------------------------------------------------------------
// B1 gate 6: the strength and order of the locks a user's write takes
// ---------------------------------------------------------------------------

/// Whether another transaction can take the row `id` of `table` `FOR UPDATE`
/// now, without waiting: `false` when a lock that conflicts with it is held.
async fn row_is_free(app: &TestApp, table: &str, id: Uuid) -> bool {
    let mut probe = app.pool.begin().await.expect("begin the probe");
    let taken = sqlx::query(&format!(
        "SELECT 1 FROM {table} WHERE id = $1 FOR UPDATE NOWAIT"
    ))
    .bind(id)
    .execute(&mut *probe)
    .await;
    probe.rollback().await.expect("end the probe");
    match taken {
        Ok(_) => true,
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("55P03") => false,
        Err(error) => panic!("probe the {table} row {id}: {error}"),
    }
}

/// `running` answers without ever being blocked by `blocker`.
async fn answers_unblocked(
    app: &TestApp,
    blocker: i32,
    running: tokio::task::JoinHandle<common::TestResponse>,
    what: &str,
) -> common::TestResponse {
    let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
    while !running.is_finished() {
        assert!(
            !common::blocks_any(&app.pool, blocker).await,
            "{what} waited on the holder"
        );
        assert!(
            tokio::time::Instant::now() < deadline,
            "{what} never answered"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    answer(running, what).await
}

/// **[#911] criterion 3, the strength of the lock: `FOR KEY SHARE`, which a
/// delete's `FOR UPDATE` waits on and an edit of the department does not.**
/// The holder renames the department and keeps its transaction open, holding
/// the row `FOR NO KEY UPDATE` as any edit of it does. A create, and an
/// edit, placing a user in it answer without waiting on the holder, and the
/// user is placed.
///
/// **Seen red** with the department read taking `FOR UPDATE`, and with it
/// taking `FOR SHARE`: each placement waited on the rename. The builder's
/// races pass under both, since both wait on a delete as the key-share does.
///
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
#[tokio::test]
async fn a_placement_does_not_wait_on_an_edit_of_the_department() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let home = department(&app, "B1-G6-HOME").await;
    let renamed = department(&app, "B1-G6-RENAMED").await;
    let edited_user = placed_user(&app, &token, "renamed.g6.edit", home, &[]).await;

    let (mut holding, holder_pid) = holder(&app).await;
    sqlx::query("UPDATE departments SET name = 'Renamed in flight' WHERE id = $1")
        .bind(renamed)
        .execute(&mut *holding)
        .await
        .expect("rename the department");

    for (what, edit, username) in [
        ("the create", None, "renamed.g6.create"),
        ("the edit", Some(edited_user), "renamed.g6.edit"),
    ] {
        let placing = spawn_placement(&app, &token, edit, placement(edit, username, renamed));
        let placed = answers_unblocked(&app, holder_pid, placing, what).await;
        assert!(placed.status.is_success(), "{what}: {}", placed.body);
        assert_eq!(placed.body["data"]["departmentId"], json!(renamed));
        assert_eq!(department_of(&app, username).await, Some(Some(renamed)));
    }
    holding.rollback().await.expect("release the department");
}

/// **[#996] criterion 7, the strength of the lock: a grant does not wait on
/// an edit of the role either.** The holder renames the role and keeps its
/// transaction open, holding the row `FOR NO KEY UPDATE`, as `update_role`
/// does. A create, and an edit, granting it answer without waiting on it.
///
/// **Seen red** with the role read taking `FOR SHARE`: each grant waited on
/// the rename. `two_grants_of_one_role_do_not_wait_on_each_other` holds the
/// role `FOR KEY SHARE`, which `FOR SHARE` does not conflict with, and passes.
///
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
#[tokio::test]
async fn a_grant_does_not_wait_on_an_edit_of_the_role() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let place = department(&app, "B1-G6-ROLE-EDIT").await;
    let renamed = grantable_role(&app, "ROLE-B1-G6-RENAMED").await;
    let edited_user = placed_user(&app, &token, "rolename.g6.edit", place, &[]).await;

    let (mut holding, holder_pid) = holder(&app).await;
    sqlx::query("UPDATE roles SET name = 'Renamed in flight' WHERE id = $1")
        .bind(renamed)
        .execute(&mut *holding)
        .await
        .expect("rename the role");

    for (what, edit, username) in [
        ("the create", None, "rolename.g6.create"),
        ("the edit", Some(edited_user), "rolename.g6.edit"),
    ] {
        let granting = spawn_placement(&app, &token, edit, grant(edit, username, renamed));
        let granted = answers_unblocked(&app, holder_pid, granting, what).await;
        assert!(granted.status.is_success(), "{what}: {}", granted.body);
        assert_eq!(granted_in(&granted), [renamed], "{}", granted.body);
    }
    holding.rollback().await.expect("release the role");
    assert_eq!(holders_of(&app, renamed).await, 2);
}

/// **[#911] criterion 7, the order a user's write locks in: the user's row,
/// then the department, then the roles**, as `check_references` documents
/// it and the no-cycle argument rests on. The holder takes a department
/// `FOR UPDATE`, as a delete does. An edit setting that department and a role
/// waits on it at its department read, already holding the user's row and not
/// yet the role. A create waits there the same way, not yet holding the role.
///
/// **Seen red** with the edit reading the department before it locks the
/// user's row (the user's row was free while it waited), and with the roles
/// read before the department (the role was held while it waited). The
/// builder's suite passes under both.
///
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
#[tokio::test]
async fn a_user_write_locks_its_row_then_the_department_then_the_roles() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let home = department(&app, "B1-G6-ORDER-HOME").await;
    let role = grantable_role(&app, "ROLE-B1-G6-ORDER").await;
    let edited_user = placed_user(&app, &token, "order.g6.edit", home, &[]).await;

    for (what, edit, username) in [
        ("the create", None, "order.g6.create"),
        ("the edit", Some(edited_user), "order.g6.edit"),
    ] {
        let target = department(&app, &format!("B1-G6-ORDER-{username}")).await;
        let (mut holding, holder_pid) = holder(&app).await;
        sqlx::query("SELECT 1 FROM departments WHERE id = $1 FOR UPDATE")
            .bind(target)
            .execute(&mut *holding)
            .await
            .expect("hold the department as a delete does");

        let mut body = placement(edit, username, target);
        body["roleIds"] = json!([role]);
        let writing = spawn_placement(&app, &token, edit, body);
        let (_, waiting) = held_up(&app, holder_pid, &writing, what).await;
        assert!(
            waiting.contains("departments") && waiting.contains("FOR KEY SHARE"),
            "{what} waited somewhere other than its department read: {waiting}"
        );
        if let Some(id) = edit {
            assert!(
                !row_is_free(&app, "users", id).await,
                "{what} waited on the department before it locked the user's row"
            );
        }
        assert!(
            row_is_free(&app, "roles", role).await,
            "{what} locked a role before the department"
        );

        holding.rollback().await.expect("release the department");
        let written = answer(writing, what).await;
        assert!(written.status.is_success(), "{what}: {}", written.body);
        assert_eq!(department_of(&app, username).await, Some(Some(target)));
        assert_eq!(granted_in(&written), [role], "{}", written.body);
    }
}

/// **[#911] criterion 7: a user's roles are locked in id order**, whatever
/// order the request lists them in and wherever their rows lie. The lower
/// id's row is rewritten first, so it lies after the higher one's. The holder
/// takes the lower `FOR UPDATE`. A create granting both, the higher listed
/// first, waits on the lower, and while it waits holds nothing of the higher.
///
/// **Seen red** with the roles read's `ORDER BY id` dropped, and with it
/// ordered `id DESC`: the grant held the higher role while it waited on the
/// lower. The builder's suite passes under both.
///
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
#[tokio::test]
async fn a_grant_locks_its_roles_in_id_order() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let low = grantable_role(&app, "ROLE-B1-G6-LOW").await;
    let high = grantable_role(&app, "ROLE-B1-G6-HIGH").await;
    assert!(low < high, "the roles were not made in id order");
    sqlx::query("UPDATE roles SET name = name || ' moved' WHERE id = $1")
        .bind(low)
        .execute(&app.pool)
        .await
        .expect("rewrite the lower role's row");

    let (mut holding, holder_pid) = holder(&app).await;
    sqlx::query("SELECT 1 FROM roles WHERE id = $1 FOR UPDATE")
        .bind(low)
        .execute(&mut *holding)
        .await
        .expect("hold the lower role");

    let mut body = payload("order.g6.roles");
    body["roleIds"] = json!([high, low]);
    let granting = spawn_placement(&app, &token, None, body);
    let (_, waiting) = held_up(&app, holder_pid, &granting, "the grant").await;
    assert!(
        waiting.contains("roles") && waiting.contains("FOR KEY SHARE"),
        "the grant waited somewhere other than its role read: {waiting}"
    );
    assert!(
        row_is_free(&app, "roles", high).await,
        "the grant locked the higher role before the lower"
    );

    holding.rollback().await.expect("release the lower role");
    let granted = answer(granting, "the grant").await;
    assert_eq!(granted.status, StatusCode::CREATED, "{}", granted.body);
    let mut roles = granted_in(&granted);
    roles.sort();
    assert_eq!(roles, [low, high]);
}
