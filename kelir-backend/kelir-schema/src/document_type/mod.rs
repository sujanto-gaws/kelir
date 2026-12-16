//! The Document Type Definition Schema (DTDS 1.0.0).
//!
//! The meta-schema only: a DTDS validator is not built (ADR-0053 §2). Its
//! `hooks` items reference the LHCS meta-schema's `hookRegistrationEntry` by
//! URI, so compiling it needs that schema registered alongside.

/// `docs/schema/dtds-meta-v1.0.0.json`, copied here because the release image
/// builds from `kelir-backend` alone and cannot read `docs/`.
/// `kelir-backend/tests/dtds_meta_schema.rs` compares the two.
pub const META_SCHEMA: &str = include_str!("dtds-meta-v1.0.0.json");
