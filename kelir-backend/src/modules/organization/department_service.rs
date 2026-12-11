//! Department use cases (FR-ORG-002).
//!
//! **The cycle guard is the part worth reading.** `parent_department_id` is a
//! self-reference, so the database can express *points at a department* and
//! cannot express *and not at one of its own descendants*. [`refuse_cycle`] is
//! that stop, and it is written against three lessons this project already
//! paid for on `mdm_facilities`:
//!
//! - **#133** — the check and the write it guards are one transaction, under a
//!   lock. On the pool it was a read whose answer expired before the write.
//! - **#134** — a path the walk could not finish is *refused*, not assumed
//!   safe. A prefix is not evidence of absence, and treating it as one is the
//!   depth bound creating the corruption it was there to survive.
//! - **#137** — a reference resolved before the transaction is re-read inside
//!   it, because a delete can land in between.

use serde_json::json;
use sqlx::PgExecutor;
use uuid::Uuid;

use super::department::{
    validate_create, validate_update, CreateDepartmentRequest, Department, DepartmentStatus,
    UpdateDepartmentRequest, MAX_DEPARTMENT_DEPTH,
};
use super::department_repository::{self as repo, DepartmentFields, NewDepartment};
use super::{DEPARTMENT_MANAGE, DEPARTMENT_READ};
use crate::error::{AppError, ValidationDetail};
use crate::middleware::auth::Authenticated;
use crate::modules::audit::{self, domain::ObjectType, AuditEntry, ChangeSet};
use crate::response::{PageMeta, Pagination};
use crate::state::AppState;
use crate::utils::text::non_blank;

pub async fn list_departments(
    state: &AppState,
    caller: &Authenticated,
    pagination: &Pagination,
) -> Result<(Vec<Department>, PageMeta), AppError> {
    caller.require(DEPARTMENT_READ)?;

    let tenant_id = caller.tenant_id();
    let total = repo::count_departments(&state.pool, tenant_id).await?;
    let departments = repo::list_departments(
        &state.pool,
        tenant_id,
        pagination.limit(),
        pagination.offset(),
    )
    .await?;

    Ok((departments, pagination.meta(total.max(0) as u64)))
}

pub async fn get_department(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<Department, AppError> {
    caller.require(DEPARTMENT_READ)?;

    repo::find_department(&state.pool, caller.tenant_id(), id)
        .await?
        .ok_or_else(|| AppError::not_found("Department"))
}

pub async fn create_department(
    state: &AppState,
    caller: &Authenticated,
    request: CreateDepartmentRequest,
) -> Result<Department, AppError> {
    caller.require(DEPARTMENT_MANAGE)?;
    validate_create(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    // Both references resolve on the pool, before the transaction opens, so
    // this call holds one connection at a time (coding standard §2.5, #118).
    let parent = resolve_parent(state, tenant_id, request.parent_department_id.as_deref()).await?;
    let manager = resolve_manager(state, tenant_id, request.manager_party_id.as_deref()).await?;

    let id = Uuid::now_v7();

    let mut transaction = state.pool.begin().await?;

    // A create cannot close a loop — nothing points at a department that does
    // not exist yet — so the hierarchy lock is taken only to re-read the
    // parent, which is #137's lesson: resolving it above answered "is there
    // such a department" a moment ago, and a delete landing in between would
    // leave this row under a department that no longer exists.
    if let Some(parent_id) = parent {
        repo::lock_department_hierarchy(&mut transaction, tenant_id).await?;

        if !repo::department_is_live(&mut *transaction, tenant_id, parent_id).await? {
            return Err(parent_no_longer_there());
        }
    }

    repo::insert_department(
        &mut *transaction,
        &NewDepartment {
            id,
            tenant_id,
            department_code: request.department_id.trim(),
            name: request.name.trim(),
            parent_department_id: parent,
            manager_party_id: manager,
            status: request.status.unwrap_or(DepartmentStatus::Active).as_db(),
            created_by: actor,
        },
    )
    .await
    .map_err(duplicate_to_conflict)?;

    // Read back before the record is written (#135): the code is trimmed on the
    // way in, and the references are stored against the codes the resolver
    // found. Read before the commit, too (#1061).
    let created = load(&mut *transaction, tenant_id, id).await?;

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Department.Created",
            action: "CREATE",
            object_type: ObjectType::Department,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: None,
            new_value: Some(json!({
                "departmentId": created.department_code,
                "name": created.name,
                "parentDepartmentId": created.parent_department_id,
                "managerPartyId": created.manager_party_id,
                "status": created.status,
            })),
        },
    )
    .await;

    Ok(created)
}

pub async fn update_department(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
    request: UpdateDepartmentRequest,
) -> Result<Department, AppError> {
    caller.require(DEPARTMENT_MANAGE)?;
    validate_update(&request)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let before = repo::find_department(&state.pool, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Department"))?;

    // Both references resolve on the pool, before the transaction opens (#118).
    let parent = match &request.parent_department_id {
        None => None,
        Some(None) => Some(None),
        Some(Some(code)) => Some(resolve_parent(state, tenant_id, Some(code)).await?),
    };

    let manager = match &request.manager_party_id {
        None => None,
        Some(None) => Some(None),
        Some(Some(code)) => Some(resolve_manager(state, tenant_id, Some(code)).await?),
    };

    // The cycle check and the write it guards, in one transaction (#133).
    let mut transaction = state.pool.begin().await?;

    if let Some(Some(parent_id)) = parent {
        repo::lock_department_hierarchy(&mut transaction, tenant_id).await?;

        // Re-read under the lock, for the same reason a create does (#137).
        if !repo::department_is_live(&mut *transaction, tenant_id, parent_id).await? {
            return Err(parent_no_longer_there());
        }

        if parent_id == id {
            return Err(AppError::validation(vec![ValidationDetail::new(
                "parentDepartmentId",
                "consistency",
                "CYCLE",
                "A department cannot be its own parent",
            )]));
        }

        refuse_cycle(&mut *transaction, tenant_id, id, parent_id).await?;
    }

    let affected = repo::update_department(
        &mut *transaction,
        tenant_id,
        id,
        &DepartmentFields {
            name: request.name.as_deref().map(str::trim),
            parent_department_id: parent,
            manager_party_id: manager,
            status: request.status.map(DepartmentStatus::as_db),
        },
        actor,
    )
    .await?;

    if affected == 0 {
        return Err(AppError::not_found("Department"));
    }

    // Read back before the commit, while this transaction still holds the row:
    // a delete waiting on that lock would otherwise commit first and leave a
    // read after the commit with nothing, answering 500 for a change that
    // committed, with no audit row (#787).
    let after = load(&mut *transaction, tenant_id, id).await?;

    transaction.commit().await?;

    // What changed, not what was requested (#135).
    let mut changes = ChangeSet::new();
    changes.field("name", &before.name, &after.name);
    changes.field(
        "parentDepartmentId",
        &before.parent_department_id,
        &after.parent_department_id,
    );
    changes.field(
        "managerPartyId",
        &before.manager_party_id,
        &after.manager_party_id,
    );
    changes.field("status", &before.status, &after.status);

    let (old_value, new_value) = changes.halves();

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Department.Updated",
            action: "UPDATE",
            object_type: ObjectType::Department,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(old_value),
            new_value: Some(new_value),
        },
    )
    .await;

    Ok(after)
}

/// Retires a department, refusing while something still names it.
///
/// **Refusals, in order, each a 409 `CONFLICT`.** First live sub-departments,
/// users and employee profiles (#28); then live department-scoped role grants
/// and open tasks (#902). Each message counts what it found. A published
/// workflow revision or a document naming the department does not refuse it.
///
/// **The lock order, and why it closes no cycle with a user's write** ([#902]
/// criterion 8, against [#911]'s `identity::service::check_references`). This
/// takes the department `FOR UPDATE` (`lock_for_delete`) and then reads only:
/// `find_department` and `dependents` are plain `SELECT`s, which wait on no row
/// lock, even where `dependents` joins `users` and `roles` to tell a live grant
/// from a dead one. The only write after the lock is `soft_delete` of the
/// department row it already holds. So once it holds the department it takes
/// **no lock on a `users` row** (a user's edit holds its row `FOR NO KEY
/// UPDATE` while it waits on the department) and **no `FOR UPDATE` or `FOR NO
/// KEY UPDATE` on a `roles` row** (a user's write holds its roles `FOR KEY
/// SHARE` after the department). It waits on nothing once it has its one lock,
/// so between it and any writer the wait-for graph has at most one edge, on the
/// department row, and no cycle. A change that adds a lock after
/// `lock_for_delete` must keep this.
///
/// **What each writer naming the department takes**, so a delete and a writer
/// do not interleave (#902 criterion 7): a grant insert (`user_roles`) and a
/// task creation (`workflow_tasks`) take `FOR KEY SHARE` on the department
/// through their foreign key checks; a user's write and a draft's requested
/// department take it explicitly before writing (#911, #906); a workflow
/// publish takes it for each department its definition names (#764). Each
/// conflicts with `FOR UPDATE`: a writer that locked first commits before the
/// delete counts, and is counted; one that arrives later waits, and then finds
/// the department deleted (the engine resolves only a live department, #763).
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
/// [#911]: https://github.com/sujanto-gaws/kelir/issues/911
pub async fn delete_department(
    state: &AppState,
    caller: &Authenticated,
    id: Uuid,
) -> Result<(), AppError> {
    caller.require(DEPARTMENT_MANAGE)?;

    let tenant_id = caller.tenant_id();
    let actor = Some(caller.user_id());

    let mut transaction = state.pool.begin().await?;

    // **The row is locked before anything is counted** (**D-142**, #764). A
    // workflow publish holds each department its definition names `FOR KEY
    // SHARE` until it commits, and this `FOR UPDATE` conflicts with that. A
    // publish in flight makes this wait, and the delete then goes on: no
    // delete is refused over a revision naming the department, and #902's
    // ruling left that so. A publish arriving while this holds the lock waits,
    // and then finds the department gone and is refused as
    // `DEPARTMENT_NOT_LIVE`. A draft naming the department as its requested
    // department holds it `FOR KEY SHARE` the same way (#906).
    if !repo::lock_for_delete(&mut transaction, tenant_id, id).await? {
        return Err(AppError::not_found("Department"));
    }

    let before = repo::find_department(&mut *transaction, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("Department"))?;

    // Refused rather than cascaded, and refused with a count of each kind of
    // thing that would be stranded. `ON DELETE RESTRICT` would refuse too, as a
    // 500 saying "foreign key violation" — which tells an administrator nothing
    // about what to move first.
    let dependents = repo::dependents(&mut *transaction, tenant_id, id).await?;

    if dependents.any_placed() {
        return Err(AppError::conflict(format!(
            "`{}` still has {} sub-department(s), {} user(s) and {} employee \
             profile(s) pointing at it; move or reassign them first, or set the \
             department to INACTIVE, which stops it being chosen",
            before.department_code,
            dependents.children,
            dependents.users,
            dependents.employee_profiles
        )));
    }

    // **A grant or an open task naming it is refused the same way** (#902,
    // the product owner's ruling of 2026-12-09): a 409, as for users, checked
    // after the references above so their message comes first. Left behind, a
    // grant would hold a role in a department no read returns, and an open
    // task would be offered within one. See `repo::dependents` for what
    // counts, and this function's documentation for the lock order.
    if dependents.any_working() {
        return Err(AppError::conflict(format!(
            "`{}` still has {} live department-scoped role grant(s) and {} \
             open task(s) naming it; revoke the grants or move them to another \
             department, and decide or reassign the tasks, first",
            before.department_code, dependents.role_grants, dependents.open_tasks
        )));
    }

    if repo::soft_delete(&mut *transaction, tenant_id, id, actor).await? == 0 {
        return Err(AppError::not_found("Department"));
    }

    transaction.commit().await?;

    audit::record_or_warn(
        &state.pool,
        AuditEntry {
            tenant_id,
            event_type: "Department.Deleted",
            action: "DELETE",
            object_type: ObjectType::Department,
            object_id: id,
            actor_user_id: actor,
            ip_address: caller.ip_address(),
            reason: None,
            old_value: Some(json!({
                "departmentId": before.department_code,
                "name": before.name,
                "status": before.status,
            })),
            new_value: None,
        },
    )
    .await;

    Ok(())
}

/// Refuses a move that would make `id` its own ancestor.
///
/// Walking up from the proposed parent is the check: if `id` is on that path,
/// then making `parent` the parent of `id` closes a loop. It needs a test more
/// than most rules here do, because the failure is not a wrong answer — a cycle
/// in storage makes any traversal loop until something times out.
///
/// **Runs inside the caller's transaction, under
/// [`repo::lock_department_hierarchy`]** (#133), and **a path it could not walk
/// to the end is refused rather than assumed safe** (#134). The caller is told
/// the depth is the reason, because "no" without one is indistinguishable from
/// a defect.
async fn refuse_cycle(
    executor: impl sqlx::PgExecutor<'_>,
    tenant_id: Uuid,
    id: Uuid,
    parent: Uuid,
) -> Result<(), AppError> {
    let ancestry =
        repo::department_ancestors(executor, tenant_id, parent, MAX_DEPARTMENT_DEPTH).await?;

    if ancestry.ids.contains(&id) {
        return Err(AppError::validation(vec![ValidationDetail::new(
            "parentDepartmentId",
            "consistency",
            "CYCLE",
            "That department is under this one; moving it there would close a loop",
        )]));
    }

    if ancestry.truncated {
        return Err(AppError::validation(vec![ValidationDetail::new(
            "parentDepartmentId",
            "consistency",
            "TOO_DEEP",
            format!(
                "That department sits more than {MAX_DEPARTMENT_DEPTH} levels deep, so this \
                 move cannot be checked for a loop. Move it nearer the root first"
            ),
        )]));
    }

    Ok(())
}

/// The parent named by the request went away between resolving it and writing.
///
/// The same 422 `resolve_parent` gives, deliberately: from the caller's side
/// nothing distinguishes a parent that never existed from one deleted while
/// their request was in flight.
fn parent_no_longer_there() -> AppError {
    AppError::validation(vec![ValidationDetail::new(
        "parentDepartmentId",
        "exists",
        "NOT_FOUND",
        "No department with that departmentId",
    )])
}

/// The surrogate id behind a `parentDepartmentId`, or a 422 naming the field.
async fn resolve_parent(
    state: &AppState,
    tenant_id: Uuid,
    code: Option<&str>,
) -> Result<Option<Uuid>, AppError> {
    let Some(code) = code.and_then(non_blank) else {
        return Ok(None);
    };

    match repo::find_department_id_by_code(&state.pool, tenant_id, code).await? {
        Some(id) => Ok(Some(id)),
        None => Err(parent_no_longer_there()),
    }
}

/// The surrogate id behind a `managerPartyId`, or a 422 naming the field.
async fn resolve_manager(
    state: &AppState,
    tenant_id: Uuid,
    code: Option<&str>,
) -> Result<Option<Uuid>, AppError> {
    let Some(code) = code.and_then(non_blank) else {
        return Ok(None);
    };

    match repo::find_party_id_by_code(&state.pool, tenant_id, code).await? {
        Some(id) => Ok(Some(id)),
        None => Err(AppError::validation(vec![ValidationDetail::new(
            "managerPartyId",
            "exists",
            "NOT_FOUND",
            "No party with that partyId",
        )])),
    }
}

fn duplicate_to_conflict(error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            AppError::conflict("a department with this departmentId already exists")
        }
        _ => error.into(),
    }
}

async fn load<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Department, AppError> {
    repo::find_department(executor, tenant_id, id)
        .await?
        .ok_or_else(|| AppError::Internal {
            source: anyhow::anyhow!("department {id} vanished after it was written"),
        })
}
