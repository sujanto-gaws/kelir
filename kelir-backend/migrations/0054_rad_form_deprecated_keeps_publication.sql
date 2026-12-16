-- 0054_rad_form_deprecated_keeps_publication.sql — a deprecated form revision
-- keeps the stamp of its publication (FR-RAD-014; #1139).
--
-- `0014_rad.sql` tied the stamp to one status:
--
--     CONSTRAINT ck_rad_forms_published_stamp CHECK (
--         (status = 'PUBLISHED') = (published_at IS NOT NULL)
--     )
--
-- which says a `DEPRECATED` row has no `published_at`. Nothing wrote
-- `DEPRECATED` until `POST /api/v1/rad/forms/{id}/deprecate`, and a deprecate
-- that kept the stamp was refused with 23514. The product owner ruled on #1139
-- (2026-12-16) that a deprecated revision keeps `published_at` and
-- `published_by`, as a deprecated workflow revision does (Database Schema
-- §7.1; `workflow/repository/definition.rs` `deprecate` moves `status` alone):
-- documents still pin it, and when and by whom it was fixed stays a fact about
-- the row.
--
-- # What replaces it
--
-- Two checks, each the half of the old one that still holds: a `PUBLISHED`
-- row carries the stamp its immutability rule keys on, and a `DRAFT` does not.
-- `DEPRECATED` is constrained by neither. `published_by` stays unconstrained,
-- as `0014` left it: it is nullable because the publisher's account can be
-- missing (`publish_form` binds the caller, and a row written by SQL may not).
--
-- **`DEPRECATED` is left free rather than required to carry the stamp**, which
-- would be the stricter rule. A row set to `DEPRECATED` by hand before this
-- migration has no stamp, because the old check forced that, and adding the
-- stricter check would fail the migration on it. Only the route writes
-- `DEPRECATED` from here on, and only from `PUBLISHED`, so every new one has
-- the stamp.
--
-- # N−1 compatibility
--
-- The new pair admits every row the old check admitted: a `DRAFT` without the
-- stamp and a `PUBLISHED` with one pass both. The previous image writes only
-- those two (a create is `DRAFT`, a publish sets the stamp with the status),
-- and never `DEPRECATED`, so it runs against this schema unchanged. Rolled
-- back after a deprecate, it reads a `DEPRECATED` row with a stamp, which it
-- maps as it maps any status and never edits: its `update_draft` and `publish`
-- match `status = 'DRAFT'` only (release process §6). Both checks are
-- validated in the same statement as the drop, under one `ACCESS EXCLUSIVE`
-- lock on `rad_forms` for one scan.

ALTER TABLE rad_forms
    DROP CONSTRAINT ck_rad_forms_published_stamp,
    ADD CONSTRAINT ck_rad_forms_published_has_stamp CHECK (
        status <> 'PUBLISHED' OR published_at IS NOT NULL
    ),
    ADD CONSTRAINT ck_rad_forms_draft_has_no_stamp CHECK (
        status <> 'DRAFT' OR published_at IS NULL
    );
