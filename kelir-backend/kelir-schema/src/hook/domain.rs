//! The registration shapes of the Lifecycle Hook Contract (LHCS 1.0.0, [#339]).
//!
//! **This is the plugin ABI of the lifecycle**, and it is written from the
//! specification rather than from what the first caller needs: a handler
//! registered by a workflow definition and one registered by a document type
//! receive the same payload and return the same result, which is the whole
//! claim LHCS §1 makes.
//!
//! The payload and the result a handler exchanges stay in the backend's
//! `modules::hook::domain`: running a handler is the server's, naming one is not.
//!
//! [#339]: https://github.com/sujanto-gaws/kelir/issues/339

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a registration came from (LHCS §1.1).
///
/// The band a priority defaults into (§3.1) and the `source` column of
/// `document_hook_executions` (§6.12) are both this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Source {
    Core,
    DocumentType,
    Workflow,
    Plugin,
}

impl Source {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Core => "CORE",
            Self::DocumentType => "DOCUMENT_TYPE",
            Self::Workflow => "WORKFLOW",
            Self::Plugin => "PLUGIN",
        }
    }

    /// The floor of this source's priority band (LHCS §3.1), which is what a
    /// registration omitting `priority` takes.
    pub fn band_floor(self) -> i32 {
        match self {
            Self::Core => 0,
            Self::DocumentType => 100,
            Self::Workflow => 300,
            Self::Plugin => 500,
        }
    }

    /// Whether `priority` sits in this source's band.
    ///
    /// **A warning rather than a refusal**, which §3.1 states outright: the
    /// bands are a convention that keeps merged chains predictable, not a
    /// constraint. A deployment with a reason to interleave two sources is not
    /// wrong, it is unusual.
    pub fn band_holds(self, priority: i32) -> bool {
        let floor = self.band_floor();

        match self {
            Self::Core => (floor..100).contains(&priority),
            Self::DocumentType => (floor..300).contains(&priority),
            Self::Workflow => (floor..500).contains(&priority),
            Self::Plugin => priority >= floor,
        }
    }
}

/// A handler reference — the string naming executable code (LHCS §2).
///
/// **Parsed, not matched later.** §2's grammar has two shapes and the
/// difference decides what resolution means: an unknown `core:` handler is an
/// ERROR at registration, and an unknown *plugin* is an ERROR while a
/// **disabled** one is a warning that leaves the entry registered and inert. A
/// `String` carried to the call site would make that three string comparisons
/// in whatever order somebody wrote them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandlerReference {
    /// `core:<handler_name>`.
    Core(String),
    /// `plugin:<pluginId>:<handler_name>`.
    Plugin { plugin: String, handler: String },
}

impl HandlerReference {
    /// A reference as §2's pattern spells it, or `None`.
    ///
    /// Written as a walk of the segments rather than as the published regular
    /// expression, because the crate that would compile it reads `\w` and the
    /// character classes differently from ECMA-262 — the divergence **D-15**
    /// carries for the JFSS `regex` rule, and this is a grammar simple enough
    /// not to inherit it.
    pub fn parse(value: &str) -> Option<Self> {
        let mut segments = value.split(':');

        match (segments.next()?, segments.next()?, segments.next()) {
            ("core", handler, None) if is_snake(handler) => Some(Self::Core(handler.to_owned())),
            ("plugin", plugin, Some(handler))
                if is_kebab(plugin) && is_snake(handler) && segments.next().is_none() =>
            {
                Some(Self::Plugin {
                    plugin: plugin.to_owned(),
                    handler: handler.to_owned(),
                })
            }
            _ => None,
        }
    }
}

impl fmt::Display for HandlerReference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Core(handler) => write!(formatter, "core:{handler}"),
            Self::Plugin { plugin, handler } => write!(formatter, "plugin:{plugin}:{handler}"),
        }
    }
}

/// `[a-z][a-z0-9_]*`.
fn is_snake(value: &str) -> bool {
    let mut characters = value.chars();

    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// `[a-z][a-z0-9-]*`.
fn is_kebab(value: &str) -> bool {
    let mut characters = value.chars();

    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// Which half of a chain a handler serves (ADR-0041 §2).
///
/// **Declared by the handler, not inferred from where it is registered.** A
/// `REJECT` after commit looks like a veto and is not one, and a `MODIFY` after
/// commit looks like a write and is not one — so a handler whose only results
/// are those is before-only, and naming it in `actions` is refused at publish
/// rather than run to no effect (ADR-0016's failure, one layer out).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerKind {
    Before,
    After,
    Both,
}

impl HandlerKind {
    pub fn serves_before(self) -> bool {
        matches!(self, Self::Before | Self::Both)
    }

    pub fn serves_after(self) -> bool {
        matches!(self, Self::After | Self::Both)
    }
}

/// One entry of a chain (LHCS §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    pub hook: String,
    pub handler: HandlerReference,
    pub priority: i32,
    pub config: Value,
    pub source: Source,
}
