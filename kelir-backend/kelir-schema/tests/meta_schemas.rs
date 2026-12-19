//! The crate's meta-schemas compile from the crate alone (#1154).
//!
//! Nothing here reads `docs/`: a consumer of the crate, Kelir Studio first, has
//! only what the crate ships. `kelir-backend/tests/` holds each copy equal to
//! its specification.

use kelir_schema::{document_type, hook};
use serde_json::{json, Value};

/// A minimal DTDS aggregate with one hook registration.
fn aggregate(hook: Value) -> Value {
    json!({
        "documentTypeKey": "purchase_requisition",
        "version": "1.0.0",
        "name": "Purchase Requisition",
        "category": "PROCUREMENT",
        "formKey": "purchase_requisition_form",
        "numbering": { "template": "PR-{year}-{sequence}" },
        "workflowSelectionRules": [{ "workflowKey": "standard" }],
        "hooks": [hook]
    })
}

#[test]
fn the_lhcs_meta_schema_compiles_and_names_its_id() {
    let schema: Value = serde_json::from_str(hook::META_SCHEMA).expect("the copy parses");

    assert_eq!(schema["$id"], json!(hook::META_SCHEMA_ID));
    jsonschema::validator_for(&schema).expect("the LHCS copy compiles");
}

#[test]
fn the_dtds_meta_schema_compiles_with_the_crates_lhcs_copy() {
    let valid =
        aggregate(json!({ "hook": "before_document_submit", "handler": "core:check_budget" }));
    let errors: Vec<String> = document_type::validator()
        .iter_errors(&valid)
        .map(|error| error.to_string())
        .collect();

    assert!(
        errors.is_empty(),
        "a minimal aggregate is refused: {errors:?}"
    );
}

/// Each refusal is LHCS's `hookRegistrationEntry`'s alone: DTDS adds only
/// `required: [hook, handler]`. So the reference resolves to the registered
/// copy rather than to nothing.
#[test]
fn a_hook_is_judged_by_the_lhcs_registration_entry() {
    let entry = |extra: Value| {
        let mut hook = json!({ "hook": "before_document_submit", "handler": "core:check_budget" });
        for (key, value) in extra.as_object().expect("an object") {
            hook[key] = value.clone();
        }
        hook
    };

    for hook in [
        entry(json!({ "handler": "check_budget" })),
        entry(json!({ "hook": "on_submit" })),
        entry(json!({ "priority": 40_000 })),
        entry(json!({ "isEnabled": "yes" })),
        entry(json!({ "owner": "procurement" })),
    ] {
        assert!(
            !document_type::validator().is_valid(&aggregate(hook.clone())),
            "{hook} is accepted"
        );
    }
}

/// A workflow with one guard and one action on its single transition.
fn workflow(guard: Value) -> Value {
    json!({
        "workflowKey": "standard",
        "version": "1.0.0",
        "name": "Standard",
        "initialState": "DRAFT",
        "states": [
            { "code": "DRAFT", "name": "Draft", "mapsToDocumentStatus": "DRAFT" },
            { "code": "DONE", "name": "Done", "mapsToDocumentStatus": "APPROVED", "isFinal": true }
        ],
        "transitions": [{
            "from": "DRAFT",
            "to": "DONE",
            "action": "SUBMIT",
            "allowedBy": "OWNER",
            "guards": [guard],
            "actions": [{ "handler": "core:notify_requester" }]
        }]
    })
}

/// JWSS's `guards` and `actions` entries are LHCS's `hookRegistrationEntry`
/// (#1167): a priority outside the 0–32767 LHCS's meta-schema allows, or a
/// handler outside §2's grammar, is refused by the meta-schema at save, where
/// JWSS's own looser entry let it through.
#[test]
fn a_workflow_hook_entry_is_judged_by_the_lhcs_registration_entry() {
    use kelir_schema::workflow::domain::jwss::validate_definition;

    let shape = |guard: Value| -> Vec<String> {
        validate_definition(&workflow(guard))
            .into_iter()
            .filter(|detail| detail.code == "INVALID_DEFINITION")
            .map(|detail| format!("{} {}", detail.path, detail.message))
            .collect()
    };

    let well_formed = shape(json!({ "handler": "core:check_budget", "priority": 300 }));
    assert!(
        well_formed.is_empty(),
        "a well-formed guard is refused: {well_formed:?}"
    );

    for guard in [
        json!({ "handler": "core:check_budget", "priority": 40_000 }),
        json!({ "handler": "core:check_budget", "priority": -1 }),
        json!({ "handler": "core:check_budget", "priority": 5_000_000_000_i64 }),
        json!({ "handler": "check_budget" }),
        json!({ "hook": "on_submit", "handler": "core:check_budget" }),
    ] {
        assert!(
            !shape(guard.clone()).is_empty(),
            "{guard} passes the meta-schema"
        );
    }
}
