# Plugin Manifest Schema Specification (PMS)
**Version:** 1.1.0
**Status:** Draft Standard
**Target Stack:** Rust (Plugin Loader / Registry), Plugin Authors
**Last updated:** 2026-12-21

---

## 1. Introduction

The Plugin Manifest Schema Specification (PMS) defines the structure of `plugin.json`, the manifest every Kelir plugin ships at its package root ([architectures/04](../architectures/04.%20Kelir%20Plugin%20and%20Extension%20Management%20Concept.md) §6–7). The manifest is the **complete declaration of what a plugin is and may do**: identity, compatibility, entrypoints, the definitions it ships and the ones it uses, requested permissions, extension point registrations, lifecycle hook handlers, event subscriptions, settings schema, dependencies, and integrity data.

**1.1.0** lets a package be **configuration-only**: forms, workflows, document types, lists and menus listed in `definitions`, with no code and no `entrypoints`. It adds `externals`, makes `checksum` required of a built package rather than of every manifest, and defines how the checksum and the signature are computed (§2.1). Every manifest valid under 1.0.0 is valid under 1.1.0 ([ADR-0055](../architectures/adr/0055.%20A%20Plugin%20Package%20May%20Be%20Configuration-Only,%20Listing%20Its%20Definitions%20by%20Kind%20and%20Key.md)).

The plugin loader validates the manifest against this specification during discovery — a plugin whose manifest does not validate MUST NOT progress past the `DISCOVERED` state to `VALIDATED` (architectures/04 §4.3). The accepted manifest is stored verbatim in `plugin_versions.manifest_json` ([Database Schema](../design/02.%20Database%20Schema.md) §13.2); on enable, its `hooks` and `events` entries are materialized into `plugin_hooks` and `plugin_events`.

### 1.1 Core Philosophy

- **Declare Everything, Grant Explicitly:** A plugin can only do what its manifest declares, and only after an administrator grants the declared permissions. Undeclared capability use is a runtime security error.
- **One Hook Contract:** Hook handler declarations use the Hook Registration Entry of the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) — the same shape as document type configuration and JWSS `guards`/`actions`, so a handler moves between surfaces without rewriting.
- **Immutable per Version:** A manifest describes exactly one plugin version. Changing anything means publishing a new version with a new checksum.
- **Settings as Schema:** Plugins never define settings tables; they declare a `settingsSchema` and the platform stores, validates, and encrypts values (`plugin_settings`, architectures/04 §4.7).

### 1.2 Definitions

| Term | Definition |
| :--- | :--- |
| **Manifest** | The `plugin.json` document at the plugin package root. |
| **Plugin Id** | Kebab-case unique identifier (`contract-management`); doubles as the `plugin_code` registry key. |
| **Pseudo-Plugin** | A built-in core capability addressable as a dependency (`document-core`, `workflow-core`). Never installed; always version-matched against the platform. |
| **Extension Point** | A named registration slot (backend `register_*`, frontend kebab-case slot) from the catalogue of architectures/04 §4.6 / §5.3. |
| **Entrypoint** | The executable artifact reference per side. v1 backend entrypoints reference compiled-in Rust crates; Phase 3+ MAY reference `.wasm` artifacts. |
| **Definition** | A form, workflow, document type, list or menu the package ships as a JSON file, named in `definitions` by kind and key (§3.1). |
| **Configuration-Only Package** | A package whose manifest lists at least one definition key and declares no `entrypoints`. |
| **External** | A definition the package references and does not own, named in `externals` (§3.2). |
| **Working Copy** | A package's files as its author edits them, before they are built. Its manifest MAY omit `checksum`, unless it carries `signature` (§2.1; added 2026-12-20, R-2). |
| **Built Package** | The package as handed to an installer. Its manifest MUST carry `checksum` (S16). |

### 1.3 Conformance

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**, **MAY**, and **OPTIONAL** are to be interpreted as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

An implementation is **conformant** if it:

1. Accepts every manifest that validates against the PMS Meta-Schema for its declared `manifestVersion`, and rejects every one that does not.
2. Enforces every install-time rule of Section 8 before the plugin reaches `VALIDATED`.
3. Registers at enable time exactly the hooks, events, and extension points the manifest declares — no more, no fewer.
4. Refuses at runtime any capability use not covered by a declared **and granted** permission.

Where this document and the Meta-Schema disagree, **the Meta-Schema is normative**.

---

## 2. Root Schema Structure

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `manifestVersion` | `string` | Yes | The PMS specification version this manifest conforms to (~~`"1.0.0"`~~ `"1.0.0"` or `"1.1.0"`). ~~A validator for the 1.x line MUST reject a different major version.~~ A reader MUST refuse a different major version, and a minor newer than the newest it supports, before validating (S1); it validates the manifest against the meta-schema of the manifest's own minor (restated 2026-12-19, [#1141](https://github.com/sujanto-gaws/kelir/issues/1141)). Distinct from `version`, which is the plugin's own version. |
| `pluginId` | `string` | Yes | Kebab-case, globally unique (`contract-management`). Pattern `^[a-z][a-z0-9-]*$`, max 60. |
| `name` | `string` | Yes | Display name. |
| `version` | `string` | Yes | The plugin's own version, strict semver (`1.0.0`). |
| `publisher` | `string` | Yes | Publisher display name. |
| `category` | `string` | Yes | Enum: `FEATURE`, `DOCUMENT_TYPE`, `WORKFLOW`, `MASTER_DATA`, `INTEGRATION`, `UI`, `FORM_FIELD`, `REPORT`, `NOTIFICATION`, `AUTH`, `STORAGE`, `COMPLIANCE`, `THEME`, `LOCALIZATION`. |
| `description` | `string` | No | — |
| `kelirVersion` | `string` | Yes | Semver range of compatible platform versions (`">=1.0.0"`). |
| `entrypoints` | `object` | ~~Yes~~ Conditional | Section 3. At least one of `backend` / `frontend`. REQUIRED unless some kind in `definitions` holds at least one key (restated 2026-12-19, #1141). |
| `definitions` | `object` | No | Section 3.1. The definitions the package ships, as arrays of keys by kind. *(1.1.0)* |
| `externals` | `array` | No (default `[]`) | Section 3.2. Definitions the package references and does not own. *(1.1.0)* |
| `permissions` | `array` | No (default `[]`) | Requested permission codes (Section 4). |
| `extensionPoints` | `array` | No (default `[]`) | Extension point names the plugin registers into (Section 5). |
| `hooks` | `array` | No (default `[]`) | Lifecycle hook handler declarations (Section 6.1). |
| `events` | `array` | No (default `[]`) | Platform event subscriptions (Section 6.2). Empty or absent in a configuration-only manifest (S6; added 2026-12-20, R-2), and in any manifest that declares no `backend` entrypoint (S6; added 2026-12-21, R-3). |
| `settingsSchema` | `object` | No (default `{}`) | Map of setting key → Setting Declaration (Section 7). |
| `dependencies` | `array` | No (default `[]`) | `{ pluginId, version }` pairs; `version` is a semver range. May reference pseudo-plugins. |
| `migrations` | `array` | No (default `[]`) | Ordered migration identifiers (`NNNN_snake_case`) shipped under `migrations/` in the package. |
| `assets` | `object` | No | `{ "icon": path, "logo": path }` — package-relative paths. Absent in a configuration-only manifest (S6; added 2026-12-20, R-2). |
| `checksum` | `string` | ~~Yes~~ Conditional | `sha256:`-prefixed digest of ~~the package content (manifest excluded)~~ the package's files, the manifest included, computed as §2.1. OPTIONAL in a working copy that carries no `signature` (§2.1; added 2026-12-20, R-2); REQUIRED in a built package (S16) (restated 2026-12-19, #1141). |
| `signature` | `string` | No | Publisher signature over the checksum, computed as §2.1 (the method added 2026-12-19, #1141). REQUIRED for non-official plugins on installations that enforce signing. Refused in a manifest that carries no `checksum` (S5, §2.1; added 2026-12-20, R-2). |

### 2.1 Checksum and Signature

**The checksum** is [KARF](https://github.com/sujanto-gaws/kelir-studio/blob/main/docs/schema/Application%20Repository%20Format.md) R-31's, with the manifest added ([ADR-0055](../architectures/adr/0055.%20A%20Plugin%20Package%20May%20Be%20Configuration-Only,%20Listing%20Its%20Definitions%20by%20Kind%20and%20Key.md) §2). It is computed over a listing with one line per file in the package, `plugin.json` included:

```text
<lowercase hex SHA-256 of the file's bytes>  <path relative to the package root>\n
```

- Two spaces separate the digest from the path, whose separators are `/` (R-31). Lines sort by path in byte order, not by a locale's collation (R-31), and `plugin.json`'s line sorts with the others rather than being appended. The checksum is `sha256:` followed by the lowercase hex SHA-256 of the listing's UTF-8 bytes.
- **`plugin.json`'s line hashes the manifest, not its bytes**: its digest is the lowercase hex SHA-256 of the UTF-8 bytes that the JSON Canonicalization Scheme ([RFC 8785](https://www.rfc-editor.org/rfc/rfc8785)) yields for the stored manifest with exactly the two top-level members `checksum` and `signature` removed. Nothing else is removed, so a nested member of either name stays, and nothing is added: no default is filled in. Whitespace and key order in the stored file do not change it, and every other property, `permissions`, `hooks` and `kelirVersion` among them, is covered.
- The format is `sha256sum`'s (R-31), so standard tools check every line but the manifest's. R-31 says no more about which files a package holds or how a path is written; the rulings ~~and the open points~~ below say what that leaves (struck 2026-12-21, R-3: no point is open).

**The signature** is KARF R-32's: a [minisign](https://jedisct1.github.io/minisign/) Ed25519 signature over the UTF-8 bytes of the whole `checksum` string, its `sha256:` prefix included, stored as the base64 of the minisign signature file. Its trusted comment is `pluginId=<pluginId> version=<version>` (R-32). A verifier MUST check, beside the signature, that the trusted comment names this manifest's `pluginId` and `version`. Which public keys an installation trusts is outside this specification.

S5 applies both methods at install. **A refusal this section states is an ERROR under S5**, and the rule on a configuration-only package's entries is also S13's (added 2026-12-20, [#1182](https://github.com/sujanto-gaws/kelir/issues/1182)); a ruling of R-2's or R-3's, below, that names S6 or S13 is an ERROR under the rule it names (added 2026-12-20, R-2; R-3 added 2026-12-21).

**Points closed on 2026-12-20** (R-1, [#1182](https://github.com/sujanto-gaws/kelir/issues/1182)). The product owner ruled on seven of 1.1.0's open points, and on the trusted comment's exact form, each on Kelir Studio's proposed answer ([KARF](https://github.com/sujanto-gaws/kelir-studio/blob/main/docs/schema/Application%20Repository%20Format.md) §7.1): two corrected, one with an addition, and the rest as proposed, each marked below. **The version stays 1.1.0**: no property is added, removed or re-typed, and the meta-schema is unchanged.

- **The files of a built configuration-only package** are `plugin.json` and the definition files its `definitions` lists, and nothing else. A verifier MUST refuse one that holds any other entry: another file, a symlink, any other entry that is not a regular file, or a directory other than the folder of a kind that `definitions` lists a key under. A working copy is not a built package, and may hold what its author's tools keep there. *This rules for a configuration-only package only; ~~a code plugin's files are still open, below~~ a code plugin's files are ruled by R-3, below (struck and restated 2026-12-21).*
- **A path is not Unicode-normalised.** It is listed and sorted as its bytes. In a configuration-only package every path is `plugin.json` or a folder, a key in ASCII lower case and `.json` (§3.1), so every path is ASCII and holds no newline and no backslash.
- **A `plugin.json` with a duplicate member name, or with a byte-order mark, is refused** before RFC 8785 serialization. The duplicate is refused in any object at any depth, as RFC 8785 §3.1's I-JSON input already requires; this is about the package's file, since `plugin_versions.manifest_json` cannot hold either.
- **minisign signs prehashed, and only prehashed.** The signature algorithm is `ED` (BLAKE2b-512 of the message, then Ed25519). A verifier MUST refuse a signature whose algorithm field is `Ed`, the legacy mode, and any signature or public key that is not Ed25519. A minisign public key's own algorithm field reads `Ed` in both modes, and is not what this refuses. *A correction: the studio also accepted a legacy signature when verifying. No package had been signed for real, so nothing needs the legacy form, and one accepted form keeps two verifiers from disagreeing.*
- **`signature` holds base64 by [RFC 4648](https://www.rfc-editor.org/rfc/rfc4648) §4**: the standard alphabet, with padding, over the bytes of the whole minisign signature file, its comment lines included. **The string holds no whitespace and no line break**, and a verifier refuses one that does. *The last sentence is the product owner's addition.*
- **The trusted comment is exactly `pluginId=<pluginId> version=<version>`**: the text after `trusted comment: ` up to the line's end, its terminator left out, with one space between the two and nothing before or after. A verifier MUST refuse any other, as well as one naming another `pluginId` or `version`, and reads it only after minisign's global signature, which covers it, has verified.
- **S14 folds case, and S15 does not.** S14 compares keys in ASCII lower case, as S13 does, so an external may not repeat a listed definition, or another external, under another casing. S15 compares the key exactly. *A correction: the studio folded case in both. Kelir's form, list and menu keys are case-sensitive, so `Invoice` and `invoice` are two forms of one tenant, and an external that passed S15 under another casing would name a definition Kelir does not find.*

**Points closed on 2026-12-20, later** (R-2). The product owner ruled on six more of the open points, the studio having answered three of them for its own packages (KARF §7.1: `events`, `signature` without `checksum`, and the Windows names) and left three unasked (a 1.0 package, `assets`, and numbers). **The version stays 1.1.0** and the meta-schema is unchanged: each ruling is a rule of §8 that the meta-schema does not express, so a manifest the meta-schema accepts may still be refused, as §8 already allows; the ruling on `signature` without `checksum` binds a tool that validates a working copy as well.

- **A configuration-only manifest declares no event subscription.** One whose `events` holds an entry is refused under S6: a subscription names a handler, and a handler is code. `events` absent, or `[]`, stays valid. *As the studio writes it: absent or empty.*
- **A configuration-only manifest declares no `assets`.** One that carries the member is refused under S6, whatever it holds: the ruling above on a built package's files leaves an icon or a logo nowhere to be. *The studio did not ask this.*
- **A key on the studio's list of unportable file names is refused in `definitions`** (S13): one that, in ASCII lower case, is `con`, `prn`, `aux`, `nul`, `com1` to `com9` or `lpt1` to `lpt9`, the names Windows reserves, and one that ends in `.`, which only a `forms`, `lists` or `menus` key can. The list is the studio's (KARF §7.1, citing its R-3 and `KS-WSP-004`), which refuses them from the release that ships `kelir package`. A definition so keyed cannot be packaged, though it can be named as an external without `pluginId` (§3.2). *This rules on the whole key only: `con.v2` is not refused by it, though Windows reserves its file's name as well.*
- **A `plugin.json` holding a number that RFC 8785 cannot serialize the same for every reader is refused** before serialization, as a duplicate member name is, and judged on the file's own text for the number. Three kinds are refused. A negative zero, however it is written (`-0`, `-0.0`, `-0e0`). A whole number of magnitude above 2^53 − 1, however it is written (`9007199254740992`, `1e21`), which a reader that holds integers and one that holds doubles need not read alike. And a number whose RFC 8785 serialization, which is that of the IEEE 754 double nearest to it (a tie going to the even one), does not denote exactly the value the text denotes, or to which no finite double is nearest: so `9007199254740993`, `1.00000000000000000001`, `1e-400` and `1e400` are refused. The two are compared as values, not as text, so `1.0`, `0.1`, `1e-7` and `9007199254740991` are not refused. The rule covers every number in the manifest, a `settingsSchema` default among them (ADR-0055 §4).
- **A manifest that carries `signature` and no `checksum` is refused**, under S5, and a tool that validates a working copy refuses it there too: the signature is made over the `checksum` string, so there is nothing to check it against. A working copy may still carry neither, or `checksum` alone.
- **S5's methods apply to a package whose manifest declares 1.0.x; S13 to S16 do not.** This section's checksum and signature methods are the only ones PMS states, 1.0.0 having stated none, so a reader applies them to every package whatever minor its manifest declares. S13, S14, S15 and S16 are 1.1.0's rules and apply to a manifest that declares 1.1.0 or a later 1.x: a 1.0.x package is not refused for a folder 1.0.0 never reserved. *A 1.0 manifest always declares `entrypoints`, so its package is a code plugin's, and ~~no such package can be checked for real until the two points below close~~ R-3's rulings on a code plugin's files and paths, below, are S5's, so they apply to it (struck and restated 2026-12-21, R-3).*

**A built configuration-only package may now be signed for real**, by a signer and a verifier that follow this section: the points above close the checksum and signature questions the studio raised for one. ADR-0055 §2's condition is met, KARF R-31 listing the manifest since 2026-12-19; KARF R-32 still accepted a legacy signature on 2026-12-20, and takes the correction above first. ~~**No package is signed for real until the checksum and signature points are closed**~~ ~~**No code plugin's package is signed for real until the two points on its files are closed** (struck and restated 2026-12-20, [#1182](https://github.com/sujanto-gaws/kelir/issues/1182)).~~ The two points on a code plugin's files were closed on 2026-12-21 (R-3, below), so this section now states the checksum and the signature of every built package (struck and restated 2026-12-21, R-3).

**Points closed on 2026-12-21** (R-3). The product owner ruled on the three points R-2 left open, all on code plugins. The studio builds no code plugin and proposed no answer to them. **The version stays 1.1.0** and the meta-schema is unchanged: each ruling is a rule of §8 that the meta-schema does not express. The first two are part of S5's method, so they apply whatever minor the manifest declares (R-2). The third is S6's, and S6 applies to every 1.x manifest, only S13 to S16 being limited to 1.1.0 (R-2): so a 1.0.x manifest with an `events` entry and no `backend` entrypoint is refused as well. *The ruling did not name 1.0.x; this follows from R-2.*

- **Every file in a code plugin's built package is listed.** The listing, which a verifier computes from the package it is handed, holds one line for each regular file under the package root and leaves none out: a dotfile, a file in a directory a version control system keeps, and a file that no entrypoint and no other member of the manifest names, like any other. So a file added to a built package, taken out of it or changed gives another checksum, and S5 refuses the package. A verifier MUST also refuse a package that holds a symlink or any other entry that is not a regular file. A directory is not refused for being one: it has no line of its own, and its files have theirs, so an empty directory changes nothing. *The sentence on directories is this text's reading; the ruling does not name them, and a code plugin's files could not sit in folders without it.* *No directory is special: a builder that wants a version control directory out of the checksum leaves it out of the package. A configuration-only package is still limited to its manifest and its listed definition files (R-1).*
- **A path in a built package is portable ASCII.** A path is one or more segments joined by `/`; each segment holds only ASCII letters, digits, `.`, `_` and `-`, and is neither `.` nor `..`. A verifier MUST refuse a package holding a file whose path is anything else: so no path holds a newline, a backslash, a space or a non-ASCII character, and none has an empty segment. It MUST also refuse a package in which two paths are equal in ASCII lower case, so that a package unpacks to the same files on a file system that folds case. Every path of a configuration-only package already has this form (R-1; §3.1). An `entrypoints.frontend` path and an `assets` path name files of the package, so a value that is not of this form names a file no package can hold. *This is narrower than it has to be, on purpose: a later revision can admit more without refusing any package this one accepts. It is not everything a file system may trip on: whole file paths are compared, so a file and a directory, or two directories, that differ only in case are not caught, and neither is a file whose name Windows reserves (`aux.js`) or a segment that ends in `.`; R-2's list is for the keys in `definitions`. That no segment is empty is this text's reading of the ruling.*
- **An `events` entry needs a `backend` entrypoint.** A manifest whose `events` holds an entry and whose `entrypoints` has no `backend` is refused under S6, as a configuration-only manifest's already is (R-2): delivery is through the outbox, on the server, and the handler it names is backend code. `events` absent, or `[]`, stays valid in every manifest.

**Open points of 1.1.0.** ~~Neither ADR-0055 nor KARF R-31 and R-32 settle these. They are for the product owner and the studio, and **no package is signed for real until the checksum and signature points are closed**; ADR-0055 §2 and §4 already have the studio change R-31 first.~~ Neither ADR-0055 nor KARF R-31 and R-32 settle these, and they are for the product owner and the studio (restated 2026-12-20, [#1182](https://github.com/sujanto-gaws/kelir/issues/1182); restated again that day, R-2: ~~**three are open**~~, and the second list, of eight, and the first, of eleven, are kept below, struck). **None is open** since R-3, 2026-12-21: the list of three is struck as well.

- ~~Which files count as in a **code plugin's** package: dotfiles, VCS directories, files no entrypoint names, symlinks.~~ *(closed 2026-12-21, R-3)*
- ~~How a path in a code plugin's package is listed when it holds a newline, a backslash or a non-ASCII character.~~ *(closed 2026-12-21, R-3)*
- ~~Whether a code plugin that declares no `backend` entrypoint may declare `events`, which S6 names only for a configuration-only manifest (added 2026-12-20, R-2).~~ *(closed 2026-12-21, R-3)*

*The second list (2026-12-20, R-1):*

- ~~Which files count as in a **code plugin's** package: dotfiles, VCS directories, files no entrypoint names, symlinks.~~ *(open then; closed 2026-12-21, R-3)*
- ~~How a path in a code plugin's package is listed when it holds a newline, a backslash or a non-ASCII character.~~ *(open then; closed 2026-12-21, R-3)*
- ~~Whether S5's method and S13 apply to a package whose manifest declares 1.0.~~ *(closed 2026-12-20, R-2)*
- ~~Whether a working copy may carry `signature` without `checksum`.~~ *(closed 2026-12-20, R-2)*
- ~~Whether a configuration-only manifest may declare `events`, which S6 does not name.~~ *(closed 2026-12-20, R-2)*
- ~~Whether a key naming a file Windows reserves (`con`, `nul`) or ending in a dot is refused.~~ *(closed 2026-12-20, R-2)*
- ~~Whether a configuration-only manifest may declare `assets`, whose files the ruling above leaves no room for (added 2026-12-20).~~ *(closed 2026-12-20, R-2)*
- ~~Whether a manifest number RFC 8785 cannot serialize the same everywhere, one past 2^53 or `-0` in a `settingsSchema` default, is refused (ADR-0055 §4; added 2026-12-20).~~ *(closed 2026-12-20, R-2)*

*The first list (2026-12-19):*

- ~~Which files count as in the package: dotfiles, VCS directories, non-JSON files, symlinks (KARF R-30 limits the studio's own packages to the manifest and definition files).~~ *(open for a code plugin then; closed 2026-12-21, R-3)*
- ~~Whether a path is Unicode-normalised before it is listed and sorted.~~
- ~~How a path holding a newline or a backslash is listed.~~ *(open for a code plugin then; closed 2026-12-21, R-3)*
- ~~Whether a stored manifest with a duplicate key or a byte-order mark is refused before RFC 8785 serialization.~~
- ~~Whether minisign signs in its legacy or its prehashed mode.~~
- ~~Which base64 alphabet and padding R-32's *base64* means.~~
- ~~Whether S14's and S15's key comparison folds case, as S13's does.~~
- ~~Whether S5's method and S13 apply to a package whose manifest declares 1.0.~~ *(closed 2026-12-20, R-2)*
- ~~Whether a working copy may carry `signature` without `checksum`.~~ *(closed 2026-12-20, R-2)*
- ~~Whether a configuration-only manifest may declare `events`, which S6 does not name.~~ *(closed 2026-12-20, R-2)*
- ~~Whether a key naming a file Windows reserves (`con`, `nul`) or ending in a dot is refused.~~ *(closed 2026-12-20, R-2)*

---

## 3. Entrypoints and Definitions

*Retitled from* Entrypoints *on 2026-12-19 (#1141), when §3.1 and §3.2 were added.*

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `backend` | `string` | No | v1: compiled-in Rust crate reference (`backend/contract_management`). Phase 3+: package-relative `.wasm` path. |
| `frontend` | `string` | No | Package-relative JS module path (`frontend/contract-management.js`), loaded as the plugin's frontend bundle. |

~~At least one entrypoint MUST be present.~~ *(Restated in 1.1.0, 2026-12-19, #1141.)* `entrypoints`, when present, holds at least one entrypoint. It is REQUIRED unless some kind in `definitions` holds at least one key, so a manifest with neither is refused, and so is one whose `definitions` is `{}` or holds only empty arrays. A manifest MAY carry both. A manifest declaring `hooks`, backend `register_*` extension points, or `migrations` MUST declare a `backend` entrypoint; one declaring frontend extension points MUST declare a `frontend` entrypoint (S6). **A configuration-only manifest declaring any of these is therefore refused under S6.** So is one whose `events` holds an entry, and one that carries `assets` (§2.1's rulings; added 2026-12-20, R-2). A manifest whose `events` holds an entry MUST declare a `backend` entrypoint as well (§2.1; added 2026-12-21, R-3).

### 3.1 Definitions

`definitions` is an object keyed by kind. Each kind is an array of unique keys; an empty array is allowed, and order carries no meaning. The five kinds are a closed set, and any other is a meta-schema error.

| Kind | Folder | Key |
| :--- | :--- | :--- |
| `forms` | `forms/` | `^[A-Za-z0-9][A-Za-z0-9_.-]*$`, max 64 |
| `workflows` | `workflows/` | `^[a-z][a-z0-9_]*$` (JWSS), max 64 (Kelir) |
| `documentTypes` | `document-types/` | `^[A-Z][A-Z0-9_]*$`, max 60 (Kelir's type code since #1153) |
| `lists` | `lists/` | as `forms` |
| `menus` | `menus/` | as `forms` |

**A key's file is named by rule**: the kind's folder, then the key in ASCII lower case, then `.json`, relative to the package root, so `documentTypes: ["PURCHASE_REQUEST"]` is `document-types/purchase_request.json`. Two keys of one kind that are equal in lower case name one file and are refused (S13). ~~**The five folders are reserved in every package, code plugins included**~~ **The five folders are reserved in every package whose manifest declares 1.1.0 or a later 1.x, code plugins included** (S13; restated 2026-12-20, R-2: S13 does not apply to a manifest that declares 1.0.x, §2.1). A key that names a file Windows reserves, or ends in `.`, is refused (S13, §2.1; added 2026-12-20, R-2). What a definition file holds, and how an installer applies it, are outside this specification.

**The key grammar is narrower than Kelir's own** (ADR-0055 §4). In Kelir a form, list or menu key is any trimmed, non-blank text of at most 64 characters; a key with a space, a non-ASCII character, or a leading `.`, `-` or `_` cannot be packaged, nor can one on §2.1's list of unportable names (added 2026-12-20, R-2), though it can be named as an external without `pluginId` (§3.2). A document type's key is Kelir's upper-case type code since [#1153](https://github.com/sujanto-gaws/kelir/issues/1153) (ADR-0055 §1; DTDS §2's Kelir note), not DTDS's lower-case `documentTypeKey` pattern. A workflow key takes JWSS's pattern and Kelir's cap of 64, where JWSS allows 100.

### 3.2 Externals

Each `externals` entry names one definition the package references and does not own.

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `kind` | `string` | Yes | Singular: `form`, `workflow`, `documentType`, `list`, `menu`. |
| `key` | `string` | Yes | 1 to 64 characters. It names no file, so §3.1's patterns do not apply. |
| `pluginId` | `string` | No | The owning plugin, which MUST be a declared dependency (S15). Without it, the definition is the target tenant's own. |

Each singular kind maps to one `definitions` kind, which S14 and S15 compare against:

| `externals` kind | `definitions` kind |
| :--- | :--- |
| `form` | `forms` |
| `workflow` | `workflows` |
| `documentType` | `documentTypes` |
| `list` | `lists` |
| `menu` | `menus` |

An external never names a kind and key the same manifest lists in `definitions` (S14), under ASCII case folding; where it names a definition that exists, it spells the key exactly as that definition does (S15).

---

## 4. Permissions

Two vocabularies may appear, distinguished by prefix:

| Kind | Pattern | Examples | Governs |
| :--- | :--- | :--- | :--- |
| Plugin-runtime | `plugin:<kebab-verb-phrase>` | `plugin:send-http-request`, `plugin:read-secrets`, `plugin:register-job` | What the plugin runtime itself may do |
| Core | `module[:resource]:action` (naming convention §6) | `document:read`, `workflow:task:execute`, `master-data:party:update` | What the plugin may do to platform data |

Rules:

- Every permission the plugin ever exercises MUST be listed; the runtime denies undeclared use even if an administrator would have granted it.
- Declared permissions are written to `plugin_permissions` with `is_granted = false`; handlers execute with granted permissions only (architectures/04 §4.5, architectures/01 §12.5).
- Wildcards are not permitted in manifests.

---

## 5. Extension Points

`extensionPoints` entries MUST come from the published catalogue:

- **Backend** (`snake_case`): `register_document_type`, `register_master_data_entity`, `register_form_field`, `register_list_column`, `register_menu`, `register_dashboard_widget`, `register_document_tab`, `register_task_action`, `register_workflow_handler`, `register_workflow_condition`, `register_numbering_rule`, `register_integration_connector`, `register_master_data_sync`, `register_notification_channel`, `register_storage_driver`, `register_auth_provider`, `register_report`.
- **Frontend** (`kebab-case`): `sidebar-menu`, `dashboard-widget`, `document-tab`, `document-action-button`, `master-data-tab`, `task-action-button`, `admin-page`, `settings-page`, `report-widget`, `form-field`, `table-column`, `notification-panel`, `search-result-item`.

Unknown names are an install-time ERROR — the catalogue is versioned with the platform, and `kelirVersion` gates which names exist.

---

## 6. Hooks and Events

### 6.1 Lifecycle Hook Declarations

Each `hooks` entry is a **Hook Registration Entry** per the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) §3, with two manifest-specific constraints:

1. `hook` is REQUIRED (there is no implied hook name, unlike JWSS `guards`/`actions`).
2. `priority` defaults to 500 and SHOULD lie in the plugin band (≥ 500, architectures/01 §12.4.3).

The `handler` reference MUST use the manifest's own plugin id: `plugin:<pluginId>:<handler_name>`. On enable, entries are materialized into `plugin_hooks`; on disable they are deactivated.

```json
{
  "hooks": [
    { "hook": "after_document_approve",
      "handler": "plugin:contract-management:register_contract",
      "priority": 510,
      "config": { "documentTypes": ["CONTRACT_APPROVAL"] } }
  ]
}
```

### 6.2 Event Subscriptions

Each `events` entry subscribes a handler to a platform event (dotted `PascalCase`, naming convention §7). Delivery is asynchronous via the outbox; handlers MUST be idempotent.

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `event` | `string` | Yes | Event name (`Document.Approved`) or prefix wildcard (`Document.*`). |
| `handler` | `string` | Yes | Handler Reference (`plugin:<pluginId>:<handler_name>`). |
| `config` | `object` | No (default `{}`) | Passed to the handler with each delivery. |

An entry requires a `backend` entrypoint (S6; added 2026-12-21, R-3).

The difference from §6.1: hooks participate in the document lifecycle chain (and `before_*` hooks can veto); event subscriptions are pure reactions to the event stream and can never affect the originating action.

---

## 7. Settings Schema

`settingsSchema` maps setting keys (pattern `^[a-z][a-z0-9_]*$`) to Setting Declarations:

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `type` | `string` | Yes | Enum: `string`, `number`, `integer`, `boolean`, `enum`, `json`, `secret`. |
| `label` | `string` | No | Display label for the settings UI. |
| `description` | `string` | No | — |
| `default` | any | No | MUST match `type`. Forbidden for `secret`. |
| `required` | `boolean` | No (default `false`) | Enabling the plugin fails while a required setting has no value. |
| `options` | `array` | Conditional | REQUIRED for `type: "enum"`: `[{ "label", "value" }]`. |
| `tenantScoped` | `boolean` | No (default `true`) | `false` = one global value across tenants. |

`secret` values are stored encrypted with `plugin_settings.is_secret = true` and are readable at runtime only when the plugin holds the `plugin:read-secrets` permission.

---

## 8. Install-Time Validation Rules

A manifest failing any ERROR rule MUST NOT reach `VALIDATED`.

| Rule | Level | Requirement |
| :--- | :--- | :--- |
| **S1** | ERROR | ~~Manifest validates against the PMS Meta-Schema; `manifestVersion` major is supported.~~ Manifest validates against the PMS Meta-Schema of its `manifestVersion`'s minor; `manifestVersion` major is supported, and its minor is no newer than the newest this reader supports (restated 2026-12-19, #1141). |
| **S2** | ERROR | `pluginId` matches the registry entry being installed into (no id changes across versions). |
| **S3** | ERROR | `version` is strict semver and greater than any previously registered version of this plugin. |
| **S4** | ERROR | The running platform version satisfies `kelirVersion`. |
| **S5** | ERROR | `checksum` matches the package content; if a `signature` is present or required, it verifies (both by §2.1, the methods added 2026-12-19, #1141). The methods apply whatever minor the manifest declares; a manifest with `signature` and no `checksum` is refused, and so is one holding a number §2.1 refuses (added 2026-12-20, R-2). Every regular file of a code plugin's package is listed, and a package holding a symlink or another entry that is neither a regular file nor a directory, a path that is not portable ASCII, or two paths equal in lower case is refused (§2.1; added 2026-12-21, R-3). |
| **S6** | ERROR | Entrypoint coverage: backend-side declarations require `backend`; frontend extension points require `frontend` (§3). A configuration-only manifest declares no `events` entry and no `assets` (§2.1; added 2026-12-20, R-2). An `events` entry is a backend-side declaration, and requires `backend` (§2.1; added 2026-12-21, R-3). |
| **S7** | ERROR | Every `hooks[].hook` is in the lifecycle hook catalogue; every `extensionPoints[]` name is in the extension point catalogue. |
| **S8** | ERROR | Every `hooks[].handler` and `events[].handler` references this manifest's own `pluginId`. |
| **S9** | ERROR | All `dependencies` resolve: pseudo-plugins against the platform version, real plugins against installed versions satisfying the range. Dependency cycles are an ERROR. |
| **S10** | ERROR | `settingsSchema` defaults match their declared types; `enum` declarations carry `options`; `secret` declarations carry no `default`. |
| **S11** | WARNING | `hooks[].priority` below 500 (outside the plugin band). |
| **S12** | WARNING | Requested permission not recognized by this platform version (kept for forward compatibility, never grantable). |
| **S13** | ERROR | Every key in `definitions` has its file by §3.1's rule; the five definition folders hold no other `.json` file; no two keys of a kind are equal in lower case; no key names a file Windows reserves or ends in `.` (§2.1; added 2026-12-20, R-2). S13 to S16 apply to a manifest that declares 1.1.0 or a later 1.x (§2.1, R-2). *(1.1.0)* |
| **S14** | ERROR | No `externals` entry names a kind and key that `definitions` lists, its kind mapped by §3.2's table, and no two entries name the same kind and key. Keys are compared in ASCII lower case, as S13's are (§2.1's rulings, 2026-12-20, [#1182](https://github.com/sujanto-gaws/kelir/issues/1182)). *(1.1.0)* |
| **S15** | ERROR | An external with `pluginId` names an entry of `dependencies`, whose installed version lists the key in its `definitions` under the kind §3.2's table maps to; one without exists in the tenant being installed into. The key is compared exactly, case included (§2.1's rulings, 2026-12-20, [#1182](https://github.com/sujanto-gaws/kelir/issues/1182)). *(1.1.0)* |
| **S16** | ERROR | The package being installed carries `checksum`. *(1.1.0)* |

---

## 9. Examples

*Retitled from* Example *on 2026-12-19 (#1141), when §9.2 was added.* Both examples' `checksum` values, and §9.1's `signature`, are placeholders, not digests or a signature of a real package (the `signature` clause added 2026-12-20).

### 9.1 A Code Plugin

A 1.0.0 manifest, valid unchanged under 1.1.0.

```json
{
  "manifestVersion": "1.0.0",
  "pluginId": "contract-management",
  "name": "Contract Management",
  "version": "1.2.0",
  "publisher": "Kelir Official",
  "category": "FEATURE",
  "description": "Adds contract lifecycle management capabilities.",
  "kelirVersion": ">=1.0.0",
  "entrypoints": {
    "backend": "backend/contract_management",
    "frontend": "frontend/contract-management.js"
  },
  "permissions": [
    "document:read",
    "document:write",
    "attachment:read",
    "workflow:task:execute",
    "notification:send",
    "plugin:register-job"
  ],
  "extensionPoints": [
    "document-tab",
    "dashboard-widget",
    "register_workflow_handler",
    "register_report"
  ],
  "hooks": [
    { "hook": "after_document_approve",
      "handler": "plugin:contract-management:register_contract",
      "priority": 510,
      "config": { "documentTypes": ["CONTRACT_APPROVAL"] } }
  ],
  "events": [
    { "event": "Document.Completed",
      "handler": "plugin:contract-management:index_contract" }
  ],
  "settingsSchema": {
    "contract_retention_years": {
      "type": "integer", "label": "Contract retention (years)",
      "default": 7, "required": true
    },
    "enable_contract_renewal_reminder": {
      "type": "boolean", "default": true
    },
    "esign_api_token": {
      "type": "secret", "label": "E-signature API token", "required": false
    }
  },
  "dependencies": [
    { "pluginId": "document-core", "version": ">=1.0.0" },
    { "pluginId": "workflow-core", "version": ">=1.0.0" }
  ],
  "migrations": ["0001_contract_register"],
  "assets": { "icon": "assets/icon.svg", "logo": "assets/logo.svg" },
  "checksum": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
  "signature": "..."
}
```

### 9.2 A Configuration-Only Package

A built package with no `entrypoints`. Its working copy carries the same manifest without `checksum`.

```text
purchase-requests/
├── plugin.json
├── forms/purchase-request.json
├── workflows/purchase_request_approval.json
├── document-types/purchase_request.json
├── lists/purchase-requests.json
└── menus/procurement.json
```

```json
{
  "manifestVersion": "1.1.0",
  "pluginId": "purchase-requests",
  "name": "Purchase Requests",
  "version": "1.0.0",
  "publisher": "Acme Operations",
  "category": "FEATURE",
  "kelirVersion": ">=1.0.0",
  "definitions": {
    "forms": ["purchase-request"],
    "workflows": ["purchase_request_approval"],
    "documentTypes": ["PURCHASE_REQUEST"],
    "lists": ["purchase-requests"],
    "menus": ["procurement"]
  },
  "externals": [
    { "kind": "list", "key": "Active Suppliers" },
    { "kind": "documentType", "key": "VENDOR", "pluginId": "vendor-master" }
  ],
  "dependencies": [
    { "pluginId": "vendor-master", "version": ">=1.0.0" }
  ],
  "checksum": "sha256:2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae"
}
```

`Active Suppliers` is the target tenant's own list, a key no file could carry; `VENDOR` is `vendor-master`'s, which S15 checks against that dependency's installed `definitions`.

---

## 10. Companion Documents

| Document | Role |
| :--- | :--- |
| [architectures/04](../architectures/04.%20Kelir%20Plugin%20and%20Extension%20Management%20Concept.md) | Plugin platform: lifecycle states, permission model, catalogue authority |
| [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) | Registration entry shape reused by `hooks` |
| [JSON Workflow Schema](JSON%20Workflow%20Schema.md) | Sibling standard; plugin workflow handlers are referenced from JWSS `guards`/`actions` |
| [Database Schema §13](../design/02.%20Database%20Schema.md) | `plugin_versions.manifest_json`, `plugin_hooks`, `plugin_events`, `plugin_permissions`, `plugin_settings` |
| [Document Type Definition Schema §2](Document%20Type%20Definition%20Schema.md) | Its Kelir note gives the type code grammar `definitions.documentTypes` keys follow; its own `documentTypeKey` is lower-case |
| [ADR-0055](../architectures/adr/0055.%20A%20Plugin%20Package%20May%20Be%20Configuration-Only,%20Listing%20Its%20Definitions%20by%20Kind%20and%20Key.md) | Why 1.1.0 lists definitions by kind and key, and why the checksum covers the manifest |
| Kelir Studio's [Application Repository Format](https://github.com/sujanto-gaws/kelir-studio/blob/main/docs/schema/Application%20Repository%20Format.md) | The studio's working copy of a configuration-only package, and what its definition files hold |

---

## 11. Revision History

This specification is a **`Draft Standard`** ([naming convention](../standards/02.%20Naming%20Convention.md) §10.1). A change to a manifest's shape moves the version, as 1.1.0 did; a change that adds, removes or re-types no property and leaves the meta-schema as it is is recorded here without moving it, as [JWSS](JSON%20Workflow%20Schema.md) §12 and [DTDS](Document%20Type%20Definition%20Schema.md) §11 record their own. Changes before this table are dated in place (§2, §2.1, §3, S1, S5), and R-2's are too (§2, §3, §3.1, S5, S6, S13), and R-3's (§2, §2.1, §3, §6.2, S5, S6, and the paragraph after the meta-schema).

| Revision | Date | Change |
| :--- | :--- | :--- |
| **R-1** | 2026-12-20 | **§2.1 closes seven of 1.1.0's open points and fixes the trusted comment's form; S14 folds case and S15 does not** — [#1182](https://github.com/sujanto-gaws/kelir/issues/1182), the product owner's rulings of 2026-12-20 on Kelir Studio's proposed answers (KARF §7.1). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. A built configuration-only package holds `plugin.json` and its listed definition files and nothing else; a path is not Unicode-normalised; a `plugin.json` with a duplicate member name or a byte-order mark is refused; `signature` is RFC 4648 §4 base64 with no whitespace; the trusted comment is exact. **Two of the studio's answers are corrected**: a legacy minisign signature is refused, and S15 compares a key exactly. **It narrows**: a package or a signature one of these refuses conformed to 1.1.0's text before. Six of the eleven points stay open in whole or in part, two of them a code plugin's files, and two are added (`assets` in a configuration-only manifest, and a number RFC 8785 cannot serialize the same everywhere). **The version stays 1.1.0.** No Kelir code reads PMS, so no Kelir behaviour changes. |
| **R-2** | 2026-12-20 | **§2.1 closes six more open points; S5, S6 and S13 say what each now refuses** — the product owner's rulings of 2026-12-20, later that day than R-1's. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched, each ruling being an install-time rule of §8. A configuration-only manifest declares no `events` entry and no `assets` (S6); a key naming a file Windows reserves, or ending in `.`, is refused in `definitions` (S13), by the studio's list; a `plugin.json` holding a negative zero, a whole number above 2^53 − 1, or a number whose RFC 8785 serialization does not denote the value written, is refused (S5); so is a manifest with `signature` and no `checksum` (S5); S5's methods apply to a package whose manifest declares 1.0.x, and S13 to S16 do not. **Against ADR-0055**, which is not edited: this narrows its §4's neutral consequence that the five folders are reserved in every package, and its §2's *S6 is unchanged* no longer describes S6, though what that sentence concludes still holds. **It narrows**: a manifest one of these refuses conformed to 1.1.0's text before. Three points stay open, two of them a code plugin's files and paths, and one is added (`events` in a code plugin with no `backend` entrypoint). **The version stays 1.1.0.** No Kelir code reads PMS, so no Kelir behaviour changes. |
| **R-3** | 2026-12-21 | **§2.1 closes the last three open points, all on code plugins; S5 and S6 say what each now refuses** — the product owner's rulings of 2026-12-21. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched, each ruling being an install-time rule of §8. Every regular file in a code plugin's built package is listed, whatever names it, and a symlink or any other entry that is neither a regular file nor a directory is refused (S5); a path is segments of ASCII letters, digits, `.`, `_` and `-` joined by `/`, none of them `.` or `..`, and two paths equal in lower case are refused (S5); an `events` entry requires a `backend` entrypoint (S6). The first two are S5's method, so they apply whatever minor the manifest declares, and the third is S6's, so it applies to a 1.0.x manifest too, by R-2 and not by the ruling's own words. That a directory is not refused is the text's reading of the first ruling. **It narrows**: a package or a manifest one of these refuses conformed to 1.1.0's text before. No point of 1.1.0 is open. A configuration-only package that follows R-1 and R-2 already meets all three. **The version stays 1.1.0.** No Kelir code reads PMS, so no Kelir behaviour changes. |

---

# PMS v1.1.0 Meta-Schema

A reader validates a `1.0.x` manifest against the 1.0.0 meta-schema (S1): this block with `$id` `pms-meta-v1.0.0.json`, without `definitions`, `externals`, `if`, `else` and `$defs.portableKey`, and with `entrypoints` and `checksum` in `required`.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://kelir.dev/schemas/pms-meta-v1.1.0.json",
  "title": "PMS Plugin Manifest",
  "type": "object",
  "required": ["manifestVersion", "pluginId", "name", "version", "publisher",
               "category", "kelirVersion"],
  "additionalProperties": false,
  "if": {
    "required": ["definitions"],
    "properties": {
      "definitions": {
        "anyOf": [
          { "required": ["forms"], "properties": { "forms": { "minItems": 1 } } },
          { "required": ["workflows"], "properties": { "workflows": { "minItems": 1 } } },
          { "required": ["documentTypes"], "properties": { "documentTypes": { "minItems": 1 } } },
          { "required": ["lists"], "properties": { "lists": { "minItems": 1 } } },
          { "required": ["menus"], "properties": { "menus": { "minItems": 1 } } }
        ]
      }
    }
  },
  "else": { "required": ["entrypoints"] },
  "properties": {
    "manifestVersion": { "type": "string", "pattern": "^1\\.[0-9]+\\.[0-9]+$" },
    "pluginId": { "type": "string", "pattern": "^[a-z][a-z0-9-]*$", "maxLength": 60 },
    "name": { "type": "string", "minLength": 1 },
    "version": { "$ref": "#/$defs/semver" },
    "publisher": { "type": "string", "minLength": 1 },
    "category": { "enum": ["FEATURE", "DOCUMENT_TYPE", "WORKFLOW", "MASTER_DATA", "INTEGRATION",
                           "UI", "FORM_FIELD", "REPORT", "NOTIFICATION", "AUTH", "STORAGE",
                           "COMPLIANCE", "THEME", "LOCALIZATION"] },
    "description": { "type": "string" },
    "kelirVersion": { "$ref": "#/$defs/semverRange" },
    "entrypoints": {
      "type": "object",
      "additionalProperties": false,
      "minProperties": 1,
      "properties": {
        "backend": { "type": "string", "minLength": 1 },
        "frontend": { "type": "string", "minLength": 1 }
      }
    },
    "definitions": {
      "type": "object",
      "additionalProperties": false,
      "properties": {
        "forms": { "type": "array", "uniqueItems": true, "items": { "$ref": "#/$defs/portableKey" } },
        "workflows": {
          "type": "array", "uniqueItems": true,
          "items": { "type": "string", "pattern": "^[a-z][a-z0-9_]*$", "maxLength": 64 }
        },
        "documentTypes": {
          "type": "array", "uniqueItems": true,
          "items": { "type": "string", "pattern": "^[A-Z][A-Z0-9_]*$", "maxLength": 60 }
        },
        "lists": { "type": "array", "uniqueItems": true, "items": { "$ref": "#/$defs/portableKey" } },
        "menus": { "type": "array", "uniqueItems": true, "items": { "$ref": "#/$defs/portableKey" } }
      }
    },
    "externals": {
      "type": "array", "default": [],
      "items": {
        "type": "object",
        "required": ["kind", "key"],
        "additionalProperties": false,
        "properties": {
          "kind": { "enum": ["form", "workflow", "documentType", "list", "menu"] },
          "key": { "type": "string", "minLength": 1, "maxLength": 64 },
          "pluginId": { "type": "string", "pattern": "^[a-z][a-z0-9-]*$", "maxLength": 60 }
        }
      }
    },
    "permissions": {
      "type": "array", "default": [], "uniqueItems": true,
      "items": { "type": "string",
                 "pattern": "^(plugin:[a-z][a-z0-9-]*|[a-z][a-z0-9-]*(:[a-z][a-z0-9-]*){1,2})$" }
    },
    "extensionPoints": {
      "type": "array", "default": [], "uniqueItems": true,
      "items": { "type": "string", "pattern": "^([a-z][a-z0-9_]*|[a-z][a-z0-9-]*)$" }
    },
    "hooks": {
      "type": "array", "default": [],
      "items": {
        "allOf": [
          { "$ref": "https://kelir.dev/schemas/lhcs-meta-v1.0.0.json#/$defs/hookRegistrationEntry" },
          { "required": ["hook", "handler"] }
        ]
      }
    },
    "events": {
      "type": "array", "default": [],
      "items": {
        "type": "object",
        "required": ["event", "handler"],
        "additionalProperties": false,
        "properties": {
          "event": { "type": "string",
                     "pattern": "^[A-Z][A-Za-z0-9]*\\.([A-Z][A-Za-z0-9]*|\\*)$" },
          "handler": { "$ref": "https://kelir.dev/schemas/lhcs-meta-v1.0.0.json#/$defs/handlerReference" },
          "config": { "type": "object", "default": {} }
        }
      }
    },
    "settingsSchema": {
      "type": "object", "default": {},
      "propertyNames": { "pattern": "^[a-z][a-z0-9_]*$" },
      "additionalProperties": { "$ref": "#/$defs/settingDeclaration" }
    },
    "dependencies": {
      "type": "array", "default": [],
      "items": {
        "type": "object",
        "required": ["pluginId", "version"],
        "additionalProperties": false,
        "properties": {
          "pluginId": { "type": "string", "pattern": "^[a-z][a-z0-9-]*$" },
          "version": { "$ref": "#/$defs/semverRange" }
        }
      }
    },
    "migrations": {
      "type": "array", "default": [],
      "items": { "type": "string", "pattern": "^[0-9]{4}_[a-z][a-z0-9_]*$" }
    },
    "assets": {
      "type": "object",
      "additionalProperties": false,
      "properties": {
        "icon": { "type": "string" },
        "logo": { "type": "string" }
      }
    },
    "checksum": { "type": "string", "pattern": "^sha256:[0-9a-f]{64}$" },
    "signature": { "type": "string" }
  },
  "$defs": {
    "semver": { "type": "string",
                "pattern": "^(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)$" },
    "semverRange": { "type": "string", "minLength": 1 },
    "portableKey": { "type": "string", "pattern": "^[A-Za-z0-9][A-Za-z0-9_.-]*$", "maxLength": 64 },
    "settingDeclaration": {
      "type": "object",
      "required": ["type"],
      "additionalProperties": false,
      "properties": {
        "type": { "enum": ["string", "number", "integer", "boolean", "enum", "json", "secret"] },
        "label": { "type": "string" },
        "description": { "type": "string" },
        "default": {},
        "required": { "type": "boolean", "default": false },
        "options": {
          "type": "array", "minItems": 1,
          "items": {
            "type": "object",
            "required": ["label", "value"],
            "additionalProperties": false,
            "properties": { "label": { "type": "string" }, "value": {} }
          }
        },
        "tenantScoped": { "type": "boolean", "default": true }
      },
      "allOf": [
        { "if": { "properties": { "type": { "const": "enum" } } },
          "then": { "required": ["type", "options"] } },
        { "if": { "properties": { "type": { "const": "secret" } } },
          "then": { "not": { "required": ["default"] } } }
      ]
    }
  }
}
```

The meta-schema will be extracted to ~~`docs/schema/pms-meta-v1.0.0.json`~~ `docs/schema/pms-meta-v1.1.0.json` when the install validator is implemented; until then, this block is the normative artifact. Checksum and signature verification (S5), catalogue membership (S7), self-reference of handlers (S8), dependency resolution (S9), default-type agreement (S10), definition files, reserved folders and a configuration-only package's entries (S13), externals that are unique and not the package's own (S14), external resolution (S15), and a built package's checksum (S16) require package and registry state, or compare entries the meta-schema cannot, and MUST be enforced by the install validator in code. ~~Four~~ Five (restated 2026-12-21, R-3) refusals of §2.1's are decided from the manifest alone and are left to S5 and S6 all the same: `signature` without `checksum`, a number §2.1 refuses, a configuration-only manifest's `events` entry or `assets`, and an `events` entry in a manifest with no `backend` entrypoint (the fifth, added 2026-12-21, R-3); a tool that validates a working copy enforces the first as an install validator does (added 2026-12-20, R-2).
