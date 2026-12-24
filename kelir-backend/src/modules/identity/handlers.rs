use axum::extract::State;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::delegation::{CreateDelegationRequest, Delegation};
use super::delegation_service;
use super::domain::{
    CreateRoleRequest, CreateUserRequest, Permission, Role, RoleQuery, UpdateRoleRequest,
    UpdateUserRequest, User, UserQuery,
};
use super::service;
use super::service_account::{
    ApiToken, CreateServiceAccountRequest, IssueApiTokenRequest, IssuedApiToken, ServiceAccount,
    ServiceAccountQuery, UpdateServiceAccountRequest,
};
use super::service_account_service;
use crate::error::AppError;
use crate::extract::{JsonBody, PathParam, QueryParams};
use crate::middleware::auth::Authenticated;
use crate::modules::workflow::domain::OpenTaskNeedingRole;
use crate::response::{ItemEnvelope, ListEnvelope, Pagination};
use crate::state::AppState;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetPasswordRequest {
    pub password: String,
}

/// Every route here requires a token: taking [`Authenticated`] is what enforces
/// it (FR-API-008), and each handler then names the permission it needs.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/users", get(list_users).post(create_user))
        .route("/users/{id}", get(get_user).put(update_user))
        .route("/users/{id}", delete(deactivate_user))
        .route("/users/{id}/password", post(set_password))
        .route("/roles", get(list_roles).post(create_role))
        .route("/roles/{id}", get(get_role).put(update_role))
        .route("/roles/{id}", delete(delete_role))
        .route("/roles/{id}/open-tasks", get(list_open_tasks_of_role))
        .route("/permissions", get(list_permissions))
        .route(
            "/delegations",
            get(list_delegations).post(create_delegation),
        )
        .route("/delegations/{id}", delete(end_delegation))
        .route(
            "/service-accounts",
            get(list_service_accounts).post(create_service_account),
        )
        .route(
            "/service-accounts/{id}",
            get(get_service_account)
                .put(update_service_account)
                .delete(delete_service_account),
        )
        .route(
            "/service-accounts/{id}/tokens",
            get(list_api_tokens).post(issue_api_token),
        )
        .route(
            "/service-accounts/{id}/tokens/{tokenId}/revoke",
            post(revoke_api_token),
        )
}

#[utoipa::path(
    get, path = "/api/v1/identity/users", tag = "identity",
    params(UserQuery),
    responses(
        (status = 200, description = "Users; a soft-deleted user is never listed", body = [User]),
        (status = 403, description = "Missing identity:user:read"),
        (status = 422, description = "A query parameter that does not parse, such as a status outside the vocabulary")
    ),
    security(("bearer" = []))
)]
async fn list_users(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<UserQuery>,
) -> Result<Json<ListEnvelope<User>>, AppError> {
    let (users, meta) = service::list_users(&state, &caller, &query).await?;

    Ok(Json(ListEnvelope::new(users, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/identity/users/{id}", tag = "identity",
    responses((status = 200, description = "The user", body = User), (status = 404, description = "No such user")),
    security(("bearer" = []))
)]
async fn get_user(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<User>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::get_user(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/identity/users", tag = "identity",
    request_body = CreateUserRequest,
    responses(
        (status = 201, description = "Created", body = User),
        (status = 403, description = "The caller lacks `identity:user:create`, or is a service account and `roleIds` names a role: a person's roles are given by a person (#1222). A service account may create a person who holds none"),
        (status = 409, description = "Username or email already in use"),
        (status = 422, description = "VALIDATION_ERROR, one detail per field, collected: username blank (REQUIRED), over 64 characters once trimmed (TOO_LONG) or with a character other than a letter, digit, dot, dash or underscore (INVALID_FORMAT), the first of these that applies (#610); email over 320 characters once trimmed (TOO_LONG), else not shaped like an address (INVALID_FORMAT); password under 12 characters (TOO_SHORT); displayName blank (REQUIRED) or over 200 characters once trimmed (TOO_LONG); a role id listed twice in roleIds (DUPLICATE_IN_ARRAY). Blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#616). Then, before anything is written, a departmentId that names no live department of this tenant, and each roleIds.N that names no live role of it, unknown, another tenant's or soft-deleted, reported together (exists, NOT_FOUND) (#911, #996)")
    ),
    security(("bearer" = []))
)]
async fn create_user(
    State(state): State<AppState>,
    caller: Authenticated,
    JsonBody(request): JsonBody<CreateUserRequest>,
) -> Result<(axum::http::StatusCode, Json<ItemEnvelope<User>>), AppError> {
    let user = service::create_user(&state, &caller, request).await?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ItemEnvelope::new(user)),
    ))
}

#[utoipa::path(
    put, path = "/api/v1/identity/users/{id}", tag = "identity",
    request_body = UpdateUserRequest,
    responses(
        (status = 200, description = "Updated", body = User),
        (status = 403, description = "The caller lacks `identity:user:update`, or is a service account and the body carries `roleIds`, whatever it lists: a person's roles are given by a person (#1222). A service account's edit leaves the member out"),
        (status = 422, description = "VALIDATION_ERROR, one detail per field, collected, checked before the user is read: a present email over 320 characters once trimmed (TOO_LONG), else not shaped like an address (INVALID_FORMAT); a present displayName blank (REQUIRED) or over 200 characters once trimmed (TOO_LONG) (#610); a role id listed twice in roleIds (DUPLICATE_IN_ARRAY). An absent field is left as it is. Blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#616). Then, once the user is found and before anything is written, a departmentId being set that names no live department of this tenant, and each roleIds.N that names no live role of it, unknown, another tenant's or soft-deleted, reported together (exists, NOT_FOUND) (#911, #996)")
    ),
    security(("bearer" = []))
)]
async fn update_user(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<UpdateUserRequest>,
) -> Result<Json<ItemEnvelope<User>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::update_user(&state, &caller, id, request).await?,
    )))
}

#[utoipa::path(
    delete, path = "/api/v1/identity/users/{id}", tag = "identity",
    responses(
        (status = 204, description = "Deactivated"),
        (status = 400, description = "Refusing to deactivate your own account")
    ),
    security(("bearer" = []))
)]
async fn deactivate_user(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<axum::http::StatusCode, AppError> {
    service::deactivate_user(&state, &caller, id).await?;

    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/api/v1/identity/users/{id}/password", tag = "identity",
    request_body = SetPasswordRequest,
    responses(
        (status = 204, description = "Password set; every refresh token for that user is revoked. An access token already issued remains valid until it expires, at most 15 minutes after issue."),
        (status = 403, description = "The caller lacks `identity:user:update`, or is a service account: a person's password is set by a person")
    ),
    security(("bearer" = []))
)]
async fn set_password(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<SetPasswordRequest>,
) -> Result<axum::http::StatusCode, AppError> {
    service::set_password(&state, &caller, id, &request.password).await?;

    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/identity/roles", tag = "identity",
    params(RoleQuery),
    responses(
        (status = 200, description = "Roles with their permissions. For a caller holding \
            `workflow:task:reassign`, each also carries `liveHolders` and `openTasks` (#508, \
            D-91 (2)); both are omitted for anybody else. `liveHolders` 0 beside a non-zero \
            `openTasks` is a role whose last holder has left while open tasks still need it: \
            `GET /api/v1/identity/roles/{id}/open-tasks` lists them, and \
            `POST /api/v1/workflow/tasks/{id}/reassign` clears each one.", body = [Role]),
        (status = 403, description = "Missing identity:role:read")
    ),
    security(("bearer" = []))
)]
async fn list_roles(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<RoleQuery>,
) -> Result<Json<ListEnvelope<Role>>, AppError> {
    let (roles, meta) = service::list_roles(&state, &caller, &query).await?;

    Ok(Json(ListEnvelope::new(roles, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/identity/roles/{id}", tag = "identity",
    responses(
        (status = 200, description = "The role. `liveHolders` and `openTasks` as on the list: \
            present only for a caller holding `workflow:task:reassign` (#508).", body = Role),
        (status = 403, description = "Missing identity:role:read"),
        (status = 404, description = "No live role by that id in this tenant")
    ),
    security(("bearer" = []))
)]
async fn get_role(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<Role>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::get_role(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/identity/roles", tag = "identity",
    request_body = CreateRoleRequest,
    responses(
        (status = 201, description = "Created", body = Role),
        (status = 422, description = "VALIDATION_ERROR, a detail per field: roleCode or name blank (REQUIRED) or longer than its column, 64 and 200 characters once trimmed (TOO_LONG) (#575); a permission id listed twice in permissionIds (DUPLICATE_IN_ARRAY). Blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#616). A roleCode that begins or ends with such a code point, such as U+200B or U+3164, is INVALID_FORMAT, checked after REQUIRED and TOO_LONG (D-120, #805)")
    ),
    security(("bearer" = []))
)]
async fn create_role(
    State(state): State<AppState>,
    caller: Authenticated,
    JsonBody(request): JsonBody<CreateRoleRequest>,
) -> Result<(axum::http::StatusCode, Json<ItemEnvelope<Role>>), AppError> {
    let role = service::create_role(&state, &caller, request).await?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ItemEnvelope::new(role)),
    ))
}

#[utoipa::path(
    put, path = "/api/v1/identity/roles/{id}", tag = "identity",
    request_body = UpdateRoleRequest,
    responses(
        (status = 200, description = "Updated", body = Role),
        (status = 422, description = "VALIDATION_ERROR, a detail per field: a present name blank (REQUIRED) or over 200 characters once trimmed (TOO_LONG) (#575); a permission id listed twice in permissionIds (DUPLICATE_IN_ARRAY). Blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#616)")
    ),
    security(("bearer" = []))
)]
async fn update_role(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<UpdateRoleRequest>,
) -> Result<Json<ItemEnvelope<Role>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::update_role(&state, &caller, id, request).await?,
    )))
}

#[utoipa::path(
    delete, path = "/api/v1/identity/roles/{id}", tag = "identity",
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "No live role by that id in this tenant"),
        (status = 409, description = "Refused, one reason at a time, checked in this order:\n\n\
            - `CONFLICT`: a system role.\n\
            - `ROLE_HAS_OPEN_TASKS`: a role that open tasks still need (D-89). The message says \
            how many; `GET /api/v1/identity/roles/{id}/open-tasks` lists them (#532).\n\
            - `ROLE_NAMED_BY_PUBLISHED_DEFINITION`: no open task needs the role, but a published \
            workflow definition names it in a task's assignment or a transition's allowedBy \
            (D-91 (3)). That is an ACTIVE revision, or a DEPRECATED one with approvals still \
            running on it. The message names each by key, name and revision.")
    ),
    security(("bearer" = []))
)]
async fn delete_role(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<axum::http::StatusCode, AppError> {
    service::delete_role(&state, &caller, id).await?;

    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// The open tasks a delete of this role waits on (**D-89**, [#532]): what
/// `delete_role`'s `ROLE_HAS_OPEN_TASKS` counts, one row per task.
///
/// **Guarded by `identity:role:delete` alone.** Each row names its document by
/// number and title without a `document:read` check: the product owner decided
/// on 2026-09-26 that this is the minimum needed to explain one refused delete,
/// and that whoever may make the delete may read it. No form data and no
/// attachments are shown.
///
/// **A read outside the delete's transaction**: it does not take the role's
/// lock, so by the time it is read it can differ from the count a delete takes.
/// It is a diagnostic, and that is acceptable.
///
/// [#532]: https://github.com/sujanto-gaws/kelir/issues/532
#[utoipa::path(
    get, path = "/api/v1/identity/roles/{id}/open-tasks", tag = "identity",
    params(Pagination),
    responses(
        (status = 200, description = "The open tasks that need the role, oldest first; `meta.total` is the count a delete refuses on", body = [OpenTaskNeedingRole]),
        (status = 403, description = "Missing identity:role:delete"),
        (status = 404, description = "No live role by that id in this tenant")
    ),
    security(("bearer" = []))
)]
async fn list_open_tasks_of_role(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    QueryParams(pagination): QueryParams<Pagination>,
) -> Result<Json<ListEnvelope<OpenTaskNeedingRole>>, AppError> {
    let (tasks, meta) = service::list_open_tasks_of_role(&state, &caller, id, &pagination).await?;

    Ok(Json(ListEnvelope::new(tasks, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/identity/permissions", tag = "identity",
    responses((status = 200, description = "The permission catalogue", body = [Permission])),
    security(("bearer" = []))
)]
async fn list_permissions(
    State(state): State<AppState>,
    caller: Authenticated,
) -> Result<Json<ItemEnvelope<Vec<Permission>>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::list_permissions(&state, &caller).await?,
    )))
}

// ---------------------------------------------------------------------------
// Delegation windows (FR-IDM-006, #184)
// ---------------------------------------------------------------------------

#[utoipa::path(
    get, path = "/api/v1/identity/delegations", tag = "identity",
    params(Pagination),
    responses(
        (status = 200, description = "The tenant's delegation windows, newest first", body = [Delegation]),
        (status = 403, description = "Missing identity:delegation:read")
    ),
    security(("bearer" = []))
)]
async fn list_delegations(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(pagination): QueryParams<Pagination>,
) -> Result<Json<ListEnvelope<Delegation>>, AppError> {
    let (delegations, meta) =
        delegation_service::list_delegations(&state, &caller, &pagination).await?;

    Ok(Json(ListEnvelope::new(delegations, meta)))
}

#[utoipa::path(
    post, path = "/api/v1/identity/delegations", tag = "identity",
    request_body = CreateDelegationRequest,
    responses(
        (status = 201, description = "Opened, in the caller's own name", body = Delegation),
        (status = 403, description = "Missing identity:delegation:create, or the caller is a service account: it is given no task, so it has none to hand over"),
        (status = 422, description = "The delegate is not an active user in this tenant, \
                                      the window has already ended or ends before it starts, \
                                      or the scope names something this engine cannot honour")
    ),
    security(("bearer" = []))
)]
async fn create_delegation(
    State(state): State<AppState>,
    caller: Authenticated,
    JsonBody(request): JsonBody<CreateDelegationRequest>,
) -> Result<(axum::http::StatusCode, Json<ItemEnvelope<Delegation>>), AppError> {
    let delegation = delegation_service::create_delegation(&state, &caller, request).await?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ItemEnvelope::new(delegation)),
    ))
}

#[utoipa::path(
    delete, path = "/api/v1/identity/delegations/{id}", tag = "identity",
    responses(
        (status = 204, description = "Ended; it stops routing from this moment"),
        (status = 403, description = "Missing identity:delegation:delete"),
        (status = 404, description = "No such delegation in this tenant")
    ),
    security(("bearer" = []))
)]
async fn end_delegation(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<axum::http::StatusCode, AppError> {
    delegation_service::end_delegation(&state, &caller, id).await?;

    Ok(axum::http::StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Service accounts and their API tokens (FR-AUTH-009, #1143; ADR-0054)
// ---------------------------------------------------------------------------

#[utoipa::path(
    get, path = "/api/v1/identity/service-accounts", tag = "identity",
    params(ServiceAccountQuery),
    responses(
        (status = 200, description = "The tenant's service accounts, by username. A deleted one is never listed", body = [ServiceAccount]),
        (status = 403, description = "Missing identity:service-account:read"),
        (status = 422, description = "A query parameter that does not parse, such as a status outside ACTIVE and INACTIVE")
    ),
    security(("bearer" = []))
)]
async fn list_service_accounts(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<ServiceAccountQuery>,
) -> Result<Json<ListEnvelope<ServiceAccount>>, AppError> {
    let (accounts, meta) =
        service_account_service::list_service_accounts(&state, &caller, &query).await?;

    Ok(Json(ListEnvelope::new(accounts, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/identity/service-accounts/{id}", tag = "identity",
    responses(
        (status = 200, description = "The service account", body = ServiceAccount),
        (status = 403, description = "Missing identity:service-account:read"),
        (status = 404, description = "No such service account in this tenant; a user's id is not one")
    ),
    security(("bearer" = []))
)]
async fn get_service_account(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<ServiceAccount>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service_account_service::get_service_account(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/identity/service-accounts", tag = "identity",
    request_body = CreateServiceAccountRequest,
    responses(
        (status = 201, description = "Created. The account cannot sign in and has no token until one is issued", body = ServiceAccount),
        (status = 403, description = "Missing identity:service-account:create"),
        (status = 409, description = "The username is already a user's or a service account's"),
        (status = 422, description = "VALIDATION_ERROR, one detail per field: username and displayName as on a user; a role id listed twice in roleIds (DUPLICATE_IN_ARRAY); then a departmentId or a roleIds.N that names nothing live in this tenant (NOT_FOUND)")
    ),
    security(("bearer" = []))
)]
async fn create_service_account(
    State(state): State<AppState>,
    caller: Authenticated,
    JsonBody(request): JsonBody<CreateServiceAccountRequest>,
) -> Result<(axum::http::StatusCode, Json<ItemEnvelope<ServiceAccount>>), AppError> {
    let account = service_account_service::create_service_account(&state, &caller, request).await?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ItemEnvelope::new(account)),
    ))
}

#[utoipa::path(
    put, path = "/api/v1/identity/service-accounts/{id}", tag = "identity",
    request_body = UpdateServiceAccountRequest,
    responses(
        (status = 200, description = "Updated. A role taken away, or status INACTIVE, narrows or refuses every token of the account from the next request; a role added widens none", body = ServiceAccount),
        (status = 403, description = "Missing identity:service-account:update"),
        (status = 404, description = "No such service account in this tenant"),
        (status = 422, description = "VALIDATION_ERROR, one detail per field, as on create. An absent field is left as it is")
    ),
    security(("bearer" = []))
)]
async fn update_service_account(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<UpdateServiceAccountRequest>,
) -> Result<Json<ItemEnvelope<ServiceAccount>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service_account_service::update_service_account(&state, &caller, id, request).await?,
    )))
}

#[utoipa::path(
    delete, path = "/api/v1/identity/service-accounts/{id}", tag = "identity",
    responses(
        (status = 204, description = "Deleted; every token of it is refused from the next request"),
        (status = 403, description = "Missing identity:service-account:delete"),
        (status = 404, description = "No such service account in this tenant")
    ),
    security(("bearer" = []))
)]
async fn delete_service_account(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<axum::http::StatusCode, AppError> {
    service_account_service::delete_service_account(&state, &caller, id).await?;

    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/identity/service-accounts/{id}/tokens", tag = "identity",
    params(Pagination),
    responses(
        (status = 200, description = "The account's API tokens, newest first, revoked and expired ones among them, without the token itself", body = [ApiToken]),
        (status = 403, description = "Missing identity:service-account:read"),
        (status = 404, description = "No such service account in this tenant"),
        (status = 422, description = "A page or pageSize that does not parse")
    ),
    security(("bearer" = []))
)]
async fn list_api_tokens(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    QueryParams(pagination): QueryParams<Pagination>,
) -> Result<Json<ListEnvelope<ApiToken>>, AppError> {
    let (tokens, meta) =
        service_account_service::list_tokens(&state, &caller, id, &pagination).await?;

    Ok(Json(ListEnvelope::new(tokens, meta)))
}

#[utoipa::path(
    post, path = "/api/v1/identity/service-accounts/{id}/tokens", tag = "identity",
    request_body = IssueApiTokenRequest,
    responses(
        (status = 201, description = "Issued. `secret` is shown in this answer and never again", body = IssuedApiToken),
        (status = 403, description = "Missing identity:service-account:issue-token, read from the database at this request and not only from the access token"),
        (status = 404, description = "No such service account in this tenant"),
        (status = 422, description = "VALIDATION_ERROR: name blank (REQUIRED) or over 200 characters once trimmed (TOO_LONG); expiresInDays absent (REQUIRED), below 1 (TOO_SMALL) or over the deployment's maximum (TOO_LARGE); permissionCodes empty (REQUIRED), and at permissionCodes.N a code listed twice (DUPLICATE_IN_ARRAY) or of the identity:service-account family (NOT_GRANTABLE). Then, at permissionCodes.N, a code no role of the account grants (NOT_HELD_BY_ACCOUNT) or the caller does not hold (NOT_HELD_BY_ISSUER)")
    ),
    security(("bearer" = []))
)]
async fn issue_api_token(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<IssueApiTokenRequest>,
) -> Result<(axum::http::StatusCode, Json<ItemEnvelope<IssuedApiToken>>), AppError> {
    let issued = service_account_service::issue_token(&state, &caller, id, request).await?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ItemEnvelope::new(issued)),
    ))
}

#[utoipa::path(
    post, path = "/api/v1/identity/service-accounts/{id}/tokens/{tokenId}/revoke", tag = "identity",
    params(("id" = Uuid, Path), ("tokenId" = Uuid, Path)),
    responses(
        (status = 200, description = "Revoked, and refused from the next request. One already revoked is answered as it stands", body = ApiToken),
        (status = 403, description = "Missing identity:service-account:revoke-token"),
        (status = 404, description = "No such service account in this tenant, or no such token of it")
    ),
    security(("bearer" = []))
)]
async fn revoke_api_token(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam((id, token_id)): PathParam<(Uuid, Uuid)>,
) -> Result<Json<ItemEnvelope<ApiToken>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service_account_service::revoke_token(&state, &caller, id, token_id).await?,
    )))
}
