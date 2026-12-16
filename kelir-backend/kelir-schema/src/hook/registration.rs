//! The publish-time check that a definition's hook registrations resolve
//! (LHCS §2, §3.2), and the registrations a JWSS transition declares.
//!
//! Decided by the [`handlers`] catalogue's names and kinds alone, so it reads
//! no tenant state and runs where the studio runs it. The chains that run the
//! registrations are the backend's (`modules::hook::service`).

use serde_json::Value;

use super::domain::{HandlerKind, HandlerReference, Registration, Source};
use super::handlers;
use crate::error::ValidationDetail;

/// The registrations a JWSS `guards` array declares (LHCS §3, JWSS §7).
///
/// **The hook name is implied and may be omitted** — §3's own footnote — so a
/// `guards` entry that names one must name `before_workflow_transition`, and
/// [`registration_errors`] is where that is enforced. Here it is simply set.
pub fn guards_of(transition: &Value) -> Vec<Registration> {
    entries_of(transition, "guards", super::BEFORE_WORKFLOW_TRANSITION)
}

/// The registrations a JWSS `actions` array declares (LHCS §3, JWSS §7).
///
/// `after_workflow_transition`, implied as `guards_of` implies its own name.
/// The worker reads these from the definition revision the instance runs, at
/// delivery (ADR-0041 §2).
pub fn actions_of(transition: &Value) -> Vec<Registration> {
    entries_of(transition, "actions", super::AFTER_WORKFLOW_TRANSITION)
}

fn entries_of(transition: &Value, key: &str, hook: &str) -> Vec<Registration> {
    transition
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|entry| {
            entry
                .get("isEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(true)
        })
        .filter_map(|entry| {
            Some(Registration {
                hook: hook.to_owned(),
                handler: HandlerReference::parse(entry.get("handler")?.as_str()?)?,
                priority: entry
                    .get("priority")
                    .and_then(Value::as_i64)
                    .map_or(Source::Workflow.band_floor(), |priority| priority as i32),
                config: entry
                    .get("config")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Default::default())),
                source: Source::Workflow,
            })
        })
        .collect()
}

/// Every registration in a definition, resolved (LHCS §2, §3.2).
///
/// **Called at publish**, which is what makes §2's *a reference MUST resolve at
/// registration time* true. Three refusals, and they are different mistakes:
///
/// - a reference that does not match §2's grammar at all;
/// - a `core:` handler this build does not perform — §2's ERROR;
/// - a `hook` naming the wrong kind for its position — §3.2's kind constraint,
///   which is how an `after_*` name inside `guards` is caught.
///
/// A `plugin:` reference is refused with its own sentence rather than folded
/// into the second: the grammar accepted it, the plugin is simply not there,
/// and telling somebody their handler name is wrong when their plugin is
/// missing sends them to the wrong file.
pub fn registration_errors(definition: &Value) -> Vec<ValidationDetail> {
    let mut details = Vec::new();

    let transitions = definition
        .get("transitions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();

    for (index, transition) in transitions.iter().enumerate() {
        for (key, implied) in [
            ("guards", super::BEFORE_WORKFLOW_TRANSITION),
            ("actions", super::AFTER_WORKFLOW_TRANSITION),
        ] {
            let entries = transition
                .get(key)
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();

            for (at, entry) in entries.iter().enumerate() {
                let path = format!("definition.transitions.{index}.{key}.{at}");

                check_entry(entry, &path, implied, &mut details);
            }
        }
    }

    details
}

fn check_entry(entry: &Value, path: &str, implied: &str, details: &mut Vec<ValidationDetail>) {
    // §3's footnote: the name may be omitted, and if present it must match.
    if let Some(declared) = entry.get("hook").and_then(Value::as_str) {
        if declared != implied {
            details.push(ValidationDetail::new(
                format!("{path}.hook"),
                "LHCS-3.2",
                "HOOK_NAME_MISMATCH",
                format!(
                    "`{declared}` is not the hook this position registers — a `{}` entry is \
                     `{implied}`, and the name may be omitted entirely",
                    path.rsplit('.').nth(1).unwrap_or("guards")
                ),
            ));
        }
    }

    let Some(reference) = entry.get("handler").and_then(Value::as_str) else {
        // The meta-schema requires `handler`, so a missing one is already an
        // INVALID_DEFINITION; saying it twice would be this check reporting the
        // shape error in its own words.
        return;
    };

    let Some(handler) = HandlerReference::parse(reference) else {
        details.push(ValidationDetail::new(
            format!("{path}.handler"),
            "LHCS-2",
            "HANDLER_REFERENCE_INVALID",
            format!(
                "`{reference}` is not a handler reference — it is `core:<name>` or \
                 `plugin:<pluginId>:<name>`, both lower case"
            ),
        ));

        return;
    };

    match handler {
        HandlerReference::Core(ref name) => match handlers::kind_of(name) {
            None => {
                details.push(ValidationDetail::new(
                    format!("{path}.handler"),
                    "LHCS-2",
                    "HANDLER_NOT_FOUND",
                    format!(
                        "`{handler}` is not a handler this build performs; the core handlers are {}",
                        handlers::available()
                    ),
                ));
            }
            // ADR-0041 §2: a handler serves before, after or both, and the
            // position it is registered in says which it is being asked to do.
            Some(kind) => {
                let after = implied == super::AFTER_WORKFLOW_TRANSITION;
                let serves = if after {
                    kind.serves_after()
                } else {
                    kind.serves_before()
                };

                if !serves {
                    details.push(ValidationDetail::new(
                        format!("{path}.handler"),
                        "LHCS-3.2",
                        "HANDLER_KIND_MISMATCH",
                        kind_mismatch_message(&handler, after),
                    ));
                }
            }
        },
        HandlerReference::Plugin { ref plugin, .. } => {
            details.push(ValidationDetail::new(
                format!("{path}.handler"),
                "LHCS-2",
                "HANDLER_PLUGIN_UNKNOWN",
                format!(
                    "`{handler}` needs the `{plugin}` plugin, and this build runs no plugins — \
                     a registration that could never run is refused rather than stored inert"
                ),
            ));
        }
    }
}

/// What a `HANDLER_KIND_MISMATCH` says (ADR-0041 §2), for the position the
/// handler was registered in: `after` is an `actions` entry, otherwise a
/// `guards` one.
///
/// A function of its own because **no handler is after-only today**, so no
/// definition reaches the second sentence: [`check_entry`] cannot be made to
/// produce it, and a sentence nothing can produce is a sentence nothing reads
/// until an author does (#558).
pub fn kind_mismatch_message(handler: &HandlerReference, after: bool) -> String {
    if after {
        format!(
            "`{handler}` is a before-hook handler: its result is a veto or a \
             change to the form, and once the transition has committed there \
             is nothing left to refuse or change. An `actions` entry runs after \
             commit; the handlers that can are {}",
            handlers::available_for(HandlerKind::serves_after)
        )
    } else {
        format!(
            "`{handler}` is an after-hook handler and cannot guard a \
             transition; the handlers that can are {}",
            handlers::available_for(HandlerKind::serves_before)
        )
    }
}
