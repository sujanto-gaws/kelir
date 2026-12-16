//! The `core:` handler catalogue: each handler's name and the half of a chain
//! it serves (LHCS §2, ADR-0041 §2).
//!
//! **Names and kinds, not bodies.** A registration is checked against this at
//! publish ([`super::registration::registration_errors`]), which needs to know
//! that `core:reject_when` exists and is before-only, not what it does. The
//! bodies are the backend's `modules::hook::handlers`, and a test there holds
//! the two together: every name here has a body, and every body a name
//! (ADR-0053 §4).

use super::domain::HandlerKind;

/// Every `core:` handler this build performs, with the half it serves.
///
/// - `continue_always` serves both: `CONTINUE` means the same thing before a
///   transition commits and after it has.
/// - `set_form_field` and `reject_when` are before-only. Their results are
///   `MODIFY` and `REJECT`, and after commit there is nothing left to modify
///   and nothing left to refuse.
pub const CATALOGUE: [(&str, HandlerKind); 3] = [
    ("continue_always", HandlerKind::Both),
    ("set_form_field", HandlerKind::Before),
    ("reject_when", HandlerKind::Before),
];

/// The names, for a refusal that says what *is* available.
///
/// A refusal naming only the bad handler leaves somebody guessing; the point of
/// a closed registry is that it can be shown.
pub const NAMES: [&str; 3] = {
    let mut names = [""; 3];
    let mut at = 0;

    while at < CATALOGUE.len() {
        names[at] = CATALOGUE[at].0;
        at += 1;
    }

    names
};

/// The kind of the `core:` handler `handler` names, or `None` when this build
/// performs no handler of that name.
pub fn kind_of(handler: &str) -> Option<HandlerKind> {
    CATALOGUE
        .iter()
        .find(|(name, _)| *name == handler)
        .map(|(_, kind)| *kind)
}

/// The names as a message lists them.
pub fn available() -> String {
    listed(NAMES.iter().copied())
}

/// The names whose kind passes `serves`, as a message lists them — what a
/// `HANDLER_KIND_MISMATCH` offers instead.
pub fn available_for(serves: fn(HandlerKind) -> bool) -> String {
    listed(
        CATALOGUE
            .iter()
            .filter(|(_, kind)| serves(*kind))
            .map(|(name, _)| *name),
    )
}

fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names
        .map(|name| format!("`core:{name}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_a_kind_and_no_name_is_listed_twice() {
        for (at, name) in NAMES.iter().enumerate() {
            assert!(kind_of(name).is_some(), "`{name}` has no kind");
            assert!(!NAMES[..at].contains(name), "`{name}` is listed twice");
        }
        assert_eq!(kind_of("reserve_bugdet"), None);
    }
}
