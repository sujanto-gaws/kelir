# JSON Workflow Schema Specification (JWSS)
**Version:** 1.0.0
**Status:** Draft Standard
**Target Stack:** Rust (Workflow Engine), Vue.js (Workflow Designer)
**Last updated:** 2026-12-22

---

## 1. Introduction

The JSON Workflow Schema Specification (JWSS) defines the structure of a Kelir **workflow definition**: the states a document-bound process moves through, the transitions between them, who may act, under which conditions, and which lifecycle hook handlers guard or react to each transition. It is the **single source of truth** consumed by the backend workflow engine for execution and by the frontend workflow designer for editing and visualization.

A JWSS document is stored whole in `workflow_definitions.definition_json` ([Database Schema](../design/02.%20Database%20Schema.md) §7.1). The `workflow_states` and `workflow_transitions` tables are projections regenerated from it on publish; the JSON is authoritative.

### 1.1 Core Philosophy

- **State-Transition Model:** A workflow is a finite state machine, not BPMN. States are named business steps; transitions are the only way state changes.
- **Fixed Platform Spine:** Workflow states are free-form, but every state MUST map onto the fixed platform `documents.status` enum, so the document lifecycle stays uniform across all workflow shapes (architectures/02 §3.12).
- **Hooks over Hardcoding:** Transition-scoped business rules are declared as `guards` and `actions` — lifecycle hook handler entries per the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) — resolved into the same hook chain as document-type and plugin handlers (architectures/01 §12.4.2).
- **JSON Logic Conditions:** All conditions use JSON Logic restricted to ~~the operators of the [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md)~~ the operators of the [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md)'s **§2.5 conditional tier** (§6.2; corrected 2026-10-09, R-11), guaranteeing polyglot parity with form evaluation. String expressions in older documents (`"amount > 10000000"`) are superseded.
- **Published Means Immutable:** A published definition is never edited; changes create the next revision. Running instances execute the revision they started with.

### 1.2 Definitions

| Term | Definition |
| :--- | :--- |
| **State** | A named step of the process (`MANAGER_APPROVAL`). Holds task creation and assignment configuration. |
| **Transition** | A directed edge between two states, triggered by an action, optionally conditioned and guarded. |
| **Action** | The verb a caller invokes to fire a transition (`APPROVE`, `RETURN`). `AUTO` transitions fire without a caller. |
| **Guard** | A `before_workflow_transition` hook handler scoped to one transition. May veto. |
| **Transition Action (hook)** | An `after_workflow_transition` hook handler scoped to one transition. Runs after commit. |
| **Assignment Rule** | The object resolving who may act on a task or transition (user, role, department scope, expression). |
| **Revision** | The stored version of a workflow definition (`workflow_definitions.version`). Distinct from the JWSS spec `version` field. |

### 1.3 Conformance

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**, **MAY**, and **OPTIONAL** are to be interpreted as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

An implementation is **conformant** if it:

1. Accepts every workflow definition that validates against the JWSS Meta-Schema for its declared `version`, and rejects every one that does not.
2. Enforces every structural rule of Section 8 at publish time — a definition violating any S-rule MUST NOT reach `ACTIVE` status.
3. Executes guards and actions through the lifecycle hook chain with the semantics of the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md), never through a private mechanism.
4. Pins running instances to the definition revision they started with.

> **Kelir note (added 2026-12-21, [#1206](https://github.com/sujanto-gaws/kelir/issues/1206), [ADR-0057](../architectures/adr/0057.%20A%20Definition%20Is%20Judged%20by%20the%20Rules%20of%20the%20Specification%20Version%20It%20Declares,%20and%20a%20Tightening%20Takes%20a%20New%20Version.md)).** Kelir's server carries a table of JWSS versions, today `1.0.0` alone, and judges a definition by the meta-schema of the version it declares. One declaring another `1.x.y` is judged by the newest version carried, and is not refused for its version, within the `version` property's own limit of 40 characters. **A change that would refuse a definition this version accepts takes a new minor version of JWSS**, with its own meta-schema file; a revision of Section 12 may clarify, correct an example or accept more, and may not narrow (R-31). `1.0.0` is the rules as they stand at Kelir `v1.1.0`: the revisions R-31 lists narrowed it in place, before this rule. The older version stays carried for the window of [API Stability Policy](../standards/07.%20API%20Stability%20Policy.md) §3.1; once it is removed, a definition declaring it is judged by the newer rules.

Where this document and the Meta-Schema disagree, **the Meta-Schema is normative**.

---

## 2. Root Schema Structure

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `workflowKey` | `string` | Yes | Unique, immutable key of the workflow (`purchase_requisition_standard`). Pattern `^[a-z][a-z0-9_]*$`. |
| `version` | `string` | Yes | The JWSS specification version this document conforms to (`"1.0.0"`). A validator for the 1.x line MUST reject a different major version. This is **not** the definition revision — that is `workflow_definitions.version`. |
| `name` | `string` | Yes | Human-readable name. |
| `description` | `string` | No | — |
| `initialState` | `string` | Yes | Code of the state a new instance starts in. MUST reference a declared state (S1). |
| `states` | `array` | Yes | Ordered array of State Objects (Section 3). Minimum 2. |
| `transitions` | `array` | Yes | Array of Transition Objects (Section 4). Minimum 1. |
| `variables` | `array` | No | Declared workflow variables (Section 6). |
| `settings` | `object` | No | Engine options (e.g. `cancelableBy`, default due hours). |

Every string property this document declares that an engine stores in a column carries a `maxLength` equal to that column's, and §9.1 collects them. A property that is bounded only by the storage is a property whose definition publishes and then fails while somebody is holding the task ([#259](https://github.com/sujanto-gaws/kelir/issues/259)).

---

## 3. State Object

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `code` | `string` | Yes | Unique within the definition, `SCREAMING_SNAKE_CASE` (`FINANCE_APPROVAL`). |
| `name` | `string` | Yes | Display name. |
| `mapsToDocumentStatus` | `string` | Yes | One of the fixed platform statuses: `DRAFT`, `SUBMITTED`, `IN_REVIEW`, `PENDING_APPROVAL`, `APPROVED`, `REJECTED`, `RETURNED`, `COMPLETED`, `ARCHIVED`, `CANCELLED`. |
| `isFinal` | `boolean` | No (default `false`) | Final states end the instance; no outgoing transitions allowed (S4). |
| `task` | `object` | No | Task Specification (§3.1). Present when entering this state creates a human task; absent for pass-through states. |

### 3.1 Task Specification

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `taskDefinitionKey` | `string` | Yes | Stable key (`finance_approval`) recorded on `workflow_tasks.task_definition_key`. |
| `taskName` | `string` | Yes | Display name. |
| `taskType` | `string` | No (default `APPROVAL_TASK`) | Enum: `USER_TASK`, `APPROVAL_TASK`, `REVIEW_TASK`, `SERVICE_TASK`, `SIGNATURE_TASK`, `DATA_ENTRY_TASK`. |
| `assignment` | `object` | Yes | Assignment Rule (Section 5). |
| `dueInHours` | `number` | No | Relative due time; sets `workflow_tasks.due_at`. |
| `escalation` | `object` | No | `{ "afterHours": number, "assignment": AssignmentRule }` — consumed by the escalation scheduler. |

`dueInHours` is **relative and not absolute** because a definition outlives every instance that runs it: an absolute date in one would be wrong for every instance after the first. An engine MUST stamp `workflow_tasks.due_at` when the task is generated and MUST NOT recompute it afterwards — a deadline that moved when the definition was revised is a deadline nobody agreed to. Kelir computes the stamp in the database, so it shares a clock with every later comparison against it ([#185](https://github.com/sujanto-gaws/kelir/issues/185)).

`escalation` is **stored and not executed**, ~~for the reason §7's `guards` and `actions` are~~ because FR-WF-010 is unscheduled and there is no scheduler. *(Corrected 2026-09-24, R-6: `guards` and `actions` both run now, §5.3.)* A definition may declare one and nothing will act on it. Lateness is made *visible* — `workflow_tasks.due_at` and the inbox's overdue indicator — and nothing acts on it automatically.
| `priority` | `string` | No (default `NORMAL`) | Enum: `LOW`, `NORMAL`, `HIGH`, `URGENT`. |

---

## 4. Transition Object

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `from` | `string` | Yes | Source state code. MUST be declared (S2). |
| `to` | `string` | Yes | Target state code. MUST be declared (S2). |
| `action` | `string` | Yes | Enum: `SUBMIT`, `APPROVE`, `REJECT`, `RETURN`, `RESUBMIT`, `DELEGATE`, `ESCALATE`, `CANCEL`, `COMPLETE`, `AUTO`. |
| `allowedBy` | `string` \| `object` | Conditional | Assignment Rule (Section 5) or shorthand string (§5.2). REQUIRED unless `action` is `AUTO` (S5). |
| `condition` | `object` | No | JSON Logic expression over the condition context (Section 6). The transition is eligible only when it evaluates `true`. |
| `requiresComment` | `boolean` | No | Default `false`. When `true`, the caller MUST supply a comment with the decision that fires this transition; an engine MUST refuse the transition otherwise (S12). MUST NOT be `true` on an `AUTO` transition. |
| `guards` | `array` | No | Hook Registration Entries (Lifecycle Hook Contract §3) merged into the `before_workflow_transition` chain, scoped to this transition. |
| `actions` | `array` | No | Hook Registration Entries merged into the `after_workflow_transition` chain, scoped to this transition. |

Multiple transitions MAY share `from` and `action` with disjoint `condition`s; the engine evaluates them in document order, except that the fallback (S7) is evaluated last whatever its position, and fires the first eligible one (S7; the exception stated 2026-10-10, R-14).

### 4.1 `requiresComment` is per edge, not per workflow

A comment is mandatory on the **transition**, because that is the granularity at which the answer differs: an approval is self-explaining and a refusal is not, so `REJECT` and `RETURN` are the edges a workflow author usually marks and `APPROVE` is the one they usually do not. A workflow-level setting could not express that, and a hard-coded rule — *rejections always need a reason* — would decide for every deployment a question that belongs to whoever writes the workflow.

The comment itself is stored on the decision record and on the history row (Database Schema §7.6, §7.8, §7.11), which is what makes the requirement worth stating: a reason captured where the decision is not visible would not be read.

**`AUTO` is excluded** for the reason §5.3 refuses two assignee types at save: there is no caller on an `AUTO` transition, so `requiresComment: true` on one would be an edge that can never fire — a stalled instance nobody is told about, produced by a definition that published cleanly.

### 4.2 `from` and `to` MAY name the same state

A transition whose `from` equals its `to` is legal, and it means *send it round again*: the state is re-entered, its `task` generates a fresh task, and the document does not move. Nothing in this section requires the two to differ, and the rules that constrain such an edge are the ones that constrain every other — S3 keeps the `(from, action, to)` triples unique, S4 keeps it off a final state, and **S6 is what stops a self-edge becoming a process that cannot end**, because a final state must still be reachable and a self-edge alone does not reach one.

An engine MUST record it in the history like any other transition. That row is the one a reader most needs and the one an engine is most tempted to drop: somebody decided something, at a time, with a reason, and the document stayed where it was. A history missing it has a gap exactly where a person acted, and nothing on the screen says the gap is there.

Kelir enforced the opposite until [#259](https://github.com/sujanto-gaws/kelir/issues/259) — a `CHECK` constraint on the history table required the two states to differ — so a definition using a self-edge saved, published, and then failed on the decision that fired it. The constraint was dropped rather than the construct: this specification is the normative document, and an implementation detail is not a reason to narrow it.

---

## 5. Assignment Rule Object

Used by `transitions[].allowedBy`, `task.assignment`, and `task.escalation.assignment`.

### 5.1 Structure

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `assigneeType` | `string` | Yes | Enum: `USER`, `ROLE`, `DEPARTMENT_ROLE`, `OWNER`, `MANAGER_OF_OWNER`, `EXPRESSION`. |
| `userId` | `string` | Conditional | REQUIRED when `assigneeType` is `USER`. |
| `roleCode` | `string` | Conditional | REQUIRED when `assigneeType` is `ROLE` or `DEPARTMENT_ROLE`. |
| `departmentScope` | `string` | No | `REQUESTED_DEPARTMENT`, `OWNER_DEPARTMENT`, or a department code. Only meaningful with `DEPARTMENT_ROLE`. A `ROLE` rule takes no scope: a role within a department is `DEPARTMENT_ROLE`, and Kelir refuses a `ROLE` rule carrying one at publish (§5.3; added 2026-10-21, R-16). `REQUESTED_DEPARTMENT` is the document's `requested_for_department_id`, which must name a department of the document's tenant that is not deleted, as `OWNER_DEPARTMENT`'s must; an `INACTIVE` one still resolves (added 2026-11-06, R-21). `OWNER_DEPARTMENT` is the department of the document's owner, `documents.created_by`, read from that user's `users.department_id` (D-99). The two words are matched as written and before any department code, so a department *coded* `REQUESTED_DEPARTMENT` or `OWNER_DEPARTMENT` is never named by a scope; Kelir refuses such a code when a department is created (added 2026-11-06, R-20). A department code must name a live department of the definition's tenant when the definition is published, or the publish is refused as `DEPARTMENT_NOT_LIVE` (§5.3; added 2026-11-07, R-23). |
| `expression` | `object` | Conditional | JSON Logic resolving to a user id or role code. REQUIRED when `assigneeType` is `EXPRESSION`. |

Delegation windows (`delegations`, Database Schema §3.8) are applied by the assignment resolver after the rule resolves; they are not part of the rule.

A window applies **only where the rule resolves to a person** — `USER` or `OWNER`. A `ROLE` or `DEPARTMENT_ROLE` assignment produces a task with no assignee, offered to everybody who holds the role, and there is no one person's work in it to redirect; redirecting it would turn a queue item into somebody's task at the moment it was created.

A window also does not reach back: a task already assigned when a window opens stays where it is. Handing over work already in somebody's hands is a separate action taken on the task itself (`POST /api/v1/workflow/tasks/{id}/delegation`), which changes who the open task is for and **does not fire a transition**. `DELEGATE` remains in §4's `action` vocabulary and is fired by nothing, for the reason `AUTO` is: a definition may declare such an edge, and no caller reaches it.

### 5.2 Shorthand Strings

For compactness, `allowedBy` MAY be a string, normalized as:

| Shorthand | Normalized rule |
| :--- | :--- |
| `"OWNER"` | `{ "assigneeType": "OWNER" }` |
| `"ROLE:X"` | `{ "assigneeType": "ROLE", "roleCode": "X" }` |
| `"USER:X"` | `{ "assigneeType": "USER", "userId": "X" }` |

Validators MUST accept both forms; the engine normalizes to the object form before evaluation.

---

### 5.3 What Kelir resolves, and what it refuses

**Informative — an implementation note, not a change to the vocabulary above.** JWSS declares six `assigneeType` values. Kelir resolves four and **refuses the other two at save time**, naming what would have to exist first; a definition using one of them cannot be stored, let alone published. Recorded here because a specification that lists six and an implementation that serves four is exactly the gap a workflow author discovers at the worst moment.

| `assigneeType` | Kelir | Why |
| :--- | :--- | :--- |
| `USER` | resolves | `users` |
| `ROLE` | resolves | `roles.role_code` — an unclaimed role task is claimed by whoever takes it, unless no `APPROVE`, `REJECT` or `RETURN` edge out of its state resolves: Kelir then offers it to nobody and refuses its claim as `ASSIGNMENT_UNRESOLVED` (added 2026-11-06, R-22, [#761](https://github.com/sujanto-gaws/kelir/issues/761)) |
| `DEPARTMENT_ROLE` | resolves | `roles` plus `user_roles.department_id`, which has carried a department-scoped grant since `0002` |
| `OWNER` | resolves | `documents.created_by`, ~~whoever submits the document~~ the document's creator, whoever submits it (corrected 2026-10-08, [#666](https://github.com/sujanto-gaws/kelir/issues/666): the submit, the resubmit, the decision and the reassign all read the creator, the product owner's answer to [#579](https://github.com/sujanto-gaws/kelir/issues/579)'s Q1). **In an `assignment`**, the task goes to the creator, also when somebody else submitted the document. **In an `allowedBy`**, the edge is refused with a 403 to anybody but the creator, or a delegate deciding a task delegated from the creator, so a `RESUBMIT` edge `allowedBy: "OWNER"` refuses a submitter who is not the creator. **No `SUBMIT` edge is fired**: a first submit enters `initialState` without a transition, so a `SUBMIT` edge's `allowedBy` is read by nothing, and anybody holding `document:submit` can submit another user's draft |
| `DEPARTMENT_ROLE` with `departmentScope: "OWNER_DEPARTMENT"` | resolves; **accepted at publish**, and **refused at run time** as `ASSIGNMENT_UNRESOLVED` at `…departmentScope` when the owner has no live department | The owner's `users.department_id`, which must name a department of this tenant that is not deleted. An `INACTIVE` department still resolves, and so does the department of an owner who has since been deleted. A deleted department is refused with a message naming it. **Known limit:** a task stores the department in `workflow_tasks.candidate_department_id` when it is raised, and an edge's `allowedBy` reads the owner's department again at each decision and reassign. If the owner moves department in between, the task is still offered to the old department while the edge admits the new one. A task whose `assignment` and `allowedBy` both use the scope then cannot be decided by anybody ~~who is not in both departments~~ who does not satisfy both, the task in the old department and the edge in the new one, until an administrator reassigns it ~~to a user in the new department, or to the role~~ to a user who holds the edge's role through a grant scoped to the new department or to none, or to the role, which clears the department the task stored ([ADR-0042](../architectures/adr/0042.%20An%20Administrator%20Reassigns%20an%20Open%20Task%20and%20Nothing%20Cancels%20One.md) §2). **A user satisfies a department through a grant of the role scoped to that department or to none**: the scope is the grant's `user_roles.department_id`, not the user's own `users.department_id`, and a grant with no department satisfies every scope ([ADR-0021](../architectures/adr/0021.%20AllowedBy%20Authorizes%20and%20Does%20Not%20Select.md)), so somebody who holds the role each of the two names through a grant with no department decides the task throughout (corrected 2026-10-08, [#666](https://github.com/sujanto-gaws/kelir/issues/666)). The limit is about a task already raised: a transition is refused, and raises no task, when the owner has no live department and no other decision edge out of the state resolves, also when only the edges carry the scope (added 2026-11-07, R-24, [#765](https://github.com/sujanto-gaws/kelir/issues/765)) |
| `MANAGER_OF_OWNER` | **refused** | There is no user-to-manager edge in the schema. `departments.manager_party_id` names a **party**, and party-to-user is not a resolvable relation — FR-ORG-002's reporting line is unbuilt. Resolving it by guesswork would route an approval to somebody chosen by a coincidence of data |
| `EXPRESSION` | **refused** | ~~The evaluator exists; the context does not.~~ The evaluator exists and so does §6.1's condition context; the directory does not (corrected 2026-10-21, R-17). §6.1's condition context is document, formData, variables and actor, ~~**of which Kelir builds only part** (§6.1's implementation note; added 2026-10-09, R-12)~~ **which Kelir builds as §6.1 states it** (R-17), and an expression resolving to a *principal* needs a directory nothing reads |

Refused at **save** rather than at run time, for the reason JFSS gives about a stored definition generally: a definition is written once and executed many times, and the execution path has no good failure. A workflow that publishes cleanly and then cannot assign its first task is a stalled instance nobody is told about.

**`REQUESTED_DEPARTMENT` is refused at run time in the same way** (added 2026-11-06, R-21, [#763](https://github.com/sujanto-gaws/kelir/issues/763)). A document that names no requested department, or names one that is not a live department of its tenant, deleted or another tenant's, is refused as `ASSIGNMENT_UNRESOLVED` at `…departmentScope` at the submit, resubmit or decision it reaches, and keeps its status; the message names the department. A reassign of a task whose only decision edges are scoped to it is refused as `TARGET_CANNOT_DECIDE` for every target. An `INACTIVE` department still resolves. Until R-21 Kelir took a named id as it was, so a deleted department, or another tenant's, which the column's foreign key admits, resolved. Where only the decision edges out of a state are scoped to it, the transition entering the state is refused when none of them resolves, and no task is raised to be refused at each decision (added 2026-11-07, R-24, [#765](https://github.com/sujanto-gaws/kelir/issues/765), below). **Known limit:** a task stores the department in `workflow_tasks.candidate_department_id` when it is raised and keeps it, so a department deleted after the raise still admits the task's holders while an edge scoped to it is refused at each decision; once no decision edge out of the state resolves, the task is offered to nobody and its claim is refused (R-22, [#761](https://github.com/sujanto-gaws/kelir/issues/761)). Nothing stops a department from being deleted while a document or task names it, and no lock holds the department between the read and the commit; both are [#902](https://github.com/sujanto-gaws/kelir/issues/902)'s. (A publish does hold the department codes a definition names, below; that lock is not taken at run time.)

**`OWNER_DEPARTMENT` is refused at run time, not at save**, because what it depends on is not in the definition. Whether a document's owner has a live department is a fact about that document and that user, so a definition using the scope publishes, and a document whose owner has none is refused at the submit, resubmit, decision or reassign it reaches, ~~with nothing written~~ and keeps its status; a refused decision or reassign writes nothing, and a first submission on a numbering rule that allows gaps loses the number it was allocated (corrected 2026-11-04, [#699](https://github.com/sujanto-gaws/kelir/issues/699): such a rule allocates and commits the number before the submission's transaction, and the scope is resolved inside it). A document whose only scoped rules are the decision edges out of the state it enters is refused at that transition when none of the edges resolves, rather than raising a task whose every decision is refused (added 2026-11-07, R-24, [#765](https://github.com/sujanto-gaws/kelir/issues/765), below); where another decision edge resolves, the task is raised and only the edge scoped to the owner's department is refused at the decision.

~~The same applies to `guards` and `actions`: they are **stored and not executed** as of `v0.5.0`, because there is no hook chain to merge them into (architectures/01 §12.4.2 is unbuilt).~~ **`guards` and `actions` were stored and not executed as of `v0.5.0`**, when there was no hook chain to merge them into. **Both run in Kelir now** (corrected 2026-09-24, R-6):

| Entry | Kelir runs it | Since |
| :--- | :--- | :--- |
| `guards` | In the `before_workflow_transition` chain, **on an `AUTO` transition taken from a `SERVICE_TASK` state only**; a decided transition does not yet invoke them. A guard returning `MODIFY` is refused at the workflow call site. A guard's `currentStatus` (LHCS §4) is the `mapsToDocumentStatus` of the transition's source state, on every hop of a chain of automatic steps, and not the status the decision that reached the service state started from (added 2026-12-10, R-27, [#758](https://github.com/sujanto-gaws/kelir/issues/758)) | Sprint 14, [ADR-0036](../architectures/adr/0036.%20The%20Hook%20Chain%20Ships%20Its%20Before%20Half%20First.md) |
| `actions` | In the `after_workflow_transition` chain, after every committed transition, decided or automatic, delivered through the outbox with retries | Sprint 20, [ADR-0041](../architectures/adr/0041.%20Every%20Workflow%20Transition%20Writes%20an%20Outbox%20Event,%20and%20After-Hooks%20Are%20Its%20First%20Consumer.md) |

They were accepted rather than refused while unexecuted so that definitions authored then did not have to be rewritten when the chain landed, and the engine said so in one place — a stored handler must not be read as evidence that it runs. [SDD](../design/01.%20System%20Design%20Document.md) §8.5.4 is where Kelir's chain is described.

**`allowedBy` is enforced**, and this sentence exists because for one release it was not. It was parsed, validated here at save, projected to `workflow_transitions.allowed_by_json` and read by nothing ([#226](https://github.com/sujanto-gaws/kelir/issues/226)) — a control that looked like the one beside it and was the one above it. The engine now checks the chosen transition's rule against the actor before it moves the instance, using the same resolver a task's `assignment` uses, so the four resolvable assignee types mean the same thing on an edge as on a task.

**It authorizes; it does not select.** Where a state offers two transitions for one action, `condition` chooses between them (S7, fallback last) and `allowedBy` is then applied to the one chosen. A caller who may not take that edge is refused rather than routed down the next — an approver silently taking a branch the definition did not point them at is a worse outcome than the refusal, because a rejection routed as a return reads as their own decision.

**A task's `assignment` and a transition's `allowedBy` are two controls and both apply.** They coincide in the common shape and ~~§8's example~~ §10's example (R-15) has them differ: a `RESUBMIT` out of `RETURNED`, a state that declares no task at all.

**A task is not raised when a role one of its edges names is not live.** Entering a state that declares a task resolves the task's `assignment`, and also checks that every `ROLE` or `DEPARTMENT_ROLE` named by the `allowedBy` of a transition out of that state is a live role in the tenant. If one is not, the transition is refused as `ASSIGNMENT_UNRESOLVED` at `transitions.<from>.<action>.allowedBy.roleCode`, as an unresolvable `assignment` is. A task whose decision is already certain to be refused is an approval that has silently stopped ([#509](https://github.com/sujanto-gaws/kelir/issues/509)). **One edge is enough**: a live `APPROVE` does not excuse a dead `REJECT`.

**A task is not raised when none of its decision edges resolves** (added 2026-11-07, R-24, **D-141** E, [#765](https://github.com/sujanto-gaws/kelir/issues/765)). The paragraph above judges only an edge's role, so an edge whose department scope, user or owner cannot resolve did not stop the raise: the task was raised, and every decision on it was refused, the same silently stopped approval by another route. Entering a state that declares a task now also judges the state's **decision edges**, the transitions out of it whose `action` is `APPROVE`, `REJECT` or `RETURN`, after the task's own `assignment` resolves and after the role check above, which still runs first. An edge **resolves** when its `allowedBy` passes the two steps a decision's own check takes, against the document: a `USER` whose `userId` parses as a uuid and names a live user of the tenant; `OWNER` when the document's creator is a live user of the tenant; a `ROLE` whose code a live role of the tenant has; a `DEPARTMENT_ROLE` whose role is live and whose scope resolves, which is no scope, a `REQUESTED_DEPARTMENT` naming a live department of the tenant, an `OWNER_DEPARTMENT` where the creator's `users.department_id` is a live department of the tenant, or a code a live department of the tenant has. An `INACTIVE` department and a user's `status` are not read, so both resolve. It is the clause by which Kelir hides a task (R-22), and it does not ask who the approver is. **One resolving edge is enough**, unlike the role check above, which needs every edge's role live. When the state has at least one decision edge and none resolves, the transition is refused as a 422 `VALIDATION_ERROR` with one detail per decision edge, in definition order, each `code: "ASSIGNMENT_UNRESOLVED"`, `rule: "assignment"`, at `transitions.<from>.<action>.allowedBy.<field>`. `<field>` is `userId` for a `USER` edge, or for an `OWNER` edge whose creator is not live; `assigneeType` for an `OWNER` edge on a document with no recorded creator; `roleCode`; or `departmentScope`. The message is the edge's own reason, such as *this document names no requested department, so REQUESTED_DEPARTMENT resolves to nothing*, followed by a sentence saying that no `APPROVE`, `REJECT` or `RETURN` edge out of the state resolves and the transition is refused rather than raising the task. The rule applies wherever a task is raised: the submit, the resubmit, and a decision that enters a state with a task. **A state with no decision edge raises its task as before**, such as a `RETURNED` state whose `OWNER` correction task only `RESUBMIT` leaves, and a state that declares no task is not judged.

- **Nothing is written.** A refused submit leaves the document `DRAFT` with no instance, task, history row or outbox event, and on a `GAPLESS` numbering rule no number is used; on a rule that allows gaps the first submission loses the number it was allocated, as a refused `OWNER_DEPARTMENT` does above (R-19). A refused resubmit leaves the document `RETURNED`, with its number, and the instance in its returned state. A refused decision leaves the decided task open, the instance in its state and the document's status unchanged.
- **No lock is added.** Roles are read `FOR KEY SHARE`, as the role check above reads them; users and departments are read without a lock. A user or department deleted between the check and the commit can still leave a raised task nobody can decide. The run-time refusal is the backstop: every decision on such a task is refused as `ASSIGNMENT_UNRESOLVED`, and the task is offered to nobody, claimed or not (R-22).
- **A task already raised is not re-judged.** A task stranded by data that changed after its raise, a user, owner, role or department deleted, an owner moved out of a department, or a requested department deleted ([#902](https://github.com/sujanto-gaws/kelir/issues/902)), stays hidden and refused as before, and so does a task raised before this rule whose edges never resolved. Its repair is the data ([Installation and Deployment](../operations/01.%20Installation%20and%20Deployment.md) §9); nothing cancels a task ([ADR-0042](../architectures/adr/0042.%20An%20Administrator%20Reassigns%20an%20Open%20Task%20and%20Nothing%20Cancels%20One.md)).

**A role a definition names is checked live at publish, not at save** (R-10, **D-111**, [#572](https://github.com/sujanto-gaws/kelir/issues/572)). Publishing reads every `ROLE` and `DEPARTMENT_ROLE` named by a task's `assignment` (an object) or a transition's `allowedBy` (an object, or the §5.2 shorthand `"ROLE:X"`, which only `allowedBy` takes), and refuses the definition while one of them is not a live role in the tenant: a role that was deleted, or a code no role has. A role of the same code in another tenant does not count. The refusal is a 422 `VALIDATION_ERROR`, and each place that names such a role is one validation detail, reported as §8's rules are: a `path`, `rule: "liveRole"`, `code: "ROLE_NOT_LIVE"` and a `message`. The path is `definition.states.<i>.task.assignment.roleCode` or `definition.transitions.<i>.allowedBy.roleCode` in object form, and `definition.transitions.<i>.allowedBy` for the shorthand, which is a string. The definition stays `DRAFT` and nothing is written. A task's `escalation.assignment` is not checked, because nothing executes it (§3.1). Publish and save details are addressed by position in the submitted body (`definition.states.<i>…`, `definition.transitions.<i>…`), while the run-time refusals above are addressed by state code and action (`transitions.<from>.<action>…`).

- **Why at publish:** without the check, a definition naming a dead role published, and the first document submitted to it was refused as `ASSIGNMENT_UNRESOLVED`, in front of whoever submitted it, which is [#259](https://github.com/sujanto-gaws/kelir/issues/259)'s shape: a definition that publishes and then fails.
- **Why not at save:** a save is narrowed by what the document alone can show to be unrunnable ([ADR-0019](../architectures/adr/0019.%20A%20Workflow%20Definition%20Is%20Narrowed%20at%20Save%20Time.md)); what depends on the tenant's data is checked at publish. An answer given at save would be stale by the publish anyway.
- **Against a concurrent delete:** the publish holds the roles it names `FOR KEY SHARE` until it commits. A role delete locks the role `FOR UPDATE`, which conflicts with that lock, and refuses while an `ACTIVE` revision names the role (**D-91** (3)). So a publish and a delete of one role do not both succeed: whichever takes the role first, the other is refused.
- **Against a concurrent edit:** the publish locks the definition's row and reads the definition inside its own transaction, before it takes the roles, so the definition whose roles it checks is the one it publishes. An edit to the draft waits for the publish and is then refused, because the revision is no longer a draft. An edit that committed first is the definition read.
- **What it does not change:** a revision published before this rule may name a role that was already deleted, and the run-time refusals above still apply to it.

**A department code a definition names is checked live at publish, in the same way** (added 2026-11-07, R-23, **D-142**, [#764](https://github.com/sujanto-gaws/kelir/issues/764)). Publishing reads every `departmentScope` that is a department code on a `DEPARTMENT_ROLE` rule in a task's `assignment` or a transition's `allowedBy`, and refuses the definition while one of them names no live department of the tenant: a department that was deleted, or a code no department has. A department of the same code in another tenant does not count, and an `INACTIVE` department is live, as it resolves at run time. A code is matched exactly as written: case is not folded, spaces are not trimmed, and `""` is a code. The two scope words are not codes (§5.1), and neither a `ROLE` rule's scope, which is refused as `ROLE_TAKES_NO_SCOPE` instead, nor a rule with no scope, nor a task's `escalation.assignment` is checked, as D-111 does not check them. Each place that names such a code is one validation detail in the same 422 `VALIDATION_ERROR`: a `path`, `rule: "liveDepartment"`, `code: "DEPARTMENT_NOT_LIVE"` and a `message` naming the code. The path is `definition.states.<i>.task.assignment.departmentScope` or `definition.transitions.<i>.allowedBy.departmentScope`. In one refusal these details come last: the `ROLE_TAKES_NO_SCOPE` details, the condition-path details (§6.4), the `ROLE_NOT_LIVE` details, then the `DEPARTMENT_NOT_LIVE` details, each group in document order, states before transitions. A definition with an S-rule fault (§8), or any other fault the save-time checks find, is refused for that alone, and its departments are not checked until it is fixed. The definition stays `DRAFT` and nothing is written. Saving does not check it. **Against a concurrent delete:** the publish holds the departments it names `FOR KEY SHARE` until it commits, taken after the definition's row and its roles. A department delete locks the department `FOR UPDATE` before it counts what still points at it, which conflicts with that lock: a publish that arrives while a delete holds the department waits, and then finds it gone and is refused; a delete that arrives while a publish holds it waits for the publish, and then deletes it. **A delete is not refused because a published revision names the department**, unlike a role's (D-91 (3)); that refusal is [#902](https://github.com/sujanto-gaws/kelir/issues/902)'s. **A revision already published is not re-checked**, and a task scoped to a department deleted since is refused at run time as `ASSIGNMENT_UNRESOLVED` at `…departmentScope`, as before.

**A `departmentScope` on a `ROLE` rule is refused at publish** (R-16, **D-114** A, [#613](https://github.com/sujanto-gaws/kelir/issues/613)). A `ROLE` rule is offered to everybody who holds the role in the tenant, and Kelir's resolver never read a scope on one, so a definition carrying one published cleanly and assigned tenant-wide. Kelir's publish refuses the definition while a task's `assignment` or a transition's `allowedBy` is a `ROLE` object carrying a `departmentScope`; the §5.2 shorthand `"ROLE:X"` is a string and cannot carry one. Any value counts, `""` included. The refusal is a 422 `VALIDATION_ERROR`, and each such rule is one validation detail, reported as `ROLE_NOT_LIVE` is: a `path`, `rule: "roleScope"`, `code: "ROLE_TAKES_NO_SCOPE"` and a `message` naming the value and `DEPARTMENT_ROLE`, which is how a role within a department is said. The path is `definition.states.<i>.task.assignment.departmentScope` or `definition.transitions.<i>.allowedBy.departmentScope`. In one refusal these details come before the `ROLE_NOT_LIVE` details, each group in document order, states before transitions. A definition with an S-rule fault (§8), or any other fault the save-time checks find, is refused for that alone, and neither the scopes, nor the roles, nor the departments are checked until it is fixed, nor the condition paths (§6.4; added 2026-10-21, R-17; departments added R-23). The check reads the definition the publish locked, and takes no lock of its own. The definition stays `DRAFT` and nothing is written. Saving does not check it, so a draft may carry the scope until it is published. A task's `escalation.assignment` is not checked, because nothing executes it (§3.1). **A revision already published is not re-checked, and keeps assigning tenant-wide**: its scope is ignored, as it was before. Why at publish and not honoured: **D-114** A. Honouring the scope would change what a published revision assigns from its next task, and give two ways to say what `DEPARTMENT_ROLE` says; a refusal at publish changes no published revision and leaves drafts editable.

---

## 6. Conditions and Variables

### 6.1 Condition Context

`condition` expressions evaluate against a context object:

```json
{
  "document": { "status": "...", "documentTypeId": "...", "documentNumber": "...", "documentTypeKey": "..." },
  "formData": { },
  "variables": { },
  "actor":    { "userId": "...", "roles": [], "departmentId": "..." }
}
```

*The block above lost `"amount": 45000000` and gained `documentTypeId` and `documentNumber` on 2026-10-21 (R-17), so that it shows every path an engine builds and no other.*

~~**Informative — an implementation note, not a change to the context above** (added 2026-10-09, R-12). Kelir's engine builds part of it. `EvaluationContext::as_json` (`workflow/service/engine.rs`) gives JSON Logic `document` as `{status, documentTypeId, documentNumber}`, `actor` as `{userId}`, the document's form payload as `formData`, and the instance's `variables`. **It does not fill in `document.amount`, `document.documentTypeKey`, `actor.roles` or `actor.departmentId`.** A condition on one of them reads `null`, which evaluates cleanly, so the edge it guards is typically not eligible and the S7 fallback is taken with no warning: a branch chosen because the data was missing, which §6.4 does not intend and §6.4's refusal does not catch, because nothing failed to evaluate. Kelir's workflow editor does not offer the four ([User Manual](../operations/03.%20User%20Manual.md) §10.6), and a condition wanting the amount reads it from `formData`. Building them is [#706](https://github.com/sujanto-gaws/kelir/issues/706). Recorded here for §5.3's reason: a context that names a path and an engine that leaves it empty is a gap a workflow author discovers at the worst moment.~~

**The context is normative, and it is these paths** (restated 2026-10-21, R-17, **D-115** B, [#706](https://github.com/sujanto-gaws/kelir/issues/706)). An engine MUST build each path below with the value it names, for a variable `source` and for a transition `condition` alike. Kelir's publish refuses a definition whose condition or `source` reads any other path (§6.4). Kelir builds all of them in `EvaluationContext::as_json` (`workflow/service/engine.rs`).

| Path | Carries | When there is none |
| :--- | :--- | :--- |
| `document.status` | The document's status, a member of the platform enum (S9). **On an `AUTO` transition it is the `mapsToDocumentStatus` of the transition's source state**, on the first hop of a chain of automatic steps and on every later one, which is the status the document holds in that state; a decided transition's `condition` reads the status before the decision (added 2026-12-10, R-27, [#758](https://github.com/sujanto-gaws/kelir/issues/758)) | Never absent |
| `document.documentTypeId` | The document type's id, `documents.document_type_id`, as a UUID string | Never absent |
| `document.documentNumber` | The document's business number, `documents.document_number` | `null` while the document has none |
| `document.documentTypeKey` | The document type's key **as stored**: `document_types.type_code`, upper-case for a type created since [#873](https://github.com/sujanto-gaws/kelir/issues/873), e.g. `"PURCHASE_REQUISITION"`; a type stored before may be lower-case, and is read as stored | Never absent: a document always has a type |
| `actor.userId` | The acting user's id | `null` with no actor |
| `actor.roles` | The acting user's role codes (`roles.role_code`), sorted: every role the user holds live, read at the submit or decision that evaluates it | `[]` for a user holding no role, and with no actor |
| `actor.departmentId` | The acting user's `users.department_id` as stored, as a UUID string, with no check that the department is live | `null` for a user with no department, and with no actor |
| `formData` | The document's form payload, the server's copy, and any key under it | A key the payload does not hold reads `null` |
| `variables` | The instance's variables, keyed as §6.3 declares them | `{}` at instance start, while a `source` computes them |

- **`documentTypeKey` is the stored spelling, upper-case since [#873](https://github.com/sujanto-gaws/kelir/issues/873).** [DTDS](Document%20Type%20Definition%20Schema.md) §2's `documentTypeKey` is lower-case and is stored upper-cased as `type_code`: Kelir's `POST /document-types` upper-cases the code it is sent, and refuses one that differs from a live type's only in case. A type stored before that may be lower-case, and is read as stored. The context carries the stored spelling: for a type created upper-case, a condition comparing it to `"purchase_requisition"` never matches, and one comparing it to `"PURCHASE_REQUISITION"` does.
- **`actor.roles` holds codes, not ids**, because every role a definition names is a code (§5.1) and an id differs per tenant. It is an array, so a condition tests it with `in` (`{"in": ["APPROVER", {"var": "actor.roles"}]}`), and an index segment (`actor.roles.0`) reads one element. It is read fresh, not taken from the access token, whose roles are those of the sign-in.
- **The actor is the person acting**: the submitter at a submit or resubmit, the decider at a decision. It is never the user a delegate decides for.
- **There is no `document.amount`.** A document has no amount of its own, so a condition wanting one reads it from the form, as `formData.amount` (§10's example). §6.1's block named `document.amount` until R-17, and Kelir never built it.

### 6.2 Operators

Conditions MUST use only operators ~~registered in the [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md).~~ in the [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md)'s **§2.5 conditional tier**, the tier a form's `conditional.logic` uses: §2.1 and §2.2 in full, plus the comparison, logical, membership and presence operators (corrected 2026-10-09, R-11). Read literally, *registered* admitted §2.1 and §2.2 alone, the `calculate` sections, and that excluded every comparison a condition exists for. Kelir's save-time check already holds conditions to §2.5 (`CONDITIONAL_OPERATORS`, used by ~~`workflow/domain/jwss.rs`~~ `kelir-backend/kelir-schema/src/workflow/domain/jwss.rs`, moved 2026-12-16 by [ADR-0053](../architectures/adr/0053.%20The%20Schema%20Crate%20Is%20a%20Workspace%20Member%20Inside%20kelir-backend%20and%20Carries%20Kelir's%20Release%20Version.md)), so the text now says what the code does. Custom operators require registration there first — the same polyglot-parity rule as form calculations (JFSS S8.1.1).

An engine MUST evaluate a condition with the **same evaluator it evaluates form logic with**. A routing condition is the same kind of expression against different data, and a second evaluator here would lose polyglot parity on the surface that decides who approves a document.

### 6.3 Variable Declaration

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `key` | `string` | Yes | Pattern `^[a-z][a-z0-9_]*$`; stored in `workflow_variables`. |
| `dataType` | `string` | Yes | Enum: `STRING`, `NUMBER`, `BOOLEAN`, `DATE`, `JSON`. |
| `source` | `object` | No | JSON Logic computing the initial value from the condition context at instance start. A value the `dataType` cannot hold, such as an object for a `STRING` or `null` for a `NUMBER`, leaves the variable unset and the instance starts, which is also what a `source` that cannot be evaluated does at instance start (a `condition` that cannot be evaluated, §6.4, still stops the transition); a condition then reads the variable as `null` (added 2026-12-10, R-28, [#824](https://github.com/sujanto-gaws/kelir/issues/824)). |

### 6.4 Evaluation Failure

A condition that **cannot be evaluated** — an operator that throws, a division by zero, an argument of the wrong shape — MUST stop the transition. An engine MUST NOT treat the failure as `false`.

The distinction matters because `false` is not a neutral answer. It sends the process down the fallback S7 declares, which is a *different branch chosen because the intended one broke*, and the instance then continues as though the routing rule had been consulted and had declined. Nothing in the record would say that it never ran. A workflow that routes wrongly on a bad expression is worse than one that refuses to move.

An expression that evaluates cleanly to a non-boolean is a different case: JSON Logic is truthy-typed, and `0` or `""` has told the engine something. Only a failure to evaluate at all is unknown.

Because the failure depends on the data, it cannot be caught by §8's S10 at save time: the expression may be entirely well formed and use only registered operators, and break on the third document it meets.

**A condition that reads a path §6.1 does not have is refused at publish** (added 2026-10-21, R-17, **D-115** B, [#706](https://github.com/sujanto-gaws/kelir/issues/706)). Such a path is not a failure to evaluate. It reads `null`, which evaluates cleanly, so the edge it guards is typically not eligible and S7's fallback is taken with no warning: a branch chosen because the data was missing, which the refusal above does not catch. Kelir's publish refuses the definition while a transition's `condition` or a variable's `source` reads, through `var`, `missing` or `missing_some`, a path outside the context Kelir builds:

```text
document.status    document.documentTypeId    document.documentNumber    document.documentTypeKey
actor.userId       actor.roles, and an index under it (actor.roles.0)    actor.departmentId
formData, and any path under it
variables.<key>, where <key> is declared in the definition's variables (§6.3)
  and any path under it, unless every declaration of <key> is STRING, NUMBER, BOOLEAN or DATE
a root alone: document, actor, formData or variables
```

*The block above said `variables.<key> and any path under it` until 2026-12-10 (R-29, [#823](https://github.com/sujanto-gaws/kelir/issues/823)).*

- **What is a path.** A `var` whose operand is a string, or an array whose first element is a string, reads that path; an array's second element is a default and does not excuse the path. ~~A `var` whose path is not a string, or is empty, reads no path and is not refused.~~ **A default is read too when the array opens with a string or a number**, so `{"var": ["formData.x", {"var": "document.amount"}]}` is refused for `document.amount`; a literal default reads nothing, so `["formData.x", 0]` reads `formData.x` alone, and an array opening with `null` or a boolean takes no default: `[null, X]` and `[true, X]` evaluate `X` and drop its answer, so the branch never moves, though an evaluation error in `X` can still surface, and both are accepted (corrected 2026-10-30, R-18, [#789](https://github.com/sujanto-gaws/kelir/issues/789)). `{"var": 0}`, `null`, `[]` and `""` read no path and are not refused for it, and nor is `[1, "document.amount"]`, whose second element is a literal string; the three that hand on the context are refused where a body or a stored variable would read it, below. A number is an element's index in a body and reads `null` at a condition's root, and **D-136** A leaves it accepted. A `var` that works its path out is refused, below.
- **What `missing` and `missing_some` read** (added 2026-10-30, R-18, [#789](https://github.com/sujanto-gaws/kelir/issues/789)). A string among the names reads that path, and a list inside the list holds names too, read as literal names at any depth. An expression among the operands is walked for what it reads, `missing_some`'s count included, so `{"missing_some": [{"var": "document.amount"}, ["formData.a"]]}` is refused for `document.amount`. An expression standing where a name goes is refused besides, below. A `missing_some` with fewer than two operands, or a non-array operand, asks about no name and answers `[]`, so nothing in it is a computed name.
- **What is not walked.** In `map`, `filter`, `reduce`, `all`, `some` and `none`, ~~only the first operand, the array, reads the context; the others read its elements, so~~ the first operand, the array, reads the context, and so does `reduce`'s third operand, its initial value, which is evaluated once in the outer scope before there is an element (corrected 2026-10-30, R-18, [#789](https://github.com/sujanto-gaws/kelir/issues/789)). The body reads the elements, so a plain path in it is not read, which holds only while the element is not the context (below), and `{"some": [{"var": "formData.lines"}, {">": [{"var": "qty"}, 1]}]}` is accepted. A `source` reading a declared `variables.<key>`, or any path under it that the block above admits, is accepted, though at instance start it reads `{}` (§6.1). `allowedBy.expression` and `assignment.expression` are not walked, because `EXPRESSION` is refused at save (§5.3).
- **What the check does not reach** ([#823](https://github.com/sujanto-gaws/kelir/issues/823); added 2026-10-31, R-18; restated 2026-12-10, R-29). ~~A publish reads every path an expression can reach in the context, and a path past a declared variable's key is not checked: `variables.amount.deeper`, `variables.doc.misspelt` and a declared key with no value still read `null`, unrefused. They read `null`, never another value.~~ A path past a declared variable's key is three cases, and only the first is refused:
  - **Past a value with no keys, refused.** A `STRING`, `NUMBER`, `BOOLEAN` or `DATE` variable stores a plain value (§6.3), so `variables.amount.deeper`, `variables.amount.0` or `variables.amount.` over one reads `null` on every document, which a publish can know. It is refused with `CONDITION_PATH_NOT_BUILT`, and the message says the variable's `dataType` has no keys. That holds of a string too: Kelir's evaluator reads `null` for an index or a key past a `STRING` or `DATE` value. A key declared more than once is refused only when every declaration is one of the four, and the message names the first one's `dataType`. A variable with no `dataType`, or another spelling of one, is the meta-schema's to refuse, not this check's.
  - **Past a `JSON` variable's keys, not refused.** `variables.doc.misspelt` reads what the document gave: the keys of a `JSON` value are fixed when the instance starts, from the document, as `formData.<key>`'s are fixed by the payload, and a publish cannot know them.
  - **A declared key with no value, not refused.** A variable with no `source` is left for a later writer, and one whose `source` fails, or answers a value its `dataType` cannot hold (§6.3), is left unset on that document alone, so `variables.<key>` reads `null` there and a value elsewhere.

  Those two still read `null`, never another value.
- **The refusal.** A 422 `VALIDATION_ERROR`, with one validation detail per distinct path per expression, reported as `ROLE_NOT_LIVE` is (§5.3): a `path`, `rule: "conditionPath"`, `code: "CONDITION_PATH_NOT_BUILT"` and a `message` naming the path read and the paths built. For `document.amount` the message names `formData.amount`. The path is `definition.transitions.<i>.condition` or `definition.variables.<i>.source`, in document order, transitions before variables. ~~In one refusal these details come after the `ROLE_TAKES_NO_SCOPE` details and before the `ROLE_NOT_LIVE` details.~~ In one refusal the `ROLE_TAKES_NO_SCOPE` details come first. Then come each transition's `condition` in index order and each variable's `source` in index order, and within an expression its `CONDITION_PATH_NOT_BUILT` details in the order the paths are read (a `var`'s path then its default, `missing_some`'s count then its names, a `reduce`'s source then its initial value), then at most one `CONDITION_PATH_COMPUTED`. The `ROLE_NOT_LIVE` details come next, and the `DEPARTMENT_NOT_LIVE` details last (§5.3; restated 2026-10-30, R-18; R-23). A definition with an S-rule fault (§8), or any other fault the save-time checks find, is refused for that alone. The check reads the definition the publish locked and takes no lock of its own. The definition stays `DRAFT` and nothing is written.
- **What it does not change.** Saving does not check it, so a draft may read such a path until it is published. **A revision already published is not re-checked**: it starts and routes as before, and a condition in it on a path Kelir does not build still reads `null` and takes the fallback without a warning. A revision cloned from it is a draft, and is refused at its publish (added 2026-10-30, R-18).
- **Why at publish and not at evaluation.** A refusal at evaluation would refuse approvals already running, which §9 lets run to completion on the revision they started with, and it could not tell a path Kelir does not build from a `formData` key a document legitimately leaves empty.

**A condition that works out the path it reads is refused at publish** (added 2026-10-30, R-18, [#789](https://github.com/sujanto-gaws/kelir/issues/789)). The check above reads the paths an expression shows, and these shapes show none: the path is worked out as the expression runs, or the read climbs out of the scope it is written in. One the engine does not build would read `null` and take S7's fallback, which is the fault this section refuses, and a publish could not check it. Kelir's publish refuses the definition while a transition's `condition` or a variable's `source` holds any of these:

```text
a var whose operand is an object                         {"var": {"var": "formData.which"}}
a var whose operand is an array opening with an object   {"var": [{"if": [true, "formData", "x"]}, "a"]}
a var whose operand is an array opening with an array    {"var": [[1], "document.amount"]}, the scope jump
a missing or missing_some name that is an expression,    {"missing": {"var": "formData.names"}}
however deep in lists                                    {"missing_some": [1, [[{"var": "formData.names"}]]]}
```

- **In any scope, iterator bodies included.** A plain path in a body reads the element and is not read, but the scope jump works at any depth, and nothing in the shape tells a harmless computed path from a jump. A `var`'s default and `missing_some`'s count are expressions like any other, so one of these shapes there is refused too. A `var`'s operand is checked whole, so one sitting where the engine would never evaluate it is refused as well.
- **The refusal.** A 422 `VALIDATION_ERROR`, in the same detail shape as the path refusal: a `path`, `rule: "conditionPath"`, `code: "CONDITION_PATH_COMPUTED"` and a `message` that names no path, because not knowing the path is the fault. The path is the expression's own, `definition.transitions.<i>.condition` or `definition.variables.<i>.source`. An expression gets at most one such detail, however many of these shapes it holds, after its `CONDITION_PATH_NOT_BUILT` details. A shape reaching a built path is refused all the same.
- **What to write.** Each path as a string, with any default beside it: `{"var": ["formData.x", 0]}`. An iterator's body reads only its element. **The scope jump's refusal has a cost.** The jump is the only way out of a body, so two things can no longer be written at all: comparing a row with a field outside it, `{"var": [[1], "formData.limit"]}`, and iteration metadata, `{"var": [[1], "index"]}`. A checked form is [#826](https://github.com/sujanto-gaws/kelir/issues/826), and it is new design.
- **What it does not change.** What the path refusal does not change, for the same reasons: saving does not check it, a revision already published is not re-checked, and a revision cloned from one is refused at its publish.

**A condition that hands on the context as data is refused at publish too** (added 2026-10-31, R-18, [#789](https://github.com/sujanto-gaws/kelir/issues/789)). A body's plain path reads the element, but the element can be the context, and the engine iterates an object's values, so `{"some": [{"var": ""}, {"==": [{"var": "amount"}, 7]}]}` reads `document.amount` with no path saying so, and published `ACTIVE`. A `JSON` variable stores what its `source` answers, so one holding `document` lets `variables.doc.amount` read it past the check of the declared key. These `var` operands count as the context:

```text
the whole context    ""    null    []    [null]    [""]    ["", d]
a root               "document"    "actor"    "variables"    ["document", d] and the like
```

A bare `formData` is not one: anything under it is built. Kelir's publish refuses them:

- **In an iterator's source or a `reduce`'s initial value**, anywhere inside it, in the expression's own scope: directly, in a literal list, in another operator such as `if`, in a `var`'s default, or in a nested iterator's source or initial value. A value merely derived from one is refused too: `{"if": [{"var": "actor"}, {"var": "formData.rows"}, []]}` as a source reads only what it may and is refused all the same, a cost accepted for a check that reads the whole operand.
- **In the whole `source` of a variable whose `dataType` is `JSON`.** Other `dataType`s are unchanged. `{"!!": [{"var": "document"}]}` as a `JSON` variable's source is refused though it stores a boolean, a cost accepted for a check that reads the whole `source`.
- **The refusal.** `CONDITION_PATH_COMPUTED`, with the same rule and path as the shapes above and one detail for both: an expression holding either, or both, gets at most one. Saving, published revisions and their clones are as they are for those shapes.
- **What stays accepted.** `{"var": "formData"}` in those positions; `document.status` and `actor.roles` as sources; `{"var": ""}` or `{"var": "document"}` as a source inside a body, where they read the element; and the same shapes outside those positions, such as `{"!!": [{"var": "document"}]}`, where the context is a value no path is read from.

---

## 7. Guards and Actions

`guards` and `actions` entries follow the Hook Registration Entry of the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) §3, with ~~two~~ three JWSS-specific constraints:

1. Priorities SHOULD lie in the workflow band **300–499** (architectures/01 §12.4.3). Values outside the band are accepted but WARN at publish. **A value outside 0–32767 is refused**, at save, by the meta-schema (R-30, [#1167](https://github.com/sujanto-gaws/kelir/issues/1167)).
2. A guard result of `REJECT` aborts the transition and surfaces the standard `HOOK_REJECTED` error (Lifecycle Hook Contract §6); the instance stays in `from` state.
3. A handler named in `actions` MUST be of after or both kind (Lifecycle Hook Contract §5.3). A before-only handler there is refused at publish with `HANDLER_KIND_MISMATCH`: after commit, a `MODIFY` is not a write and a `REJECT` is not a veto. *(Added 2026-09-24, R-6.)*

Guards run inside the transition's transaction via `before_workflow_transition`; actions run post-commit via `after_workflow_transition`. Handlers declared here run **only** for their own transition, in the definition revision the instance started with.

---

## 8. Structural Validation Rules

Publish-time rules. A definition failing any rule MUST remain `DRAFT`.

| Rule | Requirement |
| :--- | :--- |
| **S1** | `initialState` references a declared state, and that state has `isFinal: false`. |
| **S2** | Every `transitions[].from` / `.to` references a declared state. |
| **S3** | State `code`s are unique; `(from, action, to)` triples are unique. |
| **S4** | No transition originates from a state with `isFinal: true`. |
| **S5** | Every non-`AUTO` transition declares `allowedBy`; `AUTO` transitions MUST NOT declare it. |
| **S6** | Every state is reachable from `initialState`, and at least one final state is reachable from every non-final state (no dead ends, no orphans). |
| **S7** | Transitions sharing `from` + `action`: at most one of them MAY omit `condition` (the fallback), and it is evaluated last regardless of document order. Where every condition is false and no fallback is declared, the instance MUST NOT move, and the refusal MUST distinguish that case from an action the state does not declare at all. |
| **S8** | Every state that is the target of a non-`AUTO` transition and is not final SHOULD declare a `task`; a stateless wait is a publish WARNING. |
| **S9** | Every `mapsToDocumentStatus` value is a member of the platform enum. At least one state maps to `COMPLETED` or `CANCELLED`. |
| **S10** | All `condition`, `expression`, and variable `source` logic uses registered operators only (§6.2). |
| **S11** | Guard/action handler references resolve at publish time: `core:*` handlers exist; `plugin:*` handlers belong to an installed plugin (a disabled plugin is a WARNING, an unknown one an ERROR). |
| **S12** | An `AUTO` transition MUST NOT declare `requiresComment: true`. There is no caller to supply one, so the edge could never fire (§4.1). |

---

## 9. Storage and Revisioning

- The document is stored in `workflow_definitions.definition_json`; `workflow_key`, `initial_state`, and the projections `workflow_states` / `workflow_transitions` are extracted from it on publish.
- `workflow_definitions.jwss_version` records the declared spec `version`.
- Publishing sets `status = 'ACTIVE'` and freezes the row. Editing an `ACTIVE` definition creates a new row with `version + 1` in `DRAFT`.
- **Publishing a revision does not deprecate the one before it**: both stay `ACTIVE` until one is deprecated. **Deprecating** sets an `ACTIVE` revision's `status = 'DEPRECATED'` and changes nothing else; the row stays frozen, and nothing sets it back to `ACTIVE`. An engine MUST NOT start an instance against a `DEPRECATED` revision, and MUST let an instance already running on it run to completion. Kelir deprecates through `POST /api/v1/workflow/definitions/{id}/deprecation`, and refuses a submission whose document type is still bound to a deprecated revision, rather than routing it to another ([#573](https://github.com/sujanto-gaws/kelir/issues/573), **D-101** B). A document type bound to a revision id that is not a workflow definition of its own tenant, another tenant's or none at all, has its submission refused as `WORKFLOW_NOT_FOUND`; the answer quotes the bound id and nothing of any other tenant's definition (added 2026-11-07, [#774](https://github.com/sujanto-gaws/kelir/issues/774)).
- Running instances reference `workflow_definition_id` (a specific revision) — a newly published revision affects only instances started after it.

### 9.1 A stored string is bounded where it is declared

Every string property an engine projects into a column MUST carry a `maxLength` in the meta-schema, and that bound MUST equal the column's. Kelir's:

| Property | Stored as | `maxLength` |
| :--- | :--- | :--- |
| `version` | `workflow_definitions.jwss_version VARCHAR(40)` | 40 |
| `initialState`, `states[].code`, `transitions[].from` / `.to` | `VARCHAR(64)` columns | 60, via `stateCode` |
| `states[].name` | `workflow_states.name VARCHAR(200)` | 200 |
| `states[].task.taskDefinitionKey` | `workflow_tasks.task_definition_key VARCHAR(64)` | 64 |
| `states[].task.taskName` | `workflow_tasks.task_name VARCHAR(200)` | 200 |
| `variables[].key` | `workflow_variables.variable_key VARCHAR(64)` | 64 |

**A `MUST`, because the failure it prevents is not an implementation's private business.** A definition bounded only by the storage passes every gate this specification defines and then fails at run time, in front of whoever is holding the task and nowhere near the definition that caused it. `stateCode` already carried its bound, which is what shows the omission was an oversight rather than a position: the bound was thought about for one property and not for its neighbours.

**The bound goes in the meta-schema and not into §8**, for the reason S5 and S12 are there rather than in prose: §1.3 makes the meta-schema normative, and a constraint expressible as a keyword is one an off-the-shelf validator enforces for every implementation rather than one each implementation reimplements.

`workflowKey` is deliberately absent from the table. Kelir takes the stored key from the create request rather than from the document, so the document's own `workflowKey` reaches no column; its `maxLength: 100` bounds the identifier this specification defines and is not a storage bound.

An engine whose columns are narrower than a bound above is **not** conforming, and the remedy is to widen the column rather than to refuse the document.

---

## 10. Example

```json
{
  "workflowKey": "purchase_requisition_standard",
  "version": "1.0.0",
  "name": "Standard Purchase Requisition Workflow",
  "initialState": "DRAFT",
  "states": [
    { "code": "DRAFT", "name": "Draft", "mapsToDocumentStatus": "DRAFT" },
    { "code": "MANAGER_APPROVAL", "name": "Manager Approval",
      "mapsToDocumentStatus": "PENDING_APPROVAL",
      "task": {
        "taskDefinitionKey": "manager_approval",
        "taskName": "Manager Approval",
        "assignment": { "assigneeType": "MANAGER_OF_OWNER" },
        "dueInHours": 48,
        "escalation": { "afterHours": 72,
                        "assignment": { "assigneeType": "ROLE", "roleCode": "DEPT_HEAD" } }
      }
    },
    { "code": "FINANCE_APPROVAL", "name": "Finance Approval",
      "mapsToDocumentStatus": "PENDING_APPROVAL",
      "task": {
        "taskDefinitionKey": "finance_approval",
        "taskName": "Finance Approval",
        "assignment": { "assigneeType": "DEPARTMENT_ROLE", "roleCode": "FINANCE_APPROVER",
                        "departmentScope": "REQUESTED_DEPARTMENT" }
      }
    },
    { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED", "isFinal": true },
    { "code": "REJECTED",  "name": "Rejected",  "mapsToDocumentStatus": "REJECTED",  "isFinal": true },
    { "code": "RETURNED",  "name": "Returned",  "mapsToDocumentStatus": "RETURNED" },
    { "code": "CANCELLED", "name": "Cancelled", "mapsToDocumentStatus": "CANCELLED", "isFinal": true }
  ],
  "transitions": [
    { "from": "DRAFT", "to": "MANAGER_APPROVAL", "action": "SUBMIT", "allowedBy": "OWNER" },
    { "from": "MANAGER_APPROVAL", "to": "FINANCE_APPROVAL", "action": "APPROVE",
      "allowedBy": { "assigneeType": "MANAGER_OF_OWNER" },
      "guards":  [ { "hook": "before_workflow_transition",
                     "handler": "core:check_approval_limit", "priority": 300,
                     "config": { "limitField": "amount" } } ],
      "actions": [ { "hook": "after_workflow_transition",
                     "handler": "plugin:erp-connector:reserve_budget", "priority": 320 } ]
    },
    { "from": "MANAGER_APPROVAL", "to": "RETURNED", "action": "RETURN",
      "allowedBy": { "assigneeType": "MANAGER_OF_OWNER" }, "requiresComment": true },
    { "from": "FINANCE_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
      "allowedBy": "ROLE:FINANCE_APPROVER",
      "condition": { "<=": [ { "var": "formData.amount" }, 10000000 ] } },
    { "from": "FINANCE_APPROVAL", "to": "REJECTED", "action": "REJECT",
      "allowedBy": "ROLE:FINANCE_APPROVER", "requiresComment": true },
    { "from": "RETURNED", "to": "MANAGER_APPROVAL", "action": "RESUBMIT", "allowedBy": "OWNER" },
    { "from": "DRAFT",    "to": "CANCELLED", "action": "CANCEL", "allowedBy": "OWNER" },
    { "from": "RETURNED", "to": "CANCELLED", "action": "CANCEL", "allowedBy": "OWNER" }
  ]
}
```

**The example is illustrative of the shape, not a definition Kelir publishes** (added 2026-10-08, R-9). `core:check_approval_limit` is not a handler Kelir ships, so S11 refuses it at publish: Kelir's are `core:continue_always`, `core:set_form_field` and `core:reject_when` ([Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) §5.3), and `plugin:erp-connector:*` needs an installed plugin. `MANAGER_OF_OWNER` is refused at save (§5.3). **Its `SUBMIT` and `CANCEL` edges are never fired**: §5.3 says a first submit enters `initialState` without a transition, and no route fires a `CANCEL` edge, so the `allowedBy` on those edges is read by nothing.

---

## 11. Companion Documents

| Document | Role |
| :--- | :--- |
| [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) | Guard/action entry shape, invocation payload, result contract |
| [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md) | ~~The only operators permitted in conditions and expressions~~ Its **§2.5 conditional tier** is the only operator set permitted in conditions and expressions: every `condition`, assignment `expression` and variable `source` (§6.2; corrected 2026-10-09, R-11) |
| [architectures/01 §12](../architectures/01.%20Basic%20Framework%20Concept%20and%20Architecture.md) | Document lifecycle and hook execution semantics |
| [Database Schema §7](../design/02.%20Database%20Schema.md) | Storage tables and projections |

---

## 12. Revision History

This specification is a **`Draft Standard`** ([naming convention](../standards/02.%20Naming%20Convention.md) §10.1): *the shape may still change; implement at your own risk.* That status is what signals instability, so a change to the shape is recorded here rather than by moving the version — the version starts carrying that signal when the specification becomes an `Active Standard`, where §10.1 makes it the thing that means backwards compatibility. ~~The `1.x` line is validated by one meta-schema~~ Each version of the `1.x` line Kelir carries has its own meta-schema, and **from R-31 a change that would refuse a definition a version accepts moves the version**, to a new minor, and is no longer recorded here as a revision of the same one (restated 2026-12-22, R-31); the major is what §2 already states: *"a validator for the 1.x line MUST reject a different major version."*

| Revision | Date | Change |
| :--- | :--- | :--- |
| **R-1** | 2026-08-28 | **`transitions[].requiresComment` added** (§4, §4.1, S12), for FR-TASK-006 — [#182](https://github.com/sujanto-gaws/kelir/issues/182). A **strict widening**: the property is optional and defaults to `false`, so every document valid before this revision is valid after it and no stored definition needs rewriting. The §10 example marks its `REJECT` and `RETURN` edges, because those are the edges the property exists for. |
| **R-2** | 2026-08-29 | **§5.1 says what a delegation window does and does not do**, for FR-IDM-006, FR-WF-009 and FR-TASK-008 — [#184](https://github.com/sujanto-gaws/kelir/issues/184). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. What changes is the specification being explicit that a window applies only where the rule resolves to a person, that it does not reach back for tasks already assigned, and that the `DELEGATE` action in §4's vocabulary is still fired by nothing — a reader who knew delegation had been built could otherwise have concluded that such an edge now drives it. |
| **R-3** | 2026-08-29 | **§3.1 says what an engine must do with `dueInHours`, and what it must not do with `escalation`**, for FR-WF-011 and FR-TASK-007 — [#185](https://github.com/sujanto-gaws/kelir/issues/185). **No change to the shape**: `dueInHours` was already declared and already constrained by the meta-schema (`exclusiveMinimum: 0`), and nothing is added, removed or re-typed. What changes is the specification stating that the stamp happens at generation and is never recomputed — otherwise two engines could both claim conformance while one let a republished revision shorten a deadline somebody was working to — and that `escalation` is stored and not executed, which a reader could not tell from a table that describes it as *consumed by the escalation scheduler*. |
| **R-4** | 2026-08-29 | **§6.2 gains the one-evaluator rule, §6.4 says what an engine does when a condition cannot be evaluated, and S7 gains the no-match case**, for FR-WF-015 — [#186](https://github.com/sujanto-gaws/kelir/issues/186). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. §6.4 is new text rather than a clarification, and it settles a question two conforming engines could previously answer opposite ways — Kelir itself answered it the other way until this revision, treating an evaluation failure as `false` and falling through to the fallback. S7's addition is the matching obligation at the other end: a definition may leave a gap, and an engine must not paper over it silently. |
| **R-5** | 2026-08-30 | **§4.2 says a self-transition is legal, §9.1 requires every stored string to be bounded where it is declared, and the meta-schema gains five `maxLength` keywords** — [#259](https://github.com/sujanto-gaws/kelir/issues/259), finding 1 of the Sprint 11 independent pass. **A narrowing, and the first one on this line**: R-1 was a strict widening and R-2 to R-4 changed no shape at all. `version` (40), `states[].name` (200), `states[].task.taskDefinitionKey` (64), `states[].task.taskName` (200) and `variables[].key` (64) are bounds a document already had to respect to be storable, so **no document that could ever have run is refused by them** — what changes is that one which could not is refused at save instead of at run time. §4.2 settles the other half the opposite way: Kelir's own `CHECK` forbade a construct this specification permits, and the constraint was dropped rather than the construct. |
| **R-6** | 2026-09-24 | **§5.3 stops saying `guards` and `actions` are stored and not executed, §3.1 stops borrowing that reason for `escalation`, and §7 gains a third constraint: a handler in `actions` is after- or both-kind** — [#519](https://github.com/sujanto-gaws/kelir/issues/519), [ADR-0041](../architectures/adr/0041.%20Every%20Workflow%20Transition%20Writes%20an%20Outbox%20Event,%20and%20After-Hooks%20Are%20Its%20First%20Consumer.md). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. §5.3's sentence had been false for `guards` since [ADR-0036](../architectures/adr/0036.%20The%20Hook%20Chain%20Ships%20Its%20Before%20Half%20First.md) (Sprint 14) and is struck in place rather than deleted. §7's constraint is **a narrowing at publish**, the second on this line after R-5: `actions` naming `core:set_form_field` or `core:reject_when` saved and published before, and is now refused with `HANDLER_KIND_MISMATCH`. A definition already published with one logs an `ERROR` for that handler on each transition it covers (Lifecycle Hook Contract §5.3), rather than doing nothing silently. |
| **R-7** | 2026-09-30 | **§5.1 says which department `OWNER_DEPARTMENT` is, and §5.3 gains a row for it** — [#579](https://github.com/sujanto-gaws/kelir/issues/579), **D-99** = A. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. The scope was declared, published and resolved to nothing, so every task and decision using it was refused. It is now the owner's `users.department_id`, refused at run time when there is none, and §5.3 states the known limit that a task keeps the department it was raised with while an edge reads the current one. |
| **R-8** | 2026-10-08 | **§5.3's `OWNER` and `OWNER_DEPARTMENT` rows are corrected** — [#666](https://github.com/sujanto-gaws/kelir/issues/666), [#579](https://github.com/sujanto-gaws/kelir/issues/579)'s Q1, [ADR-0021](../architectures/adr/0021.%20AllowedBy%20Authorizes%20and%20Does%20Not%20Select.md). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. The `OWNER` row said the owner is the submitter; it is the creator, and the row now says what `OWNER` does in an `assignment` and in an `allowedBy`, and that no `SUBMIT` edge is fired. The known limit said a task scoped both ways needs somebody in both departments; a grant with no department satisfies every scope, and the row now says so and what a reassign clears. Both old texts are struck in place. |
| **R-9** | 2026-10-08 | **§10's example is marked illustrative**: it names a `core:` handler Kelir does not ship, which S11 refuses at publish, and `SUBMIT` and `CANCEL` edges whose `allowedBy` nothing reads, because no such edge is fired. Found by the `v0.9.0` schema gate. **No change to the shape**: the example and the meta-schema are untouched, and a note follows the example. |
| **R-10** | 2026-10-09 | **§5.3 says the roles a definition names are checked live at publish, not at save** — [#572](https://github.com/sujanto-gaws/kelir/issues/572), **D-111**. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. It is **a narrowing at publish**, the third narrowing on this line, after R-5 (at save) and R-6 (at publish): a definition naming a deleted role, or a role code that never existed, published before and is now refused with `ROLE_NOT_LIVE` at each path that names it. The check is tenant-scoped, so a role of the same code in another tenant does not satisfy it, and a task's `escalation.assignment` is not checked. A revision already published is not re-checked. Why at publish and not at save is in §5.3. |
| **R-11** | 2026-10-09 | **§6.2 names the tier a condition's operators come from: the [Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md)'s §2.5** — [#686](https://github.com/sujanto-gaws/kelir/issues/686), **D-110**. **No change to the shape**, and no change to what Kelir accepts: no property is added, removed or re-typed, the meta-schema is untouched, and the save-time check already held conditions to §2.5. What changes is the text. Read literally, *registered in the registry* admitted §2.1 and §2.2, the `calculate` sections, which leave out every comparison, `and`, `or` and `!`, while `workflow/domain/jwss.rs` (`kelir-backend/kelir-schema/src/workflow/domain/jwss.rs` since 2026-12-16, ADR-0053) said the specification contradicted itself and imported §2.5; its comment now cites this revision instead. The old sentence is struck in place. **§1.1's *JSON Logic Conditions* bullet and §11's registry row said the same thing and are qualified the same way**, each struck in place: both named the registry as a whole, and §11's row bounds every assignment `expression` and variable `source` too, which the save-time check holds to the same tier. The visual builder D-110 adds offers a condition the same tier a form's `conditional.logic` gets. |
| **R-12** | 2026-10-09 | **§6.1 gains an informative implementation note: Kelir's engine builds part of the condition context** — found by [#426](https://github.com/sujanto-gaws/kelir/issues/426)'s gate, building the rest is [#706](https://github.com/sujanto-gaws/kelir/issues/706). **Informative, and no change to the shape**: no property is added, removed or re-typed, the meta-schema is untouched, and §6.1's context is unchanged. What changes is that the specification says which paths Kelir fills in (`document.status`, `document.documentTypeId`, `document.documentNumber`, `actor.userId`, `formData`, `variables`) and which it does not (`document.amount`, `document.documentTypeKey`, `actor.roles`, `actor.departmentId`), and that a condition on one of the latter reads `null` and takes the fallback without a warning. §5.3's `EXPRESSION` row points at the note. (Superseded by R-17.) |
| **R-13** | 2026-10-10 | **§9 says what deprecating a revision does** — [#573](https://github.com/sujanto-gaws/kelir/issues/573), **D-101** B. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. §9 said how a revision becomes `ACTIVE` and not how it stops being one, so a reader could not tell that publishing the next revision leaves the previous one `ACTIVE`, or what an engine does with a `DEPRECATED` one. It now says both. An engine starts no instance against a deprecated revision and lets running ones finish, which Kelir's engine has done since [#187](https://github.com/sujanto-gaws/kelir/issues/187); what is new in Kelir is the route that deprecates one. |
| **R-14** | 2026-10-10 | **§4's sentence on sibling transitions names S7's exception** — found by the schema gate on [#719](https://github.com/sujanto-gaws/kelir/pull/719), [#687](https://github.com/sujanto-gaws/kelir/issues/687)'s read-only graph, which marks the fallback *otherwise*. **A clarification, and no change to the shape**: no property is added, removed or re-typed, the meta-schema is untouched, and S7 is unchanged. The sentence said an engine evaluates siblings in document order and fires the first eligible one, which read alone contradicts S7's fallback evaluated last regardless of document order; it now says the fallback is the exception. Kelir's engine already does this: `Graph::candidates` in `workflow/domain/graph.rs` (`kelir-backend/kelir-schema/src/workflow/domain/graph.rs` since 2026-12-16, ADR-0053) puts the fallback last with a stable sort, and `fire` takes the first condition that holds. |
| **R-15** | 2026-10-20 | **§5.3's pointer to the example corrected from §8 to §10** — [#667](https://github.com/sujanto-gaws/kelir/issues/667). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. The sentence on a task's `assignment` and a transition's `allowedBy` sent the reader to §8, the structural validation rules, for an example that is in §10. |
| **R-16** | 2026-10-21 | **§5.3 says a `departmentScope` on a `ROLE` rule is refused at publish, and §5.1 says a `ROLE` rule takes no scope** — [#613](https://github.com/sujanto-gaws/kelir/issues/613), **D-114** A. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched, so it still admits the property on every rule type; the refusal is Kelir's publish check. It is **a narrowing at publish**, the fourth narrowing on this line, after R-5 (at save), R-6 and R-10 (at publish): a definition whose `ROLE` `task.assignment` or `ROLE` `allowedBy` carried a `departmentScope` published before and assigned tenant-wide, the scope ignored, and is now refused with `ROLE_TAKES_NO_SCOPE` at each path that carries one. A role within a department is `DEPARTMENT_ROLE`, which is unchanged. A task's `escalation.assignment` is not checked. A revision already published is not re-checked, and keeps assigning tenant-wide. Why at publish and not honoured is in §5.3. |
| **R-17** | 2026-10-21 | **§6.1's context is normative and drops `document.amount`, and §6.4 says a condition reading a path outside it is refused at publish** — [#706](https://github.com/sujanto-gaws/kelir/issues/706), **D-115** B. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched; the refusal is Kelir's publish check. §6.1's block drops `amount` and shows `documentTypeId` and `documentNumber`, which an engine already built, and a table says what each path carries, including that `documentTypeKey` is the stored upper-case `type_code` and not DTDS §2's lower-case spelling. A document has no amount of its own, so a condition wanting one reads `formData.amount`, and §10's example now does. R-12's informative note, which said Kelir built part of the context and left the rest `null`, is struck in place, because Kelir now builds `document.documentTypeKey`, `actor.roles` and `actor.departmentId`; §5.3's `EXPRESSION` row is corrected with it. §6.4's refusal is **a narrowing at publish**, the fifth narrowing on this line, after R-5 (at save), R-6, R-10 and R-16 (at publish): a definition whose `condition` or variable `source` read `document.amount`, `document.foo`, `actor.email`, an undeclared `variables.<key>` or a path under no root published before and took S7's fallback without a warning, and is now refused with `CONDITION_PATH_NOT_BUILT` at each expression that reads one. Saving is unchanged. A revision already published is not re-checked, and keeps the silent fallback. Why at publish and not at evaluation is in §6.4. |
| **R-18** | 2026-10-30 | **§6.4's publish reads every path an expression can reach in the context, and refuses one it cannot see** — [#789](https://github.com/sujanto-gaws/kelir/issues/789). The limit on that claim, a path past a declared variable's key, is stated in §6.4 ([#823](https://github.com/sujanto-gaws/kelir/issues/823)), and narrowed by R-29. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched; the refusal is Kelir's publish check. **One half was a code bug.** R-17's walk stopped short of what an expression reads: `reduce`'s third operand, its initial value, is evaluated once in the outer scope and was not walked, and there the text was wrong too, saying only an iterator's first operand reads the context. A `var`'s default beside a string or a number, and the expressions among the operands of `missing` and `missing_some`, `missing_some`'s count included, were not walked either. A path outside the context in any of them is now refused with `CONDITION_PATH_NOT_BUILT`, and §6.4's sentence is struck in place. **The other half reverses what the text said.** §6.4 said a `var` whose path is not a string reads no path and is not refused, which stays true of `{"var": 0}` and `[1, "document.amount"]`, and of `null`, `[]` and `""` outside the positions below. A `var` whose operand is an object, or an array opening with an object or an array, the scope jump `[[1], "document.amount"]` among them, and a `missing` or `missing_some` name that is an expression are now refused with `CONDITION_PATH_COMPUTED`, in any scope, iterator bodies included, at most once per expression, because a publish cannot check a path it cannot see; that sentence is struck in place too, and §6.4's sentence on the order of details is restated. **A third class has the same code** (added 2026-10-31): handing the context on as data. A body's plain path reads the element and the element can be the context, so §6.4's *a plain path in it is not read* holds only while it is not. The whole context, or a bare `document`, `actor` or `variables`, is refused anywhere inside an iterator's source or a `reduce`'s initial value, in the expression's own scope, and in the whole `source` of a `JSON` variable, which stores it. **The scope jump's refusal has a cost**, stated in §6.4: comparing a row with a field outside it and reading iteration metadata can no longer be written, and a checked form is [#826](https://github.com/sujanto-gaws/kelir/issues/826). This is **a narrowing at publish**, the sixth narrowing on this line, after R-5 (at save), R-6, R-10, R-16 and R-17 (at publish): a definition holding one of these shapes published before, took S7's fallback without a warning if the path it reached was not built, and is now refused at each expression that holds one, whether or not that path was built. Saving is unchanged. A revision already published is not re-checked, and keeps the silent fallback; a revision cloned from it is refused at its publish. It is at publish and not at save so that a draft stays open, as R-16's check leaves one (§5.3, **D-114** A), and §6.4 says why not at evaluation. A form shares the walk, and ~~its computed `var` is not refused until [#822](https://github.com/sujanto-gaws/kelir/issues/822), **D-135** A~~ its computed `var` is refused at a form's publish since #822 (2026-10-31, **D-135** A, `EXPRESSION_PATH_COMPUTED`; SDD §8.2.3) ([SDD](../design/01.%20System%20Design%20Document.md) §8.2.3). R-17's row stands as history. |
| **R-19** | 2026-11-04 | **§5.3's sentence on a refused `OWNER_DEPARTMENT` stops saying nothing is written** — [#699](https://github.com/sujanto-gaws/kelir/issues/699). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched, and no behaviour changes. A numbering rule that allows gaps allocates and commits a first submission's number before the submission's transaction (`document/service/submit.rs`), and the scope is resolved inside it, so a first submission refused on the scope loses that number. A resubmission allocates none. The old text is struck in place. |
| **R-20** | 2026-11-06 | **§5.1 says the two scope words come before any department code, and that a department may not be coded with one** — [#767](https://github.com/sujanto-gaws/kelir/issues/767). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched, and no JWSS document is refused or newly invalid; the refusal is on Kelir's department API, not on a definition, and no workflow behaviour changes. Kelir's resolver and its inbox clause already matched the words first, so a department coded with one was created and never named; Kelir now refuses that code at creation with a `RESERVED_DEPARTMENT_CODE` detail, matched on the trimmed code and case-sensitively. Nothing is struck, because §5.1 said nothing otherwise. |
| **R-21** | 2026-11-06 | **§5.1 and §5.3 say a requested department must be a live department of the document's tenant** — [#763](https://github.com/sujanto-gaws/kelir/issues/763), the product owner's option A. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched, and no definition is refused at save or publish. It is **a narrowing at run time**: a `DEPARTMENT_ROLE` rule scoped to `REQUESTED_DEPARTMENT` on a document whose requested department is deleted, or another tenant's, resolved before and is now refused as `ASSIGNMENT_UNRESOLVED` at the submit, resubmit or decision it reaches, as `OWNER_DEPARTMENT` already was (D-99). An `INACTIVE` department still resolves. A task already raised keeps the department it stored. Nothing is struck, because §5.1 named the column and said nothing of its department's liveness. |
| **R-22** | 2026-11-06 | **§5.3 says an unclaimed task nobody can decide is not offered, and its claim is refused** — [#761](https://github.com/sujanto-gaws/kelir/issues/761), the product owner's option A. **No change to the shape**: no property is added, removed or re-typed, the meta-schema is untouched, and no definition is refused at save or publish. It is **a narrowing at run time** in Kelir's inbox and claim: a task whose state has at least one `APPROVE`, `REJECT` or `RETURN` edge, none of which resolves as §5.3 resolves a rule, was offered to its role's holders while unclaimed, and is now offered to nobody and its claim refused as `ASSIGNMENT_UNRESOLVED`, as a claimed one was already hidden. A task with no such edge is unchanged. Nothing is struck, because §5.3 said nothing of who sees a task. |
| **R-23** | 2026-11-07 | **§5.3 says the department codes a definition names are checked live at publish, and §5.1 says so of a code** — [#764](https://github.com/sujanto-gaws/kelir/issues/764), **D-142**. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. It is **a narrowing at publish**, after R-10, R-16 and R-17: a definition whose `DEPARTMENT_ROLE` `task.assignment` or `allowedBy` names a department code that is deleted, or that no department of the tenant has, published before and refused its tasks at run time, and is now refused with `DEPARTMENT_NOT_LIVE` at each path that names one, after the `ROLE_NOT_LIVE` details. The scope words, a `ROLE` rule's scope and a task's `escalation.assignment` are not checked; an `INACTIVE` department is live; another tenant's department does not count. A revision already published is not re-checked. Nothing is struck, because §5.1 and §5.3 said nothing of a code's liveness at publish. |
| **R-24** | 2026-11-07 | **§5.3 says a task is not raised when none of its decision edges resolves** — [#765](https://github.com/sujanto-gaws/kelir/issues/765), **D-141** E. **No change to the shape**: no property is added, removed or re-typed, the meta-schema is untouched, and no definition is refused at save or publish. It is **a narrowing at run time**: a submit, resubmit or decision entering a state that declares a task, whose state has at least one `APPROVE`, `REJECT` or `RETURN` edge and none of them resolving as §5.3 resolves a rule, succeeded before and raised a task every decision on which was refused, and is now refused as `ASSIGNMENT_UNRESOLVED`, one detail per decision edge, writing nothing; the document keeps its status. A state with no decision edge is unchanged, and a task already raised is not re-judged. The `OWNER_DEPARTMENT` row, and the `REQUESTED_DEPARTMENT` and `OWNER_DEPARTMENT` paragraphs, gain a sentence each. Nothing is struck, because §5.3 judged only an edge's role at the raise and said nothing of its other kinds there. |
| **R-25** | 2026-11-07 | **§9 says a binding naming no definition of the document type's tenant refuses its submissions** — [#774](https://github.com/sujanto-gaws/kelir/issues/774), construction plan 21 row 30. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. A submit whose type was bound, by a row written directly, to another tenant's revision answered 500; it and one bound to an id no definition has now answer 422 `WORKFLOW_NOT_FOUND` with one text, and write nothing. A deleted or deprecated revision of the tenant's own is still refused as `WORKFLOW_NOT_PUBLISHED`, and a running instance is unaffected. |
| **R-26** | 2026-12-10 | **§6.1 says `document.documentTypeKey` is upper-case for a type created since [#873](https://github.com/sujanto-gaws/kelir/issues/873), and may be lower-case for one stored before** — the product owner's rulings in plan 23 §8 and of 2026-12-10. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched, and no definition is refused. §6.1 said the stored code is upper-case, which `POST /document-types` did not enforce. It now upper-cases a new code and refuses a case twin of a live one; a stored lower-case code is left, and the context still carries it as stored. Nothing is struck, because the context's value is unchanged: the stored spelling. |
| **R-27** | 2026-12-10 | **§5.3's `guards` row says a guard's `currentStatus` is its source state's status, and §6.1's `document.status` row says the same of an `AUTO` transition's `condition`** — [#758](https://github.com/sujanto-gaws/kelir/issues/758), the product owner's ruling of 2026-12-10 ([recorded on the issue](https://github.com/sujanto-gaws/kelir/issues/758#issuecomment-7578914495)). **No change to the shape**: no property is added, removed or re-typed, the meta-schema is untouched, and no definition is refused at save or publish. Kelir built both from the context of the decision that reached the service state, so every hop of a chain of automatic steps read the status that decision started from; LHCS §4 says `currentStatus` is the status before the action, and an automatic step's action starts in its source state. A guard or condition written against the source state's status, refused or not taken before, now holds. A decided transition's `condition` is unchanged. Nothing is struck, because neither row said which status was read. |
| **R-28** | 2026-12-10 | **§6.3's `source` row says a value its `dataType` cannot hold leaves the variable unset** — [#824](https://github.com/sujanto-gaws/kelir/issues/824), the product owner's ruling of 2026-12-10 ([recorded on the issue](https://github.com/sujanto-gaws/kelir/issues/824#issuecomment-7578915109)). **No change to the shape**: no property is added, removed or re-typed, the meta-schema is untouched, and publish is unchanged. **A widening at run time**: a submit whose `source` answered an object or an array into a `STRING`, `NUMBER`, `BOOLEAN` or `DATE`, `null` into any `dataType` but `JSON`, or a string into a `NUMBER` or `BOOLEAN`, was refused as `WRONG_VARIABLE_TYPE` and wrote nothing, and now starts its instance with that variable unset and the others stored; Kelir logs the variable and workflow, not the value. A `JSON` variable, and a `STRING` or `DATE` given a string, a number or a boolean, are unchanged. Nothing is struck, because §6.3 said nothing of such a value. |
| **R-29** | 2026-12-10 | **§6.4 refuses a path past a `STRING`, `NUMBER`, `BOOLEAN` or `DATE` variable's key, and says why the other paths past a key are not refused** — [#823](https://github.com/sujanto-gaws/kelir/issues/823), the product owner's ruling of 2026-12-10 (recorded on the issue). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched; the refusal is Kelir's publish check. It is **a narrowing at publish**, after R-17 and R-18: a definition whose `condition` or variable `source` read `variables.<key>.<anything>` over a variable every declaration of which is one of the four published before and always read `null`, and is now refused with `CONDITION_PATH_NOT_BUILT` at each expression that reads one, in every place §6.4 reads a path. A path past a `JSON` variable's keys, and a declared key with no value, are still accepted, and §6.4 says why. Saving is unchanged. A revision already published is not re-checked, and keeps reading `null`; a revision cloned from it is refused at its publish. §6.4's R-18 bullet is struck in place and restated, and §6.4's block of built paths is restated with a note. |
| **R-30** | 2026-12-18 | **`guards` and `actions` entries are LHCS's Hook Registration Entry, by reference** — [#1167](https://github.com/sujanto-gaws/kelir/issues/1167), the product owner's ruling of 2026-12-18 (option A). **A narrowing of the shape**: `$defs/hookRegistrationEntry` becomes a `$ref` to [LHCS](Lifecycle%20Hook%20Contract.md)'s meta-schema, so `hook` must match LHCS §2's `^(before\|after)_[a-z][a-z0-9_]*$`, `handler` its handler-reference grammar, and `priority` the 0–32767 LHCS's meta-schema bounds it to. Before it, the meta-schema took any string, any non-empty string and any integer. Publish already refused a wrong hook name and a malformed handler (`HOOK_NAME_MISMATCH`, `HANDLER_REFERENCE_INVALID`); **an out-of-range `priority` was refused by nothing**, and the engine cast it to 32 bits, so a value past that wrapped. Each is now also an `INVALID_DEFINITION` at save. **A stored definition carrying one is refused at its next save or publish**; a published one runs as before. No property is added or removed. |
| **R-31** | 2026-12-22 | **A narrowing takes a new minor version of this specification** ([#1206](https://github.com/sujanto-gaws/kelir/issues/1206), [ADR-0057](../architectures/adr/0057.%20A%20Definition%20Is%20Judged%20by%20the%20Rules%20of%20the%20Specification%20Version%20It%20Declares,%20and%20a%20Tightening%20Takes%20a%20New%20Version.md), the product owner's ruling of 2026-12-22). No change to the shape, and `jwss-meta-v1.0.0.json` is unchanged. A Kelir note beside §1.3's conformance rules says Kelir judges a definition by the meta-schema of the version it declares, and one declaring another `1.x.y` by the newest version Kelir carries. This section's introduction said a change to the shape is recorded here "rather than by moving the version": that still holds for a change that refuses nothing a version accepted, and **a change that would refuse one now takes a new minor version, with its own meta-schema file, though the status stays `Draft Standard`**. It holds for a check beside the meta-schema as for the meta-schema. The narrowings above (R-5 and R-30 in the meta-schema; R-6, R-10, R-16, R-17, R-18, R-23 and R-29 at publish; R-21, R-22 and R-24 at run time) were made in place before this rule: `1.0.0` means the rules as they stand at Kelir `v1.1.0`. A narrowing of [LHCS](Lifecycle%20Hook%20Contract.md)'s Hook Registration Entry, which this meta-schema refers to, takes a new minor version of this specification too. |

---

# JWSS v1.0.0 Meta-Schema

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://kelir.dev/schemas/jwss-meta-v1.0.0.json",
  "title": "JWSS Workflow Definition",
  "type": "object",
  "required": ["workflowKey", "version", "name", "initialState", "states", "transitions"],
  "additionalProperties": false,
  "properties": {
    "workflowKey": { "type": "string", "pattern": "^[a-z][a-z0-9_]*$", "maxLength": 100 },
    "version": { "type": "string", "pattern": "^1\\.[0-9]+\\.[0-9]+$", "maxLength": 40 },
    "name": { "type": "string", "minLength": 1 },
    "description": { "type": "string" },
    "initialState": { "$ref": "#/$defs/stateCode" },
    "states": { "type": "array", "minItems": 2, "items": { "$ref": "#/$defs/state" } },
    "transitions": { "type": "array", "minItems": 1, "items": { "$ref": "#/$defs/transition" } },
    "variables": { "type": "array", "items": { "$ref": "#/$defs/variable" } },
    "settings": { "type": "object" }
  },
  "$defs": {
    "stateCode": { "type": "string", "pattern": "^[A-Z][A-Z0-9_]*$", "maxLength": 60 },
    "documentStatus": { "enum": ["DRAFT", "SUBMITTED", "IN_REVIEW", "PENDING_APPROVAL", "APPROVED",
                                 "REJECTED", "RETURNED", "COMPLETED", "ARCHIVED", "CANCELLED"] },
    "jsonLogic": { "type": "object" },
    "hookRegistrationEntry": { "$ref": "https://kelir.dev/schemas/lhcs-meta-v1.0.0.json#/$defs/hookRegistrationEntry" },
    "state": {
      "type": "object",
      "required": ["code", "name", "mapsToDocumentStatus"],
      "additionalProperties": false,
      "properties": {
        "code": { "$ref": "#/$defs/stateCode" },
        "name": { "type": "string", "minLength": 1, "maxLength": 200 },
        "mapsToDocumentStatus": { "$ref": "#/$defs/documentStatus" },
        "isFinal": { "type": "boolean", "default": false },
        "task": { "$ref": "#/$defs/taskSpec" }
      }
    },
    "taskSpec": {
      "type": "object",
      "required": ["taskDefinitionKey", "taskName", "assignment"],
      "additionalProperties": false,
      "properties": {
        "taskDefinitionKey": { "type": "string", "pattern": "^[a-z][a-z0-9_]*$", "maxLength": 64 },
        "taskName": { "type": "string", "minLength": 1, "maxLength": 200 },
        "taskType": { "enum": ["USER_TASK", "APPROVAL_TASK", "REVIEW_TASK", "SERVICE_TASK",
                               "SIGNATURE_TASK", "DATA_ENTRY_TASK"], "default": "APPROVAL_TASK" },
        "assignment": { "$ref": "#/$defs/assignmentRule" },
        "dueInHours": { "type": "number", "exclusiveMinimum": 0 },
        "escalation": {
          "type": "object",
          "required": ["afterHours", "assignment"],
          "additionalProperties": false,
          "properties": {
            "afterHours": { "type": "number", "exclusiveMinimum": 0 },
            "assignment": { "$ref": "#/$defs/assignmentRule" }
          }
        },
        "priority": { "enum": ["LOW", "NORMAL", "HIGH", "URGENT"], "default": "NORMAL" }
      }
    },
    "transition": {
      "type": "object",
      "required": ["from", "to", "action"],
      "additionalProperties": false,
      "properties": {
        "from": { "$ref": "#/$defs/stateCode" },
        "to": { "$ref": "#/$defs/stateCode" },
        "action": { "enum": ["SUBMIT", "APPROVE", "REJECT", "RETURN", "RESUBMIT", "DELEGATE",
                             "ESCALATE", "CANCEL", "COMPLETE", "AUTO"] },
        "allowedBy": {
          "oneOf": [
            { "type": "string", "pattern": "^(OWNER|(ROLE|USER):[A-Za-z0-9._-]+)$" },
            { "$ref": "#/$defs/assignmentRule" }
          ]
        },
        "condition": { "$ref": "#/$defs/jsonLogic" },
        "requiresComment": { "type": "boolean", "default": false },
        "guards": { "type": "array", "items": { "$ref": "#/$defs/hookRegistrationEntry" } },
        "actions": { "type": "array", "items": { "$ref": "#/$defs/hookRegistrationEntry" } }
      },
      "if": { "properties": { "action": { "const": "AUTO" } } },
      "then": {
        "allOf": [
          { "not": { "required": ["allowedBy"] } },
          { "properties": { "requiresComment": { "const": false } } }
        ]
      },
      "else": { "required": ["allowedBy"] }
    },
    "assignmentRule": {
      "type": "object",
      "required": ["assigneeType"],
      "additionalProperties": false,
      "properties": {
        "assigneeType": { "enum": ["USER", "ROLE", "DEPARTMENT_ROLE", "OWNER",
                                   "MANAGER_OF_OWNER", "EXPRESSION"] },
        "userId": { "type": "string" },
        "roleCode": { "type": "string" },
        "departmentScope": { "type": "string" },
        "expression": { "$ref": "#/$defs/jsonLogic" }
      },
      "allOf": [
        { "if": { "properties": { "assigneeType": { "const": "USER" } } },
          "then": { "required": ["userId"] } },
        { "if": { "properties": { "assigneeType": { "enum": ["ROLE", "DEPARTMENT_ROLE"] } } },
          "then": { "required": ["roleCode"] } },
        { "if": { "properties": { "assigneeType": { "const": "EXPRESSION" } } },
          "then": { "required": ["expression"] } }
      ]
    },
    "variable": {
      "type": "object",
      "required": ["key", "dataType"],
      "additionalProperties": false,
      "properties": {
        "key": { "type": "string", "pattern": "^[a-z][a-z0-9_]*$", "maxLength": 64 },
        "dataType": { "enum": ["STRING", "NUMBER", "BOOLEAN", "DATE", "JSON"] },
        "source": { "$ref": "#/$defs/jsonLogic" }
      }
    }
  }
}
```

**Extracted to [`jwss-meta-v1.0.0.json`](jwss-meta-v1.0.0.json) on 2026-08-28**, when the validator was implemented ([#174](https://github.com/sujanto-gaws/kelir/issues/174)). That file and this block are the same document, and `tests/workflow_jwss_meta_schema.rs` compares them — a duplicate nothing checks would drift silently, with the validator enforcing one version while the specification described another.

~~**The Hook Registration Entry is defined locally rather than referenced across documents.**~~ **The Hook Registration Entry is LHCS's, referenced across documents** (restated 2026-12-18, [#1167](https://github.com/sujanto-gaws/kelir/issues/1167), R-30): `$defs/hookRegistrationEntry` is a `$ref` to [`lhcs-meta-v1.0.0.json`](lhcs-meta-v1.0.0.json)`#/$defs/hookRegistrationEntry`, so a validator compiling this meta-schema registers LHCS's under its `$id`, as `kelir-schema` does. What follows is how the local definition came to be, and why it went. The block above used to `$ref` `lhcs-meta-v1.0.0.json`, and ~~there is no such file — the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) §3 defines the shape in prose and has never been extracted~~ there was no such file then: the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) §3 defined the shape in prose and its meta-schema was not extracted until 2026-12-18 (struck and restated 2026-12-18, [#1154](https://github.com/sujanto-gaws/kelir/issues/1154)). A `$ref` to a schema that does not exist is not resolvable by any validator, so extracting this one had to resolve it: `$defs/hookRegistrationEntry` is §3's table, transcribed, with `hook` optional because §3 makes it optional in this position. When an LHCS meta-schema is extracted, this definition is what it must agree with. ~~**It is extracted, and the two do not yet agree** (2026-12-18, [#1154](https://github.com/sujanto-gaws/kelir/issues/1154)): [`lhcs-meta-v1.0.0.json`](lhcs-meta-v1.0.0.json) gives `hook` and `handler` the §2 grammar's patterns and bounds `priority` to 0–32767, where this definition gives `hook` no pattern, requires only a non-empty `handler`, and bounds `priority` only to an integer.~~ **Until R-30 the two did not agree**, in those three ways (struck and restated 2026-12-18, [#1167](https://github.com/sujanto-gaws/kelir/issues/1167)). ~~This definition is unchanged: bringing it to LHCS's narrows what the meta-schema accepts and is a JWSS change of its own.~~ R-30 replaced it with the reference, which is that narrowing (restated 2026-12-18, [#1167](https://github.com/sujanto-gaws/kelir/issues/1167)).

Reachability (S6), fallback ordering (S7), and handler resolution (S11) are beyond JSON Schema expressiveness and MUST be enforced by the publish validator in code. **S11 is not enforced by Kelir as of `v0.5.0`**, and §5.3 says what that means.
