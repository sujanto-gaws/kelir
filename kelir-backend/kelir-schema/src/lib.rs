//! Kelir's tenant-free schema rules, shared by the server and Kelir Studio
//! (ADR-0053).
//!
//! Every rule here is a function of the definition it is handed and of
//! nothing else: the JFSS validator ([`rad::domain::jfss`]) and the rule
//! engine and registries it calls, the JWSS validator
//! ([`workflow::domain::jwss`]) with its graph and task types, the hook
//! registration check ([`hook::registration`]), and the JFSS, JWSS, LHCS and
//! DTDS meta-schemas, DTDS's compiled by [`document_type::validator`]. A rule
//! that needs tenant state takes it as an argument, as
//! [`workflow::domain::jwss::dead_role_errors`] takes the live roles; the read
//! is the server's.
//!
//! **Never `axum`, `sqlx`, `tokio`, `tower` or `tower-http`.**
//! `tests/boundary.rs` holds that against the resolved dependency graph.
//!
//! The paths mirror the backend's `modules::` tree, which re-exports them, so
//! the server and this crate name each rule the same way.

pub mod document_type;
pub mod error;
pub mod hook;
pub mod rad;
pub mod versions;
pub mod workflow;

/// Kelir's release version, which this crate carries rather than one of its
/// own: both packages inherit `[workspace.package]`'s `version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
