-- 0056_service_account.sql — a users row may be a service account
-- (FR-AUTH-009, K2, #1143; ADR-0054).
--
-- A service account is who a pipeline acts as: a `users` row that cannot sign
-- in. It is a row here rather than in a table of its own because every actor
-- column in the schema references `users`, and each must be able to name it.
--
-- `PERSON` is the default, so every row written before this file, and every
-- row the previous release writes after it, is a person. A query over `users`
-- that means people says `kind = 'PERSON'`.
--
-- # N−1 compatibility
--
-- One column with a constant default, which PostgreSQL adds without rewriting
-- the table. The previous release names its columns on every insert and select,
-- so it neither writes this one nor sees it (release process §6). It does list
-- a service account as an ordinary user: ADR-0054 §4.

ALTER TABLE users
    ADD COLUMN kind VARCHAR(20) NOT NULL DEFAULT 'PERSON'
    CONSTRAINT ck_users_kind CHECK (kind IN ('PERSON', 'SERVICE'));
