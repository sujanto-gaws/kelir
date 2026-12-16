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
//! `document_type::domain`. Where the two decide one fixture differently, a
//! `gap_` test below names the difference and asserts it as it stands, so
//! closing one fails the test that names it rather than passing unnoticed.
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

/// §9's example with the one value its own meta-schema refuses replaced:
/// `PR-{sequence}` for `PR-{year}-{sequence}`
/// ([`gap_the_template_pattern_refuses_the_specifications_example`]). Every
/// fixture below starts from it, so each is refused for its own edit alone.
fn base() -> Value {
    let mut aggregate = example();

    aggregate["numbering"]["template"] = json!("PR-{sequence}");
    aggregate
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

/// **Gap: the meta-schema refuses the specification's own example.** The
/// `template` pattern's lookahead, `(?:[^{]*\{sequence\}){1}`, admits no brace
/// before `{sequence}`, so it holds only where `{sequence}` is the first token,
/// and §9's `PR-{year}-{sequence}` is refused. ECMA-262 reads the pattern the
/// same way. §8 makes the meta-schema normative and §3.1 allows the token
/// anywhere; the specification has to change one of them. Asserted as it
/// stands, and with the template alone replaced the example is accepted.
#[test]
fn gap_the_template_pattern_refuses_the_specifications_example() {
    let validator = validator();
    let refusals: Vec<String> = validator
        .iter_errors(&example())
        .map(|error| error.instance_path().to_string())
        .collect();

    assert_eq!(
        refusals,
        ["/numbering/template"],
        "§9's example is now refused differently, or accepted: the gap moved"
    );

    let errors: Vec<String> = validator
        .iter_errors(&base())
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

// -- Where DTDS and `document_type::domain` disagree ------------------------
//
// The template pattern's own gap is above. The API's shape is not DTDS's: `typeCode`, `formId` and `workflows` bind by
// id where DTDS binds by key, `conditionExpression` is a string where DTDS's
// `condition` is JSON Logic, `targetEntityType` stands for `masterData`, and
// numbering is a resource of its own (`document_type::numbering`). Each test
// below takes one value both shapes carry and shows the two deciding it
// differently.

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

/// **Gap: the key's grammar.** DTDS refuses `documentTypeKey` outside
/// `^[a-z][a-z0-9_]*$` or past 60 characters; the API bounds `typeCode` at 64
/// and checks no grammar.
#[test]
fn gap_the_type_key_grammar_and_length() {
    let validator = validator();
    let long = "a".repeat(61);

    for key in ["purchase-requisition", long.as_str()] {
        assert!(!validator.is_valid(&with(|a| a["documentTypeKey"] = json!(key))));
        assert!(
            domain_accepts(json!({ "typeCode": key })),
            "domain.rs now refuses `{key}`: the gap is closed, so this test goes"
        );
    }
}

/// **Gap: the category's grammar.** DTDS refuses a `category` outside
/// `^[A-Z][A-Z0-9_]*$`; the API bounds it at 64 characters only.
#[test]
fn gap_the_category_grammar() {
    assert!(!validator().is_valid(&with(|a| a["category"] = json!("Procurement"))));
    assert!(domain_accepts(json!({ "category": "Procurement" })));
}

/// **Gap: the name's length.** The API refuses a `name` past 200 characters
/// (`document_types.name VARCHAR(200)`); DTDS sets no maximum.
#[test]
fn gap_the_name_length() {
    let name = "n".repeat(201);

    assert!(validator().is_valid(&with(|a| a["name"] = json!(name))));
    assert!(!domain_accepts(json!({ "name": name })));
}

/// **Gap: which records a type may govern.** DTDS's `masterData.entityType`
/// admits seven; the API's `targetEntityType` admits the two this build can
/// route a change for, PARTY and FACILITY.
#[test]
fn gap_the_governed_entity_vocabulary() {
    assert!(validator().is_valid(&with(|a| {
        a["masterData"] = json!({ "entityType": "SUPPLIER", "allowedActions": ["UPDATE"] })
    })));
    assert!(!domain_accepts(json!({ "targetEntityType": "SUPPLIER" })));
}

/// **Gap: two selection rules at one priority.** DTDS allows it; the API
/// refuses it, since the first match wins and row order would then decide.
/// (Their defaults differ too: DTDS's is 100, the API's 1.)
#[test]
fn gap_a_shared_selection_priority() {
    assert!(validator().is_valid(&with(|a| {
        a["workflowSelectionRules"] = json!([
            { "workflowKey": "standard", "condition": { "==": [1, 1] }, "priority": 10 },
            { "workflowKey": "fallback", "priority": 10 }
        ])
    })));

    let binding = |id: &str| json!({ "workflowDefinitionId": id, "priority": 10 });
    assert!(!domain_accepts(json!({
        "workflows": [
            binding("01890000-0000-7000-8000-000000000001"),
            binding("01890000-0000-7000-8000-000000000002")
        ]
    })));
}
