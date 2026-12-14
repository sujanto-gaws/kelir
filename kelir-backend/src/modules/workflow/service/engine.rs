//! The one place a process moves (FR-WF-003, 004, 013, 014; [#175]–[#178]).
//!
//! Starting an instance, firing a transition, generating the task the next state
//! declares, and projecting the document's status are **one code path**, called
//! from three places: the submit (§8.1 of the construction plan), the decision
//! ([`super::task`]), and — from Sprint 11 — return, delegate and the rest. An
//! engine is the shape a codebase most easily grows two of, and everything below
//! is arranged so that there is one.
//!
//! # Every function here takes a transaction, and none takes `AppState`
//!
//! Coding standard §2.5: a request MUST NOT hold more than one pooled
//! connection at a time. The submit already runs inside a transaction that holds
//! a numbering counter, and **D-35** is what this project paid to learn that a
//! second connection taken inside one deadlocks the pool at the concurrency the
//! pool can serve. The signatures below refuse it — this is the third time the
//! defect has been written in this codebase and the first time the type system
//! declines to compile it.
//!
//! # The locks these paths take
//!
//! **The instance, then the task.** [`fire`] takes them in that order, and so
//! does everything that calls it. Two paths taking them in opposite orders is a
//! deadlock at exactly the concurrency the feature exists for, and it is a
//! defect no single-threaded test can see.
//!
//! **A caller that also locks the document takes the instance before it.** The
//! history and task rows written here reference the document, so their foreign
//! keys take it after the instance; the submit locked the document first until
//! [#663](https://github.com/sujanto-gaws/kelir/issues/663) and deadlocked with
//! a task path.
//!
//! **A resubmit takes the instance's open task after the document and its
//! type** ([#667](https://github.com/sujanto-gaws/kelir/issues/667)).
//! [`close_open_task_for_resubmit`] locks the owner's correction task
//! `FOR UPDATE`, closes it and writes its history row, before [`fire`] enters
//! the next state. The resubmit already holds the instance, so it should not
//! wait for the task, because every other path that locks a task holds the
//! instance first.
//!
//! **[`start`] holds the revision `FOR SHARE` before it inserts the instance**
//! ([#712](https://github.com/sujanto-gaws/kelir/issues/712)), after the caller
//! has locked the document and its type. A publish, a deprecate and a delete
//! take the revision `FOR UPDATE` with nothing held before it, so a submit and
//! a delete of one revision do not both succeed, and no approval starts on a
//! revision once its deprecate has committed. [`fire`] and the paths that
//! call it read the revision without a lock, so a running approval never waits
//! on any of them.
//!
//! **This says what the paths lock. It is not a complete lock order.** Rows
//! written here take further rows through their foreign keys, and a list of
//! explicit locks has twice missed one ([#619](https://github.com/sujanto-gaws/kelir/issues/619),
//! [#663](https://github.com/sujanto-gaws/kelir/issues/663)); ADR-0042 §2.
//!
//! # Every move through here is recorded, in the same transaction
//!
//! [`history::record`] appends a row for the instance's first state and for
//! every transition after it (FR-WF-012, [#181]). It is written from the
//! caller's transaction because a transition that commits without its history
//! leaves a gap in *how did this document get here* that nothing can see — and
//! `fire` is the one place a process moves, which is what makes "every
//! transition" a property of this file rather than a rule callers must keep.
//!
//! **It is not the audit trail.** [`super::super::repository::history`] carries
//! the distinction in full: this answers how the document got here and is shown
//! to the approver; `audit_events` answers whether it was tampered with and is
//! shown to somebody investigating. Neither is derived from the other.
//!
//! [#181]: https://github.com/sujanto-gaws/kelir/issues/181
//!
//! # A task's `assignment` and a transition's `allowedBy` are two controls
//!
//! Both apply, and neither substitutes for the other. `assignment` says who the
//! *task* is for and is checked by [`super::task::decide`] before it calls in
//! here; `allowedBy` says who may take the *edge* and is checked below, against
//! the transition actually chosen. They coincide in the common shape — a state
//! whose task and whose outgoing transitions name the same role — and JWSS's own
//! example has them differ, with a `RESUBMIT` out of a state that declares no
//! task at all.
//!
//! `allowedBy` was parsed, validated at save and projected to
//! `workflow_transitions.allowed_by_json` and **read by nothing** until
//! [#226](https://github.com/sujanto-gaws/kelir/issues/226). It was latent
//! rather than open: `fire` has one caller, so every transition was reached
//! through a decision the task's own assignment had already gated. The return
//! action is what would have made it live, and this landed first.
//!
//! # `guards` run on an automatic transition; `actions` run from the outbox
//!
//! JWSS §7 declares them as hook registration entries merged into the
//! `before_workflow_transition` / `after_workflow_transition` chains.
//! [`advance_automatically`] runs a transition's `guards` through the
//! before-chain ([`crate::modules::hook`], built with [#339]).
//!
//! **`guards` run on an `AUTO` transition and on no other.** A decision-driven
//! transition does not yet invoke them. The chain is the same one; what is
//! missing is the call, and it goes beside `fire`'s own authorization check.
//!
//! **`actions` are not run here at all, and that is the design rather than a
//! gap.** An after-hook runs after the commit, so nothing inside this
//! transaction can run one. What this module does instead is write one
//! `Workflow.Transitioned` event through [`crate::modules::outbox::write`] beside
//! every history row a transition appends — in [`fire`] and in
//! [`advance_automatically`] alike, whether or not any chain is registered to
//! read it (ADR-0041). The outbox worker delivers the event and resolves the
//! chain then: the edge's `actions` from the revision the instance runs, and
//! the registry's after entries. A transition that rolls back takes its event
//! with it, which is why the event is written here and not by a caller.
//!
//! # `AUTO` transitions fire from a service task, and from nothing else
//!
//! **This paragraph used to say they never fire.** An `AUTO` transition is one
//! the engine takes without a caller, and until [#339] nothing drove one: a
//! definition could declare it, the validator accepted it, and an instance that
//! reached a state whose only exit was `AUTO` sat there. FR-WF-005 was named as
//! the `Should` that would supply the driver, and this is it.
//!
//! **The driver is a `SERVICE_TASK`, not the transition.** A state whose task
//! is a service task writes no task row — nobody is coming to decide it — and
//! [`advance_automatically`] takes its `AUTO` edge in the same transaction.
//! A state with an `AUTO` exit and *no* service task still sits there, which is
//! deliberate: `AUTO` says how an edge is taken and the task type says whether
//! anything takes it, and making every `AUTO` self-firing would turn a
//! definition's parked state into a state it runs through.
//!
//! **The chain of them is bounded** ([`MAX_AUTOMATIC_STEPS`]). Two service
//! states pointing at each other is a definition S6 does not catch — it is not
//! a dead end, it is a live loop — and a bound is what turns it into a refusal
//! rather than a transaction that never returns.
//!
//! [#175]: https://github.com/sujanto-gaws/kelir/issues/175
//! [#178]: https://github.com/sujanto-gaws/kelir/issues/178

use chrono::{Datelike, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use super::super::domain::task as task_domain;
use super::super::domain::{
    DecisionAction, Graph, InstanceOutcome, State, TaskStatus, TransitionAction,
};
use super::super::repository::definition::DefinitionOfInstance;
use super::super::repository::reference::RefKind;
use super::super::repository::{
    definition as definition_repo, history, instance as repo, reference, task,
};
use super::assignment::{self, AssignmentContext};
use crate::error::{AppError, ValidationDetail};
use crate::modules::document::domain::DocumentStatus;
use crate::modules::document::service::status as document_status_service;
use crate::modules::hook;
use crate::modules::notification;
use crate::modules::outbox;
use crate::modules::rad::evaluator::RuleEvaluator;

/// What a caller supplies to start a process.
pub struct StartRequest<'a> {
    pub tenant_id: Uuid,
    pub document_id: Uuid,
    pub workflow_definition_id: Uuid,
    /// The document number, recorded as the instance's business key. `None`
    /// while a document has not taken one, which the submit path never is.
    pub business_key: Option<&'a str>,
    pub actor: Option<Uuid>,
    pub context: AssignmentContext,
    /// What a variable `source` and a transition `condition` evaluate against
    /// (JWSS §6.1).
    pub evaluation: &'a EvaluationContext,
}

/// The context JSON Logic sees (JWSS §6.1).
///
/// Built by the caller because each one holds a different amount of the
/// document — the submit has it locked, a decision has it read — and assembled
/// into the specification's shape here, so the two cannot disagree about what
/// `{"var": "formData.amount"}` addresses.
///
/// **What it holds is what a publish accepts** ([#706], **D-115** B).
/// `jwss::condition_path_errors` refuses a path outside this shape, and the
/// keys of `document` and `actor` are its `DOCUMENT_FACTS` and `ACTOR_FACTS`,
/// which this module's tests hold the builders to.
///
/// [#706]: https://github.com/sujanto-gaws/kelir/issues/706
pub struct EvaluationContext {
    /// The document's own facts. Built by [`document_facts`], which is the one
    /// place their spelling is decided.
    pub document: Value,
    /// The document's form payload — the server's, never the client's.
    pub form_data: Value,
    /// The instance's variables, flat and keyed as the definition declared them.
    /// Empty at instance start, because they are what is being computed.
    pub variables: Value,
    /// Who is acting. Built by [`actor_facts`], the one place its spelling is
    /// decided, and read by [`read_actor_facts`].
    pub actor: Value,
}

impl EvaluationContext {
    fn as_json(&self) -> Value {
        json!({
            "document": self.document,
            "formData": self.form_data,
            "variables": self.variables,
            "actor": self.actor,
        })
    }

    /// This context as an `AUTO` edge out of `state` reads it: `document.status`
    /// is `state`'s `mapsToDocumentStatus`, and the rest is unchanged ([#758],
    /// the product owner's ruling of 2026-12-10, recorded on the issue).
    ///
    /// **Per hop**, so the second step of a chain reads the status of the state
    /// it leaves and not the first step's. The context a decision builds holds
    /// the status before the decision, which is right for the decided edge
    /// [`fire`] chooses and wrong for every automatic step after it: by then
    /// the document holds the status of the service state the step leaves,
    /// projected in this transaction.
    ///
    /// [#758]: https://github.com/sujanto-gaws/kelir/issues/758
    fn leaving(&self, state: &State) -> Self {
        let mut document = self.document.clone();
        document["status"] = Value::String(state.maps_to_document_status.clone());

        Self {
            document,
            form_data: self.form_data.clone(),
            variables: self.variables.clone(),
            actor: self.actor.clone(),
        }
    }
}

/// The `document` half of JWSS §6.1's condition context.
///
/// **One builder, called by every path**, so a condition written against
/// `document.status` means the same thing at instance start as it does at the
/// decision that follows. Two call sites each assembling their own object is
/// two vocabularies, and a workflow author would have no way to tell which one
/// their expression was being evaluated against.
///
/// **`documentTypeKey` is the type's `type_code` exactly as stored**, and the
/// value the after-chain is given as `documentTypeKey`. A type created since
/// #873 is stored upper-cased (the upper-cased form of DTDS §2's lower-case
/// key); a type stored before it may be lower-case and is read as stored. A
/// condition should compare with the stored spelling; JWSS §6.1 says so.
///
/// **`document.amount` is not built, by decision** (**D-115** B, [#706]).
/// `documents.amount` is written by nothing, and a null `amount` here would
/// make every comparison against it silently false. A condition wanting the
/// figure reads `formData.amount`, the server's re-evaluated payload, and a
/// publish refuses `document.amount` with a message that says so.
///
/// [#706]: https://github.com/sujanto-gaws/kelir/issues/706
pub fn document_facts(
    status: DocumentStatus,
    document_type_id: Uuid,
    document_type_key: &str,
    document_number: Option<&str>,
) -> Value {
    json!({
        "status": status,
        "documentTypeId": document_type_id,
        "documentNumber": document_number,
        "documentTypeKey": document_type_key,
    })
}

/// The `actor` half of JWSS §6.1's condition context: the person acting.
///
/// **One builder, as [`document_facts`] is for the other half** ([#706]).
/// `userId`, `roles` and `departmentId` are spelled here and nowhere else, so
/// the submit, the resubmission and the decision cannot give a condition
/// three different actors.
///
/// **The actor is the person acting**: the submitter on a submit, the decider
/// on a decision, and never the delegator a task is decided on behalf of.
/// `roles` are role codes, sorted and each once, because every role reference
/// in a definition is a code and a code is what moves between tenants.
/// No actor is `{userId: null, roles: [], departmentId: null}`.
///
/// [#706]: https://github.com/sujanto-gaws/kelir/issues/706
pub fn actor_facts(user_id: Option<Uuid>, roles: &[String], department_id: Option<Uuid>) -> Value {
    let mut roles: Vec<&str> = roles.iter().map(String::as_str).collect();
    roles.sort_unstable();
    roles.dedup();

    json!({
        "userId": user_id,
        "roles": roles,
        "departmentId": department_id,
    })
}

/// Reads the acting user's facts and builds [`actor_facts`] from them.
///
/// **Read fresh, not taken from the token.** An access token's `roles` are a
/// snapshot from sign-in, and a condition routing on a role the user lost
/// since would route on a fact that is no longer true. So the roles are
/// `identity::repository::role_codes_for_user`'s, and the department is the
/// stored `users.department_id`, with no check that the department is live.
///
/// **On the pool, before the caller's transaction opens**, as the owner's
/// department is read for [`AssignmentContext::of_document`]: coding standard
/// §2.5 allows one pooled connection a request, so `executor` is the pool, and
/// both reads are plain `SELECT`s that take no lock. A change committed between
/// this read and the caller's commit is not seen.
pub async fn read_actor_facts<'e, E: sqlx::PgExecutor<'e> + Copy>(
    executor: E,
    tenant_id: Uuid,
    actor: Option<Uuid>,
) -> Result<Value, AppError> {
    let Some(user_id) = actor else {
        return Ok(actor_facts(None, &[], None));
    };

    let roles =
        crate::modules::identity::repository::role_codes_for_user(executor, tenant_id, user_id)
            .await?;
    let department_id =
        crate::modules::identity::repository::department_of_user(executor, tenant_id, user_id)
            .await?;

    Ok(actor_facts(Some(user_id), &roles, department_id))
}

/// A document type's key, for [`document_facts`]: its stored `type_code`.
///
/// On the pool before the caller's transaction, as [`read_actor_facts`] is.
/// A document always has a type, so a type not found is an internal fault
/// rather than a condition's business.
pub async fn read_document_type_key<'e, E: sqlx::PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    document_type_id: Uuid,
) -> Result<String, AppError> {
    crate::modules::document_type::repository::type_code_of(executor, tenant_id, document_type_id)
        .await?
        .ok_or_else(|| AppError::Internal {
            source: anyhow::anyhow!(
                "document type {document_type_id} of tenant {tenant_id} has no row to read its \
                 type_code from"
            ),
        })
}

/// The instance a start produced, and the document status it projected.
pub struct Started {
    pub instance_id: Uuid,
    pub instance_ref: String,
    pub document_status: DocumentStatus,
    /// What the projection left for the caller to write after its commit
    /// ([#1002](https://github.com/sujanto-gaws/kelir/issues/1002)).
    pub after_commit: document_status_service::AfterCommit,
}

/// Starts an instance of a published definition, in the caller's transaction.
///
/// **Refuses a definition that is not `ACTIVE`**, which is the same rule
/// [#187](https://github.com/sujanto-gaws/kelir/issues/187) enforces at binding
/// time, restated here because a definition can be deprecated between the
/// binding and the submit. Belt and braces on purpose: the binding check is what
/// gives an administrator a message they can act on, and this is what stops a
/// document routing to a revision nobody stands behind.
///
/// **Refuses a definition that is not this tenant's**, or that does not exist,
/// as `WORKFLOW_NOT_FOUND` (422) at `documentTypeId`
/// ([#774](https://github.com/sujanto-gaws/kelir/issues/774)). No route binds
/// either; only a row written directly can, and the binding is what has to
/// change.
///
/// **Holds the revision `FOR SHARE` before it reads it, and decides under that
/// hold** ([#712](https://github.com/sujanto-gaws/kelir/issues/712)): a
/// revision that is deleted, or not `ACTIVE`, is refused with 422
/// `WORKFLOW_NOT_PUBLISHED`. A
/// deprecate and a delete hold the revision `FOR UPDATE` before they read it,
/// so a submit waiting on either reads what it committed, and one sent while a
/// submit is in flight waits for it: no approval starts on a revision once its
/// deprecate or its delete has committed. The caller already holds the document
/// and its type, so the revision is taken after them, as a type's binding
/// takes the type and then the revision.
pub async fn start(
    transaction: &mut sqlx::PgTransaction<'_>,
    request: &StartRequest<'_>,
) -> Result<Started, AppError> {
    // **The revision is held until this commits, and its status is read under
    // that hold** (#712). A publish, a deprecate and a delete hold it
    // `FOR UPDATE` before they read it, so this waits for one in flight and
    // reads what it committed: a deleted revision is no row, and a deprecated
    // one is `DEPRECATED`. One sent now waits for this, and a delete then finds
    // the instance below and is refused. Taken after the document and its
    // type, the order a binding takes the type and then this row in.
    let held = definition_repo::lock_for_start(
        transaction,
        request.tenant_id,
        request.workflow_definition_id,
    )
    .await?;

    // **A binding naming no definition of this tenant is refused as the
    // binding's** ([#774]): another tenant's revision and one that does not
    // exist answer the same 422, quoting only the bound id, so the answer says
    // nothing about what exists elsewhere. Decided here, before the "deleted"
    // branch below, because the hold above is scoped to this tenant and finds no
    // row for either: read the other way round, another tenant's revision would
    // be reported as this tenant's, deleted. A deleted or deprecated revision
    // of *this* tenant is loaded, and is refused below as before.
    //
    // [#774]: https://github.com/sujanto-gaws/kelir/issues/774
    let loaded = match definition_repo::definition_of_instance(
        &mut **transaction,
        request.tenant_id,
        request.workflow_definition_id,
    )
    .await?
    {
        DefinitionOfInstance::Loaded(loaded) => loaded,
        // The foreign case is logged, naming both tenants, by
        // `definition_of_instance`; an absent one is logged here, as the
        // `Internal` it replaced was.
        DefinitionOfInstance::InAnotherTenant => {
            return Err(not_found(request.workflow_definition_id));
        }
        DefinitionOfInstance::Absent => {
            tracing::warn!(
                tenant_id = %request.tenant_id,
                workflow_definition_id = %request.workflow_definition_id,
                "a document type's binding names a workflow definition that does not exist"
            );
            return Err(not_found(request.workflow_definition_id));
        }
    };

    let (definition_json, workflow_key, _, _) = (
        loaded.definition_json,
        loaded.workflow_key,
        loaded.version,
        loaded.name,
    );

    // The check this function's own documentation claimed and did not make.
    // #187 refuses a binding to anything but an `ACTIVE` definition, and a
    // definition can be deprecated *after* it is bound — at which point every
    // later submission of that type would start a process against a revision
    // nobody stands behind, silently.
    //
    // A 422 rather than an internal error: nothing the caller sent is wrong, and
    // what has to change is the type's binding. The message names the workflow
    // so an administrator has somewhere to go.
    //
    // The status is the one read under the hold, not `loaded.status`. Read
    // before a deprecate committed, that said `ACTIVE`, and the submit started
    // on a revision deprecated a moment later. `definition_of_instance` has no
    // `deleted_at` filter, so a deleted revision is told by the hold finding
    // no row; without it, a type bound to a deleted revision started on it.
    let status = match held {
        Some(status) => status,
        None => return Err(not_published(&workflow_key, "deleted")),
    };

    if status != "ACTIVE" {
        return Err(not_published(&workflow_key, &status));
    }

    let graph = Graph::parse(&definition_json, loaded.version);

    let initial = graph.state(&graph.initial_state).ok_or_else(|| {
        // Unreachable through the API: S1 refuses a definition whose initial
        // state is not declared, at save and again at publish. Reachable from a
        // row somebody wrote directly, which is what makes it an internal error
        // rather than a validation failure — nothing the caller sent is wrong.
        AppError::Internal {
            source: anyhow::anyhow!(
                "workflow `{workflow_key}` starts in `{}`, which it does not declare",
                graph.initial_state
            ),
        }
    })?;

    let instance_id = Uuid::now_v7();
    let year = Utc::now().year();
    let instance_ref = reference::allocate(transaction, request.tenant_id, RefKind::Instance, year)
        .await
        .map_err(reference_error)?;

    repo::insert_instance(
        transaction,
        &repo::NewInstance {
            id: instance_id,
            tenant_id: request.tenant_id,
            instance_ref: &instance_ref,
            workflow_definition_id: request.workflow_definition_id,
            document_id: request.document_id,
            business_key: request.business_key,
            current_state: &graph.initial_state,
            started_by: request.actor,
        },
    )
    .await
    .map_err(second_live_instance)?;

    write_variables(transaction, request, &graph, instance_id).await?;

    // **The instance's first row, and the reason the list starts with it.** A
    // history that began at the first *decision* would answer "how did this get
    // here" from halfway: the submit is how it got into the approval at all.
    // `from_state` is null because the initial state came from nowhere, and no
    // action names it because none was taken.
    history::record(
        &mut **transaction,
        &history::NewHistoryEntry {
            tenant_id: request.tenant_id,
            workflow_instance_id: instance_id,
            document_id: request.document_id,
            from_state: None,
            to_state: &graph.initial_state,
            action: None,
            task_id: None,
            comment: None,
            actor_user_id: request.actor,
            // Nobody stands in for anybody at the submit: the document's own
            // owner raised it, and a window redirects the approvals that follow
            // rather than the act of asking for them.
            on_behalf_of_user_id: None,
            // And nothing chose this state — it is the one the definition
            // starts in, reached without a transition and so without a
            // condition to evaluate.
            routing: None,
        },
    )
    .await?;

    let (document_status, after_commit, _) = enter(
        transaction,
        request.tenant_id,
        instance_id,
        request.document_id,
        &graph,
        initial,
        request.actor,
        request.context,
        request.evaluation,
    )
    .await?;

    Ok(Started {
        instance_id,
        instance_ref,
        document_status,
        after_commit,
    })
}

/// Where a transition came from, for the history row it writes.
///
/// **A struct rather than two more arguments**, because both are about the same
/// thing — the decision that moved the process — and both are absent together
/// for a transition that no decision drove. `Default` is that case, and naming
/// it is what stops a caller passing `None, None` and meaning nothing in
/// particular.
#[derive(Debug, Clone, Copy, Default)]
pub struct DecisionProvenance<'a> {
    /// The task the decision was recorded against, or the correction task a
    /// resubmit closed ([`close_open_task_for_resubmit`]).
    pub task_id: Option<Uuid>,
    /// Whose authority the actor was exercising, from that task's
    /// `delegated_from_user_id` ([#184] AC4, AC5).
    ///
    /// **Read off the task, never off the request.** Acting on somebody's
    /// behalf is something the server arranged — a window redirected the task,
    /// or its holder handed it over — so it is a fact about the row rather than
    /// a claim a caller can make. It reaches two places from here: the history
    /// row, which records the pair, and the `allowedBy` check, which measures
    /// this actor against the rule as the delegator as well as as themselves.
    ///
    /// [#184]: https://github.com/sujanto-gaws/kelir/issues/184
    pub on_behalf_of: Option<Uuid>,
    /// The reason given with it (FR-TASK-006,
    /// [#182](https://github.com/sujanto-gaws/kelir/issues/182)), already
    /// trimmed and bounded by
    /// [`domain::task::normalize_comment`][task_domain::normalize_comment].
    ///
    /// **`None` and `Some("")` are the same thing and only one of them is
    /// representable here**, which is what `requiresComment` above depends on:
    /// a caller who sent a box full of spaces has given no reason, and an edge
    /// that asks for one must not be satisfied by the space bar.
    pub comment: Option<&'a str>,
}

/// Closes the instance's open task before a resubmit fires, and answers its id
/// ([#667], **D-113** A).
///
/// A `RETURNED` state may declare a task for the owner's correction. Nothing
/// decides it: `RESUBMIT` is taken on the document, so the task stayed open
/// beside the next state's, and that state's `insert_task` answered 409, or,
/// into a state with no task, the instance kept an open task from a state it
/// had left. So the resubmit closes it here, `COMPLETED` with no action, and
/// writes one `workflow_task_history` row with `RESUBMIT` as its verb and the
/// status read under the lock as its old status. **No `approval_decisions`
/// row**: nothing was decided.
///
/// **Before [`fire`], in its transaction.** The next state's task is then the
/// instance's only open one, and a resubmit that `fire` refuses rolls the
/// closure back with it.
///
/// **What it locks.** The caller holds the instance, then the document and its
/// type. This takes the open task `FOR UPDATE`, after all three, as every task
/// path takes a task after its instance. A claim, a hand-off, a reassign or a
/// decision that arrives meanwhile waits for the instance, and then finds the
/// task closed.
///
/// `None` when the instance has no open task, which is JWSS §10's own
/// `RETURNED`: the document is with its author and nobody's queue holds it.
///
/// [#667]: https://github.com/sujanto-gaws/kelir/issues/667
pub async fn close_open_task_for_resubmit(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    instance_id: Uuid,
    actor: Option<Uuid>,
) -> Result<Option<Uuid>, AppError> {
    let Some(open) = task::lock_open_task_of_instance(transaction, tenant_id, instance_id).await?
    else {
        return Ok(None);
    };

    if task::close_for_resubmit(transaction, tenant_id, open.id, actor).await? == 0 {
        return Err(AppError::conflict(
            "this document's correction task changed while it was being resubmitted; \
             reload it and submit again",
        ));
    }

    task::record_task_history(
        transaction,
        tenant_id,
        &task::TaskHistoryEntry {
            task_id: open.id,
            instance_id,
            document_id: open.document_id,
            from: Some(open.status),
            to: TaskStatus::Completed,
            action: Some(TransitionAction::Resubmit.into()),
            comment: None,
            actor,
        },
    )
    .await?;

    Ok(Some(open.id))
}

/// What a decision produced.
///
/// **`to_state` is the edge the decision took; `current_state` and `outcome`
/// are where the instance ended** ([#1060]). They differ when `to_state` is a
/// service state whose `AUTO` edges [`enter`] follows: each hop writes its own
/// history row, and `current_state` and `outcome` are the last hop's, which is
/// what `workflow_instances.current_state` and `.outcome` hold as this
/// transaction leaves them. With no hop, `current_state` is `to_state`.
///
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
pub struct Fired {
    pub from_state: String,
    pub to_state: String,
    pub current_state: String,
    pub document_status: DocumentStatus,
    pub outcome: Option<InstanceOutcome>,
    /// What the projection left for the caller to write after its commit
    /// ([#1002](https://github.com/sujanto-gaws/kelir/issues/1002)).
    pub after_commit: document_status_service::AfterCommit,
}

/// Fires a transition on a locked instance.
///
/// The instance is already held by the caller (`lock_instance`), which is the
/// ordering rule this module keeps: **instance first, then task**.
///
/// The steps, and each of them is one statement or one call:
///
/// 1. Choose the transition — from `current_state`, matching `action`, first
///    whose `condition` holds, **fallback last** (S7, honoured by
///    [`Graph::candidates`]).
/// 2. Move the instance's state, compare-and-swap on the state the choice was
///    made against.
/// 3. Enter the new state: generate its task, or complete the instance.
/// 4. Project the document's status.
#[allow(
    clippy::too_many_arguments,
    reason = "a transition is what it is: an \
    instance, a state, an action, an actor, and the two contexts the definition \
    may read. Bundling them into a struct would name the same fields once more \
    and hide which of them the compare-and-swap depends on"
)]
pub async fn fire(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    instance_id: Uuid,
    document_id: Uuid,
    graph: &Graph,
    from_state: &str,
    action: TransitionAction,
    actor: Option<Uuid>,
    context: AssignmentContext,
    evaluation: &EvaluationContext,
    decision: DecisionProvenance<'_>,
) -> Result<Fired, AppError> {
    // **Choosing the edge, and keeping the working** (FR-WF-015, [#186]).
    //
    // S7's order comes from `Graph::candidates` — conditioned edges in document
    // order, the fallback last — and the first condition that holds wins. What
    // is new here is that the *evaluation* is kept: each condition actually
    // reached, with the boolean it produced, so the history row can answer why
    // this branch and not the other one. Edges after the winner are never
    // evaluated and are therefore absent rather than recorded as false.
    //
    // [#186]: https://github.com/sujanto-gaws/kelir/issues/186
    let mut routing: Vec<Value> = Vec::new();
    let mut selected = None;

    for transition in graph.candidates(from_state, action) {
        let Some(condition) = &transition.condition else {
            // The fallback. S7 put it last, so reaching it means every
            // condition before it was evaluated and none held.
            selected = Some(transition);
            break;
        };

        let outcome = evaluate_condition(condition, evaluation).map_err(|error| {
            // **The engine's own words go to the log and not to the caller.**
            // `EvaluationError::message` names operators and argument shapes;
            // `rad::evaluator` says it is diagnostic, and a routing expression
            // is the definition's rather than the caller's, so the refusal
            // names the edge and the log carries the rest.
            tracing::error!(
                workflow = %graph.workflow_key,
                from = %from_state,
                to = %transition.to,
                action = %action.as_db(),
                error = %error,
                "a transition condition could not be evaluated; the transition is refused"
            );

            unevaluable_condition(from_state, action, &transition.to)
        })?;

        routing.push(json!({
            "to": transition.to,
            "condition": condition,
            "outcome": outcome,
        }));

        if outcome {
            selected = Some(transition);
            break;
        }
    }

    let chosen = selected.ok_or_else(|| no_transition(graph, from_state, action, &routing))?;

    // **A delegate is measured against the rule as the person they stand in
    // for** (#184 AC5). `on_behalf_of` comes off the task, so an edge the
    // delegator was allowed to take is one their delegate may take, and an edge
    // neither of them satisfies is refused — delegation widens who may act and
    // never widens what may be done.
    //
    // **`allowedBy` authorizes; it does not select** (#226). The edge is chosen
    // by `condition` — S7, fallback last — and *then* the actor is checked
    // against it. Letting the check pick a different edge instead would mean an
    // approver silently taking a branch the definition did not point them at,
    // which is a worse failure than the refusal: a rejection routed as a return
    // reads as the approver's own decision.
    //
    // Refused as a 403 rather than a 422, and it is the same 403
    // `refuse_unless_theirs` gives one module over. Nothing about the request
    // is malformed — this caller may work tasks, and may work *this* task — so
    // what is wrong is who they are, not what they sent.
    if let Some(rule) = &chosen.allowed_by {
        let path = format!("transitions.{from_state}.{}.allowedBy", action.as_db());

        if !assignment::permits(
            transaction,
            tenant_id,
            rule,
            context,
            actor,
            decision.on_behalf_of,
            &path,
        )
        .await?
        {
            return Err(AppError::Forbidden);
        }
    }

    // **`requiresComment` is checked against the chosen edge, and after the
    // authorization** (JWSS §4.1; FR-TASK-006, #182). Against the *chosen* edge
    // for `allowedBy`'s reason one paragraph up: the definition marks an edge,
    // and `condition` is what picks between two of them — a caller cannot know
    // which they will land on, so neither the client nor the request type can
    // decide this and the engine is where it is decided.
    //
    // After the authorization because the two refusals disclose different
    // things. A 422 saying *this edge wants a reason* is feedback about the
    // payload, and offering it to somebody who may not take the edge at all
    // would answer a question they have not earned. The caller who may take it
    // gets the field-level refusal the screen already applied.
    if chosen.requires_comment && decision.comment.is_none() {
        return Err(task_domain::comment_required(from_state, action.as_db()));
    }

    let target = graph.state(&chosen.to).ok_or_else(|| AppError::Internal {
        source: anyhow::anyhow!(
            "transition to `{}` names a state the definition does not declare",
            chosen.to
        ),
    })?;

    let outcome = outcome_of(target);

    // **`is_final` is what ends the instance, not the outcome.** They were one
    // argument until a re-read found the gap: a final state mapping to a status
    // no outcome is derived from — `IN_REVIEW`, which the meta-schema permits —
    // produced an instance that stayed `RUNNING` in a state with no exits.
    // Nothing could move it, its document could never be transitioned by hand
    // (the seam refuses while a process is live), and it would hold the
    // one-live-instance index against that document forever. The outcome is
    // *information*; being final is the fact.
    let moved = repo::move_state(
        transaction,
        tenant_id,
        &repo::StateMove {
            id: instance_id,
            from: from_state,
            to: &chosen.to,
            final_state: target.is_final,
            outcome,
        },
        actor,
    )
    .await?;

    if moved == 0 {
        // Somebody else moved it between this transaction's locked read and
        // this statement — which `FOR UPDATE` makes unreachable through this
        // service and does not make unreachable through a future one. A 409
        // rather than a retry: the caller decided against a state the process
        // has left.
        return Err(AppError::conflict(
            "this process moved while the decision was being applied; \
             reload the task and decide again",
        ));
    }

    // Recorded after the move and before the new state is entered, so the row
    // exists whether or not entering succeeds — and inside the same transaction,
    // so it does not exist if the move is rolled back.
    history::record(
        &mut **transaction,
        &history::NewHistoryEntry {
            tenant_id,
            workflow_instance_id: instance_id,
            document_id,
            from_state: Some(from_state),
            to_state: &chosen.to,
            action: Some(action),
            task_id: decision.task_id,
            comment: decision.comment,
            actor_user_id: actor,
            on_behalf_of_user_id: decision.on_behalf_of,
            // **Absent where nothing was evaluated** (#186 AC5). An action that
            // leaves one unconditioned edge evaluated no condition, and an
            // empty array would record a deliberation that did not happen.
            routing: (!routing.is_empty()).then_some(Value::Array(routing)),
        },
    )
    .await?;

    // Beside the history row and in its transaction (ADR-0041): the event
    // exists exactly when the transition does.
    publish_transition(
        transaction,
        &Moved {
            tenant_id,
            instance_id,
            document_id,
            graph,
            from: from_state,
            to: &chosen.to,
            action,
            actor: outbox::Actor::user_or_system(actor),
        },
    )
    .await?;

    let (document_status, after_commit, ended) = enter(
        transaction,
        tenant_id,
        instance_id,
        document_id,
        graph,
        target,
        actor,
        context,
        evaluation,
    )
    .await?;

    Ok(Fired {
        from_state: from_state.to_owned(),
        to_state: chosen.to.clone(),
        current_state: ended.code.clone(),
        document_status,
        outcome: outcome_of(ended),
        after_commit,
    })
}

/// The outcome an instance holds in `state`, which every move writes with it.
///
/// The outcome is the definition's to say: a final state's
/// `mapsToDocumentStatus` is what ended the process, not the verb that reached
/// it. #178 AC4's rule, applied one field over. A state that is not final has
/// none.
fn outcome_of(state: &State) -> Option<InstanceOutcome> {
    if state.is_final {
        InstanceOutcome::from_document_status(&state.maps_to_document_status)
    } else {
        None
    }
}

/// Enters a state: its task, if it declares one, and the document's status.
///
/// **Both in the caller's transaction** ([#176] AC1, [#178] AC3). A state that
/// says it needs approval and a process with no task to approve it is a stalled
/// instance nobody is told about, and two transactions is how it happens.
///
/// **Returns the state it stopped in** ([#1060]): `state`, or the last state an
/// `AUTO` hop reached, which is the instance's `current_state` as this
/// transaction leaves it.
///
/// [#176]: https://github.com/sujanto-gaws/kelir/issues/176
/// [#1060]: https://github.com/sujanto-gaws/kelir/issues/1060
#[allow(
    clippy::too_many_arguments,
    reason = "same as `fire`: these are the \
    parts of a transition, and a struct would only rename them"
)]
async fn enter<'g>(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    instance_id: Uuid,
    document_id: Uuid,
    graph: &'g Graph,
    state: &'g State,
    actor: Option<Uuid>,
    context: AssignmentContext,
    evaluation: &EvaluationContext,
) -> Result<
    (
        DocumentStatus,
        document_status_service::AfterCommit,
        &'g State,
    ),
    AppError,
> {
    let mut current = state;
    let (mut status, mut after_commit) = enter_once(
        transaction,
        tenant_id,
        instance_id,
        document_id,
        graph,
        current,
        actor,
        context,
    )
    .await?;

    // **The service-task loop** ([#339] AC1). A state whose task is a service
    // task has nobody coming to decide it, so the engine takes its `AUTO` edge
    // here — in this transaction, which is what makes the whole advance one
    // atomic thing with the decision that reached it.
    for step in 0..MAX_AUTOMATIC_STEPS {
        let is_service = current
            .task
            .as_ref()
            .is_some_and(|spec| !spec.task_type.is_human());

        if !is_service {
            break;
        }

        let Some(next) = advance_automatically(
            transaction,
            tenant_id,
            instance_id,
            document_id,
            graph,
            current,
            actor,
            evaluation,
        )
        .await?
        else {
            break;
        };

        current = next;
        let (next_status, left) = enter_once(
            transaction,
            tenant_id,
            instance_id,
            document_id,
            graph,
            current,
            actor,
            context,
        )
        .await?;
        status = next_status;
        after_commit.absorb(left);

        if step + 1 == MAX_AUTOMATIC_STEPS {
            // **A loop of service states is refused, not run forever.** S6
            // catches a dead end and does not catch this: two service states
            // pointing at each other are both live and both exited. Refusing
            // rolls the whole advance back, which leaves the document where it
            // was — somewhere a person can act — rather than parked in the
            // middle of a definition's cycle.
            return Err(AppError::conflict(format!(
                "this workflow's automatic steps did not settle in {MAX_AUTOMATIC_STEPS} \
                 transitions, which means its service tasks route into one another in a \
                 loop; the document has not moved"
            )));
        }
    }

    Ok((status, after_commit, current))
}

/// How many `AUTO` transitions one entry may take before the definition is
/// treated as looping.
///
/// **A bound rather than a cycle detector**, and the difference is what it
/// costs to be wrong. A detector over the `AUTO` subgraph would refuse a
/// definition at publish and would have to be right about every path; a bound
/// refuses one *instance* at run time and is right about all of them. Sixteen
/// is far past any real chain of automatic steps and far short of a request
/// that appears to hang.
///
/// It is also architectures/01 §12.5's *recursion: hook-initiated actions carry
/// a depth counter; exceeding the limit aborts the chain*, applied to the one
/// recursion this engine has.
const MAX_AUTOMATIC_STEPS: usize = 16;

/// Takes a service state's `AUTO` edge, or `None` where it has none.
///
/// **`None` is not a failure** ([#339] AC3). A service state with no `AUTO` exit
/// is a definition that asked the product to do something and did not say what
/// comes next; the instance stays where it is, with its status projected, which
/// is a state a person can still act on through the document's own surfaces.
/// The alternative — refusing the transition that reached it — would roll back
/// somebody's approval because a *later* state was misconfigured.
///
/// **A guard that refuses is a refusal of the whole advance**, which is LHCS
/// §5.1's *chain stops, the transaction rolls back*. That is the opposite
/// direction from the paragraph above and deliberately so: a guard said no, and
/// a guard saying no is the definition working.
#[allow(
    clippy::too_many_arguments,
    reason = "the same parts `enter` carries, for the same reason"
)]
async fn advance_automatically<'g>(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    instance_id: Uuid,
    document_id: Uuid,
    graph: &'g Graph,
    state: &State,
    actor: Option<Uuid>,
    evaluation: &EvaluationContext,
) -> Result<Option<&'g State>, AppError> {
    // **This hop's context, not the decision's** (#758): a condition reading
    // `document.status` here reads `state`'s status.
    let evaluation = &evaluation.leaving(state);
    let mut routing: Vec<Value> = Vec::new();
    let mut selected = None;

    // The same S7 order `fire` uses — conditioned edges in document order, the
    // fallback last — through the same `candidates`, so an automatic edge is
    // chosen by the rule a decided one is.
    for transition in graph.candidates(&state.code, TransitionAction::Auto) {
        let Some(condition) = &transition.condition else {
            selected = Some(transition);
            break;
        };

        let outcome = evaluate_condition(condition, evaluation).map_err(|error| {
            tracing::error!(
                workflow = %graph.workflow_key,
                from = %state.code,
                to = %transition.to,
                error = %error,
                "an automatic transition's condition could not be evaluated"
            );

            unevaluable_condition(&state.code, TransitionAction::Auto, &transition.to)
        })?;

        routing.push(json!({
            "to": transition.to,
            "condition": condition,
            "outcome": outcome,
        }));

        if outcome {
            selected = Some(transition);
            break;
        }
    }

    let Some(chosen) = selected else {
        // Every conditioned edge was false, or there were none at all. Recorded
        // rather than silent: a service task that did nothing because its
        // routing did not hold is exactly the thing somebody will have to
        // explain later.
        tracing::info!(
            workflow = %graph.workflow_key,
            state = %state.code,
            evaluated = routing.len(),
            "a service task has no automatic transition to take; the instance stays here"
        );

        return Ok(None);
    };

    let target = graph.state(&chosen.to).ok_or_else(|| AppError::Internal {
        source: anyhow::anyhow!(
            "automatic transition to `{}` names a state the definition does not declare",
            chosen.to
        ),
    })?;

    // **The guards, before the move** (LHCS §5.1, JWSS §7). A `REJECT` returns
    // an error and this transaction rolls back, so a refused guard leaves the
    // document exactly where the decision that reached this state put it.
    run_transition_guards(
        transaction,
        tenant_id,
        document_id,
        graph,
        instance_id,
        state,
        chosen,
        target,
        actor,
        evaluation,
    )
    .await?;

    let outcome = outcome_of(target);

    let moved = repo::move_state(
        transaction,
        tenant_id,
        &repo::StateMove {
            id: instance_id,
            from: &state.code,
            to: &chosen.to,
            final_state: target.is_final,
            outcome,
        },
        actor,
    )
    .await?;

    if moved == 0 {
        return Err(AppError::conflict(
            "this process moved while an automatic step was being applied",
        ));
    }

    history::record(
        &mut **transaction,
        &history::NewHistoryEntry {
            tenant_id,
            workflow_instance_id: instance_id,
            document_id,
            from_state: Some(&state.code),
            to_state: &chosen.to,
            action: Some(TransitionAction::Auto),
            // No task and no comment: nobody decided this, which is the whole
            // of what a service task is.
            task_id: None,
            comment: None,
            // The actor is whoever's action reached the service state, carried
            // so the trail attributes the automatic step to the decision that
            // caused it rather than to nobody.
            actor_user_id: actor,
            on_behalf_of_user_id: None,
            routing: (!routing.is_empty()).then_some(Value::Array(routing)),
        },
    )
    .await?;

    // **The engine's, not the person's.** The history row carries the actor
    // whose decision reached this state, so the trail explains the step; the
    // event says who performed it, and nobody did (EES §2's `WORKFLOW_ENGINE`).
    publish_transition(
        transaction,
        &Moved {
            tenant_id,
            instance_id,
            document_id,
            graph,
            from: &state.code,
            to: &chosen.to,
            action: TransitionAction::Auto,
            actor: outbox::Actor::WorkflowEngine,
        },
    )
    .await?;

    Ok(Some(target))
}

/// One committed move, as [`publish_transition`] records it.
struct Moved<'a> {
    tenant_id: Uuid,
    instance_id: Uuid,
    document_id: Uuid,
    graph: &'a Graph,
    from: &'a str,
    to: &'a str,
    action: TransitionAction,
    actor: outbox::Actor,
}

/// Writes the `Workflow.Transitioned` event for a move just recorded in the
/// history (ADR-0041 §2).
///
/// **Called after `history::record`, in the same transaction**, and only from
/// the two places a transition happens. The start is not a transition — its
/// history row has no `from_state` and no action — and writes no event.
///
/// - `aggregateType` `WORKFLOW_INSTANCE`, `aggregateId` the instance: the event
///   is about the process, and the document is in the payload.
/// - `sequence` is the history row's position in the instance's history, which
///   is monotonic per instance by construction and 1-based as EES requires.
/// - The payload is EES §4.1's `Workflow.*` profile — `action` is the profile's
///   own field, set — plus `fromState` and `toState`. **No form data** (§4.2):
///   a consumer that needs it calls back with its own authorization.
/// - `correlationId` is the instance. Nothing upstream of the engine carries a
///   request id to propagate, and the instance is the id the before-chain
///   already hands handlers as theirs, so a guard's run and the after-chain's
///   runs on the same process read the same value.
async fn publish_transition(
    transaction: &mut sqlx::PgTransaction<'_>,
    moved: &Moved<'_>,
) -> Result<(), AppError> {
    let sequence =
        history::position_of_latest(transaction, moved.tenant_id, moved.instance_id).await?;

    outbox::write(
        transaction,
        &outbox::NewEvent {
            tenant_id: moved.tenant_id,
            aggregate_type: outbox::AggregateType::WorkflowInstance,
            aggregate_id: moved.instance_id,
            event_type: outbox::WORKFLOW_TRANSITIONED,
            sequence: Some(sequence),
            correlation_id: moved.instance_id.to_string(),
            causation_id: None,
            actor: moved.actor,
            payload: json!({
                "instanceId": moved.instance_id,
                "workflowKey": moved.graph.workflow_key,
                "workflowRevision": moved.graph.revision,
                "documentId": moved.document_id,
                "state": moved.to,
                "taskId": null,
                "assigneeUserId": null,
                "action": moved.action.as_db(),
                "fromState": moved.from,
                "toState": moved.to,
            }),
        },
    )
    .await?;

    Ok(())
}

/// One transition's `guards`, run as `before_workflow_transition`.
///
/// **A guard's `targetStatus` is `target`'s `mapsToDocumentStatus`**, the
/// platform status LHCS §4 asks for, and not `chosen.to`, which is a state
/// code ([#679]). It is what `after_hooks` gives an after-hook on the same
/// transition, so a guard and an after-hook read one value for it, and
/// `after_hooks`' `a_guard_and_an_after_hook_read_one_transition` holds the
/// two payload builders to it ([#759]). `target`
/// is the state [`advance_automatically`] has already resolved and moves to,
/// so the guard is judged against the move that is made, and the value is
/// given even when it equals `currentStatus`, as the after-chain gives it.
///
/// **Its `documentTypeKey` is the type's stored `type_code`** ([#755]),
/// read from the evaluation's `document.documentTypeKey`. `after_hooks` gives
/// an after-hook the same value from `hook_subject`, so the two chains read
/// one key here too; the same test pins it.
///
/// [#679]: https://github.com/sujanto-gaws/kelir/issues/679
/// [#755]: https://github.com/sujanto-gaws/kelir/issues/755
/// [#759]: https://github.com/sujanto-gaws/kelir/issues/759
#[allow(
    clippy::too_many_arguments,
    reason = "the payload's own fields, assembled where they are known"
)]
async fn run_transition_guards(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    document_id: Uuid,
    graph: &Graph,
    instance_id: Uuid,
    from: &State,
    chosen: &super::super::domain::Transition,
    target: &State,
    actor: Option<Uuid>,
    evaluation: &EvaluationContext,
) -> Result<(), AppError> {
    // **Four sources merged into one chain** is §12.4's whole shape, and this
    // is where two of them meet: the registry's entries for this document type
    // (and the tenant-wide ones, which is what a null `document_type_id`
    // means), and the definition's own `guards`. Reading the registry even when
    // the definition declares nothing is deliberate — a tenant-wide policy that
    // only applied to transitions that already had a guard would be a policy
    // for the definitions that needed it least.
    let document_type_id = evaluation
        .document
        .get("documentTypeId")
        .and_then(Value::as_str)
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(Uuid::nil);

    let registry = hook::repository::registry_chain(
        transaction,
        tenant_id,
        document_type_id,
        hook::BEFORE_WORKFLOW_TRANSITION,
    )
    .await?;

    let chain = hook::service::merge(registry, chosen.guards.clone());

    if chain.is_empty() {
        return Ok(());
    }

    let metadata = hook::repository::metadata_of(transaction, tenant_id, document_id).await?;
    let transition_ref =
        hook::service::transition_ref(&graph.workflow_key, graph.revision, &from.code, &chosen.to);
    let mut invocation = guard_invocation(
        tenant_id,
        document_id,
        graph,
        instance_id,
        from,
        chosen,
        target,
        actor,
        evaluation,
        metadata,
    );

    let outcome = hook::service::run_before_chain(
        transaction,
        &RuleEvaluator::new(),
        &chain,
        &mut invocation,
        Some(&transition_ref),
    )
    .await?;

    if outcome.modified {
        // **Not yet applied, and refused rather than dropped.** LHCS §5.1 makes
        // the engine replace the payload *and re-validate it against the form's
        // own schema*; writing `documents.form_data_json` from here without
        // that re-validation would store data the document's definition has not
        // seen — which is the Tamper-Proof Pattern's failure with the hook in
        // place of the browser. The write goes in beside the submit path's
        // `secure_payload`, and until it does a `MODIFY` is a refusal that says
        // so.
        return Err(AppError::conflict(
            "a guard on this transition returned MODIFY, and applying a modified payload \
             needs the re-validation JFSS S8.1 requires; this build refuses it rather than \
             storing data the form has not checked",
        ));
    }

    Ok(())
}

/// The LHCS §4 payload [`run_transition_guards`] hands each guard.
///
/// **Pure** ([#759]), so its fields are pinned by unit tests rather than only
/// through a guard that reports what it was given:
/// `a_guards_target_status_and_type_key_are_the_transitions` in this file,
/// and `a_guard_and_an_after_hook_read_one_transition` in `after_hooks`, which
/// holds the two chains to one value for each field they share.
///
/// [#759]: https://github.com/sujanto-gaws/kelir/issues/759
#[allow(
    clippy::too_many_arguments,
    reason = "the payload's own fields, assembled where they are known"
)]
pub(super) fn guard_invocation<'a>(
    tenant_id: Uuid,
    document_id: Uuid,
    graph: &Graph,
    instance_id: Uuid,
    from: &'a State,
    chosen: &super::super::domain::Transition,
    target: &'a State,
    actor: Option<Uuid>,
    evaluation: &'a EvaluationContext,
    metadata: Value,
) -> hook::Invocation<'a> {
    let context = hook::service::workflow_context(
        &graph.workflow_key,
        graph.revision,
        instance_id,
        &from.code,
        &from.code,
        &chosen.to,
        TransitionAction::Auto.as_db(),
    );

    hook::Invocation {
        hook_name: hook::BEFORE_WORKFLOW_TRANSITION,
        stage: hook::Stage::Transition,
        // Overwritten per entry by the runner; the chain here is one source.
        source: hook::Source::Workflow,
        tenant_id,
        document_id,
        // **The type's stored `type_code`** (#755): `document.documentTypeKey`,
        // which `document_facts` builds from the value `hook_subject` gives the
        // after-chain, so a guard and an after-hook read one key. It read
        // `typeCode`, which nothing set, and every guard was given `""`.
        document_type_key: evaluation
            .document
            .get("documentTypeKey")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        // **The source state's status** (#758): LHCS §4's *status before the
        // action*, and an automatic step's action starts in `from`. The
        // evaluation's `document.status` is the decision's, built before any
        // automatic step, so every hop of a chain read the status the decision
        // started from. Read from `from`, it agrees with the payload's own
        // `workflowContext.state` and `transition.from`.
        current_status: Some(from.maps_to_document_status.as_str()),
        target_status: Some(target.maps_to_document_status.as_str()),
        actor_user_id: actor,
        form_data: evaluation.form_data.clone(),
        metadata,
        workflow_context: context,
        subject: Value::Null,
        config: json!({}),
        correlation_id: instance_id,
    }
}

/// Enters a state: its task, if it declares one that a person performs, and the
/// document's status.
///
/// **Both in the caller's transaction** ([#176] AC1, [#178] AC3). A state that
/// says it needs approval and a process with no task to approve it is a stalled
/// instance nobody is told about, and two transactions is how it happens.
///
/// [#176]: https://github.com/sujanto-gaws/kelir/issues/176
#[allow(
    clippy::too_many_arguments,
    reason = "same as `fire`: these are the \
    parts of a transition, and a struct would only rename them"
)]
async fn enter_once(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    instance_id: Uuid,
    document_id: Uuid,
    graph: &Graph,
    state: &State,
    actor: Option<Uuid>,
    context: AssignmentContext,
) -> Result<(DocumentStatus, document_status_service::AfterCommit), AppError> {
    // **A service task writes no task row** ([#339] AC2), which is the defect
    // this issue is really about: before it, a `SERVICE_TASK` generated a human
    // task that sat in somebody's inbox waiting for a person who was not
    // coming. `enter`'s loop is what moves the instance past this state.
    if let Some(spec) = state.task.as_ref().filter(|spec| spec.task_type.is_human()) {
        let path = format!("states.{}.task.assignment", state.code);

        // **A `dueInHours` no interval can hold leaves the task without a
        // deadline rather than failing the transition** (FR-WF-011, [#185]).
        // The value comes from a published definition, so the person it would
        // fail is whoever happened to submit the next document — **D-24**'s
        // direction, applied to a field that decorates an approval rather than
        // deciding it. The warning is what stops the drop being silent.
        //
        // [#185]: https://github.com/sujanto-gaws/kelir/issues/185
        let due = spec.due_in_seconds();

        if due.is_none() && spec.due_in_hours.is_some() {
            tracing::warn!(
                state = %state.code,
                task = %spec.task_definition_key,
                due_in_hours = ?spec.due_in_hours,
                "a task's `dueInHours` is not a duration this engine can stamp; \
                 the task is created with no due date"
            );
        }

        let resolved =
            assignment::resolve(transaction, tenant_id, &spec.assignment, context, &path).await?;

        // The roles that decide the task, held like the one it is offered to,
        // so a role delete cannot strand it by naming only its edges (#509).
        assignment::hold_deciding_roles(
            transaction,
            tenant_id,
            graph
                .transitions
                .iter()
                .filter(|edge| edge.from == state.code)
                .filter_map(|edge| {
                    let rule = edge.allowed_by.as_ref()?;
                    let path = format!(
                        "transitions.{}.{}.allowedBy",
                        edge.from,
                        edge.action.as_db()
                    );

                    Some((path, rule))
                }),
        )
        .await?;

        // **And a task nobody could ever decide is not raised** (#765,
        // D-141 E): one decision edge that resolves for this document is
        // enough, and none refuses the transition. The submit, the resubmit
        // and a decision all raise their task here, so all three ask it here.
        assignment::refuse_unless_an_edge_resolves(
            transaction,
            tenant_id,
            context,
            graph.actions_from(&state.code),
        )
        .await?;

        let year = Utc::now().year();
        let task_ref = reference::allocate(transaction, tenant_id, RefKind::Task, year)
            .await
            .map_err(reference_error)?;

        let task_id = Uuid::now_v7();

        task::insert_task(
            transaction,
            &task::NewTask {
                id: task_id,
                tenant_id,
                task_ref: &task_ref,
                workflow_instance_id: instance_id,
                document_id,
                task_definition_key: &spec.task_definition_key,
                task_name: &spec.task_name,
                task_type: spec.task_type.as_db(),
                priority: &spec.priority,
                assignee_user_id: resolved.assignee_user_id,
                candidate_role_id: resolved.candidate_role_id,
                candidate_department_id: resolved.candidate_department_id,
                // Set when a window redirected this task and null otherwise, in
                // the statement that writes the assignee it explains (#184 AC2).
                delegated_from_user_id: resolved.delegated_from_user_id,
                // A duration, not an instant: the statement adds it to the
                // database's `now()`, which is the clock #185 AC4 asks to be
                // named. `None` for a state that declares no window, and for a
                // `dueInHours` no interval can hold — see below.
                due_in_seconds: due,
                created_by: actor,
            },
        )
        .await
        .map_err(second_open_task)?;

        task::record_task_history(
            transaction,
            tenant_id,
            &task::TaskHistoryEntry {
                task_id,
                instance_id,
                document_id,
                from: None,
                to: if resolved.assignee_user_id.is_some() {
                    TaskStatus::Assigned
                } else {
                    TaskStatus::Created
                },
                action: None,
                comment: None,
                actor,
            },
        )
        .await?;

        // **Told in this transaction, so nobody hears about a task that did not
        // survive** (#251 AC3). `notify` returns its error and this `?` carries
        // it, which is `activity::record`'s rule one module over — and it is
        // load-bearing in both directions here: a rolled-back submit that had
        // already told an approver would send them to a task that is not there.
        //
        // **From `resolved`, which is where #251 AC4 is discharged.** That
        // struct is what `insert_task` wrote as the task's own holder, so a
        // delegation window that redirected the task redirects the notification
        // with it, without this call knowing that windows exist. Re-resolving
        // the definition's named assignee here is the defect AC4 names, and the
        // only way to write it is to go and ask for something this scope
        // already has.
        notify_the_task_reached(
            transaction,
            tenant_id,
            &TaskArrival {
                task_id,
                instance_id,
                document_id,
                task_name: &spec.task_name,
                assignee_user_id: resolved.assignee_user_id,
                candidate_role_id: resolved.candidate_role_id,
                candidate_department_id: resolved.candidate_department_id,
                actor,
            },
        )
        .await?;
    }

    project_document_status(
        transaction,
        tenant_id,
        document_id,
        &state.maps_to_document_status,
        graph,
        actor,
    )
    .await
}

/// One task's arrival, as [`notify_the_task_reached`] needs it.
///
/// Every field comes from the row just written rather than from the definition,
/// which is [#251] AC4 in the type: there is no `assignment` here to re-resolve,
/// so a delegation cannot be lost by resolving it twice.
///
/// [#251]: https://github.com/sujanto-gaws/kelir/issues/251
struct TaskArrival<'a> {
    task_id: Uuid,
    instance_id: Uuid,
    document_id: Uuid,
    task_name: &'a str,
    assignee_user_id: Option<Uuid>,
    candidate_role_id: Option<Uuid>,
    candidate_department_id: Option<Uuid>,
    actor: Option<Uuid>,
}

/// Tells whoever a new task has reached ([#251] AC2, AC4).
///
/// # Three shapes, and the middle one is the decision
///
/// * **Assigned to a person** — one notification, to them. That person is the
///   task's holder, so a delegation window has already been applied.
/// * **Offered to a role** — one notification per current holder (**D-48**).
///   `service::role_recipients` carries the argument; the short version is that
///   a role task reaches everybody the inbox offers it to, and notifying nobody
///   until somebody claims it would leave the commonest approval shape in this
///   product silent.
/// * **Neither** — nothing. A task with no assignee and no candidate role
///   reached nobody, and a notification would have no recipient to name.
///
/// **The actor is not excluded.** A person who submits a document whose first
/// task resolves to `OWNER` is told about their own task, and that is right:
/// they did not create the task, the engine did, and *what is waiting for me*
/// is the question the centre answers. The decision path takes the opposite
/// view and says why there.
async fn notify_the_task_reached(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    arrival: &TaskArrival<'_>,
) -> Result<(), AppError> {
    let recipients = match (arrival.assignee_user_id, arrival.candidate_role_id) {
        (Some(assignee), _) => vec![assignee],
        (None, Some(role_id)) => {
            notification::service::role_recipients(
                transaction,
                tenant_id,
                role_id,
                arrival.candidate_department_id,
            )
            .await?
        }
        (None, None) => Vec::new(),
    };

    let body = format!(
        "{} is waiting for you. Open your inbox to act on it.",
        arrival.task_name
    );

    for recipient in recipients {
        notification::service::notify(
            transaction,
            &notification::service::Telling {
                tenant_id,
                recipient_user_id: recipient,
                document_id: Some(arrival.document_id),
                workflow_instance_id: Some(arrival.instance_id),
                task_id: Some(arrival.task_id),
                notification_type: notification::domain::NotificationType::TaskAssigned,
                title: arrival.task_name,
                body: &body,
                actor: arrival.actor,
            },
        )
        .await?;
    }

    Ok(())
}

/// Writes the document's status from the state the process is in ([#178]).
///
/// **The map is `mapsToDocumentStatus` in the definition and nothing else.** If
/// this function ever grows a `match` from a state code to a status, AC4 has
/// been broken — *a new workflow must not need a backend change to say what its
/// states mean for a document*.
///
/// It is an unconditional `UPDATE` rather than a compare-and-swap, and that is
/// the one place in this module where that is right: the instance's state has
/// just been moved under a lock by a compare-and-swap, and this write is that
/// decision being projected. Guarding it on the document's previous status would
/// make the projection fail when the document is where the workflow says it
/// should be — a conflict with itself.
async fn project_document_status(
    transaction: &mut sqlx::PgTransaction<'_>,
    tenant_id: Uuid,
    document_id: Uuid,
    maps_to: &str,
    graph: &Graph,
    actor: Option<Uuid>,
) -> Result<(DocumentStatus, document_status_service::AfterCommit), AppError> {
    let status = parse_document_status(maps_to).ok_or_else(|| AppError::Internal {
        source: anyhow::anyhow!(
            "workflow `{}` maps a state to `{maps_to}`, which is not a document status",
            graph.workflow_key
        ),
    })?;

    // **Through the document module's service, not its repository** — which is
    // what keeps this engine ignorant of what a document may be *about*
    // ([#255](https://github.com/sujanto-gaws/kelir/issues/255) AC6). A document
    // that carries a master-data change settles it there, in this transaction;
    // nothing here knows that master data exists, and no `match` on entity type
    // is reachable from this module.
    let after_commit = document_status_service::project_from_workflow(
        transaction,
        tenant_id,
        document_id,
        status,
        actor,
    )
    .await?;

    Ok((status, after_commit))
}

/// Computes and stores the instance's variables (FR-WF-014, [#175] AC2).
///
/// A `source` is JSON Logic over §6.1's context, evaluated through
/// `rad::evaluator` — **the same engine as everything else**, which is **D-10**
/// stated one more time: a second dialect on the surface that decides who
/// approves an invoice would throw away the parity D-10 was bought for.
///
/// **A `source` that cannot be evaluated leaves the variable unset**, rather
/// than failing the submit. That is **D-24**'s answer to the same question — an
/// average over zero rows fails before the first keystroke — applied here: a
/// document submitted at the moment a `source` cannot be computed would be a
/// document whose approval never starts, and the failure would land on somebody
/// who did nothing wrong. **So does a value its `dataType` cannot hold**
/// ([#824]; [`variable_values`]).
///
/// [#824]: https://github.com/sujanto-gaws/kelir/issues/824
async fn write_variables(
    transaction: &mut sqlx::PgTransaction<'_>,
    request: &StartRequest<'_>,
    graph: &Graph,
    instance_id: Uuid,
) -> Result<(), AppError> {
    if graph.variables.is_empty() {
        return Ok(());
    }

    // `variables` is empty here and cannot be otherwise: this *is* the step that
    // computes them, so a `source` reading another variable would be reading a
    // value that does not exist yet. JWSS gives no ordering between variable
    // declarations, so there is no correct order in which it could.
    let values = variable_values(graph, &request.evaluation.as_json());

    repo::insert_variables(
        transaction,
        request.tenant_id,
        instance_id,
        &values,
        request.actor,
    )
    .await?;

    Ok(())
}

/// The rows [`write_variables`] stores, as `(key, dataType, value)`.
///
/// **A value its `dataType` cannot hold leaves the variable unset** ([#824],
/// the product owner's ruling of 2026-12-10, recorded on the issue), as a
/// `source` that cannot be evaluated does. An object into a `STRING`, or the `null` of a form field
/// left empty into a `NUMBER`, refused the whole submit as
/// `WRONG_VARIABLE_TYPE`, which is D-24's failure on somebody who did nothing
/// wrong; no publish check can see a `null` coming. The variable is skipped,
/// its siblings are kept, and a condition reads it as `null`.
/// [`write_variable`](super::super::domain::instance::write_variable) stays
/// strict, so what is stored is always what the declaration says.
///
/// **The log names the variable, the workflow and the `dataType`, never the
/// value**: the value is the document's own data.
///
/// [#824]: https://github.com/sujanto-gaws/kelir/issues/824
fn variable_values(graph: &Graph, context: &Value) -> Vec<(String, String, String)> {
    // One evaluator for the whole set, which is what `RuleEvaluator::new`'s own
    // documentation asks for: it holds the operator table, and building one per
    // variable would rebuild that table per variable.
    let evaluator = RuleEvaluator::new();
    let mut values = Vec::new();

    for declaration in &graph.variables {
        let Some(source) = &declaration.source else {
            // Declared with no source: nothing computes it at start, and a
            // transition action will when there are transition actions. Storing
            // an empty row for it would be a variable whose value is a lie.
            continue;
        };

        let Ok(value) = evaluator.evaluate(source, context) else {
            tracing::warn!(
                variable = %declaration.key,
                workflow = %graph.workflow_key,
                "a workflow variable's source could not be evaluated at instance start; \
                 the variable is unset"
            );
            continue;
        };

        let Ok(stored) = super::super::domain::instance::write_variable(
            &declaration.key,
            &value,
            &declaration.data_type,
        ) else {
            tracing::warn!(
                variable = %declaration.key,
                workflow = %graph.workflow_key,
                data_type = %declaration.data_type,
                "a workflow variable's source answered a value its dataType cannot hold at \
                 instance start; the variable is unset"
            );
            continue;
        };

        values.push((
            declaration.key.clone(),
            declaration.data_type.clone(),
            stored,
        ));
    }

    values
}

/// Whether a transition's condition holds (FR-WF-015, [#186] AC1, AC3).
///
/// **Through [`RuleEvaluator`] and nothing else.** A condition is the same kind
/// of expression as a form's, against different data, and **D-10** bought
/// Polyglot Parity by there being one evaluator on both sides. A second one
/// here would lose it on the surface that decides who approves an invoice —
/// which is [#186]'s own warning, and the reason this function is three lines
/// rather than a parser.
///
/// # A condition that cannot be evaluated stops the transition
///
/// **This reverses what this function used to do, and the reversal is the
/// item.** It returned `false` on an evaluation failure, so an unevaluable
/// condition fell through to the fallback S7 puts last. The reasoning was that
/// an approval nobody can decide is worse than one that takes the safe branch —
/// and it is wrong in the way [#186] AC3 names: *a workflow that routes wrongly
/// on a bad expression is worse than one that refuses to move.* The fallback is
/// not a safe branch. It is a different branch, chosen because the intended one
/// broke, and the process then continues as though the routing rule had been
/// consulted and had said no. Nothing anywhere records that it never ran.
///
/// The refusal is loud, names the edge, and leaves the instance where it was.
///
/// **A non-boolean result is `false`, and that is not the same case.** JSON
/// Logic is truthy-typed and an expression that evaluates cleanly to `0` or
/// `""` has told us something; only a failure to evaluate at all is unknown.
///
/// **It is also not [`write_variables`]'s rule, deliberately.** A `source` that
/// cannot be computed leaves a variable unset and lets the submit through
/// (**D-24**) — that happens at instance start, before anybody is waiting, and
/// the cost is a missing value. This decides *where an approval goes*, with a
/// person holding the task.
///
/// [#186]: https://github.com/sujanto-gaws/kelir/issues/186
fn evaluate_condition(
    condition: &Value,
    evaluation: &EvaluationContext,
) -> Result<bool, crate::modules::rad::evaluator::EvaluationError> {
    RuleEvaluator::new()
        .evaluate(condition, &evaluation.as_json())
        .map(|value| value.as_bool().unwrap_or(false))
}

/// Refuses a transition whose condition could not be evaluated ([#186] AC3).
///
/// **A 422, and the same shape `assignment::unresolvable` uses.** Nothing the
/// caller sent is wrong: the definition names an expression that does not run
/// against this document, which is a property of the stored configuration. So
/// the path points at the *definition's* transition and the message names the
/// edge, because "the condition failed" tells an administrator nothing they can
/// act on.
///
/// The evaluator's own diagnostic is deliberately absent — it names operators
/// and argument shapes, `rad::evaluator` calls it log-only, and the person
/// holding the task is not the person who can fix it.
///
/// [#186]: https://github.com/sujanto-gaws/kelir/issues/186
fn unevaluable_condition(from_state: &str, action: TransitionAction, to: &str) -> AppError {
    AppError::validation(vec![ValidationDetail::new(
        format!("transitions.{from_state}.{}.condition", action.as_db()),
        "condition",
        "CONDITION_UNEVALUABLE",
        format!(
            "the condition on the {} transition from `{from_state}` to `{to}` could not be \
             evaluated against this document, so the process is left where it is rather than \
             sent down a branch its routing rule never chose. An administrator can see the \
             expression in the workflow definition; the engine's diagnostic is in the server log",
            action.as_db()
        ),
    )])
}

fn parse_document_status(value: &str) -> Option<DocumentStatus> {
    // Round-tripped rather than mapped: `from_db` falls back to `Draft` for an
    // unknown value, which would silently turn a typo in a definition into a
    // document sent back to draft. Checking the spelling survives the round trip
    // is what turns that into the internal error it is.
    let parsed = DocumentStatus::from_db(value);

    (parsed.as_db() == value).then_some(parsed)
}

/// Refuses a move with nowhere to go, and says which kind of nowhere ([#186] AC4).
///
/// **Three situations, and a person needs to tell them apart.** The state is
/// final and nothing leaves it; the action does not apply here at all; or the
/// action applies and **every condition on it was false with no fallback
/// declared**. The third is the one conditional routing creates, and it is the
/// one an administrator has to recognise: the definition has a gap, and the
/// instance is sitting still because of it rather than because somebody asked
/// for the wrong thing.
///
/// AC4 asks that such a failure be *visible*. It is a refusal rather than a
/// silent no-op, it names how many conditions were tried, and the trail is
/// logged — a stalled process nobody is told about is the failure mode this
/// item most easily creates.
///
/// [#186]: https://github.com/sujanto-gaws/kelir/issues/186
fn no_transition(
    graph: &Graph,
    from_state: &str,
    action: TransitionAction,
    routing: &[Value],
) -> AppError {
    let available: Vec<&str> = graph
        .actions_from(from_state)
        .into_iter()
        .map(|transition| transition.action.as_db())
        .collect();

    if !routing.is_empty() {
        let trail = Value::Array(routing.to_vec());

        tracing::warn!(
            workflow = %graph.workflow_key,
            from = %from_state,
            action = %action.as_db(),
            evaluated = routing.len(),
            routing = %trail,
            "every condition on this action was false and the definition declares no \
             fallback; the process was not moved"
        );
    }

    let message = if available.is_empty() {
        format!("`{from_state}` is final; nothing moves the process from there")
    } else if routing.is_empty() {
        format!(
            "`{from_state}` has no {} transition. From here: {}",
            action.as_db(),
            available.join(", ")
        )
    } else {
        // The gap conditional routing creates: edges exist, every one of them
        // was consulted, none applied, and the definition names no default.
        format!(
            "`{from_state}` has {} {} transition(s) and the condition on every one of them \
             was false, with no fallback declared — so this workflow says nothing about what \
             should happen to this document here. The process was not moved",
            routing.len(),
            action.as_db()
        )
    };

    AppError::validation(vec![ValidationDetail::new(
        "action",
        "transition",
        "NO_SUCH_TRANSITION",
        message,
    )])
}

/// The refusal of a binding that names no workflow definition of the caller's
/// tenant ([#774](https://github.com/sujanto-gaws/kelir/issues/774)).
///
/// **One text whether the definition is another tenant's or nobody's**, and it
/// quotes the bound id and nothing read from the row: not its key, name,
/// version or status, nor its tenant. The server log keeps both tenants
/// (`definition_of_instance`).
fn not_found(workflow_definition_id: Uuid) -> AppError {
    AppError::validation(vec![ValidationDetail::new(
        "documentTypeId",
        "reference",
        "WORKFLOW_NOT_FOUND",
        format!(
            "this document type's workflow binding names workflow definition \
             `{workflow_definition_id}`, which this tenant does not have; no approval can \
             be started against it. Bind the type to a published revision of this tenant"
        ),
    )])
}

/// [`start`]'s refusal of a revision it cannot start on: `status` is the
/// revision's status, or `deleted`. One 422 for both, at `documentTypeId`,
/// because what the administrator does about either is the same: bind the
/// type to a published revision.
fn not_published(workflow_key: &str, status: &str) -> AppError {
    AppError::validation(vec![ValidationDetail::new(
        "documentTypeId",
        "reference",
        "WORKFLOW_NOT_PUBLISHED",
        format!(
            "this document type routes to workflow `{workflow_key}`, which is {status} \
             rather than published; no approval can be started against it. Bind the \
             type to a published revision"
        ),
    )])
}

/// Turns the partial unique index on live instances into the refusal
/// [#178](https://github.com/sujanto-gaws/kelir/issues/178) AC1 asks for.
///
/// The service refuses a second instance after reading, with a message; this is
/// the layer under it, and it is what makes the refusal true when two submits
/// arrive at once. Coding standard §2.5 requires such a layer to be exercised or
/// declared, and `workflow_seam.rs` reaches it by holding the document's lock in
/// one transaction while the second submit blocks on it.
fn second_live_instance(error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => AppError::conflict(
            "this document already has a live approval; a second one would mean two \
             processes deciding one document",
        ),
        _ => error.into(),
    }
}

/// Turns the one-open-task-per-instance index into a refusal rather than a 500.
///
/// It should be unreachable: an instance is in one state and a state declares at
/// most one task. It is mapped anyway because "unreachable" is a claim about
/// code that has not been written yet — FR-WF-016 is the requirement that would
/// make it reachable, and this is the message whoever schedules it should see.
fn second_open_task(error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => AppError::conflict(
            "this process already has an open task; Kelir runs approvals \
             sequentially (FR-WF-016 is unscheduled)",
        ),
        _ => error.into(),
    }
}

fn reference_error(error: sqlx::Error) -> AppError {
    error.into()
}

/// The engine's own vocabulary for the two decisions Sprint 10 issues.
///
/// `DecisionAction` is the API's; this converts it once so the engine's
/// signature stays in terms of the definition's vocabulary rather than the task
/// surface's, which is what lets Sprint 11's return and delegate call `fire`
/// without widening `DecisionAction`.
pub fn transition_of(action: DecisionAction) -> TransitionAction {
    action.transition()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::modules::workflow::domain::jwss::{ACTOR_FACTS, DOCUMENT_FACTS};

    fn keys(value: &Value) -> BTreeSet<&str> {
        value
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    fn context(actor: Value) -> EvaluationContext {
        EvaluationContext {
            document: document_facts(
                DocumentStatus::Submitted,
                Uuid::nil(),
                "PURCHASE_REQUISITION",
                Some("PR-2026-000001"),
            ),
            form_data: json!({ "amount": 45_000_000 }),
            variables: json!({}),
            actor,
        }
    }

    /// **#759 AC5, the unit twin of #679's and #755's integration tests**: a
    /// guard's `targetStatus` is the target state's `mapsToDocumentStatus`,
    /// not its code, and its `documentTypeKey` is the evaluation's stored
    /// type key, not `""`.
    #[test]
    fn a_guards_target_status_and_type_key_are_the_transitions() {
        let graph = Graph::parse(
            &json!({
                "workflowKey": "requisition",
                "initialState": "SUBMITTED",
                "states": [
                    { "code": "SUBMITTED", "name": "Submitted",
                      "mapsToDocumentStatus": "PENDING_APPROVAL" },
                    { "code": "DONE", "name": "Done",
                      "mapsToDocumentStatus": "COMPLETED", "isFinal": true }
                ],
                "transitions": [
                    { "from": "SUBMITTED", "to": "DONE", "action": "AUTO" }
                ]
            }),
            2,
        );
        let evaluation = context(actor_facts(None, &[], None));
        let invocation = guard_invocation(
            Uuid::now_v7(),
            Uuid::now_v7(),
            &graph,
            Uuid::now_v7(),
            graph.state("SUBMITTED").expect("the source state"),
            &graph.transitions[0],
            graph.state("DONE").expect("the target state"),
            None,
            &evaluation,
            json!({}),
        );
        let payload = invocation.as_json();

        assert_eq!(payload["targetStatus"], json!("COMPLETED"));
        assert_eq!(payload["documentTypeKey"], json!("PURCHASE_REQUISITION"));
        assert_eq!(
            payload["workflowContext"]["transition"],
            json!({ "from": "SUBMITTED", "to": "DONE", "action": "AUTO" })
        );

        // **#758 AC3: the payload agrees with itself.** `currentStatus` is the
        // status of the state `workflowContext.state` and `transition.from`
        // name, `PENDING_APPROVAL`, and not the evaluation's `SUBMITTED`.
        assert_eq!(payload["currentStatus"], json!("PENDING_APPROVAL"));
        assert_eq!(payload["workflowContext"]["state"], json!("SUBMITTED"));
    }

    /// **#759 campaign**: every field of a guard's payload, each from its own
    /// source. The document's `IN_REVIEW` differs from both states and both
    /// their statuses, and the actor is a person, so a field read from the
    /// wrong source cannot land on the right value. Before this test, a guard
    /// given the target as its `state`, no actor, no `currentStatus`, no
    /// metadata, the after-chain's `hookName` or the document's id as its
    /// `correlationId` went red nowhere.
    ///
    /// **`currentStatus` is the source state's `PENDING_APPROVAL`** (#758
    /// AC3), not the evaluation's `IN_REVIEW`, which it was until then: the
    /// evaluation is the decision's, built before any automatic step.
    #[test]
    fn every_field_of_the_guard_payload_is_read_from_its_source() {
        let graph = Graph::parse(
            &json!({
                "workflowKey": "requisition",
                "initialState": "SUBMITTED",
                "states": [
                    { "code": "SUBMITTED", "name": "Submitted",
                      "mapsToDocumentStatus": "PENDING_APPROVAL" },
                    { "code": "DONE", "name": "Done",
                      "mapsToDocumentStatus": "COMPLETED", "isFinal": true }
                ],
                "transitions": [
                    { "from": "SUBMITTED", "to": "DONE", "action": "AUTO" }
                ]
            }),
            2,
        );
        let tenant = Uuid::now_v7();
        let document = Uuid::now_v7();
        let instance = Uuid::now_v7();
        let person = Uuid::now_v7();
        let metadata = json!({ "costCentre": "CC-17" });
        let evaluation = EvaluationContext {
            document: document_facts(
                DocumentStatus::InReview,
                Uuid::nil(),
                "PURCHASE_REQUISITION",
                None,
            ),
            form_data: json!({ "amount": 45_000_000 }),
            variables: json!({}),
            actor: actor_facts(Some(person), &[], None),
        };
        let mut payload = guard_invocation(
            tenant,
            document,
            &graph,
            instance,
            graph.state("SUBMITTED").expect("the source state"),
            &graph.transitions[0],
            graph.state("DONE").expect("the target state"),
            Some(person),
            &evaluation,
            metadata.clone(),
        )
        .as_json();

        assert!(
            payload
                .as_object_mut()
                .expect("an object")
                .remove("invokedAt")
                .is_some(),
            "LHCS §4 gives every payload `invokedAt`"
        );
        assert_eq!(
            payload,
            json!({
                "hookName": "before_workflow_transition",
                "stage": "TRANSITION",
                "source": hook::Source::Workflow.as_db(),
                "tenantId": tenant,
                "documentId": document,
                "documentTypeKey": "PURCHASE_REQUISITION",
                "currentStatus": "PENDING_APPROVAL",
                "targetStatus": "COMPLETED",
                "actorUserId": person,
                "formData": { "amount": 45_000_000 },
                "metadata": metadata,
                "workflowContext": {
                    "workflowKey": "requisition",
                    "workflowRevision": 2,
                    "instanceId": instance,
                    "state": "SUBMITTED",
                    "transition": { "from": "SUBMITTED", "to": "DONE", "action": "AUTO" },
                    "taskId": null,
                },
                "subject": null,
                "config": {},
                "correlationId": instance,
            })
        );
    }

    /// **#706 AC4**: no actor is a null user with no roles and no department.
    #[test]
    fn no_actor_is_a_null_user_with_no_roles_and_no_department() {
        assert_eq!(
            context(actor_facts(None, &[], None)).as_json()["actor"],
            json!({ "userId": null, "roles": [], "departmentId": null })
        );
    }

    /// **#706 AC4**, through the reader: no actor reads nothing. The pool
    /// reaches no server, so a reader that went to the database is an error.
    #[tokio::test]
    async fn no_actor_is_built_without_a_read() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(50))
            .connect_lazy("postgres://nobody@127.0.0.1:1/nothing")
            .expect("a lazy pool");

        let actor = read_actor_facts(&pool, Uuid::nil(), None)
            .await
            .expect("no actor needs no read");

        assert_eq!(actor, actor_facts(None, &[], None));
    }

    /// **#706 AC5, AC6**: the context holds exactly the keys a publish
    /// accepts, the builders spell them, and `document.amount` is not one.
    #[test]
    fn the_context_holds_exactly_the_keys_a_publish_accepts() {
        let user = Uuid::now_v7();
        let department = Uuid::now_v7();
        let built = context(actor_facts(
            Some(user),
            &["APPROVER".to_owned()],
            Some(department),
        ))
        .as_json();

        assert_eq!(
            keys(&built),
            BTreeSet::from(["document", "formData", "variables", "actor"])
        );
        assert_eq!(
            keys(&built["document"]),
            DOCUMENT_FACTS.iter().copied().collect::<BTreeSet<_>>()
        );
        assert_eq!(
            keys(&built["actor"]),
            ACTOR_FACTS.iter().copied().collect::<BTreeSet<_>>()
        );
        assert!(built["document"].get("amount").is_none());

        assert_eq!(
            built["document"],
            json!({
                "status": "SUBMITTED",
                "documentTypeId": Uuid::nil(),
                "documentNumber": "PR-2026-000001",
                "documentTypeKey": "PURCHASE_REQUISITION",
            })
        );
        assert_eq!(
            built["actor"],
            json!({ "userId": user, "roles": ["APPROVER"], "departmentId": department })
        );
    }

    /// `actor.roles` is codes, sorted, each once: a user granted one role in
    /// two departments holds it once.
    #[test]
    fn the_actors_roles_are_sorted_codes_each_once() {
        let roles = ["WF-SENIOR", "APPROVER", "WF-SENIOR", "AUDITOR"].map(str::to_owned);

        assert_eq!(
            actor_facts(None, &roles, None)["roles"],
            json!(["APPROVER", "AUDITOR", "WF-SENIOR"])
        );
    }

    /// A graph declaring `variables`, and nothing a start would not need.
    fn declaring(variables: Value) -> Graph {
        Graph::parse(
            &json!({
                "workflowKey": "requisition",
                "initialState": "SUBMITTED",
                "states": [
                    { "code": "SUBMITTED", "name": "Submitted",
                      "mapsToDocumentStatus": "PENDING_APPROVAL" }
                ],
                "transitions": [],
                "variables": variables
            }),
            1,
        )
    }

    /// The context a start evaluates against, with an empty field, a list,
    /// and a document number to look for in the log.
    fn start_context() -> Value {
        EvaluationContext {
            form_data: json!({ "amount": 100, "blank": null, "lines": [1, 2] }),
            ..context(actor_facts(None, &[], None))
        }
        .as_json()
    }

    /// `amount` before, `typeKey` after: the siblings each start keeps.
    fn amount() -> Value {
        json!({ "key": "amount", "dataType": "NUMBER", "source": { "var": "formData.amount" } })
    }

    fn type_key() -> Value {
        json!({ "key": "type_key", "dataType": "STRING",
                "source": { "var": "document.documentTypeKey" } })
    }

    fn row(key: &str, data_type: &str, value: &str) -> (String, String, String) {
        (key.to_owned(), data_type.to_owned(), value.to_owned())
    }

    /// **#824 AC3, AC4: every value a `dataType` cannot hold leaves its
    /// variable unset, and its siblings are written**, whether it is declared
    /// first, between them or last. An object or an array into a `STRING`,
    /// `NUMBER`, `BOOLEAN` or `DATE`; a `null` from a field left empty into a
    /// `NUMBER`, `BOOLEAN` or `STRING`.
    #[test]
    fn a_value_its_data_type_cannot_hold_leaves_the_variable_unset() {
        let object = json!({ "var": "document" });
        let array = json!({ "var": "formData.lines" });
        let null = json!({ "var": "formData.blank" });

        let mut shapes = Vec::new();
        for data_type in ["STRING", "NUMBER", "BOOLEAN", "DATE"] {
            shapes.push((data_type, object.clone()));
            shapes.push((data_type, array.clone()));
        }
        for data_type in ["NUMBER", "BOOLEAN", "STRING"] {
            shapes.push((data_type, null.clone()));
        }
        assert_eq!(shapes.len(), 11);

        for (data_type, source) in shapes {
            let bad = json!({ "key": "bad", "dataType": data_type, "source": source });

            for variables in [
                json!([bad, amount(), type_key()]),
                json!([amount(), bad, type_key()]),
                json!([amount(), type_key(), bad]),
            ] {
                let values = variable_values(&declaring(variables.clone()), &start_context());

                assert_eq!(
                    values,
                    [
                        row("amount", "NUMBER", "100"),
                        row("type_key", "STRING", "PURCHASE_REQUISITION"),
                    ],
                    "{data_type} {source} in {variables}"
                );
            }
        }
    }

    /// **#824 AC5: what a `dataType` holds is stored as before.** A `JSON`
    /// variable takes any value, an object and `null` among them, and a
    /// `STRING` given a number or a boolean is rendered.
    #[test]
    fn a_value_its_data_type_holds_is_stored_as_before() {
        let values = variable_values(
            &declaring(json!([
                { "key": "doc", "dataType": "JSON", "source": { "var": "document" } },
                { "key": "blank", "dataType": "JSON", "source": { "var": "formData.blank" } },
                { "key": "figure", "dataType": "STRING", "source": { "var": "formData.amount" } },
                { "key": "flag", "dataType": "STRING", "source": { "!!": [1] } }
            ])),
            &start_context(),
        );

        assert_eq!(values.len(), 4, "{values:?}");
        assert_eq!(values[0].0, "doc");
        assert_eq!(
            serde_json::from_str::<Value>(&values[0].2).expect("stored as JSON"),
            start_context()["document"]
        );
        assert_eq!(values[1], row("blank", "JSON", "null"));
        assert_eq!(values[2], row("figure", "STRING", "100"));
        assert_eq!(values[3], row("flag", "STRING", "true"));
    }

    /// Everything a subscriber writes, for a test to read back.
    #[derive(Clone, Default)]
    struct LogCapture(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogCapture {
        fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("lock").extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogCapture {
        type Writer = Self;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    /// **#824 AC2: the skip is a `warn` naming the variable and the workflow,
    /// and not the value.** The value is the document, whose number is
    /// `PR-2026-000001`; the log must not carry it.
    #[test]
    fn a_skipped_variable_is_logged_by_name_and_not_by_value() {
        let capture = LogCapture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(capture.clone())
            .with_ansi(false)
            .finish();

        let values = tracing::subscriber::with_default(subscriber, || {
            // A callsite caches whether anyone listens; one reached first by
            // another test with no subscriber would stay silent here.
            tracing::callsite::rebuild_interest_cache();
            variable_values(
                &declaring(json!([
                    { "key": "label", "dataType": "STRING", "source": { "var": "document" } }
                ])),
                &start_context(),
            )
        });

        assert!(values.is_empty(), "{values:?}");

        let logged = String::from_utf8_lossy(&capture.0.lock().expect("lock")).into_owned();
        assert!(logged.contains("WARN"), "{logged:?}");
        assert!(logged.contains("variable=label"), "{logged}");
        assert!(logged.contains("workflow=requisition"), "{logged}");
        assert!(logged.contains("STRING"), "the dataType is named: {logged}");
        assert!(!logged.contains("PR-2026-000001"), "{logged}");
        assert!(!logged.contains("PURCHASE_REQUISITION"), "{logged}");
    }
}
