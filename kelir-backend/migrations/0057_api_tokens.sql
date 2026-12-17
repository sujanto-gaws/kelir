-- 0057_api_tokens.sql — the tokens a service account presents
-- (FR-AUTH-009, K2, #1143; ADR-0054 §2).
--
-- The secret is in the answer to the request that issued it and nowhere else:
-- `token_hash` is its SHA-256 digest, as `refresh_tokens.token_hash` is. The
-- unique index is the verification's lookup.
--
-- `expires_at` is `NOT NULL`: NFR-SEC-002 allows no token without one.
--
-- `permission_codes` is the token's scope, fixed when it is issued. It holds
-- codes and not permission ids, because a request compares codes; a code whose
-- permission is later removed from the catalogue grants nothing. What a
-- request may do is this list intersected with what the account's roles grant
-- at that request.
--
-- A revoked row stays, so a token presented after its revoke can be named in
-- the audit trail. `created_by` is who issued it.
--
-- # N−1 compatibility
--
-- A new table the previous release does not name (release process §6). The
-- serving role is granted it by the owner's default privileges (ADR-0051).

CREATE TABLE api_tokens (
    id              UUID        PRIMARY KEY,
    tenant_id       UUID        NOT NULL REFERENCES tenants (id),
    created_by      UUID        NOT NULL REFERENCES users (id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by      UUID        REFERENCES users (id),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at      TIMESTAMPTZ,
    user_id         UUID        NOT NULL REFERENCES users (id),
    name            VARCHAR(200) NOT NULL,
    token_hash      VARCHAR(255) NOT NULL,
    permission_codes TEXT[]     NOT NULL
                    CONSTRAINT ck_api_tokens_permission_codes CHECK (cardinality(permission_codes) > 0),
    expires_at      TIMESTAMPTZ NOT NULL,
    revoked_at      TIMESTAMPTZ,
    revoked_by      UUID        REFERENCES users (id)
);
CREATE UNIQUE INDEX uq_api_tokens_token_hash ON api_tokens (token_hash);
CREATE INDEX idx_api_tokens_tenant_id_user_id ON api_tokens (tenant_id, user_id, created_at);
