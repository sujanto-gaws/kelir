//! Service accounts and their API tokens: the shapes and the rules
//! (FR-AUTH-009, [#1143]; ADR-0054).
//!
//! A service account is a `users` row of kind `SERVICE`: a pipeline acts as it,
//! and it cannot sign in. Its API token is opaque, always expires, and is read
//! from the database on every request. SDD §11.1 is the operative statement.
//!
//! [#1143]: https://github.com/sujanto-gaws/kelir/issues/1143

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::domain::{
    bounded_text, finish, repeated_ids, validate_username, RoleSummary, User, UserStatus,
    MAX_USER_DISPLAY_NAME_LENGTH,
};
use crate::error::{AppError, ValidationDetail};
use crate::modules::auth::token::hash_refresh_token;
use crate::response::Pagination;
use crate::utils::serde::present_or_absent;

/// What every API token starts with: it says which path verifies a credential,
/// and lets a secret scanner recognise one in a repository.
pub const API_TOKEN_PREFIX: &str = "kelir_sat_";

/// The permission family that manages all of this. No token's scope may name a
/// code of it, or a token could issue its own successor and never end.
pub const SERVICE_ACCOUNT_PREFIX: &str = "identity:service-account:";

/// `api_tokens.name VARCHAR(200)` (`0057_api_tokens.sql`).
pub const MAX_API_TOKEN_NAME_LENGTH: usize = 200;

/// Whether a service account may be used. Not `UserStatus`: the other two of
/// its values describe a person's sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ServiceAccountStatus {
    Active,
    /// Disabled: every token of the account is refused until it is `ACTIVE`
    /// again, and then works again if it is neither revoked nor expired.
    Inactive,
}

impl ServiceAccountStatus {
    pub fn as_user_status(self) -> UserStatus {
        match self {
            Self::Active => UserStatus::Active,
            Self::Inactive => UserStatus::Inactive,
        }
    }

    /// Anything but `ACTIVE` is refused at the door, so it reads as disabled:
    /// a previous release can lock the row of an account (ADR-0054 §4).
    fn from_user_status(status: UserStatus) -> Self {
        match status {
            UserStatus::Active => Self::Active,
            UserStatus::Inactive | UserStatus::Locked | UserStatus::PendingActivation => {
                Self::Inactive
            }
        }
    }
}

/// A service account, as the API returns it. It has no address and no password
/// to show.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceAccount {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub status: ServiceAccountStatus,
    pub department_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    /// What bounds every token of the account.
    pub roles: Vec<RoleSummary>,
}

impl From<User> for ServiceAccount {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            status: ServiceAccountStatus::from_user_status(user.status),
            department_id: user.department_id,
            created_at: user.created_at,
            roles: user.roles,
        }
    }
}

impl ServiceAccount {
    /// Both halves of every `ServiceAccount.*` audit row, from a stored row.
    pub fn audit_value(&self) -> serde_json::Value {
        serde_json::json!({
            "username": self.username,
            "displayName": self.display_name,
            "status": self.status,
            "departmentId": self.department_id,
            "roleIds": self.roles.iter().map(|role| role.id).collect::<Vec<_>>(),
        })
    }
}

#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ServiceAccountQuery {
    /// 1-based page number; absent or below 1 is 1.
    pub page: Option<u32>,
    /// Rows per page, clamped to `response::MAX_PAGE_SIZE`.
    pub page_size: Option<u32>,
    /// Case-insensitive substring of the username or the display name. `%`,
    /// `_` and `\` in it match themselves; a blank search is no search.
    pub search: Option<String>,
    /// `ACTIVE` or `INACTIVE`, matched exactly.
    pub status: Option<ServiceAccountStatus>,
}

impl ServiceAccountQuery {
    pub fn pagination(&self) -> Pagination {
        Pagination {
            page: self.page,
            page_size: self.page_size,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateServiceAccountRequest {
    /// Held to a user's rules, and unique among users and service accounts
    /// alike: at most 64 characters once trimmed; letters, digits, dot, dash
    /// and underscore. Never changed afterwards.
    pub username: String,
    /// Required; at most 200 characters once trimmed.
    pub display_name: String,
    pub department_id: Option<Uuid>,
    #[serde(default)]
    pub role_ids: Vec<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateServiceAccountRequest {
    /// Absent leaves it as it is; present, it is held to the create rules.
    pub display_name: Option<String>,
    /// `INACTIVE` disables the account and every token of it, at once.
    pub status: Option<ServiceAccountStatus>,
    /// Absent leaves it as it is; `null` clears it.
    #[serde(default, deserialize_with = "present_or_absent")]
    pub department_id: Option<Option<Uuid>>,
    /// Absent leaves the roles as they are; present, it replaces them all.
    pub role_ids: Option<Vec<Uuid>>,
}

pub fn validate_create(request: &CreateServiceAccountRequest) -> Result<(), AppError> {
    let mut details = Vec::new();

    validate_username(&request.username, &mut details);
    display_name(&request.display_name, &mut details);
    repeated_ids("roleIds", "role", &request.role_ids, &mut details);

    finish(details)
}

pub fn validate_update(request: &UpdateServiceAccountRequest) -> Result<(), AppError> {
    let mut details = Vec::new();

    if let Some(name) = &request.display_name {
        display_name(name, &mut details);
    }
    if let Some(role_ids) = &request.role_ids {
        repeated_ids("roleIds", "role", role_ids, &mut details);
    }

    finish(details)
}

fn display_name(value: &str, details: &mut Vec<ValidationDetail>) {
    bounded_text(
        value,
        "displayName",
        "Display name",
        MAX_USER_DISPLAY_NAME_LENGTH,
        details,
    );
}

/// The address `users.email` holds for a service account, which it must hold
/// one of. `.invalid` is reserved to resolve to nothing (RFC 2606 §2), so no
/// release can mail it.
pub fn generated_email(id: Uuid) -> String {
    format!("{}@service-account.invalid", id.simple())
}

/// An API token, as every answer but the issue's shows it: no secret, and no
/// digest of one.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApiToken {
    pub id: Uuid,
    pub service_account_id: Uuid,
    pub name: String,
    /// The scope. A request may do what is in it **and** what the account's
    /// roles still grant.
    pub permission_codes: Vec<String>,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    /// Who issued it.
    pub created_by: Uuid,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_by: Option<Uuid>,
}

impl ApiToken {
    /// Both halves of every `ApiToken.*` audit row.
    pub fn audit_value(&self) -> serde_json::Value {
        serde_json::json!({
            "serviceAccountId": self.service_account_id,
            "name": self.name,
            "permissionCodes": self.permission_codes,
            "expiresAt": self.expires_at,
            "revokedAt": self.revoked_at,
        })
    }
}

/// The answer to the issue, and the only place the secret is ever shown.
///
/// No `Debug`, so it cannot be logged by accident.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IssuedApiToken {
    /// Sent as `Authorization: Bearer <secret>`. Shown once: Kelir keeps only
    /// its SHA-256 digest.
    pub secret: String,
    #[serde(flatten)]
    pub token: ApiToken,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IssueApiTokenRequest {
    /// Required; at most 200 characters once trimmed.
    pub name: String,
    /// At least one code. The account and the caller must both hold each, and
    /// none may be an `identity:service-account:*` code.
    pub permission_codes: Vec<String>,
    /// Required: no token is issued without an expiry (NFR-SEC-002). From 1 to
    /// the deployment's maximum, 90 unless `KELIR_API_TOKEN_MAX_LIFE_DAYS`
    /// says otherwise.
    #[schema(minimum = 1, maximum = 365, required = true)]
    pub expires_in_days: Option<i64>,
}

/// The issue request's own rules, before anything is read. Returns the life.
pub fn validate_issue(request: &IssueApiTokenRequest, max_life_days: u32) -> Result<i32, AppError> {
    let mut details = Vec::new();

    bounded_text(
        &request.name,
        "name",
        "Name",
        MAX_API_TOKEN_NAME_LENGTH,
        &mut details,
    );

    if request.permission_codes.is_empty() {
        details.push(ValidationDetail::new(
            "permissionCodes",
            "minItems",
            "REQUIRED",
            "A token needs at least one permission",
        ));
    }
    // A set, since nothing bounds the list but the body's own limit.
    let mut seen = HashSet::new();
    for (index, code) in request.permission_codes.iter().enumerate() {
        if !seen.insert(code) {
            details.push(scope_detail(
                index,
                "uniqueItems",
                "DUPLICATE_IN_ARRAY",
                "This permission is already listed",
            ));
        } else if code.starts_with(SERVICE_ACCOUNT_PREFIX) {
            details.push(scope_detail(
                index,
                "grantable",
                "NOT_GRANTABLE",
                "A token may not manage service accounts or their tokens",
            ));
        }
    }

    let life = match request.expires_in_days {
        None => {
            details.push(ValidationDetail::new(
                "expiresInDays",
                "required",
                "REQUIRED",
                "A token must expire",
            ));
            0
        }
        Some(days) if days < 1 => {
            details.push(ValidationDetail::new(
                "expiresInDays",
                "minimum",
                "TOO_SMALL",
                "A token must last at least 1 day",
            ));
            0
        }
        Some(days) if days > i64::from(max_life_days) => {
            details.push(ValidationDetail::new(
                "expiresInDays",
                "maximum",
                "TOO_LARGE",
                format!("This deployment allows a token at most {max_life_days} days"),
            ));
            0
        }
        // At most `max_life_days`, so it fits.
        Some(days) => i32::try_from(days).unwrap_or(i32::MAX),
    };

    finish(details)?;
    Ok(life)
}

/// Refuses a scope the account or the issuer does not hold at the issue: what
/// `account` and `issuer` are, both read then. The account's refusal comes
/// first, since it names what to fix on the account.
pub fn check_scope(
    codes: &[String],
    account: &[String],
    issuer: &[String],
) -> Result<(), AppError> {
    let details = codes
        .iter()
        .enumerate()
        .filter_map(|(index, code)| {
            if !account.contains(code) {
                Some(scope_detail(
                    index,
                    "heldByAccount",
                    "NOT_HELD_BY_ACCOUNT",
                    "No role of this service account grants this permission",
                ))
            } else if !issuer.contains(code) {
                Some(scope_detail(
                    index,
                    "heldByIssuer",
                    "NOT_HELD_BY_ISSUER",
                    "You do not hold this permission, so you may not give it to a token",
                ))
            } else {
                None
            }
        })
        .collect();

    finish(details)
}

fn scope_detail(index: usize, rule: &str, code: &str, message: &str) -> ValidationDetail {
    ValidationDetail::new(format!("permissionCodes.{index}"), rule, code, message)
}

/// A new secret and the digest stored for it: the prefix, then 256 random bits
/// in hex.
pub fn generate_secret() -> (String, String) {
    let mut bytes = [0_u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);

    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let secret = format!("{API_TOKEN_PREFIX}{hex}");
    let hash = hash_refresh_token(&secret);

    (secret, hash)
}

/// A stored token a presented secret matched, with everything that decides it,
/// read in one statement.
pub struct PresentedApiToken {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub username: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub revoked: bool,
    pub expired: bool,
    pub account_usable: bool,
    pub tenant_usable: bool,
    /// The scope, less what the account's roles no longer grant.
    pub permissions: Vec<String>,
    pub roles: Vec<String>,
}

impl PresentedApiToken {
    /// Why the token is refused, for the audit trail and never for the caller.
    /// `None` is a live token.
    pub fn refusal(&self) -> Option<&'static str> {
        if self.revoked {
            Some("the API token is revoked")
        } else if self.expired {
            Some("the API token has expired")
        } else if !self.account_usable {
            Some("the service account is disabled or deleted")
        } else if !self.tenant_usable {
            Some("the tenant is not active")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(codes: &[&str], days: Option<i64>) -> IssueApiTokenRequest {
        IssueApiTokenRequest {
            name: "pipeline".to_owned(),
            permission_codes: codes.iter().map(|code| (*code).to_owned()).collect(),
            expires_in_days: days,
        }
    }

    #[test]
    fn a_life_is_refused_unless_it_is_from_one_day_to_the_maximum() {
        let code = |days| {
            validate_issue(&request(&["rad:form:read"], days), 90)
                .err()
                .and_then(|error| error.code_at("expiresInDays").map(str::to_owned))
        };

        assert_eq!(code(None).as_deref(), Some("REQUIRED"));
        assert_eq!(code(Some(0)).as_deref(), Some("TOO_SMALL"));
        assert_eq!(code(Some(-1)).as_deref(), Some("TOO_SMALL"));
        assert_eq!(code(Some(1)), None);
        assert_eq!(code(Some(90)), None);
        assert_eq!(code(Some(91)).as_deref(), Some("TOO_LARGE"));
        assert_eq!(code(Some(i64::MAX)).as_deref(), Some("TOO_LARGE"));
    }

    /// Comparing each code with every one before it took about a minute here.
    #[test]
    fn a_very_long_scope_is_judged_in_moments() {
        let codes: Vec<String> = (0..50_000).map(|n| format!("no:such:code-{n}")).collect();
        let codes: Vec<&str> = codes.iter().map(String::as_str).collect();

        let started = std::time::Instant::now();
        validate_issue(&request(&codes, Some(1)), 90).expect("no rule of its own broken");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_scope_is_refused_empty_repeated_or_naming_the_familys_own_codes() {
        let refused = |codes: &[&str], path: &str| {
            validate_issue(&request(codes, Some(1)), 90)
                .expect_err("refused")
                .code_at(path)
                .map(str::to_owned)
        };

        assert_eq!(refused(&[], "permissionCodes").as_deref(), Some("REQUIRED"));
        assert_eq!(
            refused(&["a:b", "a:b"], "permissionCodes.1").as_deref(),
            Some("DUPLICATE_IN_ARRAY")
        );
        assert_eq!(
            refused(
                &["a:b", "identity:service-account:read"],
                "permissionCodes.1"
            )
            .as_deref(),
            Some("NOT_GRANTABLE")
        );
    }

    #[test]
    fn a_secret_is_the_prefix_and_256_bits_and_its_digest_holds_neither() {
        let (secret, hash) = generate_secret();
        let hex = secret.strip_prefix(API_TOKEN_PREFIX).expect("the prefix");

        assert_eq!(hex.len(), 64);
        assert!(hash.starts_with("sha256:") && !hash.contains(hex));
        assert_ne!(secret, generate_secret().0);
    }
}
