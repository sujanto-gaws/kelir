//! The field-level refusal every validator here returns.
//!
//! The backend's `AppError` carries a list of these to the HTTP envelope; it
//! stays in the backend because it renders with `axum`, and this crate never
//! depends on `axum` (ADR-0053 §2).

use serde::Serialize;

/// A single field-level validation failure.
///
/// The shape is fixed by JSON Form Schema S10.3 so that JFSS-driven forms and
/// hand-built forms report failures identically (naming convention §5).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct ValidationDetail {
    pub path: String,
    pub rule: String,
    pub code: String,
    pub message: String,
}

impl ValidationDetail {
    pub fn new(
        path: impl Into<String>,
        rule: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            rule: rule.into(),
            code: code.into(),
            message: message.into(),
        }
    }
}
