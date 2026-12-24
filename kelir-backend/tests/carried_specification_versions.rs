//! The versions of JFSS and JWSS that `kelir-schema` carries are the ones
//! `docs/schema/` publishes, and a definition is judged by the one it declares
//! (ADR-0057, [#1206]).
//!
//! `kelir_schema::versions` holds the two rules: a carried version is judged
//! by its own entry, any other by the newest. This holds each table to the
//! documents, both ways, and shows the rule through the two validators.
//!
//! It needs no database. It is an integration test because it reads `docs/`.
//!
//! [#1206]: https://github.com/sujanto-gaws/kelir/issues/1206

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use kelir_schema::rad::domain::jfss;
use kelir_schema::versions::{fault_in, Carried};
use kelir_schema::workflow::domain::jwss;
use serde_json::{json, Value};

fn schema_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("kelir-backend sits in the repository root")
        .join("docs/schema")
}

/// The versions `docs/schema/` holds a meta-schema file for, by its name:
/// `<prefix>-meta-v<version>.json`.
fn published(prefix: &str) -> BTreeSet<String> {
    let start = format!("{prefix}-meta-v");

    std::fs::read_dir(schema_folder())
        .expect("docs/schema is readable")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| {
            name.strip_prefix(&start)?
                .strip_suffix(".json")
                .map(str::to_owned)
        })
        .collect()
}

fn tables() -> [(&'static str, &'static [Carried]); 2] {
    [("jfss", jfss::CARRIED), ("jwss", jwss::CARRIED)]
}

/// Each table is one `versions::judging` can read, and it is exactly the
/// files of its specification in `docs/schema/`: no version carried that is
/// not published, and none published that is not carried.
///
/// **A version whose window has ended is removed from both**, its file and
/// its entry, in one change. A file left behind fails here.
#[test]
fn each_table_is_the_versions_the_documents_publish() {
    for (prefix, carried) in tables() {
        assert_eq!(fault_in(carried), None, "{prefix}");

        let entries: BTreeSet<String> = carried
            .iter()
            .map(|entry| entry.version.to_owned())
            .collect();

        assert_eq!(entries, published(prefix), "{prefix}");
        assert!(!entries.is_empty(), "{prefix}: the folder was read");
    }
}

/// Each entry's meta-schema is its published file. Compared as parsed JSON,
/// for `rad_jfss_meta_schema.rs`'s reason: line endings.
#[test]
fn each_entrys_meta_schema_is_its_published_file() {
    for (prefix, carried) in tables() {
        for entry in carried {
            let name = format!("{prefix}-meta-v{}.json", entry.version);
            let text = std::fs::read_to_string(schema_folder().join(&name))
                .unwrap_or_else(|error| panic!("{name} is readable: {error}"));
            let canonical: Value = serde_json::from_str(&text).expect("the file parses");
            let vendored: Value =
                serde_json::from_str(entry.meta_schema).expect("the entry parses");

            assert_eq!(vendored, canonical, "{name} and its entry differ");
        }
    }
}

fn form(version: Value) -> Value {
    json!({
        "formId": "carried",
        "version": version,
        "components": [{ "id": "a", "role": "data", "type": "number", "key": "a",
                         "label": "A", "validation": { "type": "number" } }]
    })
}

fn workflow(version: Value) -> Value {
    json!({
        "workflowKey": "carried",
        "version": version,
        "name": "Carried",
        "initialState": "REVIEW",
        "states": [
            { "code": "REVIEW", "name": "Review", "mapsToDocumentStatus": "PENDING_APPROVAL",
              "task": { "taskType": "APPROVAL_TASK", "taskDefinitionKey": "review",
                        "taskName": "Review",
                        "assignment": { "assigneeType": "ROLE", "roleCode": "ROLE-A" } } },
            { "code": "DONE", "name": "Done", "mapsToDocumentStatus": "COMPLETED", "isFinal": true }
        ],
        "transitions": [
            { "from": "REVIEW", "to": "DONE", "action": "APPROVE", "allowedBy": "ROLE:ROLE-A" }
        ]
    })
}

/// **Nothing accepted before ADR-0057 is refused, and nothing refused is
/// accepted.** A definition declaring the carried version, and one declaring
/// a version of the major that is not carried, are both judged by the newest
/// entry and get the same answer, for a good definition and for a bad one.
#[test]
fn a_version_not_carried_is_judged_as_the_newest_is() {
    let newest_form = jfss::CARRIED.last().expect("an entry").version;
    let newest_workflow = jwss::CARRIED.last().expect("an entry").version;

    for other in ["2.0.0", "2.7.0", "2.99.99"] {
        assert_eq!(jfss::judged_as(&form(json!(other))), newest_form, "{other}");
        assert_eq!(
            jfss::validate_definition(&form(json!(other))),
            jfss::validate_definition(&form(json!(newest_form))),
            "{other}"
        );

        // The same mistake is the same refusal under either.
        let mut bad = form(json!(other));
        bad["components"][0]["key"] = json!(7);
        let mut bad_newest = form(json!(newest_form));
        bad_newest["components"][0]["key"] = json!(7);
        let refused = jfss::validate_definition(&bad);
        assert!(
            !refused.is_empty(),
            "{other}: a number for a key is accepted"
        );
        assert_eq!(refused, jfss::validate_definition(&bad_newest), "{other}");
    }
    assert!(
        jfss::validate_definition(&form(json!(newest_form))).is_empty(),
        "the fixture is a valid form: {:?}",
        jfss::validate_definition(&form(json!(newest_form)))
    );

    for other in ["1.0.1", "1.4.0", "1.99.99"] {
        assert_eq!(
            jwss::judged_as(&workflow(json!(other))),
            newest_workflow,
            "{other}"
        );
        assert_eq!(
            jwss::validate_definition(&workflow(json!(other))),
            jwss::validate_definition(&workflow(json!(newest_workflow))),
            "{other}"
        );

        let mut bad = workflow(json!(other));
        bad["transitions"][0]["priority"] = json!("high");
        bad["initialState"] = json!("NOWHERE");
        let mut bad_newest = bad.clone();
        bad_newest["version"] = json!(newest_workflow);
        let refused = jwss::validate_definition(&bad);
        assert!(
            !refused.is_empty(),
            "{other}: an unknown initial state is accepted"
        );
        assert_eq!(refused, jwss::validate_definition(&bad_newest), "{other}");
    }
    assert!(
        jwss::validate_definition(&workflow(json!(newest_workflow))).is_empty(),
        "the fixture is a valid workflow: {:?}",
        jwss::validate_definition(&workflow(json!(newest_workflow)))
    );
}

/// **The major is still the meta-schema's to refuse**, and so is a `version`
/// that is missing or no string: the newest entry judges each, and its
/// pattern or `required` says no. ADR-0057's rule 3 is about the accepted
/// major only.
#[test]
fn another_major_or_no_version_is_refused_by_the_newest_entry() {
    for version in [json!("3.0.0"), json!("1.0.0"), json!(2), Value::Null] {
        assert!(
            !jfss::validate_definition(&form(version.clone())).is_empty(),
            "JFSS accepted version {version}"
        );
    }
    for version in [json!("2.0.0"), json!("0.9.0"), json!(1), Value::Null] {
        assert!(
            !jwss::validate_definition(&workflow(version.clone())).is_empty(),
            "JWSS accepted version {version}"
        );
    }

    let mut none = form(json!("2.0.1"));
    none.as_object_mut().expect("an object").remove("version");
    assert!(!jfss::validate_definition(&none).is_empty());
}
