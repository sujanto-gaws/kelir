//! Role administration and what a grant actually means (#59).
//!
//! Sprint 3 recorded the seeded-role guard and the audit chain as verified by
//! hand. Neither had a test. The permission-matching claim had one, on
//! hand-built claims — never on a permission granted through the database and
//! carried into a real token, which is the path that decides what a role is
//! worth.

mod common;

use axum::http::StatusCode;
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery";

async fn permission_id(app: &TestApp, code: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM permissions WHERE permission_code = $1")
        .bind(code)
        .fetch_one(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("`{code}` is not in the seeded catalogue: {error}"))
}

async fn role_id(app: &TestApp, role_code: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM roles WHERE role_code = $1")
        .bind(role_code)
        .fetch_one(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("role `{role_code}` is missing: {error}"))
}

/// The permission codes actually granted to a role, read from the join table.
async fn granted_codes(app: &TestApp, role: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT p.permission_code
           FROM role_permissions rp
           JOIN permissions p ON p.id = rp.permission_id
          WHERE rp.role_id = $1
          ORDER BY p.permission_code",
    )
    .bind(role)
    .fetch_all(&app.pool)
    .await
    .expect("query runs")
}

#[tokio::test]
async fn a_system_role_cannot_be_deleted() {
    // `ROLE-ADMIN` is seeded with `is_system`. Deleting it would leave the
    // tenant with no way to grant permissions and no account able to restore
    // one — recoverable only by editing the database directly.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let admin_role = role_id(&app, "ROLE-ADMIN").await;

    let response = app
        .delete(
            &format!("/api/v1/identity/roles/{admin_role}"),
            Some(&token),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::CONFLICT,
        "expected the system-role guard, got {}: {}",
        response.status,
        response.body
    );
    assert_eq!(response.error_code(), Some("CONFLICT"));

    // A 409 that had already soft-deleted the row would be the worst outcome:
    // the right status over the wrong state.
    let deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM roles WHERE id = $1")
            .bind(admin_role)
            .fetch_one(&app.pool)
            .await
            .expect("select runs");

    assert!(deleted_at.is_none(), "the system role was soft-deleted");
}

#[tokio::test]
async fn a_non_system_role_can_be_deleted() {
    // The control: the guard must refuse system roles only.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-TEMPORARY", "name": "Temporary" }),
        )
        .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = created.data()["id"].as_str().expect("id is a string");

    let response = app
        .delete(&format!("/api/v1/identity/roles/{id}"), Some(&token))
        .await;

    assert_eq!(response.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn creating_a_role_grants_exactly_the_permissions_requested() {
    // Asserted against `role_permissions`, not against the response echo. A
    // handler that returned the ids it was handed while granting none would
    // satisfy any assertion made on its own output.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let wanted = ["identity:user:read", "identity:role:read"];
    let mut ids = Vec::new();
    for code in wanted {
        ids.push(permission_id(&app, code).await.to_string());
    }

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({
                "roleCode": "ROLE-READONLY",
                "name": "Read Only",
                "permissionIds": ids,
            }),
        )
        .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id: Uuid = created.data()["id"]
        .as_str()
        .expect("id is a string")
        .parse()
        .expect("id is a uuid");

    let mut granted = granted_codes(&app, id).await;
    granted.sort();

    let mut expected: Vec<String> = wanted.iter().map(|code| (*code).to_owned()).collect();
    expected.sort();

    assert_eq!(
        granted, expected,
        "the stored grant does not match what was requested"
    );
}

#[tokio::test]
async fn updating_a_roles_permissions_replaces_them_rather_than_adding() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let read = permission_id(&app, "identity:user:read").await;
    let create = permission_id(&app, "identity:user:create").await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({
                "roleCode": "ROLE-NARROWING",
                "name": "Narrowing",
                "permissionIds": [read.to_string(), create.to_string()],
            }),
        )
        .await;

    let id: Uuid = created.data()["id"]
        .as_str()
        .expect("id is a string")
        .parse()
        .expect("id is a uuid");

    let updated = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "permissionIds": [read.to_string()] }),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);

    assert_eq!(
        granted_codes(&app, id).await,
        vec!["identity:user:read".to_owned()],
        "a narrowed grant must remove what it left out; otherwise a permission \
         can never be taken away"
    );
}

#[tokio::test]
async fn a_prefix_permission_does_not_grant_the_routes_beneath_it() {
    // The Sprint 3 claim was "exact permission matching, prefix never grants",
    // and the only evidence was a unit test on hand-built claims. This grants a
    // prefix through the database, signs in, and drives the real route: the
    // permission is in the token, and the route still refuses.
    let app = TestApp::spawn().await;

    // `identity:user` is not a permission the code checks — no route requires
    // it — so it has to be inserted rather than found.
    sqlx::query(
        "INSERT INTO permissions (id, tenant_id, permission_code, module, description)
         VALUES ($1, $2, 'identity:user', 'identity', 'A prefix, not a permission')",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&app.pool)
    .await
    .expect("insert runs");

    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "ROLE-PREFIX",
        &["identity:user"],
    )
    .await;

    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "prefix.holder",
        "prefix.holder@kelir.test",
        PASSWORD,
        &[role],
    )
    .await;

    let token = app.sign_in("prefix.holder", PASSWORD).await;

    for route in [
        "/api/v1/identity/users",
        "/api/v1/identity/roles",
        "/api/v1/identity/permissions",
    ] {
        let response = app.get(route, Some(&token)).await;

        assert_eq!(
            response.status,
            StatusCode::FORBIDDEN,
            "`identity:user` opened {route}, so matching is by prefix somewhere"
        );
    }
}

#[tokio::test]
async fn a_permission_change_appends_a_link_to_the_tenant_chain() {
    // FR-AUD-003: each row's hash covers the previous row's, so altering or
    // removing any row breaks every hash after it. The property that makes that
    // true is that a new row's `previous_hash` is the last row's `current_hash`
    // — checked here across a real permission change rather than asserted in a
    // document.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let read = permission_id(&app, "identity:user:read").await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-AUDITED", "name": "Audited" }),
        )
        .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id = created.data()["id"].as_str().expect("id is a string");

    let (tip_hash, before) = chain_tip(&app).await;

    let updated = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "permissionIds": [read.to_string()] }),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);

    let (_, after) = chain_tip(&app).await;
    assert_eq!(
        after,
        before + 1,
        "the permission change wrote no audit row at all"
    );

    let (event_type, action, previous_hash, current_hash): (String, String, String, String) =
        sqlx::query_as(
            "SELECT event_type, action, previous_hash, current_hash
               FROM audit_events
              WHERE tenant_id = $1
              ORDER BY created_at DESC, id DESC
              LIMIT 1",
        )
        .bind(fixtures::SYSTEM_TENANT_ID)
        .fetch_one(&app.pool)
        .await
        .expect("query runs");

    assert_eq!(event_type, "Role.Updated");
    assert_eq!(action, "PERMISSION_CHANGE");
    assert_eq!(
        previous_hash, tip_hash,
        "the new row does not link to the row that preceded it, so the chain is broken"
    );
    assert_ne!(
        current_hash, previous_hash,
        "a row whose hash equals its predecessor's covers none of its own content"
    );
}

/// The newest audit row's hash for the system tenant, and how many rows there
/// are.
async fn chain_tip(app: &TestApp) -> (String, i64) {
    let hash: String = sqlx::query_scalar(
        "SELECT current_hash
           FROM audit_events
          WHERE tenant_id = $1
          ORDER BY created_at DESC, id DESC
          LIMIT 1",
    )
    .bind(fixtures::SYSTEM_TENANT_ID)
    .fetch_one(&app.pool)
    .await
    .expect("the chain is not empty: the bootstrap and sign-in already wrote to it");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE tenant_id = $1")
        .bind(fixtures::SYSTEM_TENANT_ID)
        .fetch_one(&app.pool)
        .await
        .expect("count runs");

    (hash, count)
}

/// **[#469]: a role naming one permission twice answered 500.**
///
/// `replace_role_permissions` inserted the second row into
/// `uq_role_permissions_role_id_permission_id`, and the unique violation came
/// back as `INTERNAL_ERROR`. It is now a 422 naming the repeat at its own
/// index, **checked before the transaction opens**, so a refused create leaves
/// no role behind and a refused update leaves the old grant in place.
///
/// **Two second subjects**: the same create without the repeat stores, and the
/// update's refusal is judged by the grant still being what it was, not by the
/// response alone.
///
/// [#469]: https://github.com/sujanto-gaws/kelir/issues/469
#[tokio::test]
async fn a_repeated_permission_id_is_refused_and_nothing_is_written() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let read = permission_id(&app, "identity:user:read").await;
    let create = permission_id(&app, "identity:user:create").await;

    // --- Create --------------------------------------------------------------
    let refused = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({
                "roleCode": "ROLE-REPEATED",
                "name": "Repeated",
                "permissionIds": [read.to_string(), create.to_string(), read.to_string()],
            }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    assert_eq!(refused.error_code(), Some("VALIDATION_ERROR"));
    let details = refused.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(details.len(), 1, "{}", refused.body);
    assert_eq!(details[0]["path"], "permissionIds.2");
    assert_eq!(details[0]["code"], "DUPLICATE_IN_ARRAY");
    assert!(
        details[0]["message"]
            .as_str()
            .is_some_and(|message| message.contains(&read.to_string())),
        "the detail names the repeated id: {}",
        details[0]
    );

    let left_behind: i64 =
        sqlx::query_scalar("SELECT count(*) FROM roles WHERE role_code = 'ROLE-REPEATED'")
            .fetch_one(&app.pool)
            .await
            .expect("query runs");
    assert_eq!(
        left_behind, 0,
        "a refused create must not leave a role behind"
    );

    let stored = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({
                "roleCode": "ROLE-REPEATED",
                "name": "Repeated",
                "permissionIds": [read.to_string(), create.to_string()],
            }),
        )
        .await;
    assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.body);

    // --- Update --------------------------------------------------------------
    let id: Uuid = stored.data()["id"]
        .as_str()
        .expect("id is a string")
        .parse()
        .expect("id is a uuid");

    let refused_update = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "permissionIds": [create.to_string(), create.to_string()] }),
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
        "permissionIds.1"
    );
    assert_eq!(
        granted_codes(&app, id).await,
        vec![
            "identity:user:create".to_owned(),
            "identity:user:read".to_owned()
        ],
        "a refused update must leave the grant as it was"
    );
}

/// Asserts a 422 `VALIDATION_ERROR` whose only detail is `code` at `path`.
fn assert_refused_at(response: &common::TestResponse, path: &str, code: &str) {
    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "expected a 422 at `{path}`, got {}: {}",
        response.status,
        response.body
    );
    assert_eq!(response.error_code(), Some("VALIDATION_ERROR"));
    let details = response.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(details.len(), 1, "{}", response.body);
    assert_eq!(details[0]["path"], path, "{}", response.body);
    assert_eq!(details[0]["code"], code, "{}", response.body);
}

async fn roles_with_code(app: &TestApp, role_code: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM roles WHERE role_code = $1")
        .bind(role_code)
        .fetch_one(&app.pool)
        .await
        .expect("query runs")
}

async fn stored_name(app: &TestApp, role: Uuid) -> String {
    sqlx::query_scalar("SELECT name FROM roles WHERE id = $1")
        .bind(role)
        .fetch_one(&app.pool)
        .await
        .expect("query runs")
}

/// **[#575]: a role's code and name were never validated by the server.** An
/// empty code was stored, and one over the column's 64 characters reached
/// `VARCHAR(64)` and answered 500. Each is now a 422 naming the field, and
/// nothing is written. The positive control is
/// `a_role_code_and_name_at_their_column_lengths_are_accepted`.
///
/// [#575]: https://github.com/sujanto-gaws/kelir/issues/575
#[tokio::test]
async fn a_blank_or_over_long_role_code_or_name_is_refused_on_create() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // (roleCode sent, name sent, path, code, roleCode a leak would store)
    let long_code = "R".repeat(65);
    let long_name = "N".repeat(201);
    let cases = [
        ("", "Empty Code", "roleCode", "REQUIRED", ""),
        ("   ", "Blank Code", "roleCode", "REQUIRED", ""),
        (
            long_code.as_str(),
            "Long Code",
            "roleCode",
            "TOO_LONG",
            long_code.as_str(),
        ),
        ("ROLE-EMPTY-NAME", "", "name", "REQUIRED", "ROLE-EMPTY-NAME"),
        (
            "ROLE-BLANK-NAME",
            " \t ",
            "name",
            "REQUIRED",
            "ROLE-BLANK-NAME",
        ),
        (
            "ROLE-LONG-NAME",
            long_name.as_str(),
            "name",
            "TOO_LONG",
            "ROLE-LONG-NAME",
        ),
    ];

    for (role_code, name, path, code, would_store) in cases {
        let response = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": role_code, "name": name }),
            )
            .await;
        assert_refused_at(&response, path, code);
        assert_eq!(
            roles_with_code(&app, would_store).await,
            0,
            "a refused create must not leave a role behind: {role_code:?}, {name:?}"
        );
    }
}

/// The positive control for both routes: a code of exactly 64 characters and
/// a name of exactly 200, each padded with whitespace, are stored trimmed, and
/// an update to a 200-character name is accepted.
#[tokio::test]
async fn a_role_code_and_name_at_their_column_lengths_are_accepted() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let code = format!("ROLE-{}", "X".repeat(59));
    // Multibyte: `VARCHAR(200)` counts characters, and so must the check.
    let name = "é".repeat(200);
    assert_eq!(code.chars().count(), 64);

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": format!("  {code}  "), "name": format!(" {name} ") }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id = role_id(&app, &code).await;
    assert_eq!(stored_name(&app, id).await, name);

    let renamed = "M".repeat(200);
    let updated = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "name": renamed }),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    assert_eq!(stored_name(&app, id).await, renamed);
}

/// **[#575], the update route.** A present `name` is held to the create rules,
/// so an edit cannot blank what a create could not, and an over-long one is a
/// 422, not the database's 500. The stored name judges each refusal.
///
/// [#575]: https://github.com/sujanto-gaws/kelir/issues/575
#[tokio::test]
async fn a_blank_or_over_long_role_name_is_refused_on_update() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-RENAMED", "name": "Before" }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = role_id(&app, "ROLE-RENAMED").await;

    for (name, code) in [
        (String::new(), "REQUIRED"),
        ("   ".to_owned(), "REQUIRED"),
        ("N".repeat(201), "TOO_LONG"),
    ] {
        let response = app
            .put(
                &format!("/api/v1/identity/roles/{id}"),
                Some(&token),
                json!({ "name": name }),
            )
            .await;
        assert_refused_at(&response, "name", code);
        assert_eq!(
            stored_name(&app, id).await,
            "Before",
            "a refused update must leave the name as it was"
        );
    }
}

/// The `(path, rule, code)` of every detail in a 422, in the order sent.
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
        .expect("details")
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

/// **[#575], the envelope through the API.** One refused create reports a
/// blank code, an over-long name and a repeated permission id together, each
/// with the `path`, `rule` and `code` a form binds on; an update's blank name
/// is reported beside its repeated permission id, not skipped for it.
///
/// [#575]: https://github.com/sujanto-gaws/kelir/issues/575
#[tokio::test]
async fn a_refused_role_create_reports_every_problem_with_its_rule_and_code() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let read = permission_id(&app, "identity:user:read").await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({
                "roleCode": " \t ",
                "name": "N".repeat(201),
                "permissionIds": [read.to_string(), read.to_string()],
            }),
        )
        .await;
    assert_eq!(
        placed_details(&created),
        [
            detail("roleCode", "required", "REQUIRED"),
            detail("name", "maxLength", "TOO_LONG"),
            detail("permissionIds.1", "uniqueItems", "DUPLICATE_IN_ARRAY"),
        ]
    );

    let updated = app
        .put(
            &format!("/api/v1/identity/roles/{}", fixtures::ADMIN_ROLE_ID),
            Some(&token),
            json!({
                "name": " ",
                "permissionIds": [read.to_string(), read.to_string()],
            }),
        )
        .await;
    assert_eq!(
        placed_details(&updated),
        [
            detail("name", "required", "REQUIRED"),
            detail("permissionIds.1", "uniqueItems", "DUPLICATE_IN_ARRAY"),
        ]
    );
}

/// **[#575]: Unicode whitespace is whitespace.** A code or name of only
/// no-break or ideographic spaces is blank, and a value padded with them is
/// stored without them, on create and on update. The check and the store trim
/// alike, or a name the check passed at 200 characters would reach
/// `VARCHAR(200)` still padded.
///
/// [#575]: https://github.com/sujanto-gaws/kelir/issues/575
#[tokio::test]
async fn unicode_whitespace_is_blank_and_trimmed_from_a_role_code_and_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (role_code, name, path) in [
        ("\u{00A0}\u{3000}", "Only Spaces", "roleCode"),
        ("ROLE-NBSP-NAME", "\u{2003}\u{00A0}", "name"),
    ] {
        let response = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": role_code, "name": name }),
            )
            .await;
        assert_refused_at(&response, path, "REQUIRED");
    }
    assert_eq!(roles_with_code(&app, "ROLE-NBSP-NAME").await, 0);

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({
                "roleCode": "\u{00A0}ROLE-PADDED\u{3000}",
                "name": "\u{2003}Padded\u{00A0}",
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = role_id(&app, "ROLE-PADDED").await;
    assert_eq!(stored_name(&app, id).await, "Padded");

    // 200 characters once trimmed: accepted, and stored trimmed rather than
    // sent to `VARCHAR(200)` at 202.
    let renamed = "M".repeat(200);
    let updated = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "name": format!("\u{00A0}{renamed}\u{3000}") }),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    assert_eq!(stored_name(&app, id).await, renamed);

    let blanked = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "name": "\u{3000}" }),
        )
        .await;
    assert_refused_at(&blanked, "name", "REQUIRED");
    assert_eq!(stored_name(&app, id).await, renamed);
}

/// The five code points #616 names. None is `char::is_whitespace`, so
/// `str::trim` kept each and a value of them alone was not blank.
const ZERO_WIDTH: [char; 5] = ['\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}', '\u{FEFF}'];

/// **[#616]: a role code or name of zero-width characters alone is blank.**
/// #575 made whitespace blank; these five are not whitespace, so a role with
/// a code or name that shows nothing was stored. Each is now `REQUIRED` at its
/// own path, on create and on update, and nothing is written or changed.
///
/// [#616]: https://github.com/sujanto-gaws/kelir/issues/616
#[tokio::test]
async fn zero_width_characters_alone_are_blank_in_a_role_code_and_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-ZERO-WIDTH", "name": "Before" }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = role_id(&app, "ROLE-ZERO-WIDTH").await;

    for c in ZERO_WIDTH {
        let blank = format!("{c}{c}");

        let blank_code = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": blank, "name": "Blank Code" }),
            )
            .await;
        assert_refused_at(&blank_code, "roleCode", "REQUIRED");
        assert_eq!(roles_with_code(&app, &blank).await, 0);

        let blank_name = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": "ROLE-BLANK-NAME", "name": format!(" {c} ") }),
            )
            .await;
        assert_refused_at(&blank_name, "name", "REQUIRED");
        assert_eq!(roles_with_code(&app, "ROLE-BLANK-NAME").await, 0);

        let renamed = app
            .put(
                &format!("/api/v1/identity/roles/{id}"),
                Some(&token),
                json!({ "name": c.to_string() }),
            )
            .await;
        assert_refused_at(&renamed, "name", "REQUIRED");
        assert_eq!(
            stored_name(&app, id).await,
            "Before",
            "a refused update must leave the name as it was"
        );
    }
}

/// D-121's five ([#805]): U+061C, then the four Hangul fillers.
const D_121: [char; 5] = ['\u{061C}', '\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}'];

const EDGE_MESSAGE: &str = "Role code may not begin or end with a character that shows nothing";

/// **D-120 ([#805]): a role code with an invisible edge is refused.** It was
/// stored as sent (#616), so `\u{200B}ROLE-LOOKALIKE` stood beside
/// `ROLE-LOOKALIKE` reading the same. Now each of D-121's five at either end,
/// and U+200B at the start, is one `INVALID_FORMAT` at `roleCode`, and no row
/// is written. The edge is the trimmed value's. The order is blank, then
/// length, then edge: a code of the five alone is `REQUIRED`, and one at the
/// edge of 64 characters is still counted and `TOO_LONG`.
///
/// [#805]: https://github.com/sujanto-gaws/kelir/issues/805
#[tokio::test]
async fn an_invisible_character_at_the_edge_of_a_role_code_is_refused_and_counted() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut edged: Vec<String> = D_121
        .iter()
        .flat_map(|c| [format!(" {c}ROLE-EDGED "), format!("ROLE-EDGED{c} ")])
        .collect();
    edged.push("\u{200B}ROLE-LOOKALIKE".to_owned());
    assert_eq!(edged.len(), 11);

    for code in &edged {
        let response = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": code, "name": "Edged" }),
            )
            .await;
        assert_refused_at(&response, "roleCode", "INVALID_FORMAT");
        let detail = &response.body["error"]["details"][0];
        assert_eq!(detail["rule"], "pattern", "{}", response.body);
        assert_eq!(detail["message"], EDGE_MESSAGE, "{}", response.body);
        assert_eq!(roles_with_code(&app, code.trim()).await, 0, "{code:?}");
    }
    assert_eq!(roles_with_code(&app, "ROLE-EDGED").await, 0);

    // A name's invisible edge is still accepted and stored as sent.
    let named = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-NAMED", "name": "Admin\u{FEFF}" }),
        )
        .await;
    assert_eq!(named.status, StatusCode::CREATED, "{}", named.body);
    let id = role_id(&app, "ROLE-NAMED").await;
    assert_eq!(stored_name(&app, id).await, "Admin\u{FEFF}");

    for c in D_121 {
        let blank = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": format!(" {c} {c}"), "name": "Blank" }),
            )
            .await;
        assert_refused_at(&blank, "roleCode", "REQUIRED");

        let long = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": format!("{}{c}", "C".repeat(64)), "name": "Long" }),
            )
            .await;
        assert_refused_at(&long, "roleCode", "TOO_LONG");

        let at_bound = format!("{}{c}", "C".repeat(63));
        let edge = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": at_bound, "name": "Edge" }),
            )
            .await;
        assert_refused_at(&edge, "roleCode", "INVALID_FORMAT");
        assert_eq!(roles_with_code(&app, &at_bound).await, 0);

        let both = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": format!("{c}ROLE-BOTH"), "name": " " }),
            )
            .await;
        assert_eq!(
            placed_details(&both),
            [
                detail("roleCode", "pattern", "INVALID_FORMAT"),
                detail("name", "required", "REQUIRED"),
            ]
        );
    }
}

/// **What D-120 leaves alone ([#805]).** An invisible character inside a
/// code is stored as sent and counted: 64 characters with one inside are
/// accepted, 65 are `TOO_LONG`. A name with an invisible edge is stored as
/// sent on create and on update.
///
/// [#805]: https://github.com/sujanto-gaws/kelir/issues/805
#[tokio::test]
async fn an_invisible_character_inside_a_role_code_or_at_a_names_edge_is_kept() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, c) in ['\u{200B}', '\u{200D}', '\u{3164}'].into_iter().enumerate() {
        let code = format!("AD{c}MIN");
        let created = app
            .post(
                "/api/v1/identity/roles",
                Some(&token),
                json!({ "roleCode": code, "name": format!("Admin {index}\u{FEFF}") }),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        let id = role_id(&app, &code).await;
        assert_eq!(
            stored_name(&app, id).await,
            format!("Admin {index}\u{FEFF}")
        );
    }

    let inner = format!("C\u{3164}{}", "C".repeat(62));
    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": inner, "name": "Inner" }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = role_id(&app, &inner).await;

    let over = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": format!("{inner}C"), "name": "Over" }),
        )
        .await;
    assert_refused_at(&over, "roleCode", "TOO_LONG");

    let renamed = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "name": "Inner\u{FEFF}" }),
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.body);
    assert_eq!(stored_name(&app, id).await, "Inner\u{FEFF}");
}

/// **An update takes no code ([#575], [#805]).** A `roleCode` on an update,
/// even one with an invisible edge, is still an unknown field. A role whose
/// code was stored with an invisible edge before D-120 is not repaired and can
/// still be renamed, its code untouched; a blank name is still `REQUIRED`.
///
/// [#575]: https://github.com/sujanto-gaws/kelir/issues/575
/// [#805]: https://github.com/sujanto-gaws/kelir/issues/805
#[tokio::test]
async fn a_role_stored_with_an_invisible_edge_can_still_be_renamed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let legacy = "\u{200B}LEGACY";
    let id =
        fixtures::create_role_with_permissions(&app.pool, fixtures::SYSTEM_TENANT_ID, legacy, &[])
            .await;
    let uri = format!("/api/v1/identity/roles/{id}");
    let before = stored_name(&app, id).await;

    let carried = app
        .put(
            &uri,
            Some(&token),
            json!({ "roleCode": "\u{3164}ADMIN", "name": "Renamed" }),
        )
        .await;
    assert_refused_at(&carried, "roleCode", "UNKNOWN_FIELD");
    assert_eq!(stored_name(&app, id).await, before);

    let blank = app.put(&uri, Some(&token), json!({ "name": " " })).await;
    assert_refused_at(&blank, "name", "REQUIRED");

    let renamed = app
        .put(&uri, Some(&token), json!({ "name": "Legacy" }))
        .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.body);
    assert_eq!(stored_name(&app, id).await, "Legacy");
    assert_eq!(roles_with_code(&app, legacy).await, 1);
}

/// **[#575]: a role's code is fixed once created.** An update that carries a
/// `roleCode`, even a blank one, is refused as an unknown field rather than
/// silently ignored; and an explicit `null` name leaves the name as a missing
/// one does.
///
/// [#575]: https://github.com/sujanto-gaws/kelir/issues/575
#[tokio::test]
async fn an_update_cannot_carry_a_role_code_and_a_null_name_is_left_alone() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-FIXED", "name": "Fixed" }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = role_id(&app, "ROLE-FIXED").await;

    let carried = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "roleCode": "   ", "name": "Renamed" }),
        )
        .await;
    assert_refused_at(&carried, "roleCode", "UNKNOWN_FIELD");
    assert_eq!(stored_name(&app, id).await, "Fixed");
    assert_eq!(roles_with_code(&app, "ROLE-FIXED").await, 1);

    let nulled = app
        .put(
            &format!("/api/v1/identity/roles/{id}"),
            Some(&token),
            json!({ "name": null, "description": "Described" }),
        )
        .await;
    assert_eq!(nulled.status, StatusCode::OK, "{}", nulled.body);
    assert_eq!(stored_name(&app, id).await, "Fixed");
}

/// The role's `description` as `GET /identity/roles/{id}` answers it.
async fn read_description(app: &TestApp, token: &str, role: Uuid) -> Value {
    let read = app
        .get(&format!("/api/v1/identity/roles/{role}"), Some(token))
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    read.data()["description"].clone()
}

/// **[#971]: a blank role `description` is stored as null** (record 25's B1).
/// Empty, spaces or U+200B alone reads back null from the create's answer and
/// from `GET`; a visible one is stored trimmed, its invisible edge kept. On an
/// edit, a blank leaves the stored description, as an absent one does.
///
/// [#971]: https://github.com/sujanto-gaws/kelir/issues/971
#[tokio::test]
async fn a_blank_role_description_is_stored_as_null_and_an_edit_keeps_the_stored_one() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, (sent, stored)) in fixtures::OPTIONAL_TEXTS.into_iter().enumerate() {
        let code = format!("ROLE-TEXT-{index}");
        let body = json!({ "roleCode": code, "name": "Texts", "description": sent });
        let created = app.post("/api/v1/identity/roles", Some(&token), body).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        assert_eq!(
            created.data()["description"].as_str(),
            stored,
            "answered, sent {sent:?}"
        );

        let read = read_description(&app, &token, role_id(&app, &code).await).await;
        assert_eq!(read.as_str(), stored, "stored, sent {sent:?}");
    }

    let body = json!({ "roleCode": "ROLE-KEPT", "name": "Kept", "description": "kept" });
    let created = app.post("/api/v1/identity/roles", Some(&token), body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = role_id(&app, "ROLE-KEPT").await;

    for blank in fixtures::BLANK_TEXTS {
        let edit = json!({ "description": blank });
        let edited = app
            .put(&format!("/api/v1/identity/roles/{id}"), Some(&token), edit)
            .await;
        assert_eq!(edited.status, StatusCode::OK, "{blank:?}: {}", edited.body);
        assert_eq!(
            read_description(&app, &token, id).await,
            "kept",
            "{blank:?}"
        );
    }

    // A blank stored before #971 is not repaired: it reads back as written.
    sqlx::query("UPDATE roles SET description = '   ' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("the stored blank");
    assert_eq!(read_description(&app, &token, id).await, "   ");
}

/// **[#575]: authorization is decided before the body is read.** A caller
/// holding `identity:role:read` but neither `identity:role:create` nor
/// `identity:role:update` is answered 403, never a 422 whose details describe
/// the rules to somebody who may not use the route.
///
/// [#575]: https://github.com/sujanto-gaws/kelir/issues/575
#[tokio::test]
async fn a_caller_without_the_permission_is_refused_before_the_body_is_validated() {
    let app = TestApp::spawn().await;

    let reader = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "ROLE-ROLE-READER",
        &["identity:role:read"],
    )
    .await;
    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "role.reader",
        "role.reader@kelir.test",
        PASSWORD,
        &[reader],
    )
    .await;
    let token = app.sign_in("role.reader", PASSWORD).await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": " ", "name": "N".repeat(201) }),
        )
        .await;
    let updated = app
        .put(
            &format!("/api/v1/identity/roles/{reader}"),
            Some(&token),
            json!({ "name": "" }),
        )
        .await;

    for (route, response) in [("POST", &created), ("PUT", &updated)] {
        assert_eq!(
            response.status,
            StatusCode::FORBIDDEN,
            "{route} /identity/roles answered {} to a caller without the permission: {}",
            response.status,
            response.body
        );
        assert_eq!(response.error_code(), Some("FORBIDDEN"));
        assert!(
            response.body["error"]["details"]
                .as_array()
                .is_none_or(Vec::is_empty),
            "a 403 must not carry validation details: {}",
            response.body
        );
    }
}

// ---------------------------------------------------------------------------
// #1000: a role's creation, edit and delete audit the stored row
// ---------------------------------------------------------------------------

/// The role as `GET /identity/roles/{id}` answers it, in the keys a `Role.*`
/// audit half holds: `name`, `description` and every permission id, sorted.
async fn stored_role(app: &TestApp, token: &str, role: &str) -> serde_json::Value {
    let read = app
        .get(&format!("/api/v1/identity/roles/{role}"), Some(token))
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    let role = read.data();
    let ids = role["permissions"].as_array().expect("permissions");
    sorted(json!({
        "name": role["name"],
        "description": role["description"],
        "permissionIds": ids.iter().map(|p| p["id"].clone()).collect::<Vec<_>>(),
    }))
}

/// `value` with its `permissionIds` sorted, so the order is not compared.
fn sorted(mut value: serde_json::Value) -> serde_json::Value {
    if let Some(ids) = value
        .get_mut("permissionIds")
        .and_then(|i| i.as_array_mut())
    {
        ids.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
    }
    value
}

/// Every row of `event_type` on the role, read back through
/// `GET /api/v1/audit` (FR-AUD-004), each checked for its object, actor and
/// time, with its two halves sorted.
async fn audit_rows(app: &TestApp, token: &str, role: &str, event_type: &str) -> Vec<Value> {
    let uri = format!("/api/v1/audit?objectType=ROLE&objectId={role}&eventType={event_type}");
    let read = app.get(&uri, Some(token)).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    let admin: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(common::ADMIN_USERNAME)
        .fetch_one(&app.pool)
        .await
        .expect("the administrator");
    let mut rows = read.data().as_array().expect("a page").clone();
    for row in &mut rows {
        assert_eq!(row["objectType"], "ROLE");
        assert_eq!(row["actorUserId"], admin.to_string(), "the actor");
        assert!(row["occurredAt"].is_string(), "a timestamp: {row}");
        assert_eq!(row["valuesWithheld"], json!(false), "{row}");
        for half in ["oldValue", "newValue"] {
            row[half] = sorted(row[half].take());
        }
    }
    rows
}

/// The one row of `event_type` on the role, as [`audit_rows`] reads it.
async fn audited(app: &TestApp, token: &str, role: &str, event_type: &str) -> Value {
    let rows = audit_rows(app, token, role, event_type).await;
    assert_eq!(rows.len(), 1, "one {event_type} row: {rows:?}");
    rows[0].clone()
}

/// **[#1000]: each of a role's events audits the role as stored.** The
/// creation's new value, and both halves of each edit, are the stored row:
/// a partial edit audits the name and permissions it did not send as they
/// are, and a padded name trimmed. An edit that changes the permission set is
/// `PERMISSION_CHANGE`, any other `UPDATE`. The delete audits the row it
/// removed. Built from the request, every assertion here fails.
///
/// [#1000]: https://github.com/sujanto-gaws/kelir/issues/1000
#[tokio::test]
async fn a_roles_creation_edits_and_delete_audit_the_stored_row() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let read = permission_id(&app, "identity:user:read").await;
    let list = permission_id(&app, "identity:role:read").await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-AUD-1000", "name": "  Buyers  ",
                    "description": "Buys things", "permissionIds": [read] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let role = created.data()["id"].as_str().expect("an id").to_owned();
    let first = stored_role(&app, &token, &role).await;
    assert_eq!(first["name"], "Buyers");

    let row = audited(&app, &token, &role, "Role.Created").await;
    assert_eq!(row["action"], "CREATE");
    assert_eq!(row["oldValue"], serde_json::Value::Null);
    assert_eq!(row["newValue"], first, "the created row as stored");

    // A partial edit: the name only, padded.
    let edit = app
        .put(
            &format!("/api/v1/identity/roles/{role}"),
            Some(&token),
            json!({ "name": "  Senior buyers  " }),
        )
        .await;
    assert_eq!(edit.status, StatusCode::OK, "{}", edit.body);
    let second = stored_role(&app, &token, &role).await;
    let row = audited(&app, &token, &role, "Role.Updated").await;
    assert_eq!(row["action"], "UPDATE", "the permissions did not change");
    assert_eq!(row["oldValue"], first);
    assert_eq!(
        row["newValue"], second,
        "the description and permissions it did not send, as stored"
    );

    // The permission set changes: one row, PERMISSION_CHANGE, both halves whole.
    let edit = app
        .put(
            &format!("/api/v1/identity/roles/{role}"),
            Some(&token),
            json!({ "permissionIds": [list, read] }),
        )
        .await;
    assert_eq!(edit.status, StatusCode::OK, "{}", edit.body);
    let third = stored_role(&app, &token, &role).await;
    let rows = audit_rows(&app, &token, &role, "Role.Updated").await;
    assert_eq!(rows.len(), 2, "one row per edit: {rows:?}");
    let latest = rows
        .iter()
        .find(|row| row["action"] == "PERMISSION_CHANGE")
        .expect("the permission change");
    assert_eq!(latest["oldValue"], second);
    assert_eq!(latest["newValue"], third);
    assert_eq!(third["name"], "Senior buyers");
    assert_eq!(third["description"], "Buys things");

    let deleted = app
        .delete(&format!("/api/v1/identity/roles/{role}"), Some(&token))
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);
    let row = audited(&app, &token, &role, "Role.Deleted").await;
    assert_eq!(row["action"], "DELETE");
    assert_eq!(row["oldValue"], third, "the row the delete removed");
    assert_eq!(row["newValue"], serde_json::Value::Null);
}

/// **[#1000]: the same permission set sent again, in another order, is an
/// `UPDATE`.** The action says whether the stored set changed, not whether
/// the request named permissions.
///
/// [#1000]: https://github.com/sujanto-gaws/kelir/issues/1000
#[tokio::test]
async fn a_role_edit_resending_its_permissions_is_an_update() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let read = permission_id(&app, "identity:user:read").await;
    let list = permission_id(&app, "identity:role:read").await;

    let created = app
        .post(
            "/api/v1/identity/roles",
            Some(&token),
            json!({ "roleCode": "ROLE-AUD-1000-SAME", "name": "Same", "permissionIds": [read, list] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let role = created.data()["id"].as_str().expect("an id").to_owned();
    let before = stored_role(&app, &token, &role).await;

    let edit = app
        .put(
            &format!("/api/v1/identity/roles/{role}"),
            Some(&token),
            // Stored by code as [list, read]: the request's order differs.
            json!({ "permissionIds": [read, list] }),
        )
        .await;
    assert_eq!(edit.status, StatusCode::OK, "{}", edit.body);

    let row = audited(&app, &token, &role, "Role.Updated").await;
    assert_eq!(row["action"], "UPDATE");
    assert_eq!(row["oldValue"], before);
    assert_eq!(row["newValue"], before);
}

/// How many requests wait on a row lock of `roles` now.
async fn waiting_on_roles(app: &TestApp) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity
         WHERE datname = current_database() AND wait_event_type = 'Lock'
           AND query ~* '\\mroles\\M'",
    )
    .fetch_one(&app.pool)
    .await
    .expect("read pg_stat_activity")
}

/// **[#1000]: two edits of one role at once audit one history.** The test
/// holds the role's row `FOR SHARE` until both edits wait on it. The edit
/// that goes first audits the original row as its "before"; the other audits
/// the row the first committed. A "before" read ahead of the edit's lock
/// gives both edits the original.
///
/// [#1000]: https://github.com/sujanto-gaws/kelir/issues/1000
#[tokio::test]
async fn two_edits_of_one_role_at_once_audit_one_history() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let id = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "ROLE-AUD-1000-RACE",
        &[],
    )
    .await;
    let role = id.to_string();
    let original = stored_role(&app, &token, &role).await;

    let mut holder = app.pool.begin().await.expect("begin the holder");
    sqlx::query("SELECT 1 FROM roles WHERE id = $1 FOR SHARE")
        .bind(id)
        .execute(&mut *holder)
        .await
        .expect("hold the role's row");
    let edits = ["Raced X", "Raced Y"].map(|name| {
        let (app, token, role) = (std::sync::Arc::clone(&app), token.clone(), role.clone());
        tokio::spawn(async move {
            let uri = format!("/api/v1/identity/roles/{role}");
            app.put(&uri, Some(&token), json!({ "name": name })).await
        })
    });
    let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
    while waiting_on_roles(&app).await < 2 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "both edits should wait on the row"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    holder.rollback().await.expect("release the role's row");
    for edit in edits {
        let answered = tokio::time::timeout(common::gate::PATIENCE, edit)
            .await
            .expect("an edit never answered")
            .expect("an edit panicked");
        assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    }

    let rows = audit_rows(&app, &token, &role, "Role.Updated").await;
    assert_eq!(rows.len(), 2, "each edit writes one row: {rows:?}");
    let earlier = rows
        .iter()
        .position(|row| row["oldValue"] == original)
        .expect("one edit's before is the original row");
    let later = &rows[1 - earlier];
    assert_eq!(
        later["oldValue"], rows[earlier]["newValue"],
        "the later before is the earlier after"
    );
    assert_eq!(later["newValue"], stored_role(&app, &token, &role).await);
}
