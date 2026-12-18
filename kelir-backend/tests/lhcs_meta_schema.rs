//! The LHCS meta-schema, extracted and held (#1154).
//!
//! `docs/schema/lhcs-meta-v1.0.0.json` is the fenced block that closes
//! `docs/schema/Lifecycle Hook Contract.md`, extracted unchanged, and
//! `kelir-schema/src/hook/lhcs-meta-v1.0.0.json` is its copy in the crate, for
//! the reason the JFSS, JWSS and DTDS copies exist: the release image builds
//! from `kelir-backend` alone. It is extracted for DTDS, whose `hooks` items
//! `$ref` its `hookRegistrationEntry`: the crate registers the copy when it
//! compiles DTDS's (`kelir_schema::document_type::validator`), so a consumer
//! needs nothing outside the crate. `kelir-schema/tests/meta_schemas.rs`
//! compiles both.

use std::path::{Path, PathBuf};

use serde_json::Value;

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

fn canonical() -> Value {
    read_json(&repository_root().join("docs/schema/lhcs-meta-v1.0.0.json"))
}

/// The last fenced JSON block of the specification: its meta-schema.
fn block() -> Value {
    let text =
        std::fs::read_to_string(repository_root().join("docs/schema/Lifecycle Hook Contract.md"))
            .expect("the specification is readable");
    let block = text
        .rsplit("```json")
        .next()
        .and_then(|rest| rest.split("```").next())
        .expect("the specification carries a fenced JSON block");

    serde_json::from_str(block).expect("the block parses")
}

#[test]
fn the_crate_copy_matches_the_extracted_file() {
    let copy: Value =
        serde_json::from_str(kelir_schema::hook::META_SCHEMA).expect("the copy parses");

    assert_eq!(
        copy,
        canonical(),
        "kelir-schema's LHCS meta-schema has drifted from docs/schema/lhcs-meta-v1.0.0.json. \
         The canonical file wins: copy it over kelir-schema/src/hook/."
    );
}

#[test]
fn the_extracted_file_is_the_specifications_block() {
    assert_eq!(
        canonical(),
        block(),
        "docs/schema/lhcs-meta-v1.0.0.json has drifted from the fenced block in \
         docs/schema/Lifecycle Hook Contract.md. They are one document; change both."
    );
}

#[test]
fn the_extracted_file_carries_the_id_the_crate_registers_it_under() {
    assert_eq!(canonical()["$id"], kelir_schema::hook::META_SCHEMA_ID);
}
