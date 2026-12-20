//! Authentication and authorisation for request handlers (SRS FR-IDM-004/005,
//! FR-API-008).
//!
//! Handlers take [`Authenticated`] as an argument; a request without a valid
//! access token, or a service account's live API token, never reaches
//! them. Authorisation is then an explicit call to
//! [`Authenticated::require`] with a `module:resource:action` string.
//!
//! # Two credentials, and one place that tells them apart
//!
//! A credential that starts with `kelir_sat_` is a service account's API token
//! (FR-AUTH-009, #1143; ADR-0054) and is read from the database whole, its
//! account's and its tenant's status included. Any other is an access token,
//! and the rest of this header is about those. Both become the same
//! [`Authenticated`], so no handler asks which it was given. A route that only
//! a person can use calls [`Authenticated::require_person`].
//!
//! # A deleted tenant's token, and a deleted user's, is refused at once
//!
//! A token is checked by signature and expiry, and then the extractor asks the
//! database one thing on every request: whether the tenant and the user the
//! token names are deleted (#650, decision D-105; ADR-0045). If either is, or
//! either has no row, or the user is not that tenant's, the answer is the 401
//! an expired token gets, with no word of why; which of the two it was goes to
//! the log. If the question cannot be asked, the answer is a 5xx: not a pass,
//! which would fail open, and not a 401, which would sign every browser out
//! on a database blip.
//!
//! **It reads `deleted_at` and nothing else.** Status, username, roles and
//! permissions stay what the token carried when it was issued, for its
//! 15-minute life, so a suspended or inactive tenant's token and an inactive
//! or locked user's keep working until they expire (decision D-104). A
//! password change does not end a token either.
//!
//! **Only routes behind [`Authenticated`] are reached.** Sign-in, refresh and
//! sign-out take no access token and have their own checks.
//!
//! Permission checks belong in the service layer (coding standard §2.6). The
//! guard here is what the service calls, not a substitute for it.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::HeaderMap;
use chrono::{DateTime, Utc};

use crate::error::AppError;
use crate::middleware::client_address::ClientAddress;
use crate::middleware::rate_limit::Decision;
use crate::modules::auth::token::{verify_access_token, AccessClaims};
use crate::modules::identity::service as identity;
use crate::modules::identity::service_account::API_TOKEN_PREFIX;
use crate::modules::identity::service_account_service;
use crate::state::AppState;

/// The authenticated caller, extracted from the `Authorization: Bearer` header.
///
/// Its presence in a handler signature is what makes a route protected: there is
/// no way to obtain one without a valid, unexpired, correctly signed token
/// whose tenant and whose user are both there and not deleted.
#[derive(Debug, Clone)]
pub struct Authenticated {
    pub claims: AccessClaims,
    /// Where the caller is talking from, as
    /// [`ClientAddress`](crate::middleware::client_address::ClientAddress)
    /// resolved it (FR-AUD-005, **D-44**).
    ///
    /// **`None` rather than a guess**, and the distinction is the whole point of
    /// the module that produces it: an address a caller could choose is worse
    /// than no address, because it looks like evidence. A request that arrives
    /// without connection info — which no served request does — records nothing
    /// rather than something forgeable.
    ///
    /// It lives here so that every audited action can reach it without a change
    /// of signature: a service that already takes an `&Authenticated` already
    /// has the address, which is what turned 53 audit call sites passing `None`
    /// into a one-line change each.
    address: Option<String>,
    /// When the API token that made this request expires, as stored; `None`
    /// when the credential was an access token. Its presence is what says the
    /// caller is a service account.
    api_token_expires_at: Option<DateTime<Utc>>,
}

impl Authenticated {
    pub fn user_id(&self) -> uuid::Uuid {
        self.claims.sub
    }

    pub fn tenant_id(&self) -> uuid::Uuid {
        self.claims.tenant_id
    }

    /// Where the caller is talking from, for the audit row (FR-AUD-005).
    ///
    /// **This is the value `middleware::client_address` promised and did not
    /// deliver.** Its own documentation said *two things key off this value: the
    /// authentication rate limiter and the `ip_address` column on every audit
    /// row* — and all 53 audit call sites passed `None`, so the column was
    /// always null while the sentence read as though it were not. **D-44** found
    /// it; [#248](https://github.com/sujanto-gaws/kelir/issues/248) closes it.
    pub fn ip_address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    /// The caller's name **as the token carries it**.
    ///
    /// Denormalized into `activity_events.actor_name` at the moment something
    /// happens (#247 AC5), so a rename does not rewrite the past. It comes off
    /// the token rather than a query because an activity event is written in
    /// the action's own transaction and must not add a lookup that could fail
    /// after the action is decided.
    pub fn username(&self) -> &str {
        &self.claims.username
    }

    /// When the API token that made this request expires; `None` for a person,
    /// whose access token is not one
    /// ([#1182](https://github.com/sujanto-gaws/kelir/issues/1182)).
    pub fn api_token_expires_at(&self) -> Option<DateTime<Utc>> {
        self.api_token_expires_at
    }

    /// Refuses a service account, with a 403, on a route only a person can use:
    /// one that checks a password, or that hands over the caller's own
    /// approvals. Not a 401: its token is good, and a pipeline told otherwise
    /// would replace it.
    pub fn require_person(&self) -> Result<(), AppError> {
        if self.api_token_expires_at.is_none() {
            return Ok(());
        }

        tracing::info!(user_id = %self.claims.sub, "refused: a service account is not a person");

        Err(AppError::Forbidden)
    }

    /// Whether the caller holds a permission, **without refusing when they do
    /// not**.
    ///
    /// [`Self::require`] is for a gate: the caller may not be here, so say so.
    /// This is for a surface that answers either way and shows less — the
    /// audit search, which returns the row to everybody who may search and the
    /// row's *values* only to whoever may read the object they describe
    /// ([#252](https://github.com/sujanto-gaws/kelir/issues/252) AC2). A `?` on
    /// `require` there would refuse a whole page because one row named an
    /// object the caller cannot read.
    ///
    /// **Not a way around `require`.** Every use of this is a place where
    /// *less* is served rather than a place where a check is skipped, and a
    /// surface that used it to decide whether to serve at all would be a
    /// surface with no gate.
    pub fn holds(&self, permission: &str) -> bool {
        self.claims.has_permission(permission)
    }

    /// Requires a permission, or fails with `Forbidden`.
    ///
    /// `Forbidden`, not `NotFound`: the caller is authenticated, so hiding the
    /// resource's existence buys nothing and makes the refusal hard to diagnose.
    pub fn require(&self, permission: &str) -> Result<(), AppError> {
        if self.claims.has_permission(permission) {
            return Ok(());
        }

        tracing::info!(
            user_id = %self.claims.sub,
            permission,
            "permission denied"
        );

        Err(AppError::Forbidden)
    }
}

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .ok_or(AppError::Unauthorized)?;

        let token = bearer_token(header).ok_or(AppError::Unauthorized)?;

        if token.starts_with(API_TOKEN_PREFIX) {
            let secret = token.to_owned();
            let (claims, expires_at, address) = verify_api_token(parts, state, &secret).await?;

            return Ok(Self {
                claims,
                address: Some(address),
                api_token_expires_at: Some(expires_at),
            });
        }

        let claims = verify_access_token(&state.config.jwt_secret, token)?;

        // **Asked on every request, before anything else is read** (#650,
        // D-105): one statement, both rows by primary key, and the connection
        // is back in the pool before the handler runs. `?` on a failed lookup
        // is `AppError::Internal`, a 5xx. Never a pass, and never the 401
        // below, which would sign the caller out for the database's failure.
        let subject = identity::token_subject(&state.pool, claims.tenant_id, claims.sub).await?;

        if !subject.is_live() {
            // The operator is told which; the caller is told nothing an
            // expired token's holder is not.
            tracing::warn!(
                user_id = %claims.sub,
                tenant_id = %claims.tenant_id,
                tenant = subject.tenant.as_str(),
                user = subject.user.as_str(),
                "access token refused: its tenant or its user is deleted or missing"
            );

            return Err(AppError::Unauthorized);
        }

        // **Resolved here, not at the call site** (#248 AC4). An address taken
        // from a header where it is used is an address the caller chose; this
        // one has been through the hop-counting the deployment configured.
        let address = ClientAddress::from_request_parts(parts, state)
            .await
            .ok()
            .map(|address| address.to_string());

        Ok(Self {
            claims,
            address,
            api_token_expires_at: None,
        })
    }
}

/// The API token path (ADR-0054 §2), and its rate limit.
///
/// **Only a refused token counts**, by address, with `/auth/*`'s limits in a
/// bucket of its own. Nothing a live token is answered counts, and nothing it
/// does works a failure off. A blocked address is refused before the database
/// is asked, whatever token it sends. A failed lookup is a 5xx and is not
/// counted. An address that cannot be resolved is an error here, where the
/// access token's path lets it pass: without one there is nothing to limit by.
async fn verify_api_token(
    parts: &mut Parts,
    state: &AppState,
    secret: &str,
) -> Result<(AccessClaims, DateTime<Utc>, String), AppError> {
    let client = ClientAddress::from_request_parts(parts, state).await?;
    let key = client.rate_limit_key();

    if let Decision::Block {
        retry_after_seconds,
    } = state.api_token_limiter.check(&key)
    {
        tracing::warn!(%client, "API token rate limit exceeded");

        return Err(AppError::TooManyRequests {
            retry_after_seconds,
        });
    }

    let address = client.to_string();
    let (claims, expires_at) = service_account_service::authenticate(state, secret, &address)
        .await
        .inspect_err(|error| {
            if matches!(error, AppError::Unauthorized) {
                state.api_token_limiter.record_failure(&key);
            }
        })?;

    Ok((claims, expires_at, address))
}

/// Whether the request presents an API token, read as the extractor reads it.
pub fn presents_api_token(headers: &HeaderMap) -> bool {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(bearer_token)
        .is_some_and(|token| token.starts_with(API_TOKEN_PREFIX))
}

/// Extracts the credential from an `Authorization` header value.
///
/// The scheme is matched case-insensitively because RFC 7235 defines it that
/// way, and clients do send `bearer`.
fn bearer_token(header: &str) -> Option<&str> {
    let (scheme, credential) = header.split_once(' ')?;

    if !scheme.eq_ignore_ascii_case("Bearer") {
        return None;
    }

    let credential = credential.trim();

    if credential.is_empty() {
        None
    } else {
        Some(credential)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::auth::token::issue_access_token;
    use uuid::Uuid;

    fn claims_with(permissions: &[&str]) -> AccessClaims {
        AccessClaims {
            sub: Uuid::now_v7(),
            tenant_id: Uuid::now_v7(),
            username: "user.john".to_owned(),
            roles: vec![],
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            exp: 0,
            iat: 0,
        }
    }

    #[test]
    fn grants_a_held_permission() {
        let caller = Authenticated {
            address: None,
            api_token_expires_at: None,
            claims: claims_with(&["identity:user:read", "identity:user:update"]),
        };

        assert!(caller.require("identity:user:read").is_ok());
    }

    #[test]
    fn refuses_a_permission_that_is_not_held() {
        let caller = Authenticated {
            address: None,
            api_token_expires_at: None,
            claims: claims_with(&["identity:user:read"]),
        };

        let error = caller.require("identity:user:delete").expect_err("denied");
        assert_eq!(error.code(), "FORBIDDEN");
    }

    #[test]
    fn permission_matching_is_exact() {
        // A prefix must not grant a longer permission, or holding
        // `identity:user:read` would imply `identity:user:read-secrets`.
        let caller = Authenticated {
            address: None,
            api_token_expires_at: None,
            claims: claims_with(&["identity:user"]),
        };

        assert!(caller.require("identity:user:read").is_err());

        let broader = Authenticated {
            address: None,
            api_token_expires_at: None,
            claims: claims_with(&["identity:user:read"]),
        };
        assert!(broader.require("identity:user").is_err());
    }

    #[test]
    fn parses_a_bearer_header() {
        assert_eq!(bearer_token("Bearer abc.def.ghi"), Some("abc.def.ghi"));
        assert_eq!(bearer_token("bearer abc.def.ghi"), Some("abc.def.ghi"));
    }

    #[test]
    fn rejects_other_schemes_and_empty_credentials() {
        assert_eq!(bearer_token("Basic dXNlcjpwYXNz"), None);
        assert_eq!(bearer_token("Bearer "), None);
        assert_eq!(bearer_token("Bearer"), None);
        assert_eq!(bearer_token(""), None);
    }

    #[test]
    fn a_valid_token_yields_the_permissions_it_carries() {
        let secret = "test-secret";
        let user_id = Uuid::now_v7();
        let (token, _) = issue_access_token(
            secret,
            user_id,
            Uuid::now_v7(),
            "user.john",
            vec!["ROLE-ADMIN".to_owned()],
            vec!["identity:user:read".to_owned()],
        )
        .expect("issues");

        let claims = verify_access_token(secret, &token).expect("verifies");
        let caller = Authenticated {
            claims,
            address: None,
            api_token_expires_at: None,
        };

        assert_eq!(caller.user_id(), user_id);
        assert!(caller.require("identity:user:read").is_ok());
        assert!(caller.require("identity:role:delete").is_err());
    }
}
