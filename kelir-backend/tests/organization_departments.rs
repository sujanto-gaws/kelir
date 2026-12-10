//! Departments, through the API (#28, FR-ORG-002 and FR-IDM-008's edge).
//!
//! **The hierarchy tests are the reason this file is long.** `departments` is
//! the third self-referencing tree in this codebase, after `mdm_facilities`
//! (#141) and the two RAD tables nothing writes yet (#191). The first one cost
//! three issues to get right — #133 for the missing transaction, #134 for the
//! depth bound that allowed the corruption it was there to survive, and #137
//! for a reference re-read too early — and every one of those is a test here.

mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

async fn create(app: &TestApp, token: &str, body: Value) -> common::TestResponse {
    app.send(
        Method::POST,
        "/api/v1/organization/departments",
        Some(token),
        Some(body),
    )
    .await
}

/// A department, created through the API and returning its surrogate id.
async fn department(app: &TestApp, token: &str, code: &str, parent: Option<&str>) -> Uuid {
    let mut body = json!({ "departmentId": code, "name": code });

    if let Some(parent) = parent {
        body["parentDepartmentId"] = json!(parent);
    }

    let response = create(app, token, body).await;

    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "creating {code} failed: {}",
        response.body
    );

    response.body["data"]["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

async fn move_under(app: &TestApp, token: &str, id: Uuid, parent: &str) -> common::TestResponse {
    app.send(
        Method::PUT,
        &format!("/api/v1/organization/departments/{id}"),
        Some(token),
        Some(json!({ "parentDepartmentId": parent })),
    )
    .await
}

#[tokio::test]
async fn a_department_is_created_read_back_and_listed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-PROC", None).await;

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/organization/departments/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.body["data"]["departmentCode"], "DEPT-PROC");
    assert_eq!(
        read.body["data"]["status"], "ACTIVE",
        "the default when none is sent"
    );

    let listed = app
        .send(
            Method::GET,
            "/api/v1/organization/departments",
            Some(&token),
            None,
        )
        .await;

    assert_eq!(listed.status, StatusCode::OK);
    assert!(!listed.body["data"].as_array().expect("a page").is_empty());
}

/// **[#797]: blank is `is_blank_text`.** A department code or name of U+200B
/// alone shows nothing and is `REQUIRED` at its path, on create and on update;
/// a name with a visible character keeps an invisible edge, as `str::trim`
/// leaves it, and reads back so.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_department_code_or_name_that_shows_nothing_is_required() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    create(
        &app,
        &token,
        json!({ "departmentId": "\u{200B}", "name": "N" }),
    )
    .await
    .assert_refused_at("departmentId", "REQUIRED");
    create(
        &app,
        &token,
        json!({ "departmentId": "D-ZW", "name": "\u{200B}" }),
    )
    .await
    .assert_refused_at("name", "REQUIRED");

    let created = create(
        &app,
        &token,
        json!({ "departmentId": "D-ZW", "name": " \u{200B}Finance " }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let uri = format!(
        "/api/v1/organization/departments/{}",
        created.body["data"]["id"].as_str().expect("an id")
    );
    app.put(&uri, Some(&token), json!({ "name": "\u{FEFF}" }))
        .await
        .assert_refused_at("name", "REQUIRED");
    let read = app.get(&uri, Some(&token)).await;
    assert_eq!(read.body["data"]["name"], "\u{200B}Finance");
}

/// **[#797]: an optional reference that shows nothing is absent.** A
/// `parentDepartmentId` or `managerPartyId` of U+200B or U+FEFF alone names
/// no department and no party: it is stored NULL on a create, and clears the
/// stored parent on an edit, as a whitespace-only one does. Before, it was
/// looked up as a code and refused `NOT_FOUND`.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_reference_that_shows_nothing_is_stored_as_none() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    department(&app, &token, "D-TOP", None).await;

    for (index, blank) in ["\u{200B}", " \u{FEFF}", "  "].into_iter().enumerate() {
        let created = create(
            &app,
            &token,
            json!({
                "departmentId": format!("D-OPT-{index}"),
                "name": "N",
                "parentDepartmentId": blank,
                "managerPartyId": blank,
            }),
        )
        .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        let id: Uuid = created.body["data"]["id"]
            .as_str()
            .expect("an id")
            .parse()
            .expect("a uuid");

        let stored = || async {
            sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
                "SELECT parent_department_id, manager_party_id FROM departments WHERE id = $1",
            )
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the department")
        };
        assert_eq!(stored().await, (None, None), "{blank:?}");

        let moved = move_under(&app, &token, id, "D-TOP").await;
        assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
        assert!(stored().await.0.is_some());

        let cleared = move_under(&app, &token, id, blank).await;
        assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.body);
        assert_eq!(stored().await, (None, None), "{blank:?} on an edit");
    }
}

/// The gap that made this the strongest of the four carry-overs.
///
/// `master_data` validates a party role's department against `departments`, so
/// a consumer has depended on rows nothing could create since Sprint 5. This
/// asserts the surface now closes that loop end to end.
#[tokio::test]
async fn a_created_department_satisfies_the_master_data_consumer() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-HR", None).await;

    // The very query `master_data/repository/role.rs` runs to validate the
    // department id an employee profile carries.
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM departments
         WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL)",
    )
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the query master data runs");

    assert!(
        visible,
        "the department surface exists so that master data's check can pass"
    );
}

#[tokio::test]
async fn a_department_nests_under_another() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    department(&app, &token, "DEPT-ROOT", None).await;
    let child = department(&app, &token, "DEPT-CHILD", Some("DEPT-ROOT")).await;

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/organization/departments/{child}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        read.body["data"]["parentDepartmentId"], "DEPT-ROOT",
        "the parent comes back as its code, not a UUID the caller never sent"
    );
}

#[tokio::test]
async fn a_parent_that_does_not_exist_is_refused_by_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = create(
        &app,
        &token,
        json!({
            "departmentId": "DEPT-ORPHAN",
            "name": "Orphan",
            "parentDepartmentId": "DEPT-NOWHERE"
        }),
    )
    .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.body["error"]["details"][0]["path"], "parentDepartmentId",
        "body {}",
        response.body
    );
}

#[tokio::test]
async fn a_department_cannot_be_its_own_parent() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-SELF", None).await;
    let response = move_under(&app, &token, id, "DEPT-SELF").await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.body["error"]["details"][0]["code"], "CYCLE");
}

/// A ring of three — the case a self-parent check does not cover.
///
/// This is what #191 is still open about for the RAD tables, and what #141 had
/// to fix on facilities. A `CHECK` constraint can express *not itself*; only an
/// ancestor walk can express *not one of its own descendants*.
#[tokio::test]
async fn a_ring_of_three_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let a = department(&app, &token, "DEPT-A", None).await;
    department(&app, &token, "DEPT-B", Some("DEPT-A")).await;
    department(&app, &token, "DEPT-C", Some("DEPT-B")).await;

    // A → B → C already. Moving A under C would close the ring.
    let response = move_under(&app, &token, a, "DEPT-C").await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "A is above C, so putting A under C makes A its own ancestor; body {}",
        response.body
    );
    assert_eq!(response.body["error"]["details"][0]["code"], "CYCLE");
}

/// A move the walk cannot verify is refused, not allowed.
///
/// #134's lesson, and the subtle one: past the depth bound the root is simply
/// absent from the walk, so "is `id` on this path?" answers *no* about a
/// department that is on it. Treating a prefix as the whole path is the bound
/// creating the corruption it exists to survive.
#[tokio::test]
async fn a_chain_deeper_than_the_bound_is_refused_rather_than_assumed_safe() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // 70 deep, against a bound of 64. Built directly rather than through the
    // API: the point is the walk, not the create path, and 70 requests to set
    // up one assertion is a slow test for no extra coverage.
    let mut previous: Option<Uuid> = None;
    let mut first = None;

    for index in 0..70 {
        let id = Uuid::now_v7();

        sqlx::query(
            "INSERT INTO departments (id, tenant_id, department_code, name, parent_department_id)
             VALUES ($1, $2, $3, $3, $4)",
        )
        .bind(id)
        .bind(fixtures::SYSTEM_TENANT_ID)
        .bind(format!("DEPT-DEEP-{index:03}"))
        .bind(previous)
        .execute(&app.pool)
        .await
        .expect("insert a link in the chain");

        if first.is_none() {
            first = Some(id);
        }

        previous = Some(id);
    }

    let root = first.expect("the chain has a root");
    let response = move_under(&app, &token, root, "DEPT-DEEP-069").await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    assert_eq!(
        response.body["error"]["details"][0]["code"], "TOO_DEEP",
        "the caller is told the depth is the reason; \"no\" without one is \
         indistinguishable from a defect. Body: {}",
        response.body
    );
}

/// Two re-parentings that each pass alone must not close a loop together.
///
/// **#133's exact counter-example, on a new table.** With `B → C` and `D → A`
/// stored, one caller moving `A` under `B` and another moving `C` under `D`
/// each walk a path the other is about to change. Locking only each caller's
/// own row and its parent locks `{A,B}` and `{C,D}` — disjoint, nothing
/// serialises, and the result is `A → B → C → D → A`.
///
/// The tenant-wide advisory lock is what stops it: the two requests serialise,
/// the second walks the tree the first left behind, and exactly one is refused.
///
/// **It repeats twenty times, and the repetition is not padding.** With a
/// single pair the two requests usually do not interleave inside the dangerous
/// window at all, so removing the lock left this test green — the mutation
/// survived, which is #118's lesson again: a harness has to reach the
/// concurrency it claims to test.
#[tokio::test]
async fn two_concurrent_re_parentings_cannot_close_a_loop_between_them() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;

    for round in 0..20 {
        race_one_quad(&app, &token, round).await;
    }

    // Storage is a tree: walking up from every department terminates. Asserted
    // once over everything the rounds built — a cycle anywhere is the failure.
    let cycles: i64 = sqlx::query_scalar(
        r#"
        WITH RECURSIVE up AS (
            SELECT id, parent_department_id, 1 AS depth, ARRAY[id] AS seen
            FROM departments WHERE tenant_id = $1 AND deleted_at IS NULL
            UNION ALL
            SELECT d.id, d.parent_department_id, up.depth + 1, up.seen || d.id
            FROM departments d
            JOIN up ON d.id = up.parent_department_id
            WHERE d.tenant_id = $1 AND d.deleted_at IS NULL
              AND NOT d.id = ANY (up.seen) AND up.depth < 100
        )
        SELECT count(*) FROM up WHERE depth >= 100
        "#,
    )
    .bind(fixtures::SYSTEM_TENANT_ID)
    .fetch_one(&app.pool)
    .await
    .expect("the walk is queryable");

    assert_eq!(cycles, 0, "a cycle reached storage");
}

/// One round of the race: four fresh departments, two concurrent moves.
async fn race_one_quad(app: &Arc<TestApp>, token: &str, round: usize) {
    let token = token.to_owned();

    // The stored edges are `B → C` and `D → A`, where `X → Y` means X's parent
    // is Y. So B is created *under* C, and D under A.
    let a_code = format!("DEPT-RA-{round:02}");
    let b_code = format!("DEPT-RB-{round:02}");
    let c_code = format!("DEPT-RC-{round:02}");
    let d_code = format!("DEPT-RD-{round:02}");

    let a = department(app, &token, &a_code, None).await;
    let c = department(app, &token, &c_code, None).await;
    department(app, &token, &b_code, Some(&c_code)).await;
    department(app, &token, &d_code, Some(&a_code)).await;

    // The two moves that would complete `A → B → C → D → A` between them.
    let first = {
        let app = Arc::clone(app);
        let token = token.clone();
        tokio::spawn(async move { move_under(&app, &token, a, &b_code).await })
    };
    let second = {
        let app = Arc::clone(app);
        let token = token.clone();
        tokio::spawn(async move { move_under(&app, &token, c, &d_code).await })
    };

    let first = first.await.expect("the first move did not panic");
    let second = second.await.expect("the second move did not panic");

    let refused = [&first, &second]
        .iter()
        .filter(|response| response.status == StatusCode::UNPROCESSABLE_ENTITY)
        .count();

    assert_eq!(
        refused, 1,
        "round {round}: exactly one of the two moves closes the loop and must be \
         refused; got {} and {}",
        first.status, second.status
    );
}

#[tokio::test]
async fn a_department_with_dependents_is_refused_rather_than_retired() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let parent = department(&app, &token, "DEPT-PARENT", None).await;
    department(&app, &token, "DEPT-KID", Some("DEPT-PARENT")).await;

    let response = app
        .send(
            Method::DELETE,
            &format!("/api/v1/organization/departments/{parent}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::CONFLICT,
        "retiring it would orphan the sub-department; body {}",
        response.body
    );
}

#[tokio::test]
async fn a_department_with_nothing_pointing_at_it_is_retired() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-UNUSED", None).await;

    let deleted = app
        .send(
            Method::DELETE,
            &format!("/api/v1/organization/departments/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/organization/departments/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::NOT_FOUND);
}

/// How many `Department.Deleted` audit records name department `id`.
async fn deleted_audits(app: &TestApp, id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE event_type = 'Department.Deleted' AND object_id = $1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("count the delete audits")
}

/// A user of the system tenant holding no role, returning its id.
async fn plain_user(app: &TestApp, username: &str) -> Uuid {
    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[],
    )
    .await
}

/// `user` granted `role` within `department`, in `executor`'s transaction.
async fn grant_within<'e, E: sqlx::PgExecutor<'e>>(
    executor: E,
    user: Uuid,
    role: Uuid,
    department: Uuid,
) {
    sqlx::query(
        "INSERT INTO user_roles (id, tenant_id, user_id, role_id, department_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(user)
    .bind(role)
    .bind(department)
    .execute(executor)
    .await
    .expect("grant the role within the department");
}

/// Deletes department `id` through the API.
async fn delete(app: &TestApp, token: &str, id: Uuid) -> common::TestResponse {
    app.send(
        Method::DELETE,
        &format!("/api/v1/organization/departments/{id}"),
        Some(token),
        None,
    )
    .await
}

/// **A department a live role grant is scoped to is refused rather than
/// retired, and retires once the grant is revoked** ([#902], the product
/// owner's ruling of 2026-12-09).
///
/// `user_roles.department_id` is the grant `DEPARTMENT_ROLE` resolves against
/// (JWSS §5.3). Before the fix the delete counted only sub-departments, users
/// and employee profiles, so it answered 204 and left the grant naming a
/// department no read returns. The bystander grant on another department, the
/// deleted grant, and the grant of a deleted user count for nothing: the first
/// is not this department's, and the other two can never reach an inbox.
///
/// **Seen red** before the fix: `204 No Content` where the 409 is asserted.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_department_a_role_grant_is_scoped_to_is_refused_until_the_grant_is_revoked() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let scoped = department(&app, &token, "DEPT-GRANTED", None).await;
    let elsewhere = department(&app, &token, "DEPT-ELSEWHERE", None).await;
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "DEPT-SCOPED-ROLE",
        &["document:read"],
    )
    .await;

    let grant = |user: Uuid, department: Uuid, deleted: bool| {
        let pool = app.pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO user_roles (id, tenant_id, user_id, role_id, department_id, deleted_at)
                 VALUES ($1, $2, $3, $4, $5, CASE WHEN $6 THEN now() END)",
            )
            .bind(Uuid::now_v7())
            .bind(fixtures::SYSTEM_TENANT_ID)
            .bind(user)
            .bind(role)
            .bind(department)
            .bind(deleted)
            .execute(&pool)
            .await
            .expect("grant the role within the department");
        }
    };

    let holder = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "dept.grant.holder",
        "dept.grant.holder@example.test",
        common::ADMIN_PASSWORD,
        &[],
    )
    .await;
    let departed = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "dept.grant.departed",
        "dept.grant.departed@example.test",
        common::ADMIN_PASSWORD,
        &[],
    )
    .await;
    let bystander = fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "dept.grant.bystander",
        "dept.grant.bystander@example.test",
        common::ADMIN_PASSWORD,
        &[],
    )
    .await;

    grant(holder, scoped, false).await;
    grant(bystander, scoped, true).await;
    grant(bystander, elsewhere, false).await;
    grant(departed, scoped, false).await;
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(departed)
        .execute(&app.pool)
        .await
        .expect("delete the departed user");

    let refused = delete(&app, &token, scoped).await;
    assert_eq!(
        refused.status,
        StatusCode::CONFLICT,
        "retiring it would strand a live grant scoped to it; body {}",
        refused.body
    );
    assert_eq!(refused.error_code(), Some("CONFLICT"));
    let message = refused.body["error"]["message"]
        .as_str()
        .expect("a message");
    assert!(
        message.contains("1 live department-scoped role grant(s)")
            && message.contains("0 open task(s)"),
        "the refusal names what still points at it: {message}"
    );
    assert_eq!(
        app.get(
            &format!("/api/v1/organization/departments/{scoped}"),
            Some(&token)
        )
        .await
        .status,
        StatusCode::OK,
        "the refused delete removed the department"
    );
    assert_eq!(
        deleted_audits(&app, scoped).await,
        0,
        "a refused delete wrote its audit"
    );

    // Revoked the way an administrator revokes it: the user's roles replaced.
    let revoked = app
        .put(
            &format!("/api/v1/identity/users/{holder}"),
            Some(&token),
            json!({ "roleIds": [] }),
        )
        .await;
    assert_eq!(revoked.status, StatusCode::OK, "{}", revoked.body);

    let retired = delete(&app, &token, scoped).await;
    assert_eq!(retired.status, StatusCode::NO_CONTENT, "{}", retired.body);
    assert_eq!(deleted_audits(&app, scoped).await, 1);

    // The bystander's grant elsewhere did not block, and was not touched.
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_roles WHERE department_id = $1 AND deleted_at IS NULL",
    )
    .bind(elsewhere)
    .fetch_one(&app.pool)
    .await
    .expect("count the bystander's grant");
    assert_eq!(kept, 1);
}

/// **The references the delete refused before #902 answer first, and the
/// grants second** ([#902] criterion 4). A department with a user in it and a
/// grant scoped to it is refused with the users' message, which counts no
/// grant; once the user is moved out, it is refused with the grants' message.
/// Both are 409 `CONFLICT`.
///
/// **Seen red** before the fix: the second delete answered `204 No Content`.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn the_placed_references_are_refused_before_the_grants() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-ORDERED", None).await;
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "DEPT-ORDER-ROLE",
        &[],
    )
    .await;
    let member = plain_user(&app, "dept.order.member").await;
    sqlx::query("UPDATE users SET department_id = $1 WHERE id = $2")
        .bind(id)
        .bind(member)
        .execute(&app.pool)
        .await
        .expect("place the user in the department");
    grant_within(&app.pool, member, role, id).await;

    let first = delete(&app, &token, id).await;
    assert_eq!(first.status, StatusCode::CONFLICT, "{}", first.body);
    assert_eq!(first.error_code(), Some("CONFLICT"));
    let message = first.body["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("1 user(s)") && !message.contains("grant"),
        "the users' refusal comes first: {message}"
    );

    sqlx::query("UPDATE users SET department_id = NULL WHERE id = $1")
        .bind(member)
        .execute(&app.pool)
        .await
        .expect("move the user out");

    let second = delete(&app, &token, id).await;
    assert_eq!(second.status, StatusCode::CONFLICT, "{}", second.body);
    assert_eq!(second.error_code(), Some("CONFLICT"));
    let message = second.body["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("1 live department-scoped role grant(s)"),
        "then the grants': {message}"
    );
    assert_eq!(deleted_audits(&app, id).await, 0);
}

/// **A grant written while the delete runs is either counted or finds the
/// department gone** ([#902] criterion 7), staged on two connections.
///
/// The holder inserts a grant scoped to the department and does not commit:
/// the grant's foreign key check holds the department `FOR KEY SHARE`. The
/// delete's `FOR UPDATE` then waits on the holder, which `pg_blocking_pids`
/// shows. The holder commits, and the delete, counting after its lock, finds
/// the grant and refuses. The other ordering, the delete first, is the
/// foreign key's: the grant's check waits on the delete's `FOR UPDATE`.
///
/// **Seen red** before the fix: the delete waited, and then answered `204 No
/// Content` with the committed grant naming the deleted department.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_grant_committed_while_the_delete_waits_is_counted() {
    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-RACED", None).await;
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "DEPT-RACE-ROLE",
        &[],
    )
    .await;
    let holder_user = plain_user(&app, "dept.race.holder").await;

    let mut holder = app.pool.begin().await.expect("a transaction");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .expect("read the backend's pid");
    grant_within(&mut *holder, holder_user, role, id).await;

    let deleting = {
        let app = Arc::clone(&app);
        let token = token.clone();
        tokio::spawn(async move { delete(&app, &token, id).await })
    };

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if common::lock_wait(&app.pool, pid).await.is_some() {
            break;
        }
        assert!(
            !deleting.is_finished(),
            "the delete finished without waiting"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "the delete was never seen waiting"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    holder.commit().await.expect("the grant commits");

    let refused = deleting.await.expect("the delete runs");
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["error"]["message"]
        .as_str()
        .unwrap_or_default();
    assert!(
        message.contains("1 live department-scoped role grant(s)"),
        "{message}"
    );
}

/// `user` granted `role` within `department` for the window `valid_from` ..
/// `valid_to`, each a day offset from `current_date` (`None` is open-ended).
async fn grant_for_days(
    app: &TestApp,
    user: Uuid,
    role: Uuid,
    department: Uuid,
    valid_from: Option<i32>,
    valid_to: Option<i32>,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO user_roles (id, tenant_id, user_id, role_id, department_id, valid_from, valid_to)
         VALUES ($1, $2, $3, $4, $5, current_date + $6, current_date + $7)",
    )
    .bind(id)
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(user)
    .bind(role)
    .bind(department)
    .bind(valid_from)
    .bind(valid_to)
    .execute(&app.pool)
    .await
    .expect("grant the role within the department");
    id
}

/// **A grant that can no longer reach an inbox does not block the delete**
/// ([#902] criterion 3; the grant filter `repo::dependents` documents): one
/// whose `valid_to` has passed, and one of a deleted role. Each is scoped to
/// the department and is otherwise live, so a filter that dropped the window
/// or the role's liveness would count it and answer 409.
///
/// test-engineer, gate 6: **seen red** against the grant count with its
/// `valid_to` condition removed, and again with the `roles.deleted_at`
/// condition removed (`409 ... 1 live department-scoped role grant(s)`).
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_grant_that_has_expired_or_whose_role_is_deleted_does_not_block_the_delete() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (code, expired) in [
        ("DEPT-GRANT-EXPIRED", true),
        ("DEPT-GRANT-ROLE-GONE", false),
    ] {
        let id = department(&app, &token, code, None).await;
        let role = fixtures::create_role_with_permissions(
            &app.pool,
            fixtures::SYSTEM_TENANT_ID,
            &format!("{code}-ROLE"),
            &["document:read"],
        )
        .await;
        let user = plain_user(&app, &code.to_ascii_lowercase().replace('-', ".")).await;

        if expired {
            grant_for_days(&app, user, role, id, Some(-30), Some(-1)).await;
        } else {
            grant_for_days(&app, user, role, id, None, None).await;
            sqlx::query("UPDATE roles SET deleted_at = now() WHERE id = $1")
                .bind(role)
                .execute(&app.pool)
                .await
                .expect("delete the role");
        }

        let retired = delete(&app, &token, id).await;
        assert_eq!(
            retired.status,
            StatusCode::NO_CONTENT,
            "{code}: a grant that reaches no inbox blocked the delete: {}",
            retired.body
        );
        assert_eq!(deleted_audits(&app, id).await, 1, "{code}");
    }
}

/// **A grant ending today, or starting later, still blocks the delete**
/// ([#902] criterion 1): a grant counts while it can still reach an inbox,
/// which one whose `valid_to` is today can (`valid_to >= current_date`, as
/// the role resolver reads it) and one whose `valid_from` is ahead will.
///
/// test-engineer, gate 6: the boundary half of the window filter. Not red
/// against the fix; held so the window is not narrowed to `valid_to >
/// current_date` or widened by a `valid_from` condition unnoticed.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_grant_ending_today_or_starting_later_still_blocks_the_delete() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-GRANT-WINDOW", None).await;
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "DEPT-WINDOW-ROLE",
        &["document:read"],
    )
    .await;
    let user = plain_user(&app, "dept.window.holder").await;

    for (window, valid_from, valid_to) in [
        ("ending today", Some(-30), Some(0)),
        ("starting later", Some(30), Some(60)),
    ] {
        let grant = grant_for_days(&app, user, role, id, valid_from, valid_to).await;

        let refused = delete(&app, &token, id).await;
        assert_eq!(
            refused.status,
            StatusCode::CONFLICT,
            "{window}: {}",
            refused.body
        );
        let message = refused.body["error"]["message"]
            .as_str()
            .unwrap_or_default();
        assert!(
            message.contains("1 live department-scoped role grant(s)"),
            "{window}: {message}"
        );

        sqlx::query("UPDATE user_roles SET deleted_at = now() WHERE id = $1")
            .bind(grant)
            .execute(&app.pool)
            .await
            .expect("revoke the grant");
    }

    assert_eq!(deleted_audits(&app, id).await, 0);
    let retired = delete(&app, &token, id).await;
    assert_eq!(retired.status, StatusCode::NO_CONTENT, "{}", retired.body);
}

#[tokio::test]
async fn a_duplicate_department_code_is_a_conflict() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    department(&app, &token, "DEPT-DUP", None).await;

    let again = create(
        &app,
        &token,
        json!({ "departmentId": "DEPT-DUP", "name": "Again" }),
    )
    .await;

    assert_eq!(again.status, StatusCode::CONFLICT, "{}", again.body);
}

#[tokio::test]
async fn a_department_in_another_tenant_is_not_found() {
    let app = TestApp::spawn().await;
    let other = fixtures::create_tenant(&app.pool, "TNT-DEPT-OTHER", "Other tenant").await;

    let hidden = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name)
         VALUES ($1, $2, 'DEPT-HIDDEN', 'Hidden')",
    )
    .bind(hidden)
    .bind(other)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's department");

    let token = app.administrator_token().await;
    let response = app
        .send(
            Method::GET,
            &format!("/api/v1/organization/departments/{hidden}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::NOT_FOUND,
        "an administrator holding every permission must still not see another \
         tenant's department; body {}",
        response.body
    );
}

#[tokio::test]
async fn an_update_records_what_changed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-AUDITED", None).await;

    // The name moves; the status is re-sent at its current value.
    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/organization/departments/{id}"),
            Some(&token),
            Some(json!({ "name": "Renamed", "status": "ACTIVE" })),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);

    let (old_value, new_value): (Value, Value) = sqlx::query_as(
        "SELECT old_value_json, new_value_json FROM audit_events
         WHERE object_id = $1 AND action = 'UPDATE'
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the update was audited");

    assert_eq!(old_value["name"], "DEPT-AUDITED");
    assert_eq!(new_value["name"], "Renamed");
    assert!(
        new_value.get("status").is_none(),
        "the status was re-sent at its current value, so it did not move; got {new_value}"
    );
}

// ── A department code is not a scope word (#767) ────────────────────────────

async fn departments_coded(app: &TestApp, code: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM departments WHERE tenant_id = $1 AND department_code = $2",
    )
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(code)
    .fetch_one(&app.pool)
    .await
    .expect("count the departments")
}

async fn audit_rows(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(&app.pool)
        .await
        .expect("count the audit rows")
}

/// **#767 AC1–AC3**: a department coded with one of JWSS §5.1's
/// `departmentScope` words is a named 422, padded or not, and nothing is
/// written: no department and no audit row.
///
/// `normalize` and the inbox clause read the two words as scopes before any
/// code lookup, so such a department could be created and never named.
#[tokio::test]
async fn a_scope_word_is_refused_as_a_department_code_and_nothing_is_written() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for code in [
        "OWNER_DEPARTMENT",
        "REQUESTED_DEPARTMENT",
        "  OWNER_DEPARTMENT ",
    ] {
        let word = code.trim();
        let audited = audit_rows(&app).await;
        let refused = create(
            &app,
            &token,
            json!({ "departmentId": code, "name": "Scoped" }),
        )
        .await;

        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{code:?}: {}",
            refused.body
        );
        assert_eq!(refused.body["error"]["code"], "VALIDATION_ERROR");
        assert_eq!(
            refused.body["error"]["details"],
            json!([{
                "path": "departmentId",
                "rule": "reserved",
                "code": "RESERVED_DEPARTMENT_CODE",
                "message": format!(
                    "departmentId {word} is a workflow departmentScope word, which is read \
                     as a scope and never as a department code, so no workflow could name \
                     this department. Choose another code"
                ),
            }]),
            "{code:?}"
        );
        assert_eq!(departments_coded(&app, word).await, 0, "{code:?}: no row");
        assert_eq!(audit_rows(&app).await, audited, "{code:?}: no audit row");
    }
}

/// **#767 AC2**: the refusal is case-sensitive, because a scope is matched as
/// written. A lowercase code is an ordinary department a scope can name, and
/// reads back as it was given.
#[tokio::test]
async fn a_lowercase_scope_word_is_an_ordinary_department_code() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "owner_department", None).await;
    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/organization/departments/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["data"]["departmentCode"], "owner_department");
}

/// **#767 AC3**: the refusal comes before the unique index. With a row of
/// that code already stored (written before #767, so seeded here), a second
/// create is the 422 that says why, not a 409 that says only "taken".
#[tokio::test]
async fn a_scope_word_is_refused_before_the_duplicate_code_conflict() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name)
         VALUES ($1, $2, 'REQUESTED_DEPARTMENT', 'Written before #767')",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&app.pool)
    .await
    .expect("seed a department coded before the refusal");

    let again = create(
        &app,
        &token,
        json!({ "departmentId": "REQUESTED_DEPARTMENT", "name": "Again" }),
    )
    .await;

    assert_eq!(
        again.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        again.body
    );
    assert_eq!(
        again.body["error"]["details"][0]["code"],
        "RESERVED_DEPARTMENT_CODE"
    );
    assert_eq!(departments_coded(&app, "REQUESTED_DEPARTMENT").await, 1);
}

/// **#767 AC5**: a department's code cannot be changed, so it cannot be
/// renamed to a scope word either. An update naming `departmentId` is refused
/// as an unknown field, and the code stays as it was.
#[tokio::test]
async fn an_update_cannot_change_a_department_code() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = department(&app, &token, "DEPT-FIXED", None).await;

    for code in ["OWNER_DEPARTMENT", "DEPT-OTHER"] {
        let refused = app
            .send(
                Method::PUT,
                &format!("/api/v1/organization/departments/{id}"),
                Some(&token),
                Some(json!({ "departmentId": code })),
            )
            .await;

        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{code:?}: {}",
            refused.body
        );
        assert_eq!(refused.body["error"]["details"][0]["path"], "departmentId");
        assert_eq!(refused.body["error"]["details"][0]["code"], "UNKNOWN_FIELD");
    }

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/organization/departments/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.body["data"]["departmentCode"], "DEPT-FIXED");
}

/// **#767 AC3**: the refusal is made in `validate_create`, before the parent
/// and the manager are resolved. With neither existing, the 422 still carries
/// only the reserved-code detail, not a "no such parent" or "no such manager".
#[tokio::test]
async fn a_scope_word_is_refused_before_the_references_are_resolved() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let refused = create(
        &app,
        &token,
        json!({
            "departmentId": "OWNER_DEPARTMENT",
            "name": "Scoped",
            "parentDepartmentId": "DEPT-NOWHERE",
            "managerPartyId": "PTY-NOWHERE"
        }),
    )
    .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    let details = refused.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(details.len(), 1, "{}", refused.body);
    assert_eq!(details[0]["code"], "RESERVED_DEPARTMENT_CODE");
    assert_eq!(departments_coded(&app, "OWNER_DEPARTMENT").await, 0);
}

/// **#767 AC4**: only `departmentId` is checked. A department coded
/// `OWNER_DEPARTMENT` before #767 (so seeded here) is still a parent like any
/// other.
#[tokio::test]
async fn a_department_coded_before_the_refusal_is_still_a_parent() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name)
         VALUES ($1, $2, 'OWNER_DEPARTMENT', 'Written before #767')",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&app.pool)
    .await
    .expect("seed a department coded before the refusal");

    let id = department(&app, &token, "DEPT-UNDER-LEGACY", Some("OWNER_DEPARTMENT")).await;
    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/organization/departments/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["data"]["parentDepartmentId"], "OWNER_DEPARTMENT");
}
