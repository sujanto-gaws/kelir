use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::AppError;

/// How long after issue an access token's `exp` falls.
///
/// Short by design: an access token cannot be revoked, so the time it is
/// accepted for is the window in which a stolen one is useful. That is this
/// and no longer: [`verify_access_token`] allows no leeway on `exp`
/// ([`ACCESS_TOKEN_LEEWAY_SECONDS`]). Continuity comes from the refresh
/// token, which can be revoked.
///
/// One thing ends a token sooner: its tenant or its user being deleted, which
/// `middleware::auth::Authenticated` reads on every request (#650, D-105).
pub const ACCESS_TOKEN_TTL_MINUTES: i64 = 15;

/// How long past its `exp` an access token is still accepted: not at all.
///
/// **Set explicitly because the library's default is not zero.**
/// `jsonwebtoken::Validation` allows 60 seconds unless told otherwise, and
/// until #650 that default stood unnoticed: every bound written as "15
/// minutes" was 16. A named zero is what stops the default coming back with
/// a change that builds its own `Validation`.
///
/// The cost is clock skew. A token issued by one instance and verified by
/// another whose clock is ahead is refused that much early, so replicas must
/// keep their clocks within well under a second of each other
/// (the installation guide says so; the shipped compose files run one backend).
pub const ACCESS_TOKEN_LEEWAY_SECONDS: u64 = 0;

/// How long a refresh token stays valid. Rotated on every use.
pub const REFRESH_TOKEN_TTL_DAYS: i64 = 30;

/// Access token payload (architecture 01 §18.1).
///
/// Permissions are embedded so authorisation does not query the database on
/// every request. The cost is staleness: a permission revoked mid-session takes
/// effect when the access token stops being accepted, within
/// `ACCESS_TOKEN_TTL_MINUTES`. Deletion is the exception and is not read from
/// here: a deleted tenant's token, and a deleted user's, is refused on its
/// next request (#650, D-105).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessClaims {
    /// Subject — the user id.
    pub sub: Uuid,
    pub tenant_id: Uuid,
    pub username: String,
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    /// Expiry, seconds since the epoch.
    pub exp: i64,
    /// Issued at, seconds since the epoch.
    pub iat: i64,
}

impl AccessClaims {
    pub fn has_permission(&self, required: &str) -> bool {
        self.permissions.iter().any(|held| held == required)
    }
}

/// Issues a signed access token.
pub fn issue_access_token(
    secret: &str,
    user_id: Uuid,
    tenant_id: Uuid,
    username: &str,
    roles: Vec<String>,
    permissions: Vec<String>,
) -> Result<(String, DateTime<Utc>), AppError> {
    let issued_at = Utc::now();
    let expires_at = issued_at + Duration::minutes(ACCESS_TOKEN_TTL_MINUTES);

    let claims = AccessClaims {
        sub: user_id,
        tenant_id,
        username: username.to_owned(),
        roles,
        permissions,
        exp: expires_at.timestamp(),
        iat: issued_at.timestamp(),
    };

    let key = EncodingKey::from_secret(secret.as_bytes()).map_err(unusable_secret)?;
    let token = encode(&Header::new(Algorithm::HS256), &claims, &key).map_err(|error| {
        AppError::Internal {
            source: anyhow::anyhow!("failed to sign access token: {error}"),
        }
    })?;

    Ok((token, expires_at))
}

/// Verifies a token's signature and expiry, returning its claims.
///
/// Every failure becomes `Unauthorized`: the reason a token is unacceptable is
/// not something a caller needs, and distinguishing "expired" from "forged"
/// tells an attacker which half of the problem to work on.
pub fn verify_access_token(secret: &str, token: &str) -> Result<AccessClaims, AppError> {
    let key = DecodingKey::from_secret(secret.as_bytes()).map_err(unusable_secret)?;

    decode::<AccessClaims>(token, &key, &access_token_validation())
        .map(|data| data.claims)
        .map_err(|error| {
            tracing::debug!(error = ?error, "access token rejected");
            AppError::Unauthorized
        })
}

/// `jsonwebtoken` 12 refuses an empty HMAC secret when the key is built (#835).
///
/// **Unreachable from a running server**: `config.rs` refuses a blank
/// `KELIR_JWT_SECRET` at startup in every environment. Should it happen, it is the server's
/// fault and not the caller's, so it is the internal error rather than a 401
/// or a panic.
fn unusable_secret(error: jsonwebtoken::errors::Error) -> AppError {
    AppError::Internal {
        source: anyhow::anyhow!("the token signing secret is unusable: {error}"),
    }
}

/// What an access token must satisfy besides its signature: HS256 only, and an
/// `exp` that is present, an integer and not past, with no leeway.
///
/// **A function of its own so the tests can hold it apart from
/// [`AccessClaims`]**, whose `exp: i64` refuses a missing or string `exp` by
/// itself and would hide a `Validation` that stopped asking for one (#835).
fn access_token_validation() -> Validation {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;
    validation.leeway = ACCESS_TOKEN_LEEWAY_SECONDS;

    validation
}

/// An opaque refresh token and the digest stored against it.
pub struct RefreshToken {
    /// Given to the client. Never stored.
    pub token: String,
    /// Stored. A database leak therefore yields nothing usable.
    pub hash: String,
    pub expires_at: DateTime<Utc>,
}

/// Generates a refresh token.
///
/// Opaque and random rather than a JWT: it is checked against the database on
/// every use anyway, so signing buys nothing, and an opaque value carries no
/// readable claims if it leaks.
pub fn generate_refresh_token() -> RefreshToken {
    let mut bytes = [0_u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);

    let token = hex_encode(&bytes);
    let hash = hash_refresh_token(&token);

    RefreshToken {
        token,
        hash,
        expires_at: Utc::now() + Duration::days(REFRESH_TOKEN_TTL_DAYS),
    }
}

/// SHA-256 of a refresh token, as stored in `refresh_tokens.token_hash`.
///
/// A plain digest, not a password hash: the token is 256 bits of entropy, so
/// there is nothing to brute-force, and lookup happens on every refresh.
pub fn hash_refresh_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    format!("sha256:{}", hex_encode(&digest))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "a-test-signing-secret";

    fn issue() -> (String, Uuid, Uuid) {
        let user_id = Uuid::now_v7();
        let tenant_id = Uuid::now_v7();
        let (token, _) = issue_access_token(
            SECRET,
            user_id,
            tenant_id,
            "user.john",
            vec!["ROLE-ADMIN".to_owned()],
            vec!["identity:user:read".to_owned()],
        )
        .expect("issues");

        (token, user_id, tenant_id)
    }

    #[test]
    fn round_trips_the_claims() {
        let (token, user_id, tenant_id) = issue();
        let claims = verify_access_token(SECRET, &token).expect("verifies");

        assert_eq!(claims.sub, user_id);
        assert_eq!(claims.tenant_id, tenant_id);
        assert_eq!(claims.username, "user.john");
        assert!(claims.has_permission("identity:user:read"));
        assert!(!claims.has_permission("identity:user:delete"));
    }

    #[test]
    fn rejects_a_token_signed_with_another_secret() {
        let (token, _, _) = issue();

        assert!(verify_access_token("a-different-secret", &token).is_err());
    }

    #[test]
    fn rejects_a_tampered_token() {
        let (token, _, _) = issue();
        // Flip a character in the payload segment; the signature no longer matches.
        let mut parts: Vec<&str> = token.split('.').collect();
        let payload = parts[1].to_owned();
        let tampered = format!("{}X", &payload[..payload.len() - 1]);
        parts[1] = &tampered;

        assert!(verify_access_token(SECRET, &parts.join(".")).is_err());
    }

    #[test]
    fn rejects_an_expired_token() {
        let past = Utc::now() - Duration::hours(2);
        let claims = AccessClaims {
            sub: Uuid::now_v7(),
            tenant_id: Uuid::now_v7(),
            username: "user.john".to_owned(),
            roles: vec![],
            permissions: vec![],
            exp: past.timestamp(),
            iat: (past - Duration::minutes(15)).timestamp(),
        };
        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(SECRET.as_bytes()).expect("a key"),
        )
        .expect("signs");

        assert!(verify_access_token(SECRET, &token).is_err());
    }

    /// A token whose `exp` is `seconds` from now, correct in every other way.
    fn expiring_in(seconds: i64) -> String {
        let exp = Utc::now().timestamp() + seconds;
        let claims = AccessClaims {
            sub: Uuid::now_v7(),
            tenant_id: Uuid::now_v7(),
            username: "user.john".to_owned(),
            roles: vec![],
            permissions: vec![],
            exp,
            iat: exp - ACCESS_TOKEN_TTL_MINUTES * 60,
        };

        encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(SECRET.as_bytes()).expect("a key"),
        )
        .expect("signs")
    }

    #[test]
    fn the_leeway_is_a_named_zero() {
        // At compile time, so it cannot be changed without this line.
        const _: () = assert!(ACCESS_TOKEN_LEEWAY_SECONDS == 0);
    }

    #[test]
    fn a_token_one_second_past_its_expiry_is_refused() {
        // #650 AC16. `jsonwebtoken` accepts a token for 60 seconds past its
        // `exp` unless the leeway is set; with it left at the default this
        // token verifies.
        assert!(verify_access_token(SECRET, &expiring_in(-1)).is_err());
    }

    #[test]
    fn a_token_two_seconds_before_its_expiry_is_accepted() {
        // The control: no leeway does not mean an early refusal.
        assert!(verify_access_token(SECRET, &expiring_in(2)).is_ok());
    }

    #[test]
    fn a_fresh_token_expires_900_seconds_after_it_was_issued() {
        let (token, _, _) = issue();
        let claims = verify_access_token(SECRET, &token).expect("verifies");

        assert_eq!(claims.exp - claims.iat, 900);
    }

    #[test]
    fn rejects_nonsense() {
        assert!(verify_access_token(SECRET, "").is_err());
        assert!(verify_access_token(SECRET, "not.a.token").is_err());
    }

    /// Signed with [`SECRET`] under `algorithm`, over `claims` exactly as
    /// given, so a test can leave `exp` out.
    fn signed(algorithm: Algorithm, claims: &serde_json::Value) -> String {
        encode(
            &Header::new(algorithm),
            claims,
            &EncodingKey::from_secret(SECRET.as_bytes()).expect("a key"),
        )
        .expect("signs")
    }

    /// Claims that verify, as JSON so a test can bend one of them.
    fn valid_claims() -> serde_json::Value {
        let now = Utc::now().timestamp();

        serde_json::json!({
            "sub": Uuid::now_v7(),
            "tenant_id": Uuid::now_v7(),
            "username": "user.john",
            "roles": [],
            "permissions": [],
            "exp": now + 600,
            "iat": now - 300,
        })
    }

    /// Refused by [`verify_access_token`] as `Unauthorized`, and by its
    /// `Validation` alone, so a refusal only [`AccessClaims`]' field types
    /// would make cannot stand in for one the `Validation` stopped making.
    fn refused(token: &str) -> bool {
        let by_validation = decode::<serde_json::Value>(
            token,
            &DecodingKey::from_secret(SECRET.as_bytes()).expect("a key"),
            &access_token_validation(),
        )
        .is_err();

        by_validation
            && matches!(
                verify_access_token(SECRET, token),
                Err(AppError::Unauthorized)
            )
    }

    /// #835 AC7. The control first: the same claims under HS256 verify.
    #[test]
    fn only_hs256_is_accepted_even_with_the_right_secret() {
        assert!(!refused(&signed(Algorithm::HS256, &valid_claims())));
        assert!(refused(&signed(Algorithm::HS384, &valid_claims())));
        assert!(refused(&signed(Algorithm::HS512, &valid_claims())));
    }

    /// #835 AC7: `alg: none` and an empty signature.
    #[test]
    fn an_unsigned_token_is_refused() {
        use base64::engine::{general_purpose::URL_SAFE_NO_PAD, Engine};

        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(valid_claims().to_string());

        assert!(refused(&format!("{header}.{payload}.")));
    }

    /// #835 AC7: an `exp` that is absent, or not an integer, is not one.
    ///
    /// **A float is refused by [`AccessClaims`] and not by the `Validation`**,
    /// which reads a fractional NumericDate as RFC 7519 allows; so that case is
    /// held through [`verify_access_token`] only. Recorded on 9.3.1.
    #[test]
    fn a_token_without_a_usable_exp_is_refused() {
        let mut missing = valid_claims();
        missing.as_object_mut().expect("an object").remove("exp");
        assert!(refused(&signed(Algorithm::HS256, &missing)));

        let mut string = valid_claims();
        string["exp"] = serde_json::json!((Utc::now().timestamp() + 600).to_string());
        assert!(refused(&signed(Algorithm::HS256, &string)));

        let mut float = valid_claims();
        float["exp"] = serde_json::json!(Utc::now().timestamp() as f64 + 600.5);
        assert!(matches!(
            verify_access_token(SECRET, &signed(Algorithm::HS256, &float)),
            Err(AppError::Unauthorized)
        ));
    }

    /// #835 AC7, as `main` answered under 9.3.1 before the upgrade: a token
    /// carrying an `aud` is refused, because none is expected and one that is
    /// present is checked; a future `nbf` is accepted, because `nbf` is not.
    #[test]
    fn aud_and_nbf_are_answered_as_before_the_upgrade() {
        let mut audience = valid_claims();
        audience["aud"] = serde_json::json!("kelir");
        assert!(refused(&signed(Algorithm::HS256, &audience)));

        let mut not_before = valid_claims();
        not_before["nbf"] = serde_json::json!(Utc::now().timestamp() + 3600);
        assert!(verify_access_token(SECRET, &signed(Algorithm::HS256, &not_before)).is_ok());
    }

    /// Minted by `jsonwebtoken` 9.3.1 with [`SECRET`] and an `exp` in 2100, so
    /// a token issued before the upgrade is one after it, through a rolling
    /// restart (#835 AC7).
    const GOLDEN_9_3_1: &str = "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.\
        eyJzdWIiOiIwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMDEiLCJ0ZW5hbnRfaWQiOiIwMDAwMDAwMC0w\
        MDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMDIiLCJ1c2VybmFtZSI6InVzZXIuam9obiIsInJvbGVzIjpbIlJPTEUtQURN\
        SU4iXSwicGVybWlzc2lvbnMiOlsiaWRlbnRpdHk6dXNlcjpyZWFkIl0sImV4cCI6NDEwMjQ0NDgwMCwiaWF0Ijo0MTAy\
        NDQzOTAwfQ.F7XvzdMCxYOEgu3WOnewUDjG4G0lZ9tdGnJBurLI-PM";

    #[test]
    fn a_token_minted_by_the_previous_library_still_verifies() {
        let claims = verify_access_token(SECRET, GOLDEN_9_3_1).expect("verifies");

        assert_eq!(claims.sub, Uuid::from_u128(1));
        assert_eq!(claims.tenant_id, Uuid::from_u128(2));
        assert_eq!(claims.username, "user.john");
        assert_eq!(claims.roles, ["ROLE-ADMIN"]);
        assert_eq!(claims.permissions, ["identity:user:read"]);
        assert_eq!((claims.iat, claims.exp), (4_102_443_900, 4_102_444_800));
    }

    /// **An unusable secret is the server's fault, on either side of the
    /// token** (#835). `jsonwebtoken` 12 refuses an empty HMAC key as it is
    /// built, where 9 took it; [`unusable_secret`] makes that the internal
    /// error. Not a panic, which ends the request's task, and not a 401, which
    /// blames the caller. Seen red against `.expect` on either key and against
    /// the decoding key's refusal mapped to `Unauthorized`.
    #[test]
    fn an_unusable_secret_is_the_internal_error_and_not_a_panic() {
        let (token, _, _) = issue();

        assert!(matches!(
            verify_access_token("", &token),
            Err(AppError::Internal { .. })
        ));
        assert!(matches!(
            issue_access_token(
                "",
                Uuid::now_v7(),
                Uuid::now_v7(),
                "user.john",
                vec![],
                vec![]
            ),
            Err(AppError::Internal { .. })
        ));
    }

    #[test]
    fn refresh_tokens_are_unique_and_stored_only_as_a_digest() {
        let first = generate_refresh_token();
        let second = generate_refresh_token();

        assert_ne!(first.token, second.token);
        assert_ne!(first.hash, second.hash);
        assert!(first.hash.starts_with("sha256:"));
        assert!(
            !first.hash.contains(&first.token),
            "the raw token must not appear in what is stored"
        );
        assert_eq!(first.hash, hash_refresh_token(&first.token));
    }

    #[test]
    fn refresh_tokens_outlive_access_tokens() {
        // Otherwise a session would end at the access token's expiry and the
        // refresh token would be pointless. Checked at compile time so it
        // cannot be broken by editing either constant.
        const _: () = assert!(REFRESH_TOKEN_TTL_DAYS * 24 * 60 > ACCESS_TOKEN_TTL_MINUTES);

        let refresh = generate_refresh_token();
        assert!(refresh.expires_at > Utc::now() + Duration::minutes(ACCESS_TOKEN_TTL_MINUTES));
    }
}
