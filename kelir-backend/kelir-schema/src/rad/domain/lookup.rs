//! The master-data sources a JFSS lookup field may name (FR-RAD-007).
//!
//! The vocabulary only. Which query a source runs, and which permission it
//! asks of the caller, are the backend's (`rad::service::lookup`): they read
//! tenant state, and this crate reads none (ADR-0053 §2).

/// The master-data sources a form definition may bind a lookup to.
///
/// **An enum rather than a key taken from configuration, and that is the
/// security decision of this module.** A lookup source decides two things: which
/// query runs, and which permission the caller must hold for it. Taking either
/// from a row in `rad_lookup_definitions` would mean an identifier reaching SQL
/// from data — which coding standard §2.5 requires an allow-list for — and,
/// worse, a permission chosen by the same row: a misconfigured lookup would then
/// be a permission bypass that reads as a typo. `RoleView` is the same shape for
/// the same reason.
///
/// So `rad_lookup_definitions` stays without an endpoint, as `0014_rad.sql` left
/// it. Its `source_type` vocabulary — `ENTITY`, `ENUM`, `API`, `STATIC` — is a
/// configurable-lookup feature, and configurable lookups need an answer to
/// "which permission does this row require" that a row cannot give.
///
/// The four below are the master data a document actually points at. A source is
/// here when the master-data module can serve it *searchably*: a lookup that
/// returns every party is a lookup that stops working at the size where it
/// matters, so a source whose only list takes a page number and no filter is not
/// yet a source. That is why there is no bare `party` — adding one means giving
/// `list_parties` a search first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupSource {
    Supplier,
    Customer,
    Employee,
    Facility,
}

/// Every source, in the order a form author is shown them.
pub const SOURCES: [LookupSource; 4] = [
    LookupSource::Customer,
    LookupSource::Employee,
    LookupSource::Facility,
    LookupSource::Supplier,
];

impl LookupSource {
    /// The key a form definition names, and the path segment the API takes.
    pub fn key(self) -> &'static str {
        match self {
            Self::Supplier => "supplier",
            Self::Customer => "customer",
            Self::Employee => "employee",
            Self::Facility => "facility",
        }
    }

    /// The source a key names, or `None` — which is a 404 at the API and a 422
    /// at save, because those are different failures: one is a URL nobody
    /// serves, the other is a definition that would render a field with nothing
    /// behind it.
    pub fn from_key(key: &str) -> Option<Self> {
        SOURCES.into_iter().find(|source| source.key() == key)
    }

    /// Every key, for a refusal that tells the author what they may write.
    ///
    /// A validator that says "not a lookup source" and stops leaves them
    /// guessing at a vocabulary that exists in one place in the codebase.
    pub fn keys() -> String {
        SOURCES
            .into_iter()
            .map(Self::key)
            .collect::<Vec<_>>()
            .join(", ")
    }
}
