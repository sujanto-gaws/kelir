//! The one statement behind the task inbox (FR-TASK-001, 002; [#179]).
//!
//! # The visibility rule, stated once and enforced in the query
//!
//! > A caller sees a task when it is in their tenant **and** either they are its
//! > `assignee_user_id`, **or** it has no assignee and its `candidate_role_id`
//! > is a role the caller currently holds **in the task's
//! > `candidate_department_id`, if it has one**.
//!
//! The last clause arrived with
//! [#225](https://github.com/sujanto-gaws/kelir/issues/225) and closes the half
//! of `DEPARTMENT_ROLE` that was resolved, stored, and then read by nothing. A
//! grant naming no department satisfies a department-scoped task — an
//! *optional* department-scoped grant (`0002`) is the role held generally, not
//! the role held nowhere — and `repository::task::holds_role` carries the
//! reasoning in full, because the inbox and the decision must answer this
//! identically or the queue lists work the API then refuses.
//!
//! Enforced here, in the `WHERE` clause, and **not in the handler** ([#179]
//! AC3). A rule in a handler is a rule the next caller of the repository can
//! step around; a rule in the statement is one the database applies to every
//! caller there will ever be. It is also the difference the [#106]/[#121] lesson
//! cost three sprints of coverage findings to learn: a test that asserts around
//! a query proves something about the handler and nothing about the rows.
//!
//! # Overdue is the database's opinion, and that is the whole of the rule
//!
//! [#185](https://github.com/sujanto-gaws/kelir/issues/185) AC4 asks that
//! *overdue* be computed against **a single clock**, and names the failure it is
//! avoiding: a task that is late on one screen and not on another is a bug
//! report nobody can reproduce. The clock is **`now()` in these statements** —
//! the same one `insert_task` stamped `due_at` from — and the answer travels to
//! the client as a boolean rather than a date to compare. A browser that
//! subtracted `dueAt` from its own clock would be a second opinion, and the two
//! would differ by whatever the viewer's machine is wrong by.
//!
//! **A task with no `due_at` is not overdue**, which the predicate says
//! explicitly rather than relying on `NULL < now()` being unknown. AC5 names
//! that trap because the other spelling of it — a null read as the epoch — is
//! the one that reports every undated task as years late.
//!
//! **And overdue means still open.** A task somebody finished after its date
//! passed is a fact about last week; the indicator exists to say what needs
//! doing now, and colouring completed rows red would bury the ones that do.
//!
//! # The roles come from `user_roles`, not from the token
//!
//! A token's `roles` claim is a snapshot from sign-in. A role granted an hour
//! ago is not in it; a role revoked an hour ago still is. **The second is the
//! one that matters**: an inbox built from a stale claim offers somebody tasks
//! they may no longer act on, [`super::super::service::task`]'s own check then
//! refuses them, and the result reads as a broken product while being a leak.
//! The grant's validity window is honoured in the same predicate, because a
//! grant that has expired is not a grant.
//!
//! **And a grant of a deleted role is not a grant either** ([#487]). Deleting a
//! role stamps `roles.deleted_at` and leaves `user_roles` alone, so the grant
//! row stays live after the role behind it is gone. The predicate read only the
//! grant, and a task offered to a deleted role stayed *waiting for you* on the
//! inbox and the dashboard while its decision refused as
//! `ASSIGNMENT_UNRESOLVED`, with a count that never fell. Each copy of the rule
//! below now joins the role and requires it live, as
//! [`super::task::holds_role`] does. **Deleting a role that open tasks still
//! need is now refused** (**D-89**, `identity::service::delete_role`), so the
//! rows this clause excludes are the ones deleted before that refusal shipped.
//!
//! [#487]: https://github.com/sujanto-gaws/kelir/issues/487
//!
//! # A task nobody can decide is not waiting either, claimed or not
//!
//! The first clause covers the **unclaimed** arm only. A claimed task reaches its
//! assignee through `assignee_user_id` whatever became of any role, and
//! [#530] found one still waiting on every surface while its decision refused
//! as `ASSIGNMENT_UNRESOLVED`. So each copy of the rule carries a second
//! clause, and it asks a different question from the first.
//!
//! **It judged the claimed arm alone until [#761].** An unclaimed task whose
//! offered role is live passed the first clause, and an unclaimed task whose
//! every decision edge failed to resolve stayed on every holder's inbox. The
//! first to claim it then lost sight of it. The product owner chose, on
//! 2026-11-06, that such a task is not offered either: the second clause now
//! judges every open task, whoever holds it or nobody, and a claim of one is
//! refused as `ASSIGNMENT_UNRESOLVED` by [`can_be_decided`], which splices
//! the same clause. A claimed task is judged as before.
//!
//! **Not whether the task's own role is live.** A claimed task's decision never
//! reads `candidate_role_id`: `service::task::refuse_unless_theirs` passes on
//! the assignee, and the only liveness check left is `engine::fire` resolving
//! the chosen edge's `allowedBy` through `assignment::permits`, whose `direct`
//! refuses a role code no live role holds. A task offered to a deleted role
//! whose edges name a live one is decidable, and stays.
//!
//! **Not whether some edge names a deleted role** either, which is what
//! `repository::task::count_open_tasks_needing_role` asks before a role may be
//! deleted. That count protects a role any edge still needs; this clause asks
//! whether any edge can still be taken.
//!
//! **Whether its decision is certain to be refused.** Only **decision edges**
//! count: those out of the instance's current state whose action is `APPROVE`,
//! `REJECT` or `RETURN`, the three `DecisionAction` can fire. An edge
//! **resolves** when its `allowedBy` is `USER` and its `userId` names a live
//! user of the tenant, when it is `OWNER` and the document's creator is a live
//! user of the tenant ([#762]), when it is `ROLE` and a live role in the tenant
//! has its `roleCode`, or when it is `DEPARTMENT_ROLE`, a live role has its
//! `roleCode`, and its `departmentScope` resolves. An open task, claimed or
//! not, is hidden from every caller when the state has at least one decision
//! edge and none of them resolves ([#761]). Matching by **code** is
//! `direct`'s own match, so a live role that took a deleted one's code
//! resolves the edge here as it does there.
//!
//! **A `departmentScope` resolves as `assignment::normalize` and `direct` read
//! it** ([#635]). It is read at each query, as the engine reads it at each
//! decision, and not from the task's `candidate_department_id`, which
//! snapshots the task's own assignment and never an edge's.
//!
//! * **No scope** resolves.
//! * **`REQUESTED_DEPARTMENT`** resolves when the document's
//!   `requested_for_department_id` is a live department of the task's tenant,
//!   as `direct` reads it ([#763]). A deleted department, or another tenant's,
//!   which the column's foreign key admits, does not. The department's
//!   `status` is not read, so an `INACTIVE` one resolves.
//! * **`OWNER_DEPARTMENT`** resolves when the creator's `users.department_id`
//!   is a live department of the task's tenant. Neither the department's
//!   `status` nor the creator's `deleted_at` is read, as `owner_department_of`
//!   reads neither, so an `INACTIVE` department resolves.
//! * **Anything else is a department code**, and resolves when the tenant has a
//!   live department of that code.
//!
//! The two reserved words are matched before any code, as `normalize` matches
//! them, so a department coded `OWNER_DEPARTMENT` does not rescue an owner with
//! none. The API refuses such a code since [#767], and the order still matters
//! for a row written before it. The clause spells the words as SQL literals,
//! which a query string must; they are `jwss::RESERVED_DEPARTMENT_SCOPES`, the
//! words `normalize` matches and the list the refusal reads. A scope on a
//! `ROLE` edge is ignored, as `normalize` ignores it.
//!
//! **A `USER` or `OWNER` edge resolves as `normalize` and `direct` read it**
//! ([#762]). Until then the clause counted every such edge as resolving, and a
//! task whose every decision edge named a person the engine refuses stayed on
//! its holder's inbox.
//!
//! * **`USER`** resolves when `userId` is a JSON string, is a uuid as
//!   `normalize` parses it, with the `uuid` crate's `FromStr`, and names a
//!   user of the task's tenant with `deleted_at IS NULL`, which is `direct`'s
//!   whole check. The string comes first because the rule's reader takes
//!   `userId` only as a string and reads a number as no `userId` at all,
//!   while `->>` would hand the clause a number's digits, and 32 of them are
//!   a uuid the pattern accepts. The crate takes 32
//!   hexadecimal digits, or a hyphenated uuid alone, in braces or after a
//!   lowercase `urn:uuid:`, with the digits in either case, and nothing else.
//!   So the clause matches exactly those spellings first and casts only what
//!   matched. **A plain `::uuid` cast is wrong twice**: it raises on anything
//!   else, which would take the inbox, its count, the gate and both dashboard
//!   widgets down with one bad definition, and it takes spellings the crate
//!   refuses, such as a hyphen after every four digits or braces around 32
//!   digits, which would keep a task the engine refuses. JWSS asks only that a
//!   `userId` be a string, so any of them can be published. `users.status` is
//!   not read, as `direct` does not read it, so an `INACTIVE` or `LOCKED` user
//!   resolves.
//! * **`OWNER`** resolves when `documents.created_by` names a user of the
//!   task's tenant with `deleted_at IS NULL`: `normalize` refuses a document
//!   with no creator, and `direct` checks the creator as it checks a `USER`.
//!   **This is the opposite of `OWNER_DEPARTMENT`'s reading** above, which
//!   follows a deleted creator to their department because
//!   `owner_department_of` does.
//!
//! The list of kinds is positive, and it is complete. `MANAGER_OF_OWNER` and
//! `EXPRESSION` are refused when a definition is saved (**D-37**,
//! `domain::jwss`). JWSS S5 gives every non-`AUTO` edge an `allowedBy`, so a
//! decision edge always carries one of the four kinds.
//!
//! **A state with no decision edge keeps its task, deliberately.** It is not an
//! anomaly: a `RETURNED` state carries an `OWNER` correction task, created
//! already assigned, and only `RESUBMIT` leaves it, through the document's
//! submission rather than `decide()`. With no decision edge to judge, the
//! clause leaves the task where it is. Hiding it would take every returned
//! document's correction off its owner's inbox, whatever became of any role.
//!
//! The edges are read from the `workflow_transitions` projection, as
//! `count_open_tasks_needing_role` reads them. The engine reads
//! `definition_json`, and the projection is regenerated from it whole in the
//! publish transaction, so for a published revision the two carry the same
//! edges with the rule in its normalized form. A rule with no scope is
//! projected with `departmentScope` set to `null`, which `->>` reads as SQL
//! `NULL`.
//!
//! **It errs toward visible, and it is not the engine.** It judges every
//! decision edge out of the state, but a decision takes one: the edge its
//! action and `condition` choose. So it does not re-derive `condition_json`.
//! It asks whether an edge resolves to somebody, and not whether that somebody
//! is the caller, which `permits` asks next: an edge naming another live user
//! keeps the task, and its decision answers 403. Since [#762] it checks every
//! liveness `direct` checks: the role, the department, the user and the
//! owner. So it can keep a task on the inbox that the engine would refuse, by
//! a condition or by who is asking, and it hides none the engine would
//! accept. It applies to open tasks only, claimed or unclaimed alike since
//! [#761], because a finished task is a record of what was done, and its
//! instance's later edges say nothing about it. It reads nothing about the
//! caller or the assignee, so every caller who could see an open task sees
//! the same answer, and a task leaves every holder's inbox at the next read
//! after its last resolving edge stops resolving.
//!
//! **A hidden task is not lost**, and it is one of three kinds.
//!
//! **None of them is raised any more** ([#765], **D-141** E), though one already
//! raised can still be hidden. Where a task is
//! raised, `assignment::refuse_unless_an_edge_resolves` refuses the
//! transition as `ASSIGNMENT_UNRESOLVED` when the state has a decision edge
//! and none resolves, by `normalize` and `direct`, the steps this clause is
//! written from. So the task this clause hides was raised while an edge
//! resolved and stranded by data that changed since, or was raised before
//! #765 shipped, and the raise takes no lock on a user or a department, so
//! one deleted while the raise commits can strand it too. Nothing re-judges a
//! raised task: this clause, the claim and the decision are what stand
//! between it and anybody, as before, and the remedies below are unchanged.
//!
//! * **Its edges name a deleted role.** This is residue from a role deleted
//!   before **D-89**'s refusal shipped. An administrator finds it with the
//!   stranded task query in Installation and Deployment §9. That query is its
//!   only finder: a refused role delete lists the tasks of a role that is still
//!   live, and this role is already gone.
//! * **Its edges' department does not resolve.** This is reachable through the
//!   API after the raise: an owner moved out of their department is enough.
//!   The edges' role is
//!   live, so the Roles screen's open-tasks list for that role finds the task
//!   (`repository::task::open_tasks_needing_roles`), and the stranded task
//!   query does not. A reassign is refused as `TARGET_CANNOT_DECIDE`, because
//!   no target could decide it either, so the remedy is data. Placing the
//!   owner in a department, restoring a deleted one, creating a live
//!   department with the code an edge names, or setting the requested
//!   department to a live one of the tenant brings the task back. A deleted
//!   requested department is reachable too: the department delete counts no
//!   document naming it, which is [#902]'s. Restoring a department is SQL, since
//!   no route restores one, and so is setting the requested department,
//!   because a submitted document is not editable.
//! * **Its edges name a person who does not resolve** ([#762]): a `USER`
//!   whose `userId` is not a uuid, or names a deleted user, another tenant's
//!   or nobody, or an `OWNER` on a document whose creator is unrecorded,
//!   deleted or another tenant's. These edges name no role, so neither the
//!   stranded task query nor the Roles screen's list finds a claimed one: the
//!   list reads a claimed task only through an edge naming the role. **The
//!   finder printed in the same §9 entry does** ([#893]). Its `NOT EXISTS` is
//!   this clause, so it lists a claimed open task exactly when this clause
//!   hides it and one of its decision edges is `USER` or `OWNER`, one row per
//!   such edge, across tenants; `task_inbox.rs` runs it as printed against
//!   the #762 oracle. A change to this clause is a change to that query. Such
//!   a task now arises when its user or the document's creator is deleted
//!   after the raise, since a user delete counts no open work (**D-152** B,
//!   with [#909]'s claim race, for which **D-165** A builds no lock), or was
//!   raised before #765. An unclaimed one is
//!   listed on the Roles screen under the role it is offered to, as any
//!   unclaimed task is, and that is its only finder.
//!   A reassign is refused as `TARGET_CANNOT_DECIDE`, as for the second kind.
//!   The remedy is the data where data can reach: restoring the user by SQL,
//!   clearing `users.deleted_at`, since no route restores one, or setting the
//!   document's `created_by` to a live user by SQL. A `userId` that is not a
//!   uuid, or names another tenant's user or nobody, has no remedy: the
//!   instance stays on its revision, a published revision is not edited, and
//!   nothing cancels a task.
//!
//! **An unclaimed task with such edges is not offered, and not claimable**
//! ([#761]). It is hidden from every holder of its role on every surface, and
//! a claim of it answers 422 `ASSIGNMENT_UNRESOLVED` and writes nothing,
//! because [`can_be_decided`] asks this clause under the instance lock. A
//! task with at least one resolving edge, or with no decision edge, is
//! offered and claimable as before. Until #761 such a task stayed offered,
//! and the first holder to claim it then lost sight of it.
//!
//! [#530]: https://github.com/sujanto-gaws/kelir/issues/530
//! [#761]: https://github.com/sujanto-gaws/kelir/issues/761
//! [#635]: https://github.com/sujanto-gaws/kelir/issues/635
//! [#762]: https://github.com/sujanto-gaws/kelir/issues/762
//! [#763]: https://github.com/sujanto-gaws/kelir/issues/763
//! [#765]: https://github.com/sujanto-gaws/kelir/issues/765
//! [#767]: https://github.com/sujanto-gaws/kelir/issues/767
//! [#893]: https://github.com/sujanto-gaws/kelir/issues/893
//! [#902]: https://github.com/sujanto-gaws/kelir/issues/902
//! [#909]: https://github.com/sujanto-gaws/kelir/issues/909
//!
//! # This lives in `workflow` and is called from `task_inbox`
//!
//! Coding standard §2.2 keeps a repository private to its module, with
//! cross-module access going through the owning module's service. `workflow_tasks`
//! is this module's table, so the statement is here and
//! [`crate::modules::task_inbox`] reaches it through
//! [`super::super::service::inbox`]. A second module writing its own SQL against
//! these rows would be a second implementation of the rule above, and the two
//! would drift.
//!
//! **`modules::reporting` reads it from the same door** (FR-RPT-002, [#432]).
//! The dashboard's pending-task widget is the first caller that wants *the
//! first few rows and how many there are altogether*, and it got the window
//! counts on [`list_for_caller`] rather than a statement of its own — so the
//! widget, the inbox and the decision all answer *whose task is this* from the
//! one `WHERE` clause above. A fourth copy of it is the thing this file has
//! spent three comments and one incident asking nobody to write.
//!
//! **FR-RPT-005's overdue widget came through the same door** ([#446]). It wanted
//! the late tasks longest late first, which the inbox's order is not, and it got
//! an [`InboxOrder`] applied inside [`list_for_caller`]'s `ORDER BY` rather than
//! a statement that sorts differently — so there is still one `WHERE`, and the
//! widget and `?scope=overdue` differ only in sequence.
//!
//! [#432]: https://github.com/sujanto-gaws/kelir/issues/432
//! [#446]: https://github.com/sujanto-gaws/kelir/issues/446
//!
//! [#106]: https://github.com/sujanto-gaws/kelir/issues/106
//! [#121]: https://github.com/sujanto-gaws/kelir/issues/121
//! [#179]: https://github.com/sujanto-gaws/kelir/issues/179

use chrono::{DateTime, Utc};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

/// **One axis with four points**, which is what the inbox is asked along
/// ([#179] AC2, [#185] AC3, [#256] AC2).
///
/// `overdue ⊂ open ⊂ all` and `completed ⊂ all`, and the two subsets are
/// disjoint: a task that is late is still open, because a finished one is not
/// late, it is done. Offering them as flags that combine would let a caller ask
/// for *completed and overdue*, which is a question with no answer, and would
/// need two controls on a screen to express one choice.
///
/// **FR-TASK-009 is why `Completed` exists**, and it arrived as a fourth point
/// rather than a second endpoint: the visibility rule is a `WHERE` clause, and a
/// second statement over these rows would be a second implementation of it
/// ([#256] AC2).
///
/// [#256]: https://github.com/sujanto-gaws/kelir/issues/256
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InboxScope {
    /// What is waiting for me — the default an inbox opens on.
    #[default]
    Open,
    /// What is waiting and already late.
    Overdue,
    /// What has been through my hands and is finished.
    Completed,
    /// Everything, open and finished alike.
    All,
}

impl InboxScope {
    /// The three predicates the statement takes, derived **here** so the axis
    /// has one definition rather than one per query.
    fn predicates(self) -> (bool, bool, bool) {
        match self {
            Self::Open => (true, false, false),
            // Overdue narrows open rather than replacing it, so both are set —
            // which also keeps the filter honest if the two predicates ever
            // disagree about what "still open" means.
            Self::Overdue => (true, true, false),
            Self::Completed => (false, false, true),
            Self::All => (false, false, false),
        }
    }
}

/// **Which task comes first** — the inbox's own order, or the longest-late
/// first (FR-RPT-005, [#446]).
///
/// # A second axis, and deliberately not a point on the first
///
/// [`InboxScope`] says *which* tasks; this says *in what sequence*. The overdue
/// widget wants `Overdue` rows **most late first**, and folding that into the
/// scope would make `Overdue` sort two ways depending on who asked — the
/// inbox's `?scope=overdue` pages newest first, and a person paging it does not
/// expect the order to change with the filter.
///
/// # Applied inside the paged statement, not beside it
///
/// It is a `CASE` in [`list_for_caller`]'s `ORDER BY`, so the widget's rows come
/// from the one `WHERE` clause this file states at its top rather than from a
/// copy of it that sorts differently. [`count_for_caller`] does not take it,
/// because a count has no order.
///
/// **The inbox's HTTP API does not offer it.** `task_inbox::domain` sets
/// [`InboxOrder::Newest`] rather than reading an order from the query string;
/// exposing one there is a decision nobody has taken.
///
/// [#446]: https://github.com/sujanto-gaws/kelir/issues/446
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InboxOrder {
    /// `created_at DESC, id DESC` — the order the inbox opens on.
    #[default]
    Newest,
    /// `due_at ASC`, with the inbox's own order breaking ties so the sequence
    /// stays total: the task whose date passed longest ago first.
    ///
    /// A task with no date sorts last, which only matters under a scope that
    /// admits undated tasks — under `Overdue` there are none.
    MostOverdueFirst,
}

/// What the inbox may be narrowed to.
#[derive(Debug, Clone, Default)]
pub struct InboxFilters {
    pub scope: InboxScope,
    /// The sequence the page comes back in. Only [`list_for_caller`] reads it.
    pub order: InboxOrder,
    pub document_id: Option<Uuid>,
    /// One task, by id.
    ///
    /// **Added by a re-read, not by a requirement.** The detail view used to
    /// read a page of a thousand and pick its row out of it, which answers 404
    /// for the oldest task of anybody holding more than a thousand — a busy
    /// approver's queue, silently, on a task the visibility rule says they may
    /// see. Filtering in the statement makes the read exact and keeps the
    /// visibility rule a single predicate rather than two that could disagree.
    pub task_id: Option<Uuid>,
    /// Free text, matched against the task's own name and the document it is
    /// about (FR-SRH-003, [#256] AC3).
    ///
    /// **Through the same statement**, so the search narrows the list the
    /// visibility rule already produced rather than searching `workflow_tasks`
    /// and filtering afterwards. Already escaped for `LIKE` by
    /// `task_inbox::domain` — a person typing `%` is searching for a percent
    /// sign, not for everything.
    pub search: Option<String>,
}

/// One row of the inbox.
pub struct InboxRow {
    pub id: Uuid,
    pub task_ref: String,
    pub workflow_instance_id: Uuid,
    pub document_id: Uuid,
    pub document_ref: String,
    pub document_number: Option<String>,
    pub document_title: String,
    pub task_name: String,
    pub task_type: String,
    pub status: String,
    pub priority: String,
    pub due_at: Option<DateTime<Utc>>,
    /// Whether this task is past its date **and still open**, as the database
    /// answered it in the same statement that read the row.
    pub is_overdue: bool,
    pub assignee_user_id: Option<Uuid>,
    pub candidate_role_id: Option<Uuid>,
    pub candidate_role_code: Option<String>,
    pub delegated_from_user_id: Option<Uuid>,
    pub delegated_from_display_name: Option<String>,
    pub workflow_name: String,
    pub current_state: String,
    pub created_at: DateTime<Utc>,
    /// What was decided, on a task that has been decided ([#256] AC5).
    pub action: Option<String>,
    /// The reason given with it — FR-TASK-006's record, written in Sprint 11
    /// and visible until now only on the document's own history.
    pub decision_comment: Option<String>,
    pub completed_at: Option<DateTime<Utc>>,
}

/// A page of the inbox, and **how many rows the statement matched to produce
/// it** (FR-RPT-002, [#432]).
///
/// # Why the count travels with the page
///
/// The dashboard's pending-task widget shows a number and the first few rows
/// behind it, and [#432] AC5 asks that the two **come from one statement**. A
/// count query beside a page query is two reads of a table somebody else is
/// deciding tasks in: an approval landing between them makes the card say *5
/// waiting* over four rows, which is not a race the viewer can tell from a bug.
/// `count(*) OVER ()` is evaluated after the `WHERE` and before the `LIMIT`, so
/// the number and the rows are one answer from one snapshot.
///
/// **This is also why the widget needed no fourth copy of the visibility
/// rule.** It reads the statement below — the one the inbox itself pages on —
/// rather than a statement of its own, which is what [#432] AC2 asks for and
/// what [#279](https://github.com/sujanto-gaws/kelir/issues/279) is the price
/// list for.
///
/// [#432]: https://github.com/sujanto-gaws/kelir/issues/432
pub struct InboxPage {
    pub rows: Vec<InboxRow>,
    /// How many rows matched, **or `None` when the page came back empty**.
    ///
    /// The count rides on the rows, so an empty page carries no row to carry
    /// it. At `offset = 0` that is genuinely *nothing matched*; past the end of
    /// the list it means *nothing on this page*, and the two are not the same
    /// number. **So paging reads [`count_for_caller`] and this field is for the
    /// caller that asks for the first page** — which is what
    /// [`super::super::service::inbox::waiting_work`] and
    /// [`super::super::service::inbox::late_work`] both do and what the
    /// `Option` is here to make a caller notice.
    ///
    /// **There used to be a `matching_overdue` beside it**, a filtered window
    /// count for the waiting card's *1 late*. FR-RPT-005 ([#446]) took that
    /// number from the overdue widget's own read instead — the count over the
    /// rows that card lists — and the field had no other reader, so it went
    /// rather than stand as a second count of the late set.
    ///
    /// [#446]: https://github.com/sujanto-gaws/kelir/issues/446
    pub matching: Option<i64>,
}

/// **#530's clause, with #635's department test and #762's person test,
/// written once, and since #761 judging an unclaimed task too.**
///
/// Each of [`list_for_caller`], [`count_for_caller`], [`is_visible_to`] and
/// [`can_be_decided`] is written as `with_claimed_clause!(kind, head, tail,
/// args…)`, and this splices the clause between the two halves of its
/// statement. `kind` is `query` or `query_scalar`. The name is #530's, kept
/// because every comment and table since cites it.
///
/// **A macro, because nothing else is both one text and checked.** `query!`
/// takes string literals, joined by `+` if there are several, and no `const`
/// or `concat!`, so the clause cannot be a named string. Three copies held
/// identical by a test were the alternative, and #530 shipped that way. Here
/// the text exists once, and `query!` still checks each statement whole
/// against the schema at compile time. The `.sqlx/` entries are keyed on the
/// joined text, so they change when this does.
///
/// The clause reads `t` (the task), `d` (its document) and `i` (its
/// instance), so each statement joins `documents d` and
/// `workflow_instances i`, and since #918 `workflow_definitions w`, each in
/// the task's tenant, so all four agree about a row of another tenant. It read `$2`, the caller, until #761: it judged
/// only the caller's own claimed tasks, and now it judges every open task,
/// so it asks nothing about who is looking.
macro_rules! with_claimed_clause {
    ($kind:ident, $head:literal, $tail:literal $(, $arg:expr)* $(,)?) => {
        sqlx::$kind!(
            $head
                + r#"
          -- A task nobody can decide is not waiting for anybody, claimed or
          -- not (#530, #635, #762, #763, #761). Written once, here, and
          -- spliced into `list_for_caller`, `count_for_caller`,
          -- `is_visible_to` and `can_be_decided`. It is not
          -- `count_open_tasks_needing_role`'s clause, which asks whether
          -- *some* edge names a role: this asks whether *no* decision edge
          -- resolves. See "A task nobody can decide" at the top of the file.
          AND (t.status NOT IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')
               -- No decision edge at all, as on a RETURNED correction task that
               -- only RESUBMIT leaves: nothing to judge by, so it stays.
               OR NOT EXISTS (SELECT 1 FROM workflow_transitions tr
                              WHERE tr.tenant_id = t.tenant_id
                                AND tr.workflow_definition_id = i.workflow_definition_id
                                AND tr.from_state = i.current_state
                                AND tr.action IN ('APPROVE', 'REJECT', 'RETURN'))
               OR EXISTS (SELECT 1 FROM workflow_transitions tr
                          WHERE tr.tenant_id = t.tenant_id
                            AND tr.workflow_definition_id = i.workflow_definition_id
                            AND tr.from_state = i.current_state
                            AND tr.action IN ('APPROVE', 'REJECT', 'RETURN')
                            -- A user, as `normalize` parses `userId` and
                            -- `direct` reads the user (#762): a JSON string,
                            -- since the engine reads any other JSON type as
                            -- no `userId` while `->>` would give a number's
                            -- digits; then the `uuid` crate's spellings, and
                            -- only those; then a live user of the tenant,
                            -- a person (ADR-0054), whatever their
                            -- `status`. The CASE keeps the cast from anything
                            -- refused before it, so no `userId` makes this
                            -- raise.
                            AND ((tr.allowed_by_json->>'assigneeType' = 'USER'
                                  AND CASE
                                        WHEN jsonb_typeof(tr.allowed_by_json->'userId') = 'string'
                                             AND tr.allowed_by_json->>'userId'
                                             ~ '^([0-9a-fA-F]{32}|(urn:uuid:)?[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}|[{][0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}[}])$'
                                        THEN EXISTS (
                                                 SELECT 1 FROM users u
                                                 WHERE u.tenant_id = t.tenant_id
                                                   AND u.id = replace(tr.allowed_by_json->>'userId',
                                                                      'urn:uuid:', '')::uuid
                                                   AND u.deleted_at IS NULL
                                                   AND u.kind = 'PERSON')
                                        ELSE false
                                      END)
                                 -- The owner is the creator, read as a user is.
                                 -- Not OWNER_DEPARTMENT's reading below, which
                                 -- ignores the creator's `deleted_at`.
                                 OR (tr.allowed_by_json->>'assigneeType' = 'OWNER'
                                     AND EXISTS (SELECT 1 FROM users u
                                                 WHERE u.tenant_id = t.tenant_id
                                                   AND u.id = d.created_by
                                                   AND u.deleted_at IS NULL
                                                   AND u.kind = 'PERSON'))
                                 OR (tr.allowed_by_json->>'assigneeType'
                                         IN ('ROLE', 'DEPARTMENT_ROLE')
                                     AND EXISTS (SELECT 1 FROM roles live
                                                 WHERE live.tenant_id = t.tenant_id
                                                   AND live.role_code = tr.allowed_by_json->>'roleCode'
                                                   AND live.deleted_at IS NULL)
                                     -- The department, as `normalize` and
                                     -- `direct` read it, live (#635). `ROLE`
                                     -- ignores a scope, as `normalize` does.
                                     -- The reserved words come before a code,
                                     -- and no scope is spelled out, or every
                                     -- unscoped DEPARTMENT_ROLE edge would fall
                                     -- to the code lookup and fail it.
                                     AND (tr.allowed_by_json->>'assigneeType' = 'ROLE'
                                          OR CASE
                                               WHEN tr.allowed_by_json->>'departmentScope' IS NULL
                                                    THEN true
                                               WHEN tr.allowed_by_json->>'departmentScope'
                                                        = 'REQUESTED_DEPARTMENT'
                                                    -- A live department of the
                                                    -- task's tenant, as
                                                    -- `direct` reads it (#763).
                                                    THEN EXISTS (
                                                        SELECT 1 FROM departments dep
                                                        WHERE dep.id = d.requested_for_department_id
                                                          AND dep.tenant_id = t.tenant_id
                                                          AND dep.deleted_at IS NULL)
                                               WHEN tr.allowed_by_json->>'departmentScope'
                                                        = 'OWNER_DEPARTMENT'
                                                    THEN EXISTS (
                                                        SELECT 1 FROM users u
                                                        JOIN departments dep
                                                          ON dep.id = u.department_id
                                                         AND dep.tenant_id = t.tenant_id
                                                         AND dep.deleted_at IS NULL
                                                        WHERE u.tenant_id = t.tenant_id
                                                          AND u.id = d.created_by)
                                               ELSE EXISTS (
                                                        SELECT 1 FROM departments dep
                                                        WHERE dep.tenant_id = t.tenant_id
                                                          AND dep.deleted_at IS NULL
                                                          AND dep.department_code
                                                              = tr.allowed_by_json->>'departmentScope')
                                             END)))))
        "#
                + $tail
            $(, $arg)*
        )
    };
}

/// The caller's page of tasks.
///
/// The document's title, reference and number are joined in rather than fetched
/// per row: an inbox of twenty tasks would otherwise be twenty-one round trips,
/// and a person cannot act on "task 7 of instance 9" without knowing which
/// document it is about.
///
/// **The join to `documents` carries no permission of its own**, and that is
/// deliberate: it exposes the same three fields the task already implies the
/// existence of, to somebody the task is assigned to. A caller who may not read
/// documents at all still cannot open one — the workspace refuses — and a task
/// whose subject is unnameable is a task nobody can act on.
pub async fn list_for_caller(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    filters: &InboxFilters,
    limit: i64,
    offset: i64,
) -> Result<InboxPage, sqlx::Error> {
    let (open_only, overdue_only, completed_only) = filters.scope.predicates();

    let rows = with_claimed_clause!(
        query,
        r#"
        SELECT t.id, t.task_ref, t.workflow_instance_id, t.document_id,
               d.document_ref, d.document_number, d.title AS document_title,
               t.task_name, t.task_type, t.status, t.priority, t.due_at,
               (t.due_at IS NOT NULL
                AND t.due_at < now()
                AND t.status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')) AS "is_overdue!",
               -- **How many matched, in the statement that matched them**
               -- (#432 AC5). Evaluated after the `WHERE` and before the
               -- `LIMIT`, so this is the whole set the visibility rule admitted
               -- rather than the length of the page. A separate count query
               -- would be a second read of a table other people are deciding
               -- tasks in, and a decision landing between the two reads makes a
               -- card say "5 waiting" over four rows.
               count(*) OVER () AS "matching!",
               t.assignee_user_id, t.candidate_role_id,
               r.role_code AS "candidate_role_code?",
               t.delegated_from_user_id,
               f.display_name AS "delegated_from_display_name?",
               w.name AS workflow_name, i.current_state, t.created_at,
               t.action, t.comment AS decision_comment, t.completed_at
        FROM workflow_tasks t
        -- **Each row in the task's tenant, compared in the join** (#918): a
        -- task whose document, instance or definition is another tenant's is
        -- withheld, not served under that tenant's names.
        JOIN documents d ON d.id = t.document_id AND d.tenant_id = t.tenant_id
                        AND d.deleted_at IS NULL
        JOIN workflow_instances i ON i.id = t.workflow_instance_id AND i.tenant_id = t.tenant_id
        JOIN workflow_definitions w ON w.id = i.workflow_definition_id
                                   AND w.tenant_id = i.tenant_id
        LEFT JOIN roles r ON r.id = t.candidate_role_id
        -- Whose work this is, when it is not the holder's own (#184). Joined
        -- rather than resolved per row for the reason the document join above
        -- gives: an inbox of twenty tasks would otherwise be twenty-one round
        -- trips, and "approve this on Ani's behalf" is the sentence the screen
        -- has to be able to write.
        LEFT JOIN users f ON f.id = t.delegated_from_user_id AND f.tenant_id = t.tenant_id
        WHERE t.tenant_id = $1 AND t.deleted_at IS NULL
          AND (
                t.assignee_user_id = $2
             OR (t.assignee_user_id IS NULL AND EXISTS (
                    SELECT 1 FROM user_roles ur
                    -- A grant of a deleted role is not a grant (#487).
                    JOIN roles ro ON ro.id = ur.role_id AND ro.tenant_id = ur.tenant_id
                                 AND ro.deleted_at IS NULL
                    -- Nor is a service account offered one (ADR-0054).
                    JOIN users holder ON holder.id = ur.user_id AND holder.kind = 'PERSON'
                    WHERE ur.tenant_id = $1 AND ur.user_id = $2 AND ur.deleted_at IS NULL
                      AND ur.role_id = t.candidate_role_id
                      AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
                      AND (ur.valid_to   IS NULL OR ur.valid_to   >= current_date)
                      AND (t.candidate_department_id IS NULL
                           OR ur.department_id IS NULL
                           OR ur.department_id = t.candidate_department_id)
                ))
          )
        "#,
        r#"
          AND ($3 = false OR t.status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS'))
          -- Late, and still open. Spelled out rather than left to `NULL < now()`
          -- being unknown, because the other spelling of an undated task is one
          -- read as the epoch and reported years late (#185 AC5).
          AND ($6 = false OR (t.due_at IS NOT NULL
                              AND t.due_at < now()
                              AND t.status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')))
          -- Finished, whichever way (#256 AC1). `CANCELLED` is here because a
          -- task that was withdrawn has still been through the holder's hands
          -- and is still not waiting for them; hiding it would leave the two
          -- questions the axis asks — *waiting* and *done* — with rows in
          -- neither.
          AND ($9 = false OR t.status IN ('COMPLETED', 'CANCELLED'))
          AND ($4::uuid IS NULL OR t.document_id = $4)
          AND ($5::uuid IS NULL OR t.id = $5)
          -- The search, in the same statement rather than after it (#256 AC3).
          -- `ESCAPE` because the term is already escaped for `LIKE` and a person
          -- typing `%` means a percent sign.
          AND ($10::text IS NULL
               OR t.task_name ILIKE '%' || $10 || '%' ESCAPE '\'
               OR d.title ILIKE '%' || $10 || '%' ESCAPE '\'
               OR d.document_number ILIKE '%' || $10 || '%' ESCAPE '\')
        -- **Totally ordered** (#256 AC6). `created_at` alone leaves ties, and a
        -- page boundary inside a tie is a row shown twice or not at all.
        --
        -- The `CASE` is `InboxOrder::MostOverdueFirst` (#446): the date that
        -- passed longest ago first, with the inbox's own order breaking ties so
        -- the sequence stays total. When `$11` is false every row's key is
        -- `NULL`, the first term sorts nothing, and this is the inbox's order
        -- unchanged — one statement, rather than a copy of the `WHERE` above
        -- that sorts differently.
        ORDER BY CASE WHEN $11 THEN t.due_at END ASC NULLS LAST,
                 t.created_at DESC, t.id DESC
        LIMIT $7 OFFSET $8
        "#,
        tenant_id,
        user_id,
        open_only,
        filters.document_id,
        filters.task_id,
        overdue_only,
        limit,
        offset,
        completed_only,
        filters.search.as_deref(),
        filters.order == InboxOrder::MostOverdueFirst
    )
    .fetch_all(pool)
    .await?;

    // Every row carries the same window count, so the first row is as good as
    // any and an empty page has none to read — which is what `matching` being
    // an `Option` says to the caller.
    let matching = rows.first().map(|row| row.matching);

    let rows = rows
        .into_iter()
        .map(|row| InboxRow {
            id: row.id,
            task_ref: row.task_ref,
            workflow_instance_id: row.workflow_instance_id,
            document_id: row.document_id,
            document_ref: row.document_ref,
            document_number: row.document_number,
            document_title: row.document_title,
            task_name: row.task_name,
            task_type: row.task_type,
            status: row.status,
            priority: row.priority,
            due_at: row.due_at,
            is_overdue: row.is_overdue,
            assignee_user_id: row.assignee_user_id,
            candidate_role_id: row.candidate_role_id,
            candidate_role_code: row.candidate_role_code,
            delegated_from_user_id: row.delegated_from_user_id,
            delegated_from_display_name: row.delegated_from_display_name,
            workflow_name: row.workflow_name,
            current_state: row.current_state,
            created_at: row.created_at,
            action: row.action,
            decision_comment: row.decision_comment,
            completed_at: row.completed_at,
        })
        .collect();

    Ok(InboxPage { rows, matching })
}

/// How many the caller can see, under the same rule.
///
/// **The same predicate, written once more rather than referenced**, which is
/// the one duplication in this file. It is here because `meta.total` and the
/// page must agree: a count over a wider rule reports rows the page does not
/// show, and a person paging through an inbox that says "23" and ends at 19 has
/// no way to tell a bug from a task somebody else took. The cross-user test
/// asserts **both**, for that reason.
pub async fn count_for_caller(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    filters: &InboxFilters,
) -> Result<i64, sqlx::Error> {
    let (open_only, overdue_only, completed_only) = filters.scope.predicates();

    with_claimed_clause!(
        query_scalar,
        r#"
        SELECT count(*)
        FROM workflow_tasks t
        JOIN documents d ON d.id = t.document_id AND d.tenant_id = t.tenant_id
                        AND d.deleted_at IS NULL
        -- **The join the page has and this one did not**
        -- ([#279](https://github.com/sujanto-gaws/kelir/issues/279)). A task
        -- whose document is soft-deleted was counted and not listed, so an inbox
        -- said 23 and ended at 19 — which the comment above this function
        -- forbids in as many words, and which is the one duplication in this
        -- file drifting exactly where it was warned it would.
        --
        -- **It can no longer be dropped silently.** #256's search reads
        -- `d.title` and `d.document_number` in this statement as well as in the
        -- page, so removing the join stops the crate compiling rather than
        -- changing an answer. The test guards the semantics — a task whose
        -- document is gone — and the compiler now guards the join itself.
        --
        -- The instance, for the state whose edges #530's clause reads.
        --
        -- **Each row in the task's tenant, as the page has it** (#918, the
        -- product owner's ruling of 2026-12-10): the document, the instance
        -- and the definition, so `meta.total` withholds what the page does.
        JOIN workflow_instances i ON i.id = t.workflow_instance_id AND i.tenant_id = t.tenant_id
        JOIN workflow_definitions w ON w.id = i.workflow_definition_id
                                   AND w.tenant_id = i.tenant_id
        WHERE t.tenant_id = $1 AND t.deleted_at IS NULL
          AND (
                t.assignee_user_id = $2
             OR (t.assignee_user_id IS NULL AND EXISTS (
                    SELECT 1 FROM user_roles ur
                    -- A grant of a deleted role is not a grant (#487).
                    JOIN roles ro ON ro.id = ur.role_id AND ro.tenant_id = ur.tenant_id
                                 AND ro.deleted_at IS NULL
                    -- Nor is a service account offered one (ADR-0054).
                    JOIN users holder ON holder.id = ur.user_id AND holder.kind = 'PERSON'
                    WHERE ur.tenant_id = $1 AND ur.user_id = $2 AND ur.deleted_at IS NULL
                      AND ur.role_id = t.candidate_role_id
                      AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
                      AND (ur.valid_to   IS NULL OR ur.valid_to   >= current_date)
                      AND (t.candidate_department_id IS NULL
                           OR ur.department_id IS NULL
                           OR ur.department_id = t.candidate_department_id)
                ))
          )
        "#,
        r#"
          AND ($3 = false OR t.status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS'))
          -- Late, and still open. Spelled out rather than left to `NULL < now()`
          -- being unknown, because the other spelling of an undated task is one
          -- read as the epoch and reported years late (#185 AC5).
          AND ($6 = false OR (t.due_at IS NOT NULL
                              AND t.due_at < now()
                              AND t.status IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')))
          AND ($7 = false OR t.status IN ('COMPLETED', 'CANCELLED'))
          AND ($4::uuid IS NULL OR t.document_id = $4)
          AND ($5::uuid IS NULL OR t.id = $5)
          AND ($8::text IS NULL
               OR t.task_name ILIKE '%' || $8 || '%' ESCAPE '\'
               OR d.title ILIKE '%' || $8 || '%' ESCAPE '\'
               OR d.document_number ILIKE '%' || $8 || '%' ESCAPE '\')
        "#,
        tenant_id,
        user_id,
        open_only,
        filters.document_id,
        filters.task_id,
        overdue_only,
        completed_only,
        filters.search.as_deref()
    )
    .fetch_one(pool)
    .await
    .map(|count| count.unwrap_or(0))
}

/// Whether one task is visible to the caller, under the same rule.
///
/// The detail view's gate. It reaches the *rows* rather than re-deriving the
/// rule in a service, so a task another user holds answers 404 from the same
/// predicate the list filters on rather than from a second one that could
/// disagree with it.
pub async fn is_visible_to(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    task_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let found = with_claimed_clause!(
        query_scalar,
        r#"
        SELECT 1 AS "found!"
        FROM workflow_tasks t
        -- The third statement #279 found disagreeing, joined for the reason the
        -- count is: this gate answered *visible* for a task the read behind it
        -- then answered 404 for.
        JOIN documents d ON d.id = t.document_id AND d.tenant_id = t.tenant_id
                        AND d.deleted_at IS NULL
        -- The instance, for the state whose edges #530's clause reads, and
        -- each row in the task's tenant, as the page has it (#918).
        JOIN workflow_instances i ON i.id = t.workflow_instance_id AND i.tenant_id = t.tenant_id
        JOIN workflow_definitions w ON w.id = i.workflow_definition_id
                                   AND w.tenant_id = i.tenant_id
        WHERE t.tenant_id = $1 AND t.id = $3 AND t.deleted_at IS NULL
          AND (
                t.assignee_user_id = $2
             OR (t.assignee_user_id IS NULL AND EXISTS (
                    SELECT 1 FROM user_roles ur
                    -- A grant of a deleted role is not a grant (#487).
                    JOIN roles ro ON ro.id = ur.role_id AND ro.tenant_id = ur.tenant_id
                                 AND ro.deleted_at IS NULL
                    -- Nor is a service account offered one (ADR-0054).
                    JOIN users holder ON holder.id = ur.user_id AND holder.kind = 'PERSON'
                    WHERE ur.tenant_id = $1 AND ur.user_id = $2 AND ur.deleted_at IS NULL
                      AND ur.role_id = t.candidate_role_id
                      AND (ur.valid_from IS NULL OR ur.valid_from <= current_date)
                      AND (ur.valid_to   IS NULL OR ur.valid_to   >= current_date)
                      AND (t.candidate_department_id IS NULL
                           OR ur.department_id IS NULL
                           OR ur.department_id = t.candidate_department_id)
                ))
          )
        "#,
        r#"
        "#,
        tenant_id,
        user_id,
        task_id
    )
    .fetch_optional(pool)
    .await?;

    Ok(found.is_some())
}

/// Whether anybody can decide the task: the clause alone, with no caller
/// ([#761]).
///
/// The claim's check. `service::task::claim_task` asks it under the instance
/// lock and refuses a task this answers `false` for, so a claim and the inbox
/// read the same SQL and agree about a task as of the claim. The lock orders
/// the claim against the task's own transitions, not against a delete of the
/// user or department an edge names, or a creator's move out of their
/// department, none of which takes an instance lock: a claim and such a write
/// that commit together can still leave a claimed task nobody can decide. No
/// lock is built for that ([#909], **D-165** A): the same write made after
/// the claim leaves the same task, so ordering the two would change nothing.
/// **Not a Rust copy of
/// the clause**, which is what #761's product owner asked the claim not to be:
/// the text is `with_claimed_clause!`'s, as in the three statements above.
///
/// A task that is not open answers `true`, as the clause passes it. The claim
/// has refused it as closed before asking. The document's `deleted_at` is not
/// read: whether a task can be decided is not whether its document is listed,
/// and the claim has found the task already.
///
/// [#761]: https://github.com/sujanto-gaws/kelir/issues/761
/// [#909]: https://github.com/sujanto-gaws/kelir/issues/909
pub async fn can_be_decided<'e, E: PgExecutor<'e>>(
    executor: E,
    tenant_id: Uuid,
    task_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let found = with_claimed_clause!(
        query_scalar,
        r#"
        SELECT 1 AS "found!"
        FROM workflow_tasks t
        -- Each row in the task's tenant, as the page has it (#918): a task
        -- whose instance runs another tenant's definition has no edge this
        -- tenant can judge, and is not claimed on the strength of that.
        JOIN documents d ON d.id = t.document_id AND d.tenant_id = t.tenant_id
        JOIN workflow_instances i ON i.id = t.workflow_instance_id AND i.tenant_id = t.tenant_id
        JOIN workflow_definitions w ON w.id = i.workflow_definition_id
                                   AND w.tenant_id = i.tenant_id
        WHERE t.tenant_id = $1 AND t.id = $2
        "#,
        r#"
        "#,
        tenant_id,
        task_id
    )
    .fetch_optional(executor)
    .await?;

    Ok(found.is_some())
}

#[cfg(test)]
mod tests {
    /// **The clause is written once, and all four statements read it**
    /// ([#635] AC13, [#761]).
    ///
    /// The list, its count and the detail gate each answer *is this task
    /// waiting for me*, and [#279] is what it costs when they disagree. #530
    /// kept three copies of the clause identical by hand. The clause is now
    /// `with_claimed_clause!`'s text, and this reads the source for a copy
    /// written back into a statement, or a statement that stopped splicing it.
    /// The claim's check, [`super::can_be_decided`], is the fourth since #761,
    /// which asked that the claim reuse the clause's SQL and not copy it.
    ///
    /// [#279]: https://github.com/sujanto-gaws/kelir/issues/279
    /// [#635]: https://github.com/sujanto-gaws/kelir/issues/635
    /// [#761]: https://github.com/sujanto-gaws/kelir/issues/761
    #[test]
    fn the_claimed_clause_is_identical_in_all_four_statements() {
        let source = include_str!("inbox.rs");
        let code = source
            .split("#[cfg(test)]")
            .next()
            .expect("the code above the tests");

        // The clause's first line of SQL, which nothing else in the file says.
        let marker = "AND (t.status NOT IN ('CREATED', 'ASSIGNED', 'IN_PROGRESS')";
        assert_eq!(
            code.matches(marker).count(),
            1,
            "the claimed clause is written more than once, or not at all"
        );

        let in_macro = code
            .find("macro_rules! with_claimed_clause")
            .expect("the macro");
        let clause = code.find(marker).expect("the clause");
        let first_statement = code.find("pub async fn ").expect("a statement");
        assert!(
            in_macro < clause && clause < first_statement,
            "the clause is not the macro's text"
        );

        for name in [
            "list_for_caller",
            "count_for_caller",
            "is_visible_to",
            "can_be_decided",
        ] {
            let start = code
                .find(&format!("pub async fn {name}"))
                .unwrap_or_else(|| panic!("{name} is gone"));
            let body = &code[start..];
            let end = body[1..]
                .find("\npub async fn ")
                .map_or(body.len(), |at| at + 1);
            assert!(
                body[..end].contains("with_claimed_clause!("),
                "{name} does not splice the claimed clause"
            );
        }
    }

    /// **The clause asks nothing about who is looking** ([#761]).
    ///
    /// Until #761 its first disjunct, `t.assignee_user_id IS DISTINCT FROM
    /// $2`, passed every task the caller did not hold, so an unclaimed task
    /// nobody could decide stayed offered. The clause now judges every open
    /// task, and the claim's check binds no caller at all, so a clause that
    /// read the caller or the assignee again would either exempt the unclaimed
    /// arm or compare the task's id with a user's.
    ///
    /// [#761]: https://github.com/sujanto-gaws/kelir/issues/761
    #[test]
    fn the_clause_reads_neither_the_caller_nor_the_assignee() {
        let source = include_str!("inbox.rs");
        let code = source
            .split("#[cfg(test)]")
            .next()
            .expect("the code above the tests");
        let start = code
            .find("macro_rules! with_claimed_clause")
            .expect("the macro");
        let end = start + code[start..].find("\n}\n").expect("the end of the macro");
        let sql: String = code[start..end]
            .lines()
            .map(|line| line.split("--").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");

        assert!(!sql.contains("$2"), "the clause reads the caller");
        assert!(
            !sql.contains("assignee_user_id"),
            "the clause reads the assignee"
        );
    }
}
