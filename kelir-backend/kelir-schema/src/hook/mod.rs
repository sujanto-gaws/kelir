//! The registration half of the Lifecycle Hook Contract (LHCS 1.0.0): what a
//! hook registration is, the `core:` handlers that exist, and the publish-time
//! check that a definition's registrations resolve.
//!
//! The handlers' bodies, the chains that run them and the execution log stay in
//! the backend (`modules::hook`); a registration is decided by the catalogue's
//! names and kinds alone (ADR-0053 §2).

pub mod domain;
pub mod handlers;
pub mod registration;

pub use domain::{HandlerKind, HandlerReference, Registration, Source};

/// `docs/schema/lhcs-meta-v1.0.0.json`, copied here because the release image
/// builds from `kelir-backend` alone and cannot read `docs/`.
/// `kelir-backend/tests/lhcs_meta_schema.rs` compares the two. The DTDS
/// meta-schema references its `hookRegistrationEntry`, so
/// [`crate::document_type::validator`] registers it under [`META_SCHEMA_ID`].
pub const META_SCHEMA: &str = include_str!("lhcs-meta-v1.0.0.json");

/// The `$id` of [`META_SCHEMA`], the URI other meta-schemas `$ref` it by.
pub const META_SCHEMA_ID: &str = "https://kelir.dev/schemas/lhcs-meta-v1.0.0.json";

/// Compiles a meta-schema that `$ref`s this one, with [`META_SCHEMA`]
/// registered under [`META_SCHEMA_ID`]: DTDS's `hooks` items and JWSS's
/// `guards` and `actions` entries both take LHCS's `hookRegistrationEntry`
/// (#1154, #1167).
///
/// # Panics
///
/// If `schema` does not compile. The crate calls it only on the copies it
/// ships, which `kelir-schema/tests/meta_schemas.rs` compiles.
pub fn compile_with_lhcs(schema: &serde_json::Value) -> jsonschema::Validator {
    let lhcs: serde_json::Value =
        serde_json::from_str(META_SCHEMA).expect("the vendored LHCS meta-schema is valid JSON");
    let registry = jsonschema::Registry::new()
        .add(META_SCHEMA_ID, lhcs)
        .expect("the LHCS meta-schema's URI parses")
        .prepare()
        .expect("the vendored LHCS meta-schema registers");

    jsonschema::options()
        .with_registry(&registry)
        .build(schema)
        .expect("the meta-schema compiles with LHCS's registered")
}

/// The before-hook a JWSS `guards` entry registers (architectures/01 §12.3).
pub const BEFORE_WORKFLOW_TRANSITION: &str = "before_workflow_transition";

/// The after-hook a JWSS `actions` entry registers, delivered from the outbox
/// (ADR-0041).
pub const AFTER_WORKFLOW_TRANSITION: &str = "after_workflow_transition";
