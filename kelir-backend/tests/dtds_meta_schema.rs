//! The DTDS meta-schema, extracted and held (#1138 criterion 5, FR-DTYPE-001).
//!
//! `docs/schema/dtds-meta-v1.0.0.json` is the fenced block that closes
//! `docs/schema/Document Type Definition Schema.md`, extracted unchanged, and
//! `kelir-schema/src/document_type/dtds-meta-v1.0.0.json` is its copy in the
//! crate, for the reason the JFSS and JWSS copies exist: the release image
//! builds from `kelir-backend` alone. Four things are held here: the copy is
//! the extracted file, the extracted file is the block, it compiles, and it
//! decides the specification's own example and one fixture per section as the
//! specification says, or names where it does not.
//!
//! **No DTDS validator exists** (ADR-0053 §2). The document type API takes a
//! different shape, `CreateDocumentTypeRequest`, and validates it in
//! `document_type::domain`. The product owner ruled on the five rules the two
//! decided differently (#1153, DTDS R-5): an `agrees_` test below holds each
//! rule that was brought together, and a `differs_` test each difference that
//! stands, so moving either side fails the test that names it.
//!
//! **The meta-schema is not self-contained.** `hooks` items `$ref` the LHCS
//! meta-schema's `hookRegistrationEntry` by URI, and LHCS's meta-schema is not
//! extracted. The test registers LHCS's fenced block under that URI; a
//! consumer compiling the crate's copy has to do the same.

use std::path::{Path, PathBuf};

use kelir_backend::error::AppError;
use kelir_backend::modules::document_type::domain::{validate_create, CreateDocumentTypeRequest};
use serde_json::{json, Value};

const LHCS_ID: &str = "https://kelir.dev/schemas/lhcs-meta-v1.0.0.json";

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("kelir-backend sits in the repository root")
        .to_path_buf()
}

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));

    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{} parses: {error}", path.display()))
}

fn specification(name: &str) -> String {
    std::fs::read_to_string(repository_root().join("docs/schema").join(name))
        .unwrap_or_else(|error| panic!("{name} is readable: {error}"))
}

/// The last fenced JSON block of a specification: its meta-schema, as
/// `workflow_jwss_meta_schema.rs` reads JWSS's.
fn last_block(text: &str) -> Value {
    let block = text
        .rsplit("```json")
        .next()
        .and_then(|rest| rest.split("```").next())
        .expect("the specification carries a fenced JSON block");

    serde_json::from_str(block).expect("the block parses")
}

fn canonical() -> Value {
    read_json(&repository_root().join("docs/schema/dtds-meta-v1.0.0.json"))
}

fn validator() -> jsonschema::Validator {
    let lhcs = last_block(&specification("Lifecycle Hook Contract.md"));
    let registry = jsonschema::Registry::new()
        .add(LHCS_ID, lhcs)
        .expect("the LHCS URI parses")
        .prepare()
        .expect("the LHCS meta-schema registers");
    let schema: Value =
        serde_json::from_str(kelir_schema::document_type::META_SCHEMA).expect("the copy parses");

    jsonschema::options()
        .with_registry(&registry)
        .build(&schema)
        .expect("the crate's DTDS meta-schema compiles")
}

/// §9's example: the one complete aggregate the specification carries.
fn example() -> Value {
    let text = specification("Document Type Definition Schema.md");
    let section = text.split_once("## 9. Example").expect("§9 is there").1;
    let block = section
        .split_once("```json")
        .and_then(|(_, rest)| rest.split_once("```"))
        .expect("§9 carries a fenced JSON block")
        .0;

    serde_json::from_str(block).expect("§9's example parses")
}

/// §9's example. Every fixture below starts from it, so each is refused for
/// its own edit alone.
fn base() -> Value {
    example()
}

/// The base with `edit` applied.
fn with(edit: impl FnOnce(&mut Value)) -> Value {
    let mut aggregate = base();

    edit(&mut aggregate);
    aggregate
}

#[test]
fn the_crate_copy_matches_the_extracted_file() {
    let copy = read_json(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("kelir-schema/src/document_type/dtds-meta-v1.0.0.json"),
    );

    assert_eq!(
        copy,
        canonical(),
        "kelir-schema's DTDS meta-schema has drifted from docs/schema/dtds-meta-v1.0.0.json. \
         The canonical file wins: copy it over kelir-schema/src/document_type/."
    );
}

#[test]
fn the_extracted_file_is_the_specifications_block() {
    assert_eq!(
        canonical(),
        last_block(&specification("Document Type Definition Schema.md")),
        "docs/schema/dtds-meta-v1.0.0.json has drifted from the fenced block in \
         docs/schema/Document Type Definition Schema.md. They are one document; change both."
    );
}

#[test]
fn the_crate_copy_compiles() {
    validator();
}

/// §9's example, the one complete aggregate the specification carries, is
/// accepted as written. Until DTDS R-4 the `template` pattern's lookahead
/// admitted `{sequence}` only as the first brace token and refused
/// `PR-{year}-{sequence}`, which §3.1 and S5 allow.
#[test]
fn accepts_the_specifications_example() {
    let errors: Vec<String> = validator()
        .iter_errors(&example())
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "§9's example is refused: {errors:?}");
}

/// §4's, §5's and §6's fragments, each in the aggregate it belongs to.
#[test]
fn accepts_each_sections_fragment_in_a_complete_aggregate() {
    let validator = validator();
    let text = specification("Document Type Definition Schema.md");

    for (heading, key) in [
        ("## 4. Workflow Selection Rules", "workflowSelectionRules"),
        ("## 5. Attachment Rules", "attachmentRules"),
        ("## 6. Hooks", "hooks"),
    ] {
        let section = text.split_once(heading).expect("the section is there").1;
        let fragment = section
            .split_once("```json")
            .and_then(|(_, rest)| rest.split_once("```"))
            .expect("the section carries a fragment")
            .0;
        let fragment: Value =
            serde_json::from_str(&format!("{{{fragment}}}")).expect("the fragment parses");
        let aggregate = with(|aggregate| aggregate[key] = fragment[key].clone());

        assert!(
            validator.is_valid(&aggregate),
            "{heading}'s fragment is refused"
        );
    }
}

/// One refusal per section of the aggregate, each a rule the meta-schema
/// itself states.
#[test]
fn refuses_one_fixture_per_section() {
    let validator = validator();

    for (section, aggregate) in [
        (
            "§2 documentTypeKey pattern",
            with(|a| a["documentTypeKey"] = json!("Purchase Requisition")),
        ),
        (
            "§2 additionalProperties",
            with(|a| a["owner"] = json!("procurement")),
        ),
        (
            "§3 template without {sequence}",
            with(|a| a["numbering"]["template"] = json!("PR-{year}")),
        ),
        (
            "§3 {sequence} twice",
            with(|a| a["numbering"]["template"] = json!("PR-{sequence}-{sequence}")),
        ),
        (
            "§3 unknown token",
            with(|a| a["numbering"]["template"] = json!("PR-{sequence}-{day}")),
        ),
        (
            "§3 sequencePadding",
            with(|a| a["numbering"]["sequencePadding"] = json!(13)),
        ),
        (
            "§4 minItems",
            with(|a| a["workflowSelectionRules"] = json!([])),
        ),
        (
            "§5 category pattern",
            with(|a| a["attachmentRules"][0]["category"] = json!("quotation")),
        ),
        (
            "§6 hook required",
            with(|a| a["hooks"] = json!([{ "handler": "core:check_budget" }])),
        ),
        (
            "§6 handler grammar",
            with(|a| {
                a["hooks"] =
                    json!([{ "hook": "before_document_submit", "handler": "check_budget" }])
            }),
        ),
        (
            "§7 allowedActions minItems",
            with(|a| a["masterData"] = json!({ "entityType": "SUPPLIER", "allowedActions": [] })),
        ),
        (
            "§7 entityType enum",
            with(|a| {
                a["masterData"] = json!({ "entityType": "INVOICE", "allowedActions": ["CREATE"] })
            }),
        ),
        (
            "§2 defaultSecurityLevel enum",
            with(|a| a["defaultSecurityLevel"] = json!("SECRET")),
        ),
    ] {
        assert!(
            !validator.is_valid(&aggregate),
            "{section}: the meta-schema accepted {aggregate}"
        );
    }
}

// -- Where DTDS and `document_type::domain` meet ----------------------------
//
// The API's shape is not DTDS's: `formId` and `workflows` bind by id where DTDS
// binds by key, `conditionExpression` is a string where DTDS's `condition` is
// JSON Logic, `targetEntityType` stands for `masterData`, and numbering is a
// resource of its own (`document_type::numbering`). Each test below takes one
// value both shapes carry and shows what the two decide.

/// Whether `validate_create` accepts the request `fields` describe.
fn domain_accepts(fields: Value) -> bool {
    let mut request = json!({ "typeCode": "PURCHASE_REQUISITION", "name": "Purchase Requisition" });

    for (key, value) in fields.as_object().expect("an object") {
        request[key] = value.clone();
    }

    let request: CreateDocumentTypeRequest =
        serde_json::from_value(request).expect("the request deserializes");

    match validate_create(&request) {
        Ok(()) => true,
        Err(AppError::Validation { .. }) => false,
        Err(other) => panic!("validate_create answered {other:?}"),
    }
}

/// The key's grammar and length (#1153: the API moved). DTDS writes the key in
/// lower case and Kelir stores it upper-cased, so each is sent as DTDS has it.
#[test]
fn agrees_on_the_type_key_grammar_and_length() {
    let validator = validator();
    let (longest, long) = ("a".repeat(60), "a".repeat(61));

    for (key, accepted) in [
        ("purchase_requisition", true),
        ("p2", true),
        (longest.as_str(), true),
        (long.as_str(), false),
        ("purchase-requisition", false),
        ("purchase requisition", false),
        ("_purchase", false),
        ("2p", false),
        ("pö", false),
        ("", false),
    ] {
        assert_eq!(
            validator.is_valid(&with(|a| a["documentTypeKey"] = json!(key))),
            accepted,
            "DTDS, `{key}`"
        );
        assert_eq!(
            domain_accepts(json!({ "typeCode": key })),
            accepted,
            "the API, `{key}`"
        );
    }
}

/// The category's grammar (#1153: the API moved) and length (DTDS moved).
#[test]
fn agrees_on_the_category_grammar_and_length() {
    let validator = validator();
    let (longest, long) = ("A".repeat(64), "A".repeat(65));

    for (category, accepted) in [
        ("PROCUREMENT", true),
        ("MASTER_DATA_2", true),
        (longest.as_str(), true),
        (long.as_str(), false),
        ("Procurement", false),
        ("HUMAN RESOURCES", false),
        ("_HR", false),
        ("2HR", false),
    ] {
        assert_eq!(
            validator.is_valid(&with(|a| a["category"] = json!(category))),
            accepted,
            "DTDS, `{category}`"
        );
        assert_eq!(
            domain_accepts(json!({ "category": category })),
            accepted,
            "the API, `{category}`"
        );
    }
}

/// The name's length (#1153: DTDS moved), counted in characters by both.
#[test]
fn agrees_on_the_name_length() {
    let validator = validator();

    for (length, accepted) in [(200, true), (201, false)] {
        let name = "é".repeat(length);

        assert_eq!(
            validator.is_valid(&with(|a| a["name"] = json!(name))),
            accepted,
            "DTDS, {length}"
        );
        assert_eq!(
            domain_accepts(json!({ "name": name })),
            accepted,
            "the API, {length}"
        );
    }
}

/// Two selection rules at one priority (#1153: DTDS moved). **The meta-schema
/// still accepts them**, because JSON Schema cannot compare one property across
/// an array's items: DTDS refuses them by its rule S11, held here by its text
/// until an activation validator exists to ask.
#[test]
fn agrees_on_a_shared_selection_priority_by_rule_s11() {
    assert!(validator().is_valid(&with(|a| {
        a["workflowSelectionRules"] = json!([
            { "workflowKey": "standard", "condition": { "==": [1, 1] }, "priority": 10 },
            { "workflowKey": "fallback", "priority": 10 }
        ])
    })));
    let text = specification("Document Type Definition Schema.md");
    let s11 = text
        .lines()
        .find(|line| line.starts_with("| **S11** | ERROR |"))
        .expect("§8 carries S11 as an ERROR");
    assert!(
        s11.contains("workflowSelectionRules[].priority`") && s11.contains("unique"),
        "{s11}"
    );

    let binding =
        |id: &str, priority: i32| json!({ "workflowDefinitionId": id, "priority": priority });
    let pair = |second: i32| {
        domain_accepts(json!({ "workflows": [
            binding("01890000-0000-7000-8000-000000000001", 10),
            binding("01890000-0000-7000-8000-000000000002", second)
        ] }))
    };
    assert!(!pair(10));
    assert!(pair(20));
}

/// **Stands (#1153): an omitted priority.** DTDS's default is 100 and the
/// API's is 1, so an exporter writes the stored number rather than omitting it.
#[test]
fn differs_on_the_default_priority() {
    let schema = canonical();
    assert_eq!(
        schema["properties"]["workflowSelectionRules"]["items"]["properties"]["priority"]
            ["default"],
        json!(100)
    );

    let request: CreateDocumentTypeRequest = serde_json::from_value(json!({
        "typeCode": "PR",
        "name": "N",
        "workflows": [{ "workflowDefinitionId": "01890000-0000-7000-8000-000000000001" }]
    }))
    .expect("the request deserializes");
    assert_eq!(request.workflows[0].priority, 1);
}

/// **Stands (#1153): which records a type may govern.** DTDS's
/// `masterData.entityType` admits seven; the API's `targetEntityType` admits
/// the two this build can route a change for. Widening the API fails this test.
#[test]
fn differs_on_the_governed_entity_vocabulary() {
    let validator = validator();

    for (entity, governed) in [
        ("PARTY", true),
        ("FACILITY", true),
        ("SUPPLIER", false),
        ("CUSTOMER", false),
        ("EMPLOYEE", false),
        ("PRODUCT", false),
        ("SERVICE", false),
    ] {
        assert!(
            validator.is_valid(&with(|a| {
                a["masterData"] = json!({ "entityType": entity, "allowedActions": ["UPDATE"] })
            })),
            "DTDS, {entity}"
        );
        assert_eq!(
            domain_accepts(json!({ "targetEntityType": entity })),
            governed,
            "the API, {entity}"
        );
    }
}
