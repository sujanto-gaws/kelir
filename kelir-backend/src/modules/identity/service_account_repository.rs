//! SQLx access for service accounts and API tokens. Private to the module
//! (coding standard §2.2). An account's own reads and writes are
//! [`super::repository`]'s, asked with `AccountKind::Service`.

use sqlx::PgExecutor;
use uuid::Uuid;

use super::domain::AccountKind;
use super::service_account::{ApiToken, PresentedApiToken};

/// Inserts the `users` row of a service account. `password_hash` is of a
/// secret nobody has, and `email` a generated one: the columns must hold
/// something, and the previous release reads both.
#[allow(
    clippy::too_many_arguments,
    reason = "one parameter per column; grouping them into a struct would only move the list"
)]
pub async fn insert_service_account(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    tenant_id: Uuid,
    username: &str,
    email: &str,
    password_hash: &str,
    display_name: &str,
    department_id: Option<Uuid>,
    created_by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO users (id, tenant_id, username, email, password_hash, display_name, department_id, kind, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        "#,
        id,
        tenant_id,
        username,
        email,
        password_hash,
        display_name,
        department_id,
        AccountKind::Service.as_db(),
        created_by
    )
    .execute(executor)
    .await
    .map(|_| ())
}

pub struct NewApiToken<'a> {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub name: &'a str,
    pub token_hash: &'a str,
    pub permission_codes: &'a [String],
    pub life_days: i32,
    pub created_by: Uuid,
}

/// Stores a token. Its expiry is counted by the database's clock, the one
/// [`find_presented_token`] judges it by, and in hours, so that a session in a
/// zone with summer time does not make a day 23 or 25 of them.
pub async fn insert_token(
    executor: impl PgExecutor<'_>,
    token: &NewApiToken<'_>,
) -> Result<ApiToken, sqlx::Error> {
    sqlx::query_as!(
        ApiToken,
        r#"
        INSERT INTO api_tokens
            (id, tenant_id, user_id, name, token_hash, permission_codes, expires_at, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(hours => $7::int * 24), $8)
        RETURNING id, user_id AS service_account_id, name, permission_codes, expires_at,
                  created_at, created_by, revoked_at, revoked_by
        "#,
        token.id,
        token.tenant_id,
        token.user_id,
        token.name,
        token.token_hash,
        token.permission_codes,
        token.life_days,
        token.created_by
    )
    .fetch_one(executor)
    .await
}

/// One page of an account's tokens, newest first, revoked and expired ones
/// among them.
pub async fn list_tokens(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
    limit: i64,
    offset: i64,
) -> Result<Vec<ApiToken>, sqlx::Error> {
    sqlx::query_as!(
        ApiToken,
        r#"
        SELECT id, user_id AS service_account_id, name, permission_codes, expires_at,
               created_at, created_by, revoked_at, revoked_by
        FROM api_tokens
        WHERE tenant_id = $1 AND user_id = $2 AND deleted_at IS NULL
        ORDER BY created_at DESC, id DESC
        LIMIT $3 OFFSET $4
        "#,
        tenant_id,
        user_id,
        limit,
        offset
    )
    .fetch_all(executor)
    .await
}

pub async fn count_tokens(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "count!"
        FROM api_tokens
        WHERE tenant_id = $1 AND user_id = $2 AND deleted_at IS NULL
        "#,
        tenant_id,
        user_id
    )
    .fetch_one(executor)
    .await
}

/// Revokes a token that is not revoked yet. The count says whether this call
/// was the one that did.
pub async fn revoke_token(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
    id: Uuid,
    revoked_by: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE api_tokens
        SET revoked_at = now(), revoked_by = $4, updated_by = $4, updated_at = now()
        WHERE tenant_id = $1 AND user_id = $2 AND id = $3
          AND revoked_at IS NULL AND deleted_at IS NULL
        "#,
        tenant_id,
        user_id,
        id,
        revoked_by
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

pub async fn find_token(
    executor: impl PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<ApiToken>, sqlx::Error> {
    sqlx::query_as!(
        ApiToken,
        r#"
        SELECT id, user_id AS service_account_id, name, permission_codes, expires_at,
               created_at, created_by, revoked_at, revoked_by
        FROM api_tokens
        WHERE tenant_id = $1 AND user_id = $2 AND id = $3 AND deleted_at IS NULL
        "#,
        tenant_id,
        user_id,
        id
    )
    .fetch_optional(executor)
    .await
}

/// The token behind a digest, its account, its tenant and what it may do now,
/// **in one statement** (ADR-0054 §2). Run on every request that presents an
/// API token.
///
/// A row comes back for any digest that is stored, live or not, so that a
/// refusal can be audited under its account: [`PresentedApiToken::refusal`]
/// decides. The account's and the tenant's `status` are read here, though the
/// access token's check does not read them (D-104): this token lives for
/// months and not for 15 minutes.
///
/// **The grants are read as `repository::permissions_for_user` reads them**:
/// within the tenant, inside their dates, of a role and a permission not
/// deleted, whatever department they are scoped to. `permission_codes` is
/// intersected here, so the scope can only narrow.
pub async fn find_presented_token(
    executor: impl PgExecutor<'_>,
    token_hash: &str,
) -> Result<Option<PresentedApiToken>, sqlx::Error> {
    sqlx::query_as!(
        PresentedApiToken,
        r#"
        SELECT t.id, t.tenant_id, t.user_id, u.username, t.created_at, t.expires_at,
               (t.revoked_at IS NOT NULL OR t.deleted_at IS NOT NULL) AS "revoked!",
               (t.expires_at <= now()) AS "expired!",
               (u.kind = 'SERVICE' AND u.status = 'ACTIVE' AND u.deleted_at IS NULL)
                   AS "account_usable!",
               (n.status = 'ACTIVE' AND n.deleted_at IS NULL) AS "tenant_usable!",
               ARRAY(
                   SELECT DISTINCT p.permission_code::text
                   FROM user_roles ur
                   JOIN roles r ON r.id = ur.role_id AND r.tenant_id = ur.tenant_id
                               AND r.deleted_at IS NULL
                   JOIN role_permissions rp ON rp.role_id = ur.role_id AND rp.deleted_at IS NULL
                   JOIN permissions p ON p.id = rp.permission_id AND p.deleted_at IS NULL
                   WHERE ur.tenant_id = t.tenant_id AND ur.user_id = t.user_id
                     AND ur.deleted_at IS NULL
                     AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
                     AND (ur.valid_to IS NULL OR ur.valid_to >= current_date)
                     AND p.permission_code = ANY(t.permission_codes)
                   ORDER BY 1
               ) AS "permissions!",
               ARRAY(
                   SELECT DISTINCT r.role_code::text
                   FROM user_roles ur
                   JOIN roles r ON r.id = ur.role_id AND r.tenant_id = ur.tenant_id
                               AND r.deleted_at IS NULL
                   WHERE ur.tenant_id = t.tenant_id AND ur.user_id = t.user_id
                     AND ur.deleted_at IS NULL
                     AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
                     AND (ur.valid_to IS NULL OR ur.valid_to >= current_date)
                   ORDER BY 1
               ) AS "roles!"
        FROM api_tokens t
        JOIN users u ON u.id = t.user_id AND u.tenant_id = t.tenant_id
        JOIN tenants n ON n.id = t.tenant_id
        WHERE t.token_hash = $1
        "#,
        token_hash
    )
    .fetch_optional(executor)
    .await
}
