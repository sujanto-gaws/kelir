//! The backend migrates as the schema's owner and serves as a role that owns
//! nothing (ADR-0051, [#842]).
//!
//! `audit_append_only.rs` holds the serving role against `audit_events`. This
//! file holds the startup that puts it there: one connection as the owner
//! migrates and narrows, and `staging` and `production` check the serving role's posture
//! before the server binds, refusing a URL that names the owner, a grant the
//! narrowing does not take back, and a superuser. The refusal of one URL in
//! `staging` and `production` is `config.rs`'s, and is tested there.
//!
//! Each test drives `db::prepare_serving_pool`, the sequence `main.rs` runs,
//! or its halves, `db::StartupPools::open` and `prepare`, as `main.rs` runs
//! them, against a database the harness provisioned as a host is provisioned.
//!
//! **The owner holds no connection once startup is prepared** ([#991]): the
//! owner's connection is named `db::MIGRATION_APPLICATION_NAME`, and none may
//! be left in `pg_stat_activity`.
//!
//! [#842]: https://github.com/sujanto-gaws/kelir/issues/842
//! [#991]: https://github.com/sujanto-gaws/kelir/issues/991

mod common;

use std::time::Duration;

use common::{TestApp, SERVING_ROLE};
use kelir_backend::config::{AppConfig, AppEnv};
use kelir_backend::db::{self, DatabaseStartupError, ServingRoleError, StartupPools};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::time::Instant;

/// The owner's URL the harness gave the application.
fn owner_url(app: &TestApp) -> String {
    app.state
        .config
        .database_migration_url
        .clone()
        .expect("the harness configures the owner's URL")
}

/// The application's configuration, as `staging` would load it.
fn staging(app: &TestApp) -> AppConfig {
    AppConfig {
        app_env: AppEnv::Staging,
        ..(*app.state.config).clone()
    }
}

/// The role a pool connects as.
async fn role_of(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(pool)
        .await
        .expect("the pool names its role")
}

/// The two narrowed tables' access lists, as the catalogue holds them.
async fn the_narrowed_grants(app: &TestApp) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT relname::text, coalesce(relacl::text, '')
         FROM pg_class
         WHERE oid IN ('audit_events'::regclass, '_sqlx_migrations'::regclass)
         ORDER BY 1",
    )
    .fetch_all(&app.pool)
    .await
    .expect("the catalogue reads back")
}

/// Grants the serving role something, through the owner's pool.
async fn grant(app: &TestApp, grant: &str) {
    sqlx::query(&format!("GRANT {grant} TO {SERVING_ROLE}"))
        .execute(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("the owner's `GRANT {grant}`: {error}"));
}

/// The deployed shape: both URLs, in `staging`. The backend migrates as the
/// owner and serves as the serving role.
#[tokio::test]
async fn staging_serves_as_the_serving_role_with_both_urls() {
    let app = TestApp::spawn().await;

    let serving = db::prepare_serving_pool(&staging(&app))
        .await
        .expect("both URLs, the serving role as provisioned, starts");

    assert_eq!(role_of(&serving).await, SERVING_ROLE);
    serving.close().await;
}

/// ADR-0051 §5, the fourth bullet: **`KELIR_DATABASE_URL` naming the owner** is
/// refused, naming what was found. One URL naming the owner twice is the same
/// shape, and is refused the same way.
#[tokio::test]
async fn staging_refuses_a_serving_url_that_names_the_owner() {
    let app = TestApp::spawn().await;

    for migration_url in [Some(owner_url(&app)), None] {
        let config = AppConfig {
            database_url: owner_url(&app),
            database_migration_url: migration_url,
            ..staging(&app)
        };

        let error = db::prepare_serving_pool(&config)
            .await
            .expect_err("the owner may not serve");

        let (role, found) = match &error {
            DatabaseStartupError::ServingRole(ServingRoleError::Overprivileged { role, found }) => {
                (role, found)
            }
            other => panic!("refused, but not for the role's posture: {other}"),
        };
        let owner = role_of(&app.pool).await;

        assert_eq!(role, &owner);
        assert!(
            found
                .iter()
                .any(|finding| finding.contains("the owner of audit_events")),
            "the refusal does not name the owner: {error}"
        );
        assert!(
            error.to_string().contains("KELIR_DATABASE_URL"),
            "the refusal does not name the setting: {error}"
        );
    }
}

/// ADR-0051 §2: **the narrowing runs on every start**, so a grant widened since
/// the last one is taken back before the posture is read, and the backend
/// starts with the serving role as it should be.
#[tokio::test]
async fn a_widened_grant_on_the_two_tables_is_narrowed_again_at_startup() {
    let app = TestApp::spawn().await;
    let narrowed = the_narrowed_grants(&app).await;

    grant(&app, "UPDATE, DELETE, TRUNCATE ON audit_events").await;
    grant(&app, "INSERT, UPDATE, DELETE, TRUNCATE ON _sqlx_migrations").await;
    assert_ne!(the_narrowed_grants(&app).await, narrowed, "nothing widened");

    let serving = db::prepare_serving_pool(&staging(&app))
        .await
        .expect("the narrowing takes the grant back, and the backend starts");
    serving.close().await;

    assert_eq!(the_narrowed_grants(&app).await, narrowed);
}

/// ADR-0051 §5, the fourth bullet: **with the narrowing mutated out**, a
/// widened grant reaches the posture check, which refuses it, naming each
/// privilege. No setting turns the narrowing off, so the check is driven
/// directly here.
#[tokio::test]
async fn the_posture_check_refuses_a_serving_role_that_may_change_audit_events() {
    let app = TestApp::spawn().await;

    db::check_serving_posture(&app.serving_pool)
        .await
        .expect("the harness's serving role passes as provisioned");

    grant(&app, "UPDATE, DELETE, TRUNCATE ON audit_events").await;

    let error = db::check_serving_posture(&app.serving_pool)
        .await
        .expect_err("a serving role that may change audit_events is refused");

    let ServingRoleError::Overprivileged { role, found } = &error else {
        panic!("refused, but not for the role's posture: {error}");
    };
    assert_eq!(role, SERVING_ROLE);
    assert_eq!(
        found,
        &["it holds UPDATE, DELETE, TRUNCATE on audit_events".to_owned()]
    );
}

/// ADR-0051 §2: `CREATE` on schema `public` is not the narrowing's to take
/// back, because a deployment that granted it decided something. The posture
/// check refuses it at startup instead.
#[tokio::test]
async fn staging_refuses_a_serving_role_that_may_create_in_public() {
    let app = TestApp::spawn().await;

    grant(&app, "CREATE ON SCHEMA public").await;

    let error = db::prepare_serving_pool(&staging(&app))
        .await
        .expect_err("a serving role that may create objects is refused");

    assert!(
        error.to_string().contains("CREATE on schema public"),
        "the refusal does not name the privilege: {error}"
    );
}

/// ADR-0051 §5, the fifth bullet: **two starts leave the same grants**.
#[tokio::test]
async fn the_narrowing_is_idempotent() {
    let app = TestApp::spawn().await;
    let after_one = the_narrowed_grants(&app).await;

    let mut owner = app.pool.acquire().await.expect("an owner's connection");
    for _ in 0..2 {
        let narrowed = db::narrow_serving_role(&mut owner, &app.serving_pool)
            .await
            .expect("the narrowing runs again");
        assert!(narrowed, "two roles, so the narrowing runs");
    }

    assert_eq!(the_narrowed_grants(&app).await, after_one);
}

/// ADR-0051 §2, the development shape: **one URL migrates and serves**, the
/// narrowing is skipped because the owner would revoke from itself, and no
/// posture is checked outside `staging` and `production`.
#[tokio::test]
async fn one_url_migrates_and_serves_outside_a_deployment() {
    let app = TestApp::spawn().await;

    let mut owner = app.pool.acquire().await.expect("an owner's connection");
    let skipped = !db::narrow_serving_role(&mut owner, &app.pool)
        .await
        .expect("the narrowing reads both roles");
    assert!(skipped, "one role, so the narrowing is skipped");
    drop(owner);

    let config = AppConfig {
        app_env: AppEnv::Test,
        database_url: owner_url(&app),
        database_migration_url: None,
        ..(*app.state.config).clone()
    };

    let serving = db::prepare_serving_pool(&config)
        .await
        .expect("one URL starts outside a deployment");

    assert_eq!(role_of(&serving).await, role_of(&app.pool).await);
    serving.close().await;
}

/// One of the owner's connections to the test's database, as
/// `pg_stat_activity` shows it.
#[derive(Debug, sqlx::FromRow)]
#[allow(dead_code, reason = "read through Debug, in a failure's message")]
struct OwnerConnection {
    pid: i32,
    usename: String,
    client_addr: String,
    backend_start: String,
    state: String,
    wait_event_type: String,
    state_change: String,
    query: String,
}

/// The owner's connections to the test's database: those named
/// [`db::MIGRATION_APPLICATION_NAME`]. The harness's own pool is named
/// otherwise, so it is not among them.
async fn owner_connections(app: &TestApp) -> Vec<OwnerConnection> {
    sqlx::query_as(
        "SELECT pid,
                coalesce(usename::text, '') AS usename,
                coalesce(host(client_addr), 'local') AS client_addr,
                backend_start::text AS backend_start,
                coalesce(state, '') AS state,
                coalesce(wait_event_type, '') AS wait_event_type,
                coalesce(state_change::text, '') AS state_change,
                left(coalesce(query, ''), 200) AS query
         FROM pg_stat_activity
         WHERE datname = $1 AND application_name = $2 AND backend_type = 'client backend'
         ORDER BY backend_start",
    )
    .bind(&app.database_name)
    .bind(db::MIGRATION_APPLICATION_NAME)
    .fetch_all(&app.pool)
    .await
    .expect("pg_stat_activity reads back")
}

/// How long a backend whose connection was closed may take to leave
/// `pg_stat_activity`. Only a connection left open reaches it.
const BACKEND_EXIT: Duration = Duration::from_secs(10);

/// No connection of the owner's is left in `pg_stat_activity`.
///
/// **This waits, and says so**: a closed connection's backend exits a moment
/// after `close()` returns, so its row is waited out, up to [`BACKEND_EXIT`].
/// A connection left open stays idle, and only that reaches the deadline.
async fn the_owner_holds_no_connection(app: &TestApp, when: &str) {
    let deadline = Instant::now() + BACKEND_EXIT;
    loop {
        let left = owner_connections(app).await;
        if left.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{when}: the owner still holds connections {BACKEND_EXIT:?} on: {left:#?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// **The owner opens one connection, and leaves none** (#991, ADR-0051 §2).
///
/// `prepare` is held part way: the test locks `_sqlx_migrations`, so the
/// migrator, which takes its advisory lock and then reads the table, waits on
/// the lock. While it waits, the owner's connections are counted: there is
/// exactly one, and it is the one waiting. Then the lock is released, and
/// once `prepare` returns that connection is gone too.
///
/// Before #991 the owner had a pool, whose `close()` could leave a connection
/// it was still returning (launchbadge/sqlx#3217, `tests/pool_close.rs`).
/// Now it has one connection, which `prepare` closes itself, so there is no
/// return in the background to race. The stall and the count are
/// deterministic; the waits are bounded and only a failure reaches them.
#[tokio::test]
async fn the_owner_opens_one_connection_and_leaves_none() {
    let app = TestApp::spawn().await;
    let config = staging(&app);
    let pools = StartupPools::open(&config).expect("the pool and the owner's options build");

    let mut lock = app.pool.begin().await.expect("a transaction to lock with");
    sqlx::query("LOCK TABLE _sqlx_migrations IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .expect("_sqlx_migrations locks");

    let held_part_way = async {
        let deadline = Instant::now() + BACKEND_EXIT;
        let waiting = loop {
            let owner = owner_connections(&app).await;
            if owner
                .iter()
                .any(|connection| connection.wait_event_type == "Lock")
            {
                break owner;
            }
            assert!(
                Instant::now() < deadline,
                "prepare never waited on the lock as the owner: {owner:#?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };

        assert_eq!(
            waiting.len(),
            1,
            "the owner holds more than one connection while it migrates: {waiting:#?}"
        );

        lock.rollback().await.expect("the lock is released");
    };

    let (prepared, ()) = tokio::join!(pools.prepare(&config), held_part_way);
    prepared.expect("both URLs, the serving role as provisioned, starts");

    the_owner_holds_no_connection(&app, "once prepared").await;
    pools.serving.close().await;
}

/// **Once startup is prepared, the owner holds no connection** (#991,
/// ADR-0051 §2): `StartupPools::open`, then `prepare` with both URLs, as
/// `main.rs` runs them, and on a multi-threaded runtime, as `main.rs` runs:
/// the shape in which the owner's pool could leave a connection behind, while
/// it had one. Repeated, because that was a race.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_owner_holds_no_connection_once_startup_is_prepared() {
    let app = TestApp::spawn().await;
    let config = staging(&app);

    for round in 1..=30 {
        let pools = StartupPools::open(&config).expect("the pool and the owner's options build");
        pools
            .prepare(&config)
            .await
            .expect("both URLs, the serving role as provisioned, starts");

        the_owner_holds_no_connection(&app, &format!("round {round}, once prepared")).await;

        pools.serving.close().await;
    }
}

/// **The narrowing gate**: a narrowed table's catalogue row updated and not
/// committed, so a narrowing's `REVOKE` on it waits for this transaction
/// (`owner_connection_campaign.rs` stages a stop on the first table's).
async fn hold_a_narrowed_grant(app: &TestApp, gated: usize) -> Transaction<'static, Postgres> {
    let (table, _) = db::SERVING_ROLE_NARROWING[gated];
    let mut gate = app.pool.begin().await.expect("a transaction to gate with");
    sqlx::query(&format!("GRANT TRIGGER ON {table} TO PUBLIC"))
        .execute(&mut *gate)
        .await
        .unwrap_or_else(|error| panic!("the gate's GRANT on {table}: {error}"));
    gate
}

/// Whether an owner's connection is a narrowing's `REVOKE`, waiting.
fn revoking_on_a_lock(connection: &OwnerConnection) -> bool {
    connection.wait_event_type == "Lock" && connection.query.trim_start().starts_with("REVOKE")
}

/// Whether an owner's connection has reached the narrowing: its `REVOKE`
/// waiting, or trying the narrowing's lock and backing off.
fn at_the_narrowing(connection: &OwnerConnection) -> bool {
    revoking_on_a_lock(connection)
        || connection.query.contains("pg_try_advisory_xact_lock")
        || connection.query.trim() == "ROLLBACK"
}

/// **Two backends racing at the revoke both start** (#1085, ADR-0051 §2).
///
/// Two `prepare`s on one database, as two backends started together run
/// them. The narrowing gate holds the first table's catalogue row until both
/// owners have reached the narrowing, then rolls back. Before #1085 both
/// waited in `REVOKE`, and the one that lost the row's update failed with
/// `tuple concurrently updated`, so its backend exited. Now the narrowing's
/// advisory lock lets one owner revoke at a time: both start, exactly one
/// `REVOKE` waited on the gate, no owner connection is left, and the grants
/// read as one start leaves them.
#[tokio::test]
async fn two_backends_racing_at_the_revoke_both_start() {
    two_starts_race_at_a_narrowed_grant(0).await;
}

/// **The lock covers the last `REVOKE` too** (#1085). The same race, with
/// the gate on the last narrowed table: a narrowing that let its lock go
/// before its last `REVOKE`, by committing between the two, would have both
/// owners waiting on that table's row, and the loser fail as before.
#[tokio::test]
async fn two_backends_racing_at_the_last_revoke_both_start() {
    two_starts_race_at_a_narrowed_grant(db::SERVING_ROLE_NARROWING.len() - 1).await;
}

/// Two `prepare`s on one database with the narrowing gate on the `gated`th
/// narrowed table, released once both owners reach the narrowing.
async fn two_starts_race_at_a_narrowed_grant(gated: usize) {
    let app = TestApp::spawn().await;
    let after_one = the_narrowed_grants(&app).await;
    let config = staging(&app);
    let first = StartupPools::open(&config).expect("the first backend's pools build");
    let second = StartupPools::open(&config).expect("the second backend's pools build");
    let gate = hold_a_narrowed_grant(&app, gated).await;

    let held_until_both_narrow = async {
        let deadline = Instant::now() + BACKEND_EXIT;
        let waiting = loop {
            let owner = owner_connections(&app).await;
            if owner.len() == 2 && owner.iter().all(at_the_narrowing) {
                break owner;
            }
            assert!(
                Instant::now() < deadline,
                "the two owners never both reached the narrowing: {owner:#?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        eprintln!("the owners when the gate rolled back: {waiting:#?}");
        gate.rollback().await.expect("the gate rolls back");
        waiting
    };

    let (first_prepared, second_prepared, waiting) = tokio::join!(
        first.prepare(&config),
        second.prepare(&config),
        held_until_both_narrow
    );

    assert!(
        first_prepared.is_ok() && second_prepared.is_ok(),
        "a backend racing at the revoke did not start: first {first_prepared:?}, \
         second {second_prepared:?}"
    );
    assert_eq!(
        waiting
            .iter()
            .filter(|connection| revoking_on_a_lock(connection))
            .count(),
        1,
        "more than one owner revoked at once: {waiting:#?}"
    );
    the_owner_holds_no_connection(&app, "once both prepared").await;
    assert_eq!(the_narrowed_grants(&app).await, after_one);

    first.serving.close().await;
    second.serving.close().await;
}

/// `db.rs`'s narrowing lock class, the ASCII of `NRRW`, and its one key,
/// repeated to hold the lock as another start would.
const NARROWING_LOCK: (i32, i32) = (0x4E52_5257, 1);

/// How far past [`db::ACQUIRE_TIMEOUT`] a start may run before giving up on a
/// held narrowing lock: its last backoff, at most a fifth of the timeout,
/// and the migration before it.
const GIVE_UP_MARGIN: Duration = Duration::from_secs(3);

/// **A held narrowing lock is given up on, and the start after it starts**
/// (#1085). Another session holds the narrowing's advisory lock, so `prepare`
/// tries it until [`db::ACQUIRE_TIMEOUT`] and returns `Narrowing` naming the
/// lock, with its owner connection closed. Once the lock is released, the
/// next `prepare` succeeds.
#[tokio::test]
async fn a_held_narrowing_lock_is_given_up_on_within_the_acquire_timeout() {
    let app = TestApp::spawn().await;
    let config = staging(&app);

    let holder = hold_the_narrowing_lock(&app).await;

    let pools = StartupPools::open(&config).expect("the pool and the owner's options build");
    let started = Instant::now();
    let refused =
        tokio::time::timeout(db::ACQUIRE_TIMEOUT + GIVE_UP_MARGIN, pools.prepare(&config))
            .await
            .expect("prepare gave up on the held lock in time")
            .expect_err("a start that cannot take the narrowing's lock is refused");
    let waited = started.elapsed();

    let DatabaseStartupError::Narrowing(_) = &refused else {
        panic!("refused, but not by the narrowing: {refused:?}");
    };
    assert!(
        refused
            .to_string()
            .contains("the narrowing's advisory lock"),
        "the refusal does not name the lock: {refused}"
    );
    assert!(
        waited >= db::ACQUIRE_TIMEOUT / 2,
        "gave up after {waited:?}, well inside {:?}",
        db::ACQUIRE_TIMEOUT
    );
    the_owner_holds_no_connection(&app, "after giving up on the lock").await;
    pools.serving.close().await;

    holder.rollback().await.expect("the lock is released");
    let next = StartupPools::open(&config).expect("the pool and the owner's options build");
    next.prepare(&config)
        .await
        .expect("the start after the lock is released starts");
    the_owner_holds_no_connection(&app, "after the next start").await;
    next.serving.close().await;
}

/// Holds the narrowing's advisory lock, as another start would, until the
/// returned transaction ends. **Tried, not waited for**: the lock is free
/// here, and a test that found it held would otherwise hang rather than fail.
async fn hold_the_narrowing_lock(app: &TestApp) -> Transaction<'static, Postgres> {
    let mut holder = app.pool.begin().await.expect("a transaction to lock with");
    let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1, $2)")
        .bind(NARROWING_LOCK.0)
        .bind(NARROWING_LOCK.1)
        .fetch_one(&mut *holder)
        .await
        .expect("the narrowing's lock is tried");
    assert!(
        taken,
        "the narrowing's lock is already held before the test holds it"
    );
    holder
}

/// **The same-role skip takes no lock** (#1085, criterion 6). With another
/// start holding the narrowing's lock, one role migrating and serving still
/// skips the narrowing at once: the skip comes before the lock is tried.
#[tokio::test]
async fn the_same_role_skips_the_narrowing_without_trying_its_lock() {
    let app = TestApp::spawn().await;
    let holder = hold_the_narrowing_lock(&app).await;

    let mut owner = app.pool.acquire().await.expect("an owner's connection");
    let narrowed = tokio::time::timeout(
        db::ACQUIRE_TIMEOUT / 5,
        db::narrow_serving_role(&mut owner, &app.pool),
    )
    .await
    .expect("the skip waited on the held narrowing lock")
    .expect("the narrowing reads both roles");
    assert!(!narrowed, "one role, so the narrowing is skipped");

    drop(owner);
    holder.rollback().await.expect("the lock is released");
}

/// **The narrowing's lock ends with its transaction** (#1085). The owner's
/// connection is still open after the narrowing, as a caller that keeps it
/// would leave it, and another session can take the lock at once: a lock
/// held by the session would strand every later start until that connection
/// closed.
#[tokio::test]
async fn the_narrowing_leaves_its_lock_free_on_an_open_owner_connection() {
    let app = TestApp::spawn().await;

    let mut owner = app.pool.acquire().await.expect("an owner's connection");
    let narrowed = db::narrow_serving_role(&mut owner, &app.serving_pool)
        .await
        .expect("the narrowing runs");
    assert!(narrowed, "two roles, so the narrowing runs");

    let mut other = app.pool.begin().await.expect("another session");
    let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1, $2)")
        .bind(NARROWING_LOCK.0)
        .bind(NARROWING_LOCK.1)
        .fetch_one(&mut *other)
        .await
        .expect("the lock is tried");
    other
        .rollback()
        .await
        .expect("the other session rolls back");
    drop(owner);

    assert!(taken, "the narrowing's lock outlived its transaction");
}

/// How many times a start may try a held narrowing lock within
/// [`db::ACQUIRE_TIMEOUT`]. Backing off from 10 ms, doubling up to a fifth of
/// the timeout, is a dozen tries; a loop that does not back off is hundreds.
const TRIES_WHILE_HELD: std::ops::RangeInclusive<i64> = 3..=40;

/// **A held narrowing lock is tried with a backoff, and the refusal names
/// it** (#1085). Every try that finds the lock held rolls its transaction
/// back, so the test database's rollbacks while `prepare` waits count the
/// tries. The refusal names the lock's class and key, which is how an
/// operator finds its holder in `pg_locks`.
#[tokio::test]
async fn a_held_narrowing_lock_is_tried_with_a_backoff_and_named() {
    let app = TestApp::spawn().await;
    let config = staging(&app);
    let holder = hold_the_narrowing_lock(&app).await;
    let rollbacks_before = rollbacks(&app).await;

    let pools = StartupPools::open(&config).expect("the pool and the owner's options build");
    let refused =
        tokio::time::timeout(db::ACQUIRE_TIMEOUT + GIVE_UP_MARGIN, pools.prepare(&config))
            .await
            .expect("prepare gave up on the held lock in time")
            .expect_err("a start that cannot take the narrowing's lock is refused");
    the_owner_holds_no_connection(&app, "after giving up on the lock").await;
    pools.serving.close().await;

    let named = format!("({:#x}, {})", NARROWING_LOCK.0, NARROWING_LOCK.1);
    assert!(
        refused.to_string().contains(&named),
        "the refusal does not name the lock's class and key {named}: {refused}"
    );

    // The owner's backend reports its last counters as it exits, a moment
    // after it leaves pg_stat_activity, so the count is read until it stops
    // moving.
    let deadline = Instant::now() + BACKEND_EXIT;
    let mut tries = rollbacks(&app).await - rollbacks_before;
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now = rollbacks(&app).await - rollbacks_before;
        if (now == tries && now > 0) || Instant::now() >= deadline {
            break;
        }
        tries = now;
    }
    eprintln!("{tries} tries of the held narrowing lock");
    assert!(
        TRIES_WHILE_HELD.contains(&tries),
        "{tries} tries of the held lock in {:?}, not {TRIES_WHILE_HELD:?}",
        db::ACQUIRE_TIMEOUT
    );

    holder.rollback().await.expect("the lock is released");
}

/// The test database's rolled-back transactions, as the statistics hold them.
async fn rollbacks(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT xact_rollback FROM pg_stat_database WHERE datname = $1")
        .bind(&app.database_name)
        .fetch_one(&app.pool)
        .await
        .expect("pg_stat_database reads back")
}
