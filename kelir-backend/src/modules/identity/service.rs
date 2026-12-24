//! Identity use cases. Owns transactions and permission checks (coding
//! standard §2.2/§2.6): handlers call these, never the repository.

use uuid::Uuid;

use super::domain::{
    check_user_references, open_tasks_refusal, published_definitions_refusal, validate_create_role,
    validate_create_user, validate_password_value, validate_update_role, validate_update_user,
    with_staffing, AccountKind, CreateRoleRequest, CreateUserRequest, Permission, RevokeReason,
    Role, RoleQuery, TokenSubject, UpdateRoleRequest, UpdateUserRequest, User, UserQuery,
    UserStatus, ROLE_HAS_OPEN_TASKS, ROLE_NAMED_BY_PUBLISHED_DEFINITION,
};
use super::repository as repo;
use crate::error::{AppError, ValidationDetail};
use crate::middleware::auth::Authenticated;
use crate::modules::audit::{self, domain::ObjectType, AuditEntry};
use crate::modules::auth::password::hash_password;
use crate::modules::organization::department_repository as department_repo;
use crate::modules::workflow::domain::OpenTaskNeedingRole;
use crate::modules::workflow::service::definition as workflow_definition;
use crate::modules::workflow::service::task as workflow_task;
use crate::modules::workflow::TASK_REASSIGN;
use crate::response::{PageMeta, Pagination};
use crate::state::AppState;
use crate::utils::search::search_term;
use crate::utils::text::non_blank;

/// Whether the tenant and the user an access token names are deleted (#650,
/// decision D-105; ADR-0045).
///
/// For `middleware::auth::Authenticated`, which asks on every authenticated
/// request and refuses the token unless [`TokenSubject::is_live`]. No caller
/// check: this is what decides whether there is a caller. A database error is
/// returned as one — the extractor answers it 5xx, never as a pass and never
/// as a 401.
///
/// It takes an executor and holds nothing: one statement, and the connection
/// is back in the pool before the handler runs.
pub async fn token_subject(
    executor: impl sqlx::PgExecutor<'_>,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<TokenSubject, AppError> {
    Ok(repo::token_subject(executor, tenant_id, user_id).await?)
}

pub async fn list_users(
    state: &AppState,
    caller: &Authenticated,
    query: &UserQuery,
) -> Result<(Vec<User>, PageMeta), AppError> {
    caller.require("identity:user:read")?;

    let tenant_id = caller.tenant_id();
    let pagination = query.pagination();
    let filter = repo::UserFilter {
        kind: AccountKind::Person,
        search: search_term(query.search.as_deref())?,
        status: query.status.map(UserStatus::as_db),
    };

    let total = repo::count_users(&state.pool, tenant_id, filter).await?;
    let users = repo::list_users(
        &state.pool,
        tenant_id,
        filter,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((users, pagination.meta(total.max(0) as u64)))
}

pub async fn get_user(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<User, AppError> {
    caller.require("identity:user:read")?;

    repo::find_user(&state.pool, caller.tenant_id(), id)
        .await?
        .ok_or_else(|| AppError::not_found("User"))
}

pub async fn create_user(
    state: &AppState,
    caller: &Authenticated,
    request: CreateUserRequest,
) -> Result<User, AppError> {
    caller.require("identity:user:create")?;
    // A person's roles are given by a person (#1222). An API token scoped
    // `identity:user:create` could otherwise create a person holding
    // `ROLE-ADMIN`, with a password it chose, and sign in as them. A token
    // still creates a person who holds no role.
    if !request.role_ids.is_empty() {
        caller.require_person()?;
    }
    validate_create_user(&request)?;

    let tenant_id = caller.tenant_id();
    let id = Uuid::now_v7();

    // Hashing is deliberately slow, so it runs off the async runtime.
    let password = request.password.clone();
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|error| AppError::Internal {
            source: anyhow::anyhow!("password hashing task failed: {error}"),
        })??;

    // The user and its role grants are one unit: a user created without the
    // roles that were asked for would silently have no access.
    let mut transaction = state.pool.begin().await?;

    // The department and roles are checked, and held, in this transaction
    // before anything is written (#911, #996): see `check_references`.
    check_references(
        &mut transaction,
        tenant_id,
        request.department_id,
        Some(&request.role_ids),
    )
    .await?;

    repo::insert_user(
        &mut *transaction,
        id,
        tenant_id,
        request.username.trim(),
        request.email.trim(),
        &password_hash,
        request.display_name.trim(),
        request.department_id,
        // The API does not force a first-sign-in password change: the caller
        // chose this password for the account and hands it over out of band.
        false,
        Some(caller.user_id()),
    )
    .await
    .map_err(duplicate_user_to_conflict)?;

    repo::replace_user_roles(&mut transaction, tenant_id, id, &request.role_ids).await?;

    // What was stored, not what was asked for (#795): the address and name
    // trimmed, and the department and roles the user now holds. Read in the
    // transaction, as `update_user` reads back (#787).
    let user = repo::find_user_in(&mut transaction, tenant_id, id, AccountKind::Person)
        .await?
        .ok_or_else(|| AppError::not_found("User"))?;
    let mut created = user.audit_value();
    created["username"] = serde_json::json!(user.username);

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "User.Created",
            action: "CREATE",
            object_type: ObjectType::User,
            object_id: id,
            actor_user_id: Some(caller.user_id()),
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            new_value: Some(created),
        },
    )
    .await;

    Ok(user)
}

pub async fn update_user(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateUserRequest,
) -> Result<User, AppError> {
    caller.require("identity:user:update")?;
    // Likewise on an edit (#1222): a token scoped `identity:user:update`
    // could otherwise make an accomplice an administrator, or strip every
    // administrator's roles. **A present `roleIds` is refused whatever it
    // holds**, the empty list and the roles the person already has included:
    // a body that leaves the member out changes no role.
    if request.role_ids.is_some() {
        caller.require_person()?;
    }
    // A present `email` or `displayName` is held to the create rules (#610);
    // a repeated role id is refused as on create (#469). All before anything
    // is read or written.
    validate_update_user(&request)?;

    let tenant_id = caller.tenant_id();
    let mut transaction = state.pool.begin().await?;

    // The row is locked before it is read, so the "before" this edit audits
    // is the row its `UPDATE` changes: a second edit of the user waits here
    // until this one commits, and then reads what this one stored (#795).
    if !repo::lock_user_for_edit(&mut *transaction, tenant_id, id, AccountKind::Person).await? {
        return Err(AppError::not_found("User"));
    }
    let before = repo::find_user_in(&mut transaction, tenant_id, id, AccountKind::Person)
        .await?
        .ok_or_else(|| AppError::not_found("User"))?;

    // Only a department the caller is *setting* is checked, and only when it
    // names one. `Some(None)` clears the column and has nothing to resolve.
    // Likewise the roles, only when they are being replaced. Checked after the
    // user is found, as it was before the read moved into the transaction: an
    // unknown user is a 404 whatever department or roles the body names.
    check_references(
        &mut transaction,
        tenant_id,
        request.department_id.flatten(),
        request.role_ids.as_deref(),
    )
    .await?;

    let updated = repo::update_user_fields(
        &mut *transaction,
        tenant_id,
        id,
        request.email.as_deref().map(str::trim),
        request.display_name.as_deref().map(str::trim),
        request.status.map(UserStatus::as_db),
        request.department_id,
        Some(caller.user_id()),
    )
    .await
    .map_err(duplicate_user_to_conflict)?;

    if updated == 0 {
        return Err(AppError::not_found("User"));
    }

    if let Some(role_ids) = &request.role_ids {
        repo::replace_user_roles(&mut transaction, tenant_id, id, role_ids).await?;
    }

    // Read back before the commit, while this transaction still holds the row:
    // a delete waiting on that lock would otherwise commit first and leave a
    // read after the commit with nothing, answering 404 for a change that
    // committed and was audited (#787).
    let user = repo::find_user_in(&mut transaction, tenant_id, id, AccountKind::Person)
        .await?
        .ok_or_else(|| AppError::not_found("User"))?;

    // Deactivating an account must stop its sessions being renewed, not merely
    // block new sign-ins. An access token already issued is not reached by
    // this: it works until it expires (SDD §11.1, decision D-104). **In the
    // edit's transaction** (#1061): run after the commit, a failed revoke left
    // the status stored, the sessions renewable and the edit unaudited, and
    // answered 500. Here it rolls the edit back with it, as a password write's
    // revoke does (ADR-0048).
    let revoked = if matches!(request.status, Some(status) if !status.can_sign_in()) {
        Some(
            repo::revoke_all_for_user(&mut *transaction, id, RevokeReason::AccountDeactivated)
                .await?,
        )
    } else {
        None
    };

    transaction.commit().await?;

    if let Some(revoked) = revoked {
        tracing::info!(user_id = %id, revoked, "revoked sessions for a deactivated account");
    }

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "User.Updated",
            action: "UPDATE",
            object_type: ObjectType::User,
            object_id: id,
            actor_user_id: Some(caller.user_id()),
            ip_address: caller.ip_address(),
            reason: None,
            // Both halves are stored rows, read under this edit's lock: never
            // the request, which holds nothing for a field it did not send
            // and the value it sent before it was trimmed (#795).
            old_value: Some(before.audit_value()),
            new_value: Some(user.audit_value()),
        },
    )
    .await;

    Ok(user)
}

pub async fn deactivate_user(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<(), AppError> {
    caller.require("identity:user:delete")?;

    if id == caller.user_id() {
        // Removing your own access mid-request leaves nobody able to undo it.
        return Err(AppError::bad_request(
            "You cannot deactivate your own account",
        ));
    }

    let tenant_id = caller.tenant_id();

    // The delete, its revoke and the "before" it audits are one transaction
    // (#1061, #1006). Two autocommits left a user deleted with live refresh
    // tokens when the revoke failed, and either failure answered 500 with no
    // audit row.
    let mut transaction = state.pool.begin().await?;

    // Locked before it is read, as `update_user` does, so the "before" is the
    // row this delete changes and not one an edit committed since (#795).
    if !repo::lock_user_for_edit(&mut *transaction, tenant_id, id, AccountKind::Person).await? {
        return Err(AppError::not_found("User"));
    }
    let before = repo::find_user_in(&mut transaction, tenant_id, id, AccountKind::Person)
        .await?
        .ok_or_else(|| AppError::not_found("User"))?;
    // What `User.Created` names it by, beside the fields an edit audits.
    let mut removed = before.audit_value();
    removed["username"] = serde_json::json!(before.username);

    if repo::soft_delete_user(&mut *transaction, tenant_id, id, Some(caller.user_id())).await? == 0
    {
        return Err(AppError::not_found("User"));
    }

    // The refresh tokens, so the session cannot be started again. The access
    // token already issued needs nothing done here: the row is deleted, and
    // `middleware::auth` refuses a deleted user's token on its next request
    // (#650, decision D-105). Setting `status` to `INACTIVE` in `update_user`
    // is the other case, D-104's, and does not end a token.
    repo::revoke_all_for_user(&mut *transaction, id, RevokeReason::AccountDeleted).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "User.Deactivated",
            action: "DELETE",
            object_type: ObjectType::User,
            object_id: id,
            actor_user_id: Some(caller.user_id()),
            ip_address: caller.ip_address(),
            reason: None,
            // The stored row before the delete set it `INACTIVE` (#1006).
            old_value: Some(removed),
            new_value: None,
        },
    )
    .await;

    Ok(())
}

pub async fn set_password(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    new_password: &str,
) -> Result<(), AppError> {
    caller.require("identity:user:update")?;
    // A person's password is set by a person (#1194). An API token scoped
    // `identity:user:update` could otherwise set an administrator's and sign
    // in as them, which turns a stored secret into every permission that
    // person holds, the `identity:service-account:*` family included.
    caller.require_person()?;
    validate_password_value(new_password)?;

    let password = new_password.to_owned();
    let hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|error| AppError::Internal {
            source: anyhow::anyhow!("password hashing task failed: {error}"),
        })??;

    // The hash and the revoke in one transaction, the `UPDATE` first, so the
    // user's row is held until every token is revoked (ADR-0048, #756, #788).
    let mut transaction = state.pool.begin().await?;

    let updated = repo::set_password_hash(&mut *transaction, caller.tenant_id(), id, &hash).await?;

    if updated == 0 {
        return Err(AppError::not_found("User"));
    }

    // A password change revokes every refresh token: if the change was prompted
    // by a suspected compromise, leaving sessions renewable defeats the point.
    repo::revoke_all_for_user(&mut *transaction, id, RevokeReason::PasswordChanged).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id: caller.tenant_id(),
            event_type: "User.PasswordChanged",
            action: "UPDATE",
            object_type: ObjectType::User,
            object_id: id,
            actor_user_id: Some(caller.user_id()),
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            new_value: None,
        },
    )
    .await;

    Ok(())
}

// ---------------------------------------------------------------------------
// Roles and permissions
// ---------------------------------------------------------------------------

pub async fn list_roles(
    state: &AppState,
    caller: &Authenticated,
    query: &RoleQuery,
) -> Result<(Vec<Role>, PageMeta), AppError> {
    caller.require("identity:role:read")?;

    let tenant_id = caller.tenant_id();
    let pagination = query.pagination();
    let search = search_term(query.search.as_deref())?;

    let total = repo::count_roles(&state.pool, tenant_id, search).await?;
    let mut roles = repo::list_roles(
        &state.pool,
        tenant_id,
        search,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;
    staff(state, caller, &mut roles).await?;

    Ok((roles, pagination.meta(total.max(0) as u64)))
}

pub async fn get_role(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<Role, AppError> {
    caller.require("identity:role:read")?;

    let role = repo::find_role(&state.pool, caller.tenant_id(), id)
        .await?
        .ok_or_else(|| AppError::not_found("Role"))?;
    let mut roles = [role];
    staff(state, caller, &mut roles).await?;

    let [role] = roles;
    Ok(role)
}

/// Fills each role's `liveHolders` and `openTasks` ([#508], **D-91** (2)), for
/// a caller holding `workflow:task:reassign`, and leaves them out for anybody
/// else.
///
/// **The counts are the Roles screen's pointer to a role whose last holder has
/// left** while open tasks still need it. Nothing refuses the grant's removal,
/// its expiry, or the holder's deactivation that led there (D-89's refusals
/// are for a delete); the tasks stay open, and an administrator clears each
/// one with `POST /api/v1/workflow/tasks/{id}/reassign`. So the counts are
/// gated on that route's permission, the product owner's decision of
/// 2026-09-28: whoever can act on them may read them.
///
/// **Less is served, not a refusal.** The role itself is `identity:role:read`'s,
/// and a caller without `workflow:task:reassign` still reads it, without the
/// two fields ([`Authenticated::holds`]). A 403 would take the Roles screen
/// from a caller who may read it.
///
/// **Two statements for the whole page**, whatever its size: one count of each
/// kind, asked about every role on it.
///
/// [#508]: https://github.com/sujanto-gaws/kelir/issues/508
async fn staff(
    state: &AppState,
    caller: &Authenticated,
    roles: &mut [Role],
) -> Result<(), AppError> {
    if roles.is_empty() || !caller.holds(TASK_REASSIGN) {
        return Ok(());
    }

    let tenant_id = caller.tenant_id();
    let ids: Vec<Uuid> = roles.iter().map(|role| role.id).collect();

    let holders = repo::count_live_holders(
        &state.pool,
        tenant_id,
        &ids,
        &UserStatus::signing_in_db_values(),
    )
    .await?;
    let open = workflow_task::open_tasks_needing_roles(state, tenant_id, &ids).await?;

    with_staffing(roles, &holders, &open);

    Ok(())
}

/// The open tasks that keep `id` from being deleted (**D-89**, [#532]): the
/// list behind `delete_role`'s `ROLE_HAS_OPEN_TASKS`.
///
/// **`identity:role:delete` alone**, not `workflow:task:read` and not
/// `document:read`, although each row names a document by number and title.
/// That is the product owner's decision of 2026-09-26: this is the least that
/// explains one refused delete, and it is for whoever may make the delete.
///
/// **A soft-deleted role answers 404**, as `get_role` and `delete_role` do.
/// Tasks stranded on a role deleted before D-89 are Installation and Deployment
/// §9's query to find, and that query applies the live-namesake anti-join
/// (#533) this route has no need of: the role here is live, so no other live
/// role holds its code.
///
/// Read outside the delete's transaction and lock, so the list can differ from
/// the count a delete takes a moment later. It is a diagnostic.
///
/// [#532]: https://github.com/sujanto-gaws/kelir/issues/532
pub async fn list_open_tasks_of_role(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    pagination: &Pagination,
) -> Result<(Vec<OpenTaskNeedingRole>, PageMeta), AppError> {
    caller.require("identity:role:delete")?;

    let tenant_id = caller.tenant_id();
    repo::find_role(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Role"))?;

    let (tasks, total) = workflow_task::list_open_tasks_needing_role(
        state,
        tenant_id,
        id,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((tasks, pagination.meta(total.max(0) as u64)))
}

pub async fn list_permissions(
    state: &AppState,
    caller: &Authenticated,
) -> Result<Vec<Permission>, AppError> {
    caller.require("identity:role:read")?;

    Ok(repo::list_permissions(&state.pool).await?)
}

pub async fn create_role(
    state: &AppState,
    caller: &Authenticated,
    request: CreateRoleRequest,
) -> Result<Role, AppError> {
    caller.require("identity:role:create")?;
    // Before anything is written: a blank or over-long code or name would
    // otherwise be stored or reach `VARCHAR(64)`/`VARCHAR(200)` and answer 500
    // (#575), and a repeated id would reach
    // `uq_role_permissions_role_id_permission_id` inside the transaction (#469).
    validate_create_role(&request)?;

    let tenant_id = caller.tenant_id();
    let id = Uuid::now_v7();

    let mut transaction = state.pool.begin().await?;

    repo::insert_role(
        &mut *transaction,
        id,
        tenant_id,
        request.role_code.trim(),
        request.name.trim(),
        request.description.as_deref().and_then(non_blank),
        // Nothing a caller creates is a system role; `is_system` is what makes
        // a role undeletable, and a caller minting one could not undo it.
        false,
        Some(caller.user_id()),
    )
    .await
    .map_err(duplicate_role_to_conflict)?;

    repo::replace_role_permissions(&mut transaction, tenant_id, id, &request.permission_ids)
        .await?;

    // What was stored, not what was asked for (#1000): read in the
    // transaction, as `update_role` reads back (#787).
    let role = repo::find_role_in(&mut transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Role"))?;
    transaction.commit().await?;

    audit_role(
        state,
        caller,
        id,
        ("Role.Created", "CREATE"),
        None,
        Some(&role),
    )
    .await;

    Ok(role)
}

pub async fn update_role(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateRoleRequest,
) -> Result<Role, AppError> {
    caller.require("identity:role:update")?;
    // A present `name` is held to the create rules (#575); a repeated
    // permission id is refused as on create (#469).
    validate_update_role(&request)?;

    let tenant_id = caller.tenant_id();
    let mut transaction = state.pool.begin().await?;

    // Locked before it is read, so the "before" this edit audits is the row
    // its `UPDATE` changes: a second edit waits here for this one (#1000).
    if !repo::lock_role_for_edit(&mut *transaction, tenant_id, id).await? {
        return Err(AppError::not_found("Role"));
    }
    let before = repo::find_role_in(&mut transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Role"))?;

    let updated = repo::update_role_fields(
        &mut *transaction,
        tenant_id,
        id,
        request.name.as_deref().map(str::trim),
        request.description.as_deref().and_then(non_blank),
        Some(caller.user_id()),
    )
    .await?;

    if updated == 0 {
        return Err(AppError::not_found("Role"));
    }

    if let Some(permission_ids) = &request.permission_ids {
        repo::replace_role_permissions(&mut transaction, tenant_id, id, permission_ids).await?;
    }

    // Read back before the commit, while this transaction still holds the row:
    // a delete waiting on that lock would otherwise commit first and leave a
    // read after the commit with nothing, answering 404 for a change that
    // committed and was audited (#787).
    let role = repo::find_role_in(&mut transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Role"))?;

    transaction.commit().await?;

    // One row, named for what changed (product owner, 2026-11-16, #1000).
    let action = if before.permissions_differ(&role) {
        "PERMISSION_CHANGE"
    } else {
        "UPDATE"
    };
    audit_role(
        state,
        caller,
        id,
        ("Role.Updated", action),
        Some(&before),
        Some(&role),
    )
    .await;

    Ok(role)
}

pub async fn delete_role(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<(), AppError> {
    caller.require("identity:role:delete")?;

    let tenant_id = caller.tenant_id();
    let mut transaction = state.pool.begin().await?;

    let is_system = repo::lock_role_for_delete(&mut transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Role"))?;

    if is_system {
        return Err(AppError::conflict(
            "System roles cannot be deleted; a tenant would be left unable to grant permissions",
        ));
    }

    // The row the delete removes, read under its lock (#1000).
    let before = repo::find_role_in(&mut transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Role"))?;

    // **D-89** (#487): a role an open task still needs is not deleted. Deleting
    // it would leave the task open and holding its document, and either offered
    // to a role nobody holds (an unclaimed task) or with a decision refused as
    // `ASSIGNMENT_UNRESOLVED` (an edge `allowedBy` the role). A claimed task
    // offered to the role is its assignee's to decide, and is not counted
    // (#529), until a reassign to the role unclaims it (#512). The count says which tasks need a role.
    //
    // Counted under the row lock above, which a transition raising a task that
    // needs this role waits on, whether the task is offered to the role or its
    // edges name it (`workflow::service::assignment`'s `direct` and
    // `hold_deciding_roles`, both `FOR KEY SHARE`, #509). So that task cannot
    // arrive between this count and the delete (coding standard §2.5). A task
    // raised before the lock is counted; one raised after the commit finds the
    // role gone and is refused as `ASSIGNMENT_UNRESOLVED`.
    let open = workflow_task::open_tasks_needing_role(&mut transaction, tenant_id, id).await?;

    // Its own code (#532): a client offers the list of those tasks,
    // `GET /identity/roles/{id}/open-tasks`, on this refusal and no other.
    if let Some(refusal) = open_tasks_refusal(open) {
        return Err(AppError::conflict_with_code(ROLE_HAS_OPEN_TASKS, refusal));
    }

    // **D-91** (3) (#510): nor is a role a published workflow revision names,
    // which is D-89 applied to the revision that raises the *next* task. With
    // the role gone, every submission routed to that revision, and every
    // approval running on it that reaches a step naming the role, would be
    // refused as `ASSIGNMENT_UNRESOLVED` until somebody published another.
    // Asked only once no open task needs the role, so each refusal has one
    // reason and its own code.
    //
    // The other direction is the publish's (D-111, #572; JWSS §5.3): it
    // refuses a definition naming a role that is not live, and holds the roles
    // it names `FOR KEY SHARE` until it commits. The `FOR UPDATE` above
    // conflicts with that lock. A publish in flight makes this wait, and this
    // list then sees its revision `ACTIVE`; a publish arriving while this
    // holds the lock waits, and then finds the role gone.
    let definitions =
        workflow_definition::definitions_naming_role(&mut transaction, tenant_id, id).await?;

    if let Some(refusal) = published_definitions_refusal(&definitions) {
        return Err(AppError::conflict_with_code(
            ROLE_NAMED_BY_PUBLISHED_DEFINITION,
            refusal,
        ));
    }

    repo::soft_delete_role(&mut *transaction, tenant_id, id, Some(caller.user_id())).await?;

    transaction.commit().await?;

    audit_role(
        state,
        caller,
        id,
        ("Role.Deleted", "DELETE"),
        Some(&before),
        None,
    )
    .await;

    Ok(())
}

/// Permission grants are the changes most worth being able to reconstruct
/// later (SRS FR-AUD-002). Each half is [`Role::audit_value`] of a stored row,
/// never the request, so it holds the full set of permissions (#1000).
async fn audit_role(
    state: &AppState,
    caller: &Authenticated,
    role_id: Uuid,
    (event_type, action): (&str, &str),
    before: Option<&Role>,
    after: Option<&Role>,
) {
    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id: caller.tenant_id(),
            event_type,
            action,
            object_type: ObjectType::Role,
            object_id: role_id,
            actor_user_id: Some(caller.user_id()),
            ip_address: caller.ip_address(),
            reason: None,
            old_value: before.map(Role::audit_value),
            new_value: after.map(Role::audit_value),
        },
    )
    .await;
}

/// A unique-violation on users is a duplicate username or email, which is the
/// caller's problem to fix — not an internal error.
pub(super) fn duplicate_user_to_conflict(error: sqlx::Error) -> AppError {
    if is_unique_violation(&error) {
        AppError::conflict("That username or email address is already in use")
    } else {
        AppError::from(error)
    }
}

fn duplicate_role_to_conflict(error: sqlx::Error) -> AppError {
    if is_unique_violation(&error) {
        AppError::conflict("That role code is already in use")
    } else {
        AppError::from(error)
    }
}

/// Refuses a department or role reference that names nothing live in this
/// tenant, and holds what it found until the user's transaction ends.
///
/// **The edge decision D-8 left to identity** — FR-IDM-008 is re-scoped to
/// exactly this, the user-to-department assignment, while the department entity
/// itself belongs to the organization module (#28). The roles are the same
/// edge's other half ([#996]).
///
/// Checked here rather than left to the foreign keys, because a key answers
/// with a 500 that names a constraint, and because a key does not read
/// `deleted_at`: a soft-deleted department or role satisfies it. Each read is
/// `FOR KEY SHARE`, in the transaction that writes the user, and the reads come
/// before the write ([#911]). A department or role delete takes `FOR UPDATE`
/// first, which conflicts with that lock. So a delete that locked first makes
/// the read wait and then not find the row, and the request is refused with a
/// 422; a delete that arrives second waits until the user commits. Before
/// #911 the department was read on the pool with no lock, and a delete that
/// landed between the read and the write left the user committed, with a 201,
/// in a deleted department, which the key let through.
///
/// **The order of locks, and why it closes no cycle** ([#911] criterion 7).
/// A user's write takes, in this order: the user's row `FOR NO KEY UPDATE`
/// (an edit's, `lock_user_for_edit`; a create's row is new and nobody else's),
/// then the department `FOR KEY SHARE`, then the roles `FOR KEY SHARE`, in id
/// order, then writes `users` and `user_roles`, whose foreign keys ask for the
/// same key-share locks it already holds. Against it:
///
/// - `organization::department_service::delete_department` takes the
///   department `FOR UPDATE` (`lock_for_delete`), then counts its dependents
///   with plain reads, which wait on no row lock, then soft-deletes the row it
///   holds.
/// - `delete_role` takes the role `FOR UPDATE` (`lock_role_for_delete`), then
///   counts open tasks and published definitions with plain reads, then
///   soft-deletes the row it holds.
///
/// Each delete holds one row lock and, once it has it, waits on nothing; the
/// only wait between a delete and a user's write is one of them on the
/// other's department or role row. A wait-for graph with one edge between two
/// transactions has no cycle. Two user writes conflict only on one user's
/// row, taken first, so they queue there; their key-share locks do not
/// conflict with each other.
///
/// **What a change to a delete must keep.** Since [#902],
/// `delete_department` also refuses over live grants and open tasks scoped to
/// the department, counted in the same `dependents` read, whose plain reads
/// join `users` and `roles`. Its order stays department → dependents, and what
/// it reads after the department lock must stay plain reads, or locks that
/// conflict with nothing a user's write holds: no lock on a `users` row (an
/// edit holds it `FOR NO KEY UPDATE` while it waits on the department), and
/// no `FOR UPDATE` or `FOR NO KEY UPDATE` on a `roles` row (a user's write
/// holds it `FOR KEY SHARE` after the department, and so would wait on the
/// delete while the delete waited on it). The same holds for `delete_role`.
/// `tests/identity_users.rs`'s
/// `a_department_delete_and_a_user_edit_with_roles_never_deadlock` holds the
/// two together, in both orders.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
/// [#996]: https://github.com/sujanto-gaws/kelir/issues/996
pub(super) async fn check_references(
    transaction: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    department_id: Option<Uuid>,
    role_ids: Option<&[Uuid]>,
) -> Result<(), AppError> {
    let department_live = match department_id {
        Some(id) => department_repo::lock_live_department(&mut *transaction, tenant_id, id).await?,
        None => true,
    };

    let live_role_ids = match role_ids {
        Some(ids) if !ids.is_empty() => {
            repo::lock_live_roles(&mut *transaction, tenant_id, ids).await?
        }
        _ => Vec::new(),
    };

    check_user_references(department_live, role_ids, &live_role_ids)
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

// ---------------------------------------------------------------------------
// Tenant provisioning (FR-ORG-001, decision D-18)
// ---------------------------------------------------------------------------

/// The `role_code` every tenant's own administrator role carries.
///
/// The same code the system tenant's seeded role uses (`0002_identity.sql`),
/// which is not a collision: `uq_roles_tenant_id_role_code` is per tenant, so
/// each tenant has its own `ROLE-ADMIN` and they are different rows. That is
/// the whole content of "roles are tenant-scoped" (**D-18**) expressed in one
/// identifier.
pub const TENANT_ADMIN_ROLE_CODE: &str = "ROLE-ADMIN";

/// The first administrator of a tenant being created.
///
/// Borrowed rather than owned, and deliberately not the organization module's
/// request DTO: identity owns what a username, an email and a password are, and
/// a shared DTO would let the two modules' vocabularies drift.
pub struct FirstAdministrator<'a> {
    pub username: &'a str,
    pub email: &'a str,
    pub display_name: &'a str,
    pub password: &'a str,
}

/// What provisioning created, for the caller's audit record.
#[derive(Debug, Clone, Copy)]
pub struct ProvisionedIdentity {
    pub role_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
}

/// Gives a brand-new tenant the identity rows that make it signable-into: its
/// own `ROLE-ADMIN`, the catalogue permissions that role holds, and the first
/// user holding it.
///
/// **This function checks no permission, and that is not an omission.** It runs
/// inside the caller's transaction, and the caller — `organization::service` —
/// has already required `organization:tenant:manage` *and* that the request
/// came from the deployment's default tenant. Repeating the check here would
/// check the wrong thing: the permission that governs this work is about
/// tenants, which identity knows nothing about. Nothing else may call it.
///
/// `withheld_permission_prefixes` is the one policy the caller supplies,
/// because it is the caller's: a tenant's own administrator holds every
/// permission in the catalogue *except* the families **D-18** withholds — the
/// one that administers tenants and, since 2026-09-25 (#551), the one that
/// shows where secrets are kept. Identity has no opinion on which families
/// those are.
///
/// Password hashing runs on the blocking pool, so a transaction is held open
/// across an `await` on another thread for the ~100 ms Argon2id takes. That is
/// deliberate: the alternative is hashing before the transaction and leaving a
/// tenant with no administrator when the insert then fails, which is the state
/// this whole function exists to prevent.
pub async fn provision_tenant_identity(
    transaction: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    administrator: FirstAdministrator<'_>,
    withheld_permission_prefixes: &[&str],
) -> Result<ProvisionedIdentity, AppError> {
    validate_first_administrator(&administrator)?;

    let password = administrator.password.to_owned();
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|error| AppError::Internal {
            source: anyhow::anyhow!("password hashing task failed: {error}"),
        })??;

    let role_id = Uuid::now_v7();

    repo::insert_role(
        &mut *transaction,
        role_id,
        tenant_id,
        TENANT_ADMIN_ROLE_CODE,
        "Administrator",
        Some("Full access within this tenant"),
        // Undeletable, for the reason `delete_role`'s refusal already gives: a
        // tenant without it cannot grant permissions to anybody.
        true,
        None,
    )
    .await?;

    let permission_ids =
        repo::permission_ids_excluding_prefixes(&mut *transaction, withheld_permission_prefixes)
            .await?;

    repo::replace_role_permissions(&mut *transaction, tenant_id, role_id, &permission_ids).await?;

    let user_id = Uuid::now_v7();

    repo::insert_user(
        &mut *transaction,
        user_id,
        tenant_id,
        administrator.username.trim(),
        administrator.email.trim(),
        &password_hash,
        administrator.display_name.trim(),
        None,
        // The password was chosen by whoever created the tenant and handed over
        // out of band, exactly like the bootstrap administrator's. It is a way
        // in, not a credential to keep.
        true,
        None,
    )
    .await
    .map_err(duplicate_user_to_conflict)?;

    repo::replace_user_roles(&mut *transaction, tenant_id, user_id, &[role_id]).await?;

    Ok(ProvisionedIdentity { role_id, user_id })
}

/// The same rules `validate_create_user` applies, reported against the paths
/// this request actually has.
///
/// A caller posting to the tenant endpoint sends `administrator.username`, so a
/// detail whose `path` is `username` would name a field their form does not
/// have and the message would never be shown (#67 is the same failure one layer
/// up: a correct per-field message against a field the form cannot highlight).
fn validate_first_administrator(administrator: &FirstAdministrator<'_>) -> Result<(), AppError> {
    let request = CreateUserRequest {
        username: administrator.username.to_owned(),
        email: administrator.email.to_owned(),
        password: administrator.password.to_owned(),
        display_name: administrator.display_name.to_owned(),
        department_id: None,
        role_ids: vec![],
    };

    validate_create_user(&request).map_err(|error| match error {
        AppError::Validation { details } => AppError::validation(
            details
                .into_iter()
                .map(|detail| {
                    ValidationDetail::new(
                        format!("administrator.{}", detail.path),
                        detail.rule,
                        detail.code,
                        detail.message,
                    )
                })
                .collect(),
        ),
        other => other,
    })
}
