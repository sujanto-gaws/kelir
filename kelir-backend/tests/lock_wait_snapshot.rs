//! **A lock wait is not read from a stale row** (#865).
//!
//! A backend reads `state` and `query` from a snapshot it keeps for the rest
//! of its transaction, while `pg_blocking_pids(pid)` is read live. The old reads
//! paired the two in one statement and trusted whatever `query` the row held,
//! so a backend seen at `BEGIN` and waiting a moment later was reported as
//! waiting in `BEGIN`. In CI that was one statement's window; here an
//! observer's open transaction holds the stale snapshot still, so the
//! difference is shown every run.

mod common;

use std::time::Duration;

use sqlx::Connection;
use tokio::time::Instant;

use common::{blocks_any, lock_wait, TestApp};

/// The advisory lock the holder takes and `W` waits on.
const KEY: i64 = 865;

/// **The guarded read sees through a stale snapshot; the old read did not.**
///
/// `W` runs `BEGIN`; an observer opens a transaction and reads
/// `pg_stat_activity` once, so its snapshot holds `W` at `BEGIN`; `W` then
/// waits on an advisory lock a holder keeps. Inside the observer's
/// transaction the old read answers `BEGIN`, [`lock_wait`] answers nothing,
/// [`blocks_any`] still sees the wait, and once the snapshot is cleared
/// [`lock_wait`] answers `W`'s real statement. The stale row here is idle, so
/// the `state` guard rejects it; a stale *active* row, which only the re-read
/// rejects, cannot be held still deterministically and is not shown.
#[tokio::test]
async fn a_stale_snapshot_is_not_read_as_the_waiting_statement() {
    let app = TestApp::spawn().await;
    let pid_of = "SELECT pg_backend_pid()";

    let mut holder = app.pool.acquire().await.expect("the holder's connection");
    let holder_pid: i32 = sqlx::query_scalar(pid_of)
        .fetch_one(&mut *holder)
        .await
        .expect("the holder's pid");
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(KEY)
        .execute(&mut *holder)
        .await
        .expect("hold the lock");

    let mut w = app.pool.acquire().await.expect("W's connection");
    let w_pid: i32 = sqlx::query_scalar(pid_of)
        .fetch_one(&mut *w)
        .await
        .expect("W's pid");
    let mut w = w.detach();
    sqlx::raw_sql("BEGIN")
        .execute(&mut w)
        .await
        .expect("W runs BEGIN");

    let mut observer = app.pool.begin().await.expect("the observer's transaction");
    let seen: String = sqlx::query_scalar("SELECT query FROM pg_stat_activity WHERE pid = $1")
        .bind(w_pid)
        .fetch_one(&mut *observer)
        .await
        .expect("the observer's first read");
    assert_eq!(seen, "BEGIN", "the observer's snapshot holds W at BEGIN");

    let waiting = tokio::spawn(wait_for_the_lock(w));

    // A fresh read, each poll its own statements, confirms W waits.
    let deadline = Instant::now() + Duration::from_secs(10);
    let real = loop {
        if let Some(wait) = lock_wait(&app.pool, holder_pid).await {
            break wait;
        }
        assert!(!waiting.is_finished(), "W did not wait");
        assert!(Instant::now() < deadline, "W was never seen waiting");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(real, (w_pid, "SELECT pg_advisory_xact_lock($1)".to_owned()));

    // The control: the old single-shot read, in the observer's transaction.
    let old: Option<String> = sqlx::query_scalar(
        "SELECT query FROM pg_stat_activity
         WHERE datname = current_database() AND $1 = ANY(pg_blocking_pids(pid))",
    )
    .bind(holder_pid)
    .fetch_optional(&mut *observer)
    .await
    .expect("the old read");
    assert_eq!(
        old.as_deref(),
        Some("BEGIN"),
        "the old read pairs the stale row"
    );

    assert_eq!(
        lock_wait(&mut *observer, holder_pid).await,
        None,
        "the guarded read answers nothing from the stale row"
    );
    assert!(
        blocks_any(&mut *observer, holder_pid).await,
        "a wait is still seen from pg_blocking_pids alone"
    );

    sqlx::query("SELECT pg_stat_clear_snapshot()")
        .execute(&mut *observer)
        .await
        .expect("clear the observer's snapshot");
    assert_eq!(
        lock_wait(&mut *observer, holder_pid).await,
        Some(real),
        "a fresh snapshot answers the real statement"
    );

    observer.rollback().await.expect("end the observer");
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(KEY)
        .execute(&mut *holder)
        .await
        .expect("let the lock go");
    tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .expect("W finishes once the lock is let go")
        .expect("W did not panic");
}

/// `W`'s statement, waiting on the holder's lock, then its commit.
async fn wait_for_the_lock(mut w: sqlx::PgConnection) {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(KEY)
        .execute(&mut w)
        .await
        .expect("W takes the lock once it is let go");
    sqlx::query("COMMIT")
        .execute(&mut w)
        .await
        .expect("W commits");
    w.close().await.expect("close W's connection");
}
