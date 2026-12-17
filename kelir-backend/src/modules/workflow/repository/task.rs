//! Queries for `workflow_tasks`, its history, and the decisions recorded
//! against it (§7.6, §7.7, §7.8).

use std::collections::HashMap;

use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use crate::modules::workflow::domain::{
    DecisionAction, OpenTaskNeedingRole, TaskStatus, TransitionAction, WorkflowTask,
};
use crate::modules::workflow::service::assignment::ResolvedAssignment;

/// The columns a transition writes when it generates a task.
///
/// `assignee_user_id` and `candidate_role_id` are both here and **at most one of
/// them is ever `Some`** — [`super::super::service::assignment`] is what makes
/// that true, and [`crate::modules::workflow::domain::task`] says why it matters
/// to the person looking at the inbox.
pub struct NewTask<'a> {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub task_ref: &'a str,
    pub workflow_instance_id: Uuid,
    pub document_id: Uuid,
    pub task_definition_key: &'a str,
    pub task_name: &'a str,
    pub task_type: &'a str,
    pub priority: &'a str,
    pub assignee_user_id: Option<Uuid>,
    pub candidate_role_id: Option<Uuid>,
    pub candidate_department_id: Option<Uuid>,
    /// Whose authority the assignee is exercising, when a delegation window put
    /// the task in their hands rather than the delegator's
    /// ([#184](https://github.com/sujanto-gaws/kelir/issues/184) AC2).
    ///
    /// Written by the same statement that writes the assignee, from the same
    /// [`ResolvedAssignment`][r]: a task that says who it is for and does not
    /// say why them is a task whose decision cannot record both parties.
    ///
    /// [r]: super::super::service::assignment::ResolvedAssignment
    pub delegated_from_user_id: Option<Uuid>,
    /// The declared window, in seconds, or `None` for a task with no deadline
    /// (FR-WF-011, [#185](https://github.com/sujanto-gaws/kelir/issues/185)).
    ///
    /// **A duration rather than an instant**, because the statement below is
    /// what turns it into one. [`TaskSpec::due_in_seconds`][d] carries the
    /// reason in full: the stamp and every later *is this overdue* comparison
    /// have to come from one clock, and the database's is the only one they can
    /// share.
    ///
    /// [d]: super::super::domain::graph::TaskSpec::due_in_seconds
    pub due_in_seconds: Option<f64>,
    pub created_by: Option<Uuid>,
}

/// A task as the engine reads it under a lock.
pub struct LockedTask {
    pub id: Uuid,
    pub workflow_instance_id: Uuid,
    pub document_id: Uuid,
    pub status: TaskStatus,
    pub assignee_user_id: Option<Uuid>,
    pub candidate_role_id: Option<Uuid>,
    /// The department the assignment resolved to, when the rule was a
    /// `DEPARTMENT_ROLE`. Read under the lock because the authorization that
    /// follows depends on it (#225) — a locked row missing a field the check
    /// needs is a check made against the pool.
    pub candidate_department_id: Option<Uuid>,
    /// Whose authority this task's holder is exercising, if anybody's.
    ///
    /// Read under the lock because both things that follow depend on it: the
    /// `allowedBy` check measures the actor against this person as well as
    /// themselves, and the history row records the pair
    /// ([#184](https://github.com/sujanto-gaws/kelir/issues/184) AC4, AC5).
    pub delegated_from_user_id: Option<Uuid>,
    /// Whether a decision closed the task: `workflow_tasks.action` is set.
    ///
    /// Read under the lock for `refuse_unless_open`'s message
    /// ([#773](https://github.com/sujanto-gaws/kelir/issues/773)). A decision
    /// closes a task `COMPLETED` with its action, and a resubmit closes the
    /// owner's correction task `COMPLETED` with none ([`close_for_resubmit`]),
    /// so the status alone cannot say which happened.
    pub decided: bool,
}

pub async fn insert_task(
    transaction: &mut sqlx::PgTransaction<'_>,
    task: &NewTask<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO workflow_tasks
            (id, tenant_id, task_ref, workflow_instance_id, document_id,
             task_definition_key, task_name, task_type, status, priority,
             assignee_user_id, candidate_role_id, candidate_department_id,
             delegated_from_user_id, due_at, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8,
                -- A task with a named assignee is `ASSIGNED` from the moment it
                -- exists; one offered to a role is `CREATED` until somebody
                -- claims it. The two statuses are what the inbox's `MINE` and
                -- `ROLE` are derived from, so deriving them here from the
                -- assignment keeps one answer rather than two.
                --
                -- **A delegated task is `ASSIGNED`, not `DELEGATED`** (#184).
                -- `DELEGATED` is in §7.6's `CHECK` and outside
                -- `uq_workflow_tasks_open_per_instance` and outside the inbox's
                -- open filter, so writing it would leave a running process with
                -- no open task and hide the work from the person just given it.
                -- Who holds the task is the assignee; the status says where the
                -- work has got to.
                CASE WHEN $10::uuid IS NULL THEN 'CREATED' ELSE 'ASSIGNED' END,
                $9, $10, $11, $12, $13,
                -- **The deadline is stamped here, from the database's clock,
                -- and never read from the definition again** (#185 AC2, AC4).
                -- Computing it on read would let a task's deadline move because
                -- somebody published a new revision afterwards, which is a
                -- deadline nobody agreed to; computing it from the application's
                -- clock would put the stamp and the later overdue comparison on
                -- two clocks that drift.
                CASE WHEN $14::double precision IS NULL THEN NULL
                     ELSE now() + make_interval(secs => $14) END,
                $15)
        "#,
        task.id,
        task.tenant_id,
        task.task_ref,
        task.workflow_instance_id,
        task.document_id,
        task.task_definition_key,
        task.task_name,
        task.task_type,
        task.priority,
        task.assignee_user_id,
        task.candidate_role_id,
        task.candidate_department_id,
        task.delegated_from_user_id,
        task.due_in_seconds,
        task.created_by,
    )
    .execute(&mut **transaction)
    .await?;

    Ok(())
}

/// The open task of an instance, held for the rest of the transaction.
///
/// **Taken after the instance, never before it** — see
/// [`super::instance::lock_instance`], which says what the task paths lock and
/// in what order. Its caller is a resubmit, which holds the instance, the
/// document and its type when it takes this
/// ([#667](https://github.com/sujanto-gaws/kelir/issues/667)).
pub async fn lock_open_task_of_instance(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    instance_id: Uuid,
) -> Result<Option<LockedTask>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT id, workflow_instance_id, document_id, status,
               assignee_user_id, candidate_role_id, candidate_department_id,
               delegated_from_user_id, action IS NOT NULL AS "decided!"
        FROM workflow_tasks
        WHERE tenant_id = $1 AND workflow_instance_id = $2 AND deleted_at IS NULL
          AND status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')
        FOR UPDATE
        "#,
        tenant_id,
        instance_id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(row.map(|row| LockedTask {
        id: row.id,
        workflow_instance_id: row.workflow_instance_id,
        document_id: row.document_id,
        status: TaskStatus::from_db(&row.status),
        assignee_user_id: row.assignee_user_id,
        candidate_role_id: row.candidate_role_id,
        candidate_department_id: row.candidate_department_id,
        delegated_from_user_id: row.delegated_from_user_id,
        decided: row.decided,
    }))
}

/// One task, held for the rest of the transaction.
///
/// **Taken after the task's instance, never before it or instead of it**
/// ([#619]). Every service path that locks a task goes on to write a
/// `workflow_task_history` row, whose foreign key takes `FOR KEY SHARE` on the
/// instance; a caller that had not locked the instance first would take it
/// there, after the task, and deadlock with a decision. See
/// [`super::instance::lock_instance`].
///
/// [#619]: https://github.com/sujanto-gaws/kelir/issues/619
pub async fn lock_task(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<LockedTask>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT id, workflow_instance_id, document_id, status,
               assignee_user_id, candidate_role_id, candidate_department_id,
               delegated_from_user_id, action IS NOT NULL AS "decided!"
        FROM workflow_tasks
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
        FOR UPDATE
        "#,
        tenant_id,
        id
    )
    .fetch_optional(&mut **transaction)
    .await?;

    Ok(row.map(|row| LockedTask {
        id: row.id,
        workflow_instance_id: row.workflow_instance_id,
        document_id: row.document_id,
        status: TaskStatus::from_db(&row.status),
        assignee_user_id: row.assignee_user_id,
        candidate_role_id: row.candidate_role_id,
        candidate_department_id: row.candidate_department_id,
        delegated_from_user_id: row.delegated_from_user_id,
        decided: row.decided,
    }))
}

/// Claims an unassigned task, **conditionally on it still being unassigned**
/// ([#176](https://github.com/sujanto-gaws/kelir/issues/176) AC3).
///
/// One statement. Two users claiming simultaneously produce one update of one
/// row and one update of none — there is no window between a read and a write
/// for the second to fall into, because there is no read.
pub async fn claim(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
    claimant: Uuid,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_tasks SET
            assignee_user_id = $3,
            status           = 'ASSIGNED',
            updated_by       = $3,
            updated_at       = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
          AND assignee_user_id IS NULL AND status = 'CREATED'
        "#,
        tenant_id,
        id,
        claimant,
    )
    .execute(&mut **transaction)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Completes a task, **conditionally on it still being open**
/// ([#177](https://github.com/sujanto-gaws/kelir/issues/177) AC2).
///
/// The predicate is the whole guard: a task already decided produces zero rows,
/// and the service turns that into a 409 naming the status rather than a silent
/// second decision.
///
/// `comment` is the reason given with the decision (FR-TASK-006,
/// [#182](https://github.com/sujanto-gaws/kelir/issues/182)), already trimmed
/// and bounded by `domain::task::normalize_comment`. It is written **in the
/// statement that completes the task** rather than in an update beside it, for
/// the reason this module keeps everywhere: a task recorded as decided with the
/// reason still in flight is a task whose reason can be lost by a failure
/// between two writes.
pub async fn complete(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
    action: DecisionAction,
    comment: Option<&str>,
    actor: Uuid,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_tasks SET
            status       = 'COMPLETED',
            action       = $3,
            comment      = $4,
            completed_by = $5,
            completed_at = now(),
            -- A decision taken by a role holder who never claimed the task
            -- records them as the assignee, so the row says who did it rather
            -- than leaving an open question beside a completed task.
            assignee_user_id = COALESCE(assignee_user_id, $5),
            updated_by   = $5,
            updated_at   = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
          AND status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')
        "#,
        tenant_id,
        id,
        action.as_db(),
        comment,
        actor,
    )
    .execute(&mut **transaction)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Closes a task with no decision, because a resubmit moved its instance out
/// of the task's state ([#667], **D-113** A).
///
/// **`COMPLETED`, and `action` stays `NULL`.** Nothing was decided, so there
/// is no verb to record here and no `approval_decisions` row beside it, and
/// §7.6's `CHECK` on `action` has no `RESUBMIT` to give it. The verb is on
/// the task's history row and on the instance's `workflow_history` row, which
/// is where a transition's verb is kept.
///
/// **Only the status and the completion columns.** The holder columns still
/// say who held the correction, which need not be who resubmitted it: the
/// `RESUBMIT` edge's `allowedBy` decides who may send it, and the task's
/// holder is whoever its rule, a claim, a hand-off or a reassign left.
/// [`complete`] writes the decider into an empty assignee, because the
/// decider took the task; a resubmit took no task.
///
/// The predicate is the backstop: the caller holds the task from
/// [`lock_open_task_of_instance`], so zero rows is unreachable through it.
///
/// [#667]: https://github.com/sujanto-gaws/kelir/issues/667
pub async fn close_for_resubmit(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
    actor: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_tasks SET
            status       = 'COMPLETED',
            completed_by = $3,
            completed_at = now(),
            updated_by   = $3,
            updated_at   = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
          AND status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')
        "#,
        tenant_id,
        id,
        actor,
    )
    .execute(&mut **transaction)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Hands an assigned task to somebody else, **conditionally on it still being
/// the caller's** (FR-WF-009, FR-TASK-008; [#184]).
///
/// One statement, carrying the predicate the service already checked, for
/// `claim`'s and `complete`'s reason: two callers who both read a task as theirs
/// produce one update of one row and one update of none. The predicate names the
/// current assignee rather than only the status, because the failure this
/// prevents is not "already decided" — it is handing on a task that somebody
/// else has meanwhile been handed.
///
/// # `delegated_from_user_id` names whose authority, not who passed it on
///
/// `COALESCE` is the whole of that distinction. A task that reaches Budi because
/// Ani's window redirected it already names Ani; if Budi then hands it to Citra,
/// the column still says Ani — because the authority being exercised is still
/// Ani's, and that is the question the `allowedBy` check and the history row
/// both ask it. Overwriting it with Budi would make an edge Ani was allowed to
/// take unreachable by the person now holding her task, and it would drop her
/// name from the record of a decision made on her behalf.
///
/// The *chain* is not lost by this: each hand-off writes its own
/// `workflow_task_history` row, with the person who made it as the actor.
///
/// # `NULLIF` is the hand-back, and it is why the `COALESCE` is not enough
///
/// **A → B → A** ([#280](https://github.com/sujanto-gaws/kelir/issues/280)).
/// Ani's task goes to Budi, so the column becomes Ani; Budi hands it back, and
/// the `COALESCE` keeps Ani while the assignee becomes Ani too. The row then
/// says Ani holds this task **on Ani's behalf** — and when she decides,
/// `on_behalf_of` comes off that row, so the approval's history says
/// *ani, on ani's behalf* on the one screen [#184] AC4 exists to serve.
///
/// `0028_delegation.sql`'s header is explicit that this is the row the column
/// was made nullable to prevent: *writing the actor into both columns to avoid a
/// null would make "acting for themselves" indistinguishable from "acting for
/// somebody who happens to be them"*. A hand-back produced it anyway.
///
/// **So the fix is here rather than at the decision** (#280 AC2). The task's own
/// row is what `assignment::permits` reads for the `allowedBy` check and what
/// the inbox renders; correcting only the history would leave the row itself
/// saying something untrue, for every reader to re-derive the correction from.
/// One statement, no extra query: keep the delegator **unless it is the person
/// now holding the task**, in which case there is nobody to name.
///
/// A → B → C → A nulls it for the same reason, and A → B → A → B names Ani
/// again on the second hand-off, because by then it is her authority once more.
/// `refuse_self_delegation` means `$3` and `$4` are never the same person, so
/// this can only fire on a genuine hand-back.
///
/// # The status does not move
///
/// See [`insert_task`]: `DELEGATED` would take the row out of the open set the
/// unique index and the inbox are both written in terms of. The task is still
/// open, still this instance's one open task, and now somebody else's.
///
/// [#184]: https://github.com/sujanto-gaws/kelir/issues/184
pub async fn delegate(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
    delegate_user_id: Uuid,
    from_user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_tasks SET
            assignee_user_id       = $3,
            delegated_from_user_id = NULLIF(COALESCE(delegated_from_user_id, $4), $3),
            updated_by             = $4,
            updated_at             = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
          AND assignee_user_id = $4
          AND status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')
        "#,
        tenant_id,
        id,
        delegate_user_id,
        from_user_id,
    )
    .execute(&mut **transaction)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Moves an open task to the holder an administrator named, **conditionally on
/// it still being open** (FR-WF-017,
/// [#512](https://github.com/sujanto-gaws/kelir/issues/512)).
///
/// # Every holder column, from one resolution
///
/// `assignment` comes from `assignment::reassign_to`, so at most one of its
/// user and role is set. **All four columns are written from it**, the one it
/// names and the ones it clears: a reassign to a role clears the assignee, and
/// a reassign to a user clears the role. Setting only the named column would
/// leave the task naming both, which is the state `ResolvedAssignment` exists
/// to make unwritable. `delegated_from_user_id` is cleared the same way,
/// because a reassigned task is nobody's work being done on their behalf.
///
/// # The status follows the holder, as it does at creation
///
/// [`insert_task`]'s `CASE`, for its reason: `ASSIGNED` with an assignee,
/// `CREATED` without one. A claimed task reassigned to a role is therefore
/// unclaimed again and offered to the role, and [`claim`]'s predicate
/// (`assignee_user_id IS NULL AND status = 'CREATED'`) lets its holders take
/// it.
///
/// # The predicate is the guard
///
/// A task that is no longer open produces zero rows, and the service answers
/// 409, as [`claim`], [`complete`] and [`delegate`] do.
pub async fn reassign(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    id: Uuid,
    assignment: &ResolvedAssignment,
    actor: Uuid,
) -> Result<u64, sqlx::Error> {
    let affected = sqlx::query!(
        r#"
        UPDATE workflow_tasks SET
            assignee_user_id        = $3,
            candidate_role_id       = $4,
            candidate_department_id = $5,
            delegated_from_user_id  = $6,
            status                  = CASE WHEN $3::uuid IS NULL THEN 'CREATED' ELSE 'ASSIGNED' END,
            updated_by              = $7,
            updated_at              = now()
        WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL
          AND status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')
        "#,
        tenant_id,
        id,
        assignment.assignee_user_id,
        assignment.candidate_role_id,
        assignment.candidate_department_id,
        assignment.delegated_from_user_id,
        actor,
    )
    .execute(&mut **transaction)
    .await?
    .rows_affected();

    Ok(affected)
}

/// Appends one row to `workflow_task_history` (§7.7).
///
/// Append-only: the table has no `updated_at` and no `deleted_at`, so a history
/// row is a fact rather than a record. `actor_user_id` is nullable because the
/// engine creates tasks with no person behind the move.
///
/// **Written in the transaction that moved the task**, so a task cannot end in a
/// state its own history does not explain.
pub async fn record_task_history(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    entry: &TaskHistoryEntry<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO workflow_task_history
            (id, tenant_id, task_id, workflow_instance_id, document_id,
             old_status, new_status, action, comment, actor_user_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#,
        Uuid::now_v7(),
        tenant_id,
        entry.task_id,
        entry.instance_id,
        entry.document_id,
        entry.from.map(TaskStatus::as_db),
        entry.to.as_db(),
        entry.action.map(TaskHistoryAction::as_db),
        entry.comment,
        entry.actor,
    )
    .execute(&mut **transaction)
    .await?;

    Ok(())
}

/// One move of one task, as the history table records it.
///
/// A record rather than nine positional arguments: three of them are `Uuid` and
/// two are `Option<Uuid>`, so a transposition would compile and file a task's
/// history under another task's document.
pub struct TaskHistoryEntry<'a> {
    pub task_id: Uuid,
    pub instance_id: Uuid,
    pub document_id: Uuid,
    pub from: Option<TaskStatus>,
    pub to: TaskStatus,
    /// **A transition verb, not a decision verb** (#184).
    ///
    /// It was `DecisionAction` — three values — while the only actions a task
    /// carried were the three a decision issues. `DELEGATE` is a fourth thing
    /// that happens to a task and is not a decision about the document, and
    /// widening `DecisionAction` to hold it would put a verb in the request
    /// type that `POST /decision` must refuse. §7.7's column is `VARCHAR(40)`
    /// and §7.3's vocabulary is the transition one, which is what this now
    /// spells.
    ///
    /// **And one verb that is not a transition's**, since
    /// [#512](https://github.com/sujanto-gaws/kelir/issues/512): see
    /// [`TaskHistoryAction`].
    pub action: Option<TaskHistoryAction>,
    /// What the person said about it, where they said anything.
    ///
    /// Written by the hand-off (#184) and by nothing else so far: a decision's
    /// reason has three homes already (§7.6, §7.8, §7.11) and this is not a
    /// fourth. §7.7's `comment` column existed with no writer until a task
    /// could change hands without being decided — which is the one thing that
    /// happens to a task where the *only* place a reason could live is the
    /// task's own history.
    pub comment: Option<&'a str>,
    pub actor: Option<Uuid>,
}

/// What a `workflow_task_history` row says was done to the task.
///
/// **A transition's verb, or `REASSIGN`.** A reassign (FR-WF-017, #512) is an
/// administrator moving a task, and no JWSS definition can declare it, so it
/// is not a [`TransitionAction`]: a variant there would be a verb a definition
/// could name and nothing could fire. §7.7's `action` column has no `CHECK`,
/// so the value needs no migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskHistoryAction {
    Transition(TransitionAction),
    Reassign,
}

impl TaskHistoryAction {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Transition(action) => action.as_db(),
            Self::Reassign => "REASSIGN",
        }
    }
}

impl From<TransitionAction> for TaskHistoryAction {
    fn from(action: TransitionAction) -> Self {
        Self::Transition(action)
    }
}

/// Records the formal decision (§7.8).
///
/// **Not the same row as the history entry, and `mod.rs` says which is which**:
/// this answers *what was decided about this document*, the history answers
/// *what happened to this task*, and FR-WF-012 — the document's own account of
/// how it got here — is Sprint 11's and is neither.
///
/// `comment` is the reason the approver gave (FR-TASK-006,
/// [#182](https://github.com/sujanto-gaws/kelir/issues/182)) — the same value
/// this transaction writes to the task and to the history row, so the formal
/// record and the account a person reads cannot say different things about one
/// decision.
pub async fn record_decision(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    decision: &Decision<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO approval_decisions
            (id, tenant_id, document_id, workflow_instance_id, task_id,
             approver_user_id, approver_role_id, decision, decision_level,
             comment, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $6)
        "#,
        Uuid::now_v7(),
        tenant_id,
        decision.document_id,
        decision.instance_id,
        decision.task_id,
        decision.approver,
        decision.approver_role_id,
        decision.action.as_db(),
        decision.decision_level,
        decision.comment,
    )
    .execute(&mut **transaction)
    .await?;

    Ok(())
}

/// One decision, as the formal record stores it.
///
/// A record for [`TaskHistoryEntry`]'s reason, and more sharply: four of these
/// fields are ids of four different things, and a decision filed against the
/// wrong task is the failure #177 calls a signature on the wrong document.
pub struct Decision<'a> {
    pub document_id: Uuid,
    pub instance_id: Uuid,
    pub task_id: Uuid,
    pub approver: Uuid,
    pub approver_role_id: Option<Uuid>,
    pub action: DecisionAction,
    /// The task's own definition key — `finance_approval` — which is what a
    /// reporting query asks "who signed off at which step" with. Not invented
    /// here: it is the definition's word for this step.
    pub decision_level: Option<&'a str>,
    /// The reason given with the decision. `None` where the edge did not ask
    /// for one and the approver did not offer one.
    pub comment: Option<&'a str>,
}

/// Whether the caller currently holds a role, **read from `user_roles` rather
/// than from the token**.
///
/// A token's `roles` claim is a snapshot from sign-in: a role granted an hour
/// ago is not in it, and a role revoked an hour ago still is. The second is the
/// one that matters — a check made against a stale claim would let somebody act
/// on an approval they may no longer act on, which is a leak that looks like a
/// working control. The validity window is honoured in the same predicate,
/// because a grant that has expired is not a grant.
///
/// **So is the role itself** ([#487](https://github.com/sujanto-gaws/kelir/issues/487)):
/// deleting a role leaves its `user_roles` rows live, and without the join a
/// holder of a deleted role could still claim that role's task and then be
/// refused its decision.
///
/// **And the caller is a person.** A service account holds a role for what it
/// permits, not to be offered its tasks (ADR-0054 §2), and
/// `notification::repository::holders_of_role`, this query's inverse, leaves it
/// out too.
///
/// # The department half, and what an unscoped grant means
///
/// `DEPARTMENT_ROLE` resolves to a role **and** a department
/// ([JSON Workflow Schema](../../../../../docs/schema/JSON%20Workflow%20Schema.md)
/// §5.3: *"`roles` plus `user_roles.department_id`"*), and `department` is the
/// task's `candidate_department_id`. Until
/// [#225](https://github.com/sujanto-gaws/kelir/issues/225) this function
/// filtered on the role alone, so a task offered to Finance's approver was
/// decidable by any holder of that role in any department.
///
/// **A grant with no department satisfies a department-scoped task**, and that
/// is a decision rather than a fallthrough. `0002` calls the column an
/// *optional* department-scoped grant: a row naming a department is a grant
/// *within* it, and a row naming none is the same role held generally. Reading
/// the null as "no departments" instead would be the stricter rule and the
/// wrong one twice over — it would strand every approval in every deployment
/// whose grants predate this column being read, which is all of them, and it
/// would make the unscoped grant weaker than the scoped one it is a
/// generalization of.
///
/// **A task with no department is unchanged**: a plain `ROLE` assignment
/// carries no `candidate_department_id`, so every holder of the role qualifies
/// exactly as before.
pub async fn holds_role<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    user_id: Uuid,
    role_id: Uuid,
    department: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar!(
        r#"
        SELECT 1 AS "found!"
        FROM user_roles ur
        JOIN roles ro ON ro.id = ur.role_id AND ro.tenant_id = ur.tenant_id
                     AND ro.deleted_at IS NULL
        JOIN users u ON u.id = ur.user_id AND u.tenant_id = ur.tenant_id
                    AND u.kind = 'PERSON'
        WHERE ur.tenant_id = $1 AND ur.user_id = $2 AND ur.role_id = $3
          AND ur.deleted_at IS NULL
          AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
          AND (ur.valid_to   IS NULL OR ur.valid_to   >= current_date)
          AND ($4::uuid IS NULL OR ur.department_id IS NULL OR ur.department_id = $4)
        LIMIT 1
        "#,
        tenant_id,
        user_id,
        role_id,
        department
    )
    .fetch_optional(executor)
    .await?;

    Ok(found.is_some())
}

/// How many open tasks still need `role_id` in order to be decided (**D-89**,
/// [#487]).
///
/// **Two ways a task needs a role**, and a delete strands the task through
/// either one:
///
/// * **It is offered to the role**, `candidate_role_id`, **and nobody has
///   claimed it.** It is offered through the role and nothing else, so with the
///   role gone nobody can claim or decide it. **A claimed task does not need its
///   candidate role** ([#529]): a decision checks the caller against
///   `assignee_user_id` first (`domain::task::refuse_unless_theirs`), and reads
///   the candidate role only while there is no assignee. **A reassign to a role
///   clears the assignee** ([#512]), and is the one path that does: the task is
///   then offered to its new role and unclaimed, so this clause counts it
///   against that role. It no longer counts against the role it had before.
/// * **A transition out of the instance's current state names the role in
///   `allowedBy`**, claimed or not. A decision resolves that rule again
///   (`engine::fire`, through `assignment::permits`), and a role that is gone
///   refuses it as `ASSIGNMENT_UNRESOLVED`. That is the usual shape, where the
///   task and its edges name one role, and the shape where they differ (JWSS
///   §5). This clause is what keeps a claimed task of the usual shape counted.
///
/// Read from the `workflow_transitions` projection, whose `allowed_by_json` is
/// the **normalized** rule, so `"ROLE:X"` and `{ "assigneeType": "ROLE", … }`
/// both arrive as `roleCode`. `DEPARTMENT_ROLE` carries a `roleCode` too and is
/// counted by the same clause. A task counts once whichever way it needs the
/// role, and however many of its edges do.
///
/// [#487]: https://github.com/sujanto-gaws/kelir/issues/487
/// [#512]: https://github.com/sujanto-gaws/kelir/issues/512
/// [#529]: https://github.com/sujanto-gaws/kelir/issues/529
pub async fn count_open_tasks_needing_role<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    role_id: Uuid,
) -> Result<i64, sqlx::Error> {
    // The list's statement with an empty page: its `total` is this count
    // (#532). One statement is what keeps the two from drifting.
    Ok(open_tasks_needing_role(executor, tenant_id, role_id, 0, 0)
        .await?
        .total)
}

/// [`count_open_tasks_needing_role`] for each role of a page of them, in one
/// statement ([#508]).
///
/// The Roles screen shows, beside each role, how many open tasks need it, so an
/// administrator can find a role whose last holder has left while its tasks
/// wait (**D-91** (2)). Asking [`count_open_tasks_needing_role`] once a role
/// would be a statement per row of the page. This is the same statement, asked
/// about the page's roles at once, so the count beside a role and the count its
/// delete refuses on are one predicate.
///
/// A role no open task needs is absent from the map rather than present with
/// zero; the caller reads a missing role as zero.
///
/// [#508]: https://github.com/sujanto-gaws/kelir/issues/508
pub async fn count_open_tasks_needing_roles<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    role_ids: &[Uuid],
) -> Result<HashMap<Uuid, i64>, sqlx::Error> {
    Ok(
        open_tasks_needing_roles(executor, tenant_id, Asked::Counts(role_ids))
            .await?
            .into_iter()
            .filter(|(_, page)| page.total > 0)
            .map(|(role_id, page)| (role_id, page.total))
            .collect(),
    )
}

/// A page of [`count_open_tasks_needing_role`]'s tasks, and how many there
/// are.
pub struct OpenTasksPage {
    pub rows: Vec<OpenTaskNeedingRole>,
    /// Every task the predicate matched, not the page's length.
    pub total: i64,
}

/// The open tasks that need `role_id`, a page of them, and their number, in
/// one statement ([#532]).
///
/// **The predicate is written once**, in [`open_tasks_needing_roles`]'s
/// `needing` CTE, and [`count_open_tasks_needing_role`] is this statement with
/// a page of none. So what `delete_role` counts and what
/// `GET /api/v1/identity/roles/{id}/open-tasks` lists cannot differ in which
/// tasks they mean.
///
/// [#532]: https://github.com/sujanto-gaws/kelir/issues/532
pub async fn open_tasks_needing_role<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    role_id: Uuid,
    limit: i64,
    offset: i64,
) -> Result<OpenTasksPage, sqlx::Error> {
    let asked = Asked::Page {
        role_id,
        limit,
        offset,
    };
    let page = open_tasks_needing_roles(executor, tenant_id, asked)
        .await?
        .into_iter()
        .find(|(asked, _)| *asked == role_id)
        .map(|(_, page)| page);

    // A role the statement found no row for is a role no task needs.
    Ok(page.unwrap_or(OpenTasksPage {
        rows: Vec::new(),
        total: 0,
    }))
}

/// What [`open_tasks_needing_roles`] is asked: **several roles' counts, or one
/// role's page, and never several roles' pages.**
///
/// The statement can take a page for each of several roles, and nothing asks
/// for that. The shape is left out rather than supported untested: a test of
/// one role, or of counts, cannot tell whether one role's page stays apart
/// from another's, so a mistake there would go unseen until a caller asked.
/// A caller that needs several roles' pages adds a variant here and the test
/// that shows the pages kept apart.
enum Asked<'a> {
    /// Each role's total, and no tasks: a page of none.
    Counts(&'a [Uuid]),
    /// One role's total, and a page of its tasks.
    Page {
        role_id: Uuid,
        limit: i64,
        offset: i64,
    },
}

/// The open tasks that need each role `asked` names, their number, and for
/// [`Asked::Page`] a page of them, in one statement ([#532], [#508]).
///
/// **This is the one definition of *needs the role*.** A delete's count and
/// the list behind it ask about one role, and the Roles screen's counts ask
/// about a page of roles. Each role is answered as though it had been asked
/// alone, because the predicate reads that role's id and code and nothing about
/// any other role. The count and the page are each taken per role. The page
/// half is only ever asked for one role ([`Asked`]).
///
/// **`total` rides on the one row per role the outer `SELECT` always
/// returns**, rather than on each task as `count(*) OVER ()` would: the count
/// is taken over the CTE and the page is joined to it laterally, so a page past
/// the end, or of size 0, still carries the total. The inbox's
/// `InboxPage::matching` is an `Option` for want of that row.
///
/// The document, and the holder's name, are joined **inside the page** and
/// **`LEFT`**, after the predicate has chosen the tasks, so a join that found
/// nothing would drop a column and never a task.
///
/// [#532]: https://github.com/sujanto-gaws/kelir/issues/532
/// [#508]: https://github.com/sujanto-gaws/kelir/issues/508
async fn open_tasks_needing_roles<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    asked: Asked<'_>,
) -> Result<Vec<(Uuid, OpenTasksPage)>, sqlx::Error> {
    let (role_ids, limit, offset) = match &asked {
        Asked::Counts(role_ids) => (*role_ids, 0, 0),
        Asked::Page {
            role_id,
            limit,
            offset,
        } => (std::slice::from_ref(role_id), *limit, *offset),
    };

    let rows = sqlx::query!(
        r#"
        WITH asked AS (
            -- The roles asked about: one for a delete and its list, a page of
            -- them for the Roles screen (#508). Not filtered on `deleted_at`,
            -- as this statement never was, and not on the tenant: the join
            -- below and `t.tenant_id = $1` each hold the task to it.
            SELECT r.id, r.tenant_id, r.role_code FROM roles r WHERE r.id = ANY($2)
        ),
        open_task AS (
            SELECT r.id AS role_id, t.id, t.task_ref, t.status, t.assignee_user_id,
                   t.document_id, t.created_at, i.current_state,
                   -- Clause (a). NULL for a task offered to no role, which
                   -- neither `WHERE` nor `CASE` below takes as true.
                   (t.candidate_role_id = r.id AND t.assignee_user_id IS NULL) AS offered,
                   -- Clause (b).
                   EXISTS (SELECT 1 FROM workflow_transitions tr
                           WHERE tr.workflow_definition_id = i.workflow_definition_id
                             AND tr.from_state = i.current_state
                             AND tr.allowed_by_json->>'roleCode' = r.role_code) AS named
            FROM workflow_tasks t
            JOIN workflow_instances i ON i.id = t.workflow_instance_id AND i.tenant_id = t.tenant_id
            JOIN asked r ON r.tenant_id = t.tenant_id
            WHERE t.tenant_id = $1 AND t.deleted_at IS NULL
              AND t.status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')
        ),
        needing AS (
            SELECT role_id, id, task_ref, status, assignee_user_id, document_id, created_at,
                   current_state,
                   -- The single reasons are the words of the stranded-task
                   -- query, Installation and Deployment §9. That query does not
                   -- say *both*; the list does, for the usual shape (#532 AC4).
                   CASE WHEN offered AND named
                        THEN 'offered to the role, and unclaimed, and a decision out of '
                             || current_state || ' is allowedBy the role'
                        WHEN offered
                        THEN 'offered to the role, and unclaimed'
                        ELSE 'a decision out of ' || current_state || ' is allowedBy the role'
                   END AS why
            FROM open_task
            WHERE offered OR named
        )
        SELECT r.id AS "role_id!", counted.total AS "total!",
               page.id AS "id?", page.task_ref AS "task_ref?", page.status AS "status?",
               page.current_state AS "current_state?", page.why AS "why?",
               page.assignee_user_id AS "assignee_user_id?",
               page.display_name AS "assignee_display_name?",
               page.document_number AS "document_number?", page.title AS "document_title?"
        FROM asked r
        CROSS JOIN LATERAL (SELECT COUNT(*) AS total FROM needing n WHERE n.role_id = r.id) counted
        LEFT JOIN LATERAL (
            SELECT n.task_ref, n.status, n.current_state, n.why, n.assignee_user_id,
                   n.created_at, n.id, u.display_name, d.document_number, d.title
            FROM needing n
            LEFT JOIN documents d ON d.id = n.document_id AND d.tenant_id = $1
            LEFT JOIN users u ON u.id = n.assignee_user_id AND u.tenant_id = $1
            WHERE n.role_id = r.id
            ORDER BY n.created_at, n.id
            LIMIT $3 OFFSET $4
        ) page ON true
        ORDER BY r.id, page.created_at, page.id
        "#,
        tenant_id,
        role_ids,
        limit,
        offset
    )
    .fetch_all(executor)
    .await?;

    let mut pages: Vec<(Uuid, OpenTasksPage)> = Vec::new();

    for row in rows {
        // Rows arrive grouped by role, so a role's page is the last one opened.
        if pages
            .last()
            .is_none_or(|(role_id, _)| *role_id != row.role_id)
        {
            pages.push((
                row.role_id,
                OpenTasksPage {
                    rows: Vec::new(),
                    total: row.total,
                },
            ));
        }

        // A page of none is still one row per role, carrying the total and no
        // task.
        let (Some(id), Some(task_ref), Some(current_state), Some(status), Some(why)) =
            (row.id, row.task_ref, row.current_state, row.status, row.why)
        else {
            continue;
        };

        if let Some((_, page)) = pages.last_mut() {
            page.rows.push(OpenTaskNeedingRole {
                id,
                task_ref,
                document_number: row.document_number,
                document_title: row.document_title,
                current_state,
                status: TaskStatus::from_db(&status),
                assignee_user_id: row.assignee_user_id,
                assignee_display_name: row.assignee_display_name,
                why,
            });
        }
    }

    Ok(pages)
}

/// Reads one task.
pub async fn find_task<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<Option<WorkflowTask>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT t.id, t.task_ref, t.workflow_instance_id, t.document_id,
               t.task_definition_key, t.task_name, t.task_type, t.status,
               t.assignee_user_id, t.candidate_role_id, r.role_code AS "candidate_role_code?",
               t.candidate_department_id, t.delegated_from_user_id,
               t.priority, t.due_at, t.action,
               t.completed_by, t.completed_at, t.created_at
        FROM workflow_tasks t
        LEFT JOIN roles r ON r.id = t.candidate_role_id
        WHERE t.tenant_id = $1 AND t.id = $2 AND t.deleted_at IS NULL
        "#,
        tenant_id,
        id
    )
    .fetch_optional(executor)
    .await?;

    Ok(row.map(|row| WorkflowTask {
        id: row.id,
        task_ref: row.task_ref,
        workflow_instance_id: row.workflow_instance_id,
        document_id: row.document_id,
        task_definition_key: row.task_definition_key,
        task_name: row.task_name,
        task_type: row.task_type,
        status: TaskStatus::from_db(&row.status),
        assignee_user_id: row.assignee_user_id,
        candidate_role_id: row.candidate_role_id,
        candidate_role_code: row.candidate_role_code,
        candidate_department_id: row.candidate_department_id,
        delegated_from_user_id: row.delegated_from_user_id,
        priority: row.priority,
        due_at: row.due_at,
        action: row.action.as_deref().and_then(parse_action),
        completed_by: row.completed_by,
        completed_at: row.completed_at,
        created_at: row.created_at,
    }))
}

/// The stored action as the vocabulary this binary issues.
///
/// `None` for a verb a later release writes, rather than a panic or a
/// fabricated value: a newer database read by a rolled-back binary is exactly
/// the N−1 case [release process](../../../../../docs/standards/04.%20Release%20Process.md)
/// §6 requires to keep working. `RETURN` joined the list with
/// [#183](https://github.com/sujanto-gaws/kelir/issues/183), and `DELEGATE`,
/// `ESCALATE`, `SIGN` and the rest of §7.6's `CHECK` are still what this arm
/// answers `None` for.
fn parse_action(value: &str) -> Option<DecisionAction> {
    match value {
        "APPROVE" => Some(DecisionAction::Approve),
        "REJECT" => Some(DecisionAction::Reject),
        "RETURN" => Some(DecisionAction::Return),
        _ => None,
    }
}

/// Tasks of one instance, newest first, for the document workspace.
pub async fn tasks_of_instance(
    pool: &PgPool,
    tenant_id: Uuid,
    instance_id: Uuid,
) -> Result<Vec<WorkflowTask>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT t.id, t.task_ref, t.workflow_instance_id, t.document_id,
               t.task_definition_key, t.task_name, t.task_type, t.status,
               t.assignee_user_id, t.candidate_role_id, r.role_code AS "candidate_role_code?",
               t.candidate_department_id, t.delegated_from_user_id,
               t.priority, t.due_at, t.action,
               t.completed_by, t.completed_at, t.created_at
        FROM workflow_tasks t
        LEFT JOIN roles r ON r.id = t.candidate_role_id
        WHERE t.tenant_id = $1 AND t.workflow_instance_id = $2 AND t.deleted_at IS NULL
        ORDER BY t.created_at
        "#,
        tenant_id,
        instance_id
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| WorkflowTask {
            id: row.id,
            task_ref: row.task_ref,
            workflow_instance_id: row.workflow_instance_id,
            document_id: row.document_id,
            task_definition_key: row.task_definition_key,
            task_name: row.task_name,
            task_type: row.task_type,
            status: TaskStatus::from_db(&row.status),
            assignee_user_id: row.assignee_user_id,
            candidate_role_id: row.candidate_role_id,
            candidate_role_code: row.candidate_role_code,
            candidate_department_id: row.candidate_department_id,
            delegated_from_user_id: row.delegated_from_user_id,
            priority: row.priority,
            due_at: row.due_at,
            action: row.action.as_deref().and_then(parse_action),
            completed_by: row.completed_by,
            completed_at: row.completed_at,
            created_at: row.created_at,
        })
        .collect())
}
