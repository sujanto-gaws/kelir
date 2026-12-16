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

/// The before-hook a JWSS `guards` entry registers (architectures/01 §12.3).
pub const BEFORE_WORKFLOW_TRANSITION: &str = "before_workflow_transition";

/// The after-hook a JWSS `actions` entry registers, delivered from the outbox
/// (ADR-0041).
pub const AFTER_WORKFLOW_TRANSITION: &str = "after_workflow_transition";
