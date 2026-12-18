//! The Document Type Definition Schema (DTDS 1.0.0).
//!
//! The meta-schema only: a DTDS validator is not built (ADR-0053 §2). Its
//! `hooks` items reference the LHCS meta-schema's `hookRegistrationEntry` by
//! URI, so [`validator`] compiles it with the crate's LHCS copy
//! ([`crate::hook::META_SCHEMA`]) registered alongside, and a consumer needs
//! nothing outside the crate (#1154).

use std::sync::OnceLock;

use serde_json::Value;

use crate::hook;

/// `docs/schema/dtds-meta-v1.0.0.json`, copied here because the release image
/// builds from `kelir-backend` alone and cannot read `docs/`.
/// `kelir-backend/tests/dtds_meta_schema.rs` compares the two.
pub const META_SCHEMA: &str = include_str!("dtds-meta-v1.0.0.json");

/// The DTDS meta-schema compiled, with the LHCS meta-schema registered under
/// [`hook::META_SCHEMA_ID`] for its `hooks` items. Compiled once.
///
/// It checks a DTDS aggregate's shape and nothing that needs registry state or
/// that the meta-schema does not express (DTDS §8's activation rules).
///
/// # Panics
///
/// Never for the copies the crate ships: `kelir-schema/tests/meta_schemas.rs`
/// compiles them.
pub fn validator() -> &'static jsonschema::Validator {
    static VALIDATOR: OnceLock<jsonschema::Validator> = OnceLock::new();

    VALIDATOR.get_or_init(|| {
        let dtds: Value =
            serde_json::from_str(META_SCHEMA).expect("the vendored DTDS meta-schema is valid JSON");

        hook::compile_with_lhcs(&dtds)
    })
}
