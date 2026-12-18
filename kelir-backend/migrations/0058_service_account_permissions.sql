-- 0058_service_account_permissions.sql — the permissions an administrator
-- manages service accounts and their API tokens under
-- (FR-AUTH-009, K2, #1143; ADR-0054 §2).
--
-- A family of its own rather than `identity:user:*`: a token is a credential
-- that lives for months, so being able to make one is a grant of its own.
-- `issue-token` and `revoke-token` are apart so that revoking can be given
-- more widely than issuing.
--
-- # Who holds it
--
-- The system tenant's `ROLE-ADMIN`, as every permission migration since `0010`
-- has granted. **No other tenant's**: the product owner withheld the family
-- from a provisioned tenant on 2026-12-17, as `organization:tenant:*` and
-- `integration:credential:*` are. `organization::service` does that by prefix.
-- A tenant that wants it grants it to a role.
--
-- # N−1 compatibility
--
-- Catalogue rows and grants only (release process §6). **A tenant the previous
-- release provisions after a rollback is given these six**, since that release
-- withholds two families by name and not this one. They open no route there.

INSERT INTO permissions (id, tenant_id, permission_code, module, description) VALUES
    ('00000000-0000-0000-0001-000000000080', '00000000-0000-0000-0000-000000000001',
     'identity:service-account:create', 'identity', 'Create service accounts'),
    ('00000000-0000-0000-0001-000000000081', '00000000-0000-0000-0000-000000000001',
     'identity:service-account:read', 'identity', 'View service accounts and their API tokens, never a token''s secret'),
    ('00000000-0000-0000-0001-000000000082', '00000000-0000-0000-0000-000000000001',
     'identity:service-account:update', 'identity', 'Edit, disable and enable service accounts, and change their roles'),
    ('00000000-0000-0000-0001-000000000083', '00000000-0000-0000-0000-000000000001',
     'identity:service-account:delete', 'identity', 'Delete service accounts'),
    ('00000000-0000-0000-0001-000000000084', '00000000-0000-0000-0000-000000000001',
     'identity:service-account:issue-token', 'identity', 'Issue an API token for a service account'),
    ('00000000-0000-0000-0001-000000000085', '00000000-0000-0000-0000-000000000001',
     'identity:service-account:revoke-token', 'identity', 'Revoke a service account''s API token');

INSERT INTO role_permissions (id, tenant_id, role_id, permission_id)
SELECT
    gen_random_uuid(),
    '00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0002-000000000001',
    id
FROM permissions
WHERE permission_code LIKE 'identity:service-account:%';
