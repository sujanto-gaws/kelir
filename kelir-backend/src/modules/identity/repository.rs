//! SQLx access for the identity module. Private to the module: other modules go
//! through `service` (coding standard §2.2).
//!
//! Every query filters by `tenant_id` (database schema §1.5) and excludes
//! soft-deleted rows. [`any_user_exists`] is the one deliberate exception, and
//! says why.
//!
//! **A query over `users` says which kind it means** (ADR-0054 §5): a service
//! account is a row of that table too. One that means people carries
//! `kind = 'PERSON'`, one that serves both takes an [`AccountKind`], and one
//! that protects a reference or names an actor says nothing and counts both. An
//! `UPDATE` says nothing where a read on the same path has judged the row.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

use crate::utils::search::like_contains;

use super::domain::{
    AccountKind, Permission, RevokeReason, Role, RoleSummary, RowState, TokenSubject, User,
    UserStatus,
};

/// A user row including the password hash — repository-internal, so the hash
/// cannot escape into a response by accident.
pub struct UserCredentials {
    pub id: Uuid,
    pub username: String,
    pub password_hash: String,
    pub status: String,
    /// Failed-login lockout expiry (NFR-SEC-008). `None`, or a time already
    /// past, means the account is not locked out; `status` carries the separate
    /// administrative lock.
    pub locked_until: Option<DateTime<Utc>>,
}

/// Whether the tenant and the user an access token names are deleted, in one
/// statement (#650, decision D-105; ADR-0045).
///
/// Run by `middleware::auth::Authenticated` on **every authenticated
/// request**, so it is two primary-key reads and nothing more: `tenants` by
/// `id`, `users` by `id`. It reads `deleted_at` only. The user is read
/// **within the tenant the token names** (`u.tenant_id = $1`), so a token
/// pairing a user of one tenant with another tenant finds no user.
///
/// Always one row. Each column is `deleted_at IS NOT NULL` for the row found
/// and SQL `NULL` where there is no row, which is what lets a refusal say
/// which of the two it was in the operator's log. An inner join would answer
/// no row for all four reasons alike.
///
/// **Not `status`.** Both soft deletes also write `status = 'INACTIVE'`, so
/// a predicate on status would refuse a deleted caller and look right, and
/// would also refuse the suspended tenant and the inactive user that
/// decision D-104 keeps working until their token expires.
pub async fn token_subject(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<TokenSubject, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT
            (SELECT t.deleted_at IS NOT NULL FROM tenants t WHERE t.id = $1)
                AS tenant_deleted,
            (SELECT u.deleted_at IS NOT NULL FROM users u WHERE u.id = $2 AND u.tenant_id = $1)
                AS user_deleted
        "#,
        tenant_id,
        user_id
    )
    .fetch_one(executor)
    .await?;

    Ok(TokenSubject {
        tenant: RowState::from_deleted(row.tenant_deleted),
        user: RowState::from_deleted(row.user_deleted),
    })
}

/// The credentials a sign-in or a reset request is checked against: a person's.
/// A service account has no password anyone knows and reads as no account
/// (ADR-0054 §2), as it does in [`find_credentials_by_id`].
pub async fn find_credentials_by_username(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    username: &str,
) -> Result<Option<UserCredentials>, sqlx::Error> {
    // Username or email: FR-AUTH-001 allows either as the identifier.
    sqlx::query_as!(
        UserCredentials,
        r#"
        SELECT id, username, password_hash, status, locked_until
        FROM users
        WHERE tenant_id = $1
          AND (lower(username) = lower($2) OR lower(email) = lower($2))
          AND deleted_at IS NULL AND kind = 'PERSON'
        "#,
        tenant_id,
        username
    )
    .fetch_optional(executor)
    .await
}

pub async fn find_credentials_by_id(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<UserCredentials>, sqlx::Error> {
    sqlx::query_as!(
        UserCredentials,
        r#"
        SELECT id, username, password_hash, status, locked_until
        FROM users
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND kind = 'PERSON'
        "#,
        tenant_id,
        id
    )
    .fetch_optional(executor)
    .await
}

/// Records a successful sign-in: stamps `last_login_at` and clears the
/// failed-login count and the lock. Returns whether the row matched.
///
/// **Only while the stored hash is still `password_hash`, the one the sign-in
/// verified** (#855's closing gate). The reset runs on the pool after the
/// sign-in's transaction commits, so a password write can land between the two.
/// That write resets the count itself, and failures counted after it are
/// guesses against the new password: a reset that matched no hash erased them,
/// and an attacker was checked more than five times against the new password
/// before the lock. When the hash has changed, the statement matches nothing
/// and changes nothing, `last_login_at` included.
pub async fn record_successful_login(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
    password_hash: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE users
        SET last_login_at = now(), failed_login_count = 0, locked_until = NULL, updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND password_hash = $3
        "#,
        tenant_id,
        user_id,
        password_hash
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected() == 1)
}

/// What counting a sign-in attempt left behind.
#[derive(Debug)]
pub struct CountedAttempt {
    /// Attempts counted since the last success, password change or lockout.
    /// Zero when this attempt was the one that locked the account.
    pub failed_login_count: i32,
    /// When the lockout ends, if the account is under one.
    pub locked_until: Option<DateTime<Utc>>,
}

impl CountedAttempt {
    /// The lockout this attempt put on, if it was the one that did.
    ///
    /// Only the locking attempt leaves the counter at zero: one that did not
    /// lock left it at one or more. An expired `locked_until` from an earlier
    /// run is not this attempt's.
    pub fn locked(&self) -> Option<DateTime<Utc>> {
        self.locked_until.filter(|_| self.failed_login_count == 0)
    }
}

/// Counts a sign-in attempt as a failure **before its password is checked**,
/// and locks the account once `threshold` have accumulated, for
/// `lockout_minutes` (NFR-SEC-008, #855). `None` when, by the time the
/// statement reaches the row, the account is locked, deleted, or no longer
/// holds `password_hash`, the hash the sign-in read and will verify against:
/// the attempt is refused, and its password is not checked.
///
/// **Counting before the check is what bounds a burst.** Counted after it,
/// every attempt in flight read the account unlocked, checked its password,
/// and only then counted: a burst of any size was that many guesses. Here the
/// statement takes the row, so concurrent attempts, through any number of
/// backends, count one after another, each against the count and the lock the
/// one before it committed. The one that reaches `threshold` locks, and every
/// attempt after it finds the lock and matches nothing. So at most `threshold`
/// passwords are checked between a success, a password write or an expired
/// lock, and the next.
///
/// **A count is never given back** (#855's closing gate). A sign-in refused
/// because the password changed during it (ADR-0048) is not counted towards a
/// lockout, and that holds without a give-back, because of the `password_hash`
/// match:
/// - a password write that commits before the count leaves a hash the count
///   does not match, so nothing is counted, and the sign-in is refused here;
/// - one that commits after the count resets the counter (`set_password_hash`),
///   which removes this attempt's count with the rest.
///
/// A give-back in the second case took one from failures counted since the
/// write, and gave an attacker a sixth check.
///
/// A sign-in whose password then verifies is cleared by
/// [`record_successful_login`], which resets the counter and the lock while
/// the hash it verified is still stored. An
/// attempt that never answers, or that verified and then failed on a server
/// error, stays counted as the failure it was assumed to be, and its lock
/// expires like any other.
///
/// The statement holds the row for itself only, in the `FOR NO KEY UPDATE` an
/// `UPDATE` of non-key columns takes, and commits before the sign-in opens its
/// transaction (ADR-0048). It conflicts with no stamping key's `FOR KEY SHARE`
/// (record 23 §5.1).
///
/// The counter resets as the lock goes on, so the next lockout needs a fresh run
/// of `threshold` failures rather than a single failure against a counter left
/// sitting at the threshold.
///
/// Tenant-scoped like every other identity write (FR-IDM-009): the counter
/// belongs to a user *within* a tenant, so the same user id may only ever be
/// touched through the tenant the sign-in resolved to.
pub async fn count_sign_in_attempt(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
    password_hash: &str,
    threshold: i32,
    lockout_minutes: i32,
) -> Result<Option<CountedAttempt>, sqlx::Error> {
    sqlx::query_as!(
        CountedAttempt,
        r#"
        UPDATE users
        SET failed_login_count =
                CASE WHEN failed_login_count + 1 >= $4 THEN 0
                     ELSE failed_login_count + 1 END,
            locked_until =
                CASE WHEN failed_login_count + 1 >= $4 THEN now() + make_interval(mins => $5::int)
                     ELSE locked_until END,
            updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
          AND password_hash = $3
          AND (locked_until IS NULL OR locked_until <= now())
        RETURNING failed_login_count, locked_until
        "#,
        tenant_id,
        user_id,
        password_hash,
        threshold,
        lockout_minutes
    )
    .fetch_optional(executor)
    .await
}

/// Permission codes granted to a user through their roles, within one tenant.
///
/// **The `tenant_id` filter is the half of decision D-18 that lives in a query**
/// (#65). This join used to run on `user_roles.user_id` alone while every other
/// identity read filtered `tenant_id`, and the two assumptions cannot both be
/// right: either roles are tenant-scoped, in which case a grant naming another
/// tenant's role must resolve to nothing, or they are global, in which case the
/// rest of the module is over-filtering. D-18 says scoped.
///
/// The composite foreign key added by `0017_tenant_administration.sql` means no
/// such row can exist any more, so on today's data this filter changes nothing.
/// It stays because a constraint that makes a filter redundant is not a reason
/// to write the query as though the constraint were the only guard. The two
/// are asserted separately, so dropping either alone is caught:
/// `a_role_grant_cannot_cross_a_tenant_boundary` covers the key and
/// `permissions_resolve_only_within_the_tenant_they_are_asked_for` covers this
/// filter (`tests/organization_tenants.rs`).
pub async fn permissions_for_user(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT DISTINCT p.permission_code
        FROM user_roles ur
        JOIN roles r ON r.id = ur.role_id AND r.tenant_id = ur.tenant_id
                    AND r.deleted_at IS NULL
        JOIN role_permissions rp ON rp.role_id = ur.role_id AND rp.deleted_at IS NULL
        JOIN permissions p ON p.id = rp.permission_id AND p.deleted_at IS NULL
        WHERE ur.tenant_id = $1
          AND ur.user_id = $2
          AND ur.deleted_at IS NULL
          AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
          AND (ur.valid_to IS NULL OR ur.valid_to >= current_date)
        ORDER BY 1
        "#,
        tenant_id,
        user_id
    )
    .fetch_all(executor)
    .await
}

/// Role codes the user holds in one tenant. Scoped for the same reason
/// [`permissions_for_user`] is — these two are what the access token carries.
///
/// **Inside the grant's window**, as [`permissions_for_user`] and
/// `workflow::repository::task::holds_role` read it: a grant whose
/// `valid_from` is after today or whose `valid_to` is before it is not a role
/// the user holds. This is the one reader of a user's role codes, so a
/// workflow condition's `actor.roles` and the token's `roles` claim agree with
/// each other and with the claim's `permissions`
/// ([#706](https://github.com/sujanto-gaws/kelir/issues/706)).
pub async fn role_codes_for_user(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT r.role_code
        FROM user_roles ur
        JOIN roles r ON r.id = ur.role_id AND r.tenant_id = ur.tenant_id
                    AND r.deleted_at IS NULL
        WHERE ur.tenant_id = $1 AND ur.user_id = $2 AND ur.deleted_at IS NULL
          AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
          AND (ur.valid_to IS NULL OR ur.valid_to >= current_date)
        ORDER BY 1
        "#,
        tenant_id,
        user_id
    )
    .fetch_all(executor)
    .await
}

/// How an account reads to itself, `GET /auth/me`.
pub struct CallerRow {
    pub username: String,
    pub display_name: String,
    pub email: String,
}

/// The caller's own row, **of either kind**: it names whoever is asking, and a
/// service account may ask what its token can do (ADR-0054).
pub async fn find_caller(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<CallerRow>, sqlx::Error> {
    sqlx::query_as!(
        CallerRow,
        r#"
        SELECT username, display_name, email
        FROM users
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id
    )
    .fetch_optional(executor)
    .await
}

/// The department a user sits in, `users.department_id` as stored: the
/// `actor.departmentId` a workflow condition reads
/// ([#706](https://github.com/sujanto-gaws/kelir/issues/706)).
///
/// **The department's own liveness is not read.** A condition reads a fact
/// about the user, and it stays true while the department is soft-deleted;
/// `workflow::service::assignment`'s `OwnerDepartment` refuses a deleted one
/// because an assignment cannot resolve to it, and this is not that question.
/// `None` for a user with no department, and for no such user. A plain read,
/// which takes no lock.
pub async fn department_of_user(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let row = sqlx::query_scalar!(
        r#"
        SELECT department_id
        FROM users
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        user_id
    )
    .fetch_optional(executor)
    .await?;

    Ok(row.flatten())
}

// ---------------------------------------------------------------------------
// Refresh tokens
// ---------------------------------------------------------------------------

pub struct StoredRefreshToken {
    pub id: Uuid,
    pub user_id: Uuid,
    pub tenant_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    /// A [`RevokeReason`]'s spelling, read back raw: a row may carry one this
    /// code does not know, and `domain::is_replay_evidence` decides what that
    /// means (#710).
    pub revoked_reason: Option<String>,
}

pub async fn insert_refresh_token(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    token_hash: &str,
    expires_at: DateTime<Utc>,
    rotated_from_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO refresh_tokens (id, tenant_id, user_id, token_hash, expires_at, rotated_from_id)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
        id,
        tenant_id,
        user_id,
        token_hash,
        expires_at,
        rotated_from_id
    )
    .execute(executor)
    .await
    .map(|_| ())
}

pub async fn find_refresh_token(
    executor: impl PgExecutor<'_>,
    token_hash: &str,
) -> Result<Option<StoredRefreshToken>, sqlx::Error> {
    sqlx::query_as!(
        StoredRefreshToken,
        r#"
        SELECT id, user_id, tenant_id, expires_at, revoked_at, revoked_reason
        FROM refresh_tokens
        WHERE token_hash = $1
        "#,
        token_hash
    )
    .fetch_optional(executor)
    .await
}

/// Revokes one token if it is still live, and says whether it was.
///
/// **The count is the decision** for a rotation (#751): of two refreshes that
/// both read the token live, the `UPDATE` that changes the row is the one that
/// spent it, and the other sees 0 once the first commits. A caller that does
/// not care, as sign-out does not, ignores it.
pub async fn revoke_refresh_token(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    reason: RevokeReason,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "UPDATE refresh_tokens SET revoked_at = now(), revoked_reason = $2 WHERE id = $1 AND revoked_at IS NULL",
        id,
        reason.as_str()
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

/// Revokes every live token for a user: on a password change or reset, an
/// account taken out of use, and when a refresh meets replay evidence.
///
/// **On a password write it runs in that write's transaction, after the
/// `UPDATE` of the user's row** (ADR-0048). Run later, on its own, it misses a
/// token a rotation stored in between (#756).
pub async fn revoke_all_for_user(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
    reason: RevokeReason,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "UPDATE refresh_tokens SET revoked_at = now(), revoked_reason = $2 WHERE user_id = $1 AND revoked_at IS NULL",
        user_id,
        reason.as_str()
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

/// The user's password hash, read under `FOR SHARE` on the user's row by a
/// path about to store a refresh token: a sign-in, and a refresh's rotation
/// (ADR-0048; #756, #788).
///
/// **The `users` row before any `refresh_tokens` row.** A password write takes
/// the row with its `UPDATE` and revokes the user's tokens in the same
/// transaction, so the two cannot interleave:
/// - a token stored under this lock commits before the password write takes
///   the row, and that write's revoke, a later statement, sees it;
/// - a path that reaches this lock after a password write took the row waits
///   until the write commits, and then reads the hash it wrote.
///
/// `FOR SHARE`, not `FOR KEY SHARE`: only `FOR SHARE` conflicts with the
/// `FOR NO KEY UPDATE` that a password write's `UPDATE` takes. Nothing takes a
/// user `FOR UPDATE`, so the `FOR KEY SHARE` every stamping foreign key takes
/// on the acting user still conflicts with nothing (record 23 §5.1).
///
/// `None` for a user deleted since the caller read it.
pub async fn lock_password_hash_for_session(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT password_hash
        FROM users
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND kind = 'PERSON'
        FOR SHARE
        "#,
        tenant_id,
        user_id
    )
    .fetch_optional(executor)
    .await
}

// ---------------------------------------------------------------------------
// Users
// ---------------------------------------------------------------------------

/// Whether this database holds any user row at all.
///
/// The one query in this module that filters neither `tenant_id` nor
/// `deleted_at`, because the question the first-run bootstrap asks is about the
/// deployment and not about a tenant: has this database *ever* had a user? A
/// tenant-scoped or live-only answer would let the bootstrap fire again on a
/// database that already has accounts — see `modules::auth::bootstrap` for what
/// that costs. It returns a boolean and no row data, so answering it across
/// tenants discloses nothing.
pub async fn any_user_exists(executor: impl PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM users) AS "exists!""#)
        .fetch_one(executor)
        .await
}

/// The user list's filters: a search term already trimmed (blank is `None`) and a
/// status already reduced to its column value (#525).
///
/// **The count and the page take the same one**: a `meta.total` counted over a
/// different population than the rows is not a smaller version of the same
/// answer.
#[derive(Debug, Clone, Copy, Default)]
pub struct UserFilter<'a> {
    /// People, or service accounts: no list mixes them (ADR-0054 §2).
    pub kind: AccountKind,
    pub search: Option<&'a str>,
    pub status: Option<&'a str>,
}

/// How many live users the filters match; a soft-deleted user never counts.
pub async fn count_users(
    pool: &PgPool,
    tenant_id: Uuid,
    filter: UserFilter<'_>,
) -> Result<i64, sqlx::Error> {
    let search = filter.search.map(like_contains);

    sqlx::query_scalar!(
        r#"
        SELECT count(*)
        FROM users
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND kind = $4
          AND ($2::text IS NULL
               OR username ILIKE $2 OR (kind = 'PERSON' AND email ILIKE $2)
               OR display_name ILIKE $2)
          AND ($3::text IS NULL OR status = $3)
        "#,
        tenant_id,
        search,
        filter.status,
        filter.kind.as_db(),
    )
    .fetch_one(pool)
    .await
    .map(|count| count.unwrap_or(0))
}

/// One page of live users, ordered by username. A service account's address is
/// generated and shown in no list, so a search does not match on it.
pub async fn list_users(
    pool: &PgPool,
    tenant_id: Uuid,
    filter: UserFilter<'_>,
    limit: i64,
    offset: i64,
) -> Result<Vec<User>, sqlx::Error> {
    let search = filter.search.map(like_contains);

    let rows = sqlx::query!(
        r#"
        SELECT id, username, email, display_name, status, department_id,
               must_change_password, last_login_at, locked_until, created_at
        FROM users
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND kind = $6
          AND ($2::text IS NULL
               OR username ILIKE $2 OR (kind = 'PERSON' AND email ILIKE $2)
               OR display_name ILIKE $2)
          AND ($3::text IS NULL OR status = $3)
        ORDER BY username
        LIMIT $4 OFFSET $5
        "#,
        tenant_id,
        search,
        filter.status,
        limit,
        offset,
        filter.kind.as_db(),
    )
    .fetch_all(pool)
    .await?;

    let mut users = Vec::with_capacity(rows.len());
    for row in rows {
        users.push(User {
            id: row.id,
            username: row.username,
            email: row.email,
            display_name: row.display_name,
            status: UserStatus::from_db(&row.status),
            department_id: row.department_id,
            must_change_password: row.must_change_password,
            last_login_at: row.last_login_at,
            locked_until: row.locked_until,
            created_at: row.created_at,
            roles: roles_of_user(pool, tenant_id, row.id).await?,
        });
    }

    Ok(users)
}

/// One live person. A service account is not one of the tenant's users.
pub async fn find_user(
    pool: &PgPool,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<User>, sqlx::Error> {
    find_user_in(
        &mut *pool.acquire().await?,
        tenant_id,
        id,
        AccountKind::Person,
    )
    .await
}

/// [`find_user`], of either kind, on the caller's connection, such as its
/// transaction ([#787]): an update reads back the user it answers with before it commits,
/// so a delete waiting on its lock cannot leave that read with nothing.
///
/// [#787]: https://github.com/sujanto-gaws/kelir/issues/787
pub async fn find_user_in(
    connection: &mut PgConnection,
    tenant_id: Uuid,
    id: Uuid,
    kind: AccountKind,
) -> Result<Option<User>, sqlx::Error> {
    let Some(row) = sqlx::query!(
        r#"
        SELECT id, username, email, display_name, status, department_id,
               must_change_password, last_login_at, locked_until, created_at
        FROM users
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND kind = $3
        "#,
        tenant_id,
        id,
        kind.as_db()
    )
    .fetch_optional(&mut *connection)
    .await?
    else {
        return Ok(None);
    };

    Ok(Some(User {
        id: row.id,
        username: row.username,
        email: row.email,
        display_name: row.display_name,
        status: UserStatus::from_db(&row.status),
        department_id: row.department_id,
        must_change_password: row.must_change_password,
        last_login_at: row.last_login_at,
        locked_until: row.locked_until,
        created_at: row.created_at,
        roles: roles_of_user(&mut *connection, tenant_id, row.id).await?,
    }))
}

/// Locks a live user's row for an edit, before the edit reads it, so the row
/// it audits as "before" is the one its `UPDATE` changes: a second edit of
/// the same user waits here until the first commits ([#795]). `false` when
/// there is no live user by that id in the tenant.
///
/// `FOR NO KEY UPDATE`, the lock the edit's own `UPDATE` takes, taken a
/// statement earlier. Not `FOR UPDATE`: that would conflict with the
/// `FOR KEY SHARE` every stamping foreign key takes on the acting user, and
/// nothing takes a user `FOR UPDATE` (record 23 §5.1, see
/// [`lock_password_hash_for_session`]).
///
/// [#795]: https://github.com/sujanto-gaws/kelir/issues/795
pub async fn lock_user_for_edit(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
    kind: AccountKind,
) -> Result<bool, sqlx::Error> {
    let locked = sqlx::query_scalar!(
        r#"
        SELECT id
        FROM users
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND kind = $3
        FOR NO KEY UPDATE
        "#,
        tenant_id,
        id,
        kind.as_db()
    )
    .fetch_optional(executor)
    .await?;
    Ok(locked.is_some())
}

/// Roles a user holds, as embedded in the user record. Tenant-scoped for the
/// reason [`permissions_for_user`] gives (**D-18**, #65).
pub async fn roles_of_user(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<RoleSummary>, sqlx::Error> {
    sqlx::query_as!(
        RoleSummary,
        r#"
        SELECT r.id, r.role_code, r.name
        FROM user_roles ur
        JOIN roles r ON r.id = ur.role_id AND r.tenant_id = ur.tenant_id
                    AND r.deleted_at IS NULL
        WHERE ur.tenant_id = $1 AND ur.user_id = $2 AND ur.deleted_at IS NULL
        ORDER BY r.role_code
        "#,
        tenant_id,
        user_id
    )
    .fetch_all(executor)
    .await
}

#[allow(
    clippy::too_many_arguments,
    reason = "one parameter per column; grouping them into a struct would only move the list"
)]
pub async fn insert_user(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    tenant_id: Uuid,
    username: &str,
    email: &str,
    password_hash: &str,
    display_name: &str,
    department_id: Option<Uuid>,
    must_change_password: bool,
    created_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    // must_change_password is set in the INSERT rather than by a follow-up
    // UPDATE, so the row is never briefly readable without the obligation.
    sqlx::query!(
        r#"
        INSERT INTO users (id, tenant_id, username, email, password_hash, display_name, department_id, must_change_password, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        "#,
        id,
        tenant_id,
        username,
        email,
        password_hash,
        display_name,
        department_id,
        must_change_password,
        created_by
    )
    .execute(executor)
    .await
    .map(|_| ())
}

#[allow(
    clippy::too_many_arguments,
    reason = "one parameter per updatable column, each independently optional"
)]
pub async fn update_user_fields(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
    email: Option<&str>,
    display_name: Option<&str>,
    status: Option<&str>,
    // `None` leaves the department alone; `Some(None)` clears it.
    department_id: Option<Option<Uuid>>,
    updated_by: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    // `COALESCE` cannot express "clear this column": it reads an unsupplied
    // field and an explicit null identically. A `CASE` on whether the caller
    // sent the field at all can (FR-IDM-008, per decision D-8).
    let (department_set, department_id) = match department_id {
        None => (false, None),
        Some(value) => (true, value),
    };

    // COALESCE keeps every unsupplied field at its current value, so a partial
    // update cannot blank a column it did not mention.
    //
    // Setting the status to ACTIVE also clears any failed-login lockout, which
    // is the administrative unlock path (NFR-SEC-008): without it, an
    // administrator could set an account active and watch it keep refusing to
    // sign in until the lockout expired on its own. `$5 = 'ACTIVE'` is NULL when
    // no status was supplied, so the CASE falls through to ELSE and an update
    // that does not mention status leaves the lockout alone.
    sqlx::query!(
        r#"
        UPDATE users
        SET email = COALESCE($3, email),
            display_name = COALESCE($4, display_name),
            status = COALESCE($5, status),
            department_id = CASE WHEN $6 THEN $7 ELSE department_id END,
            locked_until = CASE WHEN $5 = 'ACTIVE' THEN NULL ELSE locked_until END,
            updated_by = $8,
            updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id,
        email,
        display_name,
        status,
        department_set,
        department_id,
        updated_by
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

pub async fn soft_delete_user(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
    updated_by: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE users
        SET deleted_at = now(), status = 'INACTIVE', updated_by = $3, updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id,
        updated_by
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

/// The ids among `role_ids` that are live roles of the tenant, each row held
/// `FOR KEY SHARE` until the caller's transaction ends ([#996]).
///
/// A user's grants are checked with this before [`replace_user_roles`]
/// writes them: an id missing from the answer names no role, another
/// tenant's, or a soft-deleted one, and is refused at its index. The lock
/// keeps the answer true until the grants commit: `lock_role_for_delete`'s
/// `FOR UPDATE` conflicts with it, so a role delete that locked first makes
/// this wait and then leaves the role out, and one that arrives second waits
/// for the grant to commit. Key-share locks do not conflict with one another,
/// so two users granted one role do not wait on each other, nor on a
/// transition or a publish holding it.
///
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
pub async fn lock_live_roles(
    transaction: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    role_ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT id FROM roles
        WHERE tenant_id = $1 AND id = ANY($2) AND deleted_at IS NULL
        ORDER BY id
        FOR KEY SHARE
        "#,
        tenant_id,
        role_ids
    )
    .fetch_all(transaction)
    .await
}

pub async fn replace_user_roles(
    executor: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
    role_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM user_roles WHERE user_id = $1", user_id)
        .execute(&mut *executor)
        .await?;

    for role_id in role_ids {
        sqlx::query!(
            "INSERT INTO user_roles (id, tenant_id, user_id, role_id) VALUES ($1, $2, $3, $4)",
            Uuid::now_v7(),
            tenant_id,
            user_id,
            role_id
        )
        .execute(&mut *executor)
        .await?;
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Roles and permissions
// ---------------------------------------------------------------------------

/// How many roles match the list's search (#525); `None` counts them all.
/// A role has no status to filter on. Changed together with [`list_roles`].
pub async fn count_roles(
    pool: &PgPool,
    tenant_id: Uuid,
    search: Option<&str>,
) -> Result<i64, sqlx::Error> {
    let search = search.map(like_contains);

    sqlx::query_scalar!(
        r#"
        SELECT count(*)
        FROM roles
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND ($2::text IS NULL OR role_code ILIKE $2 OR name ILIKE $2)
        "#,
        tenant_id,
        search,
    )
    .fetch_one(pool)
    .await
    .map(|count| count.unwrap_or(0))
}

/// One page of roles, ordered by code.
pub async fn list_roles(
    pool: &PgPool,
    tenant_id: Uuid,
    search: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<Role>, sqlx::Error> {
    let search = search.map(like_contains);

    let rows = sqlx::query!(
        r#"
        SELECT id, role_code, name, description, is_system
        FROM roles
        WHERE tenant_id = $1
          AND deleted_at IS NULL
          AND ($2::text IS NULL OR role_code ILIKE $2 OR name ILIKE $2)
        ORDER BY role_code
        LIMIT $3 OFFSET $4
        "#,
        tenant_id,
        search,
        limit,
        offset
    )
    .fetch_all(pool)
    .await?;

    let mut roles = Vec::with_capacity(rows.len());
    for row in rows {
        roles.push(Role {
            id: row.id,
            role_code: row.role_code,
            name: row.name,
            description: row.description,
            is_system: row.is_system,
            permissions: permissions_of_role(pool, row.id).await?,
            live_holders: None,
            open_tasks: None,
        });
    }

    Ok(roles)
}

pub async fn find_role(
    pool: &PgPool,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<Role>, sqlx::Error> {
    find_role_in(&mut *pool.acquire().await?, tenant_id, id).await
}

/// [`find_role`] on the caller's connection, such as its transaction
/// ([#787]): an update reads back the role it answers with before it commits,
/// so a delete waiting on its lock cannot leave that read with nothing.
///
/// [#787]: https://github.com/sujanto-gaws/kelir/issues/787
pub async fn find_role_in(
    connection: &mut PgConnection,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<Role>, sqlx::Error> {
    let Some(row) = sqlx::query!(
        r#"
        SELECT id, role_code, name, description, is_system
        FROM roles
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut *connection)
    .await?
    else {
        return Ok(None);
    };

    Ok(Some(Role {
        id: row.id,
        role_code: row.role_code,
        name: row.name,
        description: row.description,
        is_system: row.is_system,
        permissions: permissions_of_role(&mut *connection, row.id).await?,
        live_holders: None,
        open_tasks: None,
    }))
}

/// How many users hold each of `role_ids` today, in one statement ([#508],
/// **D-91** (2)). A role nobody holds is absent from the map.
///
/// **The grant's validity is `workflow::repository::task::holds_role`'s**:
/// the grant not deleted, `valid_from` and `valid_to` against `current_date`,
/// and the role itself live. `holds_role` asks about one caller who has just
/// signed in, so it never needs to read `users`. **This count does**: a holder
/// who has been deactivated keeps their `user_roles` rows, and would still be
/// counted without the join. So the user must be not deleted and have one of
/// `signing_in`, which the caller takes from
/// [`UserStatus::signing_in_db_values`]. And it must be a person: a service
/// account is offered no task (ADR-0054), so it does not staff a role.
///
/// **The department is not read.** A grant scoped to a department holds the
/// role there, and is a holder. Whether that holder can decide a particular
/// department-scoped task is not what this count answers.
///
/// A user who holds the role through several grants, one per department,
/// counts once.
///
/// [#508]: https://github.com/sujanto-gaws/kelir/issues/508
pub async fn count_live_holders<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    role_ids: &[Uuid],
    signing_in: &[&str],
) -> Result<HashMap<Uuid, i64>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT ur.role_id, COUNT(DISTINCT ur.user_id) AS "holders!"
        FROM user_roles ur
        JOIN roles ro ON ro.id = ur.role_id AND ro.tenant_id = ur.tenant_id
                     AND ro.deleted_at IS NULL
        JOIN users u ON u.id = ur.user_id AND u.tenant_id = ur.tenant_id
                    AND u.deleted_at IS NULL
                    AND u.status = ANY($3::text[])
                    AND u.kind = 'PERSON'
        WHERE ur.tenant_id = $1 AND ur.role_id = ANY($2)
          AND ur.deleted_at IS NULL
          AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
          AND (ur.valid_to   IS NULL OR ur.valid_to   >= current_date)
        GROUP BY ur.role_id
        "#,
        tenant_id,
        role_ids,
        signing_in as &[&str]
    )
    .fetch_all(executor)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| (row.role_id, row.holders))
        .collect())
}

pub async fn permissions_of_role(
    executor: impl PgExecutor<'_>,
    role_id: Uuid,
) -> Result<Vec<Permission>, sqlx::Error> {
    sqlx::query_as!(
        Permission,
        r#"
        SELECT p.id, p.permission_code, p.module, p.description
        FROM role_permissions rp
        JOIN permissions p ON p.id = rp.permission_id AND p.deleted_at IS NULL
        WHERE rp.role_id = $1 AND rp.deleted_at IS NULL
        ORDER BY p.permission_code
        "#,
        role_id
    )
    .fetch_all(executor)
    .await
}

pub async fn list_permissions(pool: &PgPool) -> Result<Vec<Permission>, sqlx::Error> {
    sqlx::query_as!(
        Permission,
        r#"
        SELECT id, permission_code, module, description
        FROM permissions
        WHERE deleted_at IS NULL
        ORDER BY module, permission_code
        "#
    )
    .fetch_all(pool)
    .await
}

/// Inserts a role.
///
/// `is_system` is a parameter rather than always `false` because a provisioned
/// tenant's own `ROLE-ADMIN` has to carry it: `delete_role` refuses a system
/// role precisely so a tenant cannot be left unable to grant permissions, and a
/// tenant whose only role was deletable would be one restart away from exactly
/// that. The API's own create-role path passes `false` — nothing a caller
/// creates is a system role.
#[allow(
    clippy::too_many_arguments,
    reason = "one parameter per column; grouping them into a struct would only move the list"
)]
pub async fn insert_role(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    tenant_id: Uuid,
    role_code: &str,
    name: &str,
    description: Option<&str>,
    is_system: bool,
    created_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO roles (id, tenant_id, role_code, name, description, is_system, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#,
        id,
        tenant_id,
        role_code,
        name,
        description,
        is_system,
        created_by
    )
    .execute(executor)
    .await
    .map(|_| ())
}

pub async fn update_role_fields(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
    name: Option<&str>,
    description: Option<&str>,
    updated_by: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE roles
        SET name = COALESCE($3, name),
            description = COALESCE($4, description),
            updated_by = $5,
            updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        id,
        name,
        description,
        updated_by
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

/// Locks a live role's row for an edit, before the edit reads it, so the role
/// it audits as "before" is the one its `UPDATE` changes ([#1000]). `false`
/// when there is no live role by that id in the tenant.
///
/// `FOR NO KEY UPDATE`, the lock the edit's own `UPDATE` takes, a statement
/// earlier. It does not conflict with the `FOR KEY SHARE` a transition or a
/// publish holds on a role (**D-89**, **D-111**), as the edit never did.
///
/// [#1000]: https://github.com/sujanto-gaws/kelir/issues/1000
pub async fn lock_role_for_edit(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    let locked = sqlx::query_scalar!(
        r#"
        SELECT id FROM roles
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR NO KEY UPDATE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(executor)
    .await?;
    Ok(locked.is_some())
}

/// Locks a live role's row for a delete, answering whether it is a system role.
///
/// `FOR UPDATE` rather than the `FOR NO KEY UPDATE` the delete's own `UPDATE`
/// would take, because only `FOR UPDATE` conflicts with the `FOR KEY SHARE` a
/// transition holds on the role it is offering a task to (**D-89**), and a
/// workflow publish holds on each role its definition names (**D-111**). `None`
/// when there is no live role by that id in the tenant.
pub async fn lock_role_for_delete(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT is_system FROM roles
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR UPDATE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await
}

pub async fn soft_delete_role(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
    updated_by: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    // is_system guards the seeded administrator role: deleting it would leave a
    // tenant with no way to grant permissions.
    sqlx::query!(
        r#"
        UPDATE roles
        SET deleted_at = now(), updated_by = $3, updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND is_system = false
        "#,
        tenant_id,
        id,
        updated_by
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

pub async fn replace_role_permissions(
    executor: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    role_id: Uuid,
    permission_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM role_permissions WHERE role_id = $1", role_id)
        .execute(&mut *executor)
        .await?;

    for permission_id in permission_ids {
        sqlx::query!(
            "INSERT INTO role_permissions (id, tenant_id, role_id, permission_id) VALUES ($1, $2, $3, $4)",
            Uuid::now_v7(),
            tenant_id,
            role_id,
            permission_id
        )
        .execute(&mut *executor)
        .await?;
    }

    Ok(())
}

/// Writes a person's password, and nobody else's: a service account that could
/// be given one could sign in (ADR-0054 §2). Every path here read a person
/// first but `identity::service::set_password`, whose only guard this is.
pub async fn set_password_hash(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
    password_hash: &str,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE users
        SET password_hash = $3, must_change_password = false, failed_login_count = 0,
            locked_until = NULL, updated_at = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND kind = 'PERSON'
        "#,
        tenant_id,
        id,
        password_hash
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}
/// Permission ids in the catalogue, minus the families the caller must not hold.
///
/// Used when a tenant is provisioned: its own administrator holds everything
/// except the families decision **D-18** withholds — tenant administration,
/// which belongs to the deployment's default tenant alone, and (since the
/// product owner's decision of 2026-09-25, #551) the credential references
/// that say where secrets are kept. The exclusion is by code prefix rather
/// than by an id list, so a permission added to a withheld family by a later
/// migration is withheld without this code being told about it.
///
/// Each prefix is a `LIKE` pattern operand, so a caller passing one containing
/// `%` or `_` would widen it. Every caller passes a literal module prefix; a
/// caller-supplied value would need escaping first.
pub async fn permission_ids_excluding_prefixes(
    executor: impl PgExecutor<'_>,
    prefixes: &[&str],
) -> Result<Vec<Uuid>, sqlx::Error> {
    let prefixes: Vec<String> = prefixes.iter().map(|prefix| (*prefix).to_owned()).collect();

    sqlx::query_scalar!(
        r#"
        SELECT id
        FROM permissions
        WHERE deleted_at IS NULL
          AND NOT EXISTS (
              SELECT 1
              FROM unnest($1::text[]) AS withheld (prefix)
              WHERE permission_code LIKE withheld.prefix || '%'
          )
        ORDER BY permission_code
        "#,
        &prefixes
    )
    .fetch_all(executor)
    .await
}

/// The id of a tenant's role with a given code, if it has one.
///
/// Exists for the first-run bootstrap, which needs the *resolved* tenant's
/// `ROLE-ADMIN` rather than the one `0002_identity.sql` seeds in the system
/// tenant (#65). Returns the id alone because that is all a grant needs, and
/// because [`find_role`] would run a second query for permissions nobody reads
/// here.
pub async fn find_role_id_by_code(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    role_code: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT id FROM roles
        WHERE tenant_id = $1 AND role_code = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        role_code
    )
    .fetch_optional(executor)
    .await
}

// ---------------------------------------------------------------------------
// Password reset tokens (FR-AUTH-006, #17)
// ---------------------------------------------------------------------------
//
// `password_reset_tokens` has existed since `0006` with nothing reading it.
// These are the first queries against it.
//
// Every one keys on the digest or the row id, never on the token itself: the
// token exists only in the link that was mailed, and a query taking it would be
// a query logging it.

/// A live reset token — one that exists, is unconsumed, and has not expired.
pub struct StoredResetToken {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

pub async fn insert_reset_token(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    token_hash: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO password_reset_tokens (id, tenant_id, user_id, token_hash, expires_at)
        VALUES ($1, $2, $3, $4, $5)
        "#,
        id,
        tenant_id,
        user_id,
        token_hash,
        expires_at
    )
    .execute(executor)
    .await
    .map(|_| ())
}

/// The live token behind a digest, or `None`.
///
/// **Consumed and expired are folded into `None` here rather than reported**,
/// so a caller cannot accidentally answer differently for the two. Somebody
/// holding an expired token and somebody holding a made-up one are told the
/// same thing.
pub async fn find_live_reset_token(
    executor: impl PgExecutor<'_>,
    token_hash: &str,
) -> Result<Option<StoredResetToken>, sqlx::Error> {
    sqlx::query_as!(
        StoredResetToken,
        r#"
        SELECT id, tenant_id, user_id
        FROM password_reset_tokens
        WHERE token_hash = $1
          AND consumed_at IS NULL
          AND expires_at > now()
          AND deleted_at IS NULL
        "#,
        token_hash
    )
    .fetch_optional(executor)
    .await
}

/// Marks a token consumed, and reports whether it was this call that did it.
///
/// The predicate is what makes a token single-use under concurrency: two
/// requests carrying the same token both reach here, and exactly one affects a
/// row. Reading first and updating after would let both through.
pub async fn consume_reset_token(
    transaction: &mut sqlx::PgTransaction<'_>,
    id: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE password_reset_tokens
        SET consumed_at = now(), updated_at = now()
        WHERE id = $1 AND consumed_at IS NULL AND expires_at > now() AND deleted_at IS NULL
        "#,
        id
    )
    .execute(&mut **transaction)
    .await
    .map(|result| result.rows_affected())
}

/// Consumes every outstanding token for a user.
///
/// Somebody who clicked "forgot password" three times should not leave two live
/// links in a mailbox once one has been used.
pub async fn invalidate_reset_tokens_for_user(
    transaction: &mut sqlx::PgTransaction<'_>,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE password_reset_tokens
        SET consumed_at = now(), updated_at = now()
        WHERE user_id = $1 AND consumed_at IS NULL AND deleted_at IS NULL
        "#,
        user_id
    )
    .execute(&mut **transaction)
    .await
    .map(|result| result.rows_affected())
}

/// Whether a link was issued for this account since `since`.
///
/// The per-account resend throttle. It looks at issue time rather than at
/// consumption, because the abuse being stopped is *sending* — a token the
/// victim never clicked is exactly the case that matters.
pub async fn reset_token_issued_recently(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
    since: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM password_reset_tokens
            WHERE user_id = $1 AND created_at > $2 AND deleted_at IS NULL
        ) AS "exists!"
        "#,
        user_id,
        since
    )
    .fetch_one(executor)
    .await
}

/// A person's email address, for addressing the link to it.
pub async fn find_user_email(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT email FROM users
         WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL AND kind = 'PERSON'",
        tenant_id,
        id
    )
    .fetch_optional(executor)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// See the note in `modules::organization::service::tests`: the URL the
    /// SQLx macros compiled against, so the schema under test is the schema the
    /// queries were verified against.
    const TEST_DATABASE_URL: Option<&str> = option_env!("DATABASE_URL");

    async fn transaction() -> Option<sqlx::Transaction<'static, sqlx::Postgres>> {
        let url = TEST_DATABASE_URL?;
        let pool = crate::db::create_pool(url).expect("test database url parses");

        match pool.begin().await {
            Ok(transaction) => Some(transaction),
            Err(error) => {
                eprintln!("skipping: no database at {url}: {error}");
                None
            }
        }
    }

    /// The hash [`given_user`] stores, which a count must name to match.
    const HASH: &str = "not-a-real-hash";

    /// A tenant and one user inside it, both rolled back with the transaction.
    async fn given_user(transaction: &mut sqlx::PgConnection, code: &str) -> (Uuid, Uuid) {
        let tenant_id = Uuid::now_v7();

        sqlx::query!(
            "INSERT INTO tenants (id, tenant_code, name, status) VALUES ($1, $2, $3, 'ACTIVE')",
            tenant_id,
            code,
            format!("Tenant {code}")
        )
        .execute(&mut *transaction)
        .await
        .expect("tenant inserted");

        let user_id = Uuid::now_v7();

        insert_user(
            &mut *transaction,
            user_id,
            tenant_id,
            &format!("user-{code}"),
            &format!("user-{code}@example.test"),
            HASH,
            "Test User",
            None,
            false,
            None,
        )
        .await
        .expect("user inserted");

        (tenant_id, user_id)
    }

    async fn failure_count(transaction: &mut sqlx::PgConnection, user_id: Uuid) -> i32 {
        sqlx::query_scalar!(
            "SELECT failed_login_count FROM users WHERE id = $1",
            user_id
        )
        .fetch_one(&mut *transaction)
        .await
        .expect("user exists")
    }

    async fn lockout(transaction: &mut sqlx::PgConnection, user_id: Uuid) -> Option<DateTime<Utc>> {
        sqlx::query_scalar!("SELECT locked_until FROM users WHERE id = $1", user_id)
            .fetch_one(&mut *transaction)
            .await
            .expect("user exists")
    }

    #[tokio::test]
    async fn the_lockout_counter_only_moves_within_its_own_tenant() {
        let Some(mut tx) = transaction().await else {
            return;
        };

        let (tenant_id, user_id) = given_user(&mut tx, "LOCKOUT-A").await;
        let (other_tenant_id, _) = given_user(&mut tx, "LOCKOUT-B").await;

        assert_eq!(
            count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 5, 15)
                .await
                .expect("the statement runs")
                .expect("the owning tenant increments the counter")
                .failed_login_count,
            1
        );

        // FR-IDM-009: the same user id presented under a different tenant must
        // match no row, so one tenant cannot drive another tenant's account
        // into lockout.
        //
        // The threshold is 1 here so that a row matching at all would lock the
        // account outright: an assertion that only watched the counter would
        // pass even if the lock had escaped the tenant guard.
        let cross_tenant =
            count_sign_in_attempt(&mut *tx, other_tenant_id, user_id, HASH, 1, 15).await;

        assert!(
            matches!(cross_tenant, Ok(None)),
            "expected no row to match, got {cross_tenant:?}"
        );
        assert_eq!(
            failure_count(&mut tx, user_id).await,
            1,
            "the counter must not have moved"
        );
        assert_eq!(
            lockout(&mut tx, user_id).await,
            None,
            "another tenant must not be able to lock the account"
        );
    }

    #[tokio::test]
    async fn a_successful_login_clears_the_counter_only_within_its_tenant() {
        let Some(mut tx) = transaction().await else {
            return;
        };

        let (tenant_id, user_id) = given_user(&mut tx, "SUCCESS-A").await;
        let (other_tenant_id, _) = given_user(&mut tx, "SUCCESS-B").await;

        count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 5, 15)
            .await
            .expect("the statement runs")
            .expect("counted");

        assert!(
            !record_successful_login(&mut *tx, other_tenant_id, user_id, HASH)
                .await
                .expect("the statement runs, but must match nothing")
        );

        assert_eq!(
            failure_count(&mut tx, user_id).await,
            1,
            "another tenant must not be able to clear the counter"
        );

        assert!(record_successful_login(&mut *tx, tenant_id, user_id, HASH)
            .await
            .expect("cleared"));

        assert_eq!(failure_count(&mut tx, user_id).await, 0);
    }

    /// #855's closing gate: a success reset for a hash written over since
    /// leaves the count and the lock as they are, since they now count
    /// guesses against the new password.
    #[tokio::test]
    async fn a_successful_login_on_a_hash_written_since_leaves_the_count() {
        let Some(mut tx) = transaction().await else {
            return;
        };

        let (tenant_id, user_id) = given_user(&mut tx, "SUCCESS-REHASHED").await;

        count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 1, 15)
            .await
            .expect("the statement runs")
            .expect("counted and locked");
        let locked = lockout(&mut tx, user_id).await;
        assert!(locked.is_some());

        assert!(
            !record_successful_login(&mut *tx, tenant_id, user_id, "a-hash-written-over")
                .await
                .expect("the statement runs, but must match nothing")
        );
        assert_eq!(
            (
                failure_count(&mut tx, user_id).await,
                lockout(&mut tx, user_id).await
            ),
            (0, locked),
            "a reset for another hash must leave the lock on"
        );

        let last_login: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT last_login_at FROM users WHERE id = $1")
                .bind(user_id)
                .fetch_one(&mut *tx)
                .await
                .expect("user exists");
        assert_eq!(last_login, None, "nothing about the row changes");
    }

    async fn set_lockout(transaction: &mut sqlx::PgConnection, user_id: Uuid, value: &str) {
        sqlx::query(&format!(
            "UPDATE users SET locked_until = {value} WHERE id = $1"
        ))
        .bind(user_id)
        .execute(&mut *transaction)
        .await
        .expect("lockout set");
    }

    /// #855: the attempt that reaches the threshold locks, and an attempt on a
    /// locked account is not counted and matches nothing, so its password is
    /// never checked. An expired lock counts again.
    #[tokio::test]
    async fn an_attempt_on_a_locked_account_is_not_counted() {
        let Some(mut tx) = transaction().await else {
            return;
        };

        let (tenant_id, user_id) = given_user(&mut tx, "COUNT-LOCKED").await;

        let first = count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 2, 15)
            .await
            .expect("the statement runs")
            .expect("counted");
        assert_eq!((first.failed_login_count, first.locked()), (1, None));

        let second = count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 2, 15)
            .await
            .expect("the statement runs")
            .expect("counted");
        assert_eq!(second.failed_login_count, 0);
        assert!(
            second.locked().is_some(),
            "the attempt that reaches the threshold locks"
        );

        let third = count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 2, 15)
            .await
            .expect("the statement runs");
        assert!(
            third.is_none(),
            "a locked account counts nothing, got {third:?}"
        );
        assert_eq!(lockout(&mut tx, user_id).await, second.locked_until);

        set_lockout(&mut tx, user_id, "now() - interval '1 second'").await;
        let after_expiry = count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 2, 15)
            .await
            .expect("the statement runs")
            .expect("an expired lock counts again");
        assert_eq!(
            (after_expiry.failed_login_count, after_expiry.locked()),
            (1, None),
            "an expired lock is not this attempt's"
        );
    }

    #[tokio::test]
    async fn an_attempt_on_a_deleted_account_is_not_counted() {
        let Some(mut tx) = transaction().await else {
            return;
        };

        let (tenant_id, user_id) = given_user(&mut tx, "COUNT-DELETED").await;
        sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .expect("user deleted");

        let counted = count_sign_in_attempt(&mut *tx, tenant_id, user_id, HASH, 5, 15)
            .await
            .expect("the statement runs");
        assert!(counted.is_none(), "got {counted:?}");
        assert_eq!(failure_count(&mut tx, user_id).await, 0);
    }

    /// #855's closing gate: a count matches only the hash the sign-in read, so
    /// an attempt that a password write overtook before its count is not
    /// counted, and there is never a count to give back.
    #[tokio::test]
    async fn an_attempt_against_a_hash_written_since_is_not_counted() {
        let Some(mut tx) = transaction().await else {
            return;
        };

        let (tenant_id, user_id) = given_user(&mut tx, "COUNT-REHASHED").await;

        let stale =
            count_sign_in_attempt(&mut *tx, tenant_id, user_id, "a-hash-written-over", 1, 15)
                .await
                .expect("the statement runs");
        assert!(stale.is_none(), "got {stale:?}");
        assert_eq!(
            (
                failure_count(&mut tx, user_id).await,
                lockout(&mut tx, user_id).await
            ),
            (0, None),
            "an attempt against a hash no longer stored must neither count nor lock"
        );
    }
}
