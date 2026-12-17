//! Definitions the save path refuses, shared by the suites that assert each
//! refusal and by the dry-run parity tests that replay them all ([#1140]).
//!
//! Each refusal is built here once, so a suite that sharpens a fixture changes
//! what `rad_form_dry_run.rs` and `workflow_definition_dry_run.rs` replay too.
//! The tests that assert the refusal itself stay where they were, and name the
//! builder they take.
//!
//! [#1140]: https://github.com/sujanto-gaws/kelir/issues/1140

use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// Forms: `rad_jfss_fixtures.rs`
// ---------------------------------------------------------------------------

/// A JFSS definition the save refuses: `pow` is an operator the engine
/// supports and the Calculation Rule Registry does not approve, which is the
/// distinction §2.1 draws.
pub fn unapproved_form() -> Value {
    json!({
        "formId": "not-storable",
        "version": "2.0.1",
        "components": [{
            "id": "t",
            "role": "data",
            "type": "number",
            "key": "t",
            "label": "T",
            "calculate": {"pow": [{"var": "a"}, 2]},
            "validation": {"type": "number"}
        }]
    })
}

// ---------------------------------------------------------------------------
// Workflows: `workflow_definitions.rs` and `workflow_conditions.rs`
// ---------------------------------------------------------------------------

/// The workflow every test in `workflow_definitions.rs` is a mutation of:
/// submitted, approved or rejected, both ends final.
pub fn approval_workflow(key: &str) -> Value {
    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Standard approval",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": "WF-APPROVER" } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true },
            { "code": "REJECTED", "name": "Rejected", "mapsToDocumentStatus": "REJECTED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
              "allowedBy": "ROLE:WF-APPROVER" },
            { "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "REJECT",
              "allowedBy": "ROLE:WF-APPROVER" }
        ]
    })
}

/// The role `workflow_conditions.rs`'s [`branching_workflow`] assigns.
pub const COND_APPROVER_ROLE: &str = "COND-APPROVER";

/// A workflow that branches on the amount: over the threshold goes to the
/// director, under it completes. The shape FR-WF-015 exists for, and JWSS
/// §10's own worked example.
pub fn branching_workflow(key: &str, threshold: i64, fallback: bool) -> Value {
    let mut transitions = vec![json!({
        "from": "MANAGER_APPROVAL", "to": "DIRECTOR_APPROVAL", "action": "APPROVE",
        "allowedBy": format!("ROLE:{COND_APPROVER_ROLE}"),
        "condition": { ">": [{ "var": "variables.amount" }, threshold] }
    })];

    if fallback {
        // The unconditioned edge. S7 evaluates it last whatever its document
        // position, which is why it is written first here.
        transitions.push(json!({
            "from": "MANAGER_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
            "allowedBy": format!("ROLE:{COND_APPROVER_ROLE}")
        }));
    }

    transitions.push(json!({
        "from": "DIRECTOR_APPROVAL", "to": "COMPLETED", "action": "APPROVE",
        "allowedBy": format!("ROLE:{COND_APPROVER_ROLE}")
    }));

    json!({
        "workflowKey": key,
        "version": "1.0.0",
        "name": "Threshold approval",
        "initialState": "MANAGER_APPROVAL",
        "states": [
            { "code": "MANAGER_APPROVAL", "name": "Manager approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "manager_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": COND_APPROVER_ROLE } } },
            { "code": "DIRECTOR_APPROVAL", "name": "Director approval",
              "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskDefinitionKey": "director_approval", "taskName": "Approve the request",
                        "assignment": { "assigneeType": "ROLE", "roleCode": COND_APPROVER_ROLE } } },
            { "code": "COMPLETED", "name": "Completed", "mapsToDocumentStatus": "COMPLETED",
              "isFinal": true }
        ],
        "transitions": transitions,
        "variables": [
            { "key": "amount", "dataType": "NUMBER", "source": { "var": "formData.amount" } }
        ]
    })
}

/// Not JWSS at all.
pub fn not_jwss() -> Value {
    json!({ "states": "several" })
}

/// `cat` on the first edge: real in `datalogic-rs`, absent from the registry,
/// which is the gap JWSS §6.2's bound closes (`OPERATOR_NOT_REGISTERED`).
pub fn with_unregistered_operator(mut definition: Value) -> Value {
    definition["transitions"][0]["condition"] = json!({ "cat": ["a", "b"] });
    definition
}

/// S6's second half: `STUCK` is reachable, has no way out and is not final
/// (`DEAD_END_STATE`).
pub fn with_dead_end(mut definition: Value) -> Value {
    push(
        &mut definition,
        "states",
        json!({
            "code": "STUCK", "name": "Stuck", "mapsToDocumentStatus": "IN_REVIEW"
        }),
    );
    push(
        &mut definition,
        "transitions",
        json!({
            "from": "MANAGER_APPROVAL", "to": "STUCK", "action": "RETURN",
            "allowedBy": "ROLE:WF-APPROVER"
        }),
    );
    definition
}

/// S6's first half: a final state nothing routes to (`UNREACHABLE_STATE`).
pub fn with_unreachable_state(mut definition: Value) -> Value {
    push(
        &mut definition,
        "states",
        json!({
            "code": "ARCHIVED", "name": "Archived", "mapsToDocumentStatus": "ARCHIVED",
            "isFinal": true
        }),
    );
    definition
}

/// S4: an edge out of a final state (`TRANSITION_FROM_FINAL`).
pub fn with_transition_from_final(mut definition: Value) -> Value {
    push(
        &mut definition,
        "transitions",
        json!({
            "from": "COMPLETED", "to": "MANAGER_APPROVAL", "action": "RESUBMIT",
            "allowedBy": "OWNER"
        }),
    );
    definition
}

/// S7: two unconditioned edges on one action (`AMBIGUOUS_FALLBACK`).
pub fn with_ambiguous_fallback(mut definition: Value) -> Value {
    push(
        &mut definition,
        "transitions",
        json!({
            "from": "MANAGER_APPROVAL", "to": "REJECTED", "action": "APPROVE",
            "allowedBy": "ROLE:WF-APPROVER"
        }),
    );
    definition
}

/// S9's second half: no state maps to COMPLETED or CANCELLED
/// (`NO_TERMINAL_STATUS`).
pub fn endless_workflow() -> Value {
    json!({
        "workflowKey": "wf_endless",
        "version": "1.0.0",
        "name": "Endless",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review", "mapsToDocumentStatus": "IN_REVIEW" },
            { "code": "APPROVED", "name": "Approved", "mapsToDocumentStatus": "APPROVED",
              "isFinal": true }
        ],
        "transitions": [
            { "from": "REVIEW", "to": "APPROVED", "action": "APPROVE", "allowedBy": "OWNER" }
        ]
    })
}

/// JWSS §5.3: an assignee type this engine cannot resolve
/// (`ASSIGNEE_TYPE_NOT_RESOLVABLE`).
pub fn with_unresolvable_assignee(mut definition: Value) -> Value {
    definition["states"][0]["task"]["assignment"] = json!({ "assigneeType": "MANAGER_OF_OWNER" });
    definition
}

/// Every workflow definition a save refuses, named for the test that asserts
/// the refusal. The dry-run parity test sends each to all three writes.
pub fn workflow_save_refusals() -> Vec<(&'static str, Value)> {
    let approval = || approval_workflow("wf_refused");

    vec![
        ("a_document_that_is_not_jwss_is_refused_at_save", not_jwss()),
        (
            "an_operator_no_registry_approves_is_refused_in_a_condition",
            with_unregistered_operator(approval()),
        ),
        (
            "an_operator_outside_the_registry_is_refused_before_it_is_stored",
            with_unregistered_operator(branching_workflow("wf_refused", 10, true)),
        ),
        (
            "a_workflow_that_can_deadlock_is_refused_at_save",
            with_dead_end(approval()),
        ),
        (
            "a_state_nothing_routes_to_is_refused_at_save",
            with_unreachable_state(approval()),
        ),
        (
            "a_transition_out_of_a_final_state_is_refused",
            with_transition_from_final(approval()),
        ),
        (
            "two_unconditioned_transitions_on_one_action_are_refused",
            with_ambiguous_fallback(approval()),
        ),
        (
            "a_workflow_nothing_can_finish_is_refused",
            endless_workflow(),
        ),
        (
            "an_assignment_this_engine_cannot_resolve_is_refused_at_save",
            with_unresolvable_assignee(approval()),
        ),
    ]
}

fn push(definition: &mut Value, list: &str, item: Value) {
    definition[list]
        .as_array_mut()
        .unwrap_or_else(|| panic!("`{list}` is a list"))
        .push(item);
}
