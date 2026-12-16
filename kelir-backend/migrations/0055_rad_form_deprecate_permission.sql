-- 0055_rad_form_deprecate_permission.sql — the permission an administrator
-- deprecates a published form revision under (FR-RAD-014; #1139).
--
-- `POST /api/v1/rad/forms/{id}/deprecate` moves a `PUBLISHED` revision to
-- `DEPRECATED`. No existing code fits, for the reasons `0051` gave on
-- workflows: `rad:form:update` is *Edit a draft form revision* and the service
-- refuses it on anything but a `DRAFT`; `rad:form:publish` fixes a revision,
-- the opposite act; and `rad:form:delete` removes a row. Deprecating stops new
-- documents being created against a revision without editing or removing it,
-- so FR-RAD-014 asks for a permission of its own. Database Schema §5.13
-- carries the row.
--
-- No schema change here. `rad_forms.status` has admitted `DEPRECATED` since
-- `0014_rad.sql`, and `0054` lets a deprecated row keep its stamp.
--
-- The id continues the catalogue block after `0051`'s `...0078`.
--
-- # Who holds it
--
-- The system tenant's `ROLE-ADMIN`, as every permission migration since `0010`
-- has granted. **A tenant provisioned after this runs is granted it too**:
-- `organization::service` gives a provisioned tenant's `ROLE-ADMIN` the whole
-- catalogue except `organization:tenant:*` and `integration:credential:*`, and
-- `rad:form:*` is neither. A tenant provisioned by an older image keeps the
-- grants it was provisioned with; its administrator can grant this code to a
-- role.
--
-- # N−1 compatibility
--
-- One catalogue row and one grant. Nothing is dropped and no column,
-- constraint or index is touched, and the previous image names neither the
-- code nor the route, so it starts against this schema unchanged (release
-- process §6).

INSERT INTO permissions (id, tenant_id, permission_code, module, description) VALUES
    ('00000000-0000-0000-0001-000000000079', '00000000-0000-0000-0000-000000000001',
     'rad:form:deprecate', 'rad',
     'Deprecate a published form revision, so new documents stop being created against it');

INSERT INTO role_permissions (id, tenant_id, role_id, permission_id)
SELECT
    gen_random_uuid(),
    '00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0002-000000000001',
    id
FROM permissions
WHERE permission_code = 'rad:form:deprecate';
