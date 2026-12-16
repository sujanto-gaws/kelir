//! RAD — the metadata layer that makes a document type configurable rather
//! than coded (FR-RAD-*).
//!
//! Phase 4 carries the front half of it (decision **D-2**): the JSON Logic
//! evaluator here, the metadata tables (`0014_rad.sql`), and the storage APIs
//! over form and list definitions. The builder UIs and the rule engines around
//! the evaluator stay in Sprints 14–16.

pub mod domain;
pub mod handlers;
pub mod repository;
pub mod service;

pub use kelir_schema::rad::evaluator;

/// The permissions `0014_rad.sql` seeds, as constants rather than literals.
///
/// A permission string is compared against a stored catalogue row, so a typo in
/// one is a permission nobody holds — which reads as a working authorization
/// check that refuses everybody, and is the shape #58 took. Naming them once
/// means the typo is a compile error.
pub const FORM_CREATE: &str = "rad:form:create";
pub const FORM_READ: &str = "rad:form:read";
pub const FORM_UPDATE: &str = "rad:form:update";
pub const FORM_PUBLISH: &str = "rad:form:publish";
pub const FORM_DELETE: &str = "rad:form:delete";
/// Deprecating a published revision, so new documents stop being created
/// against it (FR-RAD-014, [#1139]; `0055`).
///
/// **Not [`FORM_UPDATE`]**, which edits a draft only; nor [`FORM_PUBLISH`],
/// which fixes a revision, the opposite act; nor [`FORM_DELETE`], which
/// removes one. `workflow::DEFINITION_DEPRECATE` is the same code on workflows.
///
/// [#1139]: https://github.com/sujanto-gaws/kelir/issues/1139
pub const FORM_DEPRECATE: &str = "rad:form:deprecate";
/// Filling in a published form and recording the submission ([#164]).
///
/// **Distinct from [`FORM_READ`] on purpose.** Opening a requisition to read it
/// and raising one are different questions, and a deployment that wants them to
/// be the same person grants both — the same shape [`FORM_PUBLISH`] has beside
/// [`FORM_UPDATE`].
///
/// [#164]: https://github.com/sujanto-gaws/kelir/issues/164
pub const FORM_SUBMIT: &str = "rad:form:submit";
/// Configuring the navigation (FR-RAD-004, [#341]).
///
/// Four rather than one, matching forms and lists: reading the navigation a
/// deployment has configured and rewriting it are different questions. There is
/// no `publish` counterpart, because a menu has no revision anything pins.
///
/// [#341]: https://github.com/sujanto-gaws/kelir/issues/341
pub const MENU_CREATE: &str = "rad:menu:create";
pub const MENU_READ: &str = "rad:menu:read";
pub const MENU_UPDATE: &str = "rad:menu:update";
pub const MENU_DELETE: &str = "rad:menu:delete";
pub const LIST_CREATE: &str = "rad:list:create";
pub const LIST_READ: &str = "rad:list:read";
pub const LIST_UPDATE: &str = "rad:list:update";
pub const LIST_DELETE: &str = "rad:list:delete";
