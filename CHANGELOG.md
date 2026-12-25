# Changelog

All notable changes to Kelir are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) as applied by the
[release process](docs/standards/04.%20Release%20Process.md).

From `1.0.0` on, standard Semantic Versioning applies: a breaking change takes
a major version (release process §1).

## [Unreleased]

### Security

- **An API token can no longer give a person a role**
  ([#1222](https://github.com/sujanto-gaws/kelir/issues/1222), verification
  record 31, ADR-0054 §4). In `v1.1.0` a token scoped `identity:user:create`
  alone could create a person holding any role, an administrator's included,
  with a password it chose, and one scoped `identity:user:update` alone could
  give any person any role. Two writes now answer a service account 403:
  - `POST /api/v1/identity/users` when `roleIds` names a role. A token still
    creates a person who holds none.
  - `PUT /api/v1/identity/users/{id}` when the body carries `roleIds`,
    whatever it lists, the empty list and the person's present roles
    included. A token's edit leaves the member out, and no role changes.

  **This is a breaking change for a client that is an API token**, shipped
  without the deprecation window under API Stability Policy §5. **What such
  a client must change**: stop sending `roleIds` on those two writes, and have
  a signed-in person holding `identity:user:create` or `identity:user:update`
  assign the roles. A signed-in person is not affected. **Still open to a
  token holding `identity:user:update`**: a person's status, so it can
  deactivate an administrator, and a person's email address, which in
  single-tenant mode is where their reset link then goes. Keep that scope
  narrow.

### Added

- **`GET /api/v1/auth/me` tells an API token when it expires**
  ([#1182](https://github.com/sujanto-gaws/kelir/issues/1182)). The response
  gains `tokenExpiresAt`: the expiry the token's own record gives, when the
  caller is an API token, and `null` for a signed-in person. A token cannot
  read its record without `identity:service-account:read`, so a pipeline
  learned that its token had expired from the 401. A new member of a response
  object is a change a client tolerates (API Stability Policy §2.1).

- **A form or workflow definition is judged by the specification version it
  declares** ([#1206](https://github.com/sujanto-gaws/kelir/issues/1206),
  ADR-0057, API Stability Policy §4.2). `kelir-schema` carries a table of
  versions for JFSS and for JWSS, and a definition declaring a carried version
  is judged by that version's meta-schema. One declaring another version of
  the accepted major is judged by the newest carried, as before. **Each table
  holds one version today, `2.0.1` and `1.0.0`, so no definition is judged
  differently.** What it changes is the next tightening: it takes a new minor
  version of its specification, applies at once to a definition that declares
  it, and reaches the others when the older version is removed after the
  policy's window.

- **A deprecated operation says so in its answers**
  ([#1205](https://github.com/sujanto-gaws/kelir/issues/1205), API Stability
  Policy §3.2). Every answer the API's routes give for an operation the
  OpenAPI document marks `deprecated`, a refusal included, and a `HEAD` as
  its `GET`, carries `Deprecation: @<seconds>` (RFC
  9745), the tag date of the release that announced it, and `Sunset` (RFC
  8594) once the day it may stop working is known. One table states both
  dates, and a test holds it to the document's flags. **Nothing under
  `/api/v1` is deprecated, so no answer carries either today.** A deprecated
  field or parameter gets no header. A client must ignore response headers
  it does not know (policy §2.1).

- **A test holds `/api/v1` to the last release's OpenAPI document**
  (`kelir-backend/tests/api_is_stable.rs`, API Stability Policy §6). It fails
  when the document loses an operation, a parameter, a field, an enum value
  or a response status, changes a type or a format, makes a request field or
  parameter required, tightens what a request accepts, or lets a response
  field be `null` or absent. An allowed break is listed, with its reason, in
  `kelir-backend/tests/api_baseline/accepted-breaks.txt`. It reads the
  document only: a rule in a handler, an `error.code` and a permission are
  still held by review. The release commit replaces the baseline (Release
  Process §4 step 4). Nothing the API does changes.

## [1.1.0] — 2026-12-24

`v1.1.0` is the first minor release after 1.0, cut at a named milestone and
not at a phase end (decision **D-162** B): the seven prerequisites of Kelir
Studio, K1 to K7 (decision **D-123**). A pipeline can call the API without a
password, through service accounts and API tokens (FR-AUTH-009); a form or
workflow definition write can be checked without storing it (FR-API-009); a
published form revision can be deprecated (FR-RAD-014); the tenant-free
validators are a crate of their own, `kelir-schema`; the builders and the
form renderer are a package of their own, `@kelir/builders`; and PMS 1.1.0
lets a plugin package be configuration-only. **`/api/v1` has a stability
policy, and its promise starts at this tag** (FR-API-010,
[API Stability Policy](docs/standards/07.%20API%20Stability%20Policy.md)
§1.2). Nothing is deprecated in this release. The fixes made since `v1.0.0`
ship here; no `v1.0.1` was cut.

**Two refusals are new for a client of `v1.0.0`**, and each has a query under
*Upgrade notes* that lists the stored rows it would meet: a workflow hook's
priority outside 0 to 32767, and a document type's code or category outside
its pattern. They ship without `/api/v2` because the stability promise
starts here (policy §1.2). **The upgrade from `v1.0.0` has required steps**,
under *Upgrade notes*: read them before deploying.

### Upgrade notes

- **A workflow whose guard or action has a priority that is not a whole
  number from 0 to 32767 is refused at its next save that sends the
  definition, or at its publish**
  ([#1167](https://github.com/sujanto-gaws/kelir/issues/1167), JWSS R-30;
  [#1197](https://github.com/sujanto-gaws/kelir/issues/1197)).
  A published definition keeps running as it is. **A save that does not send
  the definition is not refused**: a new revision made with an empty body
  copies the stored definition as it is, and an edit of the name alone leaves
  it alone. Such a draft is refused when it is published, so nothing out of
  range becomes active. Before upgrading, find any with, against the
  database:

  ```sql
  SELECT DISTINCT d.tenant_id, d.workflow_key, d.version, d.status
    FROM workflow_definitions d,
         jsonb_array_elements(coalesce(d.definition_json -> 'transitions', '[]')) t,
         jsonb_array_elements(coalesce(t -> 'guards', '[]') || coalesce(t -> 'actions', '[]')) h
   WHERE d.deleted_at IS NULL
     AND h ? 'priority'
     AND (jsonb_typeof(h -> 'priority') <> 'number'
          OR (h ->> 'priority')::numeric NOT BETWEEN 0 AND 32767
          OR (h ->> 'priority')::numeric <> trunc((h ->> 'priority')::numeric));
  ```

  It lists a priority below 0, above 32767, with a fraction such as `1.5`, or
  that is not a number. Change each into the range before its next edit.
- **Copy the shipped `Caddyfile`, and recreate Caddy**
  ([#883](https://github.com/sujanto-gaws/kelir/issues/883)). The compose
  file mounts it from the app directory, and the image does not carry it.
  Until it is copied, `GET /deployment` answers the single-page app's
  `index.html`, the login form of a multi-tenant deployment shows no tenant
  field until a refused attempt, and the new `deploy.sh` stops after the
  stack is up with *the host's Caddyfile predates #883*. On the
  staging-shape host, from the release's `deploy/staging/`, after carrying
  over any edits to `/opt/kelir/Caddyfile` as `[1.0.0]`'s note says
  ([#1079](https://github.com/sujanto-gaws/kelir/issues/1079)):

  ```bash
  cp docker-compose.staging.yml Caddyfile .env.staging.example deploy.sh /opt/kelir/
  cd /opt/kelir && ./deploy.sh <version>
  # deploying the version already running: compose keeps the Caddy container, so recreate it
  KELIR_VERSION=<version> docker compose -f docker-compose.staging.yml up -d --force-recreate --no-deps caddy
  curl -i <site>/deployment    # Content-Type: application/json, {"multiTenant":…}
  ```

  On any other host, copy the release's `Caddyfile` wherever its Caddy reads
  it, and recreate Caddy.
- **Re-run the provisioner to rewrite the backup timer**
  ([#1037](https://github.com/sujanto-gaws/kelir/issues/1037)). A host
  provisioned before this release keeps `RandomizedDelaySec=15m` until then,
  and its worst-case gap between two backups stays 24 h 15 min. From the
  release's `deploy/staging/`, as Installation guide §6.1 says:

  ```bash
  sudo KELIR_APP_DIR=/opt/kelir ./provision-ubuntu-24.sh
  systemctl cat kelir-backup.timer          # RandomizedDelaySec=0
  systemctl list-timers kelir-backup        # next at 02:30:00, host time
  ```

  The provisioner's `systemctl daemon-reload` is enough: the running timer
  adopts the new delay with no `systemctl restart kelir-backup.timer`,
  measured on 2026-12-11 under systemd 255, the version Ubuntu 24.04 ships.
- **Only the system tenant's administrator may manage service accounts**
  ([#1143](https://github.com/sujanto-gaws/kelir/issues/1143)).
  `0058_service_account_permissions.sql` grants the six
  `identity:service-account:*` permissions to the system tenant's
  `ROLE-ADMIN`. No other tenant gets them, whether it was created before the
  upgrade or after it: grant them to a role there by hand if it should have
  API tokens.
- **Before a rollback to `1.0.0`, disable the service accounts**
  ([#1143](https://github.com/sujanto-gaws/kelir/issues/1143)). The migrations
  only add, so `1.0.0` runs on the new schema. It refuses every API token with
  401, so pipelines stop, and refuses a service account's sign-in. But it
  knows nothing of the kind: it lists a service account as an ordinary user,
  may offer it tasks and notify it, and lets an administrator give it an
  address and reset its password. An account set `INACTIVE` first is kept out
  of most of that. **Two things `1.0.0` did then outlast the upgrade back**
  ([#1195](https://github.com/sujanto-gaws/kelir/issues/1195);
  the first was run at the release rehearsal, the second read in the code).
  An access token `1.0.0` issued to a service
  account that signed in there works for up to 15 minutes after upgrading
  again, with the permissions of the account's roles and no token's scope. And
  a task `1.0.0` assigned to a service account by name can be decided with
  that account's API token. Before upgrading again, reassign such tasks, and
  wait 15 minutes after the last sign-in `1.0.0` gave one. A tenant created while rolled back has the six permissions
  on its `ROLE-ADMIN`, since `1.0.0` does not withhold them; revoke them after
  upgrading again.
- **A tenant created before the upgrade, other than the system tenant, does
  not hold `rad:form:deprecate`**
  ([#1139](https://github.com/sujanto-gaws/kelir/issues/1139)).
  `0055_rad_form_deprecate_permission.sql` grants it to the system tenant's
  `ROLE-ADMIN`, as `0051` granted its code, and a tenant created after the
  upgrade gets it on its `ROLE-ADMIN`. Grant it to an earlier tenant's
  administrator role, and to any role that should deprecate form revisions.
  `0054` replaces one `CHECK` on `rad_forms` with two that admit every row it
  admitted, and `0055` adds one permission and its grant, so the previous
  image runs against the schema they leave (release process §6). It does not
  hold the creation refusal: after a rollback, a type bound to a deprecated
  revision takes new documents again until it is bound to a published one.

- **A new document type's code, and a new or changed category, must be a
  code** ([#1153](https://github.com/sujanto-gaws/kelir/issues/1153)). An
  integration that creates types with a hyphen, a space or more than 60
  characters in `typeCode`, or writes a `category` such as `Procurement`, now
  gets a 422: see *Changed*. Types already stored need no change. To list the
  ones holding a value that could not be written today
  ([#1197](https://github.com/sujanto-gaws/kelir/issues/1197)):

  ```sql
  SELECT tenant_id, type_code, category FROM document_types
  WHERE deleted_at IS NULL
    AND (translate(type_code, 'abcdefghijklmnopqrstuvwxyz', 'ABCDEFGHIJKLMNOPQRSTUVWXYZ')
           COLLATE "C" !~ '^[A-Z][A-Z0-9_]*$'
         OR length(type_code) > 60
         OR (btrim(category, E' \t\n\r') <> ''
             AND btrim(category, E' \t\n\r') COLLATE "C" !~ '^[A-Z][A-Z0-9_]*$'));
  ```

  The code is upper-cased in ASCII only, as the API does it, so a letter
  outside ASCII is listed whatever the database's locale makes of it. A
  category is trimmed first and an empty one is not listed, as the API takes
  both. Two differences remain, and each lists a value the API would accept:
  a category that is only invisible characters, or padded with whitespace
  other than spaces, tabs and line ends; and a stored `type_code` with
  whitespace at an edge, which a create trims before it checks
  ([#1228](https://github.com/sujanto-gaws/kelir/issues/1228), verification
  record 31).

### Added

- **An API stability policy for `/api/v1`**
  ([#1144](https://github.com/sujanto-gaws/kelir/issues/1144), FR-API-010, **D-162** B).
  [`docs/standards/07. API Stability Policy.md`](docs/standards/07.%20API%20Stability%20Policy.md)
  says what any release may add without notice, what is breaking, and what
  of the error envelope is promised: its shape and its `code` values, never
  its `message` text. **A deprecated route or field stays at least six
  months and at least two minor releases after the release announcing it,
  whichever ends later**, announced under *Deprecated* here and by the
  OpenAPI `deprecated` flag. A breaking change ships as `/api/v2` beside
  `/api/v1` in a major release. Form and workflow definitions follow their
  specification's own version, and a change that would refuse a definition
  the API accepted waits out the same window. A breaking change that closes
  a vulnerability may ship without it. **It applies from this release**;
  nothing before it is judged by it. Release process §3 now cuts a minor
  release at a named milestone, this one when K1–K7 have merged, and the
  fixes merged since `1.0.0` ship in it.

- **PMS 1.1.0: a plugin package may be configuration-only**
  ([#1141](https://github.com/sujanto-gaws/kelir/issues/1141), K7,
  [ADR-0055](docs/architectures/adr/0055.%20A%20Plugin%20Package%20May%20Be%20Configuration-Only,%20Listing%20Its%20Definitions%20by%20Kind%20and%20Key.md)).
  A manifest lists the forms, workflows, document types, lists and menus it
  ships in `definitions`, by kind and key, and each key's file is named by
  rule, `document-types/purchase_request.json` for `PURCHASE_REQUEST`. A
  manifest that lists at least one key may omit `entrypoints`.
  - **`externals`** names definitions a package uses and does not own, by
    kind and key, with the owning plugin when it is a dependency.
  - **`checksum` is required of a built package**, not of a working copy. It
    is a SHA-256 over a sorted listing of each file's SHA-256, the manifest's
    line hashing its RFC 8785 form without `checksum` and `signature`, so it
    now covers the manifest. The signature is minisign Ed25519 over it, its
    trusted comment naming the plugin and version.
  - **A reader refuses a newer minor** under S1, and S13–S16 are new install
    rules.
  Every 1.0.0 manifest is valid under 1.1.0. No Kelir code reads PMS yet, so
  nothing Kelir accepts or refuses changes; `plugin_versions.manifest_json`
  stores a manifest verbatim, as before.

- **`@kelir/builders`, the builders and the form renderer as a package of
  their own** ([#1142](https://github.com/sujanto-gaws/kelir/issues/1142), K4,
  [ADR-0056](docs/architectures/adr/0056.%20The%20Builders%20and%20the%20Form%20Renderer%20Are%20an%20npm%20Workspace%20Package%20Inside%20kelir-frontend,%20Shipped%20as%20Source%20with%20the%20UI%20Primitives.md)).
  `kelir-frontend/package.json` now roots an npm workspace, and its member
  `kelir-frontend/packages/builders/` holds the form, logic and workflow
  builders, the JFSS renderer, the shadcn-vue primitives with `cn`,
  `ConfirmDialog` and the colour tokens (`theme.css`), and the types they
  share: JFSS, the JWSS definition, `ValidationDetail`, `Page` and
  `DocumentStatus`. It ships as TypeScript and Vue source through its
  `exports` map, with no build step, and the application imports it by name.
  The page shells, `SearchSelect` and `placeVerdict` stay in the application.
  - **The host.** The package imports no API client, store or router. A lookup
    field's options come from a host object the page provides;
    `src/api/buildersHost.ts` builds Kelir's, and `FormRenderPage`,
    `FormBuilderPage` and `DocumentWorkspace` provide it.
  - **Focus by JSON Pointer.** Every rendered field, form canvas node,
    workflow state card and transition row registers its RFC 6901 pointer, and
    `JfssForm`, the form builder and the workflow builder each offer
    `focusPointer`, which opens a tab or a closed state and focuses the element
    or its nearest registered ancestor. Kelir's API keeps its dotted paths.
  - **The boundary.** `packages/builders/src/boundary.spec.ts` refuses any
    file in the package, specs included, that imports `@/` or reaches into
    `kelir-frontend/src`, and the package's `tsconfig.json` has no `paths`.
  - **`check:bundle`'s check 2b**: only the chunk split at
    `@kelir/builders/workflow-graph` may carry Vue Flow or dagre, which
    catches a re-export of the graph from another subpath that the earlier
    checks passed.
  - **The smoke consumer**, `kelir-frontend/smoke/builders/`, run by
    `npm run smoke:builders` in CI's frontend job, packs the package, installs
    the tarball, and type-checks and builds a page that imports every subpath
    by name with no alias; `./testing` is type-checked and not built.
  **Kelir Studio packs it from a Kelir checkout.** It is `private`, never
  published, carries the platform version, bumped with the other two (release
  process §1), and declares its ten runtime libraries as peer dependencies at
  exactly `kelir-frontend`'s ranges, with `ajv` an optional one for
  `./testing`: a consumer that imports that subpath at all must install
  `ajv`, the keyboard helper included
  ([#1198](https://github.com/sujanto-gaws/kelir/issues/1198)).
  Kelir makes no stability promise for its
  API. The image context, the one lock and CI's cache path are unchanged; the
  Dockerfile copies the package's manifest before `npm ci`.

- **The schema crate compiles DTDS's meta-schema on its own**
  ([#1154](https://github.com/sujanto-gaws/kelir/issues/1154)). The LHCS
  meta-schema is extracted to `docs/schema/lhcs-meta-v1.0.0.json`, unchanged
  (LHCS R-6), with a copy in `kelir-schema`, and
  `kelir_schema::document_type::validator()` compiles DTDS's with it
  registered, so Kelir Studio no longer has to supply LHCS's for DTDS's
  `hooks`. Kelir's server never runs either, so nothing it accepts or
  refuses changes. JWSS kept its own, looser hook registration entry until
  [#1167](https://github.com/sujanto-gaws/kelir/issues/1167), above.
- **A pipeline can call the API without a password: service accounts and API
  tokens** (FR-AUTH-009, Kelir Studio's K2,
  [#1143](https://github.com/sujanto-gaws/kelir/issues/1143), ADR-0054). An
  administrator creates a service account under
  `/api/v1/identity/service-accounts`, gives it roles, and issues it tokens.
  The account cannot sign in, is not listed among users, is offered no
  tasks and sent no notifications, and what it does is recorded under its name.
  - **A token is shown once, always expires and can be revoked.** It lives at
    most 90 days, or what `KELIR_API_TOKEN_MAX_LIFE_DAYS` says, from 1 to 365.
  - **It does what its scope and its account's roles both grant**, read at
    every request. Revoking it, disabling or deleting the account, suspending
    the tenant or removing a role takes effect at the next one.
  - **A scope holds only what the account and the issuer both hold**, and
    never `identity:service-account:*`.
  - **Ten refused tokens in a minute** block API tokens from that address for
    15 minutes, 429, and nobody's sign-in. **A refused token need not be a
    real one**: any credential starting `kelir_sat_` counts, so ten made-up
    ones block every pipeline at that address
    ([#1195](https://github.com/sujanto-gaws/kelir/issues/1195)).
    Behind a reverse proxy, set `KELIR_TRUSTED_PROXY_HOPS` (Installation
    guide §7.1), or every client is one address. The minute is a fixed
    window, so up to 18 refusals across two of them pass.
  - Every route that takes an access token takes an API token, except
    `POST /auth/change-password`, `POST /identity/delegations` and
    `POST /identity/users/{id}/password`, which answer a service account 403.
    The third is so that a token scoped `identity:user:update` cannot set an
    administrator's password and sign in as them
    ([#1194](https://github.com/sujanto-gaws/kelir/issues/1194)). **That
    permission still reaches a person's account**: a token holding it can
    change a person's email address, and their reset link then goes there.
    **Either user permission is an administrator's** (verification record
    31, [#1222](https://github.com/sujanto-gaws/kelir/issues/1222)): a token
    scoped `identity:user:create` alone can create a person holding any
    role, and one scoped `identity:user:update` alone can give any person
    any role and set their status. No token is refused `roleIds` in this
    release; that refusal is for a later one, by the product owner's ruling
    of 2026-12-24. Grant both narrowly (User Manual §11.7).
  - A document a service account submits into a step assigned to the
    document's *owner* is refused, since it can be given no task.
  - There is no screen for it yet. See the User Manual §11.7, and the upgrade
    notes on who may use it and on rollback.
- **A form or workflow definition write can be checked without storing it**
  ([#1140](https://github.com/sujanto-gaws/kelir/issues/1140), K5,
  FR-API-009). `?dryRun=true` on `POST /api/v1/rad/forms`,
  `PUT /api/v1/rad/forms/{id}`, `POST /api/v1/rad/forms/{id}/revisions` and
  the same three under `/api/v1/workflow/definitions` runs the write's own
  save path in a transaction that is rolled back. A save the write would
  refuse answers the write's own refusal, status and `error.details` alike.
  A save it would make answers 200 `{valid: true, publishable,
  publishDetails}`: `publishDetails` is what the publish route's 422 would
  carry for the revision as saved, empty when `publishable` is true (the
  product owner's ruling, 2026-12-17). It needs the write's permission, and
  another tenant's id is 404. Nothing is stored, audited, projected or
  numbered, and the revision counter does not move. `dryRun` absent or
  `false` is the write as before; any other value is 422 `INVALID_TYPE` at
  `dryRun`. The flag and the `DryRunReport` answer are in the OpenAPI
  document on all six operations.
  - **A flag that would be ignored is refused, where the key reads as
    `dryRun`**
    ([#1196](https://github.com/sujanto-gaws/kelir/issues/1196)).
    A `POST`, `PUT`, `PATCH` or `DELETE` under `/api/v1` answers 422
    `NOT_ALLOWED`, naming the key as decoded, when the query carries `dryRun`
    on a route that does not take it (a publish, a delete, any other module's
    write) or a key that reads as it: `dryRun` in any case, with or without
    `_` and `-` (`dryrun`, `DryRun`, `dry_run`, `dry-run`). Nothing is done.
    The refusal comes before authentication and routing. A client that sent
    such a key by habit on other writes must drop it. **It is not a promise
    that a caller who meant only to check never writes**
    ([#1223](https://github.com/sujanto-gaws/kelir/issues/1223),
    [#1224](https://github.com/sujanto-gaws/kelir/issues/1224), verification
    record 31): any other key (`dry.run`, `dry run`, `validateOnly`,
    `isDryRun`), a key written after a `;`, and a header such as `X-Dry-Run`
    are not read as the flag, and the write is real. `POST /api/v1/`
    itself, with nothing after the slash, answers its empty 404 whatever its
    query.

- **A published form revision can be deprecated**
  ([#1139](https://github.com/sujanto-gaws/kelir/issues/1139), K3,
  FR-RAD-014). `POST /api/v1/rad/forms/{id}/deprecate` moves a `PUBLISHED`
  revision to `DEPRECATED`, keeping its definition and who published it and
  when. It answers 409 `CONFLICT` on a draft or a revision already
  deprecated, and 404 on one that is not the caller's tenant's, and nothing
  moves a revision back. It needs the new permission `rad:form:deprecate`,
  which migration `0055` seeds and grants to the system tenant's
  administrator (see *Upgrade notes*). **Documents already created against
  the revision keep it.** **A document type still bound to it stops taking
  new documents**: creating one is refused with 422 `NOT_PUBLISHED` at
  `documentTypeId`, as a type bound to a deprecated workflow is refused at
  submit, until the type is bound to a published revision (the product
  owner's ruling, 2026-12-16). Filling the form in on its own and binding it
  to a type were refused for any revision not published, and still are. It
  stays listed under `?status=DEPRECATED`, and a revision can still be made
  from it. Each deprecation writes a `RadForm.Deprecated` audit record, and
  no outbox event. Migration `0054` lets a deprecated revision keep its
  `published_at`, which `0014`'s check forbade. There is no button for it
  yet.

- **`kelir-schema`, the tenant-free validators as a crate of their own**
  ([#1138](https://github.com/sujanto-gaws/kelir/issues/1138), K1,
  [ADR-0053](docs/architectures/adr/0053.%20The%20Schema%20Crate%20Is%20a%20Workspace%20Member%20Inside%20kelir-backend%20and%20Carries%20Kelir's%20Release%20Version.md)).
  `kelir-backend/Cargo.toml` now roots a Cargo workspace, and its member
  `kelir-backend/kelir-schema/` holds every rule that needs no tenant: the
  JFSS rule engine, registries and validator, the JWSS validator with its
  graph and task types, the hook registration check with the core-handler
  catalogue's names and kinds, and the JFSS, JWSS and DTDS meta-schema
  copies. The handler bodies, the lookup queries and every read of tenant
  state stay in the server, which re-exports the crate's paths. **The crate
  never depends on `axum`, `sqlx`, `tokio`, `tower` or `tower-http`**:
  `kelir-schema/tests/boundary.rs` reads its resolved graph. It declares
  `rust-version = "1.89"`, the release image's compiler, and CI's new
  `kelir-schema (Rust 1.89.0)` job builds and tests it at that toolchain;
  it is not a required check.
  **Kelir Studio consumes it as a Cargo git dependency pinned to a Kelir
  release tag**; the crate has no version of its own and carries the
  platform's, inherited from `[workspace.package]` (release process §1), and
  Kelir makes no stability promise for its Rust API. It is not published to
  a registry. The image context, `Cargo.lock`, `.sqlx` and the API are
  unchanged. `cargo clippy`, `check` and `test` in
  CI now run with `--workspace`. ADR-0004 is superseded in part: the
  monolith and the flat `modules/` layout stand. The DTDS meta-schema is
  extracted to `docs/schema/dtds-meta-v1.0.0.json`, and DTDS R-4 corrects its
  `numbering.template` pattern, which refused the specification's own
  `PR-{year}-{sequence}` and accepted `{sequence}` twice; Kelir's server
  never ran it, so nothing it accepts or refuses changes.

### Changed

- **JWSS's `guards` and `actions` entries are judged by LHCS's Hook
  Registration Entry** ([#1167](https://github.com/sujanto-gaws/kelir/issues/1167),
  JWSS R-30). JWSS's meta-schema references LHCS's `hookRegistrationEntry`
  instead of its own looser copy, so a priority outside 0–32767, a hook name
  outside `before_*`/`after_*` or a malformed handler is an
  `INVALID_DEFINITION` at save. Until now nothing refused an out-of-range
  priority, and the engine wrapped one past 32 bits. `kelir-schema` gains
  `hook::compile_with_lhcs`, which compiles JWSS's and DTDS's meta-schemas with
  LHCS's registered.
- **CI builds `kelir-schema` as Kelir Studio resolves it**
  ([#1157](https://github.com/sujanto-gaws/kelir/issues/1157)). The
  `kelir-schema (Rust 1.89.0)` job also runs
  `scripts/check-schema-fresh-resolution.sh`, which builds the crate from a
  scratch consumer with no lock and every dependency at its newest release, so
  a release that needs a compiler newer than 1.89 fails Kelir's CI before it
  breaks the studio's build. It reads crates.io when it runs and is not a
  required check.
- **`kelir-schema`'s documentation builds without warnings**
  ([#1155](https://github.com/sujanto-gaws/kelir/issues/1155)).
  `cargo doc -p kelir-schema` reported 29 broken or private intra-doc links;
  each now names its item in plain code, or links to `TaskType`'s variants.
  CI's `kelir-schema (Rust 1.89.0)` job now documents the crate with
  `RUSTDOCFLAGS=-D warnings`, so a new one fails it.
- **The SRS names four Kelir Studio prerequisites** (SRS v0.11, decision **D-164**). All `Should`: FR-AUTH-009, an expiring, revocable
  API credential for a non-interactive client, limited to a subset of permissions (K2, [#1143](https://github.com/sujanto-gaws/kelir/issues/1143)); FR-RAD-014, deprecating
  a published form definition revision (K3, [#1139](https://github.com/sujanto-gaws/kelir/issues/1139)); FR-API-009, asking whether a form or workflow definition write
  would be accepted without storing it (K5, [#1140](https://github.com/sujanto-gaws/kelir/issues/1140)); and FR-API-010, a published stability policy for `/api/v1` (K6, [#1144](https://github.com/sujanto-gaws/kelir/issues/1144)).
  NFR-SEC-002 is unchanged. SRS v0.11, 171 FRs; MVP scope is unchanged. Decision **D-164**. All four are built in this
  release, under *Added*.

- **The document-type API and DTDS agree on a type's code, category, name
  and priorities** ([#1153](https://github.com/sujanto-gaws/kelir/issues/1153),
  DTDS R-5). Creating a type refuses a `typeCode` that, trimmed and
  upper-cased, is outside `^[A-Z][A-Z0-9_]*$` or over 60 characters, where
  any text of up to 64 was stored. Creating one, or changing its category,
  refuses a `category` outside the same pattern; a category is not
  upper-cased first. Both answer 422, `INVALID_FORMAT` or `TOO_LONG`, and the
  document type dialog shows the category's under its field. A type stored
  before keeps its code and category, and an update that sends the stored
  category back is accepted. DTDS gains the API's limits: 200 characters for
  `name`, 64 for `category`, and unique workflow priorities (its rule S11).
  Two differences stand, noted in DTDS: the default priority, and the record
  types a type may govern. Nothing is migrated.

- **DTDS §1 says Kelir's API does not carry the DTDS aggregate** (DTDS R-6,
  [#1183](https://github.com/sujanto-gaws/kelir/issues/1183)). The specification
  said `POST /document-types` carries the DTDS document; the route takes
  Kelir's own request shape, and Kelir has no DTDS import or export. A note
  says so in place, and Database Schema §6.2 is restated with it. No shape,
  meta-schema or behaviour changes.

- **PMS 1.1.0 closes seven of its open points** (PMS R-1, §2.1, S14 and S15,
  [#1182](https://github.com/sujanto-gaws/kelir/issues/1182)), on Kelir Studio's
  proposed answers, two of them corrected. A built configuration-only package
  holds the manifest and its listed definition files and nothing else; a path
  is not Unicode-normalised; a `plugin.json` with a duplicate member name or a
  byte-order mark is refused; `signature` is RFC 4648 §4 base64 with no
  whitespace; the trusted comment is exact. The corrections: minisign signs
  prehashed and a legacy signature is refused, and S14 folds case where S15
  does not. With these, a built configuration-only package may be signed for
  real. Eight points are open, two of them a code plugin's files. The version
  stays 1.1.0 and the meta-schema is unchanged; no Kelir code reads PMS, so
  nothing Kelir accepts or refuses changes.

- **PMS 1.1.0 closes six more of its open points** (PMS R-2, §2.1, S5, S6 and
  S13), by the product owner's rulings of 2026-12-20. A configuration-only
  manifest declares no `events` entry and no `assets`. A key in `definitions`
  that names a file Windows reserves (`con`, `nul`, `com1` and the like), or
  ends in a dot, is refused. A `plugin.json` holding a negative zero, a whole
  number above 2^53 − 1, or a number whose RFC 8785 serialization does not
  denote the value written, is refused, and so is a manifest with `signature`
  and no `checksum`. The checksum and signature methods apply to a package
  whose manifest declares 1.0.x, and S13 to S16 do not. Architecture 04 is restated to match. Three
  points stay open, two of them a code plugin's files and paths. The version
  stays 1.1.0 and the meta-schema is unchanged; no Kelir code reads PMS, so
  nothing Kelir accepts or refuses changes.

- **PMS 1.1.0 closes its last three open points**, all on code plugins (PMS
  R-3, §2.1, S5 and S6), by the product owner's rulings of 2026-12-21. Every
  regular file in a code plugin's built package is in the checksum listing,
  and a package holding a symlink is refused. A path in a built package is
  segments of ASCII letters, digits, `.`, `_` and `-` joined by `/`, and two
  paths that differ only in letter case are refused. An `events` entry
  requires a `backend` entrypoint, in a manifest that declares 1.0.x as well.
  No point of 1.1.0 is open. The version
  stays 1.1.0 and the meta-schema is unchanged; no Kelir code reads PMS, so
  nothing Kelir accepts or refuses changes.

### Fixed

- **A `regex` rule's `flags` holds only `i`, `m` and `s`, each at most once**
  ([#944](https://github.com/sujanto-gaws/kelir/issues/944)). Any other
  string was stored: submit honoured `i`, `m` and `s` and dropped the rest,
  and the browser threw on an unknown or repeated letter, failing every
  value, or read `u`, `v` and `y` as changing the match. A form definition
  whose `flags` holds any other character, `g` and `d` included, or a letter
  twice, is now refused at create, update and publish with a 422,
  `RULE_PARAM_INVALID` at `…rules.M.params.flags`, the shape a non-string
  `flags` already had, and its pattern is not also judged. An absent `flags`
  and `""` still store. A published revision is not re-checked and submit is
  unchanged; the remedy is a new revision. Nothing is migrated (Validation
  Rule Registry 1.9.0, JFSS erratum E-9).

- **A write that committed answers what it wrote and audits it, though its
  read back fails** ([#794](https://github.com/sujanto-gaws/kelir/issues/794),
  [#1061](https://github.com/sujanto-gaws/kelir/issues/1061), in part).
  Setting a numbering rule, adding a comment or a reference, uploading an
  attachment, creating a document type, tenant, facility, department or list,
  opening a delegation window, and claiming, handing over or reassigning a
  task each committed and then read its row back on the pool, for the answer
  and the audit row. A clear landing between the two (for a numbering rule),
  or any fault on that read, answered 500 for a change that had committed,
  and wrote no audit row, or for a tenant wrote one and still answered 500.
  Each now reads back inside its transaction, before the commit; opening a
  delegation window, whose insert committed on its own, is now one
  transaction. Shapes, statuses, refusals and audit events are unchanged.
  Submitting a document and creating one were left as they were by this
  change; the next entry moves them too, and closes #1061.

- **Nothing that can fail stands between a commit and its audit row, and
  five deletes record what they deleted**
  ([#1061](https://github.com/sujanto-gaws/kelir/issues/1061),
  [#1006](https://github.com/sujanto-gaws/kelir/issues/1006)).
  - **A read back.** Creating or submitting a document, creating a workflow
    or a revision of one, registering, editing, deactivating or activating
    an external system, creating or editing an endpoint, creating a
    credential, creating a form or a revision of one, creating a menu, and
    submitting a form each read its row back on the pool after the commit.
    A fault on that read answered 500 for a change that had committed, and
    wrote no audit row; a submit also lost the governed raise's row.
    Creating a party wrote its audit row and then answered 500 when the
    read for its answer failed. Each now reads back in its transaction,
    before the commit.
  - **A second statement, which now rolls the change back** (the product
    owner, 2026-12-12). Deactivating a user by an edit or by a delete,
    suspending or deleting a tenant, and deleting a party each ran its
    revoke of refresh tokens, or its history row, after the commit or as a
    second autocommit. A failure there left the change stored, the sessions
    renewable or the history short, answered 500, and wrote no audit row.
    It is now part of the change's transaction, so the same failure stores
    nothing: the user stays active, the tenant live, the party undeleted.
  - **A sign-in whose failure-count reset fails now signs in**, audited,
    and logs the failure at `warn`. It answered 500 for a session already
    stored. The reset stays after the commit, because inside it two
    sign-ins of one user would deadlock.
  - **Deletes record the row** (#1006). `User.Deactivated`,
    `Tenant.Deleted`, `Party.Deleted`, `Facility.Deleted` and
    `DocumentTypeNumberingRule.Cleared` now carry an `old_value`: the row as
    it stood before the delete, read in the delete's transaction, with the
    fields its edit audits and the identifiers its create records. A rule's
    clear now runs in one transaction and locks the rule before it reads it.
    The bootstrap administrator's `User.Created` carries its `new_value`, as
    every other user's does.

  Shapes, statuses, refusals and event types are unchanged. A test now
  refuses a `?` between a commit and its audit call in the source.

- **Four audit rows record what was stored, and six edits read their
  "before" under the lock they write under**
  ([#1060](https://github.com/sujanto-gaws/kelir/issues/1060),
  [#1132](https://github.com/sujanto-gaws/kelir/issues/1132), FR-AUD-002,
  NFR-AUD-001).
  - **A definition edit that keeps its length is a change.**
    `RadForm.Updated` and `Workflow.Updated` recorded a marker of the
    definition, its length and counts, so a label typo, a threshold moved
    from `1000` to `5000` or a role code moved from `FIN` to `OPS` was
    audited as `{}` and `{}`. The marker now carries `digest`, the SHA-256 of
    the stored definition's text, which says *whether* it changed and not
    *what*. A definition is now stored as that canonical text, so a number
    sent as `200.0` is stored, and read back, as `200`; one saved earlier
    matches its digest after its next save.
  - **A decision reports where the instance ended.** An approval into a
    service state whose `AUTO` step ended the process was audited by
    `Workflow.TaskCompleted` with the service state as `instanceState` and a
    null `outcome`. Both are now what the instance holds after its automatic
    steps; `transition.to` is still the edge the decision took. **The
    decision's answer changes meaning with it** (the product owner,
    2026-12-13): `currentState` of `POST /workflow/tasks/{id}/decision`,
    and the `to` of the document timeline's `Workflow.Decided` entry, are
    now where the instance ended rather than the target of the chosen
    transition. Their shape is unchanged, and a decision with no automatic
    step answers as before.
  - **An administrator's unlock is audited.** `User.Updated` had no
    `lockedUntil`, so setting a locked-out user `ACTIVE`, which clears the
    lockout, was audited with equal halves. `User.Created` and
    `User.Updated` now carry `lockedUntil`, the stored value.
  - **A refused governed change records the status it put back.**
    `Party.ChangeRejected`, `Party.ChangeWithdrawn`,
    `Facility.ChangeRejected` and `Facility.ChangeWithdrawn` carried no
    values, though the settle moved `recordStatusId` from
    `PENDING_APPROVAL` back to where the change parked it from. They now
    carry that move. A refusal of a record that was moved meanwhile writes
    nothing to it, and still carries no values.
  - **The "before" is read under the row's lock** (#1132). Editing,
    deactivating or activating an external system, editing an endpoint or a
    credential, and setting a numbering rule read the row their audit's
    `old_value` comes from on the pool, before the transaction that wrote
    the change. A write committing between the two left `old_value` naming
    a value the row no longer held. Each now locks the row and reads it in
    its transaction. A numbering rule's set locks the document type first,
    so a first set, which has no rule to lock, is waited on by a second,
    and the second is audited as replacing it.

  Event types, actions, statuses and refusals are unchanged. Rows written
  before this change keep their old values.

- **`GET /deployment` reaches the backend through the shipped Caddyfile**
  ([#883](https://github.com/sujanto-gaws/kelir/issues/883), FR-IDM-009).
  The `@backend` matcher named `/api/*`, `/health`, `/health/*` and
  `/version`, so `/deployment` fell to the single-page app and answered
  `200 text/html` with `index.html`. The login form read no `multiTenant`
  from it, and a multi-tenant deployment's form showed no tenant field until
  a refused attempt. The matcher now names `/deployment` as an exact path,
  and `/version.json`, the client routes and #771's caching rules are
  unchanged. A test holds the matcher to every route the backend serves at
  its root, and `deploy.sh`'s smoke test now requires `/deployment` to
  answer JSON with a boolean `multiTenant`. The backend route is unchanged.
  The copy is an upgrade step, above.

- **The backup timer meets the 24-hour RPO**
  ([#1037](https://github.com/sujanto-gaws/kelir/issues/1037),
  NFR-AVA-004). The provisioner wrote `RandomizedDelaySec=15m`, so, read
  from the timer as the restore drill reads it, the worst-case gap between
  two backups was 87,300 s against 86,400 s. The timer now runs daily at
  02:30 with `RandomizedDelaySec=0`, a worst case of 86,400 s, and a test
  reads the provisioner's timer on every CI run. `AccuracySec` and a
  `Persistent=true` catch-up are not modelled in that reading (Installation
  guide §8). A provisioned host keeps the old timer until the provisioner is
  re-run, above.

- **A claimed task whose user or owner no longer resolves can be found**
  ([#893](https://github.com/sujanto-gaws/kelir/issues/893), FR-WF-004,
  FR-WF-017). Since [#762](https://github.com/sujanto-gaws/kelir/issues/762)
  the inbox hides a claimed task whose every decision edge fails to resolve,
  and when one of them names a user or the document's owner nothing listed
  it. Installation guide §9 now prints a query that does, across tenants:
  each such task, its holder and the unresolved edge, resolved as the inbox
  resolves it, with the rows that have a data remedy told from those that
  have none. A test runs it as printed. No route, no cancel (**D-141** E,
  ADR-0042), no migration and no API change.

- **No lock is built for a claim against a user or department delete**
  ([#909](https://github.com/sujanto-gaws/kelir/issues/909), FR-WF-004,
  **D-165** A). Documentation and tests only. **D-152** B accepted the race
  and left a lock for later. Reading it for that lock found the lock would
  change nothing: a user delete, a department delete and a creator moved out
  of their department count no open task whose decisions name what they
  remove, so each leaves a claimed task nobody can decide when it is made
  after the claim, with no race. The product owner decided that no lock is
  built. Tests now pin each of the three through the API, with the 422
  `ASSIGNMENT_UNRESOLVED` another holder's claim then gets. SDD §8.5.3 and
  Installation guide §9 say that no lock follows; the finders and the data
  repair there are unchanged. A role delete is still refused while an open
  task names the role (**D-89**).

- **A claim racing a user or department delete is documented and its answer
  pinned** ([#909](https://github.com/sujanto-gaws/kelir/issues/909),
  FR-WF-004, **D-152** B). Documentation and a test only. The claim's
  instance lock does not order it against a user or department delete, a
  creator moved out of their department, or a requested department set by SQL,
  so the two committing together can leave a claimed task nobody can decide.
  Installation guide §9 now says how it arises, that #893's finder lists the person kind and the Roles page the
  department kind, and that the repair is the data. A role delete cannot race
  this way, since **D-89** refuses it. A test pins that another holder's claim
  of such a task answers 422 `ASSIGNMENT_UNRESOLVED`, not 409. The race stays
  accepted, and no lock follows it (**D-165** A, the entry above). No
  behaviour changes.

- **Two backends starting together no longer fail one start at the serving
  role's revoke** ([#1085](https://github.com/sujanto-gaws/kelir/issues/1085)).
  Both revoked on one table's access list at once, and the loser failed with
  `tuple concurrently updated` and exited, coming back only on a restart
  policy: 2 of 12 cold starts on the `v1.0.0` images. The two revokes now run
  in one transaction under an advisory lock of their own, tried with a backoff
  until the 5-second acquire timeout, so starts revoke one at a time. A start
  that cannot take the lock in time exits naming it, for the restart policy
  to retry. Fixed by test, not re-measured on images. No migration and no new
  setting.

- **Four code comments no longer cite sections that do not exist**
  ([#857](https://github.com/sujanto-gaws/kelir/issues/857)). `main.rs` made
  startup migration safe only while deployments are single-instance and sent
  it to a release step at release process §5, which is *Hotfixes*. It now says
  every backend migrates serialised under sqlx's advisory lock, as two were
  measured to (Installation §10.2, SDD §13.5), and that ADR-0051 §6 is where
  moving migrations out of startup is revisited, undecided. `rate_limit.rs`
  cites Installation §10.1 *The sign-in limits*, and `client_address.rs` and
  `config.rs` cite `deploy/staging/docker-compose.staging.yml`, where only
  `caddy` publishes a port, in place of a deployment §4.1 that never existed.
  Comments only: no behaviour changes.

- **The audit walk's exemption for an integration test call no longer claims
  the caller is recorded** ([#1063](https://github.com/sujanto-gaws/kelir/issues/1063)).
  It said `integration_logs` records each call, its caller and its outcome;
  the table has no caller column. The text now reads that `integration_logs`
  records each call and its outcome, and the row records the product owner's
  re-ruling of 2026-12-09. **The caller is still not recorded**, as ruled: no
  migration, no new audit event, and the exemption itself is unchanged.

- **The workflow graph's timing test is skipped outside Chromium**
  ([#1033](https://github.com/sujanto-gaws/kelir/issues/1033), NFR-CMP-001).
  `build-a-workflow.spec.ts`'s ceiling test counts DOM nodes over CDP, which
  Firefox does not have, so under `KELIR_E2E_FIREFOX_ALL=1` it failed with
  `CDP session is only available in Chromium`. It now skips itself when
  `browserName` is not `chromium`, with a reason naming CDP and #1033. The key
  is the engine, so the `chrome` and `edge` projects still run it. Its limits
  stay a Chromium measurement (#772, #800), and its body is unchanged.

- **The two tampered-request browser tests pass in Firefox**
  ([#1031](https://github.com/sujanto-gaws/kelir/issues/1031), NFR-CMP-001).
  `a-form-is-submitted.spec.ts` and `build-a-nested-form-with-expressions.spec.ts`
  rewrite a request in flight with `route.fetch` and read the server's answer.
  `route.fetch` sends the browser's headers, Firefox advertises `zstd`, the
  release stack's Caddy answers with it, and Playwright cannot decode it, so
  both tests failed in Firefox with `SyntaxError … is not valid JSON`. Both
  now call `e2e/support/intercept.ts`'s `fetchRewritten`, which pins
  `Accept-Encoding: gzip` and changes nothing else. Caddy keeps `encode zstd
  gzip`, so what a browser receives is unchanged, and so are the tests'
  assertions and the bodies they send.

- **The notification centre and the task inbox fit a tablet with a long
  name in them** ([#1028](https://github.com/sujanto-gaws/kelir/issues/1028),
  NFR-USE-001). At 768 px a task-assigned notification whose task name is one
  unbroken 160-character token pushed the notification centre 826 px past the
  viewport with the sidebar open and 586 px with it closed; its title and body
  now break with `wrap-anywhere`, and nothing is cut off. My tasks scrolled
  sideways by 1293 px and 1053 px with the long-titled document in it: the
  table scrolled inside its own container as it should, and its hidden `Open`
  column header, absolutely placed with nothing positioned above it, escaped
  that container and widened the page. The header's text is now hidden inside
  a cell that holds it. `/documents` was already 0 px both ways, and has a
  check and no change. `e2e/tests/the-shell-and-a-document-fit-a-tablet.spec.ts`
  covers the three screens with the sidebar open and closed. What a
  notification says, and table behaviour, are unchanged.

- **`object_store` 0.14, `jsonwebtoken` 12 and `lettre` 0.11.26 close nine
  advisories** ([#835](https://github.com/sujanto-gaws/kelir/issues/835)).
  `quick-xml` moves to 0.41.0 (RUSTSEC-2026-0194, -0195), `jsonwebtoken` to
  12.0.0 (GHSA-h395-gr6q-cpjc), `lettre` to 0.11.26 (RUSTSEC-2026-0665 to
  -0669, among them SMTP command and header injection) and `quinn-udp` to
  0.5.16 (RUSTSEC-2026-0538). Tokens, stored objects and object keys are
  unchanged: a token issued before the upgrade still verifies, an object
  written before it reads back under the same `storage_reference`, and a
  missing object is still 404 *Attachment file not found* whether the store
  names the key or the bucket. `jsonwebtoken` uses its `rust_crypto` backend.
  `object_store` brings `reqwest` 0.13 beside the integration client's 0.12;
  `hyper` and `rustls` stay one copy each. `cargo audit` is clean with the four
  advisories under *Known limitations* ignored.

- **`axios` and `postcss-selector-parser` move past two advisories the
  release run's audit found** ([#836](https://github.com/sujanto-gaws/kelir/issues/836);
  2026-12-24, after the freeze, admitted by the product owner's ruling of
  that day). `axios` 1.21.1 to 1.22.0 closes GHSA-26pv-57r2-4g6r, rated
  moderate: with a base URL that is only a slash, a request path an attacker
  controls could send the request, and its bearer token, to another host.
  **`axios` is in the built bundle.** The shipped bundle's base URL is
  `/api/v1`, not a lone slash, so the advisory is judged not reachable; that
  was read from the configuration and not tested. `postcss-selector-parser` 7.1.6 to 7.1.8 closes
  GHSA-67xj-gfww-g738, a slow selector parse, and is a development
  dependency. A lock-only change: `proxy-from-env` and `cssesc`, which the
  two no longer ask for, leave the lock, and no declared range changes.
  `npm audit --omit=dev` reports nothing again, and `npm audit` the four
  under *Known limitations*. The audit of 2026-12-22 had not reported
  either.

- **`parse5` and `semver` move past two advisories published after the
  freeze** ([#836](https://github.com/sujanto-gaws/kelir/issues/836); found by
  the `v1.1.0` run's audit on 2026-12-22). `parse5` 8.0.1 to 8.1.1 closes
  GHSA-wp8c-jm64-5g84, a denial of service rated high, and `semver` 7.8.5 to
  7.8.6 closes GHSA-rfgr-cjwv-66j6, a regular-expression denial of service.
  Both are development dependencies: `parse5` is reached through `jsdom`, the
  unit tests' browser, and `semver` through four development packages,
  `eslint-plugin-vue`, `vue-eslint-parser`,
  `@typescript-eslint/typescript-estree` and `editorconfig`. **Neither
  reaches the built bundle**, and `npm audit --omit=dev` found nothing before
  or after. A lock-only change, with `entities` moving to 9.0.0 under
  `parse5`; no declared range changes. `npm audit` is back to the four under
  *Known limitations*.

- **`serde`, `serde_core` and `serde_derive` move off their yanked 1.0.229**
  ([#1200](https://github.com/sujanto-gaws/kelir/issues/1200), verification
  record 30). They are on every shipped path, and `cargo audit` warned that
  1.0.229 is yanked. A lock-only `cargo update -p serde -p serde_core -p
  serde_derive` takes each to 1.0.230; nothing else moves. It was a warning,
  not an advisory.

- **`pin-project-lite` moves off its yanked 0.2.17**
  ([#1066](https://github.com/sujanto-gaws/kelir/issues/1066)). It is on a
  shipped path, through `event-listener` to `sqlx-core`, and `cargo audit`
  warned that 0.2.17 is yanked. A lock-only `cargo update -p
  pin-project-lite` takes it to 0.2.19; nothing else moves. It was a warning,
  not an advisory.

- **The frontend builds with Vite 7, and ten of fourteen dev-only npm packages are no longer flagged**
  ([#836](https://github.com/sujanto-gaws/kelir/issues/836),
  [#1066](https://github.com/sujanto-gaws/kelir/issues/1066) with the entry above, the
  product owner's rulings of 2026-12-12). `vite` moves from 6.4.5 to 7.3.8
  and `@vitejs/plugin-vue` from 5.2.4 to 6.1.1, one copy of Vite each.
  `eslint` moves to 10.15.0 and `typescript-eslint` to 8.73.0, and in the
  lock alone `cross-spawn` to 7.1.2, `undici` to 8.14.1 and `minimatch` to
  11.0.12. That clears `cross-spawn`'s critical GHSA-ghv9-86vm-4v8m with
  GHSA-m6qr-m48x-3xhh and GHSA-w3gc-668g-rf8f, `undici`'s eight, and
  `minimatch`'s GHSA-g3hv-75wg-m249 and GHSA-c859-jr93-m5j4 on the copy
  `eslint` uses. **The production build's browser floor rises** to Vite 7's
  default, `baseline-widely-available`: Chrome and Edge 107, Firefox 104
  and Safari 16, from Chrome 87, Edge 88, Firefox 78 and Safari 14
  (NFR-CMP-001 names no versions). The bundle splits as before:
  `check:bundle` passes, and the first load is 98 kB gzipped. Read on
  2026-12-12 with npm 11.21.3 on Node 24.23.0,
  `npm audit --omit=dev --package-lock-only` finds none before and after,
  and the full audit finds 4 moderate, from 14. Node needs no change.

- **A form's computed-path refusal no longer claims a loop**
  ([#947](https://github.com/sujanto-gaws/kelir/issues/947)). The
  `EXPRESSION_PATH_COMPUTED` detail a publish gives for a computed `var`,
  `missing` or `missing_some` said the evaluation order takes no account of
  the read and a loop through it goes unseen. The same detail reaches a
  display's `calculate` and a layout's `conditional.logic`, which are no node
  of the graph, so that was false there. It now says only that a publish
  cannot see what the expression reads, and what to write instead, on every
  role, as `[1.0.0]` did for the whole-record message (#941). A client
  matching the old message must match the new one. The code, rule, path and
  order of the details are unchanged, and nothing is stored, so there is
  nothing to migrate.

- **A list column's `dataType`, `format` or `width` over 40 characters is a
  422, not a 500** ([#972](https://github.com/sujanto-gaws/kelir/issues/972)).
  Each is `VARCHAR(40)`, and none was checked, so `POST /api/v1/rad/lists` or
  `PUT /api/v1/rad/lists/{id}` with a 41-character value reached the database
  and answered 500. It is now 422 `VALIDATION_ERROR` at
  `columns.<i>.<field>`, `rule: "maxLength"`, `code: "TOO_LONG"`, every
  offender in one response, and on update the stored columns are left as they
  were. The count is in characters on the trimmed value, which is now what is
  stored. A blank value (whitespace, or a code point that shows nothing such
  as U+200B) is absent, as a menu's `icon` is (#797): it is not checked, is
  stored NULL and reads back `null`, where it read back as sent. A blank
  already stored is not rewritten until its list's columns are next replaced.

- **A workflow read no longer serves another tenant's definition**
  ([#918](https://github.com/sujanto-gaws/kelir/issues/918), FR-IDM-009).
  The inbox and the instance reads joined `workflow_definitions` on its id
  alone, so an instance pinned by a row written directly to another tenant's
  revision showed that revision's name, key and version. Both joins, and the
  inbox's instance and document joins, now compare the tenant: the inbox
  withholds such a task from its list and its count, and its `meta.total`,
  its claim and its decision agree with the list. Its detail answers 404
  `Task`; the instance and document workflow reads answer 404 `Workflow
  instance`, a claim answers that 404 and leaves the task unclaimed where it
  took it, and a reassign answers it where it answered 500. No row the API
  can write changes its answer.

- **A publish refuses a path past a variable that has no keys**
  ([#823](https://github.com/sujanto-gaws/kelir/issues/823), FR-WF-014).
  `variables.amount.deeper` over a `STRING`, `NUMBER`, `BOOLEAN` or `DATE`
  variable reads null on every document and was published unrefused. It is
  now refused with `CONDITION_PATH_NOT_BUILT` at the expression that reads it,
  naming the variable's `dataType` (JWSS §6.4, R-29). A path past a `JSON`
  variable's keys, and a declared key with no value, are still accepted;
  saving is unchanged, and a published revision is not re-checked.

- **The commit check no longer reads a session line quoted in a longer
  fence as the commit's own**
  ([#973](https://github.com/sujanto-gaws/kelir/issues/973)). CI tooling
  only. `scripts/check-commit-messages.sh` closed a fence on any fence line,
  so a four-backtick fence quoting a three-backtick block, a backtick fence
  quoting a tilde one, or a close with text after it left the quoted lines
  outside any fence, and a
  `Claude-Session:` line there passed for the commit's own. A fence now closes,
  as CommonMark has it, only on a line of its opener's character, at least as
  long, with nothing after it but spaces or tabs; it still opens on any fence
  line. No commit message on `main` changes verdict.

- **Two record gates read six more citation forms and eight more split
  labels** ([#1192](https://github.com/sujanto-gaws/kelir/issues/1192),
  [#1193](https://github.com/sujanto-gaws/kelir/issues/1193), verification
  record 30's findings 1 and 2). The release gate's rules 6, 13 and 14
  returned no citation for an angle-bracket path whose fragment or query
  holds `href=`, and for a destination with a backslash escape before `#`,
  `?` or `/`. The sprint-report gate's status rule 1 read *author-verified*
  where a renderer shows *author-unverified* or two words: across a block
  nested in a tight list item, across a `<br>`, an `<img>` or a Markdown
  image, across an element the reading drops, and where a `</span>` sits
  inside an attribute. Each form is pinned by a test with controls. No
  record or report on `main` had any of them. Release-gate controls, with no
  SRS requirement.

- **The API Stability Policy says what is built**
  ([#1199](https://github.com/sujanto-gaws/kelir/issues/1199), verification
  record 30's finding 8). Five statements went further than the code or the
  sister documents: §4.1's "the one exception" is three (§4.2, §5 and §1.2's
  two refusals), and Release Process §1 names the same three; §1.4 names the
  answers that come before an empty 404 or 405; §2.3 says a paged list adds
  `meta`, and three lists answer an array alone; Naming Convention §5 no
  longer says "without exception"; and two of the three follow-ups the policy
  names have issues, [#1205](https://github.com/sujanto-gaws/kelir/issues/1205) and
  [#1206](https://github.com/sujanto-gaws/kelir/issues/1206), both open at this
  release. The third, §6's mechanical check of the OpenAPI document, has no
  issue. Text only.

- **Rule 10 refuses a block-quoted follow-ups label with no list marker**
  ([#1064](https://github.com/sujanto-gaws/kelir/issues/1064)). Test tooling
  only. `releases_are_independently_verified.rs` still asked a quoted line for
  a list marker, so `> **Follow-ups filed:** one:` was no label at all, and a
  record with a clean label above it passed with an unfiled row under the
  quote. A quoted label is now one with or without a marker, and is
  unreadable, as #974 meant; an unquoted label with no marker is still no
  label. No release record on `main` changes verdict.

- **The status-report check no longer reads `author-verified` inside an HTML
  comment** ([#565](https://github.com/sujanto-gaws/kelir/issues/565)). Test
  tooling only. Rule 1 of `sprint_reports_are_verified.rs` matched the label
  in the raw Markdown, so a report with no verification record passed with
  the label where no reader sees it. Rules 1 and 3 now read the label as the
  report renders, over the whole report, as rule 4 has read Scope Status
  since #468: a label inside a comment, a hidden element, an image's alt text
  or a link's title is not said, and one in prose, a heading, a table cell, a
  code span or a fenced block is. No status report on `main` changes verdict,
  and a release record no longer carries this check by hand.

- **Rule 14 reads a verification record cited in angle brackets or an
  `href`** ([#623](https://github.com/sujanto-gaws/kelir/issues/623)). Test
  tooling only. `releases_are_independently_verified.rs` read a citation as a
  path with no space in it and nothing after `.md` but a bracket or a space,
  so `[x](<../verifications/NN. Name.md>)` and `<a href="…">`, both of which
  GitHub links, were no citation, and the
  reader of a record cited that way was not checked against the release's
  construction commits. Rules 6, 13 and 14 now read both, and a citation
  ending a CRLF line, as do rules 1, 2 and 7 for a release below `v0.5.0`.
  The *Independent pass* row reader, rules 1, 2 and 7's from `v0.5.0` on, is
  unchanged and still reads neither form. No release record changes
  verdict, at `main` or at any tag, and a release record no longer carries
  this check by hand. A link that spells part of its path with a character
  reference, such as `&#46;md`, is still not read.

- **A store read that ends short no longer scans clean**
  ([#846](https://github.com/sujanto-gaws/kelir/issues/846), FR-ATT-002).
  The scan worker sent `clamd` the final frame for whatever the store had
  sent, so a read that ended early with no error could be written `CLEAN`
  for bytes never scanned. It now counts what it sends against the size the
  store reported; a count short of it or past it sends no final frame, logs a
  warning naming the attachment, the size and the count, and leaves the row
  `PENDING` for the next pass. No API change.

- **A download whose file is missing from the store answers 404, not 500**
  ([#1039](https://github.com/sujanto-gaws/kelir/issues/1039), FR-ATT-002).
  This fixes the `v1.0.0` known limitation *An attachment whose object is
  missing answers 500, not 404*. A cleared attachment whose object is gone, as after a restore of the
  database without the store, now answers `NOT_FOUND` with *Attachment file
  not found*, distinct from an unknown attachment's *Attachment not found*,
  and records no download. A store that refuses, fails or hangs is still
  500 `INTERNAL`.

- **An attachment's text parts are checked before its file is stored**
  ([#845](https://github.com/sujanto-gaws/kelir/issues/845), FR-ATT-003,
  FR-ATT-006). `description` is at most 2,000 characters and `categoryId` at
  most 100, refused with 422 `DESCRIPTION_TOO_LONG` or `CATEGORY_ID_TOO_LONG`;
  each is read a chunk at a time and refused past four bytes a character, so
  neither is held up to the upload cap any longer. A NUL in either is 422
  `INVALID_CHARACTER` at that part's path, where a NUL in `description`
  answered 500 and left an orphan object. Every refusal comes before the
  object is written. A NUL in the file part's name or declared type was and
  is refused by the multipart parser, as a malformed body.

- **The load test's harness runs unaided on a Linux host, and `two`'s steps
  read what they claim** ([#1086](https://github.com/sujanto-gaws/kelir/issues/1086),
  [#1087](https://github.com/sujanto-gaws/kelir/issues/1087),
  [#1088](https://github.com/sujanto-gaws/kelir/issues/1088),
  [#1089](https://github.com/sujanto-gaws/kelir/issues/1089),
  [#1090](https://github.com/sujanto-gaws/kelir/issues/1090),
  [#1091](https://github.com/sujanto-gaws/kelir/issues/1091)). Test tooling
  only; no product code moves. On Linux k6 runs as the invoking user, so it
  can write the run's directory, and a run k6 wrote nothing for is void and
  names the missing file instead of throwing. `machine.json` and the
  background files read Linux as well as Windows, and say plainly when they
  read nothing. `two race` grants the serving role again on each database it
  makes, and reads each start's restarts once both backends are ready and
  settled, with the `ERROR` lines beside them. `two cross`'s mail count reads
  the sender's claim as it is since #853 and carries a control that reads 2.
  `two restart` keeps instance 2's log and leaves two backends, so
  `two errors` can run next. `load/README.md` says so.

- **Two quick *Edit* clicks on document types no longer save one type's fields
  to the other** ([#814](https://github.com/sujanto-gaws/kelir/issues/814),
  FR-RAD-008). The dialog stays mounted between types and filled its fields
  only when it opened, so a second *Edit* whose read landed while the first
  type's dialog was open changed the target of the `PUT` and not the fields
  shown. The list page now uses only the latest *Edit*'s read, whatever order
  the reads return in, and drops any read still in flight when *New document
  type* is clicked, so the create dialog stays empty and a create; the dialog
  fills again whenever it is handed another type while open.

- **A list builder that fails to open after a list is created says so on the
  page** ([#870](https://github.com/sujanto-gaws/kelir/issues/870),
  FR-RAD-003). The navigation's failure was written into the create dialog,
  which had already closed, so nobody saw it. The Lists page now names the
  list that was created, says why the builder did not open, and reloads the
  table so the list can be opened from it.

- **A render detail on the opening sort's key or direction is shown under its
  input** ([#871](https://github.com/sujanto-gaws/kelir/issues/871),
  FR-RAD-003). `render::plan` names `defaultSort.0.key` or `defaultSort.0.dir`
  when it refuses one half of the sort, and the List Builder showed only a
  detail on `defaultSort` itself, so these were in the render panel alone. The
  key's detail is now under *Opens sorted by* and the direction's under
  *Direction*.

- **A layout's `conditional` and a display's `calculate` are edited in the
  form builder** ([#830](https://github.com/sujanto-gaws/kelir/issues/830),
  FR-RAD-013). This fixes the `v1.0.0` known limitation *A refused layout `conditional`
  cannot be edited in the form builder*. Since
  [#822](https://github.com/sujanto-gaws/kelir/issues/822) a publish can
  refuse either, and the properties panel showed the refusal with no
  expression to read or change: both were kept as loaded, so the way out was
  the API. A panel, fieldset, columns or tabs now has *Conditional*, and a
  heading, paragraph or alert *Calculate*, built visually as a field's are and
  held to the same tiers; a refusal stands under the expression it names. A
  divider draws no text and is offered no calculation, but one it was loaded
  with is shown, so it can be removed. A button's `conditional` is still kept
  as loaded.
- **A number too large for JSON is no longer saved as `null` from the logic
  builder's raw JSON box**
  ([#861](https://github.com/sujanto-gaws/kelir/issues/861), FR-RAD-013).
  `JSON.parse`
  reads `1e400` as `Infinity`, which `JSON.stringify` writes as `null`, so a
  condition typed as `{"!": 1e400}` was stored as `{"!": null}`, which is true
  where the rule meant false. The box now treats a value holding a non-finite
  number, at any depth, as text that does not parse: it is marked invalid and
  the expression keeps its last valid value, as the visual number input
  already did.

- **A user is no longer placed in a department deleted under the placement's
  check** ([#911](https://github.com/sujanto-gaws/kelir/issues/911),
  FR-IDM-008, FR-ORG-002). This fixes the seventh of `[1.0.0]`'s nine
  planned fixes left open, under *Known limitations*. A user's create and
  edit read the department on the pool, with no lock, and wrote the user
  afterwards; the foreign key reads no `deleted_at`, so a delete that landed
  in between left the user committed, with a 201 or a 200, in a deleted
  department. The department is now read `FOR KEY SHARE` in the user's
  transaction, before the write. A delete that locked it first is waited on,
  answers 204, and the user request is refused with a 422 at `departmentId`
  and writes nothing; a delete that comes second waits for the user, counts
  it, and answers 409. An `INACTIVE` department is still accepted.

- **A role id that names no live role of the tenant is refused with a 422 at
  `roleIds.N`** ([#996](https://github.com/sujanto-gaws/kelir/issues/996),
  FR-IDM-001 to 003), on `POST /identity/users` and
  `PUT /identity/users/{id}`, before anything is written. An unknown role id,
  or another tenant's, reached the `user_roles` foreign keys and answered 500
  `INTERNAL_ERROR`; a soft-deleted role was granted, a row that neither the
  answer nor the audit showed. Each such id is reported at its own index,
  `exists`/`NOT_FOUND`, after an unknown department. The roles found are held
  `FOR KEY SHARE` until the user commits, so a role delete that locked first
  leaves the grant refused, one that comes second waits for it, and two
  grants of one role do not wait on each other. A body without `roleIds`
  checks no role, and `roleIds: []` clears the grants as before.

- **A draft names only its own tenant's department and facility**
  ([#906](https://github.com/sujanto-gaws/kelir/issues/906), FR-DOC-001 and
  002). `POST /api/v1/documents` and `PUT /api/v1/documents/{id}` stored any
  existing `requestedForDepartmentId` or `requestedForFacilityId`, another
  tenant's included, because the foreign keys carry no tenant. Each is now
  checked inside the write's transaction and held `FOR KEY SHARE` until it
  commits, and one that is not the caller's tenant's is a 422
  `VALIDATION_ERROR` with one `NOT_FOUND` detail at its field, the answer an
  id that names nothing gets, which says nothing about the other tenant. A
  soft-deleted department of the caller's own tenant is refused the same way,
  by the product owner's ruling on
  [#902](https://github.com/sujanto-gaws/kelir/issues/902); an `INACTIVE` one
  is still accepted. A soft-deleted facility was still accepted, which
  [#1112](https://github.com/sujanto-gaws/kelir/issues/1112) closes below. This fixes
  the `[1.0.0]` known limitation 8. A draft stored before the fix keeps what
  it names, and submit refuses a foreign department as it did since #763. No
  migration.

- **A draft no longer names a deleted facility**
  ([#1112](https://github.com/sujanto-gaws/kelir/issues/1112), FR-DOC-001 and
  002, FR-MDM-004, the product owner's ruling of 2026-12-10).
  `POST /api/v1/documents` and `PUT /api/v1/documents/{id}` accepted a
  soft-deleted facility of the caller's own tenant as
  `requestedForFacilityId`. It is now a 422 `VALIDATION_ERROR` with one
  `NOT_FOUND` detail at that field, the answer an id that names nothing, another
  tenant's facility and a deleted department get, and a refused create writes
  nothing. A facility at any `record_status`, `INACTIVE` and `ARCHIVED`
  included, is still accepted. The facility delete already locks the row
  `FOR UPDATE` before it soft-deletes, so a draft and the delete do not
  interleave: a draft that comes second waits and is refused, and a delete
  that comes second waits and goes through. A draft stored before the delete
  keeps the facility and still submits; an update that leaves the field out or
  clears it checks nothing. No migration.

- **A department a live grant or an open task names is not deleted**
  ([#902](https://github.com/sujanto-gaws/kelir/issues/902), FR-ORG-002, the
  product owner's ruling of 2026-12-09).
  `DELETE /api/v1/organization/departments/{id}` refused only while
  sub-departments, users or employee profiles pointed at it, and left
  department-scoped role grants (`user_roles.department_id`) and open tasks
  (`workflow_tasks.candidate_department_id`) naming a department no read
  returns. It now answers 409 `CONFLICT`, as it does for users, counting
  each, while a live grant or an open task names it; revoke the grants or
  move them to another department, decide or reassign the tasks, and it
  deletes. A grant counts while it is not deleted and not past its
  `valid_to`, and its role and user are not deleted; a task counts while it
  is `CREATED`, `ASSIGNED` or `IN_PROGRESS`. The refusal for sub-departments,
  users and employee profiles is unchanged and answers first, and a
  published workflow revision or a document naming the department still
  does not refuse the delete. The `[1.0.0]` upgrade note on departments coded
  `OWNER_DEPARTMENT` or `REQUESTED_DEPARTMENT` (#767) is corrected in place to
  match. No migration.

- **A new document type's `typeCode` is stored upper-case, and no two live
  types of a tenant differ only in case**
  ([#873](https://github.com/sujanto-gaws/kelir/issues/873), the product
  owner's rulings in plan 23 §8 and of 2026-12-10).
  `POST /api/v1/document-types` stored `typeCode` as sent, so a type could be
  `purchase_order` while DTDS §2, JWSS §6.1, LHCS §4 and the EES §4.1 said
  the stored code is upper-case. It is now trimmed and upper-cased in ASCII
  before it is stored, returned and audited, and a letter outside ASCII is
  left as sent. A create whose upper-cased code equals a live type's code
  upper-cased is a 409 `CONFLICT`, as an exact duplicate is, so `PO` is
  refused while `po` exists and the other way round; another tenant's type
  and a deleted one do not collide. A type stored before the fix keeps its
  code, lower-case included, and conditions, hooks and events read it as
  stored. An update still cannot change `typeCode`. No migration and no
  index change: the unique index stays case-sensitive, and a
  transaction-scoped advisory lock on the tenant and the upper-cased code
  serialises the check.

- **An automatic step's guard and condition read the status of the state the
  step leaves** ([#758](https://github.com/sujanto-gaws/kelir/issues/758),
  FR-WF-015). This fixes the `v1.0.0` known limitation *a workflow guard's
  `currentStatus` is not its own transition's source*. A guard on an `AUTO`
  transition was given, as `currentStatus`, the status the decision that
  reached the service state started from, and an `AUTO` transition's
  `condition` read the same value as `document.status`, on every hop of a
  chain. Both now read the `mapsToDocumentStatus` of the transition's source
  state, hop by hop, so a guard or condition written against that status
  holds where it was refused or not taken. A decided transition's `condition`
  still reads the status before the decision. JWSS R-27.

- **A workflow variable whose `source` answers a value its `dataType` cannot
  hold no longer stops the submit**
  ([#824](https://github.com/sujanto-gaws/kelir/issues/824), FR-WF-014). An
  object into a `STRING`, or a `null` into a `NUMBER` from a form field left
  empty, refused the whole submit as `WRONG_VARIABLE_TYPE`, which no publish
  check can see. The instance now starts with that variable unset and the
  others stored, a condition reads it as `null`, and the backend logs a
  warning naming the variable and the workflow, not the value. Publish is
  unchanged. JWSS R-28.

- **A governed party change's blank `description` or `externalId` leaves
  the stored value** ([#1045](https://github.com/sujanto-gaws/kelir/issues/1045),
  FR-MDM-010, the product owner's rulings of 2026-12-10). This closes the
  `[1.0.0]` note that a governed change's `description` was not covered. A
  blank one, empty, whitespace or invisible alone (such as U+200B), was
  applied at approval over the stored value. It is now absent, as on a
  direct edit: beside another field, the other is applied and the blank one
  is left as it is, and `Party.ChangeApproved` names no move of it. Visible
  text is stored trimmed, with an invisible character at its edge kept.
  **A change of a blank alone is now refused when it is raised**, at
  submit, with 422 `CHANGE_EMPTY`, and the submit rolls back. One raised
  before the upgrade answers 409 `CONFLICT` at approval, saying why, and
  its rejection completes. The document's stored form data is not
  rewritten. No migration.

- **A direct party or facility edit checks *awaiting approval* on the row it
  locks** ([#1062](https://github.com/sujanto-gaws/kelir/issues/1062),
  FR-MDM-010, FR-AUD-002). `PUT /api/v1/master-data/parties/{id}` and
  `PUT /api/v1/master-data/facilities/{id}` read the record on the pool,
  checked it there, and updated with no status predicate, so a governed
  change parked in between did not stop the edit, and the audit row's
  `old_value`, a party's status-change flag and its status-history row could
  describe a row another edit had already replaced. Each edit now reads the
  record again inside its transaction under `FOR NO KEY UPDATE`, the lock
  its `UPDATE` already took, and refuses with the same 409 `CONFLICT`, or
  answers 404 for a record deleted in between, from that read. Two party
  edits naming each other in a relationship do not deadlock. A request that
  does not race behaves as before. No migration.

- **A returned governed document can be resubmitted**
  ([#1017](https://github.com/sujanto-gaws/kelir/issues/1017), FR-MDM-010,
  FR-WF-008, the product owner's ruling in plan 23 §8). A document whose type
  governs a party or facility, returned for correction, answered 409
  *already has a change awaiting approval* on resubmit, so its only way out
  was to be cancelled. The resubmit now updates the open change: the
  corrected form is validated again, the change's `updated_at` and
  `updated_by` move, the record stays at `PENDING_APPROVAL`, **no new audit
  event** is written, and the approval applies the corrected form. An
  invalid correction answers 422 and the resubmit rolls back. **A new
  refusal**: a resubmit whose document now links a different record from
  the one its change parked answers 409 `CONFLICT`, and neither record is
  touched; one whose record has moved out of `PENDING_APPROVAL` answers 409
  naming where it is. A return still settles nothing, and a resubmit takes
  no number. No migration.

### Known limitations

- **Four dependency advisories stay, accepted by the product owner**
  ([#835](https://github.com/sujanto-gaws/kelir/issues/835), 2026-12-11).
  `rsa` RUSTSEC-2023-0071 is not shipped: 0.9.10 is reached only through
  `sqlx-mysql`, which is not enabled, and no 0.9 fix exists (`jsonwebtoken`
  12 ships the patched 0.10). `libsqlite3-sys` RUSTSEC-2026-0459 is not
  shipped (`sqlx-sqlite` is off), and its fix needs a newer `sqlx`.
  `chrono` RUSTSEC-2026-0543 and `humantime` RUSTSEC-2026-0542 (still through
  `object_store`) are *unmaintained* warnings with no patched version.
- **Limitations of 1.0.0 that still stand.** `[1.0.0]`'s *Known
  limitations* gives each in full; these are the ones this release does not
  close, read on 2026-12-22:
  - PostgreSQL 16 and 17 are the only databases, and Safari is untested
    (decision **D-153**).
  - NFR-AVA-004's 99.5% uptime is an operating target, not drilled (decision
    **D-148**).
  - Restore time grows with the number of objects
    ([#1038](https://github.com/sujanto-gaws/kelir/issues/1038)).
  - FR-RAD-001's entity definitions are tables only (decision **D-124**).
  - No walk holds a 403 on every API operation, and CI runs no dependency
    audit, secret scan or TLS check
    ([#838](https://github.com/sujanto-gaws/kelir/issues/838),
    [#839](https://github.com/sujanto-gaws/kelir/issues/839), decision
    **D-151** C).
  - An engine-driven status change writes no audit row on the document
    ([#1005](https://github.com/sujanto-gaws/kelir/issues/1005), decision
    **D-156**, NFR-AUD-001).
  - [#1067](https://github.com/sujanto-gaws/kelir/issues/1067) and
    [#1080](https://github.com/sujanto-gaws/kelir/issues/1080) are open as
    `[1.0.0]` describes them.
  - Two backends are not a supported shipped configuration.
  - **In multi-tenant mode nobody resets a password by mail**
    ([#1222](https://github.com/sujanto-gaws/kelir/issues/1222), verification
    record 31). `POST /auth/forgot-password` takes no tenant code, so with
    `KELIR_MULTI_TENANT` set it resolves no tenant, answers 202 and sends
    nothing. An administrator sets the password instead. This is as it was
    in 1.0.0, and was not written down.
  - A dragged card shows no sortable ghost in Firefox under Playwright, and
    whether the harness or the product is the cause is not known
    ([#1032](https://github.com/sujanto-gaws/kelir/issues/1032)).

  The claim race of [#909](https://github.com/sujanto-gaws/kelir/issues/909) is no
  longer waiting for a lock: decision **D-165** A builds none, and the
  finder of #893, under *Fixed*, is the remedy.
- **Four moderate npm advisories stay, all dev-only and in the unit tests'
  tooling** ([#836](https://github.com/sujanto-gaws/kelir/issues/836),
  [#1066](https://github.com/sujanto-gaws/kelir/issues/1066), 2026-12-12).
  `@vue/test-utils` 2.4.11 asks `js-beautify ^1.14.9`, and `js-beautify`
  1.15.4 brings `glob` 10.5.0 (GHSA-3g3m-2fjr-6pw4, GHSA-c6wh-w8c3-cv3g) and
  `editorconfig` 1.0.7, each with its own `minimatch` 9.0.9
  (GHSA-g3hv-75wg-m249, GHSA-c859-jr93-m5j4). No move inside the declared
  ranges clears them: `@vue/test-utils` 2.6.0 reaches `js-beautify` 2, whose
  `editorconfig` 3.0.2 and `glob` 13 are still flagged. An `overrides` block
  would hide them, not close them, and is not used. Nothing here reaches the
  built bundle. The yanked `pin-project-lite` 0.2.17 (#1066) moved in its own
  lock-only chore, above, and CI still runs no dependency audit.

## [1.0.0] — 2026-12-08

`v1.0.0` is the 1.0 tag for the SRS's `Must` set. It follows two hardening
sprints, 25 and 26, which are not a phase (**D-90**, **D-98**), and the
builder pair before them, which ships here: the workflow editor and the form
builder rebuild (FR-WF-018, FR-RAD-013). **Hardening adds no module.** The
backend now serves as a database role that owns nothing (ADR-0051);
attachments and backups are encrypted at rest; a burst of sign-in guesses is
bounded across backends; each notification email is sent once, a stop
finishes the work in hand, and the shipped Caddyfile spreads traffic across
backends, though two backends are still not a supported shipped
configuration; five audit gaps an auditability walk found are closed, and
one tenant's audit chain no longer forks (ADR-0052). Each finding against a
*should* requirement that this release leaves open is named under *Known
limitations*. **The upgrade from `v0.9.0` has required steps**, under
*Upgrade notes*: read them before deploying.

**NFR-PERF-001 is met on the release images**, on one Linux development box
with 4 logical cores, with 10,000 documents and 50 signed-in users: at P95 a
list view read 121 ms in k6 and 202.6 ms in Chromium against 1 second, and a
detail view 26 ms and 181.9 ms against 2 seconds. It is one machine, one
seeded data set, a database in a container and plain HTTP, and the reading
is not independent verification; the
[SDD](docs/design/01.%20System%20Design%20Document.md) §13.4 holds the
figures and their limits. On two backends, each notification email was sent
once (SDD §13.5).

### Upgrade notes

- **Staging and production refuse a signing secret under 32 bytes**
  ([#837](https://github.com/sujanto-gaws/kelir/issues/837), NFR-SEC-007).
  Access tokens are HS256, and RFC 7518 §3.2 asks for a key at least as long
  as the hash output. Startup refused only the placeholder values, so a
  six-character `KELIR_JWT_SECRET` started in production. **A deployment
  whose secret is shorter than 32 bytes, counted in bytes of UTF-8 and not
  in characters, will not start** in `staging` or `production`: the error
  names `KELIR_JWT_SECRET` and the minimum, never the value, and `deploy.sh`
  refuses the `.env` before replacing the running version. **A secret that
  begins or ends with whitespace is refused too**, at any length, so padding
  cannot carry `change-me` past the floor, and the placeholders are compared
  trimmed. `development` and `test` are unchanged, and `change-me` still works
  there. Check the length before upgrading (on the staging-shape host of
  Installation guide §6; the line strips one pair of surrounding quotes, and
  does not catch surrounding whitespace, which startup also refuses), and
  generate a new secret if it is short:

  ```bash
  grep '^KELIR_JWT_SECRET=' /opt/kelir/.env | cut -d= -f2- | sed -e "s/^[\"']//" -e "s/[\"']\$//" | tr -d '\n' | wc -c   # 32 or more
  openssl rand -base64 48
  ```

  **Rotating the secret invalidates every issued access token until its
  client refreshes.** The refresh token still works: refresh tokens are
  stored digests, not signed with the secret. Every backend must hold the
  same value (Installation guide §10). Installation guide §7.1 has the row.
- **The backend migrates as `kelir` and serves as `kelir_app`, a role that
  owns no relation, function, schema or type, and the upgrade from `v0.9.0`
  needs database steps first**
  ([#842](https://github.com/sujanto-gaws/kelir/issues/842), ADR-0051).
  `KELIR_DATABASE_URL` is now the serving role's URL, and the new
  `KELIR_DATABASE_MIGRATION_URL` is the owner's, which migrates at startup
  through one connection
  ([#991](https://github.com/sujanto-gaws/kelir/issues/991)) closed before the
  server binds. `staging` and `production`
  refuse to start without it, and refuse a serving role that is a superuser,
  belongs to any role, owns a relation, function, schema or type, may change
  `audit_events` or `_sqlx_migrations` (a column grant or a grant to `PUBLIC`
  included), may create in schema `public` or the database, or holds
  `CREATEROLE`. The release compose file needs a new `.env` value,
  `KELIR_DB_APP_PASSWORD`, and `deploy.sh` refuses a `.env` without it. Take
  a backup first. On the
  staging-shape host the provisioner does the database half, run from the
  new release's `deploy/staging/` as Installation guide §6.1 says, because
  it installs the two backup scripts beside it:

  ```bash
  # on the host: the new password first, on a line of its own
  printf '\nKELIR_DB_APP_PASSWORD=%s\n' "$(openssl rand -base64 36 | tr -d '\n/+=' | head -c 40)" \
    | sudo tee -a /opt/kelir/.env > /dev/null
  # from the new release's checkout: creates kelir_app, grants it, admits it in pg_hba.conf
  cd <release>/deploy/staging
  sudo KELIR_APP_DIR=/opt/kelir ./provision-ubuntu-24.sh
  cp docker-compose.staging.yml Caddyfile .env.staging.example deploy.sh /opt/kelir/
  cd /opt/kelir && ./deploy.sh 1.0.0
  ```

  **The Caddyfile is copied too.** The compose file mounts it from the app
  directory, and the image does not carry it; the new `deploy.sh` refuses one
  without [#771](https://github.com/sujanto-gaws/kelir/issues/771)'s
  `Cache-Control` rules once the stack is up, so `v0.9.0`'s fails the deploy with `1.0.0`
  already serving, and nothing rolls back.

  **The copy replaces `/opt/kelir/Caddyfile` with the shipped file**
  ([#1079](https://github.com/sujanto-gaws/kelir/issues/1079)). A host that
  edited it, such as the ACME `email` or the security headers, keeps a copy
  of it before the step above and carries those edits over by hand into the
  shipped file afterwards. Run from the release's `deploy/staging/` before
  the copy, `diff /opt/kelir/Caddyfile Caddyfile` shows them. The same holds
  on any other host that copies the Caddyfile.

  **The provisioner restarts PostgreSQL once** when it adds `kelir_app`'s
  `pg_hba.conf` line, so the running `v0.9.0` backend loses its connections
  for a few seconds before the deploy replaces it.

  On any other host, the local deployment included, as a superuser:

  ```sql
  CREATE ROLE kelir_app WITH LOGIN PASSWORD '...';     -- KELIR_DB_APP_PASSWORD
  GRANT CONNECT ON DATABASE kelir TO kelir_app;
  \c kelir
  REVOKE CREATE ON SCHEMA public FROM PUBLIC;
  GRANT USAGE ON SCHEMA public TO kelir_app;
  GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO kelir_app;
  GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO kelir_app;
  REVOKE UPDATE, DELETE, TRUNCATE ON audit_events FROM kelir_app;
  REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON _sqlx_migrations FROM kelir_app;
  ALTER DEFAULT PRIVILEGES FOR ROLE kelir IN SCHEMA public
      GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO kelir_app;
  ALTER DEFAULT PRIVILEGES FOR ROLE kelir IN SCHEMA public
      GRANT USAGE, SELECT ON SEQUENCES TO kelir_app;
  ```

  Where `pg_hba.conf` names roles, add a line for `kelir_app` beside
  `kelir`'s and run `SELECT pg_reload_conf();`. Then add
  `KELIR_DB_APP_PASSWORD` to `.env`, copy the new compose file with the
  Caddyfile, which it mounts from its own directory, and deploy. A host that
  runs from a checkout of `deploy/staging`, as the local deployment does,
  has both already.
  Nothing changes owner and no data is rewritten. **A rollback to `v0.9.0`
  runs as the owner.** `v0.9.0`'s binary migrates at startup, and as
  `kelir_app` its migrator is refused, for want of `CREATE` on schema
  `public` (`serving_role_campaign.rs`; CI's `N−1 rehearsal` job rehearses
  the "any other host" SQL path above on PostgreSQL 16 and 17, rollback and
  roll forward included, and passed with that outcome on both; the
  provisioner's path is not run by it). So before `./deploy.sh 0.9.0`,
  point `KELIR_DATABASE_URL` in the compose file at the owner,
  `postgres://kelir:${KELIR_DB_PASSWORD:?set KELIR_DB_PASSWORD}@...`, and put
  it back before rolling forward. **For as long as the rollback lasts,
  NFR-SEC-006 holds only against the application's connection**, as on
  `v0.9.0` today: that connection is the owner's again. The serving role is
  not given `CREATE` to make `v0.9.0` start. **Stop every `1.0.0` backend
  before starting `v0.9.0`.** `v0.9.0` ignores the delivery lease that
  `0053_notification_delivery_lease.sql` adds
  ([#853](https://github.com/sujanto-gaws/kelir/issues/853)), so a `1.0.0`
  sender and a `v0.9.0` sender running at once can send the same email
  twice. Once no `1.0.0` backend runs, a lease left behind is harmless: a
  `PENDING` row is still sent. The development stack keeps one URL, as
  `postgres`.
- **Attachments and backups are encrypted at rest, and the upgrade needs two
  keys and a re-run of the provisioner**
  ([#778](https://github.com/sujanto-gaws/kelir/issues/778), NFR-SEC-009,
  [ADR-0049](docs/architectures/adr/0049.%20The%20Object%20Store%20Encrypts%20Attachments%20Under%20Its%20Own%20Key,%20and%20a%20Backup%20Is%20Encrypted%20to%20a%20Key%20the%20Host%20Does%20Not%20Hold.md)).
  Before deploying, and so before the `./deploy.sh` in the note above:
  1. **Generate the store key** on the host and add it to `.env` as
     `KELIR_MINIO_KMS_SECRET_KEY`:
     `printf 'kelir-store:%s\n' "$(openssl rand -base64 32)"`. Keep a copy off
     the host. `deploy.sh` refuses a `.env` without it.
  2. **Generate the backup identity on another machine** (`age-keygen -o
     kelir-backup.key`) and add its `age1...` recipient to `.env` as
     `KELIR_BACKUP_AGE_RECIPIENTS`. The local deployment, which has no backup
     timer, may leave it empty, but the line must be there.
  3. **On a staging host, re-run `provision-ubuntu-24.sh`** from a copy of
     `deploy/staging/` whole; the run in the note above is this one. It
     installs `age`, the new backup and restore commands, and a unit that
     runs as root; it makes the backup directory root's and encrypts each
     plaintext dump the old unit left. Removing a plaintext dump does not
     scrub its blocks. `deploy.sh` refuses to deploy over the old unit.

  **The first start after the upgrade is slower, once**: `minio-init`
  re-encrypts every stored object before the backend starts
  (515 objects, about 1 GiB, in 52 s on a laptop; a later start rewrites
  nothing, in 4 s). **Backups take the attachments from the first backup
  after the upgrade, and none before** (**D-122**). **Do not restore
  `v0.9.0`'s compose file** after the upgrade: MinIO would start without its
  key, and every object would be unreadable. `./deploy.sh <previous-version>`
  is safe, since it changes the images and keeps the compose file and `.env`.
  **A developer's MinIO needs the key too**: recreate it with
  `docker compose -f deploy/docker/docker-compose.yml up -d --force-recreate
  minio minio-init`, or every upload fails: MinIO answers the write
  `501 Not Implemented`.
- **A database that is not local must offer TLS, or the backend does not
  start** ([#803](https://github.com/sujanto-gaws/kelir/issues/803),
  NFR-SEC-010, decision **D-119** C). Three deployments that started before
  the upgrade stop with a message naming `KELIR_DATABASE_SSL_MODE`:
  1. a `KELIR_DATABASE_URL` at a non-local host whose server offers no TLS,
     refused at the first connection, or whose URL carries `sslmode=disable`,
     `allow` or `prefer`, refused before any connection;
  2. a staging or local deployment whose `KELIR_DB_HOST` is not one of the
     local hosts below, a Docker bridge IP such as `172.17.0.1` included;
  3. a developer's `DATABASE_URL` or `KELIR_DATABASE_URL` at a PostgreSQL on
     another machine.

  There are two ways out: **turn TLS on at the server**, or **reach it through
  a local host** (`localhost`, `127.0.0.1`, `::1`, `[::1]`,
  `host.docker.internal`, `postgres` or a socket path, compared
  case-insensitively and exactly). There is no switch that turns the rule off.
  Existing `.env` files need no new line: the two settings are empty by
  default.
- **`{:?}` of the backend's configuration prints no secret**
  ([#842](https://github.com/sujanto-gaws/kelir/issues/842), ADR-0051).
  `AppConfig` derived `Debug`, so any debug print of it showed both database
  URLs with their passwords, the signing secret, the object store's pair and
  the bootstrap password. Its `Debug` now names every setting and prints
  `<redacted>` for each secret, or `None` for an optional one left unset
  (`config.rs`, `debug_prints_no_secret`). No log line printed it before;
  nothing to rotate.
- **A sign-in counts towards the lockout before its password is checked**
  ([#855](https://github.com/sujanto-gaws/kelir/issues/855), NFR-SEC-008;
  see *The lockout bounds a burst of guesses* under Fixed). While five
  sign-ins of one account are in flight or have failed, the next is refused
  as locked out, even with the right password, until fifteen minutes pass
  or one of them succeeds. A client that signs one account in many times at
  once, such as a script or a test harness, can now meet that refusal where
  it signed in before. A right password whose sign-in then fails with a
  server error stays counted as a failure. Nothing in the data changes on
  upgrade, and there is no migration.
- **A role code with an invisible edge is refused, and five more code points
  are blank** ([#805](https://github.com/sujanto-gaws/kelir/issues/805),
  **D-120**, **D-121**). A client that creates a role with a `roleCode`
  beginning or ending with a character that shows nothing now gets 422
  `INVALID_FORMAT` at `roleCode`, not 201. An update takes no code, so
  nothing changes there. A code stored with an invisible edge before the
  upgrade is not repaired and keeps working: the role can still be renamed
  and given permissions. A value made only of U+061C, U+115F, U+1160,
  U+3164 or U+FFA0 is now blank in every module. To find the stored codes:

  ```sql
  SELECT id, tenant_id, role_code FROM roles
  WHERE deleted_at IS NULL
    AND role_code ~ '^[­؜ᅟᅠ᠎​-‏‪-‮⁠-⁤⁦-⁩ㅤ﻿ﾠ]|[­؜ᅟᅠ᠎​-‏‪-‮⁠-⁤⁦-⁩ㅤ﻿ﾠ]$';
  ```

  The API cannot change a code, so repairing one is the operator's data
  edit.
- **A submit, resubmit or decision that would raise a task nobody can decide
  is now refused** ([#765](https://github.com/sujanto-gaws/kelir/issues/765),
  **D-141** E). Transitions that succeeded before and raised such a task now
  answer 422 `ASSIGNMENT_UNRESOLVED` at the transition, and the document
  keeps its status: for example, `OWNER_DEPARTMENT` edges on a document whose
  owner has no department, `REQUESTED_DEPARTMENT` edges on a document naming
  none, `USER` edges naming a deleted user or a `userId` that is not a uuid,
  and `OWNER` edges whose creator was deleted, where no other `APPROVE`,
  `REJECT` or `RETURN` edge out of the state resolves. The refusal names each
  edge and its reason; fix the data it names, or the workflow definition.
  Nothing in the data changes on upgrade, and there is no migration. Tasks
  already raised that way are not touched: they stay hidden and refused as
  before, and Installation and Deployment §9 gives their repair.
- **A draft naming a department code that is not live no longer publishes**
  ([#764](https://github.com/sujanto-gaws/kelir/issues/764), **D-142**). A
  draft, or a revision cloned from a published one, whose `DEPARTMENT_ROLE`
  `departmentScope` names a deleted department or a code no department has
  is refused at publish with `DEPARTMENT_NOT_LIVE`. Create or restore the
  department, or edit the scope, then publish again. No query lists such
  drafts in advance; the publish names each place. Published revisions are
  not re-checked, and a task or decision scoped to such a code is still
  refused at run time as `ASSIGNMENT_UNRESOLVED` (Installation and
  Deployment §9 gives the remedies).
- **Unclaimed tasks nobody can decide leave their inboxes at the upgrade**
  ([#761](https://github.com/sujanto-gaws/kelir/issues/761)). An open task
  that no one has claimed, whose state has `APPROVE`, `REJECT` or `RETURN`
  edges none of which resolves, is no longer offered to its role's holders,
  and a claim of it answers 422 `ASSIGNMENT_UNRESOLVED`. Tasks in that state
  before the upgrade vanish from inboxes, counts and dashboard cards at once.
  Each is still listed on the Roles page's open-tasks list under the role it
  is offered to; Installation and Deployment §9 gives the remedy for each kind
  of edge.
- **A department already coded `OWNER_DEPARTMENT` or `REQUESTED_DEPARTMENT` is
  left as it is** ([#767](https://github.com/sujanto-gaws/kelir/issues/767)).
  Creation now refuses such a code, but a department created before the
  upgrade keeps it. It still works through its id, for its users and
  employee profiles, and still cannot be named by a workflow's
  `departmentScope`, as before. This query lists every such department:

  ```sql
  SELECT tenant_id, id, department_code FROM departments
  WHERE department_code IN ('OWNER_DEPARTMENT', 'REQUESTED_DEPARTMENT')
    AND deleted_at IS NULL;
  ```

  Such a department needs moving only if a workflow must name it by its code.
  A department's code cannot be changed, so the remedy is a new department
  with another code, the old one's sub-departments, users and employee
  profiles moved to it, ~~its department-scoped role grants granted again on
  the new department, and the old one deleted. The delete is refused while
  any of those three still points at it. It does not count documents, open
  tasks or role grants that name the old department, and they keep naming it:~~
  its department-scoped role grants revoked or moved to the new department,
  and its open tasks decided or reassigned, and then the old one deleted. The
  delete is refused while any sub-department, user, employee profile, live
  department-scoped grant or open task still names it. It does not count
  documents that name the old department, and they keep naming it (restated
  2026-12-10, [#902](https://github.com/sujanto-gaws/kelir/issues/902)):
  a `REQUESTED_DEPARTMENT` scope on a document requested for the deleted one
  then no longer resolves, and its submit, resubmit or decision is refused
  ([#763](https://github.com/sujanto-gaws/kelir/issues/763)), so move it when
  no document of that department is in flight.
- **Tenants that already share integration secret names are not repaired**
  ([#655](https://github.com/sujanto-gaws/kelir/issues/655), decision
  **D-102** B). Creation now refuses such a code, but two live tenants created
  before the upgrade may still map alike, and the names they share stay
  refused for both (`SECRET_NAME_NOT_PERMITTED`). This query lists every such
  pair:

  ```sql
  SELECT a.tenant_code, b.tenant_code
  FROM tenants a
  JOIN tenants b ON a.id < b.id
  WHERE a.deleted_at IS NULL AND b.deleted_at IS NULL
    AND (starts_with(upper(replace(a.tenant_code, '-', '_')) || '__',
                     upper(replace(b.tenant_code, '-', '_')) || '__')
      OR starts_with(upper(replace(b.tenant_code, '-', '_')) || '__',
                     upper(replace(a.tenant_code, '-', '_')) || '__'));
  ```

  A tenant's code cannot be changed, so a pair that maps alike is separated
  only by deleting the tenant created by mistake
  ([Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
  §7.1).
- **A deleted tenant's variables are read by a later tenant whose code covers
  its prefix, or is covered by it, as well as by one whose code maps alike**
  ([#690](https://github.com/sujanto-gaws/kelir/issues/690)). After `ACME` is
  deleted, a new `ACME__X` reads `ACME`'s `KELIR_INTEGRATION_SECRET_ACME__X__…`
  variables; after `ACME__X` is deleted, a new `ACME` reads all of its. The
  operator's duty under **D-102** covers this: when a tenant is deleted, remove
  every variable under its prefix and restart the backend.
- **A tenant created before the upgrade, other than the system tenant, does
  not hold `workflow:definition:deprecate`**
  ([#573](https://github.com/sujanto-gaws/kelir/issues/573), decision
  **D-108**). `0051_workflow_definition_deprecate_permission.sql` grants it to
  the system tenant's `ROLE-ADMIN`, as `0048`, `0049` and `0050` granted
  theirs, and a tenant created after the upgrade gets it on its `ROLE-ADMIN`.
  Grant it to an earlier tenant's administrator role, and to any role that should
  deprecate workflow revisions. `0051` adds one permission and its grant,
  rewords `workflow:definition:delete`'s description, and changes no schema,
  so the previous image runs against the schema it leaves (release process §6).
- **`PUT /api/v1/identity/users/{id}` refuses a blank `displayName`**
  ([#610](https://github.com/sujanto-gaws/kelir/issues/610),
  [#616](https://github.com/sujanto-gaws/kelir/issues/616)). It validated no
  field, and stored a blank display name as an empty string. A present
  `displayName` is now held to the create rules: blank, including one of only
  invisible characters, is 422 `REQUIRED` at `displayName`, and one over 200
  characters is `TOO_LONG`. A client that cleared a display name by sending
  `""` must send a name or leave the field out; an absent field is left as
  it is. A display name or role name stored blank or invisible before the
  upgrade is not repaired, and an edit that sends it back unchanged is
  refused until it is given a visible one.
- **A blank required text field answers `REQUIRED` where it answered
  another code, and a password-reset request for an invisible username is
  refused** ([#797](https://github.com/sujanto-gaws/kelir/issues/797)).
  A value of only whitespace or of code points that show nothing, such as
  U+200B, now answers 422 at its path with the module's blank code. These
  answers change for a client, and no others: an
  integration `systemCode`, `endpointCode` or endpoint `path` was
  `INVALID_FORMAT` and is now `REQUIRED`; an integration `secretReference`
  was `NOT_A_SECRET_REFERENCE` and is now `REQUIRED`; a numbering
  `ruleTemplate` was `MISSING_SEQUENCE` and is now `REQUIRED`; an attachment
  reference's `url` was `URL_SCHEME_NOT_ALLOWED` and is now `URL_REQUIRED`;
  a facility's `parentFacilityId` or `ownerPartyId`, on a create or an
  update, was `NOT_FOUND` and is now `REQUIRED`; and
  `POST /api/v1/auth/forgot-password` with a wholly invisible `username`
  answered 202 and is now 422 `REQUIRED`, as a whitespace-only one already
  was. A client that matched the old code, or that sent such a username and
  expected 202, must match the new one. A value stored invisible before the
  upgrade is not repaired, and an edit that sends it back is refused until
  it is given a visible one.
- **A blank optional text field is absent, and a required decision comment
  of only invisible characters is refused**
  ([#797](https://github.com/sujanto-gaws/kelir/issues/797)). An optional
  field whose value is only whitespace or code points that show nothing,
  such as U+200B or U+FEFF, is now treated as a whitespace-only one already
  was: omitted, stored NULL, or clearing the stored value on an edit. A
  visible value is still stored as `str::trim` leaves it, invisible edges
  kept. These answers change for a client: a decision on a transition with
  `requiresComment` and a comment of only invisible characters was recorded
  and is now 422 `COMMENT_REQUIRED`; a party's new contact mechanism whose
  `detail` shows nothing was stored and is now 422 `REQUIRED` at its
  `detail`; and a value that was refused and is now absent and stored NULL
  — an integration `baseUrl` (was `INVALID_FORMAT`), a menu `routePath`
  (was `ROUTE_NOT_RELATIVE`), a role profile's `creditLimit` (was
  `INVALID_FORMAT`), a department's `parentDepartmentId` or
  `managerPartyId` and a role profile's party reference (were `NOT_FOUND`).
  Elsewhere the stored value changes and the status does not: attachment and
  reference descriptions, a delegation reason, an optional decision comment,
  a reassign `roleCode`, integration and document type descriptions, a
  document type `category`, a menu `icon` and `requiredPermission`, and the
  optional party and role profile texts are stored NULL. A workflow
  definition `description` sent to an edit or a new revision is stored as
  the empty string a whitespace-only one already was. A value stored
  invisible before the upgrade is not repaired.
- **A form with a pattern in either backtracking shape cannot be revised or
  published until the pattern is rewritten**
  ([#604](https://github.com/sujanto-gaws/kelir/issues/604), decision
  **D-93**). The two shapes are under *Changed*. **A form already published
  keeps working**: it reads back, and documents are created and submitted
  against it as before, because the server's evaluator is unchanged. Its next
  revision is refused if it carries the shape, a revision copied from it with
  no definition is refused when it is published, and so is a draft saved
  before the upgrade. **Before upgrading, find the patterns**
  (`validation.pattern` and `regex` rules, `client`-scoped ones included) that
  repeat a group without an upper bound around one repeated item or an
  alternation, and rewrite them: `(a+)+` as `a+`, and
  `(?:[a-z]|[a-z0-9])*` as `[a-z0-9]*`.
- **A workflow definition that published before can be refused at its next
  publish** ([#789](https://github.com/sujanto-gaws/kelir/issues/789)). A
  publish now reads every path a `condition` or a variable `source` can reach
  in the context: `reduce`'s initial value, a `var`'s default beside a string
  or a number, and the expressions among the operands of `missing` and
  `missing_some`, `missing_some`'s count included. A path the engine does not
  build there is `CONDITION_PATH_NOT_BUILT`, where it used to read `null` and
  take the fallback edge without a warning. A path past a declared variable's
  key is not checked
  ([#823](https://github.com/sujanto-gaws/kelir/issues/823)):
  `variables.doc.misspelt`, and a declared key with no value, still read
  `null` unrefused. **A path a publish cannot see is refused
  too**, as 422 `VALIDATION_ERROR` with a `CONDITION_PATH_COMPUTED` detail,
  `rule: "conditionPath"`, at `definition.transitions.N.condition` or
  `definition.variables.N.source`, at most once per expression: a `var` whose
  operand is an object, or an array opening with an object or an array, the
  scope jump `[[1], "document.amount"]` among them, and a `missing` or
  `missing_some` name that is an expression, in any scope, iterator bodies
  included. **Handing the context on as data is refused the same way**: the
  whole context, or a bare `document`, `actor` or `variables`, anywhere inside
  an iterator's source or a `reduce`'s initial value, because a body's plain
  path reads the element and the engine iterates an object's values, and in
  the whole `source` of a `JSON` variable, because `variables.doc.amount` then
  reads it past the check. `{"var": "formData"}` is accepted there, and
  `{"!!": [{"var": "document"}]}` is accepted as a condition and refused as a
  `JSON` variable's source. All of this is refused even where the path reached
  was built, so a definition that ran correctly can be refused. Write each
  path as a string, with any default beside it. **Two things can no longer be
  written at all**, because the scope jump was the only way out of a body:
  comparing a row with a field outside it, `{"var": [[1], "formData.limit"]}`,
  and iteration metadata, `{"var": [[1], "index"]}`. A checked form is
  [#826](https://github.com/sujanto-gaws/kelir/issues/826). `{"var": 0}` and
  `[1, "document.amount"]` are still accepted, and so are `null`, `[]` and
  `""` outside those positions. Within one 422 the details
  run `ROLE_TAKES_NO_SCOPE`, then each `condition` and each `source` in index
  order, each expression's unbuilt paths before its computed detail, then
  `ROLE_NOT_LIVE`, and an S-rule fault hides them all. Saving a draft does not
  check it. **Revisions already published are not re-checked**, and keep any
  silent fallback; a revision cloned from one is refused at its publish. No
  migration and no schema change: JWSS takes revision R-18, and its
  meta-schema is untouched.
- **A form already published can meet a cycle at each write, or compute in
  a new order**
  ([#789](https://github.com/sujanto-gaws/kelir/issues/789)). Forms share the
  publish's walk, so a `reduce`'s initial value, a `var`'s default and the
  expressions among the operands of `missing` and `missing_some` are now
  dependency edges. A loop through one is `CALCULATION_CYCLE` at save and at
  publish, and that reaches further than a loop through an initial value: a
  self-read through a default (`{"var": ["raw", {"var": "a"}]}` as `a`'s
  `calculate`), two defaults reading each other, a `conditional`'s initial
  value, default, nested `missing` name or count read back by a `calculate`,
  and `{"var": ""}` as a default or initial value in a `calculate`, which is
  a self-loop. A form published before the upgrade is not re-checked, so each
  write against it, a form submission, a new document, a draft save and a
  document's submission, is now refused with a 422 `CALCULATION_CYCLE` naming
  the fields, and nothing is stored. The form still reads back. Documents pin
  their revision, so a corrected revision reaches new documents only. A
  default beside a declared field's key counts too, though the server never
  takes it, because the payload is normalised to `null` first:
  `{"var": ["o", {"var": "b"}]}` could not fire, and with `b` reading this
  field back it is refused all the same. **A form with no loop can change
  order too**: a field reading a later one through a default or an initial
  value now runs after it, so a stored value can change at the next write. The
  old order also let a value the client sent for a calculated field reach a
  stored field, and that is closed. **Before upgrading, go through each
  published form's `calculate` and `conditional` expressions, take each initial value,
  each default and each expression among the operands of `missing` and
  `missing_some`, and look for what it reads: the field's own key, the whole
  record in a `calculate`, a field that reads this one back, or a field
  declared later.** No parity or fixture form hits any of this, and stored
  data cannot be audited from the repository. A form's computed `var` gets no
  edge, and its publish refuses it, in the next note.
- **A form that published before can be refused at its next publish**
  ([#822](https://github.com/sujanto-gaws/kelir/issues/822), decision
  **D-135** A). Once a definition is otherwise valid, a form's publish refuses
  a `calculate` or `conditional.logic` that reads a path it cannot see, as 422
  `VALIDATION_ERROR` with one `EXPRESSION_PATH_COMPUTED` detail per expression,
  `rule: "expressionPath"`, at that expression's path. **Stored forms cannot be
  audited from the repository**, though no registry or parity example holds the
  shape. **Before upgrading, go through each form's `calculate` and
  `conditional` expressions, on every component of every role, a layout's and a
  display's included, and look for** a `var` whose operand is an object, or an
  array opening with an object or an array, the scope jump `[[1], "a"]` among
  them, and a `missing` or `missing_some` name that is an expression, anywhere,
  iterator bodies included. Only a raw JSON box or the API writes these. Write
  each path as a string, with any default beside it. `{"var": 0}`,
  `[1, "a"]`, `["a", 0]`, `[null, X]`, `[true, X]` and `[false, X]` with X
  plain, and `["a", {"var": "b"}]` are still accepted, and so are `null`, `[]`
  and `""` in a `conditional`; in a `calculate` those three are refused, in the
  next two notes. **One thing can no longer
  be written, in a form either**: a body comparing an element with a field
  outside the row. A checked form is
  [#826](https://github.com/sujanto-gaws/kelir/issues/826). Saving a draft does
  not check it. **A form already published is not re-checked**, and keeps its
  old order until a revision is written; a clone of it is refused at its
  publish, and a rewritten path is a dependency edge, so that revision can
  compute in a new order. No migration, and JFSS's meta-schema is untouched.
- **A form's next publish can be refused for a `calculate` that reads the
  whole record** ([#936](https://github.com/sujanto-gaws/kelir/issues/936),
  decision **D-137** B). A `var` whose operand is `null`, `[]` or `[null]`
  names no path, so the field gets no dependency edge and a loop through it
  went unseen. Once a definition is otherwise valid, a form's publish refuses
  such a `calculate` as 422 `VALIDATION_ERROR` with one
  `EXPRESSION_PATH_COMPUTED` detail at its path, `rule: "expressionPath"`, and
  a message of its own. **Before upgrading, go through each form's `calculate`
  expressions, on every component of every role, and look for** such a `var`
  outside an iterator's body, its source, a default and `reduce`'s initial
  value included. Name each field it needs as a path. A `conditional` reading
  the whole record is still accepted, and so is `[null, X]`, which the engine
  answers `null` for. Saving a draft does not check it. **A form already
  published is not re-checked**; a clone of it is refused at its publish. No
  migration, and JFSS's meta-schema is untouched; JFSS takes erratum E-7.
- **A form's next publish can be refused for a display's `calculate` that
  reads the whole record through an empty path**
  ([#941](https://github.com/sujanto-gaws/kelir/issues/941), decision
  **D-147** A). `{"var": ""}`, `{"var": [""]}` and `{"var": ["", X]}` read
  the whole record as `null` does, and are now refused the same way, on a
  component of any role: once a definition is otherwise valid, a form's
  publish answers 422 `VALIDATION_ERROR` with one `EXPRESSION_PATH_COMPUTED`
  detail at the expression's path, `rule: "expressionPath"`. On a data field
  the read was already `CALCULATION_CYCLE` at save and is not reported again,
  so what newly fails is a non-data component's `calculate`, a display's
  among them. **Before upgrading, go through the `calculate` expressions of
  each form's non-data components and look for** such a `var` outside an
  iterator's body, its source, a default and `reduce`'s initial value
  included. Name each field it needs as a path. A `conditional` reading `""`
  is still accepted. Every whole-record refusal, `null`'s included, now says
  that a publish cannot see which fields the `calculate` depends on, where it
  said a loop through it goes unseen; a client matching the old message must
  match the new one. Saving a draft does not check it. **A form already
  published is not re-checked**; a clone of it is refused at its publish. No
  migration, and JFSS's meta-schema is untouched; JFSS takes erratum E-8.
- **A form's next save or publish can be refused for an operator in a
  display's `calculate` or a non-data component's `conditional`**
  ([#948](https://github.com/sujanto-gaws/kelir/issues/948), decision
  **D-149** A). Since [#344](https://github.com/sujanto-gaws/kelir/issues/344)
  (2026-09-05) the operator check read data fields only, so a display's
  `calculate`, and a display's, layout's or button's `conditional.logic`, was
  stored with any operator. Each is now held to the Calculation Rule Registry
  as a data field's always was: a `calculate` to its `calculate` tiers, a
  `conditional.logic` to its §2.5 tier. A save or a publish answers 422
  `VALIDATION_ERROR` with an `OPERATOR_NOT_REGISTERED` detail at the
  expression's path, such as `definition.components.2.calculate`, and a
  `sum` given more than one argument there is `SUM_TAKES_ONE_ARRAY`. **What
  newly fails most often is §2.3's**: `cat`, `if`, `?:`, the comparisons and
  `and`, `or` and `!` in a display's `calculate`, which compute text or a
  boolean, and are refused there as in a field's. **Before upgrading, go
  through the `calculate` and `conditional` expressions of each form's
  non-data components, through containers and data grid rows, and look for**
  an operator the registry does not list for that property. Only a raw JSON
  box or the API writes these. A display's `calculate` computes a number,
  not text or a boolean. A draft stored before the upgrade is refused at
  its next save or publish. **A form already published is not re-checked**;
  a clone of it is refused at its publish. No migration, and JFSS's
  meta-schema is untouched; the registry takes 1.7.2, which corrects where
  its rule is enforced and not the rule.
- **A client or proxy that cached `/api/v1` GETs now refetches them**
  ([#881](https://github.com/sujanto-gaws/kelir/issues/881)). Every `/api/v1`
  response is `Cache-Control: no-store`, so nothing keeps a copy to answer the
  next request from. No in-tree client relies on caching an API response: the
  frontend reads `/auth/me` fresh on every load, and fetches a download into a
  blob. The operational routes are unchanged.

### Added

- **A restore drill** ([#959](https://github.com/sujanto-gaws/kelir/issues/959),
  NFR-AVA-004, NFR-SEC-009). `node load/drill.mjs` takes a backup by the
  timer's own command and settings, removes the stack with its volumes, restores
  both halves onto an empty stack under a new store key, and checks them by
  counts and checksums. It times the restore against the 4-hour RTO and reads
  the RPO from the timer. It ran twice on 2026-12-01, restoring 10,000
  documents and 1,000 objects each time: by hand on the development box in
  95.1 s, the run the figures come from, and in CI run 46612066175 in 40.5 s.
  CI's `restore-drill` job runs the same script only when the workflow is
  started by hand, keeps the record as an artifact, and is not a required
  check. The
  [Installation and Deployment guide](docs/operations/01.%20Installation%20and%20Deployment.md)
  §8.3 has the figures.

- **Every shell page shows where it sits** ([#968](https://github.com/sujanto-gaws/kelir/issues/968),
  NFR-USE-002). A trail above the page reads from Dashboard down, such as
  *Dashboard › Administration › Forms › Purchase requisition*. Each earlier
  crumb is a link back up, unless it is *Administration*, a label over the
  configuration and administration screens that is not a page, or a page you
  may not open. A record's crumb shows the
  title or name its page loaded, never its id, and the route's own label while
  it loads or if it cannot be read. The hierarchy is declared on each route, so
  a page opened from a bookmark reads the same as one reached by clicking. The
  dashboard, the *No access* page and the pages outside the signed-in shell
  have none.

- **Attachments and backups are encrypted at rest**
  ([#778](https://github.com/sujanto-gaws/kelir/issues/778), NFR-SEC-009,
  ADR-0049). MinIO encrypts every object under its own key (SSE-S3), the
  backend asks for that on every write, and a store without a key refuses the
  write. `minio-init` makes SSE-S3 the bucket's default and re-encrypts what an
  older store holds. **A backup is now a pair under one stamp**,
  `kelir-<stamp>.dump.age` and `kelir-<stamp>.objects.age`: the database and
  every object in the bucket (**D-122**), each streamed through `age` to
  recipients whose private key the host does not hold. `kelir-restore-objects`
  writes a store archive back into any MinIO, under any key. Both commands are
  files in `deploy/staging/`, and `encryption-at-rest.probe.sh` reads the
  store's files and both archives raw. Installation and Deployment §8 says what
  each key protects and what is lost without it.

- **The document type, role and tenant tables search**
  ([#598](https://github.com/sujanto-gaws/kelir/issues/598)). Each has a
  search box above it that matches the code or the name on the server, and the
  page and the search are kept in the address bar, as on the other lists.
  `GET /organization/tenants` takes `search`; the document type and role lists
  have taken it since #525.
- **Workflows are authored in the browser** ([#426](https://github.com/sujanto-gaws/kelir/issues/426),
  FR-WF-018, decision **D-95**). **Workflows** at `/admin/workflows` lists every
  revision, and opening one is the editor: a list of states with a table of each
  state's transitions under it. A state carries its task and who it is assigned
  to. A transition carries its action, target, who may take it, whether it
  requires a comment, and a condition built in the shared logic builder. The
  builder offers only the context the engine fills in (#706, under *Fixed*).
  **The server's verdict is the only one**:
  a refusal at save or publish is drawn on the state or transition it names,
  S12's on the comment checkbox, and anything else is listed on the form.
  **A published revision opens read-only, says why, and offers a new
  revision.** Publish saves unsaved changes first, and what the editor does not
  show, such as guards, actions and an escalation, is saved back unchanged. It
  uses the existing definition routes and adds none. The route that deprecates
  a revision, and the editor's *Deprecate* action, are in the entries below
  ([#573](https://github.com/sujanto-gaws/kelir/issues/573)). **Also
  ([#709](https://github.com/sujanto-gaws/kelir/pull/709))**:
  `workflow:definition:publish` alone may publish a saved draft as it is
  stored. The editor takes no edits while a save or publish is in flight. A
  cleared description clears the stored one. A typed `formData.` path in a
  condition counts as offered (the shared builder's new `freePrefixes`). A
  save refused because somebody published first reads the revision again and
  offers *New revision*. Unticking a task that carries an escalation, due hours
  or a priority says so.
- **A shared builder edits a JSON Logic expression visually**
  ([#686](https://github.com/sujanto-gaws/kelir/issues/686), decision
  **D-110**). One component for a form's `calculate` and `conditional.logic`
  and a workflow transition's `condition`, built from comparisons, `and`,
  `or`, `!`, arithmetic and `var`. The tier and the offered variables are
  inputs, so a form passes its field keys and a workflow the part of the
  JWSS §6.1 context the engine builds. **What it cannot show is kept, not
  rewritten.** It decides per
  node: a subtree it cannot represent stays in the tree as a raw-JSON block
  marked *Advanced*, held as the original value, and only an unrepresentable
  root opens the whole expression raw. It emits only on an edit, never a
  half-filled operand, and an untouched node goes back exactly as it came.
  It evaluates nothing itself and adds no dependency. **The workflow editor
  is its first host** (#426, above), for a transition's `condition`; it shows
  an `EXPRESSION` assignment rule's `expression` there too, but only for a
  stored rule that already uses one, because `EXPRESSION` is refused at save
  (JWSS §5.3) and is not offered. The form builder's properties panel is its
  second host, in the #688 part 2 entry below.
  JWSS §6.2 now names the Calculation Rule Registry's §2.5 tier for
  conditions, which is what the save-time check already applied.
- **A pull request marked not ready fails a check**
  ([#696](https://github.com/sujanto-gaws/kelir/issues/696), decision
  **D-112**). `Pull-request ready` fails while the body's first non-blank
  line contains *not ready* or *do not merge yet*, ignoring case, bold and
  italic markers, CRLF endings and runs of whitespace, and passes once the
  line is removed. HTML comments are removed first, as GitHub hides them, so
  a template that opens with one cannot hide the line, and a comment saying
  *not ready* does not refuse. It re-runs when the body is edited. The body
  reaches the script through an environment variable, never pasted into the
  shell. Neither pull-request workflow leaves the token in the checkout. Only
  the first line is read, so a body can still quote the line lower down. The
  [git workflow](docs/standards/05.%20Git%20Workflow.md) §4 now states the
  convention it enforces: a feature row's pull request carries the line until
  its campaign section is written. **It binds nothing until the product owner
  makes it required on `main`.**
- **A pull request whose closing keyword is followed by a list fails a check**
  ([#725](https://github.com/sujanto-gaws/kelir/issues/725)). `Pull-request
  ready` now also fails a body in which a closing keyword is followed by a
  list of issues, as in `Closes #1, #2`, because GitHub does not close every
  issue in such a list and says nothing: it links the first one only. In
  [#707](https://github.com/sujanto-gaws/kelir/pull/707) a list of three
  linked one, and another was closed by hand afterwards. Each issue with its own keyword passes,
  one per line or several on a line, and so does a list no keyword governs,
  such as `See #1, #2`. HTML comments and code are ignored, so a body can
  still quote the form it refuses. Its probes run in the same job, and the job
  stops at five minutes, so no body can hold it longer. The
  [git workflow](docs/standards/05.%20Git%20Workflow.md) §4 now cites it. Across
  eleven merged pull requests with such a list, GitHub linked only the first
  issue every time.
  **Like the not-ready line, it binds nothing until the product owner makes
  `Pull-request ready` required on `main`.**
- **A published workflow revision can be deprecated**
  ([#573](https://github.com/sujanto-gaws/kelir/issues/573), decisions
  **D-101** B and **D-108**). `POST /api/v1/workflow/definitions/{id}/deprecation`
  moves an `ACTIVE` revision to `DEPRECATED` and changes nothing else about it.
  It answers 409 `CONFLICT` on a draft or on a revision already deprecated, and
  nothing moves a revision back to `ACTIVE`; revise it, and the new revision,
  once published, takes its place. It needs the new permission
  `workflow:definition:deprecate`, which migration `0051` seeds and grants to
  the system tenant's administrator; a tenant provisioned afterwards is granted
  it too, because provisioning grants the whole catalogue except the families
  it withholds. A tenant provisioned before it is not (see *Upgrade notes*). **Approvals already running on the revision carry on**,
  because an instance keeps the revision it started on. **A document type
  still bound to it stays bound, and its next submission is refused** with 422
  `WORKFLOW_NOT_PUBLISHED` until the type is bound to a published revision.
  Once its running approvals finish, a deprecated revision no longer keeps a
  role it names from being deleted. Each deprecation writes a
  `Workflow.Deprecated` audit record, and no outbox event. Publishing a new
  revision still leaves the previous one `ACTIVE`. The workflow editor's
  *Deprecate* action is two entries below.
- **The document-type list filters by a bound workflow revision**
  ([#713](https://github.com/sujanto-gaws/kelir/issues/713),
  [#715](https://github.com/sujanto-gaws/kelir/pull/715)).
  `GET /api/v1/document-types?workflowDefinitionId={id}` lists only the types
  with a live binding to that revision: in the caller's tenant, not deleted,
  and `ACTIVE`. Its validity window is not considered, so a binding that has not
  opened yet is listed. It names one revision, not a workflow key, and composes
  with `search`, `status` and paging, with `meta.total` counting the same rows.
  An id that names nothing is an empty page, and one that is not a uuid is a 422
  naming `workflowDefinitionId`. It is for the workflow editor's *Deprecate*
  warning, which lists the types still bound in one call. It needs
  `document-type:read`, as the list always did, and adds no route or permission.
- **A workflow revision is deprecated from the browser**
  ([#713](https://github.com/sujanto-gaws/kelir/issues/713),
  [#715](https://github.com/sujanto-gaws/kelir/pull/715), #426,
  decisions **D-101** B and **D-108**). *Deprecate* sits beside *New revision*
  in the workflow editor's header and on the workflow list's rows, on an
  `ACTIVE` revision only, for a holder of `workflow:definition:deprecate`.
  **Before it does anything it warns, and lists the document types still bound
  to the revision**, read through the filter above, because deprecating may block
  their submissions until each is rebound. It names the first hundred and says
  how many more. A caller without `document-type:read`, or a list that cannot
  be read, is told the check could not be made, and may still go on or
  cancel. After it succeeds the editor shows the revision as deprecated and
  offers only *New revision*, and the list reads its rows again. **A 409 from the route** (a
  draft, or already deprecated) makes the editor read the revision again, as a
  publish's 409 does, and the list read its page again; a 403 or 404 reads
  nothing again. Nothing in the editor takes an edit
  while the deprecation is in flight. `api/workflow.ts` gains
  `deprecateWorkflowDefinition`, and the shared confirmation dialog takes a
  slot for what one sentence cannot say.
- **A workflow is drawn as a read-only graph beside its list**
  ([#687](https://github.com/sujanto-gaws/kelir/issues/687), decision
  **D-95** A, [ADR-0046](docs/architectures/adr/0046.%20The%20Builders%20Drag%20with%20Vue%20Draggable%20Plus%20and%20Draw%20with%20Vue%20Flow%20and%20Dagre,%20Off%20the%20First-Load%20Path.md)).
  The workflow editor gains **List** and **Graph** tabs. In the graph a state
  is a box and a transition an arrow labelled with its action. The initial
  state is marked *Start* and a final state *End*. **A branch is two arrows on
  one action**, not a gateway: the conditional one is dashed and marked *if…*,
  and its fallback is marked *otherwise* (JWSS §1.1, S7). A code a transition
  names and no state declares is drawn as a dashed *not declared* box, so the
  arrow keeps both ends. **It is laid out automatically every time it is
  opened, and no layout is stored** (up to 80 states or 240 transitions,
  [#721](https://github.com/sujanto-gaws/kelir/issues/721), under *Changed*):
  nothing is written into the definition,
  and `jwss-meta-v1.0.0.json` is unchanged. It follows the draft as it changes,
  an undo and a save's reply included, and nothing in it edits; an edit to
  the name, key or description draws nothing, so it keeps the reader's zoom
  and lays nothing out again. The initial state is drawn at the top wherever
  it is declared. Zoom in, zoom out and fit are named buttons a keyboard
  reaches. A screen reader hears each transition by its action, its two
  states and whether a condition decides it, and no state is described as
  something to move or delete. The graph loads only when
  its tab is first opened, and `npm run check:bundle` holds its libraries and
  their stylesheets off the first-load path. The check now also reads each
  first-load chunk's CSS, which it could not see before, and counts a
  stylesheet imported `?inline` as the JavaScript it ships in.
- **Three runtime dependencies, pinned exactly**, for the graph above:
  `@vue-flow/core` 1.48.2, `@vue-flow/controls` 1.1.3 and `@dagrejs/dagre`
  3.1.1, all MIT. They bring `@dagrejs/graphlib` 4.0.5, `@vueuse/core`,
  `@vueuse/shared` and `@vueuse/metadata` 10.11.1, `vue-demi` 0.14.10 and
  `@types/web-bluetooth` 0.0.20, all MIT. None of them is on the first-load
  path; the graph's chunk is 218.87 kB, 72.75 kB gzipped, with a 4.11 kB
  stylesheet. Kelir code does not import `@vueuse/core` itself.
- **ADR-0046 is adopted, and lint refuses the packages it turned down**
  ([#687](https://github.com/sujanto-gaws/kelir/issues/687)).
  `eslint.config.js` gains its first `no-restricted-imports` rule. It names
  zod, `@vueuse/core`, `reka-ui`, `vue-sonner`, `lucide-vue-next` (#698, under
  *Changed*), `json-logic-js`,
  `vuedraggable`, `elkjs` and `dagre`, each with its subpaths and a message citing the record,
  and a `no-restricted-syntax` rule from the same list refuses an `import()`
  of any of them. Both cover `.ts`, `.mts`, `.cts`, `.tsx`, `.vue`, `.js` and
  `.mjs`.
  `@dagrejs/dagre` is not caught by the `dagre` entry.

- **The form builder nests components on a canvas**
  ([#688](https://github.com/sujanto-gaws/kelir/issues/688), part 1, decision
  **D-86** A; FR-RAD-013). The flat list of root components becomes a palette
  of the 18 types the renderer draws and a recursive canvas: panels,
  fieldsets, every column and tab slot, and a data grid's row template, at any
  depth. Every drag has a keyboard equivalent that calls the same change:
  each list has *Add component*, and each card *Move up*, *Move down*,
  *Move to…* (only the destinations the nesting rules allow, named by path)
  and *Remove*, which asks first for a container that holds anything and takes
  the lookup bindings of its subtree with it. Focus follows each change and a
  live region announces it. The shipped editor is mounted for the selected
  node and writes only what its role allows. A node the builder does not edit
  (`steps`, `file`, `signature`, `repeater`, `spacer`, an unknown type, a role
  that disagrees with its type, or an `id` a node above it already has) is an
  *unsupported* card, saved exactly as loaded. A refusal's S10.3 path is
  resolved into the nested node it names, however deep. A type switch keeps
  what fits: a select or radio gets an option if it has none, a lookup drops
  its static options and asks for a master-data source, and a divider drops
  its text. Read-only on a published revision or without
  `rad:form:update`. `vue-draggable-plus` 0.6.1 is the one new dependency
  ([ADR-0046](docs/architectures/adr/0046.%20The%20Builders%20Drag%20with%20Vue%20Draggable%20Plus%20and%20Draw%20with%20Vue%20Flow%20and%20Dagre,%20Off%20the%20First-Load%20Path.md)),
  on the builder's lazy route only, held there by `check:bundle`.
  Part 2 replaces the shipped editor with a properties panel that builds
  expressions visually, in the entry below.
- **The form builder's properties panel edits every component it offers, and
  builds expressions visually**
  ([#688](https://github.com/sujanto-gaws/kelir/issues/688), part 2,
  decisions **D-86** A, **D-110** and **D-116**; FR-RAD-013). Each of the 18
  types is edited as far as it has properties: `columns` and `tabs` have none,
  their slots being managed on the canvas. **A data field's `calculate` and
  `conditional.logic` are built in the shared logic builder**, each in its
  registry tier: arithmetic and `var` for `calculate`, and comparisons,
  `and`, `or` and `!` as well for a condition. An expression is offered the
  data keys of its scope, which is the form's top level or, inside a data
  grid's row, that row's, and a `calculate` is not offered its own key. An
  expression the builder cannot show opens as raw JSON, marked *Advanced*,
  and is never rewritten. **An unfinished expression saves its last complete
  value**, the field says it is unfinished, and Save stays enabled. **A data
  grid gains `sequenceKey`, `defaultItems` and `validation.uniqueBy`**, which
  offer the row's data fields as the server walks the row, a layout node's in
  the row included and a nested grid's row not, and keep a loaded value that
  names none, flagged. `sequenceKey` offers no field with a `calculate` (JFSS
  S12.7), and keeps a loaded one that names such a field, flagged. **A data
  key used twice refuses Save and Publish** (JFSS §4.2): every node sharing
  it is flagged, row templates included, an alert names the keys and says the
  form cannot be saved or published, and both stay refused until they
  differ, including on a definition loaded that way. **So does a `heading`,
  `paragraph` or `alert` with neither `content` nor `calculate`** (JFSS
  §4.4): it is flagged at its content box and named in an alert until it has
  text, and a loaded one opens flagged. A `divider` has no text and is not
  flagged.
  **The validation limits and the text properties are edited too**
  (**D-116**), but only where they have an effect: `minLength`, `maxLength`
  and `pattern` on a text field or text area whose value type is `string`,
  and `minimum` and `maximum` on a number whose value type is `number` or
  `integer`. `description` goes on every data field, and `placeholder` on
  `textfield`, `textarea`, `number`, `select` and `lookup`, the types whose
  field draws one. An alert's `variant` offers the default, `info` or
  `warning`, which are the only looks the renderer draws. A limit, placeholder
  or variant loaded where the panel does not offer it is kept as loaded. A
  lower bound above its upper one is flagged and saved
  as typed, and the panel does not try a `pattern`: the server's refusal is
  shown under the box. **Clearing a field removes the property**, never
  writing `null` or `''`, except a data field's `key` and `label` and a button's
  `label`, which stay as typed for the server to refuse when empty, and a change of value type removes only the limits
  the new type cannot carry; a display node's `content` and a layout's
  `title` go too. The panel's raw boxes write only an object: an expression
  only one with one key, refused in the panel and not in the shared builder,
  so a workflow condition is unchanged, and a rule's `params` only a plain
  object, an empty box being `{}`. Anything else is marked *Not saved* and the
  last good value stays. The `params` box keeps the text as typed. A refusal
  about an expression, a rule's `params` or a limit is shown at that field. It adds no route and no
  dependency, and `JsonLogicBuilder` stays off the first-load path.
- **`PUT /document-types/{id}` takes an optional `expectedWorkflows`**
  ([#728](https://github.com/sujanto-gaws/kelir/issues/728), decision
  **D-117** A): the workflow bindings the client read, each in the shape of a
  `workflows` element. Sent with `workflows`, it makes the replacement
  conditional: a stored set that differs from it in any of
  `workflowDefinitionId`, `conditionExpression`, `priority`, `validFrom` or
  `validTo`, order ignored, is answered 409 `DOCUMENT_TYPE_WORKFLOWS_CHANGED`,
  and nothing is written. A condition is compared as the text stored, so a
  client sends back exactly what it read. Sent without `workflows`, it is a 422
  at `expectedWorkflows`, code `REQUIRES_WORKFLOWS`. A client that leaves it out
  behaves exactly as before and is not protected, so integrations should send it
  (*Fixed*, below).

### Changed

- **A role code may not begin or end with a character that shows nothing**
  ([#805](https://github.com/sujanto-gaws/kelir/issues/805), **D-120**).
  `POST /api/v1/identity/roles` with a `roleCode` whose trimmed value begins
  or ends with one of the invisible code points answers 422
  `VALIDATION_ERROR`, one `INVALID_FORMAT` detail at `roleCode` (rule
  `pattern`), checked after `REQUIRED` and `TOO_LONG`. It was stored as sent,
  so `\u{200B}ADMIN` stood beside `ADMIN` reading the same. One in the middle
  of a code is kept and counted, a role name is unchanged, and an update
  takes no code.
- **U+061C and the four Hangul fillers show nothing** (**D-121**,
  [#805](https://github.com/sujanto-gaws/kelir/issues/805)). U+061C ARABIC
  LETTER MARK, U+115F, U+1160, U+3164 and U+FFA0 join the invisible code
  points every blank check asks. A required text made only of them is
  refused with its module's blank code (`REQUIRED`, `COMMENT_EMPTY` and the
  others #797 lists), and an optional one is absent, as U+200B already was.
  No other answer moves.
- **A pattern in a shape a browser may take exponential time on is refused
  where a definition is written**
  ([#604](https://github.com/sujanto-gaws/kelir/issues/604), decision
  **D-93** A). A group repeated without an upper bound (`*`, `+` or `{n,}`,
  lazy or not) is refused when its body is one item that is itself repeated
  without one, such as `(a+)+`, `([a-z]*)*` or `((a+))+`, or when its body is
  an alternation, such as `(cat|dog)+` or `(?:[a-z]|[a-z0-9])*`. `POST` and
  `PUT` on `/api/v1/rad/forms`, a new revision carrying a definition, and a
  publish answer 422 `VALIDATION_ERROR` with a detail coded
  `PATTERN_BACKTRACKING_SHAPE` at the pattern's path. That covers
  `validation.pattern` and every `regex` rule, whatever its `scope`, in row
  templates too. The server's `regex` crate does not backtrack, and the
  browser's engine, which runs the same rule, does:
  `(?:[a-z]|[a-z0-9])*$` was measured splitting in Firefox and WebKit. **The check names
  these two shapes and no others.** A group of more than one item, such as
  `([a-z]+\.)+`, is stored, and so is `(a+b?)+`, which is exponential: a
  pattern the check accepts is one it does not name, and a browser may still
  take exponential time on it. **`(png|jpg)+` is refused too**: drop the
  repeat, or repeat a group of more than one item, such as
  `^(png|jpg)(,(png|jpg))*$` for a list. A pattern that is also divergent,
  such as `(\w*)*`, is reported as the divergence alone. ADR-0038 and the
  Validation Rule Registry are amended; see *Upgrade notes* for forms already
  stored.
- **The database connection requires TLS to any host that is not local**
  ([#803](https://github.com/sujanto-gaws/kelir/issues/803), NFR-SEC-010,
  **D-119** C). The backend forced `sslmode=prefer` on every connection, which
  falls back to plaintext without a word and overrode any `sslmode` in
  `KELIR_DATABASE_URL`. Now a host other than `localhost`, `127.0.0.1`, `::1`,
  `[::1]`, `host.docker.internal`, `postgres` or a socket path dials with `require` at
  least, and the URL's `sslmode` is honoured; a weaker one at such a host is
  refused at startup. `KELIR_DATABASE_SSL_MODE` (`require` or `verify-full`)
  raises the mode on any host, and `verify-full` checks the server's
  certificate against `KELIR_DATABASE_SSL_ROOT_CERT`. `require` encrypts and
  does not authenticate the server; `verify-full` does both. A local host dials
  with the URL's `sslmode`, or `prefer` when it has none. The staging compose file passes both settings through, empty by
  default, and mounts `db-tls/` beside it read-only at `/etc/kelir/db-tls`.
- **The backup unit runs as root, and `deploy.sh` checks it before
  deploying** ([#778](https://github.com/sujanto-gaws/kelir/issues/778)). The
  unit reads MinIO's pair from `.env` and reaches MinIO through Docker;
  `pg_dump` still runs as `postgres`. `deploy.sh` refuses an installed backup
  command from before #778, before it pulls or builds anything, and with no
  backup unit installed it deploys without a pre-deploy backup and now says so
  on stderr.
- **The texts that told an administrator to retire a workflow revision now
  name what does it** ([#573](https://github.com/sujanto-gaws/kelir/issues/573)).
  Deleting a revision that approvals still run on is refused, as before, and
  the message now names the deprecation route for that revision.
  The `ROLE_NAMED_BY_PUBLISHED_DEFINITION` refusal on a role delete says to
  deprecate the old revision rather than delete it. Migration `0051` rewords
  `workflow:definition:delete`'s description from *Retire a workflow
  definition* to *Delete a workflow revision that no running approval uses*;
  the code is unchanged.
- **The pull-request title check no longer writes the title into its shell step**
  ([#702](https://github.com/sujanto-gaws/kelir/issues/702)). GitHub substitutes an expression in
  `run:` before the shell parses it, so a title holding `"` and `$(…)` would have run as shell in the
  job, which had a read-only token and no secrets. The title and number now reach
  `check-pull-request-title.sh` through `env:`, so a title is only ever data.
- **Creating a tenant refuses a code whose integration secrets would share
  names with a live tenant's** ([#655](https://github.com/sujanto-gaws/kelir/issues/655),
  decision **D-102** B). `POST /api/v1/organization/tenants` answers 422
  `VALIDATION_ERROR` with one detail on `tenantCode`, coded
  `SECRET_NAMESPACE_IN_USE`, when the new code's
  `KELIR_INTEGRATION_SECRET_<CODE>__` prefix equals a live tenant's or one
  starts with the other: `A_B` beside `A-B`, `ACME__X` beside `ACME` and the
  other way round, `ACME_` beside `ACME`. The detail does not name the other
  tenant. A deleted tenant's code does not block; a code identical to any
  tenant's, live or deleted, is still 409 `CONFLICT` from the unique index, as
  before, unless a live tenant's prefix overlaps it, which is answered 422
  first: with `GONE` deleted and `GONE__X` live, creating `GONE` again is the
  422. Until now such a tenant was created,
  and the names the two shared answered `SECRET_NAME_NOT_PERMITTED` for both.
- **Creating a department refuses a code that is a workflow scope word**
  ([#767](https://github.com/sujanto-gaws/kelir/issues/767)).
  `POST /api/v1/organization/departments` answers 422 `VALIDATION_ERROR` with
  a detail on `departmentId`, coded `RESERVED_DEPARTMENT_CODE`, when the code
  is `OWNER_DEPARTMENT` or `REQUESTED_DEPARTMENT`, JWSS §5.1's
  `departmentScope` words. The check is made on the trimmed code, as it is
  stored, and is case-sensitive, so `owner_department` is still an ordinary
  code; it comes before the 409 `CONFLICT` for a code a live department
  already holds. Until now such a department was created and no scope could
  name it: a workflow's resolver and the inbox read the words as scopes before
  any code. JWSS takes R-20, which changes no shape. See *Upgrade notes* for a
  department already so coded.
- **A requested department must be a live department of the tenant**
  ([#763](https://github.com/sujanto-gaws/kelir/issues/763)). A `DEPARTMENT_ROLE` rule scoped to `REQUESTED_DEPARTMENT` now
  resolves only when the document's `requested_for_department_id` names a
  department of the document's tenant that is not deleted, as
  `OWNER_DEPARTMENT` already did (**D-99**). An `INACTIVE` department still
  resolves. Until now the id was taken as it was, so a requested department
  deleted since the draft, or another tenant's, which the column's foreign key
  admits, routed the task and passed the edge. Now a submit or resubmit whose
  task is scoped to it answers 422 `VALIDATION_ERROR` with a detail coded
  `ASSIGNMENT_UNRESOLVED` at the assignment's `departmentScope`, whose message
  names the department, and writes nothing; a decision through an edge scoped
  to it is refused the same way at the edge's `departmentScope`, and the
  document keeps its status. A reassign of a task whose only decision edges
  are scoped to it answers `TARGET_CANNOT_DECIDE` for every target, and once
  claimed such a task leaves its holder's inbox, its count, both dashboard
  cards and its page, as #635's tasks do. A task already raised keeps the
  department it stored, and its claim is unchanged unless no decision edge
  resolves (#761, below); that a department delete
  counts no document or task naming it is
  [#902](https://github.com/sujanto-gaws/kelir/issues/902). JWSS takes R-21,
  which changes no shape. No migration.
- **An unclaimed task nobody can decide is not offered, and its claim is
  refused** ([#761](https://github.com/sujanto-gaws/kelir/issues/761),
  the product owner's option A). An open task
  whose state has at least one `APPROVE`, `REJECT` or `RETURN` edge, none of
  which resolves (a deleted role, a department scope that does not resolve,
  a `USER` or `OWNER` that is not a live user of the tenant), was hidden only
  from the holder who had claimed it (#530, #635, #762). Unclaimed, it stayed
  on every holder of its role's inbox, and the first to claim it then lost
  sight of it. It is now left off every caller's inbox, its count, both
  dashboard cards and its page, which answers 404, and a claim of it answers
  422 `VALIDATION_ERROR` with a detail coded `ASSIGNMENT_UNRESOLVED` at
  `allowedBy` and writes nothing. The claim asks, under the instance lock, the
  same SQL clause the inbox reads. A task with one resolving decision edge, or
  with none, such as a correction task that only `RESUBMIT` leaves, is offered
  and claimable as before. An administrator finds the department kind on the
  Roles page's open tasks of the edges' role, and an unclaimed task of any
  kind under the role it is offered to; a claimed task whose edges name a
  person still has no finder
  ([#893](https://github.com/sujanto-gaws/kelir/issues/893)). JWSS takes R-22,
  which changes no shape. No migration.
- **Publishing a workflow definition refuses a department code that is not
  live** ([#764](https://github.com/sujanto-gaws/kelir/issues/764),
  **D-142**). A `DEPARTMENT_ROLE` rule in a
  task's `assignment` or a transition's `allowedBy` whose `departmentScope`
  is a department code, not `REQUESTED_DEPARTMENT` or `OWNER_DEPARTMENT`,
  must name a live department of the tenant. Until now a code that was
  deleted, or that no department had, published cleanly, and every task or
  decision scoped to it was then refused as `ASSIGNMENT_UNRESOLVED` in front
  of whoever reached it. The publish now answers 422 `VALIDATION_ERROR` with a
  detail at each such `…departmentScope`, `rule: "liveDepartment"`, coded
  `DEPARTMENT_NOT_LIVE`, whose message names the code; these details come
  after the `ROLE_NOT_LIVE` ones, and the revision stays a draft. An
  `INACTIVE` department is live; another tenant's department of the same code
  is not. A `ROLE` rule's scope (still `ROLE_TAKES_NO_SCOPE`) and a task's
  `escalation.assignment` are not checked. The publish holds the departments
  `FOR KEY SHARE`, after its roles, and a department delete now locks its row
  `FOR UPDATE` in one transaction with its dependents count and its write, so
  the two do not interleave: a publish waiting on a delete is refused, and a
  delete waiting on a publish then deletes. The delete's lock also makes it
  wait for any open transaction that is inserting a row pointing at the
  department, and it then counts that row. No delete is refused because a
  published revision names the department, which is
  [#902](https://github.com/sujanto-gaws/kelir/issues/902)'s, and a revision
  already published is not re-checked. JWSS takes R-23, which changes no
  shape. No migration.
- **A transition that would raise a task nobody can decide is refused**
  ([#765](https://github.com/sujanto-gaws/kelir/issues/765), **D-141** E). #509 refused the raise only when an edge out of the
  state named a role that is not live. An edge whose department scope, user
  or owner could not resolve did not stop it, so a submit, resubmit or
  decision answered 200 and raised a task every decision on which was then
  refused as `ASSIGNMENT_UNRESOLVED`, and which #530, #635, #762 and #761 then
  hid. Where a task is raised, after its own `assignment` and after #509's
  role check, the state's `APPROVE`, `REJECT` and `RETURN` edges are now
  judged by the meaning the inbox hides a task by: a `USER` whose `userId`
  parses as a uuid and names a live user of the tenant, `OWNER` with a live
  creator, a live `ROLE`, and a `DEPARTMENT_ROLE` with a live role and a
  scope that resolves. An `INACTIVE` department and a user's `status` are not
  read. One resolving edge is enough. When there is at least one and none
  resolves, the transition answers 422 `VALIDATION_ERROR` with one detail per
  decision edge, in definition order, coded `ASSIGNMENT_UNRESOLVED`, `rule:
  "assignment"`, at `transitions.<from>.<action>.allowedBy.<field>`, whose
  message gives the edge's reason, and writes nothing: a refused submit leaves
  the document `DRAFT` with no instance, task, history row or outbox event, a
  refused resubmit leaves it `RETURNED` with its number, and a refused
  decision leaves its task open and the document's status unchanged. A
  `GAPLESS` numbering rule uses no number; a rule that allows gaps loses the
  first submission's, as it already did for `OWNER_DEPARTMENT` (#699). A state
  with no decision edge, such as a correction task that only `RESUBMIT`
  leaves, raises its task as before. No lock is added: users and departments
  are read unlocked, so one deleted between the check and the commit can
  still strand a raised task, which every decision then refuses and the inbox
  hides. A task already raised is not re-judged, and nothing cancels one
  (ADR-0042 stands whole); its repair stays the data (Installation and
  Deployment §9). JWSS takes R-24, which changes no shape. See *Upgrade
  notes*. No migration.
- **The SRS names the builder pair** ([#685](https://github.com/sujanto-gaws/kelir/issues/685)).
  FR-RAD-013 (`Should`): a form definition is authored from the browser, with nested containers
  and visually built expressions. FR-WF-018 (`Should`): a workflow definition is authored,
  revised, published and explicitly retired from the browser. Both cite **D-86**, **D-95**,
  **D-98** and **D-101**. SRS §10's two drag-and-drop lines are struck: the workflow builder is a
  list editor with a read-only graph, not a drag-and-drop designer. SRS v0.10, 167 FRs; MVP scope
  is unchanged. Decision **D-109**.
- **The design documents say PostgreSQL only, and the SDD reaches `v1.0.0`**
  ([#963](https://github.com/sujanto-gaws/kelir/issues/963),
  [#1035](https://github.com/sujanto-gaws/kelir/issues/1035)). Every line in the
  SDD, the Database Schema, architecture documents 01 and 02 and the coding
  standard that offered MariaDB as optional now cites ADR-0003, PostgreSQL
  only; the SRS's own MariaDB lines are left to the product owner. SDD §14 now
  runs through the builder pair and hardening, §15 states how FR-API-004 is met
  by `ApiDoc` and three checks, and §17 lists what remains before and
  after `v1.0.0`. The User Manual's numbering rule now says a template without
  `{sequence}`, or with an unknown placeholder, is refused at save
  ([#867](https://github.com/sujanto-gaws/kelir/issues/867)), and the
  installation guide's service count, ClamAV port, deploy variables and backup
  time zone match `deploy/`. A new test,
  `the_served_method_and_path_pairs_are_the_documented_pairs`, holds the served
  (method, path) pairs equal to the documented ones in both directions. It
  closes the blind spots the two earlier checks had: a route registered by
  `route_service`, `nest_service` or `fallback`, and an extra method offset by a
  phantom operation. No product code changes.

- **Publishing a workflow definition refuses one that names a role that is
  not live** ([#572](https://github.com/sujanto-gaws/kelir/issues/572),
  **D-111**). A definition naming a deleted role, or a role code no role
  has, as `ROLE` or `DEPARTMENT_ROLE` in a task's `assignment` (an object)
  or a transition's `allowedBy` (an object, or the shorthand `"ROLE:X"`,
  which only `allowedBy` takes), published, and the first document submitted
  to it was refused as `ASSIGNMENT_UNRESOLVED`. The publish now answers 422
  with a `ROLE_NOT_LIVE` detail at each path that names such a role, and the
  definition stays a draft. Saving a draft does not check its roles. The
  publish holds the roles it names until it commits, so a role delete
  running at the same moment cannot slip past it. Revisions already
  published are not re-checked.

- **Icons come from `@lucide/vue`** ([#698](https://github.com/sujanto-gaws/kelir/issues/698)).
  `lucide-vue-next` is deprecated on npm, and its successor from the same
  project, `@lucide/vue`, replaces it at exactly 1.54.0 in every import. A
  configured menu's `icon` name resolves as it did, old names and the
  `…Icon` and `Lucide…` spellings included, and their kebab-case forms
  (`file-cog-icon`, `lucide-file-cog`); only a name that is an export but
  not an icon, such as `Icon`, now draws the neutral circle.
  **The icon set is off the first load**: the navigation looked a configured
  entry's icon up in the whole package, which put all of it on every
  sign-in, and the successor's larger set grew that from 245,578 to 280,290
  bytes gzipped. Each configured icon now loads in a chunk of its own
  (`layouts/menuIcon.ts`, through a map of about 1,870 icons in
  `menuIconModules.ts` that is itself loaded lazily), so **an entry's icon may
  appear a moment after the menu draws**. An icon that cannot be fetched draws
  the circle and is fetched again the next time it is drawn. First load is
  93,886 bytes gzipped, measured with #687's graph in the tree.
  `check:bundle` fails if first load carries more than
  100 of the package's modules; it carries 28. ESLint now refuses
  `lucide-vue-next`, and the other packages ADR-0046 names.

- **The form builder's properties panel replaces its component editor**
  ([#688](https://github.com/sujanto-gaws/kelir/issues/688), part 2).
  `FormComponentEditor` is gone, and `FormPropertiesPanel` is mounted for
  the selected node in its place. What the old editor did is kept: the type
  switches, the seeded rule parameters, the note on an unbound lookup, the
  five rules and their test ids, and the server's messages at their field.
  **`calculate` and `conditional.logic` are no longer typed as raw JSON**;
  they are built visually (*Added*, above). A rule's `params` stay raw JSON
  (**D-110**). **What the panel does not show is saved as loaded**:
  `defaultValue`, `readOnly`, `calculateMode`, `validation.format`,
  `validation.enum`, `validation.uniqueItems` and `validation.messages`, a
  data grid's `calculate`, a layout's `grid`, a button's
  `theme`, a rule outside the five, a limit or placeholder on a type not
  offered one, an alert's `variant` other than `info` or `warning`, and a
  button loaded with an action other
  than `submit`, which is shown read-only. The save body and `api/rad.ts` are
  unchanged.

- **A validation rule without the parameter it needs is refused at save and
  publish** ([#722](https://github.com/sujanto-gaws/kelir/issues/722)). Such
  a rule was saved and published without error, and then an empty `regex`,
  `notMatchesField` or `notOneOf` accepted every filled-in value at submit,
  and an empty `matchesField` or `oneOf` refused every one. Creating,
  updating and publishing a form now answer 422 with an S10.3 detail at
  `definition.components.N.rules.M.params.<param>`: `RULE_PARAM_MISSING` when
  `target`, `pattern` or `values` is absent, or empty (`""` for `target` and
  `pattern`, `[]` for `values`);
  `RULE_PARAM_INVALID` when it is the wrong JSON type, or when a `target`
  names the rule's own field; and `RULE_TARGET_NOT_FOUND` when a `target`
  names no data field in the record the rule is checked against at submit,
  which is the form's top level or the rule's own data grid row. Publish
  re-checks the stored draft. The other five registered rules are not
  checked. **Revisions already published are not re-checked, and submit is
  unchanged**: a published one is corrected by a new revision. The form
  builder marks an empty parameter under the rule's parameters box from the
  moment *Add rule* writes it, naming the parameter and what the rule would
  do. It does not disable Save or Publish, and the server's message replaces
  it. The Validation Rule Registry (1.6.0) marks each rule's required
  parameter, and JFSS takes erratum E-4.

- **A `regex` rule's non-string `flags` and an empty `validation.pattern` are
  refused at save and publish**
  ([#735](https://github.com/sujanto-gaws/kelir/issues/735),
  [#736](https://github.com/sujanto-gaws/kelir/issues/736)). A `flags` of `true`, a number, a list, an object or
  `null` was checked at save as no flags and built at submit as its text, and
  the browser could not build most of them, so the two sides could decide a value
  differently. An empty keyword pattern was stored and accepted every value.
  Creating, updating and publishing a form now answer 422: `RULE_PARAM_INVALID`
  at `definition.components.N.rules.M.params.flags`, with the rule's pattern
  not also judged, and `RULE_PARAM_MISSING` at
  `definition.components.N.validation.pattern`. An absent `flags`, `""`, and a
  keyword left out still save. **Revisions already published are not
  re-checked, and submit is unchanged.** Validation Rule Registry 1.8.0; JFSS
  takes erratum E-6.

- **Publishing a workflow definition refuses a `departmentScope` on a `ROLE`
  rule** ([#613](https://github.com/sujanto-gaws/kelir/issues/613),
  **D-114**). A `ROLE` rule in a task's `assignment` or a transition's
  `allowedBy` (an object; the shorthand `"ROLE:X"` cannot carry a scope)
  could carry a `departmentScope`, and the definition published cleanly and
  offered the task to every holder of the role in the tenant: the scope was
  ignored, and the author saw nothing wrong. The publish now answers 422
  with a `ROLE_TAKES_NO_SCOPE` detail at each `…departmentScope` that
  carries one, `""` included, ahead of any `ROLE_NOT_LIVE` detail, and the
  definition stays a draft. A role within a department is
  `DEPARTMENT_ROLE`, which is unchanged. Saving a draft does not check it,
  and a task's `escalation.assignment` is not checked. **Revisions already
  published are not re-checked, and keep assigning tenant-wide.** No
  migration and no schema change: JWSS takes revision R-16, and its
  meta-schema is untouched.

- **The workflow graph is not drawn above 80 states or 240 transitions,
  whichever is reached first** ([#721](https://github.com/sujanto-gaws/kelir/issues/721),
  approved by the product owner on 2026-10-26). One layout of a large
  definition held the tab for seconds: 1.9 s at 80 states and 45 s at 300 on
  a laptop. Above the ceiling the **Graph** tab shows one sentence instead,
  announced as a status: how many states and transitions it has, the ceiling,
  and that the **List** tab reads and changes the workflow. Each count is
  checked alone, so 81 states or 241 transitions declines and 80 and 240 is
  drawn; a code no state declares counts as a state, as the graph would draw
  it. **The check runs before the graph's chunk is loaded**, so a declined
  workflow fetches neither dagre nor Vue Flow. An edit, an undo or a save
  that crosses the ceiling while the tab is open swaps the graph and the
  sentence. The ceiling is one constant, and the graph's caption counts with
  the same function as the check. The measurement in
  `build-a-workflow.spec.ts` still times 20, 40 and 80 states, and checks the
  decline at 150 and 300.

- **A release record's follow-up after a wrapped line at column 0 is read**
  ([#563](https://github.com/sujanto-gaws/kelir/issues/563)). Rule 10 of
  `releases_are_independently_verified.rs` ended a record's follow-up list at
  the first line not indented with a space or a tab. So a wrapped line written
  back at column 0, or indented only with a non-breaking space, hid every
  follow-up row after it, though Markdown still shows those rows in the list.
  Such a line now joins the row above it, and the rows after it are read. The
  list still ends at a column-0 line after a blank line, and at one that
  starts a block of its own: a list item, a quote, a heading, a fence or a
  thematic break. No release record on `main`, now or at any earlier commit,
  changes verdict.

- **A release record's pass is read from its *Independent pass* row**
  ([#568](https://github.com/sujanto-gaws/kelir/issues/568)). Rules 1, 2 and
  7 of `releases_are_independently_verified.rs` read every path to a
  verification record anywhere in a record: in a link's title, in a second
  `(…)` after a link, in a code span, in a fenced block or in prose. So a
  record whose row copied an earlier release's citation passed whenever a
  newer record's path appeared anywhere else in it. From `v0.5.0`, the first
  record with the row, they now read only the links the Pre-flight table's
  *Independent pass* row renders, at `HEAD` and at the tag: not a link that
  a `|` splits across two cells, one inside an HTML comment or tag, or one
  in a fenced block that a fence line with text after it did not close. A
  record with no such row is refused, naming it. Records 03 and 04, which cite their pass
  elsewhere, are read as before. The checks that a citation resolves and that
  its reader built none of the release still read every citation. No release
  record on `main`, now or at any earlier commit, changes verdict.

- **An attachment's upload, its download and the scan worker stream**
  ([#834](https://github.com/sujanto-gaws/kelir/issues/834), decision
  **D-140**, NFR-PERF-004). Each held the whole file in memory, up to the cap.
  An upload now holds about one part, 5 MiB. A file that ends inside it is one
  `put` after the body. A longer one is a multipart upload, sent a part at a
  time, and it is not an object until it completes, so `categoryId` may still
  follow `file` and a refusal leaves no object. A guard aborts the upload when
  it is dropped, so a client that disconnects ends it too. For a 25 MiB file
  the most held went from 26,214,552 bytes to 5,624,946 for the upload, from
  26,214,400 to 109,664 for the download, and from 26,214,400 to 3,505,084 for
  the worker. **What moves for a caller is which of two faults is answered**,
  because the permission and the document are now checked before the body: a
  refused caller sending a body that is over the cap, or malformed, gets 403 or
  404 where it got 422 or 400.
  A file longer than a part also meets the store as it is read, so a store
  that fails answers 500 ahead of a fault later in the body. A request with
  one fault answers as before, and scanning stays asynchronous. **A download
  that fails after its headers truncates**: the connection closes short of
  `Content-Length`, and the client sees a transfer that broke. A reader that
  stops for a long time can lose the transfer the same way, and
  `Attachment.Downloaded`, recorded when the stream starts, can name a transfer
  that failed partway. A `description` or `categoryId` part is still read whole,
  up to the cap ([#845](https://github.com/sujanto-gaws/kelir/issues/845)). A process killed mid-upload leaves hidden parts, never
  an object, for the store to clear. No migration and no new setting: object
  keys and rows are unchanged
  ([Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
  §7.1 says what a restricted store credential needs).

### Fixed

- **`serde_json` 1.0.157 closes three advisories**
  ([#835](https://github.com/sujanto-gaws/kelir/issues/835), decision
  **D-160**). `kelir-backend/Cargo.lock` moves it from 1.0.151.
  RUSTSEC-2026-0650: parsing a `Value` from untrusted input could overflow
  the stack through the `$serde_json::private::RawValue` key and abort the
  backend; it applied because `sqlx` and `axum` turn on the `raw_value`
  feature. RUSTSEC-2026-0649: a `RawValue` deserialized from a `Map` skipped
  JSON validation. RUSTSEC-2026-0659: a `bool` map key could produce an error
  message that is not UTF-8. All three were published on 2026-12-06.

- **A party role assignment audits the role that was stored**
  ([#1058](https://github.com/sujanto-gaws/kelir/issues/1058), NFR-AUD-004,
  FR-MDM-009). `.Created` holds the stored role and profile, not the request's
  `hasProfile`, and `.Updated` the fields that moved; the audit search withholds
  role rows' values without `master-data:party-role:read`. **`{Role}.Created`'s
  new value no longer holds `partyId` either**
  ([#1078](https://github.com/sujanto-gaws/kelir/issues/1078), FR-AUD-002): it
  is the role and its profile as `GET .../roles` reads them, and the stored
  role has no such key. The party code survives in the values only as
  `profile.partyId`, on a system role with a profile; a tenant role type, or a
  system role without a profile, carries it nowhere. The row's `object_id`
  still names the party. Rows written before #1058 keep their shape, with
  `partyId`, `roleTypeId` and `hasProfile`; the keys are in the Database
  Schema §10.2, "Audit events".

- **A long unbroken title no longer makes a page scroll sideways at tablet
  width** ([#1026](https://github.com/sujanto-gaws/kelir/issues/1026),
  [#961](https://github.com/sujanto-gaws/kelir/issues/961), NFR-USE-001). At
  768 px, a document title with no spaces pushed the page wider than the
  screen: the document page by about 1,200 px, the task page by about 950 px
  and the dashboard by about 725 px. The document page's heading and the task
  page's title now wrap and keep the whole title; the dashboard's *What you
  touched last* row cuts it short, as the task rows above it already do, and
  shows it in full on hover. A browser test at 768 px now covers the
  dashboard, a list, a document with its six tabs, and the approval on its
  task, with the sidebar open and closed. The `/documents` list, the task inbox and the
  notifications are not yet checked at that width with a long title
  ([#1028](https://github.com/sujanto-gaws/kelir/issues/1028)).
- **Concurrent audited writes in one tenant no longer fork its audit chain**
  ([#995](https://github.com/sujanto-gaws/kelir/issues/995), ADR-0052,
  FR-AUD-003, NFR-SEC-006). `audit::record` read the tenant's latest row and
  inserted the next as two separate statements, so two writers, on one
  backend or two, could read the same head and both chain to it. Every row
  was whole and the trigger still refused rewrites, but a verifier reported
  the later sibling as a break, in the words it uses for tampering. Each
  append now runs in a short transaction of its own under a per-tenant
  advisory lock, taken before the head is read and released by the commit.
  A row's time is also never earlier than its head's plus one microsecond,
  so clock skew between backends no longer breaks the walk by time; under
  skew a row's time can be later than when it was written, by up to the
  skew. Writers for different tenants do not wait on each other. No
  migration, no grant, and no change to the hash format. **Forks stored by an
  earlier version remain**: nothing re-chains them, and a verifier still
  reports each as a break, which is not tampering. **Known limits**: one
  tenant's audit writes now run one at a time, and a writer waiting on the
  lock holds a pooled connection, so a burst of audits for one tenant can
  delay requests that write none. The load test on the release images saw no
  lock wait, but its only audited writes are sign-ins, so it does not measure
  that cost (SDD §13.4). Kelir ships no verifier an operator can run, and audits are
  still written after the change they record commits, so trail order can
  differ from commit order. Database Schema §10.2, "How a row is appended";
  Installation and Deployment §9 and §10.2.

- **A scan result is audited on its attachment**
  ([#1004](https://github.com/sujanto-gaws/kelir/issues/1004),
  NFR-AUD-001 and 003). The scan worker moved an attachment from `PENDING`
  to `CLEAN`, `INFECTED` or `FAILED` with no audit row. Each result now writes
  `Attachment.ScanCompleted` (`SCAN_RESULT`) with no actor and
  `virusScanStatus` before and after, after the status update commits. A
  second scan of the same attachment, or one that did not finish, writes
  none. What may be downloaded, and when, is unchanged. The event is listed
  in the Database Schema §10.2, "Audit events".

- **A lockout is audited on the account it locks**
  ([#1003](https://github.com/sujanto-gaws/kelir/issues/1003),
  NFR-AUD-001 and 002, NFR-SEC-008). The fifth failed sign-in locked the
  account with no audit row of its own: the lock reached only the log. It now
  writes `Security.AccountLocked` (`LOCK`) on the user, with no actor and
  `lockedUntil`, the value stored in `users.locked_until`. A lock the right password clears at once writes
  none, a sign-in refused during the lock writes only its refusal, and a
  burst of guesses writes one. The event is listed in the Database Schema
  §10.2, "Audit events".

- **A master-data change routed through approval is audited on its record**
  ([#1002](https://github.com/sujanto-gaws/kelir/issues/1002),
  NFR-AUD-001, 003 and 004, FR-MDM-009). Raising a governed change parked a
  Party or Facility at `PENDING_APPROVAL`, and the decision that settled it
  applied or refused it, with no audit row on the record. A submit now writes
  `Party.ChangeRequested` (or `Facility.`), and the settling decision
  `Party.ChangeApproved`, with the fields that moved before and after,
  `Party.ChangeRejected`, with the reason and no values, or
  `Party.ChangeWithdrawn` (`CANCEL`) the same way when the document ends
  `CANCELLED`. The values are read
  in the settling transaction; the rows are written after it commits, by the
  audit chain's one writer. A change already settled writes no second row.
  The events are listed in the Database Schema §10.2, "Audit events".

- **A tenant edit audits the row that was stored**
  ([#1001](https://github.com/sujanto-gaws/kelir/issues/1001),
  NFR-AUD-001 and 002, FR-AUD-002). `Tenant.Updated` built its new value
  from the request, so an edit that sent only a status audited the name as
  `null`. Both halves now hold `name` and `status` as stored, and "before" is
  read after the edit locks the tenant's row, so two concurrent edits audit
  one history. Rows written before the fix keep their old shape. The keys
  are listed in the Database Schema §10.2, "Audit events".

- **A role's creation, edit and delete audit the row that was stored**
  ([#1000](https://github.com/sujanto-gaws/kelir/issues/1000),
  NFR-AUD-001 and 002, FR-AUD-002). Every `Role.*` event held only the
  permission ids the request sent, so an edit that renamed a role audited
  `PERMISSION_CHANGE` with no permissions, and a delete audited none.
  `Role.Created`'s new value, both halves of `Role.Updated` and
  `Role.Deleted`'s old value now hold `name`, `description` and
  `permissionIds` as stored. `Role.Updated` is `PERMISSION_CHANGE` only
  when the set of permissions changed, and `UPDATE` otherwise. Its
  "before" is read after the edit locks the role's row. Rows written
  before the fix keep their old shape. The keys are listed in the
  Database Schema §10.2, "Audit events".

- **A user's creation and edit audit the row that was stored**
  ([#795](https://github.com/sujanto-gaws/kelir/issues/795),
  NFR-AUD-001 and 002, FR-AUD-002). `User.Updated` built its new value
  from the request, so a partial edit audited `null` for every field it
  did not send and a padded value untrimmed. Neither half held the
  department or the roles, so placing a user in a department, taking
  them out of it, or granting a role left no trace in the trail.
  `User.Created` held the untrimmed address and no department. Both
  halves of `User.Updated` now hold `email`, `displayName`, `status`,
  `departmentId` and `roleIds` as stored. Its "before" is read after the
  edit locks the user's row, so a concurrent edit cannot come between
  them. `User.Created`'s new value holds the same five keys, with
  `username`. Rows written before the fix keep their old shapes. The
  keys are listed in the Database Schema §10.2, "Audit events".

- **The backend holds no connection as the schema's owner while it
  serves** ([#991](https://github.com/sujanto-gaws/kelir/issues/991),
  ADR-0051). Sometimes one of the owner's connections, the one that ran
  the last `REVOKE` of the narrowing, stayed open, idle, for as long as
  the backend served. The owner migrated through a pool, whose close
  could return with a connection that was still being handed back
  (sqlx 0.8.6, launchbadge/sqlx#3217), and since
  [#856](https://github.com/sujanto-gaws/kelir/issues/856)'s fix (#987)
  nothing dropped the closed pool before the server stopped. The owner now has no
  pool: startup opens one connection as the owner, migrates and narrows
  on it, and closes it before the server binds, so a start takes one
  owner's connection, not up to two. The connections are now named in
  `pg_stat_activity`: `kelir-migrate` for the owner's, `kelir` for the
  serving role's, unless the URL names them itself.
- **The shipped Caddyfile spreads traffic across backends**
  ([#854](https://github.com/sujanto-gaws/kelir/issues/854)). Its
  upstream is now `dynamic a` on `backend`, re-read every 10 seconds, in
  round robin, so with the backend scaled each instance gets every other
  request. A connection an instance refuses, as it does while starting
  or stopping, is retried on another for up to 5 seconds, and benches it
  for 2: CI's failover step stopped one of two under traffic and all
  454 requests answered 200, 115 of them while it was down, the retry
  counted by Caddy's admin API. A lone backend restarted was served
  again 1.9 seconds after it was ready (CI's restart step requires 5). Caddy runs no active health
  check on a dynamic upstream, so a backend that is listening and
  failing still gets its share; that, and writes during a stop, are
  unmeasured. Before, `reverse_proxy
  backend:8080` sent each new connection wherever the name resolved and
  kept the split in its pool, so 300 requests sent one at a time all
  reached one instance. CI's `Caddy spreads two backends` job runs two
  behind the file as shipped and fails unless the split is even within
  5 %. With one backend, as the shipped compose file starts, the one change
  is that a restarted backend is served about 2 seconds after it is
  ready, where the old file served it at once. The upgrade note's copy
  replaces an edited Caddyfile with the shipped one, which has both this
  `dynamic a` change and
  [#771](https://github.com/sujanto-gaws/kelir/issues/771)'s `Cache-Control`
  rules, so a deployment that edited its Caddyfile keeps a copy first and
  carries its own edits over by hand into the shipped file
  ([#1079](https://github.com/sujanto-gaws/kelir/issues/1079)). A deployment
  that keeps its own file instead carries both changes into it by hand;
  without #771's, the deploy fails at `check_bundle_caching`.

- **A stop finishes the work in hand**
  ([#856](https://github.com/sujanto-gaws/kelir/issues/856)). On
  SIGTERM, which `docker stop` sends, or on Ctrl-C, the backend stops
  accepting connections, answers the requests it already holds, waits
  for a reset mail it has handed off, and stops the attachment scanner,
  the notification sender and the outbox worker, then exits. The whole
  stop is bounded at 8 seconds, inside Docker's 10, which the shipped
  compose files now pin as `stop_grace_period: 10s`. Whatever is still
  running then is aborted and logged: a request still being handled is
  answered 503 `SHUTTING_DOWN`, a change it had not committed is rolled
  back and one it had committed stands (the 503 says to check before
  repeating), a reset mail still sending is not sent, and a worker's
  claimed rows return when their lease passes, as after a crash. A stop
  that overran still exits 0. A stop that arrives while the backend is
  still starting, for example while its migrations wait on a database
  that does not answer, ends the startup at once, also with exit 0.
  Before, the backend ignored SIGTERM, so `docker stop` waited 10
  seconds and killed it (`Exited (137)`), and the requests and the reset
  mail in flight were lost.

- **Two backends send each notification email once**
  ([#853](https://github.com/sujanto-gaws/kelir/issues/853)). The
  notification sender now claims its batch with `FOR UPDATE SKIP LOCKED`
  and a five-minute lease, as the outbox worker does, so a second backend
  takes other notifications or none. Before, every backend read the same
  `PENDING` rows and mailed them, and on two backends nearly every email
  went out twice. A sender that stops holding a batch gives it up when the
  lease passes, and the next sender delivers it; a sender stopped between
  sending an email and recording it may still send that one email twice.
  `0053_notification_delivery_lease.sql` adds the nullable
  `notifications.lease_expires_at` and a partial index on pending
  notifications; a binary of the previous release runs against it
  unchanged. During a rolling upgrade, a previous-release backend beside a
  new one still sends duplicates until it is replaced.

- **The lockout bounds a burst of guesses**
  ([#855](https://github.com/sujanto-gaws/kelir/issues/855), NFR-SEC-008).
  A sign-in now counts its attempt as a failure before it checks the
  password, in one statement on the user's row, and a password that
  verifies clears the count. So at most five passwords are checked before
  the fifteen-minute lock, however many guesses arrive at once and through
  however many backends. Before, every guess in flight read the account
  unlocked and checked its password before any was counted, so a burst of
  any size checked that many. A sign-in refused because the password
  changed during it is still not counted
  ([ADR-0048](docs/architectures/adr/0048.%20The%20User's%20Row%20Before%20Any%20Refresh%20Token,%20and%20a%20Password%20Write%20Revokes%20in%20Its%20Own%20Transaction.md)):
  its count matches only the hash it read, so a write before the count
  leaves nothing counted, and a write after it resets the counter. No count
  is ever given back. A successful sign-in clears the count only while the
  password it verified is still stored, so a write that lands just before
  that clear leaves the failures counted against the new password in place.
  One consequence: while five sign-ins of one account are in flight or have
  failed, the next is refused as locked out, even with the right password.
  The lock ends after fifteen minutes, or as soon as one of those sign-ins
  succeeds. A right password whose sign-in then fails with a server error
  stays counted. No migration; see the upgrade note.

- **`SECURITY.md` states its response times**
  ([#975](https://github.com/sujanto-gaws/kelir/issues/975)). A report is
  acknowledged within 3 business days, first assessed within 10 business
  days, and updated at least every 14 days while a fix is in progress.
  Before, the three times were placeholders.

- **A blank optional text is stored as null**
  ([#971](https://github.com/sujanto-gaws/kelir/issues/971),
  [#925](https://github.com/sujanto-gaws/kelir/issues/925)). A party's
  `description` and `statusComments`; a person's, party group's, party
  relationship's, party classification's and party role's `comments`; a
  role's `description`; and the `reason` of a record-status or a
  document-status transition, sent empty, as whitespace or as invisible
  characters alone (such as U+200B), are now stored as `null`. A status
  reason sent that way leaves the audit row's `reason` null, and also the
  history row's for a document-status transition or a party's
  `statusComments`. Before, the blank was stored as sent. A visible text is
  now stored trimmed, with an invisible character at its edge kept. So a
  client that compares its own sent body, rather than the one it read
  back, may find the leading and trailing spaces gone. A party role's edit
  answer leaves a blank `comments` out, where before it echoed it. On an
  edit of a party's `description`, a person's, party group's or party
  role's `comments`, or a role's `description`, a blank leaves the stored
  value as it is, as an absent field does: it cannot clear one. Blanks
  stored before the upgrade are not repaired and read back as they were.
  A governed change's `description` is not covered
  ([#1045](https://github.com/sujanto-gaws/kelir/issues/1045)). No
  migration.

- **A blank workflow-binding condition starts the approval**
  ([#970](https://github.com/sujanto-gaws/kelir/issues/970)). A document
  type bound with a `conditionExpression` that is empty, whitespace or
  invisible alone (such as U+200B) is now stored as `null`, the default
  binding, and its documents start their approval on submission. Before,
  the blank was stored as sent and read as a condition this release does
  not evaluate, so the document submitted with no approval. A blank stored
  before the upgrade is read the same way and needs no repair. A visible
  condition is now stored trimmed, so a client comparing its own sent body
  rather than the one it read back may see the leading and trailing spaces
  gone.

- **The workflow editor opens a large draft in under a second**
  ([#800](https://github.com/sujanto-gaws/kelir/issues/800)). Above 40 states or 112 transitions, the list shows each
  state's header and draws its fields and transitions when the state is
  opened; a refused save opens the state it is about. On an i5-12450H laptop,
  unloaded, as the median of five loads on the page's clock: 300 states and
  892 transitions loaded in 8.2 s before and 0.19 s after, with 2.41 million
  DOM nodes before and 42,000 after; 150 states and 442 transitions in 1.9 s
  before and 0.15 s after. Switching back from the *Graph* tab at 300 states
  took 4.0 s before and 0.04 s after. A draft at or under the threshold is
  drawn as before.
- **A required text field of only invisible characters is blank in every
  module** ([#797](https://github.com/sujanto-gaws/kelir/issues/797)). #616
  made `is_blank_text` the one definition
  of blank and moved identity to it; every other module still asked Rust's
  `trim()`, which knows whitespace and not the format characters that draw
  nothing. So a comment, a reference label, a document title, a metadata key,
  a document type's code or name, a numbering template, a tenant's or a
  department's name or code, a party's or a facility's code, name or child
  code, a role profile's business number, an integration system's,
  endpoint's or credential's required text, a RAD menu's, list's or form's
  key, title or label, or a workflow's key or name, sent as one U+200B ZERO
  WIDTH SPACE or U+FEFF, was stored and listed with nothing visible, and a
  password-reset request for such a username answered 202. Each is now 422
  at its own path with the code its module already gave whitespace:
  `REQUIRED`, or `COMMENT_EMPTY`, `LABEL_REQUIRED`, `URL_REQUIRED` or
  `EMPTY_KEY`. Where another answer used to come first, it moves (*Upgrade
  notes*, above): an integration `systemCode`, `endpointCode` and endpoint
  `path` from `INVALID_FORMAT` to `REQUIRED`; an integration
  `secretReference` from `NOT_A_SECRET_REFERENCE` to `REQUIRED`; a numbering
  `ruleTemplate` from `MISSING_SEQUENCE` to `REQUIRED`; an attachment
  reference's `url` from `URL_SCHEME_NOT_ALLOWED` to `URL_REQUIRED`; a
  facility's `parentFacilityId` or `ownerPartyId`, on a create or an update,
  from `NOT_FOUND` to `REQUIRED`; and `POST /api/v1/auth/forgot-password`
  with a wholly invisible `username` from 202 to 422 `REQUIRED`, as a
  whitespace-only one already was. No other answer moves. What is stored is unchanged: the value `trim()` leaves, so
  a visible value with an invisible character at its edge is kept as sent and
  counted (a role code on create is the one exception, refused since
  **D-120**, *Changed*). A value stored invisible before the upgrade is not repaired, and an
  edit that sends it back is refused until it is given a visible one.
  Optional fields where blank means absent follow in the next entry; the
  JFSS `required` rule is unchanged. No migration, and no schema change.
- **An optional text field of only invisible characters is absent in every
  module** ([#797](https://github.com/sujanto-gaws/kelir/issues/797), part
  2). Where a blank optional text means "not
  given", a value of only invisible code points is now omitted or stored NULL
  exactly as a whitespace-only one is, by one helper, `non_blank`, that the
  validator and the normaliser both ask. A visible value keeps its invisible
  edges. A contact mechanism `detail` that shows nothing is `REQUIRED`, and a
  decision `comment` that shows nothing is `COMMENT_REQUIRED` where the
  transition requires one. The answers that move are listed under *Upgrade
  notes*. No migration, and no schema change.
- **A document type bound to another tenant's workflow, or to none, refuses
  its submissions with 422** ([#774](https://github.com/sujanto-gaws/kelir/issues/774)).
  No route writes such a binding, since a
  binding is checked in the caller's tenant when it is saved, but a row
  written directly could, and its submit answered 500 (pinned by
  [#745](https://github.com/sujanto-gaws/kelir/issues/745) for
  [#712](https://github.com/sujanto-gaws/kelir/issues/712)). It now answers
  422 `VALIDATION_ERROR` with one detail at `documentTypeId`, rule
  `reference` and the new code `WORKFLOW_NOT_FOUND`, whose message quotes the
  bound `workflowDefinitionId` and says to bind a published revision of this
  tenant. A binding naming a definition that does not exist at all gets the
  same answer, word for word, so it tells nobody what another tenant holds.
  Nothing is written: the document stays a draft with no number. A deleted or
  deprecated revision of the caller's own tenant is still refused as
  `WORKFLOW_NOT_PUBLISHED`. Which binding a submit selects, a resubmit on its
  approval's pinned revision, the reads of a document type and the check when
  a binding is saved are unchanged. No migration, and no schema change.
- **A claimed task whose user or owner never resolves is no longer *waiting
  for you*** ([#762](https://github.com/sujanto-gaws/kelir/issues/762)).
  #530 and #635 judged a decision edge's role
  and department, and counted every `USER` and `OWNER` edge as resolving. A
  task whose decision edges were all `allowedBy` a `USER` naming a deleted
  user, another tenant's or nobody, or with a `userId` that is not a uuid, or
  `allowedBy` `OWNER` on a document with no live creator, had every decision
  refused as `ASSIGNMENT_UNRESOLVED`, and once claimed it stayed on its holder's inbox,
  its count, both dashboard cards and its page. It is now left off them as
  #530's tasks are, and its page answers 404; an unclaimed one is unchanged
  (until #761, under *Changed*).
  A `userId` resolves exactly when the engine's parse takes it, so a spelling
  only PostgreSQL accepts, or one with a space, hides the task, and none of
  them makes the inbox answer 500. A user who is `INACTIVE` or `LOCKED` and
  not deleted still resolves. A reassign is refused for every target, so the
  remedy is the data: restore the user, or set the document's creator, by
  SQL (Installation and Deployment §9). A `userId` that is not a user id has
  no remedy. Nothing yet finds any of these tasks
  ([#893](https://github.com/sujanto-gaws/kelir/issues/893)). No migration,
  and no schema change.
- **A deployed bundle's hashed files are kept for a year, and its document is
  asked about on every load**
  ([#771](https://github.com/sujanto-gaws/kelir/issues/771)). The Caddyfile
  sent no `Cache-Control`, so a browser guessed each file's freshness, and
  Chromium refetched a lazy chunk once its guess ran out. A file under
  `/assets/`, which Vite names by its content's hash, now answers
  `public, max-age=31536000, immutable`. Everything else the single-page app
  serves answers `no-cache`: `index.html` at `/` and under every client route,
  `/version.json`, and a missing `/assets/` path, which the fallback answers
  with `index.html` and which must not be kept a year under a removed chunk's
  name. Caddy sets nothing on the backend's paths. `deploy.sh`'s smoke test
  reads `/`, one hashed file and one missing one. The Caddyfile comes from the
  deploy directory and not the image, so a rollback to an older image is
  served with the headers too.
- **No `/api/v1` response may be stored by a browser or a proxy**
  ([#881](https://github.com/sujanto-gaws/kelir/issues/881)). The backend sent no `Cache-Control`, so nothing stopped a
  browser writing a profile, a document, a token or a downloaded file to its
  disk cache, or keeping it for back and forward navigation, past the
  sign-out that should have ended it. Every response from the `/api/v1` nest
  now carries `Cache-Control: no-store`, authenticated or not, refusals
  included, and so does the 404 for an unmatched `/api/v1/…` path.
  `/health*`, `/version`, `/deployment` and `/api/docs/openapi.json` are
  exempt and unchanged. A route's own `Cache-Control` would stand; none sets
  one. No status, body, error code or OpenAPI schema changes (System Design
  Document §11.4).
- **A form rule with no `pattern` or `target` decides in the browser as on the
  server** ([#737](https://github.com/sujanto-gaws/kelir/issues/737)). The
  form renderer read a
  missing parameter as the text `undefined`: a `regex` rule with no `pattern`
  refused most values the server accepted, and a `matchesField` or
  `notMatchesField` rule with no `target` compared the value with a field
  keyed `undefined`. A missing one is now read as empty, as the server reads
  it, and a `null` one is still the text `null` on both sides. The save
  already refuses a rule without its parameter, so only a form stored before
  that is affected. `flags` is read as before. Validation Rule Registry 1.7.1.
- **A task closed without a decision no longer says one was recorded**
  ([#773](https://github.com/sujanto-gaws/kelir/issues/773)). A claim, hand-off
  or decision sent to a task that is no longer open answered 409 with *a
  decision has already been recorded against it*, and the task screen said
  *This task has been decided.*, even for a correction task a resubmit had
  closed with no decision. The 409 now makes that claim only when the task
  carries a decision, and otherwise says the task was closed without being
  decided; the screen says the task is no longer open. Both keep the
  `this task is <STATUS>` prefix, the 409 and `CONFLICT`; reassign's
  message is unchanged.
- **A refused save says why on four more admin forms and in the list builder**
  ([#641](https://github.com/sujanto-gaws/kelir/issues/641),
  [#672](https://github.com/sujanto-gaws/kelir/issues/672)). The new-form
  dialog, the navigation-entry dialog, the numbering-rule dialog, the
  new-list form and the list builder's save showed a 422 detail only when
  they had an input for its path, so a detail at any other path, such as an
  unknown field or the new-list form's seeded column, was dropped and the
  form said only *Validation failed*. Such a detail is now listed with its
  message at the top of the form, and a detail with an input is shown under
  it and not listed too. The list builder now shows a refusal of the title,
  the page size, and a column's or a filter's label under that input, and a
  detail for a row that is not there is listed; the navigation-entry dialog
  shows one of the icon and of the required permission under its input. Each
  new message is named by its input (`aria-invalid`, `aria-describedby`). A
  422 that carries details no longer also shows *Validation failed* on these
  five; one with none, a 403, a 409 and a network failure are shown as
  before, as one message. The list builder's render check is unchanged.
- **A select's or radio's options are edited a row at a time, and an edit keeps
  the options it did not touch**
  ([#790](https://github.com/sujanto-gaws/kelir/issues/790)). The *Options* box
  took one `label=value` line per option and rewrote every line on each edit.
  So an edit saved every value as text, `1` as `"1"` and `true` as `"true"`,
  and split a label holding `=`. Typing in the box was rewritten too: a new
  line vanished, and a bare label became `label=label` at the first keystroke.
  Each option now has a label and a value of its own, with *Add option* and
  *Remove*, and an edit replaces only that option. A typed value is read by the
  field's value type, a number for `number` or `integer` and `true` or `false`
  for `boolean`, and a value that does not read as its type is saved as text
  with a note on the row. An option saved as text by the old box stays as
  saved, and is corrected by entering its value again.
- **A logic-builder condition can no longer be saved meaning the opposite of
  what was entered** ([#748](https://github.com/sujanto-gaws/kelir/issues/748)).
  On a condition loaded as `{"!": {"var": "a"}}`, an array typed into the
  operand's *Advanced (JSON)* box, say `[0, 1]`, was saved as `{"!": [0, 1]}`.
  JSON Logic reads that array as `!`'s argument list, so the rule was `!0`,
  true, where `!` applied to the array is false, and the server saved it as
  given. An array operand is now emitted wrapped, `{"!": [[0, 1]]}`, whatever
  its length. A rule already saved in the old form stays as saved, and is
  corrected by entering it again.
- **The commit checks read what they skipped**
  ([#557](https://github.com/sujanto-gaws/kelir/issues/557),
  [#730](https://github.com/sujanto-gaws/kelir/issues/730),
  [#731](https://github.com/sujanto-gaws/kelir/issues/731)). The
  `Commit messages` job now fails a commit whose message follows a closing
  keyword with a list of issues, because a commit closes issues on its own,
  and of a list only the first. **That job is required, so such a commit stops
  the merge.** A list wrapped across lines now counts, in commit messages and
  pull-request bodies alike. A merge is now a commit of more than one parent,
  not a title: a commit of one parent titled `Merge …` used to skip every
  check, and a merge is exempt from the header rule alone. A fence never closed
  no longer hides a `Co-Authored-By:` line in a message's last paragraph, which
  is where git reads it. In the closing-keyword check, a fence in a list item
  no longer hides what follows the item.
- **A NUL in a path capture or a JSON body string, and a body date before
  4714 BC, are a 422 and not a 500**
  ([#657](https://github.com/sujanto-gaws/kelir/issues/657),
  [#668](https://github.com/sujanto-gaws/kelir/issues/668); ADR-0050, which
  extends ADR-0044). `GET /api/v1/rad/lists/by-key/%00`, a `%00` role type on
  `PUT` and `DELETE /api/v1/master-data/parties/{id}/roles/{roleTypeId}` (for
  a party that does not exist too), a role code holding `\u0000`, and a
  credential's `validFrom` of `-5000-01-01` each reached a bind and answered
  500. So did a `\u0000` in the `username` of `POST /api/v1/auth/login` and
  `POST /api/v1/auth/forgot-password`, which take no token. A NUL in any
  capture is now refused by `PathParam` and a NUL in any body string or key by
  `JsonBody`, each as `INVALID_CHARACTER` at the path as sent, such as
  `roleTypeId` or `items[0].name`, before the request is read further. The 22
  date fields of 12 request structs, on 8 routes, now read through
  `utils::storable` helpers, which refuse a date or an instant PostgreSQL
  cannot store as `OUT_OF_RANGE` with `rule` `range` at the field's path, such
  as `person.birthDate`; a body names its first such date only, where a query
  names every bound. **Three answers change for a client:** a NUL in a uuid
  capture was a 400 and is now a 422 `INVALID_CHARACTER`, on every route with
  one; `/api/v1/rad/lookups/%00/options` was a 404 and is now that 422; and a
  NUL in a body key is refused, where a NUL in a query key still is not. No
  migration, and no schema change.
- **A `client`-scoped `regex` rule the browser gives up on no longer says the
  server decides it** ([#624](https://github.com/sujanto-gaws/kelir/issues/624)).
  Since [#496](https://github.com/sujanto-gaws/kelir/issues/496) a match that
  throws is left undecided, and the form said the rule was checked when the
  form was submitted, by the server. The server skips a `client`-scoped rule,
  so nothing decided it. For such a rule the form now says that this browser
  gave up, that the rule runs in the browser only and that nothing decides
  it; the value is still not refused, so the form can be submitted. A
  `both`-scoped rule is unchanged. A `client` rule and a `both` rule that both
  give up now show one alert each, worded for its scope, where one alert
  stood for both. `passwordStrength`'s alert, which runs in the browser only
  too, no longer says it is checked on submit.
- **A stale document type dialog no longer undoes a status, form or list
  change made since it opened**
  ([#742](https://github.com/sujanto-gaws/kelir/issues/742)). The dialog sent
  `status`, `formId` and `listId` back as it read them on every save, and
  `PUT /api/v1/document-types/{id}` writes each field it is sent, so editing
  the description of a type another administrator had deprecated since made
  it `ACTIVE` again, and a form or list rebound since went back to the one
  read, with nothing said. An edit now sends each of the three only when the
  administrator changed it from the value read; clearing a bound form or list
  still sends `null`, and a creation still sends all three. The API is
  unchanged: **a client that sends `status` still overwrites it**, last
  writer wins. No migration, and no schema change.
- **A document type deleted while a document of it is being created is
  refused** ([#769](https://github.com/sujanto-gaws/kelir/issues/769)). The
  delete asked whether documents existed before it took any lock, so it did
  not see one not yet committed, then waited for the creation and retired the
  type under it: `DELETE /api/v1/document-types/{id}` answered 204 and left a
  live document whose type no read returns. It now takes the type row
  `FOR UPDATE` first, which a creation holds until its document commits, and
  asks after, so it answers 409 `CONFLICT` and the type stays live. No
  migration, and no schema change.
- **A username, email or display name longer than its column is a 422 and
  not a 500** ([#610](https://github.com/sujanto-gaws/kelir/issues/610)).
  Nothing bounded them, so a username over 64 characters, an email over 320
  or a display name over 200 reached the database and answered 500.
  `POST /api/v1/identity/users`, `PUT /api/v1/identity/users/{id}` and a
  tenant's first administrator on `POST /api/v1/organization/tenants` now
  refuse one with 422 `VALIDATION_ERROR` and a `TOO_LONG` detail at its path
  (`administrator.username` and so on for the tenant), counted in characters
  of the trimmed value, which is what is stored, as #575 counts a role's code
  and name. Every field is reported at once, one detail each. A username is
  checked for blank, then length, then its characters, so a 65-character
  username with a space in it is `TOO_LONG` alone. The update now validates
  its body, so a blank `displayName` there is newly refused (*Upgrade
  notes*, above). Nothing is written on a refusal. No migration, and no
  schema change.
- **A role code, role name, username or display name of only invisible
  characters is blank** ([#616](https://github.com/sujanto-gaws/kelir/issues/616)).
  The server's blank check was Rust's `trim()`, which knows whitespace and not
  the format characters that draw nothing, so a role code or name, or a
  display name, of one U+200B ZERO WIDTH SPACE, U+200C, U+200D, U+2060 or
  U+FEFF was stored and listed with no visible name, and such a username was
  refused as `INVALID_FORMAT`. Each is now 422 `REQUIRED` at its path: a
  `roleCode` or `name` on a role create, a `name` on a role update, and a
  `username` or `displayName` on a user create, a user update or a tenant's
  first administrator. Blank is one function, `is_blank_text`, and one set of
  code points (coding standard §2.6). What is stored is unchanged: the value
  `trim()` leaves, so a visible value with an invisible character at its edge
  is kept as sent, and that character counts towards the length (except a
  role code, whose invisible edge is now refused: **D-120**, *Changed*). An email is
  unchanged, and a blank one is still `INVALID_FORMAT`. The dialogs' own blank
  check is unchanged and stays a pre-check; the server's `REQUIRED` is shown
  under the field. Other modules keep their own blank checks until
  [#797](https://github.com/sujanto-gaws/kelir/issues/797). No migration, and
  no schema change.
- **A password write now ends every refresh token, including one stored
  while it ran**
  ([#756](https://github.com/sujanto-gaws/kelir/issues/756),
  [#788](https://github.com/sujanto-gaws/kelir/issues/788),
  [ADR-0048](docs/architectures/adr/0048.%20The%20User's%20Row%20Before%20Any%20Refresh%20Token,%20and%20a%20Password%20Write%20Revokes%20in%20Its%20Own%20Transaction.md)).
  A password change, a reset and an administrator's set-password revoke
  the user's refresh tokens with one statement, which saw only the tokens
  committed when it started. A refresh rotating at that moment, or a
  sign-in that had verified the old password, stored a token after it, and
  that token lived its 30 days. Each password write now updates the hash
  and revokes in one transaction; a sign-in and a refresh take the user's
  row `FOR SHARE` before they store a token, so the two cannot interleave.
  A sign-in that verified a password changed since is refused with 401 and
  a `Security.SignInFailed` row, *the password changed during the
  sign-in*, which does not count towards a lockout; one whose user was
  deleted meanwhile is refused the same way, with its own reason. The
  reset's revoke now rolls back with a failed reset instead of running
  after its commit.

- **An update that a delete follows no longer answers 500 or 404, in eight
  more modules** ([#787](https://github.com/sujanto-gaws/kelir/issues/787)).
  A document, a comment, a document type, a department, a list, a facility,
  a party, an integration credential, a form's edit and its publish, a menu
  entry, a tenant, a role and a user each read back the row after its commit,
  for its answer and most for its audit row. A delete that committed in
  between left that read with nothing: the change had committed, but the
  request answered 500 (404 for a facility, a party, a menu entry, a role and
  a user) and, except for the tenant, role and user, wrote no `…Updated` audit
  row. Each now reads back inside its transaction, before the commit; the
  single-statement updates (credential, form, menu, tenant) now run their
  write and that read in one transaction. No migration, and no schema change.
- **A workflow publish, deprecate or draft edit that a delete follows no
  longer answers 500**
  ([#785](https://github.com/sujanto-gaws/kelir/issues/785)). Each read
  back the revision after its commit, for its answer and its audit row. A
  delete of the same revision that committed in between, typically one
  that had been waiting on the publish's or the deprecate's lock, left
  that read with nothing: the change had committed, but the request
  answered 500 and wrote no `Workflow.Published`, `Workflow.Deprecated` or
  `Workflow.Updated` audit row. Each now reads the revision inside its
  transaction, before the commit. No migration, and no schema change.
- **A refresh after an administrator revoked the token is no longer recorded
  as token reuse** ([#710](https://github.com/sujanto-gaws/kelir/issues/710)). `POST /auth/refresh`
  treated every revoked refresh token as a replay, so a client whose session
  was ended by a password change, a reset, a suspension, a deletion or a
  deactivation was recorded as `Security.RefreshTokenReused` (`TOKEN_REUSE`)
  at its next refresh, and every refresh token of the user was revoked, one
  signed in after the revoke included. The refresh now reads why the token
  was revoked. A token revoked by a rotation, a sign-out or the reuse sweep,
  or for a reason the code does not know, is still a replay. A token revoked
  administratively is refused with the same 401 and body, writes no audit row,
  revokes nothing else, and is logged at `info`. No migration, and no schema
  change.
- **Two refreshes of one token at once no longer both renew**
  ([#751](https://github.com/sujanto-gaws/kelir/issues/751)). `POST /auth/refresh` read the token and
  later rotated it without checking that the rotation changed a row, so two
  refreshes that both read it live were both answered 200 with a new pair,
  and a refresh that lost the token to an administrator's revoke still renewed
  the session. The rotation now decides. The refresh that finds the token
  already revoked is refused by the revoke's reason: the loser of two
  refreshes is a replay, recorded as `TOKEN_REUSE`, and the user's refresh
  tokens are revoked, the winner's new one included; one that lost to an
  administrator's revoke is refused with nothing recorded. The rotation and
  the new token's insert are now one transaction, so a refresh whose new token
  cannot be stored answers 500 and leaves the old token usable, where it
  revoked the old token and the retry was taken for a replay. No migration,
  and no schema change.
- **A workflow guard's `targetStatus` is the status the transition leads to**
  ([#679](https://github.com/sujanto-gaws/kelir/issues/679)). A
  `before_workflow_transition` guard on an automatic transition was given the
  target state's code as `targetStatus`, where the Lifecycle Hook Contract §4
  makes it a platform document status. So a guard that compared it to a
  status, such as `COMPLETED`, matched only where the state was named after
  its status, and one that compared it to the state's code matched where it
  should not. It is now the target state's `mapsToDocumentStatus`, as an
  after-hook on the same transition is given. No shipped handler reads the
  field. No migration, and no schema change.
- **A workflow revision being deleted no longer has an approval started on
  it** ([#712](https://github.com/sujanto-gaws/kelir/issues/712)).
  `DELETE /workflow/definitions/{id}` read the revision, checked for running
  approvals and deleted it with no lock, so a submit of a document bound to
  it could start an approval on the revision the delete then removed, and
  that approval could not move. The delete now holds the revision `FOR
  UPDATE` before it reads it, as a publish and a deprecate do, and the submit
  holds it `FOR SHARE` before it starts the approval. Whichever is first, the
  other is refused: the delete with 409 because an approval runs on the
  revision, or the submit with 422 `WORKFLOW_NOT_PUBLISHED`. A document type
  bound to a revision that was deleted earlier now has its submissions
  refused the same way; until now they started approvals on it. The
  `Workflow.Deleted` audit row records the status the revision had when it
  was deleted, where a delete that waited on a publish or a deprecate
  recorded the status before it. A submit that was waiting on a deprecate
  of the revision is now refused with 422 `WORKFLOW_NOT_PUBLISHED` too; until
  now it started an approval on the revision just deprecated. Decisions on
  running approvals take no lock on the revision and are unchanged. No
  migration, and no schema change.
- **A resubmit closes the owner's correction task**
  ([#667](https://github.com/sujanto-gaws/kelir/issues/667), D-113 A). A
  workflow whose `RETURNED` state declares a task for the owner's correction
  left that task open when the document was resubmitted: into a state with a
  task the resubmit was refused with 409, and into a state with none the
  process kept an open task in a state it had left. The resubmit now closes
  the task before it moves the process, `COMPLETED` with no action, by the
  resubmitter, and records it in the task's history as `RESUBMIT`. The
  holder is kept, and no approval decision is recorded. The document's
  workflow history entry for the resubmit now names the closed task
  (`taskId`). A claim, a hand-off, a reassign or a decision sent on the task
  while it is being closed waits, then answers 409. A refused resubmit
  closes nothing. A `RETURNED` state with no task is unchanged. No
  migration, and no schema change.
- **A document type whose form or list was retired can be renamed**
  ([#739](https://github.com/sujanto-gaws/kelir/issues/739)). `PUT
  /document-types/{id}` checked a sent `formId` or `listId` even at its
  stored value, so once the bound form or list was deleted, every save from
  the document type dialog, which sends both, was refused with 422
  `NOT_FOUND` at `formId` or `listId`, and so was an API client that sent the
  type back whole. A `formId` or `listId` equal to the value stored on the
  type row, read under that row's lock, is now kept without the check. A
  changed one is still checked: a retired form or list is refused with 422
  `NOT_FOUND`, and a draft form with `NOT_PUBLISHED`. `null` still clears
  either. The dialog is unchanged by this fix. Since
  [#742](https://github.com/sujanto-gaws/kelir/issues/742) (above) an edit
  leaves both off unless they changed, and a test pins that a type whose form
  and list were retired is renamed with neither sent. No migration, and no
  schema change.
- **A stale document type save no longer deletes a workflow binding added
  since it was read** ([#728](https://github.com/sujanto-gaws/kelir/issues/728),
  decision **D-117** A). A sent `workflows` array replaces the type's whole
  set, so a save built from bindings read before another administrator added
  one deleted it: from the dialog when its chooser was changed, and from any
  API client. `PUT /document-types/{id}` now takes an optional
  `expectedWorkflows` (*Added*, above), and when the stored set no longer
  matches it, refuses with 409 `DOCUMENT_TYPE_WORKFLOWS_CHANGED` and writes
  nothing. The document type dialog sends the bindings it read whenever it
  sends its own. On that refusal it says another administrator changed the
  bindings since it opened and nothing was saved, and its **Reload** button
  brings in the current values, discarding the dialog's unsaved edits. **A
  client that omits `expectedWorkflows` is not protected**, and behaves
  exactly as before. Only the bindings are checked: the type's other fields
  are still last writer wins, and a stale save from the dialog could still
  undo a status change until
  [#742](https://github.com/sujanto-gaws/kelir/issues/742) (above). No migration,
  and no schema change.
- **The password-reset texts say what a reset does**
  ([#697](https://github.com/sujanto-gaws/kelir/issues/697), decision
  **D-107** A). The reset page, the reset email, and the OpenAPI texts for
  `POST /auth/reset-password` and an administrator's
  `POST /identity/users/{id}/password` said a reset ends every session for the
  account. It revokes every refresh token for the account, and nothing else,
  so an access token already issued works until it expires, at most 15
  minutes. They now say so, and `v0.4.0`'s entry for the reset is corrected in
  place. Tests now pin this for both kinds of reset. No behaviour changes: a
  token issued before a reset is not refused early.
- **`[0.9.0]` no longer says more than the code in three sentences**
  ([#699](https://github.com/sujanto-gaws/kelir/issues/699)). The `v0.9.0`
  tag's message cannot change, so `[0.9.0]` below is corrected in place,
  struck and restated, as release process §4 step 4 says. **The redaction
  list is struck.** It named the secret's encoded spellings without ADR-0043
  §R's floor, so it was wrong for a short value; the entry points at the
  spellings ADR-0043 §R lists. **Masking by key in a body not parsed as
  JSON** covers a `"<key>": "<string>"` pair only. **A submission refused
  while a role is deleted, or on a role that is gone** (#487 and #509),
  keeps the document's status, and on a numbering rule that allows gaps a
  first submission loses the number it was allocated, which *with nothing
  written* hid; a resubmission allocates none. The same
  sentences are corrected in ADR-0043 §4, architectures/03 §2.14, the User Manual
  §11.5 and the documentation index, and *with nothing written* in JWSS
  §5.3's `OWNER_DEPARTMENT` sentence (revision R-19). No behaviour changes.
- **A document type bound to a deprecated workflow revision can be renamed**
  ([#716](https://github.com/sujanto-gaws/kelir/issues/716)). `PUT
  /document-types/{id}` checked every binding in a sent `workflows` array, so
  once a bound revision was deprecated, a rename that re-sent the type's
  stored bindings was refused with 422 `NOT_PUBLISHED`: from the dialog
  until #718 stopped it sending an unchanged chooser, and from an API client
  until this fix. A sent binding whose five fields (`workflowDefinitionId`,
  `conditionExpression`, `priority`, `validFrom`, `validTo`) all equal one of
  the type's stored rows is now kept without the check. A changed binding is
  still checked, and refused with 422 `NOT_PUBLISHED` or `NOT_FOUND` at
  `workflows.{i}.workflowDefinitionId`. Submission is unchanged: the type's
  documents are refused at submit until it is bound to an active revision.
  A form or list sent at its stored value is kept the same way since
  [#739](https://github.com/sujanto-gaws/kelir/issues/739) (above).
- **The document type dialog shows a refusal under the chooser it concerns**
  ([#716](https://github.com/sujanto-gaws/kelir/issues/716)). A refused save
  said only *Validation failed*. A detail at
  `workflows.0.workflowDefinitionId` is now shown under the workflow chooser,
  one at `formId` under the form chooser, and one at `listId` under the list
  chooser. A detail at any other path is listed with the message at the top
  of the dialog, so none is dropped.
- **Saving the document type dialog keeps the workflow bindings it does not
  show** ([#718](https://github.com/sujanto-gaws/kelir/issues/718)). Every
  save sent `workflows`, built from the chooser alone, and a sent array
  replaces the type's whole set. So a rename deleted every binding past the
  first, and wrote the first back at priority 1 with no condition and no
  validity window. An edit now sends `workflows` only when the chooser was
  changed; the server already left the set alone when the field is absent.
  Changing the chooser on a type with one binding replaces only its workflow
  and keeps its priority, condition and window, and clearing it unbinds, as
  before. On a type with more than one binding the chooser is disabled, and
  a note says how many further bindings are not edited there and that
  saving keeps every binding as it is. A type saved in the dialog before
  this fix may already have lost bindings; they are not restored.
- **A validation rule added in the form builder can be saved**
  ([#688](https://github.com/sujanto-gaws/kelir/issues/688), part 1). *Add
  rule* wrote only the rule and its scope, and the meta-schema requires
  `params` and `message`, so a save carrying a new rule was refused with 422.
  It now writes a default message and the parameters the rule takes, empty:
  `{"target": ""}` for `matchesField` and `notMatchesField`,
  `{"pattern": ""}` for `regex`, and `{"values": []}` for `oneOf` and
  `notOneOf`. Choosing a different rule writes the new rule's. The author
  fills them in; an empty one is marked, and refused at save and publish
  (#722, under *Changed*).
- **The document type dialog's workflow chooser keeps a bound workflow's
  name** ([#625](https://github.com/sujanto-gaws/kelir/issues/625)). Editing
  a type bound to a revision that no search returned showed *The current
  choice, outside these results* in place of its name: one sorting past the
  first 100 active revisions, or one deprecated since it was bound. The form
  and list choosers already read such a value back by its id, and the
  workflow chooser now does too, through `GET /workflow/definitions/{id}`. A
  deprecated revision is named as deprecated, as in *Approval (r2,
  deprecated)*, since no search offers it again. The value was always kept;
  only its name was lost. A save that leaves the chooser alone keeps the
  binding ([#718](https://github.com/sujanto-gaws/kelir/issues/718)), and the
  type's documents are refused at submit until it is bound to an active
  revision.
- **A dialog hands focus back to what opened it when it closes**
  ([#713](https://github.com/sujanto-gaws/kelir/issues/713)). The shared
  dialog moved focus into its panel on open and never returned it, so after
  a confirmation was cancelled or answered a keyboard user was left on the
  page's body. It now restores focus to the element that held it, as the
  WAI-ARIA dialog pattern asks, unless focus has moved elsewhere since or
  that element is gone. Every confirmation dialog takes it.
- **A refresh checks its tenant's status**
  ([#649](https://github.com/sujanto-gaws/kelir/issues/649)). A refresh
  read the user's status and not the tenant's, and relied on the revocation
  that `update_tenant` and `delete_tenant` run after they change the row, as
  a second statement. A revoke that failed, a sign-in that stored its
  refresh token after the revoke ran, or a status set outside the API left a
  session that renewed for up to 30 days in a tenant that refuses sign-in.
  A refresh now reads its token's tenant, one lookup per refresh and none
  per request, and a tenant that is `SUSPENDED`, `INACTIVE` or deleted is
  refused with 401 and has that user's refresh tokens revoked, as an
  inactive user's are. An `ACTIVE` tenant's refresh is unchanged. An access
  token already issued is untouched: it still works until it expires
  (decision **D-104**), or is refused at once when the tenant is deleted
  (**D-105**).
- **A claimed task whose department never resolves is no longer *waiting for
  you*** ([#635](https://github.com/sujanto-gaws/kelir/issues/635),
  [#689](https://github.com/sujanto-gaws/kelir/issues/689)). #530 hid a
  claimed task when every decision edge named a deleted role, and read
  nothing of an edge's department scope. A task whose decision edges are
  `allowedBy` `OWNER_DEPARTMENT` while the owner has no live department,
  `REQUESTED_DEPARTMENT` while the document names none, or a department code
  naming no live department is raised, and every decision on it is refused
  as `ASSIGNMENT_UNRESOLVED`. The submit that raises it still answers 200
  when only its edges carry the scope (#689; until #765, under *Changed*);
  one whose own `assignment` cannot resolve is refused at the submit, as
  before. Once claimed, it stayed on its holder's inbox, its count, both
  dashboard cards and its page. It is
  now left off them as #530's tasks are, and its page answers 404; an
  unclaimed one is unchanged (until #761, under *Changed*).
  The edge reads its department live, so the task returns when the
  department resolves. A reassign is refused for every target, so the remedy
  is the data (Installation and Deployment §9). No migration, and no schema
  change.
- **A workflow condition reads the document type's key and the acting user's
  roles and department, and one reading a path the engine does not build is
  refused at publish** ([#706](https://github.com/sujanto-gaws/kelir/issues/706),
  decision **D-115** B; [#755](https://github.com/sujanto-gaws/kelir/issues/755)).
  JWSS §6.1 names `document.documentTypeKey`, `actor.roles` and
  `actor.departmentId`, and the engine built none of them, so a condition on
  one read `null` and took the fallback edge without a warning. The engine now
  builds all three: the type's `type_code` as stored, upper-case; the acting
  user's role codes, read at the submit or decision; and the user's
  `users.department_id`, `null` when there is none. `document.amount` is
  dropped from JWSS §6.1 instead, because a document has no amount of its own:
  a condition wanting it reads `formData.amount`. Publishing a definition now
  answers 422 with a `CONDITION_PATH_NOT_BUILT` detail at each
  `definition.transitions.N.condition` or `definition.variables.N.source` that
  reads, through `var`, `missing` or `missing_some`, a path outside the
  context, one per path, after any `ROLE_TAKES_NO_SCOPE` detail and before any
  `ROLE_NOT_LIVE` detail, and the definition stays a draft. Saving a draft
  does not check it. **Revisions already published are not re-checked, and
  keep the silent fallback.** The workflow editor offers the three paths; a
  test of whether the roles hold one is written with *Edit as JSON*, since the
  builder draws no `in`. A
  `before_workflow_transition` guard was given an empty `documentTypeKey`,
  read from a key nothing set (#755); it is now the type's key, as an
  after-hook on the same transition is given. The role reader now honours a
  grant's `valid_from` and `valid_to` window
  ([#706](https://github.com/sujanto-gaws/kelir/issues/706)), so a grant
  outside its window is no longer in the sign-in `roles` claim or in the
  roles `/auth/me` returns, which now agree with `permissions`, which always
  excluded it; no document names the window. No migration and no schema
  change: JWSS takes revision R-17, its meta-schema is untouched, and the
  Document Type Definition Schema's examples read `formData.amount`.
- **A stored audit row refuses a change**
  ([#833](https://github.com/sujanto-gaws/kelir/issues/833), decision
  **D-139**, FR-AUD-003, NFR-SEC-006). Until now only the absence of a route
  kept a row as written. `0052_audit_events_append_only.sql` adds a trigger
  that refuses `UPDATE`, `DELETE` and `TRUNCATE` on `audit_events`, a write
  matching no row included. **It holds against the application's connection,
  not against the table's owner or a superuser**. The application serves as
  `kelir_app`, which owns nothing and holds no `UPDATE`, `DELETE` or
  `TRUNCATE` on the table, and the owner, `kelir`, only migrates
  ([#842](https://github.com/sujanto-gaws/kelir/issues/842), ADR-0051).
  `INSERT` stays allowed, so a forged appended row is not stopped.
  `0052` changes no table and no column, and the audit module only inserts and
  selects, so the previous image runs against the schema it leaves (release
  process §6).
- **The Calculation Rule Registry no longer approves `cat` in a
  `conditional`** ([#828](https://github.com/sujanto-gaws/kelir/issues/828)).
  A note under
  [§2.3](docs/schema/JFSS%20Calculation%20Rule%20Registry.md) said every
  operator its table forbids in `calculate` is approved in
  `conditional.logic`, `log` excepted. `cat` is in that table, and §2.5's
  tier has never listed it nor a data field's check accepted it; since
  [#950](https://github.com/sujanto-gaws/kelir/pull/950) (decision
  **D-149**) a `conditional.logic` using it is refused on every role. The
  note now excepts `cat` too, because it returns a string and a conditional
  needs a boolean, and §2.5 says it is not in the tier. Nothing the server or
  the screens do changed; the registry takes 1.7.3.

### Known limitations

- **A refused layout `conditional` cannot be edited in the form builder**
  ([#830](https://github.com/sujanto-gaws/kelir/issues/830)). The refusal shows
  on the component, and the builder offers no way to change the expression;
  the way out is the API.
- **PostgreSQL is the only database in `v1.0.0`, and Safari is untested**
  ([#962](https://github.com/sujanto-gaws/kelir/issues/962), decision
  **D-153**, NFR-CMP-001 to 003). `v1.0.0` supports PostgreSQL 16 and 17, and
  Chrome, Edge and Firefox. **MariaDB is not supported.** NFR-CMP-003 says
  MariaDB support *may* be provided, so its absence is not a breach. **The
  browser suite was not run in Safari, or in any other WebKit-based
  browser**, so Safari is untested, not known to fail. No other version or
  browser is claimed. The
  [Installation and Deployment guide](docs/operations/01.%20Installation%20and%20Deployment.md)
  §2 says the same. **PostgreSQL 17 is run for the backend tests and
  migrations only**, by CI's *Backend tests (PostgreSQL 17)* job and the N−1
  rehearsal's leg on 17; the deployed stack and the release images run on 16.
  - **The whole suite's first run in Firefox, on 2026-11-27, failed in three
    places, each filed and not fixed.**
    - [#1031](https://github.com/sujanto-gaws/kelir/issues/1031): two specs
      read a zstd-compressed response body as JSON. This is most likely the
      harness, not Kelir.
    - [#1032](https://github.com/sujanto-gaws/kelir/issues/1032): a dragged
      card shows no sortable ghost under Playwright. The cause is not known:
      it is either the harness or the product.
    - [#1033](https://github.com/sujanto-gaws/kelir/issues/1033): the workflow
      graph's timing test measures through the Chrome DevTools Protocol, which
      only Chromium speaks, so it cannot run in Firefox as written.
  - **Chrome and Edge are run by CI's manual job**, *Browser compatibility
    (Chrome, Edge, Firefox)*. Its run of 2026-11-27
    ([46007750369](https://github.com/sujanto-gaws/kelir/actions/runs/46007750369))
    passed every flow in both: Chrome 157.0.8103.78 and Edge 157.0.4341.60,
    51 of 51 each. Firefox 153.0 passed 48 of the whole suite's 52, the four
    failures being the three findings above.
- **NFR-AVA-004's 99.5% monthly uptime is an operating target, not drilled**
  (decision **D-148**). Nothing before a release can measure it, and no
  deployment is claimed to have met it. The restore drill checks the rest of
  NFR-AVA-004: its RTO is met and its RPO is breached (#1037, the next note),
  and the restore's rate by objects is an operating note (#1038, after it).
- **The backup timer's worst-case gap is 24 h 15 min, over NFR-AVA-004's
  24-hour RPO** ([#1037](https://github.com/sujanto-gaws/kelir/issues/1037)).
  The timer fires daily at 02:30 host time with `RandomizedDelaySec=15m`, so two
  backups can be up to 87,300 s apart, against 86,400 s. It is read from the
  timer, not measured, and is to be fixed after `v1.0.0`. The drill's local
  restore took 95.1 s against the 4-hour RTO.
- **Restore time grows with the number of objects, not only their size**
  ([#1038](https://github.com/sujanto-gaws/kelir/issues/1038)). The drill
  restored 20 KiB objects at about 13 a second, so 4 hours holds about 185,000
  of them. That is arithmetic and not a breach; a store of many small
  attachments should time its own restore. The Installation and Deployment
  guide §8.3 sets it beside the 2026-10-28 figure by bytes.
- **An attachment whose object is missing answers 500, not 404**
  ([#1039](https://github.com/sujanto-gaws/kelir/issues/1039), FR-ATT-002). The drill saw
  it when the database was restored without the store. Restore both halves.
- **FR-RAD-001's entity definitions are tables only** (decision **D-124**).
  `0014_rad.sql` creates `rad_entities` and `rad_fields`, and no route,
  service or screen reads or writes them. Entity definitions, and the domain
  and business model metadata on them, are a platform theme after `v1.0.0`.
- **Nine planned fixes are left for after `v1.0.0`** (decisions **D-150** A
  and **D-155**). Each stays open, in the order they left:
  1. [#952](https://github.com/sujanto-gaws/kelir/issues/952): four frontend
     specs put `cat` in a display's `calculate`, which the backend refuses
     since [#950](https://github.com/sujanto-gaws/kelir/pull/950). Test code
     only; no shipped behaviour depends on it.
  2. [#947](https://github.com/sujanto-gaws/kelir/issues/947): the
     computed-path message on a display claims *a loop through it goes
     unseen* (FR-RAD-002, the form definition's publish check).
  3. [#909](https://github.com/sujanto-gaws/kelir/issues/909): a claim that
     reads a decision edge as resolvable can commit beside a user, role or
     department delete that stops it resolving, and leaves a claimed task
     nobody can decide (FR-WF-004). The race was read, not run. Decision
     **D-152** B accepts it, and the lock comes after `v1.0.0`. Such a task is
     [#893](https://github.com/sujanto-gaws/kelir/issues/893)'s class, which
     nothing finds yet; Installation and Deployment §9 gives the data repair
     for each kind of edge.
  4. [#565](https://github.com/sujanto-gaws/kelir/issues/565): the release
     gate's status rule 1 can pass a status inside a comment. A release-gate
     control, with no SRS requirement; the release record carries its check
     by hand.
  5. [#623](https://github.com/sujanto-gaws/kelir/issues/623): the release
     gate's rule 14 can skip a citation it cannot parse. A release-gate
     control, with no SRS requirement; the release record cites in the plain
     form by hand.
  6. [#758](https://github.com/sujanto-gaws/kelir/issues/758): a workflow
     guard's `currentStatus` is not its own transition's source (FR-WF-015).
     No shipped guard reads it.
  7. [#911](https://github.com/sujanto-gaws/kelir/issues/911): a user can be
     placed in a department deleted under the placement's check (FR-IDM-008).
  8. [#906](https://github.com/sujanto-gaws/kelir/issues/906): a draft can
     name another tenant's department as its requested department (FR-DOC-001
     and 002). It is stored, and refused at submit since
     [#763](https://github.com/sujanto-gaws/kelir/issues/763).
  9. [#918](https://github.com/sujanto-gaws/kelir/issues/918): some workflow
     reads carry no tenant predicate (NFR-SEC-003).
- **Two findings of the security pass stay open**
  ([#838](https://github.com/sujanto-gaws/kelir/issues/838),
  [#839](https://github.com/sujanto-gaws/kelir/issues/839), decision
  **D-151** C). No walk holds a 403 on every API operation (#838,
  NFR-SEC-003), and CI runs no dependency audit, secret scan (NFR-SEC-007)
  or TLS check (NFR-SEC-010) (#839).
- **Dependency advisories are left open, as of 2026-12-08**
  ([#835](https://github.com/sujanto-gaws/kelir/issues/835),
  [#836](https://github.com/sujanto-gaws/kelir/issues/836)). Read on the
  release branch that day: `cargo audit` 0.23.0 (advisory-db `c12b32d`) and
  `osv-scanner` 2.7.1 on `kelir-backend/Cargo.lock` find the 8 #835's list
  names, and `npm audit --package-lock-only` in `kelir-frontend/` finds 14
  (1 critical, 1 high, 12 moderate), where `--omit=dev` finds none. **On a
  shipped path**:
  `quick-xml` twice and `jsonwebtoken` GHSA-h395-gr6q-cpjc, #835's second
  half, and `chrono`'s and `humantime`'s *unmaintained* warnings. **Not
  shipped**: `rsa` RUSTSEC-2023-0071, `quinn-udp` RUSTSEC-2026-0538 and
  `libsqlite3-sys` RUSTSEC-2026-0459. **#836's 14 are all dev-only**, `vite`
  7's major among them. [#1066](https://github.com/sujanto-gaws/kelir/issues/1066)
  adds two npm advisories, dev-only and published after #836's list, in
  packages already on it: GHSA-c859-jr93-m5j4 in `minimatch` (medium, fixed
  in 11.0.8) and GHSA-m6qr-m48x-3xhh in `cross-spawn` (high, argument
  injection on Windows, fixed in 7.1.0). It adds a yanked crate too,
  `pin-project-lite` 0.2.17, still yanked on 2026-12-08, which is a warning
  on a shipped path and not an advisory.
- **Three screens are not checked at tablet width with a long title**
  ([#1028](https://github.com/sujanto-gaws/kelir/issues/1028)). The
  `/documents` list, the task inbox and the notifications are an unverified
  part of NFR-USE-001, not a breach. The screens the check covers pass
  (#1026, under *Fixed*).
- **Two gaps from the auditability walk stay open** (decision **D-156**).
  [#1005](https://github.com/sujanto-gaws/kelir/issues/1005): an
  engine-driven status change writes no audit row on the document
  (NFR-AUD-001, FR-AUD-002).
  [#1006](https://github.com/sujanto-gaws/kelir/issues/1006): a delete writes
  no `old_value` (FR-AUD-002, *should*). Both are left for after `v1.0.0` by
  the product owner's ruling.
- **Five findings of the reading before this release stay open**, touching
  FR-AUD-002, NFR-AUD-001 and 002, and NFR-AVA-004:
  - [#1060](https://github.com/sujanto-gaws/kelir/issues/1060): four audit
    rows carry values that misstate what was stored (FR-AUD-002, *should*;
    every event is still written). A definition marker of the
    form `{bytes, components}` or `{bytes, states, transitions}` cannot show a
    same-length edit; `Workflow.TaskCompleted`'s `instanceState` and
    `outcome` are the first edge's when an `AUTO` step follows; an unlock by
    `status: ACTIVE` clears `locked_until`, which the user's audit value does
    not carry; and a rejected governed change says nothing was written while
    its settle moves the record's status back.
  - [#1061](https://github.com/sujanto-gaws/kelir/issues/1061): a database
    error between a change's commit and its audit row loses the row without
    the audit-loss log. ADR-0052 already accepts that a failed audit write
    never fails the change; this loss is not logged as one (NFR-AUD-001).
  - [#1063](https://github.com/sujanto-gaws/kelir/issues/1063): **open,
    exemption under review.** The auditability walk exempts the integration
    test-call route (NFR-AUD-002, FR-INT-006) on the premise that `integration_logs`
    records the caller. It does not, so who sent an outbound call with a
    stored credential is recorded nowhere.
  - [#1066](https://github.com/sujanto-gaws/kelir/issues/1066): in the
    advisories above.
  - [#1067](https://github.com/sujanto-gaws/kelir/issues/1067): five open
    issues reach further than filed. The backup timer has no time zone, so a
    host that observes daylight saving gets a 25-hour gap even without the
    random delay (#1037, NFR-AVA-004); the backup also runs one `mc cat` per
    object (#1038); and #1045, #1051 and #1052 each cover more than they
    say.
- **`deploy.sh`'s comment at its Caddyfile check says more than holds**
  ([#1080](https://github.com/sujanto-gaws/kelir/issues/1080)). At
  `deploy.sh:608` it says the `Cache-Control` rules "arrive with this
  script". That is true only when the Caddyfile beside the script is the
  shipped one, as the upgrade note's copy makes it. What the check does is
  unchanged. A fix changes `deploy/`, so it comes after `v1.0.0`.
- **Two backends are not a supported shipped configuration**
  ([SDD](docs/design/01.%20System%20Design%20Document.md) §13.5). The shipped
  stack runs one. The shipped Caddyfile spreads traffic across backends
  (#854, under *Fixed*), which does not make two supported.
- **Two backends starting at once on an empty database can fail one's first
  start** ([#1085](https://github.com/sujanto-gaws/kelir/issues/1085)). The
  loser can stop at the startup revoke of the serving role's privileges with
  `tuple concurrently updated`, and relies on the restart policy to come
  back. On the release images that happened in 2 of 12 cold starts, and the
  loser was listening again about 0.5 s later. Two backends are not a supported configuration in 1.0, and the
  shipped stack runs one, where it does not arise.

## [0.9.0] — 2026-10-09

Phase 9 closes its integration core: **Kelir knows the external systems it
works with, and an administrator can prove a call to one before anything
depends on it.** The external system registry records each system, its
endpoints and where its secrets are kept. A test call resolves a secret for
that call alone, connects only to an address it has checked, and writes one
masked row to the integration log, which an administrator reads in the
browser. Every committed workflow transition writes an event to a new outbox,
and the after-hook chain is its first consumer, so a workflow's `actions` now
run. And an administrator reassigns an open task, which gives a role that open
tasks still need a way to be deleted. The phase ran three sprints, 20 to 22
(**D-90**). **[SDD](docs/design/01.%20System%20Design%20Document.md) §14's
plugin half is not in it** (**D-94**), and the Vault client, the outbox's
dispatcher, FR-INT-003, FR-INT-004, FR-INT-010 and FR-MDM-011 come after
`v1.0.0` (**D-98**).

### Upgrade notes

- **Eleven new permissions, and which administrators hold them depends on
  when their tenant was created.** `0046_integration.sql` adds eight
  `integration:*` permissions, `0048` adds `workflow:task:reassign`, `0049`
  adds `integration:endpoint:call` and `0050` adds `integration:log:read`.
  Each grants what it adds to the system tenant's `ROLE-ADMIN`, as `0010` and
  `0043` did.
  - **A tenant created after the upgrade** gets them on its `ROLE-ADMIN`,
    except the four `integration:credential:*` permissions. Tenant
    provisioning withholds those as it withholds `organization:tenant:*`
    (decision **D-18**, amended 2026-09-25,
    [#551](https://github.com/sujanto-gaws/kelir/issues/551)).
  - **A tenant created before the upgrade** gets none of them. Grant the four
    `integration:external-system:*` permissions, `workflow:task:reassign`,
    `integration:endpoint:call` and `integration:log:read` to that tenant's
    administrator role, and to any role that should manage integrations,
    reassign tasks or read the integration log.
  - **`integration:credential:read` shows where secrets are kept**, so no
    tenant but the system tenant starts with it. Grant the
    `integration:credential:*` permissions separately and deliberately
    ([User Manual](docs/operations/03.%20User%20Manual.md) §11.5).
  - **`0050`'s comment gives the wrong reason for its grant**
    ([#621](https://github.com/sujanto-gaws/kelir/issues/621)). It says a
    reader of a log row's payloads sees nothing secret. A secret the called
    system echoes in a spelling ADR-0043 §R does not list is stored as sent,
    and a log reader sees it. Migrations are not edited, so the correction is
    here and in
    [Database Schema](docs/design/02.%20Database%20Schema.md) §12.10. **The
    grant is kept**, for three reasons. The permission is not a boundary: a
    tenant administrator holds `identity:role:update` and can grant it to
    themselves. The same preview already reaches every holder of
    `integration:endpoint:call`, in the test call's own answer. And what an
    unlisted echo exposes is a secret the called system already had.
- **`0046` creates eight tables and alters one table nobody writes.** It adds a
  foreign key to `master_data_source_references`, which is empty on every
  deployment, so the key validates instantly. Nothing existing changes in a way
  a reader can observe, and `v0.8.0` runs against the migrated schema
  (release process §6).
  - **`0047` changes two texts and nothing else.** It rewrites the column
    comment on `integration_credentials.secret_reference` and the
    `integration:credential:read` permission's description, which `0046`
    seeded saying *never the secret*. Both now say *reference*, and that only
    its shape is checked
    ([#552](https://github.com/sujanto-gaws/kelir/issues/552)). No schema,
    grant or behaviour changes.
  - **`0048`, `0049` and `0050` each add one permission and its grants, and
    change no schema.** `v0.8.0` runs against the schema `0048` leaves.
- **An integration secret must be named for its tenant:
  `KELIR_INTEGRATION_SECRET_<TENANT CODE>__<NAME>`.** A test call resolves
  `env://NAME` only when `NAME` is in the calling tenant's namespace, and
  fails with `SECRET_NAME_NOT_PERMITTED` otherwise (decision **D-96**, amended
  2026-10-01 by [#618](https://github.com/sujanto-gaws/kelir/issues/618),
  decided 2026-09-30).
  `<TENANT CODE>` is the tenant's code in upper case with each `-` written as
  `_`; two underscores separate it from `<NAME>`, which is upper-case letters,
  digits and underscores. The system tenant's ERP token is
  `KELIR_INTEGRATION_SECRET_SYSTEM__ERP_TOKEN`, and tenant `TNT-001`'s is
  `KELIR_INTEGRATION_SECRET_TNT_001__ERP_TOKEN`. **A single-tenant deployment
  follows the same rule**, with its one tenant's code. A name two live
  tenants' codes both cover, such as one under `A_B__` when tenants `A-B` and
  `A_B` both exist, resolves for neither; a tenant is live until it is
  deleted, whatever its status. A credential reference already saved under
  another name, such as `env://ERP_API_KEY`, is still stored and fails when
  called: set the secret on the backend under the tenant's prefix and edit the
  reference to match. Put nothing under a tenant's prefix but secrets meant
  for that tenant's external systems
  ([Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
  §7.1).
  - **When a tenant is deleted, remove its
    `KELIR_INTEGRATION_SECRET_<TENANT CODE>__…` variables from the backend's
    environment and restart** (decision **D-102**, answered B on 2026-10-01).
    A deleted tenant's code does not block, so a tenant created later with a
    code that maps to the same prefix, `A_B` after `A-B`, reads whatever is
    still there. Nothing checks this: it is the operator's duty.
  - **Two live tenants whose codes map alike fail closed, and a new one is not
    refused yet** (decision **D-102**). Creating a tenant whose code maps like
    a live tenant's succeeds, and test calls for the names the two share then
    answer `SECRET_NAME_NOT_PERMITTED` for both. The refusal at creation is
    decided and not built: it is
    [#655](https://github.com/sujanto-gaws/kelir/issues/655), placed after
    this release.
  - **A deployment run from `main` during Sprint 22** may have used
    `KELIR_INTEGRATION_SECRET_<NAME>` without a tenant code, which #547
    allowed. Rename each such variable to its tenant's namespace, and edit the
    stored `env://` references to match. **No migration does this**: a
    reference is the operator's text, and Kelir cannot tell whose secret a
    bare name was meant to be. `v0.8.0` had no resolver, so a deployment
    upgrading from a release has nothing to rename.
  - **Check `deploy/` and your compose files** for `KELIR_INTEGRATION_SECRET_`
    names without a tenant code. Kelir's own `deploy/` and compose files set
    none without one: the release compose file sets no integration secret,
    and the browser flows' overlay sets one, under the system tenant.
  - **The end-to-end stack's variable is
    `KELIR_INTEGRATION_SECRET_SYSTEM__E2E_UPSTREAM_TOKEN`**, under the system
    tenant. Only `deploy/staging/docker-compose.e2e.yml` sets it
    ([#593](https://github.com/sujanto-gaws/kelir/issues/593)).
- **A `vault://` reference resolves nowhere in this release.** A test call
  that uses one fails with `SECRET_BACKEND_NOT_CONFIGURED` until the
  HashiCorp Vault KV v2 client lands
  ([#605](https://github.com/sujanto-gaws/kelir/issues/605), placed after
  `v1.0.0` by decision **D-98**'s answer C). The registry still accepts a
  `vault://` reference at save. Keep a secret a test call must reach in the
  backend's environment, under its tenant's prefix
  ([Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
  §7.1).
- **A private-network system needs `KELIR_INTEGRATION_ALLOWED_CIDRS`.** A
  test call to an RFC 1918 or IPv6 unique-local address is refused unless the
  range is listed, for example `10.20.0.0/16`. Loopback, link-local (the cloud
  metadata address `169.254.169.254` included), unspecified and multicast
  addresses are always refused, and so are `100.100.100.200`, `192.0.0.192`
  and `fd00:ec2::254`, the metadata addresses of Alibaba Cloud, Oracle Compute
  Classic and AWS over IPv6
  ([#622](https://github.com/sujanto-gaws/kelir/issues/622)). **An entry that is not `address/prefix` stops the backend at
  startup**, a bare address included.
  - **Five translated IPv6 forms are judged public whatever IPv4 address
    they carry, as a decided limit**
    ([#644](https://github.com/sujanto-gaws/kelir/issues/644), decision
    **D-103**, option 1, 2026-10-01). They are NAT64 (`64:ff9b::/96` and
    `64:ff9b:1::/48`), 6to4 (`2002::/16`), Teredo (`2001::/32`), ISATAP under
    a public prefix, and IPv4-translated (`::ffff:0:a.b.c.d`). The guard is
    not changed. On a network that has a NAT64 translator or DNS64, an
    address in one of these forms that carries a private, loopback,
    link-local or metadata IPv4 address is delivered to it, and
    `KELIR_INTEGRATION_ALLOWED_CIDRS` does not govern it: do not rely on the
    guard for those destinations on such a network
    ([Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
    §7.1).
- **A client holding an access token for a deleted tenant or a deleted user
  now gets 401 where it got data** (decision **D-105**). The token is refused
  on every authenticated route from the next request after the deletion, and
  the refresh that follows is refused too. An access token is also refused
  from the second it expires: the 60 seconds verification allowed past expiry
  is gone, so a client that relied on it must refresh within the `expiresIn` it
  was given.
  - **A deployment that runs more than one backend must keep their clocks in
    step**, well under a second apart. With no allowance past expiry, a
    backend whose clock runs ahead of the one that issued a token refuses it
    that much early. The compose files shipped here run one backend
    ([Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
    §7).
  - **Each authenticated request makes one more database read** than it did,
    before its handler runs. No migration and no setting.
- **A role deleted before this release, with tasks still open, stays as it
  was** ([#511](https://github.com/sujanto-gaws/kelir/issues/511)). Those
  tasks are offered to nobody or refuse their decision, and no screen lists
  them. Nothing repairs them automatically, because the obvious repair,
  making the role live again, would silently re-grant its permissions to
  everybody who held it. [Installation and Deployment
  §9](docs/operations/01.%20Installation%20and%20Deployment.md#9-troubleshooting)
  has a query that finds them and the steps to clear one by hand.
- **A published definition whose edge names a role that no longer exists now
  refuses at submit rather than at decision**
  ([#509](https://github.com/sujanto-gaws/kelir/issues/509)). Publish a
  revision naming a live role.
- **A role whose tasks have all been decided no longer deletes while a
  published definition names it**
  ([#510](https://github.com/sujanto-gaws/kelir/issues/510)).
- **A deployment on arm64 cannot use MinIO's images from
  `ghcr.io/sujanto-gaws`** (decision **D-92**). They are MinIO's linux/amd64
  filesystems. Pull MinIO's images with credentials there, or build them from
  source.

### Added

- **An administrator reads the integration log** (FR-INT-006;
  [#548](https://github.com/sujanto-gaws/kelir/issues/548)).
  `GET /api/v1/integration/logs` lists the calls Kelir made, newest first,
  filtered by `externalSystemId`, `endpointId`, `status` and a `from`/`to`
  range on the start time (from inclusive, to exclusive); `GET …/logs/{id}`
  shows one with its request and response payloads. Both are under the new
  `integration:log:read`, apart from the external-system permissions. **The
  payloads are returned exactly as stored, masked**: nothing is resolved or
  unmasked, and the API has no field that could carry an unmasked payload.
  Another tenant's row is a 404. In the browser, **Integration Logs** in the
  navigation opens `/admin/integration-logs`, a row opens its detail at
  `?log=<id>`, and a test call's log id links to its row.

- **An administrator test-calls a registered endpoint** (FR-INT-002;
  [#547](https://github.com/sujanto-gaws/kelir/issues/547), decision
  **D-96**,
  [ADR-0043](docs/architectures/adr/0043.%20A%20Test%20Call%20Runs%20in%20the%20Request,%20Resolves%20Only%20env%20Secrets,%20and%20Connects%20Only%20to%20a%20Checked%20Address.md)).
  `POST /api/v1/integration/external-systems/{id}/endpoints/{endpointId}/test-call`,
  under the new `integration:endpoint:call`, calls the endpoint's `path` on
  its system's `baseUrl` with the endpoint's method, and answers with what
  happened. Nothing in the request names a URL. The call runs inside the
  request, bounded by the system's `timeoutSeconds`, with no outbox and no
  retry. **It is a real call**: a `POST` endpoint receives a real request.
  - **Secrets are resolved for the call only.**
    `env://KELIR_INTEGRATION_SECRET_<TENANT CODE>__…` is read from the
    backend's environment for that tenant alone; any other `env://` name fails as
    `SECRET_NAME_NOT_PERMITTED`, and `vault://` fails as
    `SECRET_BACKEND_NOT_CONFIGURED` until a Vault client exists. **An echo
    is redacted only in the spellings ADR-0043 §R lists**~~, which are below~~
    (struck 2026-11-04, [#699](https://github.com/sujanto-gaws/kelir/issues/699):
    the list below is struck). A spelling outside the
    list, such as a double percent-encoding, is stored and shown exactly as
    the called system sent it, in the answer's preview and in the integration
    log row. No log line or audit row holds the body, and a test call writes
    no audit row.
  - **`BEARER_TOKEN` and `BASIC_AUTH` are sent**, as `Authorization: Bearer`
    and `Authorization: Basic` from a `user:password` secret. Every other
    credential type is refused with a 422 naming it as not built.
  - **The server connects only to an address it has checked.** The host is
    resolved once, every address is checked and the connection pinned to
    them, and redirects are not followed. Private ranges need
    `KELIR_INTEGRATION_ALLOWED_CIDRS` (see *Upgrade notes*).
  - **Every call writes one `integration_logs` row**, success or failure, with
    masked payloads: ~~sensitive keys are masked in JSON and in text, a body
    too long to parse included, and the secret is redacted as written and in
    its base64, percent-encoded and `\u`-escaped spellings (the answer's
    preview too)~~ a sensitive key's value is masked at any depth in a JSON
    body. In a body not parsed as JSON, a body too long to parse included,
    only a `"<key>": "<string>"` pair is masked: a number, a boolean or an
    object under a sensitive key, or a pair in single quotes, is not masked
    by key. An echo of the secret is redacted in the row and in the answer's
    preview as the bullet on secrets above says (corrected 2026-11-04,
    [#699](https://github.com/sujanto-gaws/kelir/issues/699): the redaction
    sentence is struck and not narrowed, by sprint plan §2 (a), and the
    masking sentence said more than the code). A U+0000 in a reply is stored and shown as U+FFFD, so it
    cannot stop the row being written. It is the table's first writer, and
    the integration log above reads what it wrote
    ([#548](https://github.com/sujanto-gaws/kelir/issues/548)).

- **A refused role delete lists the tasks it waits on**
  ([#532](https://github.com/sujanto-gaws/kelir/issues/532), decision **D-89**).
  The 409 said how many open tasks need the role, and nothing said which.
  It now carries its own code, **`ROLE_HAS_OPEN_TASKS`**, in place of
  `CONFLICT`, and `GET /api/v1/identity/roles/{id}/open-tasks` lists those
  tasks, paginated, which the Roles page shows in a dialog in place of the
  delete's confirmation: each task's reference, its document's number and title,
  its instance's current state, its holder when it is claimed,
  and why it needs the role. The list and the delete's count are one SQL
  statement, so they name the same tasks. The route needs
  `identity:role:delete` and nothing else, and it shows no form data and no
  attachments. It is read outside the delete's lock, so a task decided in
  between can make the two differ. A system role's refusal still answers
  `CONFLICT`.
- **The Roles list says how many hold each role and how many open tasks need
  it** ([#508](https://github.com/sujanto-gaws/kelir/issues/508), decision
  **D-91** (2)). Removing a role's last grant, letting it expire, or
  deactivating its last holder is not refused, and the role's open tasks stay
  open. For a caller holding `workflow:task:reassign`,
  `GET /api/v1/identity/roles` and `GET /api/v1/identity/roles/{id}` now carry
  `liveHolders` and `openTasks` on each role, so `0` holders beside open tasks
  finds a role whose last holder has left. `liveHolders` counts users with a
  live grant inside its validity window whose account can sign in, and
  `openTasks` is the count a delete is refused on. Without that permission the
  two fields are omitted. Each task is cleared with the reassign below. On the
  Roles page such a role's row says *N open tasks, 0 active holders*, and for
  a caller who may also delete roles it opens that role's open-task list, where
  each task is reassigned, without a delete attempt. The roles are read again
  after each reassign, so the notice follows.
- **JWSS `actions` run, delivered after the transition commits**
  ([#519](https://github.com/sujanto-gaws/kelir/issues/519),
  [ADR-0041](docs/architectures/adr/0041.%20Every%20Workflow%20Transition%20Writes%20an%20Outbox%20Event,%20and%20After-Hooks%20Are%20Its%20First%20Consumer.md)).
  Every committed workflow transition writes one `Workflow.Transitioned` event
  to a new `outbox_events` table (migration `0045_outbox.sql`). A worker
  delivers it to the `after_workflow_transition` chain. A failure is retried
  at 30 s, 1, 2, 4 and 8 minutes, and dead-lettered on the sixth. A handler
  that fails five times in a row is paused, the tenant's administrators are
  told once, and it is tried again after ten minutes.
  - **A definition naming `core:set_form_field` or `core:reject_when` in
    `actions` is now refused at publish** (`HANDLER_KIND_MISMATCH`), because
    neither means anything after a commit. A definition already published
    with one keeps its other actions running and logs an error for that
    handler on every transition.
  - **Dead letters have no screen yet.** Query `outbox_events` where
    `status = 'DEAD_LETTER'`.
- **An administrator reassigns an open task** (FR-WF-017;
  [#512](https://github.com/sujanto-gaws/kelir/issues/512),
  [ADR-0042](docs/architectures/adr/0042.%20An%20Administrator%20Reassigns%20an%20Open%20Task%20and%20Nothing%20Cancels%20One.md)).
  `POST /api/v1/workflow/tasks/{id}/reassign`, under the new
  `workflow:task:reassign`, moves an open task to one live user, who then
  holds it, or one live role, whose holders are offered it unclaimed. Name
  exactly one of `userId` and `roleCode`; both, neither, or a deleted user or
  role is a 422, and a closed task is a 409 whatever the target names. **The target must be able to
  decide the task**: a user must satisfy at least one of the task's approve,
  reject or return rules, checked as the decision checks them, and a role must
  be named by one. Otherwise it is a 422 `TARGET_CANNOT_DECIDE` naming what the
  decisions need. A task with no such decision, such as the owner's correction
  after a return, can be reassigned to anybody. The process does not move. The
  task's history records `REASSIGN` with any comment, and the audit trail
  records the change. **No route cancels a task** (decision **D-91**).
  **The Roles page's open-tasks list reassigns**: when a delete is refused for
  open tasks, an administrator who also holds `workflow:task:reassign` has a
  **Reassign** action on each listed task. Its dialog takes a role or a user,
  never both, and an optional reason; a refusal is shown under the field that
  named the target, a task decided meanwhile on the dialog, and the list is
  read again after a reassign, so an emptied list says the delete can be tried
  again.
- **The external system registry** (FR-INT-001;
  [#520](https://github.com/sujanto-gaws/kelir/issues/520)). **Admin →
  External Systems** registers the systems Kelir integrates with, such as an
  ERP, an HR system or an e-signature provider. Each system has a code, name,
  type, base URL, authentication type, timeout and retry policy. Its detail
  page manages the system's endpoints and credential references. It is served
  by 15 operations under `/api/v1/integration/external-systems`
  ([SDD](docs/design/01.%20System%20Design%20Document.md) §9.3).
  - **Deactivate, never delete.** `POST …/deactivate` and `POST …/activate`
    are both under `integration:external-system:deactivate`, so turning a
    system off and back on is one permission. An edit cannot move a system
    into or out of `INACTIVE`. `ACTIVE` ↔ `MAINTENANCE` is still an edit. An
    endpoint is retired with `status: INACTIVE`, and neither a system nor an
    endpoint can be deleted.
  - **A credential is stored as a reference to where its secret is kept.**
    Only the shapes `env://NAME` and `vault://path[#field]` are accepted, and
    only the shape is checked. A secret typed as a path segment, such as
    `vault://sk_live_…`, has the right shape, and it is stored and returned as
    sent. Put the secret in the store first, then enter its reference. Only
    the test call above resolves a reference. A `baseUrl` containing a user name or password
    is refused as `CREDENTIALS_IN_URL`, and one with any query string as
    `QUERY_IN_BASE_URL`, so a key cannot ride in `?api_key=`. **An endpoint's
    `path` may carry a query**, which is configuration and is not protected:
    it is shown to every `:read` holder and audited as sent (decision
    **D-100**, [#554](https://github.com/sujanto-gaws/kelir/issues/554)).
  - **Credentials have their own permissions.** They are under
    `integration:credential:*`, and the detail page does not show the section
    without `integration:credential:read`. Endpoints use the system's
    permissions. A new tenant's administrator does not start with the
    credential permissions (see *Upgrade notes*).
  - Every change is written to the audit trail.
  - **The registry is configuration only.** The test call is what calls out
    and writes a log row, and the integration log reads it, both above.
    Nothing receives a call yet (FR-INT-003). Four of the eight new tables
    have no writer yet: `integration_mappings`, `webhook_subscriptions`,
    `webhook_events` and `inbox_events`.
- **Choosers search the server past their first 100 rows**
  ([#525](https://github.com/sujanto-gaws/kelir/issues/525),
  [#597](https://github.com/sujanto-gaws/kelir/pull/597)). The document
  type on **New document**, the form, list and workflow of a document type,
  the roles on a user, the person and type of a delegation window, and the
  person a task is handed to each read one page of 100 rows, and the form and
  list choosers then kept only the published or active ones, so a row that
  sorted past the hundredth could not be picked. Each is now a searching
  chooser (`SearchSelect`): it asks the server for the first 100 rows that
  match what is typed, sends the status it needs as a filter rather than
  applying it to a page, and says *Showing 100 of N* when there are more.
  - **The list endpoints for document types, forms, lists, workflow
    definitions, users and roles take `search`, and all but roles take
    `status`.** `search` is a case-insensitive substring of the key and the
    name (a user's username, email and display name), in which `%`, `_` and
    `\` match themselves; a blank one is ignored. `status` is an exact match,
    and one outside the resource's vocabulary is a 422. `meta.total` counts
    the rows matching both, and the order is by key as before. The search is
    an unindexed `ILIKE`, as the existing searches are.
  - **A NUL in any list's search is now a 422** on the search field, where it
    was a 500 on every searching list, the documents list and external
    systems included.

### Changed

- **The browser flows' stack has one system an integration test call can reach, and a flow sees
  it answer** ([#593](https://github.com/sujanto-gaws/kelir/issues/593)). #547's and #548's flows
  each end in a refusal, because a release stack has no system to call, and #548's AC6 had been
  accepted as partial for that reason. `deploy/staging/docker-compose.e2e.yml` is an overlay that `deploy.sh` layers
  over the release compose file when the new `KELIR_COMPOSE_OVERLAY` names it: a stand-in system
  (`e2e/upstream/server.mjs`) on a private network of its own, that one address as a `/32` in
  `KELIR_INTEGRATION_ALLOWED_CIDRS`, and `KELIR_INTEGRATION_SECRET_SYSTEM__E2E_UPSTREAM_TOKEN` on
  the backend. `a-test-call-is-answered-and-its-secret-is-masked.spec.ts` sees *Success* and
  *HTTP 200* in the dialog and the log beside a call the system answered `404`, `[REDACTED]`
  wherever the system echoed the credential, no response carrying the secret, and the call in the
  system's own journal. **No deployment changes**: the variable is unset everywhere but CI's
  browser job, the release compose file and both images are as they were, and no product code was
  touched. **The release smoke pass layers the overlay and gives the harness
  `KELIR_E2E_UPSTREAM_TOKEN`.** Without the token and outside CI that one flow is skipped, and the
  report says so; with the token, or in CI, it runs or fails
  ([Release Process](docs/standards/04.%20Release%20Process.md) §4 step 7,
  [`e2e/README.md`](e2e/README.md)).
- **The release images are built from pinned releases, and a test holds every Dockerfile to it**
  ([#590](https://github.com/sujanto-gaws/kelir/issues/590)). The frontend image was built
  `FROM caddy:2-alpine`, which follows every Caddy 2 release, and no test read a Dockerfile.
  `deployment_images_are_pinned.rs` now finds every Dockerfile in the repository by name and
  refuses a `FROM` that names a line instead of a release. The four bases are pinned to what their
  lines resolved to on 2026-09-30, checked by digest, so nothing a release runs changed:
  `caddy:2.11.4-alpine`, `node:24.21.0-alpine`, `rust:1.89.0-slim-bookworm` and
  `debian:bookworm-20260918-slim`. See [Installation and
  Deployment](docs/operations/01.%20Installation%20and%20Deployment.md) §2.
- **ClamAV is pulled from `ghcr.io/sujanto-gaws/clamav:1.5.4`**, Kelir's own copy, in CI and both
  compose files ([#546](https://github.com/sujanto-gaws/kelir/issues/546)). `1.5.4` is what
  `clamav/clamav:1.5` resolved to on 2026-09-29, copied registry to registry, so the digest is
  upstream's. Two registries have closed on MinIO without notice (**D-80**, **D-92**), and ClamAV
  is the other image CI's backend job needs from a single vendor. Every other image is accepted
  where it is, and #546 records why for each.
- **The coding standard says hand-built forms are validated by the server**
  ([#541](https://github.com/sujanto-gaws/kelir/issues/541)). [Coding
  standard](docs/standards/01.%20Coding%20Standard.md) §3.4 and the
  [SDD](docs/design/01.%20System%20Design%20Document.md)'s stack table said
  hand-built forms use VeeValidate and Zod. Neither is a dependency, and no
  form uses them. Every hand-built dialog submits and places a 422's
  `details` under each field by path (`useFormErrors`). The product owner
  chose, on 2026-09-25, to amend the documents rather than adopt the two
  libraries, so the standard, the SDD and architectures/01 now say that. No
  code changes. The dynamic form renderer's client-side JFSS rules are not
  affected.
- **An access token outlives a tenant's suspension or deactivation, or a
  change of a user's status, by at most 15 minutes, and the documents and
  screens now say so** (decision **D-104**,
  [#652](https://github.com/sujanto-gaws/kelir/pull/652)). Suspending or
  deactivating a tenant, or setting a user's status to `INACTIVE`, stops
  sign-in and revokes the refresh tokens, so no session is renewed. **An access token
  already issued works until it expires**, 15 minutes after it was issued,
  with no leeway on expiry (the *Fixed* entry for #650): no request checks the
  tenant's or the user's status. The lifetime is a constant, not a setting.
  The product owner chose to state the limit rather than check the status on
  each request. Tests in `tests/organization_tenants.rs` and
  `tests/auth_session.rs` hold the rule.
  - **This corrects `v0.4.0`'s entry**, and
    [Database Schema](docs/design/02.%20Database%20Schema.md) §2.1, which
    said *sessions end rather than merely failing to renew*. That was more
    than the code did.
  - **The tenant dialog and the user dialog state the limit**, and the tenant
    list's delete confirmation says a deleted tenant's users are signed out
    at once. So do the
    [SDD](docs/design/01.%20System%20Design%20Document.md) §11.1 (the rule,
    for tenant and user alike), §5.4 and §9.3.6, Database Schema §2.1,
    architectures/01 §18.1 and the
    [User Manual](docs/operations/03.%20User%20Manual.md) §11.4.
  - **A deletion is not this limit's case.** A deleted tenant's or user's
    token is refused at once, and the user list's Deactivate button deletes
    the account (decision **D-105**, the *Fixed* entry for #650 and #648).
    Only a change of a user's status is this entry's.
  - **Beside the limit, a refresh does not itself check the tenant's status**
    and relies on the revocation that follows a status change. It was found
    by reading the code and has not been shown to happen
    ([#649](https://github.com/sujanto-gaws/kelir/issues/649), open, placed
    after this release).

- **A `Draft` ADR whose blocker this same tree delivers is refused**
  ([#545](https://github.com/sujanto-gaws/kelir/issues/545),
  [standards/06](docs/standards/06.%20Architecture%20Decision%20Records.md)
  §5.1). ADR-0041 merged `Draft`, blocked by #519, in the pull request that
  closed #519, and `adr_records_are_current.rs` accepted it because it named a
  blocker. It now also fails when every issue a `Draft` record's `Blocked by:`
  names is cited in `CHANGELOG.md`'s `[Unreleased]` section: named in the
  parenthesis right after an entry's bold headline. An issue mentioned anywhere else does not count, and
  neither does one under `### Known limitations`, which cites open issues. A
  `Draft` whose `Blocked by:` names no issue, such as a template copy with the
  commented `#NNN` left in, is refused too; it used to pass.

- **A release is refused when a verification record it cites was read by a
  session that wrote some of the release**
  ([#549](https://github.com/sujanto-gaws/kelir/issues/549),
  [#448](https://github.com/sujanto-gaws/kelir/issues/448)).
  `releases_are_independently_verified.rs` checked that a cited record exists
  and is new, and took the record's word that its reader was independent. It
  now reads each session a cited record names in its `**Reader session:**`
  line against the `Claude-Session:` lines from the previous release tag to
  the release's tag, or to `HEAD` before the tag. A commit that changes only
  `projects/verifications/` is the reading's own record and does not count.
  Every verification record from record 19 on must name its reader; records
  01–18 predate the field and are exempt. Every release record up to
  `v0.8.0`'s passes, and none of them cites record 19 or later.

- **A release record's follow-up without an issue is refused under any list
  marker** ([#486](https://github.com/sujanto-gaws/kelir/issues/486)). Rule 10
  of `releases_are_independently_verified.rs` started a follow-up row only at
  `- `, and read a row written with `*`, `+`, `2.`, `2)` or a tab after the
  marker as a wrapped line of the row above. So an unfiled follow-up under a
  filed one passed. Every CommonMark list marker now starts a row. No release
  record on `main`, now or at any earlier commit, changes verdict.

- **A release record's citation is compared by the record it opens, not by
  its spelling** ([#483](https://github.com/sujanto-gaws/kelir/issues/483)).
  Rules 2 and 7 of `releases_are_independently_verified.rs` compared the text
  of a link. So `../verifications/./15…` and `../verifications/%31%35…`, both
  record 15, counted as a record no release had cited, and
  `../verifications/../releases/07…` counted as a verification record. A
  citation is now decoded and resolved before any rule compares it, and one
  that does not land directly in `projects/verifications/` is refused. A
  release that cites something but no numbered record is refused, where it
  used to be skipped. No release record on `main`, now or at any earlier
  commit, changes verdict.

- **A release tag whose commit does not already carry its record is refused**
  ([#484](https://github.com/sujanto-gaws/kelir/issues/484)).
  `releases_are_independently_verified.rs` read only `Final` release records,
  and a record goes `Final` after its tag, so the gate could turn red only
  once the tag existed. It now reads each tag from `v0.7.0` on with `git`:
  the tagged commit must hold that release's record, and the record there
  must already cite a new verification record. `Draft` is expected there. A
  new workflow runs the test when a `v*` tag is pushed. It detects a wrong
  tag and cannot stop one being pushed. `v0.7.0` and `v0.8.0` pass.

- **A status report's browser-flow check reads the report as it renders**
  ([#468](https://github.com/sujanto-gaws/kelir/issues/468),
  [status report template](projects/status/00.%20Status%20Report%20Template.md)).
  From Sprint 17 on, `sprint_reports_are_verified.rs` rule 4 asks a report's
  Scope Status to cite a pull request that added a browser spec, or to say
  `verified by inspection only`. It now reads the report with a CommonMark
  parser, `pulldown-cmark`, added as a test-only dependency that the release
  binary does not contain. It refuses the phrase or a citation that a reader
  cannot see: in an HTML comment, a link reference definition, a link's title
  or destination, an image, a tag's attributes, or an element marked `hidden`
  or given a `style`. A link, Markdown or `<a href>`, counts by where it
  points and never by its label, so a link to another repository's pull
  request cites nothing, even when its number or label matches a Kelir one.
  Nor does a link whose label is empty or hidden, or whose path has a `.` or
  `..` segment. A citation in code does not count. A pull request whose spec a later commit
  deleted no longer counts, and one whose spec was moved still does. No status
  report `main` has held changes rule 4's answer. The Sprint 6 report, which
  writes the phrase in bold, now counts as saying it, so it leaves rule 6's
  list of pre-rule sprints that neither cite a spec nor say the phrase.

- **MinIO and `mc` are fetched from `ghcr.io/sujanto-gaws`** (decision **D-92**).
  `quay.io/minio/*`, where D-80 moved them, closed to anonymous pulls on
  2026-09-24. The copies are MinIO's own linux/amd64 filesystems, rebuilt
  unmodified with their original configuration and checked file by file. The
  tags are unchanged and the digests are new. A deployment on arm64 cannot use
  them (see *Upgrade notes*).
- **A role that an open task still needs cannot be deleted**
  ([#487](https://github.com/sujanto-gaws/kelir/issues/487), decision **D-89**).
  `DELETE /api/v1/identity/roles/{id}` used to answer 204 whatever was
  waiting on the role. It now answers **409 `ROLE_HAS_OPEN_TASKS`**, says how many
  open tasks need the role, and changes nothing. A task needs a role when it
  is offered to it **and unclaimed**, or when a decision it offers is
  `allowedBy` that role, claimed or not. A claimed task does not need the
  role it was offered to, because its assignee can decide it without that
  role ([#529](https://github.com/sujanto-gaws/kelir/issues/529)). Deciding
  those tasks or reassigning them clears this refusal (see *Added*,
  [#512](https://github.com/sujanto-gaws/kelir/issues/512)), and the 409 ends
  *decided or reassigned first*; a published workflow definition naming the
  role still refuses the delete
  ([#510](https://github.com/sujanto-gaws/kelir/issues/510), below). No route
  cancels a task. A document submitted while a role is being deleted waits
  for the delete, then is refused as `ASSIGNMENT_UNRESOLVED` if the delete
  went through, ~~with nothing written~~ and keeps its status. A first
  submission stays in `DRAFT`, and on a numbering rule that allows gaps it
  loses the number it was allocated (corrected 2026-11-04,
  [#699](https://github.com/sujanto-gaws/kelir/issues/699): such a rule
  allocates and commits the number before the submission's transaction; a
  resubmission allocates none). For a role deleted before this release
  with tasks still open, see *Upgrade notes*
  ([#511](https://github.com/sujanto-gaws/kelir/issues/511)).
- **A task is not raised when a decision on it names a role that is gone**
  ([#509](https://github.com/sujanto-gaws/kelir/issues/509)). A task offered to one role, in a state
  whose `APPROVE` or `REJECT` is `allowedBy` a role that is not live, used to
  be raised and then refuse that decision as `ASSIGNMENT_UNRESOLVED`, on a
  document already `PENDING_APPROVAL`. The transition that would raise it is
  now refused with the same code, naming the edge
  (`transitions.<state>.<action>.allowedBy.roleCode`), and ~~nothing is
  written: a submit leaves the document in `DRAFT`~~ a first submission leaves
  the document in `DRAFT`, and on a numbering rule that allows gaps it loses
  the number it was allocated (corrected 2026-11-04,
  [#699](https://github.com/sujanto-gaws/kelir/issues/699); a resubmission
  allocates none). The
  roles an edge names
  are also held while the task is raised, so a role delete can no longer slip
  between them and strand the task. A published definition whose edge names a
  role that no longer exists now refuses at submit (see *Upgrade notes*).
- **A role that a published workflow definition names cannot be deleted**
  ([#510](https://github.com/sujanto-gaws/kelir/issues/510), decision
  **D-91** (3)). `DELETE /api/v1/identity/roles/{id}` answered 204 for a role
  that a published definition named in a task's `assignment` or an edge's
  `allowedBy`. After that, every submission routed to the definition was
  refused as `ASSIGNMENT_UNRESOLVED` until a new revision was published. The
  delete now answers **409 `ROLE_NAMED_BY_PUBLISHED_DEFINITION`**, a code of
  its own, and names each such definition by key, name and revision.
  - **What counts:** an `ACTIVE` revision, and a `DEPRECATED` one while an
    approval still runs on it, since that approval can still reach a step
    naming the role. A draft does not count, and nor does a task's
    `escalation`, which nothing runs yet.
  - **One reason at a time:** while open tasks need the role, the delete
    answers D-89's refusal, unchanged. The definitions are checked only once
    no open task needs the role.
  - **Publishing a new revision does not free the role.** The old revision
    stays `ACTIVE`, and no route deprecates one yet
    ([#573](https://github.com/sujanto-gaws/kelir/issues/573)), so it keeps
    the role held until it is removed. Bind the document types to the new
    revision, then delete the old one with
    `DELETE /api/v1/workflow/definitions/{id}`, which is refused while
    approvals still run on it.
  - **Publishing still does not check that a definition's roles exist**, so a
    definition naming a deleted role can still be published afterwards
    ([#572](https://github.com/sujanto-gaws/kelir/issues/572)).
  - **`AppError::conflict_with_code`** answers a 409 with a code other than
    `CONFLICT`. Every other 409 keeps `CONFLICT`.

### Fixed

- **The API description, three screens and JWSS no longer claim more than
  the code does**
  ([#664](https://github.com/sujanto-gaws/kelir/issues/664),
  [#665](https://github.com/sujanto-gaws/kelir/issues/665),
  [#666](https://github.com/sujanto-gaws/kelir/issues/666), verification
  record 21, Findings 2 to 4). Nothing the server or the screens do changed.
  - **The test call's `EGRESS_REFUSED` explanation** claimed loopback,
    link-local and cloud metadata addresses refused without a limit. It now
    says no setting allows them. An IPv6 address in one of the five translated forms of
    decision **D-103** is judged public whatever IPv4 address it carries, and
    the test call's OpenAPI description and the
    [User Manual](docs/operations/03.%20User%20Manual.md) §11.5 now say so.
    [ADR-0043](docs/architectures/adr/0043.%20A%20Test%20Call%20Runs%20in%20the%20Request,%20Resolves%20Only%20env%20Secrets,%20and%20Connects%20Only%20to%20a%20Checked%20Address.md)
    §4 claimed the server could not be pointed at those addresses; it now
    claims that only for an address the guard classes as one of them, and
    states D-103's limit among the negatives. §2, §5 and §6 counted local-use
    NAT64 as a form of its own beside the five; it is NAT64's second range,
    and SDD §9.3.6 and Installation and Deployment §7.1 now count it so.
  - **The test call's OpenAPI description and three screens said every
    secret is masked.** The description claimed the secret redacted in the
    preview whatever its spelling, and the test-call dialog, the integration
    log and a log row's detail claimed secrets masked without a limit. Each
    now says an echo of the secret is masked only in the spellings ADR-0043
    §R lists, and that any other spelling is shown or stored as the system
    sent it. The description also named one pinned address: the connection is
    pinned to every checked address.
  - **[JWSS](docs/schema/JSON%20Workflow%20Schema.md) §5.3** said an `OWNER`
    task goes to the submitter. It goes to the document's
    creator, as the entry on #579 below says. The row now also says that an
    `allowedBy: "OWNER"` edge refuses anybody but the creator or the
    creator's delegate on a task, and that no
    `SUBMIT` edge is fired, so any holder of `document:submit` can submit
    another user's draft. Its known limit for
    `OWNER_DEPARTMENT` said a task whose assignment and `allowedBy` both use
    the scope needs somebody in both departments. A grant of the role with no
    department satisfies any department, so its holder decides the task.
- **A resubmit arriving during a task action on the same document no longer
  deadlocks and answers 500**
  ([#663](https://github.com/sujanto-gaws/kelir/issues/663)). The resubmit
  locked the document, then the workflow instance. A claim, hand-off,
  reassign or decision locks the instance, then writes a
  `workflow_task_history` row whose foreign key takes the document.
  PostgreSQL aborted one side, and it answered `500 INTERNAL_ERROR`. A submit
  now locks the instance before the document, so it waits and then answers
  what it would have answered alone. A resubmit into a state that raises a
  task while the correction task is open is still refused with a 409
  ([#667](https://github.com/sujanto-gaws/kelir/issues/667)). A submit whose
  document starts a workflow between the submit's first read and its lock is
  answered `409 CONFLICT`, and submitting again succeeds.
- **A deleted tenant's access token, and a deleted user's, are refused at
  once on every route, and no token is accepted past its expiry**
  ([#650](https://github.com/sujanto-gaws/kelir/issues/650),
  [#648](https://github.com/sujanto-gaws/kelir/issues/648), decision
  **D-105**,
  [ADR-0045](docs/architectures/adr/0045.%20Every%20Authenticated%20Request%20Reads%20That%20Its%20Tenant%20and%20User%20Are%20Not%20Deleted,%20and%20a%20Token%20Has%20No%20Leeway.md)).
  A token issued before its tenant was deleted read the tenant's data and
  could create a user in the deleted tenant until the token expired. A deleted
  user's token worked on every route that did not read the user's own row.
  - **Every authenticated route now answers such a token 401 `UNAUTHORIZED`**,
    from the next request after the deletion, with the envelope an expired
    token gets and no reason in it. Each authenticated request reads that its
    token's tenant and user are not deleted before the handler runs: 143
    operations, counted 2026-10-01. A token naming a tenant or a user that
    has no row, or a user of another tenant, is refused the same way. If that
    read fails, the request is answered with a 5xx, never accepted and never
    401.
  - **The user list's Deactivate button signs that user out at once.** It
    deletes the account. Setting a user's status to `INACTIVE` in the edit
    dialog does not: that user stays signed in until the token expires
    (decision **D-104**).
  - **An integration test call by such a caller answers 401, not 500**, and
    writes no `integration_logs` row (#648).
  - **An access token is accepted for 15 minutes, to the second.** It is
    accepted up to and including the second of its `exp`, and refused from
    the next. Verification allowed a further 60 seconds past expiry, the JWT
    library's default leeway. It is now set to zero.
  - **Unchanged**: a `SUSPENDED` or `INACTIVE` tenant's token, and an
    `INACTIVE` or `LOCKED` user's, work until they expire (D-104), at most 15
    minutes.
    Refresh, logout and sign-in are not given the check
    ([#649](https://github.com/sujanto-gaws/kelir/issues/649) stays open). A
    password change does not end an access token already issued. Roles and
    permissions in a token stay a snapshot from its issue.

  [SDD](docs/design/01.%20System%20Design%20Document.md) §11.1 states the
  rule; §5.4 and §9.3.6,
  [Database Schema](docs/design/02.%20Database%20Schema.md) §2.1,
  architectures/01 §18.1, the
  [User Manual](docs/operations/03.%20User%20Manual.md) §2, §11.1 and §11.4
  and
  [Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
  §7 follow it.
- **The kind-mismatch refusal reads as one sentence**
  ([#558](https://github.com/sujanto-gaws/kelir/issues/558)). Publishing or
  saving a workflow definition whose `actions` name a before-only handler is
  refused with 422 `HANDLER_KIND_MISMATCH`, and the detail's `message` carried
  three runs of 34 spaces mid-sentence: the source line's indentation, kept in
  the text. The words are unchanged. The sentence for a `guards` entry naming
  an after-only handler had one such run; no handler is after-only yet, so no
  route returns it. Five more texts had the same defect and are fixed with it:
  - 422 `INCOMPLETE_ENTITY_LINK` for an `entityId` sent without an
    `entityType` carried a line break and thirteen spaces.
  - The 409 from `PUT /api/v1/documents/{id}/status` on a document a workflow
    is deciding carried two runs of ten spaces.
  - The 200 descriptions of `GET /api/v1/identity/roles` and
    `GET /api/v1/identity/roles/{id}` in the OpenAPI document carried runs of
    thirteen spaces: five in the first and one in the second.
  - One error log line, for a workflow definition found in another tenant,
    carried fourteen spaces.

  A client that compares any of these messages byte for byte sees a change;
  the codes, paths and statuses are the same.
- **An admin dialog says why a save was refused when no input reads the
  reason** ([#576](https://github.com/sujanto-gaws/kelir/issues/576)). The
  User, Tenant, Role and Delegation dialogs placed a 422's `details` under
  their inputs and dropped any detail addressed elsewhere: an unknown field,
  an input with nowhere for a message (a user's department or status, a
  role's description or permissions, a delegation's scope or reason), or a
  field the dialog's mode does not draw. The save was refused and the form
  looked valid. Such a detail is now listed on the form as `path: message`,
  in an alert, as the integration dialogs and the reassign dialog already
  did. Three paths the integration dialogs counted as shown and did not
  show are shown too: a credential's `isActive` and an endpoint's
  `description` under their inputs, and an external system's `status` in the
  list when registering. A detail the server sends with no `path` is listed
  as its message alone. All eight dialogs draw it with one component,
  `FormUnplacedErrors`, and `unplacedErrors` moved beside `useFormErrors`
  ([coding standard](docs/standards/01.%20Coding%20Standard.md) §3.4, which
  now requires it of every form that uses `useFormErrors`).
- **An `OWNER_DEPARTMENT` scope resolves**
  ([#579](https://github.com/sujanto-gaws/kelir/issues/579), **D-99**). A
  `DEPARTMENT_ROLE` rule with `departmentScope: "OWNER_DEPARTMENT"` published
  cleanly and then refused every task and decision that used it with 422
  `ASSIGNMENT_UNRESOLVED`, because nothing read the owner's department. It is
  now the department in the document creator's `users.department_id`, and an
  `INACTIVE` department still counts. A creator with no department, or whose
  department has been deleted, is refused with `ASSIGNMENT_UNRESOLVED` at
  `…departmentScope`, and the deleted department is named. A task keeps the
  department it was raised with, and an edge's `allowedBy` reads the
  creator's department at each decision and reassign
  ([JWSS](docs/schema/JSON%20Workflow%20Schema.md) §5.3).
- **An `OWNER` task goes to the document's creator when somebody else submits
  it** ([#579](https://github.com/sujanto-gaws/kelir/issues/579)). The first
  submit passed the submitter as the owner, so an `OWNER` assignment on the
  first state went to whoever pressed submit. The resubmit, the decision and
  the reassign already read the creator.

- **A tenant can no longer resolve another tenant's integration secret**
  ([#618](https://github.com/sujanto-gaws/kelir/issues/618), verification
  record 20, Finding 1). A test call resolved any `env://` name under
  `KELIR_INTEGRATION_SECRET_`, whoever called: a tenant created through
  `POST /api/v1/organization/tenants` granted itself
  `integration:credential:create`, named the system tenant's variable, and
  was sent its token. A name now resolves only in the caller's own namespace,
  `KELIR_INTEGRATION_SECRET_<TENANT CODE>__<NAME>`, read from the caller's
  tenant before the environment is read, and in a single-tenant deployment
  too. A name two live tenants' codes both cover is refused for both. Another
  tenant's variable answers `SECRET_NAME_NOT_PERMITTED` with the same bytes
  whether it is set or not, and the message names only the caller's own
  prefix. See *Upgrade notes*.
- **A test call no longer reaches three cloud metadata addresses, or an
  IPv4-compatible address**
  ([#622](https://github.com/sujanto-gaws/kelir/issues/622), verification
  record 20, Finding 5). The egress guard refused `169.254.169.254` as
  link-local, and classed `100.100.100.200` (Alibaba Cloud) and
  `192.0.0.192` (Oracle Compute Classic) as public and `fd00:ec2::254` (AWS
  over IPv6) as unique-local. The first two were reached with no setting,
  and the third with `fd00::/8` in `KELIR_INTEGRATION_ALLOWED_CIDRS`, which
  is the Installation guide's own example. On those platforms the call's
  preview would have been the metadata service's answer. All three are now
  refused with `EGRESS_REFUSED` as *a cloud metadata address*, whatever is
  listed. They are refused as addresses and not as ranges: the rest of
  CGNAT stays public, and the rest of `fd00:ec2::/32` stays unique-local.
  **`::a.b.c.d` is judged as the IPv4 address it carries**, as
  `::ffff:a.b.c.d` already was: `::127.0.0.1` was read as a public IPv6
  address and is now refused as loopback, and `::10.1.2.3` needs its IPv4
  range listed. No setting changes, and nothing that was refused is now
  allowed.

- **A decision, claim or hand-off arriving during a reassign no longer
  deadlocks and answers 500**
  ([#619](https://github.com/sujanto-gaws/kelir/issues/619)). The reassign,
  the claim and the hand-off locked only the task, then wrote a
  `workflow_task_history` row whose foreign key took the instance, the reverse
  of a decision's order. PostgreSQL aborted one side, and it answered
  `500 INTERNAL_ERROR`. All three now lock the instance, then the task, as a
  decision does, so the later request waits and then answers what it would
  have answered alone. Every status is unchanged. The cost is that task
  actions on the same workflow instance now run one at a time (ADR-0042 §2,
  §4).
- **A role's code and name are validated by the server**
  ([#575](https://github.com/sujanto-gaws/kelir/issues/575)). Nothing checked
  them: an empty or blank `roleCode` was stored, and a code over 64 characters
  or a name over 200 reached the database and answered 500.
  `POST /api/v1/identity/roles` now refuses a blank `roleCode` or `name`
  (`REQUIRED`), and one longer than its column once trimmed, 64 and 200
  characters (`TOO_LONG`), with 422 `VALIDATION_ERROR` and a detail at each
  field's path, reported together with a repeated permission id.
  `PUT /api/v1/identity/roles/{id}` holds a present `name` to the same rules;
  an absent one is left as it is. Nothing is written on a refusal. The Roles
  dialog's own blank check stays as a pre-check.

- **A value PostgreSQL cannot store, sent in a query parameter, is a 422 and
  not a 500**
  ([#601](https://github.com/sujanto-gaws/kelir/issues/601),
  [#594](https://github.com/sujanto-gaws/kelir/issues/594),
  [ADR-0044](docs/architectures/adr/0044.%20A%20Value%20PostgreSQL%20Cannot%20Store%20Is%20Refused%20in%20One%20Shared%20Place,%20Never%20per%20Parameter.md)).
  - **A NUL (`%00`) in any query parameter is refused** with 422
    `VALIDATION_ERROR`, a detail on that parameter with code
    `INVALID_CHARACTER`, before the route reads anything. `GET /api/v1/audit`
    answered 500 to one in `objectType` or `eventType`. A NUL in a uuid, an
    enum or a status parameter now gets `INVALID_CHARACTER` too, where it got
    `INVALID_TYPE`, `UNKNOWN_VALUE` or `INVALID_VALUE`.
  - **A `from` or `to` before 4714 BC is refused on `GET /api/v1/audit`** with
    `OUT_OF_RANGE` on the field, as `GET /api/v1/integration/logs` already
    refused it. It answered 500, or matched as though it were the first
    instant PostgreSQL stores. When both bounds are out of range, both are
    named.
  - **The OpenAPI document now lists the query parameters of
    `GET /api/v1/rad/actions` and `GET /api/v1/rad/lists/{id}/rows` as query
    parameters.** It listed them as required path parameters, which a
    generated client would have followed.
  - **The rule covers query parameters, and the 33 list routes the test walks
    are held to it.** A string in a path or a request body is not covered
    (ADR-0044), and **these are still answered 500**: a NUL in a string path
    parameter, such as `GET /api/v1/rad/lists/by-key/%00`
    ([#657](https://github.com/sujanto-gaws/kelir/issues/657)); and a date
    PostgreSQL cannot store in a request body on the credential route, which
    is new in this release, a NUL in a role's code, and a NUL in the
    party-role path ([#668](https://github.com/sujanto-gaws/kelir/issues/668)).
    Both issues are placed after this release.

- **Firefox no longer refuses a value because it gave up matching a pattern**
  ([#496](https://github.com/sujanto-gaws/kelir/issues/496)). On a pattern
  that backtracks long enough, Firefox throws *too much recursion*, and the
  form renderer counted that as a violation, so a value the server accepts
  could not be submitted. A match that throws is now left undecided: the
  form says the rule, or `validation.pattern`, is checked on submit, and the
  server decides. **A pattern the browser cannot compile still fails**, as
  before. Once a keyword such as `validation.maxLength` has failed on the
  field, the renderer also runs none of the rules it decides itself
  (`matchesField`, `notMatchesField`, `oneOf`, `notOneOf` and `regex`), which
  changes no verdict.
  This changes nothing for a browser that keeps matching without throwing.
  The browser harness gains its first Firefox flow, and CI installs Firefox
  for it. Validation Rule Registry 1.5.6, and ADR-0016 is amended.
- **The stranded-task query in Installation and Deployment §9 says which
  tenant and which role** ([#533](https://github.com/sujanto-gaws/kelir/issues/533)),
  **and no longer lists a task its assignee can decide**
  ([#529](https://github.com/sujanto-gaws/kelir/issues/529)). It spans every
  tenant, and document numbers are unique only within one, so it now returns
  `tenant_code`; and it returns the deleted role's `role_id`, which the
  repair's first step needs and `role_code` does not name. A claimed task
  offered to a deleted role is no longer listed, matching the delete's own
  count. A backend test now runs the query as the document prints it.

- **The browser harness's `build-a-list` passes on a database with more than
  20 document types** ([#503](https://github.com/sujanto-gaws/kelir/issues/503)).
  It waited for the new type's row on the type list, which shows 20 rows
  ordered by code, so on a database already holding twenty types it timed out
  on a type that had saved. A release rehearsal running the harness twice on
  one database hit it. It now confirms the save by the `201` and the closed
  dialog, and finds the type on the new-document screen. Reproduced red, then
  green, against a stack holding 26 types.
- **Five more browser specs pass on a database that is not empty**
  ([#521](https://github.com/sujanto-gaws/kelir/issues/521)). An audit of all
  sixteen found five that waited for a row on page one of a 20-row list:
  `build-a-form` and `configure-a-document-type` on the type list,
  `create-a-tenant` for the deployment's own tenant, `find-a-supplier` before
  filtering, and `sign-out-and-the-roles-screen` for `ROLE-ADMIN`. They now
  confirm a save by its response, search by the run's suffix, or turn the
  pages. It also found that `build-a-form`, `build-a-list` and
  `configure-a-document-type` chose their form by a title every run shares, so
  from the second run on they bound the **first** run's form and still
  passed. Each now suffixes the title and checks the saved type names its own
  form. All five were red against a stack padded past 20 rows, and green
  after.
- **A task whose decision is certain to be refused, because a deleted role
  stands in its way, is no longer *waiting for you***
  ([#487](https://github.com/sujanto-gaws/kelir/issues/487),
  [#530](https://github.com/sujanto-gaws/kelir/issues/530)). Deleting a role
  left its grants live, and the inbox read only the grant. So an unclaimed
  task offered to the role stayed on the inbox, the dashboard's waiting count
  and its pending-task card, and its page opened and could be claimed, while
  deciding it failed with `ASSIGNMENT_UNRESOLVED`. A grant of a deleted role
  is no longer read as a grant anywhere the inbox or a claim asks who holds a
  task. **A claimed task** reached its assignee whatever became of any role.
  One whose decision is certain to be refused, because its state has
  `APPROVE`, `REJECT` or `RETURN` edges and every one of them names a role
  that is no longer live, stayed on the assignee's list, its count, both
  dashboard cards and its page. It is now filtered there too, and its page
  answers 404. A claimed task that can still be decided through a live edge
  is unaffected, even if the role it was offered through is gone, and so is
  one whose state has no such edge at all, such as a returned document's
  correction task, which is resubmitted rather than decided. The filtered
  tasks stay open, and no inbox shows them. Installation and Deployment §9's
  query finds them, and a role can no longer be deleted into that state (see
  *Changed*, **D-89**).
- **A role or user that lists one id twice is refused with a 422, not a 500**
  ([#469](https://github.com/sujanto-gaws/kelir/issues/469)). A repeated id in
  a role's `permissionIds` or a user's `roleIds` reached a unique constraint
  and came back as `INTERNAL_ERROR`, naming nothing. It is now refused before
  anything is written, with a `DUPLICATE_IN_ARRAY` detail at the repeat's own
  index (`permissionIds.2`) naming the id and where it first appeared. A
  refused create stores nothing, and a refused update leaves the grant as it
  was. A list with no repeats behaves as before.
- **A refused pattern is told a reason that is true for it**
  ([#466](https://github.com/sujanto-gaws/kelir/issues/466)). A negated class
  was given its positive class's reason and remedy. `^\D+$` was told `١٢٣`
  *fails in the browser and passes here*, which is the reverse, and to write
  `[0-9]`. `^\W+$` was offered `[A-Za-z0-9_]`, `^\S$` was told to write out
  the characters it treats as space, and `caf\B` was explained with `caf\b`.
  Each now gets its own reason and remedy (`[^0-9]`, `[^A-Za-z0-9_]`,
  `[^ \t\r\n]`, and the characters next to the non-boundary). A negated
  remedy claims no agreement between the engines. It first said it *settled
  the class*, which splits under `i`, and the claim was struck under D-88
  ([#531](https://github.com/sujanto-gaws/kelir/issues/531)). The `\w` and
  `\W` reasons also called their remedy *what the browser was already doing*.
  Under `i` the `\w` remedy splits at the same two characters, so that clause
  is struck from both, and the `\w` remedy claims no agreement either
  ([#553](https://github.com/sujanto-gaws/kelir/issues/553)). **`\p{…}` under the `u` flag** was
  refused for lacking the flag. It is still refused, now for a reason that
  holds: the browser and the server accept different spellings of a property.
  **Nothing that was refused is now stored, and nothing stored is now
  refused**: only the messages changed.
- **A decision refused by its edge's `allowedBy` is told about the decision,
  not a task** ([#534](https://github.com/sujanto-gaws/kelir/issues/534)).
  When the role, user or department an `allowedBy` names does not resolve,
  the `ASSIGNMENT_UNRESOLVED` detail ended *"The task this transition would
  create would be assigned to nobody"*, even for an `APPROVE` into a final
  state, which creates no task. It now ends *"Nobody satisfies this edge's
  `allowedBy`, so nobody may take this decision, and it is refused rather than
  let through unchecked"*. A task's `assignment` that resolves to nobody keeps
  its sentence. The code, the `422` and the detail's path are unchanged.

## [0.8.0] — 2026-09-17

Phase 8 closes: **a person who signs in sees their own work, not a version
string.** The dashboard is seven cards over one request: what is waiting for
you and what of it is late, your drafts, the top of your inbox, the documents
you touched last, where the documents you raised stand, and how long they took
to be decided. **[SDD](docs/design/01.%20System%20Design%20Document.md) §14
names six things for this phase — dashboard summary, pending tasks, recent
documents, status chart, overdue tasks and approval reports — and all six
exist.** The phase ran three sprints, not one (**D-77**, **D-81**), and the
third also carried the release run's own controls and four corrections to one
registry claim about which patterns the browser and the server decide alike.

### Upgrade notes

- **Only administrators see the dashboard until a role is granted
  `reporting:dashboard:read`.** `0043` adds the permission and grants it to
  `ROLE-ADMIN` alone. Everybody else still lands on the dashboard after signing
  in, and it tells them which permission they are missing
  ([User Manual](docs/operations/03.%20User%20Manual.md) §3). **Grant it to
  each role that should see its own work there.** It shows nobody else's data:
  every card is about the person looking (**D-82**,
  [ADR-0039](docs/architectures/adr/0039.%20A%20Dashboard%20Widget%20Is%20a%20Purpose-Built%20Endpoint.md)).
- **`0043` and `0044` each build one index, and a plain `CREATE INDEX` blocks
  writes to its table while it builds**: `documents` for `0043`,
  `activity_events` for `0044`. The backend runs migrations as it starts, so on
  a deployment with many rows in either table, plan the upgrade for a quiet
  moment. Both migrations are additive, and `v0.7.0` runs against the migrated
  schema (release process §6).
- **A draft form that uses `\b`, `\B`, a POSIX bracket expression such as
  `[[:digit:]]`, or `\p{…}`/`\P{…}` in a pattern can no longer be published**
  ([#413](https://github.com/sujanto-gaws/kelir/issues/413),
  [#465](https://github.com/sujanto-gaws/kelir/issues/465)). This release
  refuses those constructs where a definition is written, because the browser
  and the server decide them differently. **Publishing re-validates the stored
  definition**, so a draft saved under `0.7.0` with one of them is refused when
  it is published, and so is a new revision copied from a published form that
  has one, even if only its title changed. A form **already published** is not
  reopened and keeps working as it did. **Before upgrading, find the patterns**
  (`validation.pattern` and `regex` rules) that use them and write each out:
  `[0-9]` for a digit class, and a boundary re-expressed with the characters
  around it, such as `(^|[^A-Za-z0-9_])`.
- **A pattern the server accepts may still decide differently in the browser;
  see the [Validation Rule Registry](docs/schema/JFSS%20Validation%20Rule%20Registry.md).**

### Added

- **The dashboard** (FR-RPT-001 to FR-RPT-006; [#436](https://github.com/sujanto-gaws/kelir/pull/436), [#437](https://github.com/sujanto-gaws/kelir/pull/437), [#438](https://github.com/sujanto-gaws/kelir/pull/438), [#457](https://github.com/sujanto-gaws/kelir/pull/457), [#458](https://github.com/sujanto-gaws/kelir/pull/458), [#481](https://github.com/sujanto-gaws/kelir/pull/481)).
  One request, `GET /api/v1/dashboard/summary`, returns every card, under one
  permission (see *Upgrade notes*). Each card is a field on one summary, not an
  endpoint of its own, so the page has a single answer to *what may this viewer
  see* ([ADR-0039](docs/architectures/adr/0039.%20A%20Dashboard%20Widget%20Is%20a%20Purpose-Built%20Endpoint.md)).
  - **Waiting for you** and **Your drafts** — counts, with how many waiting
    tasks are late.
  - **Your pending tasks** — the top of your inbox, in the inbox's own order and
    from the inbox's own statement, so the card and **My Tasks** cannot
    disagree about what you may see.
  - **What is late** — your waiting tasks past their date, the longest late
    first. Lateness is the server's answer, not the browser's clock.
  - **What you touched last** — the documents you most recently worked on.
  - **Your documents by status** — the documents you raised, at each of the ten
    statuses, drawn as a chart with the numbers under it. The chart library
    loads only when the card does
    ([ADR-0040](docs/architectures/adr/0040.%20A%20Chart%20Is%20Drawn%20with%20Unovis%2C%20Off%20the%20First-Load%20Path.md)).
  - **How long approval takes** — for the documents you raised that were
    approved or rejected in the last 90 days: the median time, the slowest,
    and how many. A document that was returned and resubmitted is timed from
    its first submission (**D-83**).
  A row links to its task or document only if you may open that screen too, and
  an empty card says so in words.

### Changed

- **The dashboard no longer shows the backend's version.** It was the page's
  only content before this release ([#436](https://github.com/sujanto-gaws/kelir/pull/436)).
  `/version` still answers.
- **Three more pattern constructs are refused where a definition is written**:
  `\b`/`\B`, POSIX bracket expressions and `\p{…}`/`\P{…}`, with `\b` under
  its own code, `PATTERN_CONSTRUCT_NOT_PORTABLE`
  ([#451](https://github.com/sujanto-gaws/kelir/pull/451)). See *Upgrade notes*
  above for what that does to a draft.
- **The [Validation Rule Registry](docs/schema/JFSS%20Validation%20Rule%20Registry.md)
  claims no subset of patterns that the browser and the server decide alike**
  (1.5.4, [#499](https://github.com/sujanto-gaws/kelir/issues/499)). 1.5.0 to 1.5.3 each made such a claim, and a probe
  split each one. The registry keeps what was measured, and the probe is in
  `scripts/pattern-parity/`.
- **For contributors, four controls now run where they used to be
  instructions:**
  - A commit co-authored by Claude with no `Claude-Session` line fails its pull
    request ([#476](https://github.com/sujanto-gaws/kelir/pull/476), **D-84**).
  - A release record cannot go `Final` carrying a follow-up without an issue
    ([#455](https://github.com/sujanto-gaws/kelir/pull/455),
    [#479](https://github.com/sujanto-gaws/kelir/pull/479)), and the release
    gate no longer accepts a citation that resolves to nothing, an unparseable
    record name or an unrecognised status
    ([#435](https://github.com/sujanto-gaws/kelir/pull/435)).
  - A sprint status report either cites a merge that added a browser flow or
    says `verified by inspection only`
    ([#456](https://github.com/sujanto-gaws/kelir/pull/456)).
  - `End-to-end (browser)` disables every apt source outside `ubuntu.com`
    before installing the browser, so a third party's index cannot hold every
    merge shut ([#430](https://github.com/sujanto-gaws/kelir/pull/430)).

### Fixed

- **A rollback that worked no longer exits 1**
  ([#440](https://github.com/sujanto-gaws/kelir/issues/440)). The
  `/version.json` assertion [#367](https://github.com/sujanto-gaws/kelir/pull/367)
  added on 2026-09-07 read Caddy's single-page fallback — `200 text/html`, the
  whole SPA document, which is what **every frontend image before `0.7.0`**
  answers that path with — as a version that was empty, and an empty version is
  not the expected one. **`v0.6.0` is `v0.7.0`'s only rollback target**, so the
  command `deploy.sh` itself prints as the rollback ended
  `error: the frontend reports , expected 0.6.0 — the wrong image is serving`
  with both `0.6.0` images running and `/health/ready` answering 200. A rollback
  is run when something is already wrong, which is the worst moment to be told
  a working one failed.
  **The assertion is narrowed rather than dropped.** A bundle that names a
  *different* version still fails at every version, floor or no floor; only an
  **absent** answer is excused, only below `0.7.0` where it is the expected
  reply, and only out loud — the deploy prints which artefact it could not
  verify and that the backend's identity is unaffected. On a host with `jq`
  the same response aborted the script with a parse error under
  `set -euo pipefail` instead of reaching that message at all, which is fixed
  with it.
- **MinIO's two images are fetched from `quay.io`, because Docker Hub no longer
  has them** ([#421](https://github.com/sujanto-gaws/kelir/issues/421),
  **D-80**). On 2026-09-12 `minio/minio` and `minio/mc` stopped resolving
  there — the Hub API answers 404 for the repository and the registry 401 for
  the manifest, while `library/alpine` answers 200 through the identical
  anonymous token flow, which is what separates a removed repository from a
  pull limit. **Backend (Rust)** failed in *Start object storage and create its
  bucket* and **End-to-end (browser)** in *Bring the release stack up*, on every
  branch at once and on `main` first, with no commit touching either.
  **The tags did not change**, so this moved where the images come from rather
  than what runs: `quay.io` is MinIO's other official registry and serves both
  at the same release tags —
  `sha256:14cea493d9a34af32f524e538b8346cf79f3321eff8e708c1e2960462bd8936e` for
  the server and
  `sha256:a7fe349ef4bd8521fb8497f55c6042871b2ae640607cf99d9bede5e9bdf11727` for
  `mc`, read on 2026-09-12. **What is not claimed is that those bytes are the
  bytes this project was running**: the images to compare them against are the
  ones that stopped resolving. What is claimed is the same publisher at the same
  tag, with the digests recorded so the next move has a baseline.
  `clamav/clamav` and `axllent/mailpit` are still on Docker Hub and are
  unchanged. A deployment pulling from a mirror or an air-gapped cache needs its
  copy of both MinIO images re-sourced.

## [0.7.0] — 2026-09-10

Phase 7 closes: **a deployment configures Kelir from the browser, and the rules
its forms claim to obey are enforced by the server.** The validation and
calculation engines that JFSS's Tamper-Proof Pattern has assumed since Sprint 8
now exist behind it; a form, a list, a document type and the navigation are each
built on a screen rather than through the API; a stored list definition renders
as a list with its own actions; and a workflow step can be something the product
performs rather than something waiting in somebody's inbox.

**[SDD](docs/design/01.%20System%20Design%20Document.md) §14 names five things
for this phase and all five exist** — the named deliverable was met in Sprint 14
with two sprints still to run (**D-74**), which is why the phase also carries a
regex dialect decision, a conditional operator tier, and three process controls
that had no home in a feature release.

### Upgrade notes

**Three things a deployment does at this upgrade**, and the first two are
permission changes that `0040` and `0041` make on their own:

- **`activity:read` is deleted from the permission catalogue**, and any role
  holding it loses the grant. **Nothing checks it** — `v0.6.0` already stopped,
  which is why this migration waited a release — so no timeline read changes
  behaviour. What changes is that the row is no longer there to grant. See
  *Removed*.
- **Four `rad:menu:*` permissions arrive**, granted to `ROLE-ADMIN` alone. A
  non-admin role that should configure navigation needs them granted
  explicitly; the menu routes check them.
- **A stored pattern is checked when the definition is saved, and two different
  things are refused.** **A pattern this backend cannot compile** — lookahead, a
  backreference — is refused as `PATTERN_NOT_COMPILABLE`, and *that* one was
  already rejecting every value at submit time, because the evaluator maps a
  compile error to *no match*. For it, this release moves an existing failure to
  the moment it can be fixed.
  **A bare `\d`, `\w` or `\s` is the other case and it was working.** It
  compiles on both sides and is refused as `PATTERN_CLASS_NOT_PINNED` because it
  *means* different things — ECMA-262's `\d` and `\w` are ASCII where this
  crate's are Unicode, and the two `\s` sets are both Unicode and differ at the
  edges (U+0085 is whitespace only here, U+FEFF only in the browser). **So a
  form carrying one cannot be republished until it is
  rewritten**: the revision already published keeps serving, and the next
  publish of that definition is refused until the class is written out.
  **`[0-9]` is narrower than `\d` rather than equal to it** — `^\d{4}$` matches
  `١٢٣٤` and `^[0-9]{4}$` does not — so rewriting a class is a
  decision about which digits the field accepts, not a formatting change.
  **And `\s` is not an ASCII class on either side**, so writing it out as
  `[ \t\r\n]` narrows the browser as well as the server — a no-break space
  stops counting as whitespace in both.
  See [ADR-0038](docs/architectures/adr/0038.%20Kelir%20Patterns%20Are%20the%20Linear-Time%20Subset.md).

**No breaking API changes**, and every migration is N−1 compatible: `v0.6.0`'s
images run against this schema.

### Added

- **`conditional.logic` has a registry tier, and the pattern dialect has a
  decision record** (FR-RAD-006,
  [#393](https://github.com/sujanto-gaws/kelir/issues/393), decision **D-15**).
  The [Calculation Rule Registry](docs/schema/JFSS%20Calculation%20Rule%20Registry.md)
  governed `calculate` alone while the backend re-evaluates conditionals too
  (JFSS S10.2), and §2.3 forbade in `calculate` precisely the operators a
  conditional cannot do without — so the operator surface the engine had to
  implement was strictly larger than the matrix and **nothing bounded it**. The
  [operator-parity spike](projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.6
  found that on 2026-08-21 and it stood for four sprints.
  **Registry 1.7.0 adds §2.5**, the tier is §2.1 and §2.2 in full plus §2.3's
  set — thirty-two operators, seventeen of them approved there and nowhere else
  — and §1's *not in this registry, therefore FORBIDDEN* rule now names both
  properties. `log` stays forbidden in both: it is banned as a side effect
  rather than as a wrong return type, which no property makes acceptable.
  **What changes is normativity, not enforcement.** `CONDITIONAL_OPERATORS`
  already refused everything outside the floor when a definition was written;
  it was a floor *derived* from §2.3's rationale rather than a list anything
  could be held to, and the browser holds no equivalent.
  `registry_operator_tiers.rs` now asserts the document and the constant agree
  name for name.
  **[ADR-0038](docs/architectures/adr/0038.%20Kelir%20Patterns%20Are%20the%20Linear-Time%20Subset.md)**
  records the shape half of the same decision: a Kelir pattern is what the
  `regex` crate compiles, with character classes written out.

- **A form definition is refused when its pattern is one this backend cannot
  compile** (FR-RAD-006,
  [#391](https://github.com/sujanto-gaws/kelir/issues/391), decision **D-15**).
  The `regex` rule's params schema says "ECMA 262 regex" and the Rust `regex`
  crate is not that: it rejects lookahead and backreferences at compile time.
  **Stored, such a rule rejected every value** — the evaluator maps a compile
  error to *no match*, so a password-complexity pattern produced a field nobody
  could fill, with no error naming the pattern. That is the right verdict at
  submit and the wrong moment; the definition is now refused when it is written,
  as `PATTERN_NOT_COMPILABLE`, carrying the compiler's own reason.
  **A bare `\d`, `\w` or `\s` is refused too**, as `PATTERN_CLASS_NOT_PINNED`:
  it compiles on both sides and means different things — ECMA-262's `\d` and
  `\w` are ASCII where this crate's are Unicode, and its `\s` differs from this
  crate's at U+0085 and U+FEFF — so the browser and the server would decide
  the same input opposite ways with nothing raised on either side. Write the
  class out: `[0-9]` rather than `\d`.
  Both apply to §5's `validation.pattern` keyword as well as to the rule,
  because one evaluator decides both, and both are raised through the S10.3
  envelope at the seam that already refuses an unregistered rule name.
  **The capability limit is now stated in the
  [Validation Rule Registry](docs/schema/JFSS%20Validation%20Rule%20Registry.md)
  (1.4.0)**: Kelir patterns carry no lookahead and no backreferences, so
  server-side password complexity is several rules rather than one.
  **`fancy-regex` was the rejected alternative**, on the denial of service a
  tenant-authored backtracking pattern would open rather than on what it can
  express.

- **A configured action can belong to one list** (FR-RAD-003, FR-RAD-010,
  [#348](https://github.com/sujanto-gaws/kelir/issues/348)). `rad_actions` has
  carried a `context` and no `list_id` since `v0.4.0`, so a `LIST` action
  belonged to the tenant and was offered on **every** list in it — a deployment
  with two lists could not give them different buttons.
  `0042_rad_action_scoped_to_a_list.sql` adds the column that `rad_list_columns`
  and `rad_list_filters` always had.
  **The null is the old behaviour**: an action naming no list is still offered
  on every list of its context, so nothing changes until a deployment scopes
  something, and no data migration had to guess which list an existing row meant.
  `GET /api/v1/rad/actions` takes an optional `listId`, returning the
  tenant-wide actions **plus** that list's own — it narrows and never excludes —
  and the list renderer now passes the id of the list it is drawing.
  **Asking without a `listId` returns the tenant-wide actions alone**, which is
  deliberate: a caller that has not said which list it is drawing must not be
  handed buttons configured for one.
  **Lists alone are closed.** A `DETAIL`, `DOCUMENT` or `TASK` action still has
  the same gap against a document type or a task definition, and a `CHECK`
  refuses a `list_id` on one so the column cannot be reused for them without
  that decision being taken.

- **Signing out and the roles screen are driven by a browser**
  ([#358](https://github.com/sujanto-gaws/kelir/issues/358)). SRS §9 criterion 1
  is *users can log in and log out*: its login half was driven by every browser
  spec, because none of them can do anything without signing in first, and its
  **logout half by nothing**. `sign-out-and-the-roles-screen.spec.ts` reads the
  roles screen through the navigation, signs out, and then **navigates** to a
  protected route — a fresh page load, so the router's guard re-runs against
  what the browser actually kept rather than against a store a test emptied.
  That is the assertion a component test cannot make, and it is the one a token
  outliving the sign-out would fail.

- **A frontend image can say which release it is**
  (**#362**). `kelir-frontend:0.6.0`'s served bundle was byte-identical to
  `0.6.0-rc`'s — 45 files, same hash — because no build input carried the
  release, so Docker gave the new image the rc's creation timestamp and **no
  frontend image could be told from another**. The bundle now carries
  `version.json` with its version and commit, emitted by the Vite build and
  served at `/version.json` — Caddy serves a real file before the SPA fallback,
  and `/version` is proxied to the backend, so the two identities do not
  collide. `KELIR_BUILD_SHA` reaches the frontend image the way it already
  reached the backend's, and the deploy's smoke test checks both. **For a
  release process whose point is that what ships is what was verified, that now
  holds for both artefacts rather than one.**

- **The validation and calculation rule engines around the evaluator**
  (FR-RAD-006, [#338](https://github.com/sujanto-gaws/kelir/issues/338),
  **D-67**, [ADR-0035](docs/architectures/adr/0035.%20Rules%20Are%20Resolved%20Before%20a%20Form%20Is%20Published.md)).
  Kelir has evaluated JFSS rules since `v0.4.0` and has never had an engine
  around the evaluator. `rad::domain::engine` is that layer: a rule catalogue
  resolving a definition's `rules[].rule` names against the Validation Rule
  Registry and its expression operators against the Calculation Rule Registry
  on one walk of the component tree, and a dependency graph built from every
  `{"var": ...}` reference in **both** `calculate` and `conditional`, as
  JFSS S12.2 requires.
- **The dynamic list renderer** (FR-RAD-003, FR-RAD-010,
  [#340](https://github.com/sujanto-gaws/kelir/issues/340), **D-68**). The list
  definition storage API has existed since `v0.4.0` and nothing read it. A
  configured list now renders at `/lists/{listKey}`: its columns, their labels
  and order, its sort, its page size and its filters all come from the stored
  definition, and a definition declaring different columns produces a different
  table with no code change. Rows are the documents of every type that names the
  list.
- **`GET /api/v1/rad/lists/by-key/{listKey}`** — the renderer's read of a list
  definition, resolved against what can be drawn. `ACTIVE` lists only, and it
  requires `document:read` — the permission of the rows behind it — rather than
  the builder's `rad:list:read`.
- **`GET /api/v1/rad/lists/{id}/rows`** — one page of the rows a list arranges,
  applying only the filters the definition declares and reading `form_data.*`
  columns out of the stored payload server-side, so the wire carries the
  declared cells rather than whole form payloads.
- **`GET /api/v1/rad/actions?context=…`** — the configured action catalogue
  (`rad_actions`, in the schema since `v0.4.0` with no reader). An action whose
  `required_permission` the caller does not hold is not returned, rather than
  returned and disabled.

- **System tasks, and the lifecycle hook chain that gives them something to do**
  (FR-WF-005, [#339](https://github.com/sujanto-gaws/kelir/issues/339),
  **D-69**, [ADR-0036](docs/architectures/adr/0036.%20The%20Hook%20Chain%20Ships%20Its%20Before%20Half%20First.md)).
  A `SERVICE_TASK` state now writes no task row and takes its `AUTO` transition
  in the same transaction, running that transition's `guards`. Before this it
  generated a human task that waited for a person who was not coming.
- **`modules::hook`** — the before half of the Lifecycle Hook Contract: the
  handler grammar, the registration entry and its priority bands, the full
  invocation payload, `CONTINUE` / `MODIFY` / `REJECT`, the `HOOK_REJECTED`
  envelope, and an execution log in `document_hook_executions`. Three core
  handlers ship: `core:continue_always`, `core:set_form_field` and
  `core:reject_when`. A handler reference is resolved **at publish**, so an
  unknown handler is refused to the author.
- **`AUTO` transitions fire**, from a service task and from nothing else. A
  chain of automatic steps is bounded, so two service states routing into each
  other are refused rather than looping.

- **The document type builder and the menu builder** (FR-RAD-004, FR-RAD-008,
  FR-DTYPE-001..004, [#341](https://github.com/sujanto-gaws/kelir/issues/341),
  **D-70**). `/admin/document-types` creates and edits a document type, binds a
  published form revision and an active workflow to it, and sets its numbering
  rule; `/admin/menus` authors the navigation. **This is what discharges
  D-64**: `v0.6.0` was tagged with SRS §9's *administrators can configure
  document types* met by an API and by no screen, accepted on the stated basis
  that this builder was scheduled. The assertion that closes it is not that the
  screen renders — it is that a document is raised from a type configured
  through the browser in the same flow. The form, list and workflow bindings are
  chosen from what may actually be bound, and the governed master-data record is
  offered as the two values the backend implements — a third would make the type
  govern nothing, silently.
- **`RAD_MENU` audit records are readable by `rad:menu:read`.** An object type
  this crate writes and `audit::domain::readable_by` does not place withholds
  its values from everybody (**D-49**), which `audit_object_types` is there to
  catch and did.
- **`GET|POST /api/v1/rad/menus` and `GET|PUT|DELETE /api/v1/rad/menus/{id}`**
  — the navigation surface over `rad_menus`, in the schema since `v0.4.0`
  with no reader and no writer. `source` is written by the server as `CONFIG`
  and never taken from the request. Deleting an entry re-parents its children to
  their grandparent rather than cascading.
- **The sidebar renders configured entries beside the built-in ones**,
  interleaved by `sort_order` rather than appended. The built-in destinations
  stay in code, so a tenant whose menu table is empty or mis-edited still has an
  application they can navigate — including back to the screen that fixes it.
  A configured entry's `required_permission` hides the link; the screen behind
  it enforces its own.
- **A menu re-parent that would close a loop is refused**
  (`MENU_WOULD_CYCLE`), by the bounded ancestor walk
  [#191](https://github.com/sujanto-gaws/kelir/issues/191) asked for. A walk
  that reaches the depth bound refuses as `MENU_TREE_TOO_DEEP` rather than
  assuming there was no cycle above it — a ring of three is invisible to the
  `CHECK` constraint that catches a self-reference. #191's `rad_form_sections`
  half remains open.

- **The form builder** (FR-RAD-004,
  [#373](https://github.com/sujanto-gaws/kelir/issues/373)). `/admin/forms`
  authors a JFSS definition, revises it and publishes it from the browser. The
  write API has existed since `v0.4.0` and until now no screen called it. It
  authors structure and rule *selection*, not a visual expression builder:
  `calculate` and `conditional.logic` are JSON Logic in a text field, checked by
  the server's own engine and reported through the S10.3 envelope, so an author
  sees the refusal a save would get.
- **The list builder** (FR-RAD-003, FR-RAD-004,
  [#374](https://github.com/sujanto-gaws/kelir/issues/374)). `/admin/lists`
  authors a list definition and activates it. It calls the resolution the
  renderer calls, so a definition that would fail to render is shown to its
  author first — the condition on which SDD §8.2.4 accepted that a broken list
  definition stores happily.
- **[architectures/06. Building an ERP on Kelir.md](docs/architectures/06.%20Building%20an%20ERP%20on%20Kelir.md)**
  — documentation only, and **nothing in it is scheduled**
  ([#371](https://github.com/sujanto-gaws/kelir/issues/371), **D-73**). Every
  ERP reference in `docs/` until now treats ERP as an *external* system Kelir
  integrates with; this inverts that and describes the layering if the ledger
  were ours: Kelir unchanged as the transaction-capture and approval platform,
  ledger modules that never import `document`, and one posting seam between
  them. It also names the seven platform gaps an ERP would force, three of
  which — the `POST` lifecycle stage
  [architectures/01](docs/architectures/01.%20Basic%20Framework%20Concept%20and%20Architecture.md)
  §12.1 specifies and nothing implements, the general outbox, and refusing
  writes to a posted document — are gaps with or without an ERP behind them.
- **[ADR-0037](docs/architectures/adr/0037.%20ERP%20Posting%20Runs%20Inside%20the%20Document%20Transaction.md)
  — ERP posting runs inside the document's own transaction**, through
  `before_document_post`, rather than after the commit on the outbox. A balance
  is derived from committed rows, so a posting that lands after the completion
  leaves a window in which the document says complete and the trial balance
  disagrees; and a closed period, a blocked account or an exhausted budget are
  refusals, which an after-hook cannot make. The record stays **`Draft`,
  blocked by [#371](https://github.com/sujanto-gaws/kelir/issues/371)** — the
  shape is decided, the scope is not.

### Removed

- **`activity:read`, one release after the check that used it**
  (FR-ACT-005, [#301](https://github.com/sujanto-gaws/kelir/issues/301),
  **D-47**, `0041_activity_read_dropped.sql`). `v0.6.0` stopped checking the
  permission — a document's timeline reads through the document's own read and
  nothing else — and could not delete the row in the same release: the
  [release process](docs/standards/04.%20Release%20Process.md) §6 N−1 rule
  deprecates in release N and removes in N+1, and dropping the row beside the
  check would have 403'd every timeline read on the binary still serving a
  rolling deploy. The row, its `ROLE-ADMIN` grant and the `ACTIVITY_READ`
  constant are now gone, and `modules::activity` declares no permission of its
  own. **No action for a deployment**: a role that held the code holds one fewer
  grant and opens exactly what it opened before, because the code opened
  nothing. Rehearsed rather than reasoned about — the `v0.6.0` image reads a
  timeline `200` against a schema this migration has run on.

### Changed

- **ClamAV's `StreamMaxLength` is this project's choice rather than the image's**
  ([#324](https://github.com/sujanto-gaws/kelir/issues/324), **D-62**). Both
  compose files and CI now pass `CLAMD_CONF_StreamMaxLength=32M` against a
  25 MiB upload limit. **The two numbers are one relationship**: clamd must
  accept everything the backend accepted, because a stream clamd refuses is
  recorded `FAILED`, and `FAILED` is refused at download exactly as `INFECTED`
  is — so a file nobody can scan is a file nobody can retrieve. It was
  configured nowhere, resting on the image's effective default, while clamd's
  own sample config documents `StreamMaxLength 25M` — *exactly* the upload
  limit, at which every maximum-size upload would fail. **Nothing was broken**:
  the pinned image's default was measured well above 25 MiB before the change.
  What was missing was this project having chosen. Raising
  `KELIR_STORAGE_MAX_UPLOAD_BYTES` now means raising this with it.

- **An audit object type added without a permission no longer compiles**
  (FR-AUD-004, [#323](https://github.com/sujanto-gaws/kelir/issues/323),
  **D-49**, **D-61**). `AuditEntry.object_type` was a `&str` and the
  object-type-to-permission map ended in a wildcard, so a module could write a
  type nobody had placed: it compiled, it wrote, and every one of its rows
  withheld its recorded values from everybody — including from a caller holding
  every permission the object has. That is how `EXTERNAL_REFERENCE` went
  unnoticed between two items a day apart, and the source-walk test that stood
  in for the close could not see a write it did not recognise. **The vocabulary
  is now `audit::domain::ObjectType`** — nineteen variants, an exhaustive
  `match` with no wildcard — across seventy construction sites in eleven
  modules. **A twentieth variant went with the wildcard**: `WORKFLOW_INSTANCE`
  had an arm, a constant and no writer — `PARTY_ROLE`'s shape a second time,
  and the enumerating test could not see it because the unused constant was one
  of the three write shapes it counted. `workflow:instance:read` is untouched
  and still opens `GET /workflow/instances/{id}`.
  **Nothing changes on the wire or in the column**: `ObjectType::as_db` returns
  the same text every row already holds, which is what the hash chain was taken
  over, so no stored row's verification changes. The withholding remains for
  what it was always for — a row written by a later release or by a plugin,
  which `ObjectType::from_db` still declines to place.

- **Five merged ADRs read `Adopted`, which is what they should have read since
  2026-09-02** ([#346](https://github.com/sujanto-gaws/kelir/issues/346)).
  ADR-0029 through 0032 and ADR-0034 decide comment threading, comment
  tombstones, external references, soft-deleted attachment objects and
  single-attempt notification delivery — all five shipped in `v0.6.0` while the
  index told a reader they were under review. ADR-0033 was `Adopted` in the
  record and `Draft` in the index, which is the same drift from the other side.
  Each carries its own merge date rather than the date of the sweep.
- **A record that stays `Draft` past its merge says what is holding it**
  (`**Blocked by:** #NNN`, [standards/06](docs/standards/06.%20Architecture%20Decision%20Records.md)
  §5.1, new). Adoption follows the merge and does not wait on a second reader;
  the five above each invented that condition for themselves, which is stricter
  than the standard asks and is what left them contradicting the index for five
  sprints.
- **`adr_records_are_current.rs` refuses the recurrence.** The status
  vocabulary, the index agreeing with the record, an `Adopted` record carrying
  its decision date, and a `Draft` naming its blocker — the shape
  `deployment_images_are_pinned.rs` has for image tags (**D-62**), because a
  rule that fired once in seven merges is not a rule.

- **Four of the six JWSS task types are refused at publish**, naming
  themselves. `USER_TASK`, `REVIEW_TASK` and `DATA_ENTRY_TASK` would create the
  same row `APPROVAL_TASK` does; `SIGNATURE_TASK` would record an approval as a
  signature that never happened. `taskType` was an unconstrained string on the
  graph and the task row, defaulted to `APPROVAL_TASK` and read by nothing.
- **The document list can be ordered.** `list_documents` ordered
  `created_at DESC` with no way to ask for anything else. It now takes a sort
  from an allow-list of nine columns, bound as a parameter into a static
  `ORDER BY` so no identifier from a request reaches the SQL. The default is
  unchanged — newest first — and `GET /documents` still has no sort parameter,
  because that screen offers no such control.
- **Calculated fields evaluate in dependency order rather than in the order
  they are declared** (JFSS §9.2). A chain declared backwards used to settle by
  repeating a definition-order pass until the payload stopped moving; it now
  settles in one pass. A repeater's rows are their own scope, and a grand total
  that reads the repeater runs after them.
- **A form definition's rules are resolved when it is written *and* when it is
  published.** `publish_form` re-runs `validate_definition` against the stored
  definition before flipping the status, because publishing is a one-way door —
  documents pin the revision — and a draft written by an earlier build keeps
  whatever it was stored with. Workflow definitions have been checked at both
  moments since `v0.5.0`; forms now match.
- **A rule name outside the Validation Rule Registry is refused at the
  definition, not only at the submission.** It was already a refusal
  (`RULE_NOT_REGISTERED`, **D-28**), but against the person filling in the form,
  who cannot edit a definition. The same code now refuses the author.
- **A cyclic definition is refused with every field on the loop named.**
  `CALCULATION_CYCLE` replaces `CALCULATION_DID_NOT_SETTLE`, which described a
  bound on a loop that no longer exists and named no field. The submission path
  keeps the refusal as its second line — a form published before this gate
  existed answers 422 naming the fields, never a 500.

### Fixed

- **A one-shot container's failure now fails the deployment**
  ([#359](https://github.com/sujanto-gaws/kelir/issues/359)). `minio-init`
  creates the attachment bucket and has ended by checking what it was for since
  [#305](https://github.com/sujanto-gaws/kelir/pull/305) — and **nothing
  observed that postcondition**. The development compose declared
  `depends_on: [minio-init]`, the short form, which waits for a container to
  *start* rather than to succeed; the staging compose did not depend on it at
  all. So a stack whose bucket step failed still came up, still answered
  `/health/ready`, and still failed at the first upload. Both files now use
  `condition: service_completed_successfully`, and the other dependencies say
  `service_started` explicitly so the difference is on the page. **No action for
  a deployment**: a stack whose bucket step works is unchanged, and one whose
  bucket step fails now stops instead of lying.

- **The comment tail gets the mutation record every other Sprint 13 item got**
  ([#360](https://github.com/sujanto-gaws/kelir/issues/360)).
  `document_comments.rs` carries a `# Seen to fail` table: **six mutations over
  [#253](https://github.com/sujanto-gaws/kelir/issues/253)'s own predicates, all
  six red** — **D-50**'s depth rule, `find_parent`'s document scope, the
  authorship gate on edit and delete, both halves of **D-51**'s tombstone, and
  the guard that stops a deleted comment being edited. The one note the file
  already carried belongs to [#249](https://github.com/sujanto-gaws/kelir/issues/249)
  and is now attributed, which is why the tail read as covered. No behaviour
  changes; this is evidence that did not exist.

- **A deployment whose stack did not come up no longer exits 0**
  ([#361](https://github.com/sujanto-gaws/kelir/issues/361)). `deploy.sh` now
  asks the compose project about its own containers after `up`, and fails
  naming any service that is not running — or any one-shot that exited
  non-zero. **What this closes is the smoke test's blind spot**:
  `KELIR_PUBLIC_URL` is an address rather than a container, so a previous
  deployment of the same version still listening on that port satisfies
  `/health/ready`, the version and the environment checks. `v0.6.0`'s release
  was run on a host where another container held the published port.

- **An approval whose record moved on is refused by name, not by 500**
  (FR-MDM-010, [#322](https://github.com/sujanto-gaws/kelir/issues/322),
  [ADR-0033](docs/architectures/adr/0033.%20A%20Governed%20Record%20Parks%20at%20Pending%20Approval.md)).
  A master-data change settles against a record parked at `PENDING_APPROVAL`;
  if the record is not there when the decision arrives, `settle` answered
  `AppError::Internal` and the approver saw `INTERNAL_ERROR` — true, and
  useless to the person holding the task. **D-60** closed the route the product
  had into that state and did not close the class, which an out-of-band write,
  a later release or a plugin can still reach. **The approval is now a 409
  naming the state the record is in and what to do next; the rejection
  completes**, recording the attempt as `REFUSED` and leaving the record where
  it was moved to. The asymmetry is what keeps the task closable — a decision
  that refused both ways would leave an approver holding a task nothing can
  close, which is what the 500 produced.
## [0.6.0] — 2026-09-03

Phase 6 closes: **a document carries the things people put on it.** A file is
attached to a document, scanned before anyone can open it, and downloaded once
it clears; a conversation is held on the record, answered and corrected; an
activity timeline shows both; notifications leave the building; and the audit
trail is searchable.

**This is the MVP.** **D-1** has placed it at `v0.6.0` since 2026-08-11, and
`v0.5.0`'s notes said as plainly that it was not. SRS §9 is met in full —
fifteen criteria verified one at a time against a running deployment built from
release images, rather than against this project's own coverage table, and
recorded in [MVP Verification](projects/verifications/14.%20MVP%20Verification.md).

**Fourteen of the fifteen rest on evidence produced by executing them. The
fifteenth is accepted on a stated basis rather than ticked:** criterion 4,
*administrators can configure document types*, is served by the API and by no
screen. Document types are configured through `/api/v1/document-types`; the
document type and menu builders are scheduled for Phase 7 (FR-RAD-004,
FR-RAD-008). **D-64** records the decision and what it obliges.

### Added

- **A notification can leave the building** (FR-NTF-004, FR-NTF-005,
  [#257](https://github.com/sujanto-gaws/kelir/issues/257)). A notification written
  by an approval, an assignment or a decision is now delivered by email as
  well as to the notification centre, on whichever channels its tenant has
  turned on.

  **The channel is data, not a branch.** There is no `match notification_type`
  in the sender: it reads `notification_channels`, and a tenant with an enabled
  row and a template gets an email while one without either does not. A channel
  this build has no sender for — `SMS`, a plugin's — is recorded as a failed
  attempt rather than skipped, so an unbuilt channel is distinguishable from a
  working one. `0039_notification_email.sql` seeds the `EMAIL` channel and two
  templates for the system tenant and **adds no DDL**: all four tables have
  been in `0034_notification.sql` since item 2, which said this issue would
  write three of them.

  **The row is the queue.** `notify` still writes the notification inside the
  transaction of the thing it announces; a worker delivers it after that
  transaction commits. An SMTP call inside that transaction would hold a
  database lock open across somebody else's network, which is **D-35**'s shape,
  and would let a mail-server timeout roll back the approval that triggered it.

  **A delivery is attempted once**, and its outcome — either way, with the
  error text — is written to `notification_logs`, a table nothing had ever
  written a row into. Nothing retries: a poll loop that retried every `FAILED`
  row would send a relay refusing one message a copy of it every few seconds,
  and a correct retry needs a backoff, a cap and a terminal state. **What that
  costs is stated rather than discovered** — a relay down for five minutes
  loses those five minutes of email permanently — in **D-56** and
  [ADR-0034](docs/architectures/adr/0034.%20One%20Delivery%20Attempt,%20Recorded%20Rather%20Than%20Retried.md).

  **A failure never costs the notification.** `notifications.status` is the
  state of the delivery, not of the notification: a failed send leaves the
  title, the body and `read_at` exactly as they were, and the centre still
  shows it unread. A template that names a placeholder the sender cannot
  resolve sends the notification's own title and body — silence is the failure
  this epic exists to end, and an email nobody receives because somebody
  mistyped `{{dueDate}}` in a configuration table is that failure wearing a
  different hat.

  `KELIR_NOTIFICATION_POLL_SECONDS` (default `5`) is how often the sender
  looks.

- **The inbox answers a fourth question: what you have decided** (FR-TASK-009,
  FR-SRH-003, [#256](https://github.com/sujanto-gaws/kelir/issues/256)).
  `GET /tasks?scope=completed` lists the tasks that have been through your
  hands, and each row carries **what was decided and the reason given with
  it** — FR-TASK-006's record, taken with the approval in Sprint 11 and
  readable until now only on the document's own history.

  **A fourth point on one axis, not a second endpoint.** `overdue ⊂ open ⊂ all`
  and `completed ⊂ all`, with the two subsets disjoint: a task that is late is
  still open, because a finished one is not late, it is done. A second
  collection over `workflow_tasks` would have been a second implementation of
  the visibility rule, and the two would drift — which is the failure the file
  those statements live in was already carrying (see *Fixed*).

  **Search narrows whichever list is showing** — the task's own name, the
  document's title and its number — through the same statement, so the search
  runs inside the visibility rule rather than over the rows it returned. A `%`
  or `_` typed by a person is a character: `50%` searches for a percent sign,
  not for everything.

  The screen gains one option on the control it already had and a search box
  beside it; a decided row shows the decision where a waiting row shows its
  status.

### Changed

- **`POST /master-data/{entity}/{id}/transition` answers 409 for
  `PENDING_APPROVAL`**, where it answered 422
  ([#255](https://github.com/sujanto-gaws/kelir/issues/255)). It used to be an
  illegal transition because nothing could approve anything; it is now a legal
  move that the **surface** refuses, because parking is a process's move and a
  record parked by hand would await an approval nobody can give. The same 409
  refuses transitioning a record *out* of `PENDING_APPROVAL`, which would
  strand the change document pointing at it.

- **A file can be filed, removed, or replaced by a link to where it really
  lives** (FR-ATT-006, FR-ATT-009, FR-ATT-010,
  [#254](https://github.com/sujanto-gaws/kelir/issues/254), decisions **D-52**
  and **D-53**, recorded as
  [ADR-0031](docs/architectures/adr/0031.%20An%20External%20Reference%20Is%20Not%20an%20Attachment%20Row.md)
  and [ADR-0032](docs/architectures/adr/0032.%20A%20Soft-Deleted%20Attachment%20Keeps%20Its%20Object.md)).
  `0037_attachment_tail.sql` seeds four categories, adds
  `document_external_references`, and adds `attachment:delete` and
  `attachment:reference`.

  **Categories have rows in them for the first time.** `QUOTATION`,
  `CONTRACT`, `APPROVAL` and `EVIDENCE`, seeded for the system tenant, and an
  attachment or a link can carry one. Filing is optional: a file nobody has
  categorized is a normal state, not a refused upload.

  **Deleting is soft and keeps the stored object** (D-52). The row leaves every
  list and the download refuses it — through the predicate in the statement that
  serves the bytes, not a check beside it — and `storage_reference`, the file
  name and the checksum stay, so the delete is recoverable and the audit trail's
  hash still describes something that exists. **When bytes actually leave a
  deployment is a retention question**, `attachments.retention_policy_id` is
  where it will be answered, and nothing writes it yet: storage grows and
  nothing shrinks it. The screen says *the stored copy is kept* before somebody
  confirms, because *delete* means something narrower here than it sounds.

  **An external reference is its own table, never an attachment row with a URL
  in it** (D-53). It has no size, no checksum, no MIME type and **no scan
  status**, so a link is visibly not a file and can never read `CLEAN` — held by
  the shape rather than by a convention. The alternative would have had to store
  sentinel values that say something false, or make the file columns nullable,
  which breaks the previous release's list at run time. **`url` is `http` or
  `https` and nothing else**: the string is rendered as a link, and
  `javascript:` in an `href` is somebody else's script in this product's page.

  **`attachment:reference` is a new permission**, separate from
  `attachment:create`, because recording a link grants something different: no
  bytes enter the product, nothing is scanned, and the risk is what somebody
  else clicks. Deleting is `attachment:delete`, and both writes ask authorship
  as well: no code in this release lets one account remove another's upload.

- **A conversation can be answered, corrected and taken back** (FR-CMT-002,
  FR-CMT-003, FR-CMT-004, [#253](https://github.com/sujanto-gaws/kelir/issues/253),
  decisions **D-50** and **D-51**, recorded as
  [ADR-0029](docs/architectures/adr/0029.%20A%20Comment%20Thread%20Is%20One%20Level%20Deep.md)
  and [ADR-0030](docs/architectures/adr/0030.%20A%20Deleted%20Comment%20Leaves%20a%20Tombstone.md)).
  Replies, editing and deleting on a
  document's comments, on the API and on the screen that renders them.
  `0036_comment_thread.sql` adds `comments.edited_at`, the self-parent
  constraint, and two permissions: `comment:update` and `comment:delete`.

  **Threading is one level** (D-50). A reply is a `POST` to the same collection
  carrying `parentCommentId`; a reply to a reply is refused with a 422 naming
  the field. `comments.parent_comment_id` would have carried any depth, which is
  exactly why the depth is now decided rather than left to fall out of a
  nullable column — and one level is what a conversation people read while
  deciding whether to approve something can afford.

  **Editing and deleting are the author's, and a permission is not enough.**
  `comment:update` and `comment:delete` say whether an account edits or deletes
  comments at all; `comments.created_by` says whose. There is deliberately no
  moderator permission — a code nothing checks is the `delegations` situation
  **D-13** spent two decisions undoing.

  **An edit is visible as an edit.** `editedAt` is stamped when the body
  changes and by nothing else — not `updatedAt`, which moves for any write to
  the row, the delete included — because a comment whose text changed with
  nothing saying so is a conversation somebody can rewrite after the fact. The
  previous text is **not kept**: what survives an edit is that it happened,
  when, and who did it.

  **Deleting is soft, and it does not take the replies** (D-51). A deleted
  comment that has been answered stays in the conversation as a tombstone —
  author, time, no body — so the answers under it still have something to
  answer; one nobody replied to leaves the list entirely. The row keeps its
  text, withheld at the read boundary, which is **D-45**'s shape applied to a
  second table.

  **All three land on the document's timeline in their own transaction** —
  `Comment.Replied`, `Comment.Edited`, `Comment.Deleted` — and none of them
  carries the body, its length, or the words an edit replaced. The timeline says
  what happened to the document and links to the comment; what it says is behind
  `comment:read`.

  **Still not the decision comment**, and the screen now says so to the person:
  a comment is a conversation its author can edit, and the reason an approver
  gives with a decision is recorded with that decision and cannot be changed.

- **The audit trail is searchable** (FR-AUD-004,
  [#252](https://github.com/sujanto-gaws/kelir/issues/252), decision **D-49**).
  `GET /api/v1/audit`, behind a new `audit:read`, filtered by actor, object
  type, object id, event type and date range, paginated and totally ordered.
  The trail itself is old — it has been written since Sprint 3, which is what
  **D-44** found; what was missing was the ability to ask.

  **A row's recorded values need the object's own read permission**, which is
  **D-12** generalized from one module to nineteen. That decision found a
  party's field values reachable through its change history by a caller refused
  `GET /parties/{id}`; a search crosses every module at once, so the split is by
  what a row is made of: *somebody updated party X at 09:05* is the trail, and
  `{"statusId": "SUSPENDED"}` is the party. **The row is withheld, never
  hidden** — a search that dropped rows would teach an auditor the trail is
  shorter than it is — and `valuesWithheld` says which happened, so an empty
  payload is never ambiguous. An object type the build cannot place withholds.

  **`master-data:audit:read` is unchanged and still opens
  `GET /parties/{id}/audit`.** Two surfaces, two questions, two permissions —
  which is the test D-47 applied to `activity:read` and found it failing.

  **The search does not verify the hash chain**, and says so. Reading the trail
  and proving it unbroken are different questions, and a search implying the
  second would claim something it has not checked.

- **The product tells people things** (FR-NTF-001, FR-NTF-002, FR-NTF-003,
  [#251](https://github.com/sujanto-gaws/kelir/issues/251), decision **D-48**).
  `0034_notification.sql`, an in-app notification centre at
  `/notifications` with an unread badge in the shell, and two triggers: **a
  task reaching somebody tells them**, and **a decision on somebody's document
  tells whoever raised it**.

  **Written in the transaction of the thing it announces.** A notification that
  outlives a rolled-back approval is a lie somebody acts on; one lost when the
  approval commits is a person who never heard, and nothing anywhere records
  that they did not. `notify` takes the caller's transaction and returns its
  error — `activity::record`'s shape, and deliberately not `audit`'s tolerated
  failure.

  **Delegation is honoured because the notification follows the task**, not the
  definition: a window that redirected the task redirects the notification with
  it, and the trigger is handed the task's own holder so re-resolving is not
  something a future author can do by accident.

  **A role task tells every current holder** (D-48). The inbox offers it to all
  of them, so notifying one would be a lottery and notifying none would leave
  this product's commonest approval shape silent. Those rows go stale when
  somebody claims — they are a record of what reached you, and My Tasks is the
  live view, which the centre says on the screen.

  **Marking read is idempotent**, and a second call does not move the
  timestamp. **Nothing notifies about lateness** (FR-NTF-006/007 are `Could`
  and unscheduled, and depend on FR-WF-010, which is too), **nothing sends
  email** (FR-NTF-004 is [#257](https://github.com/sujanto-gaws/kelir/issues/257),
  and this migration creates its three tables unwritten), and there are **no
  preferences** (FR-NTF-005, unscheduled) — every account with the permission
  gets everything addressed to it.

- **A document has an activity timeline, on a screen** (FR-ACT-005,
  [#250](https://github.com/sujanto-gaws/kelir/issues/250), decision **D-47**).
  **SRS §9 criterion 12.** Sprint 12 wrote the events and nothing read them —
  the right order, because a timeline with four sources and no screen is still
  worth having and a screen over one source is not. The workspace gains an
  **Activity** tab: one list, newest first, paged, showing the document
  lifecycle, the workflow, attachments and comments together.

  **All four sources or none.** A timeline showing three of four is worse than
  one showing none, because a reader cannot tell an empty category from a
  missing one — so every entry carries the source it came from, and the panel is
  the place that difference is visible.

  **The actor is rendered as recorded**, never joined to a current name, so the
  timeline still reads correctly after somebody is renamed or removed. And the
  panel says plainly that it is **not the audit trail**, and that the History
  tab beside it is a third thing again — this document's status changes. Those
  three records have been distinguished in prose since #247; this is the first
  screen where a person could otherwise merge them.

- **A file can be attached to a document** (FR-ATT-001, FR-ATT-003,
  [#244](https://github.com/sujanto-gaws/kelir/issues/244)). `POST
  /api/v1/documents/{id}/attachments` takes a `multipart/form-data` body with a
  `file` part and an optional `description`, stores the bytes in object storage
  and records the metadata. **MinIO has been in the compose stack since Sprint 0
  and used by nothing; this is the first byte in it.**
- **A document's attachments can be listed and downloaded** (FR-ATT-002,
  [#245](https://github.com/sujanto-gaws/kelir/issues/245)). `GET
  /api/v1/documents/{id}/attachments` lists them newest first with their scan
  status, and `GET .../attachments/{attachment_id}` serves the bytes. **Both
  resolve through the document's own read permission**, and the download's
  statement is scoped by document as well as by id, so an attachment hanging on
  a document the caller cannot read is *not found* rather than found and
  refused — the answer is the same whether or not it exists.
- **Attachments are scanned, and only a cleared file is served** (FR-ATT-001,
  FR-ATT-002, [#246](https://github.com/sujanto-gaws/kelir/issues/246)). An
  upload returns immediately with `virus_scan_status = PENDING`; a background
  worker streams the bytes to ClamAV over INSTREAM and records what it says. The
  `clamav` service the system design reserved on 2026-08-11 is now in the
  compose stack, **sized rather than guessed**: ~1 GB resident, 25 MiB in
  ~169 ms, and no gain from concurrency.
- **Attachments and comments reach the timeline** (FR-ACT-002, FR-ACT-003,
  FR-ATT-008, FR-CMT-007, [#248](https://github.com/sujanto-gaws/kelir/issues/248)).
  Attaching, downloading and commenting each write an event carrying the id of
  what it describes, so a timeline can offer the file or the comment rather than
  only mention that one exists. **A download that cannot be recorded is
  refused**: if this product cannot note that somebody took a copy of a file, it
  does not hand over the copy.
- **A document has a timeline** (FR-ACT-001, FR-ACT-004,
  [#247](https://github.com/sujanto-gaws/kelir/issues/247)). `GET
  /api/v1/documents/{id}/activity` returns what happened to a document, newest
  first, behind that document's own read permission. Creating, submitting and
  transitioning a document write an event, and so do deciding and delegating a
  task. **The actor's name is denormalized at event time**, so a rename does not
  rewrite the past.
- **A document carries a conversation** (FR-CMT-001,
  [#249](https://github.com/sujanto-gaws/kelir/issues/249)). `POST` and `GET
  /api/v1/documents/{id}/comments` add a comment and read a document's comments,
  oldest first — a conversation is read in the order it was said, which is the
  opposite of every other list in this product. **This is not the decision
  comment**: FR-TASK-006 shipped in Sprint 11 as three columns written with the
  decision and immutable because it is, and `modules::comment`'s documentation
  states the difference before the first row is written.
- **`MultipartBody`**, a fourth request extractor, so a body that is not
  `multipart/form-data` is refused **inside the error envelope** rather than with
  axum's own 400 and a null body. `crate::extract`'s header had claimed three
  extractors were enough for that property; the first route to take a file is
  what made the claim false.

- **The activity timeline no longer asks for `activity:read`** (#250 AC2,
  decision **D-47**). It reads through the document's own read permission and
  nothing else, which is what `modules::activity`'s four-record table,
  `0033_activity.sql`'s own `COMMENT ON TABLE` and the [Database
  Schema](docs/design/02.%20Database%20Schema.md) §10 had all said from the
  start.

  **D-45 is what made that safe rather than merely consistent.** While an entry
  carried an attachment's file name, `activity:read` was the only thing between
  a document's reader and another module's data — accidentally, and badly, since
  one grant opened all three. Once `details` says only what happened to the
  document, the second permission guarded nothing the first does not, and all it
  could still do was refuse the person who raised the document a view of their
  own document's history.

  **The permission row is still seeded and is now checked by nothing.** It
  cannot be dropped in the release that stops using it — [release
  process](docs/standards/04.%20Release%20Process.md) §7's N−1 rule is
  *deprecate in release N, remove in N+1*, and the previous release still calls
  `require("activity:read")`. [#301](https://github.com/sujanto-gaws/kelir/issues/301)
  removes it after `v0.6.0`. **No grant needs changing**: an account that holds
  the permission is unaffected, and one that does not can now read timelines it
  could already read the documents of.

### Fixed

- **A file stops saying `Checking` after it has been cleared** (FR-ATT-002,
  **D-63**, [#326](https://github.com/sujanto-gaws/kelir/issues/326)). The
  attachments tab read its list once and never again, so a file uploaded
  through the screen showed `Checking` until the person reloaded the page —
  while the worker had already cleared it and both the row and the API read
  `CLEAN`.

  **It was worse than a stale badge.** The explanation beside it promises the
  file *will be available to download shortly*, and the whole reason this screen
  renders three refusals rather than one spinner is that `PENDING` resolves and
  the other two do not. One that never visibly resolves is indistinguishable
  from a permanent refusal.

  The screen now re-asks every three seconds while a scan is outstanding and
  stops when none is — under the worker's own five-second sweep, so it is never
  a whole cycle behind. It stops after forty polls, because a scanner that
  cannot be reached leaves a row `PENDING` for ever; the badge then still reads
  `Checking`, which is still true.

  **Found by the browser flow on its first run**, which is what that flow is
  for.

- **The release stack pins its infrastructure, not only its language runtimes**
  (**D-62**). `minio/minio`, `minio/mc`, `clamav/clamav` and `axllent/mailpit`
  were `:latest` in the development compose, in **the staging compose a release
  is deployed from**, and in two places in `ci.yml`, while PostgreSQL, Rust and
  Node had carried versions since Sprint 0. Two deployments of one Kelir tag
  could run different object storage and a different scanner.

  Each is now pinned to **what `latest` resolved to on 2026-09-03**, checked by
  digest first, so this froze the stack rather than moving it:
  `minio/minio:RELEASE.2025-09-07T16-13-09Z`,
  `minio/mc:RELEASE.2025-08-13T08-35-41Z`, `clamav/clamav:1.5`,
  `axllent/mailpit:v1.31`. MinIO and `mc` publish no version line, so they take
  a dated release; ClamAV and Mailpit take a patch line, the granularity
  `postgres:16` already uses.

  **A test holds it, which is the part worth more than the tags.**
  `deployment_images_are_pinned.rs` fails the build when a floating tag or an
  untagged `image:` appears anywhere in `deploy/` or `.github/workflows/`.

  **And ClamAV's `StreamMaxLength` reasoning now rests on something that does
  not move.** The compose files deliberately configure it nowhere, because the
  image's effective default is 100 MiB against a 25 MiB upload limit — while
  clamd's own sample config documents 25M, at which every maximum-size upload
  is refused, recorded `FAILED` and permanently undownloadable. That was a
  decision resting on somebody else's default in an image fetched fresh on
  every deployment. A version bump now re-checks it.

  Found by the [Sprint 13 independent pass](projects/verifications/13.%20Sprint%2013%20Independent%20Pass.md),
  finding 3.

- **The audit search no longer withholds every external reference's values from
  everybody** (FR-AUD-004, **D-61**). `audit::domain::readable_by` maps an
  object type to the permission its recorded values need; item 3 wrote its
  nineteen arms on 2026-09-01, item 5 added the `EXTERNAL_REFERENCE` object
  type on 2026-09-02, and the map did not grow — so a caller holding
  `audit:read`, `attachment:read` and `attachment:reference` saw
  `valuesWithheld` on every one of those rows, with **no permission that would
  have opened them**. It failed closed, which is why nothing broke and nothing
  said so.

  `EXTERNAL_REFERENCE` now maps to `attachment:read`, which is what
  `list_references` requires.

  **The guard is the part worth more than the arm.** The test that should have
  caught this **listed** its nineteen subjects, and its own doc comment said the
  list came from a `grep` — run once, on the day before the type was added. It
  is replaced by `tests/audit_object_types.rs`, which runs the grep: it walks
  the crate's source for the three shapes an object type takes, asserts every
  written type can be placed **and** that every arm answers for a type something
  writes, and carries a count guard so a walk that stops looking fails rather
  than passes. That is [sprint plan](projects/planning/01.%20Sprint%20Plan.md)
  verification rule 6, and the shape `router.rs` already used one module over.

  **`PARTY_ROLE`'s arm is retired.** Nothing writes it — a party gaining a role
  is audited as `PARTY`, because `object_id` is the party — and an arm nothing
  can reach is the same ageing list. Its reasoning stays as a comment where the
  arm was.

  Found by the [Sprint 13 independent pass](projects/verifications/13.%20Sprint%2013%20Independent%20Pass.md),
  finding 2.

- **A master-data record awaiting approval can no longer be deleted, and its
  approval can no longer be stranded** (FR-MDM-010, **D-60**). `update_party`
  and `update_facility` have refused a record parked at `PENDING_APPROVAL`
  since [#255](https://github.com/sujanto-gaws/kelir/issues/255); the two
  **delete** paths did not, and the cost was not a lost edit.

  **The delete answered 204 and the approval then failed for ever.** `settle`'s
  `move_record_status_in` carries `deleted_at IS NULL` and runs on the reject
  branch as well as the approve one, so once the record was gone **both
  `APPROVE` and `REJECT` answered 500**, the instance stayed `RUNNING` and the
  task `ASSIGNED` — a process nobody, including an administrator, could move.
  That is [#278](https://github.com/sujanto-gaws/kelir/issues/278) one module
  over: *a discard cannot strand a live approval*, restated about a record
  rather than a document.

  **Under the lock rather than beside it.** The guard reads the record's status
  through `lock_record_status`, the same `FOR UPDATE` read `governance::raise`
  takes before it parks a record, so a delete and a submit arriving together
  serialise instead of racing. An unlocked read would have closed the case and
  kept the race, which is the distinction #278's own fix drew.

  The refusal's wording moves from *cannot be edited* to *cannot be changed*,
  because it now answers a delete as well as an update.

  Found by the [Sprint 13 independent pass](projects/verifications/13.%20Sprint%2013%20Independent%20Pass.md),
  finding 1 — the first independent pass this project has run over a whole
  sprint, and it found in item 6's code the class of defect the same sprint had
  paid to fix in item 0.

- **A test that gets an unexplained 500 now prints why**
  ([#274](https://github.com/sujanto-gaws/kelir/issues/274)). The integration harness
  installs a `tracing` subscriber at `error` and above, routed through
  libtest's per-test capture, so `error.rs`'s existing
  `request failed with an internal error` line — which carries the `sqlx`
  error behind every `INTERNAL_ERROR` — lands under the test that failed. **No
  test binary had ever installed one**, so that line was written to nothing,
  and #274's first acceptance criterion could not be satisfied by rerunning.
  A passing run prints nothing; `KELIR_TEST_LOG` widens the filter. **D-59.**

- **Eleven environment variables the configuration reference did not list**
  ([#316](https://github.com/sujanto-gaws/kelir/issues/316)). `KELIR_CLAMAV_*` and
  `KELIR_STORAGE_*` had been missing since Sprint 12 and
  `KELIR_TRUSTED_PROXY_HOPS` since Sprint 2, and **every one of those defaults
  is the development compose stack's** — so a deployment that followed
  [Installation and Deployment](docs/operations/01.%20Installation%20and%20Deployment.md)
  §7 to the letter pointed object storage at `localhost:9000` and the virus
  scanner at a host named `clamav`, started, reported healthy, and failed at
  the first upload. Each row now says what the default is *for*, and names the
  compose stack where that is what the default is.

  `KELIR_STORAGE_DRIVER`'s row no longer says "Used from Phase 6"; Phase 6 is
  now. `KELIR_BUILD_SHA`, which `build.rs` reads at compile time, has a row of
  its own in a new §7.3.

  **A test holds it, which is the part worth more than the rows.**
  `configuration_reference.rs` fails when a `KELIR_*` name appears in the
  crate's source with no row in §7.1 or §7.3, and again when §7.1 keeps a row
  for something the binary stopped reading. The gap was found by diffing the
  two sides by hand while adding a twelfth variable — a finding that arrived
  by luck, and this is that diff run on every build.

  The SDD's §13.3 copy of the same list — nine of twenty-nine variables, last
  touched in Phase 2 — is gone, and points at §7 instead. Two lists of one
  thing is how the first one drifted.

  **One thing this did not fix**, named in the row that documents it:
  `KELIR_STORAGE_SECRET_KEY` defaults to `minioadmin` and the
  placeholder-secret guard covers `KELIR_JWT_SECRET` and
  `KELIR_BOOTSTRAP_ADMIN_PASSWORD` and nothing else, so the binary does not
  refuse it in staging or production. The staging compose file does.
  [#317](https://github.com/sujanto-gaws/kelir/issues/317).

- **The inbox's count, its page and its detail gate agree about which rows
  exist** ([#279](https://github.com/sujanto-gaws/kelir/issues/279)). The page
  joined `documents` and the count did not, so a task whose document had been
  soft-deleted was **counted and not listed** — an inbox that said 23 and ended
  at 19, which the comment above the count forbids in as many words. The detail
  gate had the same gap in the other direction: it answered *visible* for a task
  the read behind it then answered 404 for.

  All three carry the join now. And the drift is harder to reintroduce than it
  was: #256's search reads the document's own columns in the count as well as in
  the page, so removing that join stops the crate compiling rather than
  quietly changing a number.

- **A master-data change can be routed through an approval** (FR-MDM-010,
  [#255](https://github.com/sujanto-gaws/kelir/issues/255), decision **D-55**,
  recorded as
  [ADR-0033](docs/architectures/adr/0033.%20A%20Governed%20Record%20Parks%20at%20Pending%20Approval.md)).
  A document type that sets `targetEntityType` and binds a workflow makes
  changes to that entity go through approval; `0038_master_data_governance.sql`
  adds `mdm_change_requests`, and **no `ALTER` to anything** — the
  configuration column has been on `document_types` since Sprint 4, waiting.

  **The record parks at `PENDING_APPROVAL` while the change is decided.** That
  value has been in the schema since `0008` and reachable by nothing;
  `record_status`'s own documentation reserved it for this item and named the
  line that would change when the workflow landed. Submitting the change parks
  the record in the submit's transaction, and **a direct edit is refused while
  it is parked** — under the permission that already governs that write, with
  no new permission and no cross-module query.

  **Approving applies the change in the transaction that closes the process**,
  and moves the record to `ACTIVE`. **Refusing writes nothing and puts the
  record back where it was** — not to `DRAFT`: an active supplier whose change
  is rejected is still an active supplier, which is what the change request row
  remembers. Every attempt, refused ones included, is on the record's own
  history at `GET /master-data/parties/{id}/change-requests`.

  **Nothing in the workflow engine learns about master data.** The chain is
  engine → document → master data: the engine projects a status onto a document
  as it does for every document, and the document module asks master data to
  settle whatever change it carried. `grep -rn "modules::master_data"
  kelir-backend/src/modules/workflow/` returns nothing.

  **A governed change carries the record's own scalar fields.** The
  sub-aggregates — contacts, identifications, relationships, a facility's
  address — are written by multi-statement service logic this process does not
  reproduce inside a workflow's closing transaction, and a change naming one is
  **refused when it is raised**, with the field named, rather than approved and
  half-applied.

- **A task handed back to the person who delegated it is no longer decided
  "on their own behalf"** (FR-WF-009, FR-TASK-008,
  [#280](https://github.com/sujanto-gaws/kelir/issues/280)). Ani hands her task
  to Budi and Budi hands it back: the self-delegation check compares Budi with
  Ani and passes, and `COALESCE` kept Ani in `delegated_from_user_id` — so the
  task said Ani held it on **Ani's** behalf, and her approval's history row
  carried her in both columns. The Workflow tab rendered it as *"ani … on ani's
  behalf"*.

  It is the row `0028_delegation.sql` made the column nullable to prevent:
  *acting for themselves* and *acting for somebody who happens to be them* have
  to stay different rows. **The hand-off now clears the column when it would
  name the incoming assignee**, rather than the decision suppressing a second
  party it was handed — because the task's own row is what the `allowedBy`
  check reads and what the inbox renders, and correcting only the history would
  leave the row untrue. Handing on again after a hand-back names the delegator
  again.

  **No authorization changed.** `assignment::permits` checked the duplicated
  candidate twice and widened nothing; what was wrong was the record.

- **A form whose calculation engine fails to load now says so**
  (FR-RAD-008, [#273](https://github.com/sujanto-gaws/kelir/issues/273),
  decision **D-54**). The load was fired and its rejection went nowhere — an
  unhandled promise rejection, no engine, and a form that computed nothing and
  said nothing. *Still coming* and *never coming* were the same screen: totals
  blank or stale, conditional sections all showing, in silence.

  The rejection is caught, and a form whose engine failed carries **one
  form-level banner** naming what the person can see — totals not updating,
  sections not hiding — and what to do: **the submission is still correct**,
  because the server recomputes every calculated field, and a reload usually
  fixes it. **A form whose engine is merely slow still says nothing**, which is
  **D-10**'s bundle condition and the half a fix here could most easily have
  broken; the submit path is untouched, because a browser that cannot compute
  has no business refusing a submission over values it was never the authority
  on.

- **A download that failed is no longer recorded as one that happened**
  (FR-ACT-002, [#293](https://github.com/sujanto-gaws/kelir/issues/293)). The
  `Attachment.Downloaded` event was committed and the object read afterwards, so
  a storage failure gave the caller a 500 and the timeline an entry saying they
  had taken a copy. **The object is now read first and the event still written
  before the bytes are served**, so the ordering that matters is unchanged — if
  this product cannot record that somebody took a copy, it does not hand over
  the copy — and the false record is gone. Both consequences are named in the
  code, because over-recording remains the safe direction and reversing the
  order entirely would trade this defect for a worse one.

- **The scan write carries a tenant in its predicate**
  ([#294](https://github.com/sujanto-gaws/kelir/issues/294)). It was the one
  write in the Sprint 12 surface scoped by id alone. Nothing was wrong — every
  id came from `pending_scans`, which is right to read across tenants — but a
  statement whose scope depends on its caller having chosen correctly is the
  shape [#106](https://github.com/sujanto-gaws/kelir/issues/106) and
  [#121](https://github.com/sujanto-gaws/kelir/issues/121) cost this project
  three sprints of findings over. The tenant now comes from the row the worker
  read, and `pending_scans` says in its own documentation why reading across
  tenants is deliberate: it is a worker, and there is no caller to scope to.

- **A document with a live approval could be discarded, and the approval
  survived it** (FR-DOC-005, FR-WF-003,
  [#278](https://github.com/sujanto-gaws/kelir/issues/278), decision **D-46**).
  `DELETE /api/v1/documents/{id}` asked one question — *is this a draft* — and
  that was a **proxy** for *has no live process*. The proxy is false: a
  workflow state's `mapsToDocumentStatus` may be `DRAFT`, the projection writes
  what the state says by design, and JWSS §10's own worked example maps its
  initial state that way. So a document could be `DRAFT` while holding a
  number, a running instance and an open task.

  What was left behind was worse than a wrong refusal. The document was
  soft-deleted; the instance stayed `RUNNING` and kept holding the
  one-live-instance index; **the task stayed claimable**, so an approver could
  take it and only then find the document gone; and every decision after that
  answered `404 Document`, because the read filters `deleted_at IS NULL`. The
  process could not be moved again by anybody, an administrator included.

  The delete now asks `workflow_instances` — the fact, not the status — under
  the row lock the submit also takes, so a process starting alongside a discard
  loses the race rather than being stranded by it. The refusal names the
  instance, as the status route's does. **Reproduced before it was fixed**: the
  finding came from a pass with no toolchain and had been traced in source
  rather than run.

  **A state mapping to `DRAFT` stays permitted** (D-46). It is the
  specification's own example, Kelir projects it correctly, and refusing it
  would not have closed the class — `RETURNED` runs with a live process too.

  **No migration, and nothing repairs a strand that already happened.** Every
  definition in this repository maps its running states to `PENDING_APPROVAL`
  or `IN_REVIEW`, so no deployment built from these fixtures can have reached
  it; a tenant that authored its own definition can find out with

  ```sql
  SELECT i.id, i.document_id
  FROM   workflow_instances i JOIN documents d ON d.id = i.document_id
  WHERE  i.status IN ('STARTED', 'RUNNING', 'SUSPENDED')
    AND  d.deleted_at IS NOT NULL;
  ```

  Rows that come back are instances with nothing to decide. Clearing
  `documents.deleted_at` makes them decidable again, and that is a deliberate
  act on a support engineer's part rather than something this release does on
  its own — an undelete is not a thing this product otherwise has.

- **`audit_events.ip_address` was always null** (FR-AUD-005,
  [#248](https://github.com/sujanto-gaws/kelir/issues/248), decision **D-44**).
  `middleware::client_address` resolved the caller's address and defended it
  against a spoofed `X-Forwarded-For`, its own documentation said the audit row
  keyed off it, and **all 53 audit call sites passed `None`** — so the column
  read as evidence that the address had been unavailable. The resolved address
  now travels on the authenticated caller, which made it one line at each site.
  One site still passes `None` and always will: the first-run administrator is
  created at startup with no request behind it, and an invented address is the
  thing that module exists to prevent.

### Security

- **The object-store credentials are held to the rule the other two secrets
  were** (`KELIR_STORAGE_ACCESS_KEY`, `KELIR_STORAGE_SECRET_KEY`;
  [#317](https://github.com/sujanto-gaws/kelir/issues/317)). Both defaulted to
  `minioadmin` — MinIO's own — and the placeholder guard covered
  `KELIR_JWT_SECRET` and `KELIR_BOOTSTRAP_ADMIN_PASSWORD` and nothing else, so
  a binary started with `KELIR_APP_ENV=production` and neither key set ran on
  well-known development credentials. **Staging and production now refuse to
  start**, naming the variable and the environment; `development` and `test`
  fall back as they did, because local development, `deploy/docker` and CI all
  rely on that.

  **The guard existed — in a compose file.** `docker-compose.staging.yml` will
  not start without `KELIR_MINIO_PASSWORD`, so the shipped staging path was
  safe and a bare binary, another orchestrator, or the development compose
  adapted for a real host was not. That is
  [#294](https://github.com/sujanto-gaws/kelir/issues/294)'s lesson one sprint on:
  a thing's safety should not depend on its caller having chosen correctly.

  **The condition is that nobody set the value, not that the value looks
  bad.** Adding `minioadmin` to the list of known placeholders was the obvious
  fix and is the rejected one: it needs a row per credential, still misses the
  next one, and overrules an operator running MinIO with its own defaults on a
  closed network. A deployment that sets `minioadmin` deliberately has made a
  choice; one that never set it has not. Coding standard §2.8 now states that
  rule so the next credential inherits it — **D-58**.

  `deploy/env/.env.example` no longer hands the two values over, because a
  file that is copied and edited would otherwise turn *nobody set this* into
  *somebody set this* with nobody deciding.

  Also corrected: `KELIR_STORAGE_DRIVER` is read by nothing at all. #244 built
  one backend and never branched on it, and the row
  [#316](https://github.com/sujanto-gaws/kelir/issues/316) wrote for it a day earlier
  said it was read.

- **A document's timeline no longer names the files on it**
  (FR-ACT-001, FR-ATT-002, [#292](https://github.com/sujanto-gaws/kelir/issues/292),
  decision **D-45**). Reading a timeline takes `activity:read` and the
  document's own read — and the entries carried an attachment's **original file
  name** and size, a comment's length, and the second party to a delegated
  decision. So a caller holding neither `attachment:read` nor `comment:read`
  learned the name of every file on the document, and a file name is routinely
  the sensitive part: *2026-redundancy-list.pdf* needs no contents to do damage.
  Not a leak across tenants or documents — both are in the statement — but a
  **missing second permission**.

  **The entry now carries the link and not the subject.** Nothing is lost, only
  put back where it was already guarded: the name is in `attachments` behind
  `attachment:read`, the comment and its length in `comments` behind
  `comment:read`, the delegation's second party in `workflow_history` behind the
  workflow's read — and `attachmentId`, `commentId`, `taskId` and
  `workflowInstanceId` are now served, so a reader who holds those permissions
  has somewhere to go and ask. `Workflow.Decided` keeps `action`, `from` and
  `to`, which are what moved *this document*. **The alternative — filtering
  entries a caller may not read — was rejected** because it has to be
  remembered by every module that adds an event type, and forgetting silently is
  precisely the defect being fixed.

  **Rows written by `0.5.x` are covered too.** `activity_events` is append-only,
  so the read serves each entry through an allow-list by event type — `{}` for
  one it does not know — rather than trusting what is in the column.

- **An activity event cannot outlive the action it describes.** It is written
  in the action's own transaction, where an audit row is written on its own
  connection and deliberately survives a failure — two function signatures hold
  the difference rather than a convention.
- **Nothing can produce a false `CLEAN`**, and three separate things hold it —
  in three different places on purpose. The scanner client returns
  `Result<ScanOutcome, ScanError>`, so *did not answer* is a different **type**
  from *answered*; the worker writes a status only on the answered arm, leaving
  an unreachable scanner's files `PENDING` and therefore undownloadable; and the
  `UPDATE` writes only over `PENDING`, so no result can overwrite a decided row
  and nothing moves back out of `INFECTED`. A reply the client does not
  recognise is a refusal, not a pass.
- **There is no setting that turns scanning off.** A deployment that loses its
  scanner stops serving files rather than starting to serve unscanned ones. A
  flag saying *skip the scan* would be a flag saying *serve unscanned bytes*.
- **Nothing is served until a scan clears it.** Download refuses `PENDING`,
  `INFECTED` and `FAILED` alike, with three distinguishable messages, and
  `FAILED` is a refusal rather than a pass — a scan that could not run has
  cleared nothing. The gate is enforced **where the bytes are served**. This is
  [#246](https://github.com/sujanto-gaws/kelir/issues/246)'s download half,
  landed one item early on purpose: nothing sets `CLEAN` yet, so a download
  without it would have served every unscanned byte in the product. **Every
  attachment is currently listed and none is downloadable**, which is the
  intended state until the scanner exists.
- **A file's type is decided by its content, never by its name**
  (FR-ATT-005). The extension and the `Content-Type` are caller-written text;
  the allow-list is matched against the leading bytes. A type nothing recognises
  is refused, and an empty allow-list refuses everything — the failure direction
  for a misconfiguration is to store nothing.
- **Size is refused on the request body before any of it is read**
  (FR-ATT-004). A limit applied to bytes already accepted is a limit on the
  disk, not on the upload.
- **Attachments are never served inline.** `Content-Disposition: attachment`,
  always, with quotes and control characters stripped from the file name — an
  uploaded HTML or SVG served inline is stored cross-site scripting with this
  product's own session behind it, and the allow-list and this are two
  independent controls because neither wants to be the only one.

- **An uploaded file name never becomes an object key.** The stored name is the
  basename, with everything outside `[A-Za-z0-9._-]` replaced and leading dots
  dropped; the name as uploaded is kept beside it as data. `storage_reference` is
  generated from the tenant, the document and the attachment's own id and is
  **never taken from the request** (#244 AC6) — a caller-supplied path is a
  caller-chosen destination — and it is not serialized back to any caller.
- **An attachment is as private as the document it hangs on.** Upload requires
  `attachment:create` *and* the document's own read, and a document the caller
  cannot see answers 404 — the same answer reading it gives, so the refusal does
  not confirm the document exists.
- **Nothing is downloadable yet, deliberately.** `virus_scan_status` is `PENDING`
  on every row and nothing sets it; the gate is
  [#246](https://github.com/sujanto-gaws/kelir/issues/246). An attachment that
  read `CLEAN` because nothing scanned it would be worse than one that reads
  `PENDING` for ever.

### Upgrading

Two new migrations. `0032_comment.sql` adds three tables and nothing else, so
the previous release starts against it unchanged; two of the three
(`comment_mentions`, `comment_attachments`) are created and written by nothing,
and their `COMMENT ON` says which sprint fills them.

`0031_attachment.sql`: three new tables and one foreign key
added to `document_type_attachment_rules`, whose `category_id` has been `NOT
NULL` with no referent since `0015`. **Nothing has ever written that table**, so
the constraint validates against no rows and the previous release starts against
this schema unchanged.

**The scanner is new and required.** `KELIR_CLAMAV_HOST` and
`KELIR_CLAMAV_PORT` default to the compose stack's service;
`KELIR_CLAMAV_POLL_SECONDS` bounds how long a file waits before anything looks
at it. **`StreamMaxLength` on the scanner must be strictly greater than
`KELIR_STORAGE_MAX_UPLOAD_BYTES`** — clamd's own sample config documents 25M,
which is exactly the upload default, and at that value every maximum-size upload
is refused by the scanner, recorded `FAILED`, and permanently undownloadable.

**Two new limits, both configuration** (#245 AC5).
`KELIR_STORAGE_MAX_UPLOAD_BYTES` defaults to 25 MB — the figure the scanner will
be sized against, so the two want to move together — and
`KELIR_STORAGE_ALLOWED_MIME_TYPES` defaults to PDF, PNG, JPEG, DOCX and XLSX.
`deploy/env/.env.example` carries both with their reasoning.

**Object storage must be configured and its bucket must already exist.**
`KELIR_STORAGE_ENDPOINT`, `KELIR_STORAGE_BUCKET`, `KELIR_STORAGE_ACCESS_KEY`,
`KELIR_STORAGE_SECRET_KEY` and `KELIR_STORAGE_REGION` are new, and
`deploy/env/.env.example` carries them with the compose stack's defaults. **The
application does not create the bucket** — a process that can create buckets can
create the one an attacker names — so the compose stack grows a one-shot
`minio-init` service and CI's backend job creates it before the tests run. A
deployment that leaves object storage unconfigured still boots and serves every
other route; uploads are refused with a message naming the variables.

**`0035_audit_search.sql` adds one permission row** (`audit:read`, granted to
`ROLE-ADMIN`) and nothing else — no table, no column, no index: `audit_events`
and the three indexes the search uses have been in place since `0003_audit.sql`.
**Grant `audit:read` to whoever should be able to search the trail**, and grant
the object read permissions alongside it to whoever should see the recorded
values; `audit:read` on its own is a coherent grant — *who did what, when*,
without the payloads.

**One new migration, `0034_notification.sql`.** Four tables and one permission
row (`notification:read`, granted to `ROLE-ADMIN`); nothing is altered and
nothing dropped, so the previous release names none of it and starts against
this schema unchanged. **Grant `notification:read` to the roles that should have
a notification centre** — an account without it has no centre and is told
nothing, which is the only control this release offers (FR-NTF-005's preferences
are unscheduled).

Three of the four tables — `notification_templates`, `notification_channels`,
`notification_logs` — are created and written by nothing. They belong to the
email channel (#257) and their `COMMENT ON` says so.

**The activity timeline's payload changed shape, and no migration goes with it**
(#292, **D-45**). `GET /api/v1/documents/{id}/activity` gains
`workflowInstanceId`, `taskId`, `attachmentId` and `commentId` — the columns
`0033_activity.sql` has always written and nothing served — and its `details`
object loses every key that described the entry's subject rather than the
document. **Rows already in `activity_events` keep what they were written with**:
the redaction happens at the read, because the table is append-only and there is
no honest migration that edits history. Nothing in this repository consumed
`details`; FR-ACT-005's screen is Sprint 13 and is written against the links.

## [0.5.0] — 2026-08-30

Phase 5 opens: **a submitted document enters an approval it cannot leave by
accident.** A workflow definition is authored and published; a document type
carries one; submitting a document of that type starts a process in the same
transaction that numbers it; the process generates a task; somebody else
approves or rejects it from their inbox; and the document's status follows from
that rather than beside it.

**This is not the MVP.** **D-1** puts that at `v0.6.0`, at the end of Phase 6 —
attachments, comments, the activity timeline, notifications and audit search are
not in this release. A reader meeting "approvals, end to end" is likely to
assume otherwise, which is why it is said here rather than left to the roadmap.

**Upgrading:** seven new migrations. `0025_workflow.sql` adds ten tables, three
constraints and eight permission rows; `0027_workflow_history.sql` adds one
table; `0028_delegation.sql` and `0029_workflow_routing.sql` add one nullable column
to it each; `0030_workflow_self_transition.sql` **drops** a `CHECK` that `0027`
had added, which widens what the table accepts and so cannot break a reader;
`0024_one_live_role_per_party.sql` tightens one unique index on
`mdm_party_roles` (see *Changed*); and `0026_form_section_not_its_own_parent.sql`
adds a self-parent `CHECK` to a table nothing writes yet. Both are
compatible with the `v0.4.0` binary, which starts against a `v0.5.0` schema —
the workflow one because it is additive, the index one because `v0.4.0`'s only
writer into that table holds the party row under `FOR UPDATE` and updates in
place, so it cannot reach the violation the index now refuses. **A database that
already holds a party with the same role type twice will refuse that migration
by name** rather than apply it; no released binary can have written such a row,
so it is a guard for development databases rather than an expected upgrade step.
`ROLE-ADMIN`
receives the eight `workflow:*` permissions automatically; every other role
receives none, so an approver needs `workflow:task:read` and
`workflow:task:execute` granted deliberately.

**One behaviour changes for a document under an approval.** Setting a document's
status by hand through `PUT /api/v1/documents/{id}/status` is now **refused
while a workflow is deciding it**, naming the process. The synchronization is
one-way by design: a transition sets the status, and the status does not move
the process. A document of a type that binds no workflow is unaffected, and one
whose process has finished is transitionable again.

### Added

- **Conditional routing** (FR-WF-015,
  [#186](https://github.com/sujanto-gaws/kelir/issues/186)). A transition taken
  because a condition holds — the approval that goes to a senior approver above
  a threshold.

  **Most of it was already built, and that was the point of the item.** The
  evaluator is `rad::evaluator` and has been since **D-10** adopted
  `datalogic-rs` on both sides; the operator bound is the registry's, checked at
  save; `engine::fire` has selected an edge by condition since Sprint 10, with
  S7's fallback-last ordering. So this item is mostly *binding an existing
  evaluator to a new context*, and the tests for those parts say plainly that
  they are regression assertions rather than new behaviour.

  **What changed is what happens when a condition breaks.** An expression that
  fails to evaluate — a division by zero, an argument of the wrong shape — now
  **stops the transition** with a refusal naming the edge. It used to read as
  `false`, which sent the process down the fallback: a *different branch, chosen
  because the intended one broke*, with nothing anywhere recording that the
  routing rule never ran. A workflow that routes wrongly on a bad expression is
  worse than one that refuses to move. **This reverses Kelir's own earlier
  answer**, and the reasoning that produced it is quoted where it was replaced.

  Because the failure depends on the data, no save-time check can catch it: the
  expression may be well formed, use only registered operators, and break on the
  third document it meets.

  **A state whose conditions were all false, with no fallback, now says so.**
  That is a different problem for an administrator than an action the state does
  not declare at all — the definition has a gap, and the process is sitting still
  because of it. The refusal names how many conditions were tried, and the trail
  is logged.

  **And the history answers "why did this go to her and not to him."**
  `workflow_history.routing_json` records every condition the engine actually
  evaluated, in order, each with its outcome — including the ones that said no,
  which are the half that explains why *not* the other branch. The chosen edge's
  own condition is a tautology on a history row, so recording only that would
  have answered half the question and looked like all of it. The document
  workspace renders which branches were considered and what each said; the
  expression travels on the wire and is deliberately not drawn, because a JSON
  Logic blob is not what the person deciding an approval needs.

  **Upgrading:** `0029_workflow_routing.sql` adds one nullable column.

- **Task due dates, and the indicator that makes them mean something**
  (FR-WF-011, FR-TASK-007,
  [#185](https://github.com/sujanto-gaws/kelir/issues/185)). **One item, because
  a due date nobody is shown is a column.** A JWSS task declares `dueInHours`;
  the engine stamps `workflow_tasks.due_at` when it generates the task; the
  inbox marks what is late and can be narrowed to it.

  **The window is relative and the stamp is absolute, and that is the point.** A
  definition outlives every instance that runs it, so an absolute date in one
  would be wrong for every instance after the first. The stamp is written once,
  at generation — **a deadline does not move because somebody published a new
  revision afterwards**, which would be a deadline nobody agreed to.

  **One clock, named.** The stamp and every later *is this overdue* comparison
  are both `now()` in PostgreSQL, and the answer reaches the client as
  `isOverdue` rather than as a date to compare. A browser judging `dueAt`
  against its own clock would be a second opinion, and a task that is late on
  one screen and not on another is a bug report nobody can reproduce. An
  application fleet with drifting clocks would produce the same failure at the
  writing end.

  **A task with no due date is not overdue**, written as an explicit null check
  rather than left to three-valued logic — the usual shorthand, a null coalesced
  to the epoch, reports every undated task as years late. **And a task finished
  after its date passed is done, not late:** the indicator says what needs doing
  now, and marking completed rows would bury the ones that do.

  **`scope` gains `overdue` as a third point on one axis** — `all ⊃ open ⊃
  overdue` — rather than a flag beside `open`. A late task is still an open one,
  so combining them would let a caller ask for *completed and overdue*, which is
  a question with no answer, and would need two controls on the screen to
  express one choice.

  **Nothing acts on lateness**, and the specification now says so where a reader
  would otherwise assume otherwise. FR-WF-010 (escalation) is `Could` and
  unscheduled, and the due-task reminders of FR-NTF-006/007 depend on it; a
  JWSS task's `escalation` block is stored and executed by nothing, exactly as
  `guards` and `actions` are.

  **No migration.** `workflow_tasks.due_at` has existed since
  `0025_workflow.sql`; what arrived is a writer.

- **Delegation, end to end** (FR-IDM-006, FR-WF-009, FR-TASK-008,
  [#184](https://github.com/sujanto-gaws/kelir/issues/184)). Somebody goes on
  leave and their approvals keep moving. Three surfaces, one item by decision
  **D-17**: the identity-side **window**, the workflow-side **hand-off**, and the
  **record** that keeps both names on a decision one person made for another.

  **A window is opened in your own name and nobody else's.**
  `POST /api/v1/identity/delegations` takes a delegate, a start and an end — and
  no delegator, because the request type does not have the field. That omission
  is the security property rather than a UI choice: a holder of
  `identity:delegation:create` who could name somebody else would be able to
  point the finance director's approvals at themselves, and the row would look
  exactly like legitimate cover. Reading and ending are administrative
  (`identity:delegation:read`, `:delete`), because the window somebody has to be
  able to find is the one whose owner went on leave without ending it. The
  `delegations` table has carried its window and not-self checks since
  `0002_identity.sql`; what arrived here is a writer and — the point of **D-17**
  scheduling all three requirements together — a reader.

  **The reader sits exactly where JWSS §5.1 says it does.** Sprint 10 left the
  assignment resolver in two named halves and a paragraph saying a window applies
  between them ([#176](https://github.com/sujanto-gaws/kelir/issues/176) AC4);
  `redirect` is now that function, and neither half changed to accommodate it.
  A task the definition addressed to Ani reaches Budi while the window is open,
  and the task records that it is still Ani's approval.

  **A window redirects a person's work and never a role's.** A task offered to a
  role has no assignee to redirect — it is unclaimed, and every other holder is
  still being offered it — so `ROLE`-scoped windows are refused at creation with
  that reason rather than stored as rows that would route nothing. `ALL` and
  `DOCUMENT_TYPE` are honoured, most specific first.

  **Tasks already assigned when a window opens do not move**, and the hand-off is
  why that is a decision rather than a gap. `POST /api/v1/workflow/tasks/{id}/delegation`
  gives one open task to somebody else, explicitly, by the person holding it.
  Opening a window that silently reassigned work already in progress would move
  approvals out from under people mid-decision on a schedule nobody triggered;
  a window with no complement would strand those tasks for the length of the
  leave. **It is not a decision**: nothing about the document is answered and the
  process does not move, which is why it is its own route rather than a fourth
  `DecisionAction`, and why it writes to the task's history and not the
  document's. An unclaimed role task is refused with a 409 saying to claim it
  first.

  **A delegated decision records both parties** —
  `workflow_history.on_behalf_of_user_id`, new in `0028_delegation.sql`, rendered
  in the document workspace as "budi on ani's behalf". It goes on the history and
  not on `approval_decisions`, whose approver is the signature: a history showing
  only the delegate answers *who decided* and loses *on whose authority*, which
  is the accountability delegation exists to preserve. It is read off the task
  row the server wrote, never off a request, so acting on somebody's behalf is
  not something a caller can assert.

  **Delegation grants nothing.** The delegate acts with their own account and
  their own permissions: without `workflow:task:execute` they are refused at the
  gate, holding a task addressed to them. What the hand-off does give them is the
  *delegator's* satisfaction of a transition's `allowedBy` — checked against the
  rule as that person, so they can do what the delegator could and nothing the
  delegator could not. A second hand-off keeps the original name: the authority
  being exercised has not changed hands, only the work has.

  **A window stops the moment it is over.** Expired, switched off, or pointing at
  an account that has since been deactivated — each is a clause in the one
  statement that routes, so it stops on the next transition rather than on a
  sweep, and work falls back to the person the definition named.

  **`workflow_tasks.status` gains no new value.** A delegated task stays
  `ASSIGNED`; `DELEGATED` is in the column's `CHECK` and outside both the
  one-open-task-per-instance index and the inbox's open filter, so writing it
  would leave a running process with no open task and hide the work from the
  person just given it. Who holds a task and where the work has got to are two
  questions, and `delegated_from_user_id` answers the first.

  **A known limitation, stated rather than hidden:** the "hand it to" picker on
  the task screen reads the user list, so it needs `identity:user:read` — the
  narrowest read the identity module has that answers *who could take this*. A
  deployment that has not granted it to its approvers sees the panel say so
  instead of opening onto nothing. A narrower "people I may delegate to" read is
  not built.

- **The return action, and the resubmission that closes the loop** (FR-WF-008,
  [#183](https://github.com/sujanto-gaws/kelir/issues/183)). An approver's third
  answer. **Reject is terminal and return is not**: a document with a wrong
  figure and a right intent goes back to its author, is corrected, and comes back
  up **with the same number, the same history and the same place in the queue** —
  which is the outcome return exists to preserve, and previously cost a
  recreation from scratch.

  **The target is the definition's, never inferred.** A `RETURN` transition's
  `to` names where the document lands; *send it back one step* is ambiguous the
  moment a workflow has a branch, and each reader would resolve it differently.
  **No JWSS change was needed** — the specification already declared `RETURN`,
  `RESUBMIT`, and the stateless `RETURNED` state its §10 example uses.

  **The resubmission comes back through `POST /documents/{id}/submission`** —
  the same button the first submit used (**D-42**). A `RETURNED` state declares
  no task, because the document is with its author and not in anybody's inbox,
  so there is no task id to address; the edge is authorized by its own
  `allowedBy` instead, which is the first caller of the control
  [#226](https://github.com/sujanto-gaws/kelir/issues/226) built. A resubmission
  **allocates no number at all** under either gap policy — not one it then
  discards, which would leave a permanent hole per correction round on a
  gap-tolerant rule.

  **A returned document is editable and is not deletable**, and those are now two
  predicates rather than one. It holds a number, a status history and a live
  process waiting for it: deleting it would strand the instance that returned it
  and retire a number an auditor can see was issued. *I opened this by mistake*
  and *this request is withdrawn* stay different questions.

  Returning is subject to the same one-decision-per-task rule as approve and
  reject, at the same concurrency, and the history records the return, its target
  and its reason — *"why is this back with me"* is the question history exists to
  answer.

- **Approve and reject from the task, with the reason** (FR-TASK-004, 005, 006,
  [#182](https://github.com/sujanto-gaws/kelir/issues/182)). A decision and the
  reason for it are entered together on the task screen and sent in one request,
  because they are one interaction: a screen that recorded the decision and then
  asked for a reason would have already committed the half nobody can take back.

  The comment lands on three rows in one transaction — `workflow_tasks.comment`,
  `approval_decisions.comment` and `workflow_history.comment` — so the task
  surface, reporting and the account a person reads cannot disagree about what
  an approver said. **The document workspace's Workflow tab now shows the
  history** #181 records, which is where the reason becomes visible: one
  captured where the decision is not visible would not be read.

  **A transition may require it.** JWSS gains `transitions[].requiresComment`
  (§4.1), defaulting to `false`, and the engine refuses the transition without
  one — a 422 on `comment`, checked against the edge `condition` actually
  selected. Per *transition* rather than hard-coded, because that is where the
  answer differs: an approval explains itself and a refusal does not, and which
  is which belongs to whoever wrote the workflow (**D-41**). The task detail
  carries `requiresComment` so the screen refuses an empty box before sending,
  under the server's rule rather than one of its own.

  **The comment is not copied into the audit trail**, which records only that
  there was one. `audit_events` is read through `master-data:audit:read` by
  people holding no permission over the document, and a decision comment is
  prose an approver wrote about somebody's requisition — the line **D-12** and
  **D-32** already drew. The reason itself is on the history row, behind
  `workflow:instance:read`, which is what the people it was written for hold.

- **A workflow history record per transition** (FR-WF-012,
  [#181](https://github.com/sujanto-gaws/kelir/issues/181)). Every move a
  process makes writes a row — the submit entering the initial state and every
  decision after it — carrying both ends, the action, the actor, the task it
  came from and the timestamp. It is written in the transition's own
  transaction, from `engine::fire`, which is the one place a process moves: a
  transition that committed without its history would leave a gap in the answer
  to *how did this document get here* that nothing could see.

  Read at `GET /api/v1/documents/{id}/workflow/history`, oldest first and
  **paginated** — a returned-and-resubmitted document accumulates rows without
  bound. Behind `workflow:instance:read` and deliberately **not**
  `master-data:audit:read`: this is the document's own account of its progress,
  shown to the approver deciding it, and requiring the governance permission
  would refuse it to the people it is for.

  **It is not the audit trail, and Database Schema §7.11 states the
  relationship** rather than leaving it to be inferred — three tables record
  something about a workflow event, and history, task history and
  `audit_events` answer three different questions for three different readers.
  Neither history is derived from the audit trail: an audit row a user-facing
  screen depends on becomes an audit row nobody can correct.

  **Append-only by construction.** `workflow_history` has no `deleted_at`,
  `updated_at` or `updated_by`, so a soft delete has nowhere to write and an
  edit has nothing to stamp.

- **Workflow definitions** (FR-WF-001, 002, 003). Authored as
  [JWSS](docs/schema/JSON%20Workflow%20Schema.md) documents, validated **on
  save** against the meta-schema, the operator registry and the structural rules
  S1–S10 — so a workflow that could deadlock, strand a state or route
  ambiguously is refused before it is stored rather than discovered by whoever
  was waiting for an approval that could not move. Published revisions are
  immutable and project their states and transitions.
- **Process instances with workflow variables** (FR-WF-014). An instance pins
  the definition revision it started against, so a running approval does not
  change shape underneath its approver, and it cannot be in a state its own
  definition does not declare — held by a foreign key rather than by convention.
- **User tasks generated on transition** (FR-WF-004), assigned to a user *or*
  offered to a role. Claiming a role task is a compare-and-swap: two people
  claiming at once produce one owner and one refusal.
- **Approve and reject** (FR-WF-006, 007), the API the task screen above sits
  on. A task already decided cannot be decided again, and the check runs in the
  transaction that writes, under a lock covering what it read.
- **The document–workflow seam** (FR-DOC-012, FR-WF-013). A document links to at
  most one live process, and its status is a projection of that process's state
  — mapped by the *definition*, so a new workflow says what its own states mean
  for a document without a backend change.
- **A workflow on a document type** (FR-RAD-009), checked against a definition
  that exists and is published. A type binding nothing still submits: not every
  document is approved.
- **The task inbox and task detail** (FR-TASK-001, 002, 003) at `/tasks`. Tasks
  assigned to you and tasks offered to roles you hold, shown apart because they
  are different situations, with a detail that names the document, the process
  and the decision being asked.
- The JWSS meta-schema is **extracted** to
  [`docs/schema/jwss-meta-v1.0.0.json`](docs/schema/jwss-meta-v1.0.0.json), and
  a test keeps it identical to the specification's own block.

### Changed

- **A party holds a role once, and the database is what says so**
  ([#115](https://github.com/sujanto-gaws/kelir/issues/115)).
  `uq_mdm_party_roles_party_id_role_type_id_starts_at` included the assignment's
  start date, so two live rows for one party and one role type were legal
  whenever their `fromDate`s differed — the hole
  [#105](https://github.com/sujanto-gaws/kelir/issues/105) fell through, where
  `assign_role` checked for an existing assignment and the database did not.
  `0024_one_live_role_per_party.sql` replaces it with
  `uq_mdm_party_roles_party_id_role_type_id` on `(party_id, role_type_id) WHERE
  deleted_at IS NULL`. The lock #105 added stays: the index catches what a
  future writer forgets, the lock keeps the outcome a correct 200/201 rather
  than the 500 a unique violation surfaces as.

  **No API behaviour changes.** `assign_role` was already idempotent, and a role
  that is ended and assigned again still keeps both periods, because the closed
  one carries `deleted_at` and the partial index does not see it — which is why
  `starts_at` was never load-bearing in the key, and why taking it out is safe.

  **The migration refuses rather than repairs.** Two live rows differ in
  `starts_at`, `comments` and `attributes_json` and share one profile, so
  choosing which survives is not a migration's call. It names every offending
  pair and stops, as `0018_party_code_is_not_released.sql` does for a duplicated
  party code.

- `deploy.sh` checks every `KELIR_*` variable `.env.staging.example` declares,
  rather than a hard-coded list of four that had fallen behind the seven the
  backend reads. A `.env` copied from an older release now fails fast naming the
  variable instead of restarting a container. `KELIR_VERSION` is excluded,
  because the script takes the version as its argument and exports it over
  `.env` — demanding it would refuse a deployment for omitting the one value
  the caller had already supplied.

### Fixed

**Every one of these was found after the notes above were written, by the Phase 5
exit steps rather than by the construction that produced them** — the
[independent pass](projects/verifications/09.%20Sprint%2011%20Independent%20Pass.md)
and the [exit demo](projects/verifications/10.%20Phase%205%20Exit%20Demo.md). They
are listed together because that provenance is the useful thing about them.

- **A workflow definition could publish and then fail at run time**
  ([#259](https://github.com/sujanto-gaws/kelir/issues/259)). The meta-schema did
  not bound what the columns bounded, so a definition whose `taskName` ran past
  200 characters — or `taskDefinitionKey` past 64, or `states[].name` past 200,
  or `variables[].key` past 64, or `version` past 40 — saved, published, and then
  **500ed on the submit**, nowhere near the definition that caused it. Five
  `maxLength` keywords now refuse it at save, where it can be acted on.

  **A self-transition is legal and now runs.** `REVIEW --RETURN--> REVIEW` —
  *send it round again* — satisfies S3, S4, S6 and S7, and JWSS forbids nothing
  about it, but a `CHECK` on the history table refused the row it produces.
  `0030` drops the constraint rather than the construct: what the table records
  is a decision, and a reviewer who acted and left the document where it was is
  the row a reader most needs. Recorded as **JWSS R-5**, the first narrowing on
  the `1.x` line.

- **The workflow tab said an approval had generated no steps when the reader
  simply could not see them** ([#263](https://github.com/sujanto-gaws/kelir/issues/263)).
  The API returns an empty task list to a caller holding `workflow:instance:read`
  and not `workflow:task:read` — deliberately — and the tab rendered that under
  *"These are the steps this approval has generated"*, with the history
  immediately below listing the decisions people had taken on those steps. **The
  permission combination is the requester's**: whoever raised a document holds no
  tasks. Three outcomes now read differently: not allowed to look, looked and
  found nothing, and the list itself.

- **The task screen promised transitions that are not coming**
  ([#264](https://github.com/sujanto-gaws/kelir/issues/264)). `AUTO` edges
  reached the screen as things a person might one day do; they never can, because
  JWSS gives an `AUTO` transition no caller. The API now filters them. And
  `DELEGATE` was described as arriving in a later release when delegation had
  already shipped as a route — the component's own header said so sixty lines
  above the template that contradicted it.

- **A button named a destination it could not know**
  ([#271](https://github.com/sujanto-gaws/kelir/issues/271)), found by the exit
  demo on its first run. Where a state declares two transitions for one action,
  the engine picks between them when the decision arrives — and the button named
  the first-written one, so a request below a routing threshold read *"Approve →
  Director approval"* when it would complete. The verb alone where the engine
  chooses; the destination where it cannot.

- **A definition is now loaded only for the tenant that pointed at it**
  ([#260](https://github.com/sujanto-gaws/kelir/issues/260)). The read had no
  tenant predicate, deliberately, defended by a comment naming one caller where
  there were five. No cross-tenant read was possible — every caller passed an id
  from an already-scoped row — but that was a property of the callers rather than
  of the read. It is checked now: with the check removed, an instance pointed at
  another tenant's definition is decided successfully.

### Known limitations

- **Escalation is not built.** FR-WF-010 is `Could` and unscheduled: a definition
  may declare `escalation` and it is stored, validated and never acted on,
  because there is no scheduler. Lateness is made *visible* — a due date and the
  inbox's overdue indicator — and nothing acts on it automatically.
- **A `DELEGATE` transition fires nothing, and that is not a gap this release
  left.** Delegation is built, as a route of its own: handing a task over
  answers nothing about the document and moves no process, so it is not a
  transition. A definition declaring a `DELEGATE` edge is declaring one nothing
  will ever fire.
- **Delegation, conditional routing and due dates left this list in this
  release**, built by #184, #186 and #185. `RETURN` left it when #183 built it.
- **Guards and actions are stored and never executed**, because there is no
  lifecycle hook chain yet. A stored handler is not evidence that it runs.
- **`AUTO` transitions do not fire.** Nothing drives one until system tasks land.
- **Two of JWSS's six assignee types are refused at save** —
  `MANAGER_OF_OWNER` and `EXPRESSION` — with a message naming what to use
  instead. [JWSS §5.3](docs/schema/JSON%20Workflow%20Schema.md) records why.
- **Approvals are sequential.** One open task per process, held by a database
  index rather than by intention.

## [0.4.0] — 2026-08-28

Phase 4, whole: **a document exists.** It is created from a configured document
type, rendered as the form that type binds, validated on every write by a server
that recomputes what the browser computed, submitted with its number taken in
the same transaction, moved through a lifecycle of its own, found in a list and
opened in a workspace. Everything the two sprints before it built was
scaffolding for this one, and the phase's exit demo now runs end to end in a
real browser rather than being described.

**Upgrading:** one new migration (`0023_document.sql`) adding one table, one
index and six permission rows. It is additive — the `v0.3.0` binary starts
against a `v0.4.0` schema, rehearsed. No configuration action is required. One
behaviour changes for anyone who set a numbering rule to `ALLOW_GAPS`: a
submission the server refuses now loses the number it took, which is what that
policy has always meant and did not do.

**Read the *Fixed* section before deploying under load.** The most serious defect
this release closes is one it also introduced: a submit held two pooled
connections and self-deadlocked at a concurrency the pool could otherwise serve.
It was written twice in one function and the first fix did not find the second.

Phase 4 opens: the RAD metadata tables and the definition APIs over them, the
document table group with document types and their numbering rules, one JSON
Logic engine shared by both sides, a browser harness that drives a real
deployment, and the first form a person can actually fill in — rendered from a
stored definition, evaluating its own rules as they type, and submitted through
a server that recomputes every figure rather than trusting the one it was sent.
An administrator binds a type to a published form without a developer, which is
the last piece of that loop. Two Phase 2 carry-overs land with them, and a third — tenant
management — returns from the unscheduled backlog and takes multi-tenant mode
with it.

**All seven of the Sprint 7 verification pass's findings are closed**, four of
them in the sprint that inherited them. A department-scoped sequence keeps a
counter per department rather than one per rule, which needed a migration and a
table; a `sum` that would silently total zero is refused when the definition is
saved rather than confirmed by the server that re-evaluates it; the
forgot-password answer no longer waits for the mail server; the audit chain hash
tells an absent field from an empty one; the last quarantined test in the suite
runs; and the repository predicates that were the only guard on their behaviour
have tests that go red when they are defeated.

Alongside them, every open defect the three verification passes had filed and
left standing is closed. Four of the eight are contract defects rather than
behavioural ones — documentation that described something the code did not do —
and two of those needed a migration to correct, because a merged migration is
never edited. Two carry a behaviour change worth reading before upgrading: a
deleted party keeps its `partyId`, and the audit chain's hash format has
changed.

### Added

- **Multi-tenant mode runs, and tenants are administrable (FR-ORG-001,
  FR-IDM-009; decision D-18, superseding D-7).** `KELIR_MULTI_TENANT` no longer
  refuses to start the backend. `/api/v1/organization/tenants` creates, lists,
  renames, suspends and removes tenants, and **creating one creates the
  administrator who can sign in to it, in the same transaction** — the objection
  that kept this surface unscheduled for four sprints was that it would create
  rows nobody could reach. A tenant's code is fixed once it exists, because that
  code is what its users type at sign-in; suspending or deleting a tenant
  revokes its refresh tokens, so sessions end rather than merely failing to
  renew.
- **`GET /deployment`.** Unauthenticated, root-level, and one field: whether this
  deployment is multi-tenant. The login form reads it to decide whether to ask
  for a tenant code, which it must do before it has any credentials. A
  build-time `VITE_` flag was rejected because the frontend image bakes only a
  relative API base today, so one build serves every deployment.
- **A tenant-code field on the sign-in form.** Shown when the deployment says so,
  and **also shown when the server answers that one was required** — so a
  deployment that could not be probed costs one attempt rather than locking
  somebody out. That second path is [#67](https://github.com/sujanto-gaws/kelir/issues/67),
  which had been closed by refusing to boot rather than by building the field.
- **A Tenants screen**, behind `organization:tenant:read`, with a Playwright flow
  covering sign-in → list → create (`e2e/tests/create-a-tenant.spec.ts`).

- **The parity corpus covers the `sum` edge cases its two implementations
  promise to agree on.** Both sides' comments name three — a non-array argument,
  an empty array, and non-numeric members — and `parity/cases.json` carried only
  the empty array. All three are in it now, with the shorthand and the
  multi-argument shape, so a change to either `sum` fails the build instead of
  passing quietly.
- **One JSON Logic engine on both sides (decision D-10).** The backend evaluates
  JFSS calculation and validation rules with `datalogic-rs` and the browser with
  `@goplasmatic/datalogic-wasm`, which are the same Rust core behind two
  runtimes rather than two implementations that agree by inspection. A shared
  corpus in `parity/` is replayed by a test on each side, so a rule that
  computes one answer on the server and another in the form is a build failure
  rather than a support ticket.
- **RAD metadata tables (Database Schema §5).** `0014_rad.sql` creates the form
  and list definition tables, their revisions, sections, components, columns,
  filters and lookups, and seeds nine `rad:*` permissions.
- **Form and list definitions (FR-RAD-001, 002, 003).**
  `/api/v1/rad/forms` and `/api/v1/rad/lists` create, list, read, update,
  publish, revise and soft-delete definitions. A published revision is
  immutable; editing means a new draft revision. A form's JFSS document is
  validated against the vendored JFSS v2.0.1 meta-schema on the way in, so a
  definition that no renderer could read is refused at the API rather than
  discovered by a user.
- **Document tables and document types (Database Schema §6).**
  `0015_document.sql` creates the document table group, and
  `/api/v1/document-types` manages the types that documents are created from —
  each bound to a form definition, so a type whose form does not exist cannot be
  saved.
- **A document type is configured against a published form, by an administrator
  rather than by a developer (FR-RAD-008,
  [#165](https://github.com/sujanto-gaws/kelir/issues/165)).** This closes the
  loop Sprint 7 opened: form definitions are stored, document types are stored,
  and the two are now joined through the API rather than through a migration or
  a seed script. Choosing the form, choosing the numbering rule and saving a
  type documents can be created from are all configuration.

  **Re-pointing a type at a newer form revision is allowed, and existing
  documents keep the revision they were filled against** (decision **D-30**).
  Refusing outright was the alternative and it is worse: a form is revised by
  publishing the next revision, so a type that could never be re-pointed would
  be stuck on revision 1 from the moment its first document existed.

  **It is refused in exactly one case — while a document of that type pinned no
  revision at all.** A document carries its own `form_id` and renders through
  that, so moving the type's binding cannot reach it; but the column is
  nullable, and a document that pinned nothing has only the type's *current*
  binding to render against. That is the difference between a guarantee and a
  comment describing one, and it is enforced by the foreign key rather than by
  a convention: creating a document takes a lock on the type row that a
  rebinding conflicts with.

  **Two refusals that #157 wrote were only ever checked on create.** Binding a
  form that does not exist, or one that is still a draft, was asserted on
  `POST` and by nothing on `PUT` — removing the check from the update path left
  every test green. Both are now checked where the update makes them.

  **And the three numbering-rule routes were serving traffic with their
  authorization asserted by nobody.** #158 added them after the table that binds
  each document-type route to its permission was written, and nothing extended
  it. `GET` needs `document-type:read`; `PUT` and `DELETE` need
  `document-type:update`. The behaviour has not changed — the checks were
  always in the service — but until now a mutation removing one would have gone
  unnoticed.

- **Numbering rules (FR-DTYPE-002).** A document type carries a numbering rule
  with a scoped sequence, so numbers are unique within the scope that matters
  (tenant, facility, year) rather than globally. `0016_numbering_gap_policy.sql`
  makes the gap policy explicit: a sequence that must not skip is allocated
  inside the transaction that uses it and is therefore contended, and one that
  may skip is not — the trade is stated in the schema instead of being implied
  by the code.
- **Self-service password reset (FR-AUTH-006).**
  `POST /api/v1/auth/forgot-password` emails a single-use link and
  `POST /api/v1/auth/reset-password` redeems it, with pages behind both and a
  "Forgot your password?" link on sign-in. The link is good for 30 minutes,
  ~~redeeming it signs the account out everywhere~~ redeeming it revokes every
  refresh token for the account, so an access token already issued works until
  it expires, at most 15 minutes (corrected 2026-10-16,
  [#697](https://github.com/sujanto-gaws/kelir/issues/697)); redeeming it also
  voids every other outstanding link for it, and a resend is throttled per
  account. **The request
  endpoint answers the same way whatever it is given** — unknown identifier,
  suspended account, throttled resend, mail server down — because any difference
  would tell an unauthenticated caller whether an account exists. Mail goes to
  mailpit in the development and staging stacks; a deployment with no
  `KELIR_SMTP_HOST` logs instead of failing to start.
  `password_reset_tokens` has existed since `0006` and until now nothing read
  it.
- **Lookup fields bound to master data (FR-RAD-007,
  [#161](https://github.com/sujanto-gaws/kelir/issues/161)).** A form definition
  can declare a field whose options come from a master-data query rather than
  from the definition, and `GET /api/v1/rad/lookups/{source}/options` resolves
  them — paged, searched and filtered on the server. Four sources: `supplier`,
  `customer`, `employee` and `facility`.

  **A lookup cannot become a way to read master data the caller could not read
  directly.** It requires exactly what the master-data endpoint it projects
  requires — `master-data:party:read` with `master-data:party-role:read` for the
  three role-backed sources, `master-data:facility:read` for facilities — and it
  requires them by *calling that module's service* rather than by checking a
  string of its own, so the two cannot drift apart. No `rad:lookup:read` exists,
  deliberately: a deployment able to grant the lookup without the list would be
  the gap the permission was meant to close. A caller without the permission gets
  **403 rather than an empty page**, because an empty page is a false statement
  about the data that nobody filling in a form can tell from a tenant with no
  suppliers yet.

  The binding lives in the form's `settings.lookups`, mapping a component `id` to
  a source. JFSS is frozen at v2.0.1 and closes a component to new properties, so
  `settings` — the one object it leaves open to an implementation — is where a
  Kelir extension may go; a definition carrying a lookup is therefore still a
  conformant JFSS v2.0.1 document. Bindings are checked when the definition is
  **saved**, in both directions: a source nobody serves, a lookup field nothing
  binds, a binding naming no component, an ambiguous `id`, and a bound field that
  also carries static `options` are each a 422 at the API rather than a chooser
  that opens empty in front of a user.

  Nothing is stored in `rad_lookup_definitions` and it still has no endpoint. The
  sources are a code allow-list, because a source decides both which query runs
  and which permission it needs, and a row that chose the second would make a
  misconfigured lookup a permission bypass that reads as a typo.

- **A published form definition renders as a form (FR-RAD-010,
  [#162](https://github.com/sujanto-gaws/kelir/issues/162)).** `/forms/{id}`
  reads a definition through `GET /api/v1/rad/forms/{id}` and produces a form
  from it — the first RAD surface in the frontend, and the first thing to
  consume #161's lookup endpoint. Nine `data` types render (`textfield`,
  `textarea`, `number`, `select`, `radio`, `checkbox`, `date`, `lookup`,
  `datagrid`), four containers, four display types and `button`; every label,
  help text, required marker, option list and column count comes from the
  definition and nothing about a specific form is in the code.

  **All three of JFSS §4.3.1's child-container shapes are traversed.** A
  renderer that followed only `components` would silently drop every field
  nested inside a `columns` or a `tabs` container, which §4.3.1 names as the
  failure — so each container owns its own shape, and a repeater's `components`
  is treated as the row template it is rather than as a set of siblings.
  Inactive tabs stay mounted: a required field on a tab nobody opened must
  still count once rules arrive.

  **Kelir's component vocabulary is one file, and a test holds it there.**
  JFSS §4.4 makes `type` an open vocabulary defined by each implementation's
  registry, and the meta-schema enumerates none — so nothing upstream decides
  which component types exist and the backend cannot refuse a definition for
  using one this frontend has no component for. `features/rad/renderer/registry.ts`
  is that vocabulary; a type it neither supports nor declares missing renders as
  a **visible placeholder naming the type**, because a form silently missing a
  field is indistinguishable from a form that never had one. The registry's test
  discovers every JFSS fixture in the repository rather than listing types, so a
  fixture using an undeclared type fails the suite.

  **No rules, deliberately.** Validation and submitting are the two items below,
  and the evaluator is not imported by this surface at all — which is also what
  keeps its 588 KB off the render path per decision D-10.

- **A rendered form evaluates its own rules as they are typed into (FR-RAD-010,
  FR-RAD-006, [#163](https://github.com/sujanto-gaws/kelir/issues/163)).**
  Validation and calculation in the browser, over the JSON Logic engine decision
  **D-10** adopted. A `calculate` expression recomputes as its inputs change,
  branched on the **declared** `calculateMode` and never on whether the
  operators look deterministic (JFSS S8.1.1); a `conditional` shows, hides,
  enables or disables the component that carries it; and §5's validation
  keywords and §6's `rules` decide each field, in the definition's own words
  where it supplies them.

  **A form shows its verdict only once a submit has been attempted** (decision
  **D-25**), after which the messages track live so a corrected field clears
  immediately. Marking every empty box red on a form nobody has touched tells
  the person in front of it nothing — and on a zero-filled payload an average
  field fails before the first keystroke, so the same is true of the
  calculations.

  **A rule the Validation Rule Registry does not define is a defect that is
  shown, and a rule it defines that the browser cannot decide is named rather
  than skipped** (decision **D-26**). A check that quietly did not run is
  indistinguishable from a check that passed, which is the whole of the argument.

  **This is the evaluation, not the rule engine.** The catalogue, the dependency
  graph, cycle detection and error mapping stay in Sprints 14–16 under decision
  **D-2**.

- **A filled-in form is submitted, and the server does not believe what the
  browser computed (FR-RAD-010, FR-RAD-006,
  [#164](https://github.com/sujanto-gaws/kelir/issues/164)).**
  `POST /api/v1/rad/forms/{id}/submissions` takes a payload carrying every data
  key the definition declares — visible or not, which is JFSS S10.1 — and stores
  a row in `rad_form_submissions` whose payload is **the server's own answer**.

  **This is the Tamper-Proof Pattern, and it is the security-critical control of
  the phase.** JFSS S8.1 requires the backend to re-evaluate every `calculate`
  expression and overwrite the submitted value before persistence; S10.2
  requires the same for every `conditional`, discarding the values of components
  that resolve to hidden. A submitted total the server accepted because the
  browser said so is not a rounding bug — it is an invoice for the wrong amount.
  A `sequenceKey` is overwritten with the row's real position for the same
  reason, and a key the definition does not declare is dropped rather than
  stored.

  **A refusal is a refusal, never a partial write.** An expression that produces
  no value — which since decision **D-24** includes every division by zero — a
  field that fails its `validation`, and a rule name outside the registry each
  refuse the whole submission with the S10.3 envelope, whose dot-notation `path`
  names the field: `line_items.2.quantity` addresses a row. The frontend places
  those messages against the fields they name.

  **What the server stored comes back, and the page says so if it differs from
  the screen.** Both sides run one engine compiled for two runtimes, and
  `parity/forms.json` now holds them to the same answer over whole *submissions*
  rather than over expressions alone — so a difference is a parity defect rather
  than a routine correction, which is why it is on the screen instead of in a
  log. *A form that changes your number without saying so is its own defect.*

  **Filling in a form needs `rad:form:submit`**, which is separate from
  `rad:form:read`: opening a requisition to read it and raising one are
  different questions. Only a **published** revision can be filled in.

  **It is not a document yet.** FR-DOC-001..007 — creating a document from a
  type, its number, its status, its versions — are the next sprint's under
  decision **D-16**, and the re-evaluation is deliberately callable without a
  submission row so that it can run inside the transaction that takes a
  document's number.

- **Documents (FR-DOC-001..007, 011, 013, 014) — the thing the platform is
  about.** A document is created from a document type, holds the data somebody
  fills into the form that type binds, takes a number when it is submitted, and
  moves through its own statuses until it is finished. Nine routes under
  `/api/v1/documents`, six permissions, and a screen for each half of it.
  - **The form revision is pinned at creation.** A document renders against the
    definition it was actually filled in against, not against whatever its type
    points at today — which is what makes **D-30**'s guarantee true rather than
    described, and what keeps a type re-pointable once documents exist.
  - **Form data is validated on every write, not only at submit.** A draft
    holding data its own form would reject is a draft that cannot be submitted,
    discovered at the worst moment. A value that is *present and wrong* is
    refused; a value that is *missing* is unfinished (**D-33**).
  - **The stored payload is always the server's answer.** The Tamper-Proof
    Pattern applies to a draft save as much as to a submission, so a client
    cannot launder a computed total through storage and submit it later.
- **Submit, with the number taken in the same transaction (FR-DOC-003, 004).**
  One transaction re-evaluates the payload, takes the number, moves the status
  and writes the history — committing whole or not at all. The re-evaluation
  runs **before** the allocation: numbering first burns a number on every
  refused submission, and on a gapless rule it also holds the counter for the
  length of the re-evaluation, so one document about to be refused would
  serialise every concurrent submit of its type.
- **The document's own status and its transitions (FR-DOC-007).** A legality
  table decides what may move where; an illegal move is refused naming both
  ends, and a concurrent one loses a compare-and-swap with a 409.
  `PENDING_APPROVAL` and `ARCHIVED` are in the column and reachable from
  nothing — the first is the workflow's, the second is FR-DOC-010's, and the
  table says which rather than leaving a reader to grep.
- **A link to the master-data entity a document concerns (FR-DOC-011).**
  Reading a document hands back `entityType` and `entityId` and nothing about
  the record they name; resolving them requires the entity's **own** read
  permission, enforced by calling the master-data service rather than by
  checking a string. A document cannot open what the master-data surface does
  not — the same answer the lookup fields gave.
- **The document list, with search and filter (FR-DOC-013, FR-SRH-001).** Paged,
  searchable by number, reference or title, filterable by type, status, priority
  and linked entity. FR-SRH-001 is this list rather than a second endpoint, per
  the SRS's own note. Its visibility rule is stated in full — tenant scope plus
  `document:read`, and no third condition.
- **The document workspace (FR-DOC-014).** Status, number, reference and linked
  entity visible without opening a tab; the form rendered through the renderer
  in read or edit mode by status; submit and the transitions reachable from it.
  The tabs Phase 5 and Phase 6 will fill say what will fill them and when —
  neither empty nor silent.
- **A screen that goes from a document *type* to a document.** Sprint 8 could
  open a form by form id and nothing traversed the type-to-form binding; now
  nobody types a form id, because choosing a type is how a document is started.
- **`document_ref_sequences`** (`0023_document.sql`), the tenant-and-year counter
  behind `documents.document_ref` — a shape the schema documented and nothing
  produced.
- **Six permissions**: `document:create`, `read`, `update`, `delete`, `submit`,
  `transition`. `submit` and `transition` are separate from `update` and neither
  is a convenience — submitting takes a number the document keeps forever, and a
  transition has a from-state, a legal set and its own audit action.

### Changed

- **Roles are tenant-scoped, and the database now enforces it
  ([#65](https://github.com/sujanto-gaws/kelir/issues/65)).** Every tenant has
  its own `ROLE-ADMIN`; the permission catalogue stays global. Three identity
  reads that had been joining across the boundary — `roles_of_user`,
  `permissions_for_user`, `role_codes_for_user` — now filter `tenant_id` like
  their siblings, and `0017_tenant_administration.sql` adds composite foreign
  keys that make a cross-tenant grant unwritable. **The first-run bootstrap was
  writing exactly such a row** on any deployment whose
  `KELIR_DEFAULT_TENANT_CODE` was not `SYSTEM`; it now looks its role up inside
  the tenant it is creating the account in.
- **Tenant administration is restricted to the deployment's default tenant.**
  Holding `organization:tenant:manage` is not enough — the request must come
  from the tenant `KELIR_DEFAULT_TENANT_CODE` names. This is the boundary rather
  than a convenience: the permission catalogue is global and a tenant's own
  administrator holds `identity:role:update`, so they can grant themselves any
  code in it. A provisioned tenant's role is also created without the
  `organization:tenant:*` family, which is defence in depth on top.
- **`KELIR_SMTP_PORT` and `KELIR_MAIL_FROM` are read by the backend.** Both have
  defaults that match the mailpit the local stack runs, so no deployment needs
  to set them; a deployment that relays for a real domain must own the address
  in `KELIR_MAIL_FROM`. `KELIR_FRONTEND_URL` now also determines what a reset
  link points at, so it must be an address a person's browser can reach.

- **A form-data change is audited by its changed *keys*, not its values**
  (**D-32**). A form's data is arbitrary tenant content — salaries, bank
  details, the medical grounds for a leave request — and the audit trail is read
  through its own permission by people who hold none over the document. **D-12**
  already refused to hand a record's field values back through its change
  history; copying every keystroke of every form into that table would be that
  finding at scale, over data nobody classified. Every other field audits
  normally, with its values.
- **A gap-tolerant numbering rule loses the number a refused submission took**
  (**D-35**). It did not before, and the arrangement that kept it was bought
  with a rule violation — see *Fixed*. This is the trade that policy has always
  named.
- **Database Schema section headers stop naming a migration that is not written
  yet** (**D-34**), and say what the migration creates instead. Seven of them
  named files two numbers out of date; the mapping table is the sequence and a
  header is not.

### Fixed

- **A forgot-password request no longer waits for the mail server, and the
  module no longer claims the answer is untimeable
  ([#202](https://github.com/sujanto-gaws/kelir/issues/202), decision **D-31**).**
  `request_reset` awaited a complete SMTP transaction before writing its `202`,
  so the answer for a known account was measurably slower than for an unknown
  one: against mailpit on the loopback interface, a p50 of **90.1ms against
  9.8ms**, ranges not overlapping — an account-enumeration oracle on a route
  that is deliberately not rate-limited. The send is now handed to the runtime
  (`Mailer::send_detached`), which costs nothing, because a send never reported
  a failure to the caller anyway. Re-measured: **26.4ms against 10.5ms**. The
  oracle is narrowed rather than closed, and the module header now says so with
  both numbers instead of promising "no branch a caller can time"; D-31 records
  why the remaining local database work stays on the request's path.
- **The audit chain hash tells an absent optional field from an empty one
  ([#203](https://github.com/sujanto-gaws/kelir/issues/203)).** **A hash format
  change**, the second and — like the first — taken while nothing has ever
  verified a chain, so no stored value is invalidated in practice and no
  re-chaining is owed. An absent field was hashed as zero bytes and so was a
  present-but-empty one, so four entries differing only in whether `ip_address`
  and `reason` were `NULL` or `''` produced one digest: either column could be
  rewritten either way and the chain still verified. An absent field is now a
  length prefix of `2^64-1`, which no present field can produce.
  `0022_audit_hash_tells_absent_from_empty.sql` corrects the column comment
  `0019` had just corrected, because a merged migration is never edited.

- **A `DEPARTMENT_YEAR` numbering rule no longer issues `000001` to every
  document
  ([#200](https://github.com/sujanto-gaws/kelir/issues/200), decision **D-21**).**
  `document_type_numbering_rules` held a single counter, and the schema said so:
  *"One bucket per rule."* A department-scoped sequence needs one bucket **per
  department**, live at the same time, so every allocation that changed
  department reset the only bucket there was — allocating for department A, then
  B, then A, then B issued `000001` four times, and a second document in either
  department would have been refused at submit by
  `uq_documents_tenant_id_document_number`. `0020_numbering_buckets.sql` moves
  the counters into `document_type_sequence_buckets`, one row per scope value,
  keyed on the document type so that correcting a template does not restart a
  sequence. Allocation is now a single `INSERT … ON CONFLICT DO UPDATE …
  RETURNING`: no read to race, and two scope values do not contend at all.
  Nothing numbers documents yet — the document surface is Sprint 9 — so a
  deployment carrying a configured rule keeps its counter and loses nothing.
- **A `sum` that would silently evaluate to zero is refused when the form
  definition is saved
  ([#201](https://github.com/sujanto-gaws/kelir/issues/201), decision **D-22**).**
  `sum` takes one argument and sums the array it evaluates to. Given an argument
  *list* of any other length — `{"sum": [a, b]}`, the natural mistake, because
  `+` sits beside it in the registry with the same bracket syntax and does take
  a list of operands — it answered `0`. On both engines, identically, which is
  what hid it: the server-side re-evaluation behind JFSS S8.1 catches a client
  that *disagrees* with the server, so a shape both sides get wrong together was
  confirmed rather than caught. Such a definition is now refused at the API with
  `SUM_TAKES_ONE_ARRAY`. **Nothing about evaluation changed**, so no parity risk:
  the shorthand `{"sum": {"var": "line_totals"}}` still works and is still
  accepted, which was measured rather than assumed.
- **A bad `page` or `pageSize` is refused inside the error envelope
  ([#122](https://github.com/sujanto-gaws/kelir/issues/122)).** The two
  parameters were deserialized by the extractor, so a value that was not a `u32`
  was rejected before any handler ran — a bare `400` with an **empty body**, on
  every list endpoint in the product. A client written against `error.code`
  found `null`. `QueryParams` and `PathParam` join the existing `JsonBody`, so no
  refusal under `/api/v1` leaves the envelope; a bad query parameter is now a 422
  naming the parameter as the caller spelled it, and a bad path segment stays a
  400 with a body to read.
- **An over-long field is a 422, not a 500
  ([#109](https://github.com/sujanto-gaws/kelir/issues/109)).**
  `contactMechanisms[].purposeTypeId` had no length check and its column is
  `VARCHAR(64)`, so the value reached the INSERT and came back as
  `INTERNAL_ERROR`. The sweep that came with the fix found six more of the same
  shape on the party and four on the role profiles; Database Schema §1.3.1
  records the rule and the width-to-constant mapping, and two tests assert the
  boundary rather than describing it.
- **Restating a role no longer hands back what somebody else wrote
  ([#119](https://github.com/sujanto-gaws/kelir/issues/119)).** #104 narrowed
  this route's answer to one assignment, and that answer still carried `comments`
  and `additionalAttributes` — both merged on update — so a caller holding only
  `master-data:party-role:assign` read back values they never sent. The route now
  answers with the request it was given.
- **The published contract says which fields a role `PUT` replaces and which it
  merges ([#120](https://github.com/sujanto-gaws/kelir/issues/120)).** The
  asymmetry is deliberate and its reason was written down — in a doc comment on a
  repository function, where no caller could read it. The behaviour was
  discoverable only by losing a `thruDate`. No behaviour change.
- **Every master-data join is scoped by tenant, and the module doc is true
  ([#108](https://github.com/sujanto-gaws/kelir/issues/108)).**
  `repository/mod.rs` opened by claiming every query filters by `tenant_id`. It
  was true of the base tables and false of the joins, so a cross-tenant row
  present in storage would have rendered another tenant's `party_code` inside
  `GET /parties/{mine}`. Latent — no request could create such a row — and one
  bulk import away from live.
- **A deleted party keeps its `partyId`
  ([#107](https://github.com/sujanto-gaws/kelir/issues/107)).** The unique index
  was partial on `deleted_at`, so a delete released the code while every stored
  reference kept pointing at the row by id — a customer's `billingPartyId` went
  on reading `PARTY-BILL` after a different legal entity took the freed code.
  `0018_party_code_is_not_released.sql` makes the index total. **Creating a party
  whose code a deleted party holds is now a 409**, and says so in as many words,
  because the caller cannot see that party in any list. The matching question for
  *profile* numbers is [#103](https://github.com/sujanto-gaws/kelir/issues/103)
  and is still open.
- **The audit chain covers what a record says it changed
  ([#145](https://github.com/sujanto-gaws/kelir/issues/145)).** `chain_hash`
  covered ten inputs and neither payload column was among them, nor `created_at`
  — so all three could be rewritten without disturbing any hash, and the chain
  still verified. A control that protects who and when but not *what* protects
  the half nobody would bother to forge. The format changed while that was free:
  FR-AUD-003 is Phase 6 and nothing has ever verified a chain, so no stored hash
  had been relied on. Fields are now length-prefixed as well, and payloads are
  hashed in `jsonb`'s own text form so a row read back recomputes to the value
  stored with it. `0019_audit_hash_covers_the_payload.sql` carries the corrected
  column comments, which a merged migration cannot.
- **Losing a session no longer leaves a dead page
  ([#68](https://github.com/sujanto-gaws/kelir/issues/68)).** The route guard
  runs on navigation, so a session lost while the user sat on a page redirected
  nothing: an administrator editing a role submitted the form, got a 401, and had
  no explanation. The store now announces an ending it did not ask for — a
  refused refresh, a revoked token, another tab signing out — and the router
  leaves the page, saying why on arrival.
- **Database Schema §3.9 and the Sprint 4 record.** Both the section and
  `0006_password_reset_tokens.sql`'s header said Sprint 4 "added the reset token
  flow". It added the table and no flow. The migration comment cannot be
  corrected — `sqlx` checksums the whole file, comments included — so §3.9
  carries the correction.
- **The main navigation landmark.** `aria-label="Main navigation"` sat on the
  `<aside>` rather than on the `<nav>` inside it, so assistive technology found
  no named navigation landmark. Found by the browser harness on its first run.

- **A submit took two pooled connections and deadlocked under load, twice over.**
  `numbering_service::allocate` read the rule's gap policy from the pool while
  its caller held a transaction; and on a gap-tolerant rule the allocation
  itself then committed in a transaction of its own, *also* while the caller
  held one. Twenty-four concurrent submits answered `500` after the acquire
  timeout. Both halves lived in one function twelve lines apart, and the first
  fix — aimed at the test that had gone red — did not find the second, which
  took a re-read against the coding standard's one-connection rule. The number
  is now taken before the submit's transaction opens.
- **One document's metadata edit could have wiped every document's metadata in
  the tenant.** `replace_metadata` deletes before it inserts and its
  `document_id` predicate was the only thing scoping that delete; nothing
  exercised it. Found by reading the mutation campaign's survivors one at a
  time.
- **Five predicates that were the only guard on their behaviour**
  ([#218](https://github.com/sujanto-gaws/kelir/issues/218)) have tests that go
  red when they are defeated. One of the five turned out to be dead code and was
  deleted rather than pinned.

### Testing

- **A browser harness (`e2e/`).** Playwright drives a real deployment — the
  release images brought up by `deploy-local.sh` — through one full flow, and
  runs in CI as `End-to-end (browser)`. Not a released artefact, so it is not
  versioned with the product. A second flow, tenant creation, joined it.
- **Two security controls were accepted only after the defect was reintroduced
  and the test seen to fail** (coding standard §2.9): the administering-tenant
  check on the tenant routes, and the composite foreign key that refuses a
  cross-tenant role grant. Each test names its mutation in a comment.
- **The cross-tenant isolation test quarantined on decision D-7 now runs
  ([#204](https://github.com/sujanto-gaws/kelir/issues/204)).** **D-18**
  superseded D-7 inside the sprint that left the `#[ignore]` in place, and the
  condition the quarantine named — a token that can carry a tenant other than
  the default — was met by it. The test runs against a multi-tenant app with
  the foreign caller holding `identity:user:read`, so it reaches tenant scoping
  rather than stopping at the permission gate, which is what the quarantined
  body would have done. The suite reports **zero** ignored tests.
- **The predicates a repository writes as a second line of defence now have
  tests, and a rule that outlives them
  ([#206](https://github.com/sujanto-gaws/kelir/issues/206)).** Four predicates
  that were the only guard on their behaviour gained tests that go red when they
  are defeated — a form key being taken per tenant, a cleared numbering rule
  stopping, a numbering rule belonging to one tenant, and a starting sequence
  judged against its own bucket. The publish race that `AND status = 'DRAFT'`
  exists for is now arranged rather than raced for, by holding the row's lock in
  one transaction while the second statement blocks on it. Coding standard §2.5
  carries the rule for the next such predicate, §2.9 carries the three-move rule
  for tests over a shared resource, and sprint plan §2 names the per-sprint
  mutation campaign whose ratio the status report reports.

- **The Phase 4 exit demo is driven rather than described.**
  `e2e/tests/a-document-is-created-and-submitted.spec.ts` configures a type,
  creates a document from it, fills the form with live calculation, watches an
  unfinished submit refused, submits, sees the number, finds the document in the
  list, opens it and moves it through a transition. Eight browser flows now run
  against the release stack in CI.
- **The predicate-coverage ratio rose for the first time: 48%**, against 22%,
  37% and 65% for the three sprints before it. It did not rise by itself — the
  campaign was run twice and the first run's number was discarded, because five
  of its reds were one flaky test rather than the predicates being mutated.
- **A flaky test was found and repaired by the campaign it contaminated.** It
  asserted that every loser of a concurrent transition answered 409; a caller
  that acquires its connection after the winner commits reads the new status and
  is refused as an *illegal move* instead, which is equally correct. Six clean
  runs had not shown it.
- **Three second lines of defence are reached rather than commented**: an edit,
  a discard and a second submit each blocked by a submit that reached the row
  first, with the interleaving arranged rather than raced for.

### Known limitations

- **No Sprint 9 item is independently verified.** The sprint that closes this
  phase had one author, who built it, verified it and wrote its record. Every
  row of the [Sprint 9 status report](projects/status/10.%20Sprint%209%20Status.md)
  reads `author-verified` rather than Done, and
  [record 06](projects/verifications/06.%20Sprint%209%20Surface%20Verification.md)
  §1 states what that costs before it states anything else. An independent read
  of `modules/document/` is Sprint 10's first action.
- **Phase 4 ships its `Must` scope and none of its `Should` scope** — attachment
  and metadata rules (FR-DTYPE-005, 006), the document security level
  (FR-DTYPE-008), version history (FR-DOC-008), cancel-and-archive storage
  (FR-DOC-009, 010) and retention storage (FR-DTYPE-007). Decision **D-16**
  accepted that when it gave the phase a third sprint instead of a fourth.
  `documents.security_level` therefore exists in the column and **nothing reads
  it**: document visibility is tenant scope plus `document:read`, stated in full
  rather than inherited from a requirement that did not ship.
- **`PENDING_APPROVAL` and `ARCHIVED` are values nothing can reach.** The first
  belongs to the workflow Phase 5 builds; the second to FR-DOC-010. The legality
  table says so rather than leaving a reader to find out by trying.
- **`lock_linked_entity`'s facility arm is exercised by no test**, because no
  test links a document to a facility. The predicate is identical to the party
  arm's, which is held; the gap is named in record 06 §6 rather than left for
  the next campaign to find.
- **[#122](https://github.com/sujanto-gaws/kelir/issues/122) is still open.** The
  document list refuses a bad `page` inside the error envelope; the routes that
  answer outside it are unchanged.
- **No staging host and no production environment** (decision **D-9**). The
  release check runs against the Docker Compose stack built from the release
  images, which does not serve TLS — an IP address cannot be issued a
  certificate — so NFR-SEC-010 is not exercised by it.
- **Rolling back to `0.1.0` still needs manual work.** That binary predates
  `set_ignore_missing`. Rollback to `0.2.0` and later is rehearsed and works.

## [0.3.0] — 2026-08-24

Phase 3: a party is created and given the roles that make it a supplier, a
customer or an employee; facilities form a hierarchy that stays a tree; master
data moves through a governed lifecycle; and every change to it can be read back
off the record it happened to.

**This is the first release whose rollback was rehearsed and worked.** `0.1.0`
deferred the rehearsal and `0.2.0` failed it. The check was run here at the
sprint close rather than at the tag: the `0.2.0` image boots against this
release's schema and reaches `/health/ready`, which is what
`Migrator::set_ignore_missing(true)` was added for. Rolling back to `0.1.0`
still needs manual work and always will — see *Known limitations*.

**No action is required of a deployment.** The six new migrations apply at
startup. One permission rule narrowed (decision **D-12**, below), but nothing
except `ROLE-ADMIN` holds the permission it affects by default, so no existing
grant loses access.

### Added

- **Master-data schema (Database Schema §4).** `0008_master_data.sql` creates the
  whole master-data table group in one file — the party model, role types and
  party roles, the four role profiles, facilities, products, services and
  external source references — and adds the two foreign keys `0002` deferred
  until `mdm_parties` existed. Seeds the six system role types and the four
  `master-data:party:*` permissions, granted to `ROLE-ADMIN`.
- **Party master data (FR-MDM-001, FR-MDM-003).** `/api/v1/master-data/parties`
  creates, lists, reads, updates and soft-deletes parties. The payload is the
  `PartyAggregate` of architecture document 05: a person or a party group with
  its identifications, status history, relationships in both directions,
  classifications and contact mechanisms in one document. Create, update and
  delete are audited; a status change is audited as a status change rather than
  as an ordinary update.
- **Party roles and role profiles (FR-MDM-002).** A party is given a role, with
  its role-specific profile, through
  `PUT /api/v1/master-data/parties/{id}/roles/{roleTypeId}`; the same party can
  hold SUPPLIER and CUSTOMER at once without being stored twice. Assignment is
  idempotent — 201 the first time, 200 after, updating the assignment and its
  profile in place. Removing a role leaves the party and its other roles alone,
  keeps the assignment as history rather than erasing it, and closes the profile
  with it. Role types stay open: a tenant adds one by inserting a row, with no
  migration.
- **Role and profile data is separately permissioned.** A supplier profile
  carries a bank account number and a customer profile a credit limit, so the
  party aggregate omits `roles` and `profiles` entirely for a caller holding
  `master-data:party:read` without `master-data:party-role:read`. Absent means
  not visible; `[]` means the party holds no roles.
- **Role views (FR-MDM-002, FR-MDM-008).** `GET /api/v1/master-data/suppliers`,
  `/customers` and `/employees` list the parties holding that role, each row
  carrying the supplier, customer or employee number that makes it one — a
  supplier list without supplier numbers would be a party list with a filter on
  it. Search runs over the party code, the party name and the role number;
  `statusId`, `partyTypeId` and `roleStatusId` filter; paging is the standard
  envelope, with the page size clamped rather than refused. Removing a role
  takes the party out of the view while keeping the assignment as history.
  **No new permission:** a view requires both `master-data:party:read` and
  `master-data:party-role:read`, because a row is made of both surfaces and a
  view needing only one would be a way around the other.
- **Facility master data (FR-MDM-004).** `/api/v1/master-data/facilities`
  creates, lists, reads, updates and soft-deletes facilities — the last `Must`
  entity in the master-data epic and the only one that is not a party. A
  facility nests: `parentFacilityId` makes Building → Floor → Room a tree, and
  because a self-referencing column cannot express "and not one of its own
  descendants", the service walks up from the proposed parent and refuses a
  move that would close a loop. The walk is depth-bounded, so a cycle reaching
  the table some other way is a wrong answer rather than a request that never
  returns. A delete refuses while anything still sits under the facility rather
  than cascading — one call should not retire a hundred rows. `ownerPartyId`
  resolves to a live party in the tenant and is refused by name if it does not;
  `facilityTypeId` is a closed vocabulary in code, because the column carries no
  `CHECK` and would store anything; `address` reuses the `postalAddress` shape
  the party contact mechanisms already define. On an update, `parentFacilityId`
  and `ownerPartyId` tell an omitted field from an explicit `null` — without
  that a facility could be given a parent and never taken out from under it.
  `0010_facility_permissions.sql` seeds `master-data:facility:create`, `:read`,
  `:update` and `:delete`; no table was added, because `0008` already created
  `mdm_facilities`.

- **Master-data records move through a governance lifecycle (FR-MDM-007).**
  `record_status` had been a column since `0008` and nothing moved it: every
  party, facility, product and service sat at `DRAFT` and always would.
  `POST /api/v1/master-data/parties/{id}/transition` and the same route under
  `/facilities/{id}` now move it, against a legal set stated in one place
  rather than implied by match arms per entity — `DRAFT → ACTIVE → SUSPENDED
  → ACTIVE → INACTIVE → ARCHIVED`, with `ARCHIVED` terminal because an archive
  a record can leave is a filter rather than a decision. **Nothing reaches
  `PENDING_APPROVAL`**: it is the workflow's state (FR-MDM-010, Phase 5+) and
  a record put there today would await an approver that does not exist, which
  is the overstatement this change set out to remove rather than move one value
  over. A transition is not a field edit — it has its own permission
  (`master-data:record-status:transition`, seeded by
  `0011_record_status_permissions.sql`), its own audit action
  (`RECORD_STATUS_CHANGE`, distinct from the `STATUS_CHANGE` that
  `mdm_parties.status` uses), and neither update payload accepts
  `recordStatusId`. The write is conditional on the row still holding the
  status the move was checked against, so two concurrent transitions cannot
  both move a record away from the same state. `recordStatusId` is now readable
  on the party aggregate and on a facility; it was off the wire only because
  nothing could change it.
- **A master-data record's change history reads back (FR-MDM-009).**
  `GET /api/v1/master-data/parties/{id}/audit`, and the same route under
  `/facilities/{id}`. The *write* path shipped with #80's first endpoint —
  every create, update, delete, role assignment, role removal and lifecycle
  transition was already hash-chained into `audit_events`; what was missing was
  the ability to ask, which is what makes the requirement worth having. Oldest
  first, because the question is "how did this get here", paged in the standard
  envelope, with who, when, and both ends of what changed. **The surface does
  not leak what the aggregate withholds**: #81 keeps a party's roles and
  profiles from a caller without `master-data:party-role:read`, and a role
  assignment's audit record names the role type, so those rows are excluded in
  SQL — and excluded from `meta.total` with them, rather than leaving a page
  with holes in it. `previousHash` and `currentHash` are never selected:
  nothing verifies the chain until FR-AUD-003, and publishing it would let a
  client show "verified" beside a chain nobody checked. A sub-resource per
  entity rather than a module-wide feed, because "what happened to this
  supplier" and "what changed last week" are different questions and the second
  belongs to the audit module's own surface (FR-AUD-004, Phase 6).
  `0012_master_data_audit_permission.sql` seeds `master-data:audit:read` — a
  master-data row rather than the audit module's own `audit:read`, which is
  that module's to define when it has endpoints. It is not sufficient on its
  own: see **Changed** for the record's own read permission, which #136
  requires alongside it.
- **Master data has a screen (FR-MDM-008).** `/master-data/parties` and the
  three role views, as **one component over four endpoints** — the backend
  shaped the role-view row so a client rendering all three needs one component
  and not three, and this is that decision honoured. **The server paginates and
  the server filters**: search, the three filters and the page all go on the
  wire, and nothing fetches a population and narrows it locally, which is the
  failure FR-MDM-008 and NFR-PERF-002 exist to prevent. **The URL is the
  state** — page, search and filters live in the query string, so a filtered
  list can be linked to and survives a reload. Loading, failed and empty are
  three states and not two: a screen that showed "nothing matches" over a
  failed request would be lying about the data. The pager trusts the page size
  the server says it used rather than the one it asked for, because the backend
  clamps rather than refuses. A caller holding `master-data:party:read` without
  `master-data:party-role:read` gets the Parties tab and no others — the
  permitted subset, rather than three tabs that can only answer 403. The
  `/parties` list offers no search or filter controls at all, because its
  endpoint accepts none and a control that silently did nothing would be worse
  than its absence. First frontend feature since Phase 2, and the screen the
  `v0.3.0` demo is shown from.
### Fixed

- **An added migration did not rebuild the binary that embeds it.**
  `sqlx::migrate!("./migrations")` reads the directory at compile time and
  nothing declared it a build input, so on an incremental build `db.rs` kept the
  previous set: `0013` was on disk, applied by nothing, and every test still
  passed except the one that counts. `build.rs` now emits
  `cargo:rerun-if-changed=migrations`. CI never saw it — it builds from cold —
  which is exactly why it survived to be found by hand.
- **An update's audit record stated the request rather than the change, and
  reported untouched fields as cleared (#135).** Every field of an update
  request is optional — that is what makes a partial update partial — so a field
  the caller never mentioned serialised as `null`, and `new_value` was built
  from the request. Changing only a facility's address produced a record whose
  `newValue` said the name and the facility type had been cleared; both were
  still there, and the address, the only thing that had actually changed, was in
  neither half. `oldValue` came from the row, so the two halves were not even
  descriptions of the same thing.

  **Both halves now come from the row** — read before the write, read again
  after — **and only the fields whose value moved are recorded.** A field that
  did not move is absent from both halves, which is also what restores the
  distinction `Option<Option<String>>` exists for: an omitted `parentFacilityId`
  leaves the column alone and says nothing in the record, while an explicitly
  cleared one moves to `null` and is recorded as such. The two were
  indistinguishable before, so the trail could not tell a facility taken out
  from under its parent from one whose parent was never mentioned. `address` and
  `additionalAttributes` are covered for the first time; they are updatable and
  had never appeared on either side. A `CREATE` record likewise reads its values
  off the stored row, which differs from the request wherever a name was
  trimmed.

  **This was never a Sprint 6 regression.** `update_party` has had the same
  shape since #80, with the same symptom — changing only a description reported
  `externalId` and `statusId` as cleared — and #98 copied a pattern that was
  already there. Both surfaces are fixed together. The party aggregate's
  members (person, group, identifications, relationships, classifications,
  contact mechanisms) are still absent from the record: they are replaced
  wholesale by their own statements, they have never been recorded, and what a
  *replacement of a list* means as a before and an after is a wider question
  than this one.

  The shared piece is `modules::audit::ChangeSet`, beside `AuditEntry`, because
  every module that audits a partial update meets the same problem. Five tests,
  each seen to fail against the code before this change (§2.9), and the failure
  output of each is the symptom the issue describes.
- **Eight predicates were exercised by no test, including the facility
  transition's compare-and-swap (#139).** The third of these in three sprints,
  after #106 and #121, and found the same way: of 48 mutations over the Sprint 6
  surface, 17 came back green. The sharpest was `move_record_status`'s
  `record_status = $3` on the **facility** statement — the whole of FR-MDM-007's
  concurrency design. Removing it from the party statement turns the
  two-concurrent-transitions test red; removing it from the facility statement
  changed nothing, because `transition()` is one service function over a `match`
  with one statement per entity and every test that exercised a *statement*
  rather than the machine happened to use a party. Thirteen passing tests, half
  the file's own statements untouched.

  Nine tests close the eight: the facility compare-and-swap asserted against the
  repository so the property is deterministic rather than reproduced-sometimes,
  twenty rounds of concurrent facility transitions beside it, a foreign
  *facility* where the existing tenant test inserts a foreign party, a retired
  party refused by the lifecycle read and another refused by the lifecycle
  *write* — the window a delete lands in between the two statements, which no
  route-level test can open on purpose. On facilities: a retired facility leaves
  `meta.total` and not only the page, a retired facility cannot be named as a
  parent, and neither a retired parent nor a retired owner is shown as one, the
  last two written directly into the table because nothing can reach that state
  through the API any more. Seven of the eight mutations are now red.

  **The eighth changed category rather than being covered.**
  `find_facility_id_by_code`'s soft-delete predicate is no longer isolable: since
  #137 its only caller re-reads the parent under the hierarchy lock before
  pointing at it, so dropping the predicate produces the same 422 naming the same
  field, one guard later. Confirmed by removing both and watching the test fail.
  A fix made a predicate redundant, and the mutation that used to prove the
  predicate now proves the fix.

  No product behaviour changed. Both test modules now record which predicates no
  fixture can isolate and why, so the next reader does not file the gap a fourth
  time.
- **No Sprint 6 route reached the OpenAPI document (#138).** Nine handlers —
  the five facility routes, both lifecycle transitions and both change-history
  routes — carried `#[utoipa::path]` annotations that nothing collected, because
  `utoipa` publishes only what `paths(...)` lists and none of them was listed.
  They compiled, routed and served traffic while existing for no client
  generated from the spec, and nothing warned: an unreferenced annotation is not
  an error. The published document listed 22 paths and now lists 28, with
  `Facility`, `CreateFacilityRequest`, `TransitionRequest`, `AuditRecord` and
  the rest of their schemas alongside. Definition of Done §2 requires "API
  changes reflected in OpenAPI", so #98, #99 and #100 had not met it.

  **What let it stand for a sprint was the test.** `the_openapi_document_lists_every_party_route`
  asserted this property by naming eleven party routes, and it passed throughout
  — a checklist of routes has the same failure mode as the list it is checking,
  and both have to be remembered. It is replaced by a test that names none:
  `every_annotated_route_reaches_the_document` scans the source for
  `#[utoipa::path]` annotations and for `.route(` literals, and asserts every
  annotation reaches the document and every served route carries an annotation.
  Both directions were seen to fail — the first against the nine unregistered
  handlers, the second against a route literal with no annotation to match.
  What remains of the party test is what only it can assert: the query
  parameters the role views publish, and the aggregate's response shape.
- **A facility hierarchy could be made cyclic two different ways, and the module
  said it could not (#133, #134).** `parent_facility_id` is a self-reference, so
  the service walks up from the proposed parent and refuses a move that would
  close a loop — but the walk ran on the pool and the write followed it, which
  is check-then-act. Two callers each walked a path the other was about to
  change, both were told the move was legal, and the pair closed a loop neither
  could see alone: reproduced in 18 of 20 rounds. Row locks do not close it,
  because two re-parentings can form a loop while touching four different
  facilities and each caller's own row and its proposed parent are then disjoint
  sets. The check and the write it guards are now one transaction, serialised
  per tenant by an advisory lock; re-parenting a facility is a rare
  administrative act, so taking it one at a time costs nothing measurable and is
  correct without an argument about which rows to lock.

  The second route needed no concurrency at all. Nothing limits how deep a
  hierarchy may be built, and past the walk's depth bound the answer was a
  *prefix* of the ancestor path — so the root was simply not in it, "is this
  facility an ancestor?" answered no about one that was, and moving a root under
  its own descendant returned `200 OK`. The bound existed to survive a cycle
  that reached the table some other way; it had become a way to create one. The
  walk now reports that it stopped early, and a move that cannot be verified is
  refused with `422 TOO_DEEP` naming `parentFacilityId` rather than allowed.
  Both were found by the [Sprint 6 verification pass](projects/verifications/03.%20Sprint%206%20Surface%20Verification.md).
- **Deleting a facility could race a child being created under it (#137).** The
  no-cascade refusal — *this facility still has children, decide what happens to
  them* — counted children on the pool and deleted afterwards, while a create
  resolved its parent on the pool and inserted afterwards. A create that
  resolved the parent a moment before the delete landed produced a live facility
  under a deleted one in 19 of 20 rounds, and nobody decided it: the delete
  answered 204, the create answered 201, and the decision the refusal exists to
  force was never put to anyone. The failure also hid, because both reads join
  the parent on `deleted_at IS NULL` and report the dangling reference as no
  parent at all — the row looks like a root while its column still names a
  retired facility. The count and the delete are now one transaction under the
  same per-tenant lock a re-parenting takes, and a create or a re-parent re-reads
  the parent under that lock before pointing at it. A parent retired in the
  meantime is the same `422` naming `parentFacilityId` that an unknown one gets,
  because from the caller's side the two are indistinguishable and neither is a
  conflict they can resolve.

- **Deleting a party burned the supplier, customer or employee number it held,
  permanently (#103).** `delete_party` soft-deleted only the `mdm_parties` row,
  and the unique indexes on those numbers are partial on `deleted_at IS NULL` —
  so the profile kept the number while no route could reach it to release it
  (`remove_role` refuses at the party lookup). The party code *was* released, so
  a re-created party could take the old code and then be refused its old number.
  The delete now closes the party, its live roles and its profiles in one
  transaction, keeping them as closed history rather than erasing them.
- **Two concurrent role assignments left the party holding one role twice
  (#105).** `assign_role` read whether the party already held the role on the
  pool and then opened a transaction to act on what it read — check-then-act
  across a connection boundary. The database did not catch it either:
  `uq_mdm_party_roles_party_id_role_type_id_starts_at` includes `starts_at`, so
  two inserts with different `fromDate` do not collide. Reproduced 28 times in
  30. For the profiled roles it surfaced instead as a spurious
  `409 That profile number is already in use` on a request that did nothing
  wrong. The party row is now locked for the transaction that writes, so the
  second request reads what the first wrote. The same lock closes a second
  race: a party deleted mid-assignment no longer ends up holding a live role.
- **Assigning a role handed back every profile the party held, without
  `master-data:party-role:read` (#104).** `PUT .../roles/{roleTypeId}` answered
  with the whole role collection while requiring only
  `master-data:party-role:assign`, so a caller who could write a role could read
  the bank account and the credit limit that permission was introduced to gate —
  the aggregate one URL away withholds both. The route now answers with the
  assignment it wrote. A caller who wants the profiles asks `GET .../roles`,
  under the permission that governs them.
- **Ten concurrent role assignments deadlocked the endpoint (#118).** The fix
  for #105 opened the transaction before calling `resolve_profile_references`,
  which runs on the pool — so a request held one connection for its
  transaction and then asked for a second while still holding the first. At the
  pool ceiling of ten, ten concurrent assignments carrying a profile that names
  a department or another party waited on connections held by each other,
  stalled for the five-second acquire timeout and all answered 500. A
  self-deadlock rather than contention: nothing was waiting on the database.
  The references are now resolved before the transaction opens, where
  `create_party` and `update_party` already resolve theirs, so the request
  takes one connection at a time. The party is looked up ahead of them so that
  a request aimed at a party that does not exist is still answered with that
  rather than with which of its profile references was wrong; the locked
  lookup inside the transaction remains the authority. Coding standard §2.5
  now carries the rule this broke.
- **Four tenant and soft-delete predicates were exercised by no test (#121).**
  The direct successor to #106, found the same way: of 25 mutations over the
  party and role-view surface, four came back green. `soft_delete_party`'s
  tenant predicate is the only cross-tenant guard on `DELETE /parties/{id}` —
  the route does not go through `find_party` first — and nothing had ever
  written a cross-tenant write. The role view's own `p.deleted_at IS NULL` was
  masked by #113: the test that covers it deletes through the API, which since
  #113 closes the party's roles as well, so the role predicate absorbed the
  mutation. The other two, `find_party_role` and `soft_delete_party_roles`,
  were added *by* the fixes for #104 and #103, whose mutation runs were aimed
  at the defects they were closing rather than at the queries they were
  introducing. No product behaviour changed for three of them. The fourth did:
  `find_party_role` looked its row up again by
  `(tenant_id, party_id, role_type_code)`, which matches one row only because
  of the tenant predicate — dropping it made the query match two and
  `fetch_optional` return an unspecified one, so no test could pin it without
  asserting on undefined behaviour. The assign route now reads its answer back
  by the assignment's own primary key, which cannot be ambiguous, and
  `insert_party_role` returns the id it wrote. The read-back also moves inside
  the transaction, so the route answers with the row as this call left it.
- **Four tenant and soft-delete tests asserted a query they never exercised
  (#106).** No product behaviour changed: the queries were already scoped, and
  nothing in CI would have noticed them becoming unscoped. Two list tests
  checked only `meta.total`, which `count_parties` produces, while the rows come
  from `list_parties` — under a mutation that dropped the soft-delete filter the
  deleted party came back in `data` and the test still passed, leaving the
  module's highest-traffic read with no tenant or soft-delete coverage at all.
  Two more put their party in *another* tenant, so every route refused at the
  `find_party` gate and nothing downstream ran; the gate absorbed six mutations
  beneath it. The tests now assert the rows as well as the count, and the
  child-query probes keep the party in the caller's own tenant and point its
  child rows at a foreign tenant instead, so the query under test is the only
  thing left standing.

### Changed

- **A record's change history now requires the record's own read permission as
  well as `master-data:audit:read` (#136, decision D-12).**
  `GET /parties/{id}/audit` needs `master-data:party:read` alongside it and
  `GET /facilities/{id}/audit` needs `master-data:facility:read`. A record's
  `oldValue` and `newValue` **are** the record's own field values — the party
  code, its type, its status, a facility's name and both its references — so a
  caller holding only `master-data:audit:read` was refused at
  `GET /parties/{id}` and answered at `GET /parties/{id}/audit` with the same
  values. The surface already applied that reasoning to the role half of the
  same list, and #97 stated it in so many words for the role views: a row made
  of two surfaces must not be reachable through one of them.

  The previous rule was deliberate and tested, so this is a decision revisited
  rather than a slip; **D-12** records why it went the other way and what the
  alternative was. `master-data:party-role:read` still decides whether the role
  records are in the page, unchanged. Nothing but `ROLE-ADMIN` holds
  `master-data:audit:read` by default, so no seeded grant loses access.
  `0013_master_data_audit_permission_scope.sql` rewrites the catalogue row's
  description to say what the permission grants, and both `403` descriptions in
  the OpenAPI document name both permissions.
- The planned migrations shift down once more:
  `0013_master_data_audit_permission_scope.sql` took the next free number, so
  RAD is now `0014_rad.sql` and the plugin migration `0022_plugin.sql`. Nothing
  merged was renumbered; the Database Schema mapping table is the sequence and
  carries the correction, along with the System Design Document's file listing
  and its one inline forward reference.
- **`PUT /api/v1/master-data/parties/{id}/roles/{roleTypeId}` answers with the
  role assignment rather than with the party's whole `roles` and `profiles`
  collection**, as part of the fix above. Nothing consumed the old shape — the
  party surface has not been released — so this is a narrowing of an unreleased
  contract rather than a break.
- **The three master-data files past ~1000 lines are split (#112).** No
  behaviour change and no test edited — that is the acceptance criterion, and
  a split that needed a test changed would not be one. `service.rs` becomes a
  directory beside `domain/` and `repository/`, which were already directories;
  `domain/party.rs` sheds its validation rules and `repository/party.rs` its
  child-collection queries. Every file in the module is now under 900 lines.
  Each layer re-exports flat, so `service::create_party`, `repo::find_party`
  and `domain::PartyAggregate` all still name what they named before.
- The planned migrations shift down three times more:
  `0010_facility_permissions.sql`, `0011_record_status_permissions.sql` and
  `0012_master_data_audit_permission.sql` each took the next free number, so
  RAD is now `0013_rad.sql` and the plugin migration `0021_plugin.sql`. Nothing merged was renumbered; the Database Schema mapping
  table is the sequence and carries the correction, along with the two inline
  forward references that named the old numbers.
- The planned migrations shift down by one: `0009_party_role_permissions.sql`
  took the next free number, so RAD is now `0010_rad.sql` and the plugin
  migration `0018_plugin.sql`. Nothing merged was renumbered. Four inline
  forward references in the Database Schema were already pointing at the wrong
  migration and are corrected rather than mechanically bumped.
- Bounded string columns in Database Schema §4 take a `§1.3.1` length instead of
  `TEXT`. The section had `status VARCHAR(40)` beside `party_type TEXT`, and six
  of the affected columns sit inside unique indexes — the failure
  `0004_string_lengths.sql` was written to fix. Applied at `CREATE TABLE` time,
  so no existing table is rewritten; recorded as §14 deviation #15.

### Known limitations

- **One tenant per deployment.** `tenant_id` scopes every read, but nothing
  resolves a tenant per request, and the backend refuses to start with
  `KELIR_MULTI_TENANT` set rather than serving a sign-in nobody can complete
  (decision **D-7**). Tenant management and the roles-across-tenants question
  (#65) are unscheduled together under **D-13**.
- **Rolling back to `0.1.0` still needs manual work.** That binary predates
  `set_ignore_missing`, so it cannot start against a database carrying
  migrations it does not know. Rollback to `0.2.0` and later is rehearsed and
  works.
- **No staging host and no production environment** (decision **D-9**). The
  release check runs against the Docker Compose stack built from the release
  images, which does not serve TLS — an IP address cannot be issued a
  certificate — so NFR-SEC-010 is not exercised by it.
- **The audit hash chain does not cover the values a record reports** (#145).
  `old_value`, `new_value` and `created_at` are outside `chain_hash`, so a
  record's payload can be rewritten without breaking the chain. Nothing verifies
  a chain yet; the fix is argued for before FR-AUD-003 builds anything that does.
- **Six `Should` findings stay open** on the Phase 3 milestone (#107, #108,
  #109, #115, #119, #120). None gates this release; each is deferred by name in
  the sprint plan.
- **Products and services** (FR-MDM-005/006) and **external source references**
  (FR-MDM-011) have tables and no surface — `Should`, and unscheduled until a
  consumer needs them.

## [0.2.0] — 2026-08-20

Phase 2: the application signs in, an administrator manages users and roles, and
every identity route is enforced server-side against its own permission.

**Staging is not verified, and rolling back to `0.1.0` still needs manual work.**
`kelir-staging-01` is still unprovisioned, so release checklist item 7 is
outstanding for the second release running. Item 2, N−1 compatibility, was
rehearsed for the first time at this release and failed; the cause is fixed here,
but the fix cannot reach `0.1.0`, which was tagged without it — see *Known
limitations*. Treat `0.2.0`, like `0.1.0`, as cut rather than proven.

### Added

- **Authentication (FR-AUTH-001..005).** Password sign-in with Argon2id hashing,
  JWT access tokens and rotating refresh tokens; logout, `/auth/me`, refresh and
  change-password. Reuse of a rotated refresh token is detected and revokes the
  family. Sign-in resolves its tenant from deployment config (FR-IDM-009,
  single-tenant default).
- **Identity administration (FR-IDM-001..005, 007).** User and role CRUD,
  role assignment, active/inactive status, and the role–permission editor, with
  Vue screens over all of it.
- **Server-side authorization (FR-IDM-005, FR-API-008).** An `Authenticated`
  extractor on every protected route and a `module:resource:action` permission
  named by each service function. Matching is exact — a prefix never grants a
  longer permission.
- **First-run bootstrap.** One administrator is created at startup when `users`
  is empty, once, under an advisory lock, holding the same password rules the
  API enforces and required to change it at first sign-in.
- **Authentication rate limiting and account lockout (NFR-SEC-008).** Ten failed
  attempts per address per minute, then a fifteen-minute block; five failed
  logins lock the account for fifteen minutes. The address is taken from the
  socket unless the deployment declares how many proxies sit in front.
- **Audit trail for identity and authentication.** Sign-in, sign-in failure,
  password change, and every identity write, hash-chained per tenant.
- **Integration test harness.** A private, freshly migrated PostgreSQL database
  per test, driving the real router over the real state. It cannot silently
  skip: a missing database fails as a harness error, not a passed test.

### Fixed

- The login rate limit keyed on a caller-supplied `X-Forwarded-For`, so it was
  evadable by rotation and could be aimed at a third party's address (#54), and
  it covered only `/auth/login` (#56).
- The account lockout was permanent, against a requirement baselining fifteen
  minutes. Five wrong passwords against a known username left an account
  unusable, and a single-administrator deployment unadministrable, with no
  in-product recovery (#55).
- The first-run bootstrap was not one-shot against a soft-deleted administrator,
  its password bypassed the validation every API-set password gets, and it never
  set `must_change_password` (#57).
- A transport failure cleared the browser session, and a cross-tab token refresh
  tripped replay detection and signed both tabs out (#66).
- Bounded string columns carried no explicit lengths, so an oversized value
  succeeded or failed depending on how compressible it was.
- The startup migrator refused to run against a database holding migrations it
  did not recognise, so a redeployed previous image could not start — rollback
  was impossible without editing `_sqlx_migrations` by hand. Unknown *newer*
  migrations are now tolerated; an edited migration is still refused by
  checksum (#76).

### Changed

- **FR-IDM-004 narrowed** from "manage permissions" to maintaining the permission
  catalogue that authorization checks resolve against. The catalogue is
  system-defined — seeded by migration, extended at plugin-installation time —
  because a permission is an identifier the code checks: a row an administrator
  invents is inert, and a check whose row is deleted becomes ungrantable. The
  administrative surface is role–permission mapping (FR-IDM-005). SRS v0.6,
  decision D-6.
- Migration numbering shifted twice as unplanned migrations landed ahead of
  master data. The mapping table in the Database Schema is authoritative.

### Known limitations

- **Rolling back to `0.1.0` still requires manual database work**, despite the
  migrator fix above. The `0.1.0` binary was tagged without it, so it refuses to
  start against a `0.2.0` database (`migration 2 was previously applied but is
  missing in the resolved migrations`). The *schema* is N−1 compatible — every
  change is additive and the `0.1.0` code compiles and queries against it — so
  the obstacle is migration bookkeeping, not the columns. Recovery is to delete
  the rows above the old version's highest migration from `_sqlx_migrations`
  before starting the old image. Rollback from the *next* release needs none of
  this.
- **Staging is still unprovisioned** (#12), so nothing here has run anywhere but
  a developer machine and CI.
- **Multi-tenant mode is not usable from the UI.** Enabling
  `KELIR_MULTI_TENANT` makes sign-in impossible, because the login form has no
  tenant field (#67). The single-tenant default is the supported configuration.
- Forgot/reset password over email, delegation, department and position
  management, and tenant management are Phase 2 scope that moved to Sprint 5.
- Request payloads ignore unknown fields, so a misspelled property is silently
  dropped rather than rejected (#62).

## [0.1.0] — 2026-08-12

First tagged release: the Phase 1 skeleton — a backend that serves and migrates,
a frontend shell that talks to it, and the means to deploy both.

**This release has not been verified on staging.** The environment is defined and
tested locally but not yet provisioned, so release checklist item 7 is
outstanding. Treat `0.1.0` as cut, not proven.

### Added

- **Backend API.** Axum service under `/api/v1` with the standard response
  envelope (`{success, data}`, `{success, data, meta}`, `{success: false, error}`)
  and a central `AppError` mapping failures to stable machine-readable codes.
  Pagination is available to every list endpoint, clamped so a caller cannot
  request an unbounded scan.
- **Operational endpoints.** `/health`, `/health/live`, `/health/ready` and
  `/version`. Liveness never touches a dependency; readiness reports `503` when
  the database is unreachable, so a load balancer drains the instance instead of
  the orchestrator killing it.
- **Database.** SQLx pool and migration runner; migrations apply at startup.
  `0001_core.sql` creates `tenants` and `system_settings` and seeds the reserved
  system tenant.
- **Configuration.** `KELIR_*` environment loading with typed environments.
  `KELIR_JWT_SECRET` has no default, and staging and production refuse the
  development placeholder.
- **OpenAPI.** Generated document at `/api/docs/openapi.json`, never hand-edited.
- **Frontend shell.** Vue 3 application with navigation, a dark theme, lazy
  routes and a Pinia store; a login page (presentation only until Phase 2); and
  the Tailwind CSS v4 plus shadcn-vue baseline.
- **Typed API client.** Unwraps the response envelope so callers receive `data`,
  and normalises every failure — HTTP, network, timeout, malformed body — into an
  `ApiError` carrying the backend's code and JFSS validation details.
- **Deployment.** Multi-stage release images for both stacks; a staging stack
  behind Caddy serving one origin with automatic TLS; `provision-ubuntu-24.sh`
  for a fresh Ubuntu 24.04 host, including PostgreSQL, firewall and daily
  backups; `deploy.sh` and `deploy-local.sh`, the latter deploying to an IP for
  testing before a tag exists.
- **CI.** Formatting, clippy, tests and builds for both stacks, plus commit
  message validation on pull requests.
- **Documentation.** The full set — requirements, architecture, design, database
  schema, the JSON standards family, engineering standards, and an installation
  and deployment guide.

### Changed

- Renamed every `BHUVARLOKA_*` environment variable to `KELIR_*`.
- Compose host ports are configurable through `KELIR_*_PORT`, so the stack can
  run alongside other projects.

### Fixed

- The backend served nothing: `main.rs` printed one line and exited, so the
  compose stack came up without an API.
- Compose wrote into the host's `node_modules` and `target/`, leaving the working
  tree dirty after every run.
- The frontend could not reach the backend at all — no CORS layer existed, so the
  browser refused every response.

### Removed

- Eleven placeholder migrations (`0002`–`0012`). SQLx records a checksum per
  applied migration, so an empty migration applied now would have refused to run
  once its real DDL was written. Each phase adds its migration when it writes it.

### Known limitations

- No authentication. The login page does not sign in; identity arrives in Phase 2.
- No business endpoints. `/api/v1` is mounted and empty.
- No production environment, image registry, or rehearsed database restore.

[Unreleased]: https://github.com/sujanto-gaws/kelir/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v1.1.0
[1.0.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v1.0.0
[0.9.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.9.0
[0.8.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.8.0
[0.7.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.7.0
[0.6.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.6.0
[0.5.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.5.0
[0.4.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.4.0
[0.3.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.3.0
[0.2.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.2.0
[0.1.0]: https://github.com/sujanto-gaws/kelir/releases/tag/v0.1.0
