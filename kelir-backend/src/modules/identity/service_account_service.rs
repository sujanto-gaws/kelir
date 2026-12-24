//! Service-account use cases, and the verification of an API token
//! (FR-AUTH-009, [#1143]; ADR-0054). Owns the permission checks and the
//! transactions, as [`super::service`] does for users.
//!
//! [#1143]: https://github.com/sujanto-gaws/kelir/issues/1143

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::delegation_repository::user_is_available;
use super::domain::AccountKind;
use super::repository as identity_repo;
use super::service::{check_references, duplicate_user_to_conflict};
use super::service_account::{
    check_scope, generate_secret, generated_email, validate_create, validate_issue,
    validate_update, ApiToken, CreateServiceAccountRequest, IssueApiTokenRequest, IssuedApiToken,
    ServiceAccount, ServiceAccountQuery, UpdateServiceAccountRequest,
};
use super::service_account_repository as repo;
use crate::error::AppError;
use crate::middleware::auth::Authenticated;
use crate::modules::audit::{self, domain::ObjectType, AuditEntry};
use crate::modules::auth::password::hash_password;
use crate::modules::auth::token::{hash_refresh_token, AccessClaims};
use crate::response::{PageMeta, Pagination};
use crate::state::AppState;
use crate::utils::search::search_term;

pub const CREATE: &str = "identity:service-account:create";
pub const READ: &str = "identity:service-account:read";
pub const UPDATE: &str = "identity:service-account:update";
pub const DELETE: &str = "identity:service-account:delete";
pub const ISSUE_TOKEN: &str = "identity:service-account:issue-token";
pub const REVOKE_TOKEN: &str = "identity:service-account:revoke-token";

const ACCOUNT: &str = "Service account";

/// Who an API token is, and what this request may do with it; `Unauthorized`
/// for a token that is not live, whatever the reason.
///
/// For `middleware::auth::Authenticated` alone, which holds the rate limit. A
/// database error is returned as one, never as a pass and never as a 401.
///
/// **A refused token whose digest is stored is audited under its account**, by
/// its id. One that matches nothing names no tenant and no account, so it is
/// logged. The secret reaches neither.
pub async fn authenticate(
    state: &AppState,
    secret: &str,
    ip_address: &str,
) -> Result<(AccessClaims, DateTime<Utc>), AppError> {
    let Some(token) = repo::find_presented_token(&state.pool, &hash_refresh_token(secret)).await?
    else {
        tracing::warn!(
            client = ip_address,
            "API token refused: it matches no stored token"
        );
        return Err(AppError::Unauthorized);
    };

    if let Some(reason) = token.refusal() {
        tracing::warn!(
            token_id = %token.id,
            service_account_id = %token.user_id,
            tenant_id = %token.tenant_id,
            client = ip_address,
            reason,
            "API token refused"
        );
        audit::record_or_warn(
            &state.pool,
            AuditEntry {
                tenant_id: token.tenant_id,
                event_type: "Security.ApiTokenRefused",
                action: "TOKEN_REFUSED",
                object_type: ObjectType::ApiToken,
                object_id: token.id,
                actor_user_id: Some(token.user_id),
                ip_address: Some(ip_address),
                reason: Some(reason),
                old_value: None,
                new_value: None,
            },
        )
        .await;
        return Err(AppError::Unauthorized);
    }

    let claims = AccessClaims {
        sub: token.user_id,
        tenant_id: token.tenant_id,
        username: token.username,
        roles: token.roles,
        permissions: token.permissions,
        exp: token.expires_at.timestamp(),
        iat: token.created_at.timestamp(),
    };

    // The stored time goes beside the claims: `exp` is whole seconds, and
    // `/auth/me` answers what the token's own record does.
    Ok((claims, token.expires_at))
}

pub async fn list_service_accounts(
    state: &AppState,
    caller: &Authenticated,
    query: &ServiceAccountQuery,
) -> Result<(Vec<ServiceAccount>, PageMeta), AppError> {
    caller.require(READ)?;

    let tenant_id = caller.tenant_id();
    let pagination = query.pagination();
    let filter = identity_repo::UserFilter {
        kind: AccountKind::Service,
        search: search_term(query.search.as_deref())?,
        status: query.status.map(|status| status.as_user_status().as_db()),
    };

    let total = identity_repo::count_users(&state.pool, tenant_id, filter).await?;
    let accounts = identity_repo::list_users(
        &state.pool,
        tenant_id,
        filter,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((
        accounts.into_iter().map(ServiceAccount::from).collect(),
        pagination.meta(total.max(0) as u64),
    ))
}

pub async fn get_service_account(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<ServiceAccount, AppError> {
    caller.require(READ)?;

    find(&mut *state.pool.acquire().await?, caller.tenant_id(), id).await
}

/// The account by id in the caller's tenant, or 404: a person's id, another
/// tenant's account and a deleted one alike.
async fn find(
    connection: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<ServiceAccount, AppError> {
    identity_repo::find_user_in(connection, tenant_id, id, AccountKind::Service)
        .await?
        .map(ServiceAccount::from)
        .ok_or_else(|| AppError::not_found(ACCOUNT))
}

pub async fn create_service_account(
    state: &AppState,
    caller: &Authenticated,
    request: CreateServiceAccountRequest,
) -> Result<ServiceAccount, AppError> {
    caller.require(CREATE)?;
    validate_create(&request)?;

    let tenant_id = caller.tenant_id();
    let id = Uuid::now_v7();

    // A real hash of a random secret that is dropped here: the column must
    // hold one, and the previous release would check a password against it.
    let password_hash = tokio::task::spawn_blocking(|| hash_password(&generate_secret().0))
        .await
        .map_err(|error| AppError::Internal {
            source: anyhow::anyhow!("password hashing task failed: {error}"),
        })??;

    let mut transaction = state.pool.begin().await?;

    check_references(
        &mut transaction,
        tenant_id,
        request.department_id,
        Some(&request.role_ids),
    )
    .await?;
    repo::insert_service_account(
        &mut *transaction,
        id,
        tenant_id,
        request.username.trim(),
        &generated_email(id),
        &password_hash,
        request.display_name.trim(),
        request.department_id,
        caller.user_id(),
    )
    .await
    .map_err(duplicate_user_to_conflict)?;
    identity_repo::replace_user_roles(&mut transaction, tenant_id, id, &request.role_ids).await?;

    let account = find(&mut transaction, tenant_id, id).await?;
    transaction.commit().await?;

    audit_account(
        state,
        caller,
        id,
        ("ServiceAccount.Created", "CREATE"),
        (None, Some(&account)),
    )
    .await;

    Ok(account)
}

pub async fn update_service_account(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateServiceAccountRequest,
) -> Result<ServiceAccount, AppError> {
    caller.require(UPDATE)?;
    validate_update(&request)?;

    let tenant_id = caller.tenant_id();
    let mut transaction = state.pool.begin().await?;

    // The row before its department and roles, and locked before it is read:
    // `update_user`'s order, for its reasons (#795, #911).
    lock(&mut transaction, tenant_id, id).await?;
    let before = find(&mut transaction, tenant_id, id).await?;
    check_references(
        &mut transaction,
        tenant_id,
        request.department_id.flatten(),
        request.role_ids.as_deref(),
    )
    .await?;
    identity_repo::update_user_fields(
        &mut *transaction,
        tenant_id,
        id,
        None,
        request.display_name.as_deref().map(str::trim),
        request.status.map(|status| status.as_user_status().as_db()),
        request.department_id,
        Some(caller.user_id()),
    )
    .await?;
    if let Some(role_ids) = &request.role_ids {
        identity_repo::replace_user_roles(&mut transaction, tenant_id, id, role_ids).await?;
    }

    let account = find(&mut transaction, tenant_id, id).await?;
    transaction.commit().await?;

    audit_account(
        state,
        caller,
        id,
        ("ServiceAccount.Updated", "UPDATE"),
        (Some(&before), Some(&account)),
    )
    .await;

    Ok(account)
}

/// Deletes the account, which refuses every token of it from the next request:
/// the verification reads the account's row. The tokens' own rows stay.
pub async fn delete_service_account(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<(), AppError> {
    caller.require(DELETE)?;

    let tenant_id = caller.tenant_id();
    let mut transaction = state.pool.begin().await?;

    lock(&mut transaction, tenant_id, id).await?;
    let before = find(&mut transaction, tenant_id, id).await?;
    identity_repo::soft_delete_user(&mut *transaction, tenant_id, id, Some(caller.user_id()))
        .await?;
    transaction.commit().await?;

    audit_account(
        state,
        caller,
        id,
        ("ServiceAccount.Deleted", "DELETE"),
        (Some(&before), None),
    )
    .await;

    Ok(())
}

async fn lock(
    transaction: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<(), AppError> {
    if identity_repo::lock_user_for_edit(transaction, tenant_id, id, AccountKind::Service).await? {
        Ok(())
    } else {
        Err(AppError::not_found(ACCOUNT))
    }
}

async fn audit_account(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    (event_type, action): (&str, &str),
    (before, after): (Option<&ServiceAccount>, Option<&ServiceAccount>),
) {
    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id: caller.tenant_id(),
            event_type,
            action,
            object_type: ObjectType::ServiceAccount,
            object_id: id,
            actor_user_id: Some(caller.user_id()),
            ip_address: caller.ip_address(),
            reason: None,
            old_value: before.map(ServiceAccount::audit_value),
            new_value: after.map(ServiceAccount::audit_value),
        },
    )
    .await;
}

pub async fn list_tokens(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    pagination: &Pagination,
) -> Result<(Vec<ApiToken>, PageMeta), AppError> {
    caller.require(READ)?;

    let tenant_id = caller.tenant_id();
    let mut connection = state.pool.acquire().await?;
    find(&mut connection, tenant_id, id).await?;
    let total = repo::count_tokens(&mut *connection, tenant_id, id).await?;
    let tokens = repo::list_tokens(
        &mut *connection,
        tenant_id,
        id,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((tokens, pagination.meta(total.max(0) as u64)))
}

/// Issues a token, and answers its secret this once.
///
/// **The issuer is read from the database, not from their access token.** That
/// token is a snapshot up to 15 minutes old, which D-104 accepts because it
/// dies soon. A token issued here lives for months, so an administrator
/// demoted or deactivated a moment ago must not be able to turn those minutes
/// into one: their account must be active, and it must hold the permission to
/// issue and each code it gives, as its roles stand now.
pub async fn issue_token(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: IssueApiTokenRequest,
) -> Result<IssuedApiToken, AppError> {
    caller.require(ISSUE_TOKEN)?;
    let life_days = validate_issue(&request, state.config.api_token_max_life_days)?;

    let tenant_id = caller.tenant_id();
    let issuer = caller.user_id();
    let mut transaction = state.pool.begin().await?;

    let issuer_holds =
        identity_repo::permissions_for_user(&mut *transaction, tenant_id, issuer).await?;
    if !user_is_available(&mut *transaction, tenant_id, issuer).await?
        || !issuer_holds.iter().any(|held| held == ISSUE_TOKEN)
    {
        tracing::info!(user_id = %issuer, "API token not issued: the issuer may no longer do it");
        return Err(AppError::Forbidden);
    }

    find(&mut transaction, tenant_id, id).await?;
    let account_holds =
        identity_repo::permissions_for_user(&mut *transaction, tenant_id, id).await?;
    check_scope(&request.permission_codes, &account_holds, &issuer_holds)?;

    let (secret, token_hash) = generate_secret();
    let token = repo::insert_token(
        &mut *transaction,
        &repo::NewApiToken {
            id: Uuid::now_v7(),
            tenant_id,
            user_id: id,
            name: request.name.trim(),
            token_hash: &token_hash,
            permission_codes: &request.permission_codes,
            life_days,
            created_by: issuer,
        },
    )
    .await?;
    transaction.commit().await?;

    audit_token(state, caller, ("ApiToken.Issued", "CREATE"), None, &token).await;

    Ok(IssuedApiToken { secret, token })
}

/// Revokes a token, which is refused from the next request. Revoking one that
/// is already revoked answers it as it stands and is not audited again.
pub async fn revoke_token(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    token_id: Uuid,
) -> Result<ApiToken, AppError> {
    caller.require(REVOKE_TOKEN)?;

    let tenant_id = caller.tenant_id();
    let mut transaction = state.pool.begin().await?;

    find(&mut transaction, tenant_id, id).await?;
    let revoked =
        repo::revoke_token(&mut *transaction, tenant_id, id, token_id, caller.user_id()).await?;
    let token = repo::find_token(&mut *transaction, tenant_id, id, token_id)
        .await?
        .ok_or_else(|| AppError::not_found("API token"))?;
    transaction.commit().await?;

    if revoked > 0 {
        // The row before: the `UPDATE` matched one that was not revoked, and
        // changed nothing else this value shows.
        let before = ApiToken {
            revoked_at: None,
            ..token.clone()
        };
        audit_token(
            state,
            caller,
            ("ApiToken.Revoked", "UPDATE"),
            Some(&before),
            &token,
        )
        .await;
    }

    Ok(token)
}

async fn audit_token(
    state: &AppState,
    caller: &Authenticated,
    (event_type, action): (&str, &str),
    before: Option<&ApiToken>,
    after: &ApiToken,
) {
    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id: caller.tenant_id(),
            event_type,
            action,
            object_type: ObjectType::ApiToken,
            object_id: after.id,
            actor_user_id: Some(caller.user_id()),
            ip_address: caller.ip_address(),
            reason: None,
            old_value: before.map(ApiToken::audit_value),
            new_value: Some(after.audit_value()),
        },
    )
    .await;
}
