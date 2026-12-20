# Document Type Definition Schema Specification (DTDS)
**Version:** 1.0.0
**Status:** Draft Standard
**Target Stack:** Rust (Document Type Service), Vue.js (Document Type Builder)
**Last updated:** 2026-12-20

---

## 1. Introduction

The Document Type Definition Schema Specification (DTDS) defines the aggregate JSON document that describes one Kelir **document type**: its identity, form and list bindings, numbering rule, workflow selection rules, attachment requirements, lifecycle hook registrations, and master-data change configuration ([architectures/01](../architectures/01.%20Basic%20Framework%20Concept%20and%20Architecture.md) §10.4, §12.4.1).

Like the Party aggregate (architectures/05), the DTDS document is an **exchange and authoring shape, not a storage shape**: the document type builder edits it, import/export and the `POST /document-types` API carry it, and the platform normalizes it into `document_types` and its child tables ([Database Schema](../design/02.%20Database%20Schema.md) §6.2–6.5, §6.11). `GET /document-types/{id}` re-projects the aggregate from those tables.

*Kelir note (2026-12-20, R-6, [#1183](https://github.com/sujanto-gaws/kelir/issues/1183)):* **Kelir's API does not carry this aggregate today.** `POST /api/v1/document-types` and `PUT /api/v1/document-types/{id}` take Kelir's own request shape (`typeCode`, `name`, `category`, `formId`, `listId`, `workflows`, among others), `GET /api/v1/document-types/{id}` answers that shape with the stored row's fields, and the numbering rule is a sub-resource at `/{id}/numbering-rule`. Kelir's administration screens edit that shape, Kelir has no DTDS import or export, and its server runs no DTDS meta-schema (R-4). §1.3's items 1 and 4 and S1 bind an implementation that accepts or emits the aggregate; Kelir does neither today, so they bind the first Kelir route that does. The API shape is held to this specification's grammar field by field, where a note or a revision says so (§2, §4, §7; R-3, R-5). The paragraph above describes the aggregate's intended role and is not struck; what `/api/v1` promises about the two shapes is in the [API Stability Policy](../standards/07.%20API%20Stability%20Policy.md) §4.2.

### 1.1 Core Philosophy

- **Configuration Is the Application:** A complete business application (form + list + numbering + workflow + attachments + hooks) is one DTDS document. Creating a new document-based application means authoring one of these, not writing code.
- **Bind by Key, Pin at Use:** The aggregate references forms, lists, and workflows by their stable keys. Revision pinning happens at runtime — a document pins its form revision at creation; workflow selection resolves to the latest `ACTIVE` workflow revision at submit time. *Kelir note (2026-10-10):* Kelir binds a specific workflow revision id rather than the key, and refuses a submission whose selected binding names a `DEPRECATED` revision with `WORKFLOW_NOT_PUBLISHED`, without trying the next rule (§4; [JWSS](JSON%20Workflow%20Schema.md) §9, [#573](https://github.com/sujanto-gaws/kelir/issues/573)). *Kelir note (2026-11-07):* a selected binding whose revision id is not a workflow definition of the type's own tenant, another tenant's or none at all, is refused at submit with `WORKFLOW_NOT_FOUND`, one text for both that quotes the bound id and nothing else ([#774](https://github.com/sujanto-gaws/kelir/issues/774)).
- **One Condition Language:** All conditions (`workflowSelectionRules[].condition`, `attachmentRules[].requiredIf`) are JSON Logic restricted to ~~the [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md)~~ the [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md)'s **§2.5 conditional tier** (S6; corrected 2026-10-09), evaluated against the same context as JWSS conditions. String expressions in older examples are superseded.
- **Hooks, Not Switches:** Behavior beyond configuration attaches through Hook Registration Entries ([Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) §3) in the document-type priority band.

### 1.2 Definitions

| Term | Definition |
| :--- | :--- |
| **Document Type** | A configured class of business documents (`purchase_requisition`), the unit of RAD application delivery. |
| **Selection Rule** | A prioritized, conditioned mapping from this document type to a workflow key, evaluated at submit by `before_workflow_select`. |
| **Fallback Rule** | The single selection rule without a `condition`; matches when no conditioned rule does. |
| **Numbering Template** | The token string producing business numbers (`PR-{year}-{sequence}`). |
| **Master-Data Change Type** | A document type whose completion writes to a master data registry (concepts/03). |

### 1.3 Conformance

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**, **MAY**, and **OPTIONAL** are to be interpreted as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

An implementation is **conformant** if it:

1. Accepts every aggregate that validates against the DTDS Meta-Schema for its declared `version`, and rejects every one that does not.
2. Enforces every rule of Section 8 before activating a document type.
3. Evaluates selection and attachment conditions with ~~registry operators only~~ only the operators of the registry's §2.5 conditional tier (S6; corrected 2026-10-09), producing identical outcomes to any other conformant implementation.
4. Round-trips the aggregate: normalizing to tables and re-projecting yields a semantically identical document.

Where this document and the Meta-Schema disagree, **the Meta-Schema is normative**.

---

## 2. Root Schema Structure

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `documentTypeKey` | `string` | Yes | Unique, immutable key. Pattern `^[a-z][a-z0-9_]*$`, max 60. Normalizes to `document_types.type_code` (upper-cased). Kelir's `POST /document-types` upper-cases the `typeCode` it is sent (ASCII, after trimming) and refuses one equal, in any case, to a live type's code in the tenant; a type stored before [#873](https://github.com/sujanto-gaws/kelir/issues/873) may be lower-case and is read as stored. *Kelir note (2026-12-17):* the same `POST` refuses a `typeCode` that, upper-cased, is outside the same grammar in capitals, `^[A-Z][A-Z0-9_]*$`, or over 60 characters, with a 422 ([#1153](https://github.com/sujanto-gaws/kelir/issues/1153)); a type stored before may hold any text of up to 64 characters, so its code may have no `documentTypeKey` this specification accepts. |
| `version` | `string` | Yes | The DTDS specification version (`"1.0.0"`). Not a revision of this document type. |
| `name` | `string` | Yes | Display name, max 200 (added 2026-12-17, [#1153](https://github.com/sujanto-gaws/kelir/issues/1153): `document_types.name`'s length). |
| `description` | `string` | No | — |
| `category` | `string` | No | Grouping label (`PROCUREMENT`, `HR`, `MASTER_DATA`). Pattern `^[A-Z][A-Z0-9_]*$`, max 64 (the maximum added 2026-12-17, [#1153](https://github.com/sujanto-gaws/kelir/issues/1153)). *Kelir note (2026-12-17):* Kelir refuses a new or changed `category` outside it with a 422, and does not upper-case one; it trims the value it is sent and reads a blank one as absent. A value stored before is accepted when an update sends it back unchanged. |
| `formKey` | `string` | Yes | JFSS `formId` of the bound form. The referenced form MUST have a `PUBLISHED` revision (S2). |
| `listKey` | `string` | No | `rad_lists.list_key` of the bound list; omitted = platform default document list. |
| `numbering` | `object` | Yes | Numbering Rule (Section 3). |
| `workflowSelectionRules` | `array` | Yes | Selection Rules (Section 4). Minimum 1. |
| `attachmentRules` | `array` | No (default `[]`) | Attachment Rules (Section 5). |
| `hooks` | `array` | No (default `[]`) | Hook Registration Entries (Section 6). |
| `masterData` | `object` | No | Master-Data Change configuration (Section 7). Present only for master-data change types. |
| `defaultSecurityLevel` | `string` | No (default `INTERNAL`) | Enum: `PUBLIC`, `INTERNAL`, `CONFIDENTIAL`, `RESTRICTED`. |
| `defaultPriority` | `string` | No (default `NORMAL`) | Enum: `LOW`, `NORMAL`, `HIGH`, `URGENT`. |
| `retentionPolicyCode` | `string` | No | `retention_policies.policy_code`; omitted = tenant default. |

---

## 3. Numbering Rule

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `template` | `string` | Yes | Token string, e.g. `"PR-{year}-{sequence}"`. Grammar in §3.1. |
| `sequenceScope` | `string` | No (default `YEAR`) | Enum: `GLOBAL`, `YEAR`, `MONTH`, `DEPARTMENT_YEAR` — when the sequence resets. |
| `sequencePadding` | `integer` | No (default `6`) | Zero-padding width of `{sequence}`. 1–12. |

### 3.1 Template Grammar

A template is literal text plus tokens in braces. Recognized tokens:

| Token | Expands to |
| :--- | :--- |
| `{year}` | 4-digit year at assignment time |
| `{month}` | 2-digit month |
| `{sequence}` | Next sequence in the rule's scope, zero-padded |
| `{department}` | Department code of `requested_for_department_id` (REQUIRED in the template when `sequenceScope` is `DEPARTMENT_YEAR`) |
| `{typeCode}` | The document type's `type_code` |

A template MUST contain `{sequence}` exactly once (S5). Unknown tokens are an ERROR. Numbers are assigned once at Submit, between the `before_document_number_assign` and `after_document_number_assign` hooks, and never reassigned (numbering state: `document_type_numbering_rules`, Database Schema §6.3).

---

## 4. Workflow Selection Rules

Evaluated at submit by the `before_workflow_select` stage: ascending `priority`, first rule whose `condition` is `true` wins; the fallback rule is evaluated last regardless of priority.

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `workflowKey` | `string` | Yes | JWSS `workflowKey`. Resolves to the latest `ACTIVE` revision at submit time. *Kelir note (2026-10-10):* Kelir binds a specific revision id, not the key (`document_type_workflows.workflow_definition_id`, [Database Schema](../design/02.%20Database%20Schema.md) §6.4), so nothing resolves at submit. A binding to a `DEPRECATED` revision is refused at submit with `WORKFLOW_NOT_PUBLISHED`, and the next rule is not tried ([JWSS](JSON%20Workflow%20Schema.md) §9, [#573](https://github.com/sujanto-gaws/kelir/issues/573)). A binding to a revision id that is not this tenant's workflow definition, another tenant's or none, is refused at submit with `WORKFLOW_NOT_FOUND` (added 2026-11-07, [#774](https://github.com/sujanto-gaws/kelir/issues/774)). |
| `condition` | `object` | No | JSON Logic over the condition context (JWSS §6.1). Absent = fallback rule. |
| `priority` | `integer` | No (default `100`) | Lower evaluated first. Unique among the rules, an omitted one counting as `100` (S11, added 2026-12-17, [#1153](https://github.com/sujanto-gaws/kelir/issues/1153)). *Kelir note (2026-12-17):* `POST /document-types` takes `workflows[].priority`, whose default is `1`, not `100`, so a converter between the two shapes writes the number rather than omitting it. |

Exactly one rule MUST omit `condition` (S3) — every document type always has a selectable workflow, so `before_workflow_select` can only fail by hook veto, never by exhaustion.

```json
"workflowSelectionRules": [
  { "workflowKey": "purchase_requisition_standard",
    "condition": { "<=": [ { "var": "formData.amount" }, 10000000 ] }, "priority": 10 },
  { "workflowKey": "purchase_requisition_high_value",
    "condition": { ">":  [ { "var": "formData.amount" }, 10000000 ] }, "priority": 20 },
  { "workflowKey": "purchase_requisition_standard" }
]
```

---

## 5. Attachment Rules

Enforced by the core `before_document_submit` handler `core:require_attachment`; normalized into `document_type_attachment_rules` (Database Schema §6.5).

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `category` | `string` | Yes | `attachment_categories.category_code` (`QUOTATION`). MUST exist (S4). |
| `requiredIf` | `object` | No | JSON Logic; absent = always required. |
| `maxFileSize` | `integer` | No | Bytes; omitted = platform default. |
| `allowedMimeTypes` | `array` | No (default `[]` = all permitted types) | e.g. `["application/pdf"]`. |

```json
"attachmentRules": [
  { "category": "QUOTATION",
    "requiredIf": { ">": [ { "var": "formData.amount" }, 10000000 ] },
    "allowedMimeTypes": ["application/pdf"] }
]
```

---

## 6. Hooks

Each entry is a **Hook Registration Entry** per the [Lifecycle Hook Contract](Lifecycle%20Hook%20Contract.md) §3 with `hook` REQUIRED, normalized into `document_lifecycle_hooks` scoped to this document type. `priority` defaults to 100 and SHOULD lie in the document-type band 100–299 (architectures/01 §12.4.3).

```json
"hooks": [
  { "hook": "before_document_approve", "handler": "core:check_approval_limit", "priority": 200 },
  { "hook": "after_document_complete",
    "handler": "plugin:erp-connector:post_purchase_requisition", "priority": 500 }
]
```

---

## 7. Master-Data Change Configuration

Present only when completing a document of this type writes to a master data registry (concepts/03 §5).

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `entityType` | `string` | Yes | Enum: `PARTY`, `SUPPLIER`, `CUSTOMER`, `EMPLOYEE`, `FACILITY`, `PRODUCT`, `SERVICE`. *Kelir note (2026-12-17, [#1153](https://github.com/sujanto-gaws/kelir/issues/1153)):* Kelir governs `PARTY` and `FACILITY` only, the two it can route a change for, and refuses any other `targetEntityType` with a 422, `ENTITY_NOT_GOVERNABLE`. |
| `allowedActions` | `array` | Yes | Non-empty subset of `CREATE`, `UPDATE`, `DEACTIVATE`. |

The document's `entity_type` / `entity_id` / `target_action` columns (Database Schema §6.6) are constrained by this configuration; the write itself happens in the `before_document_post` / `after_document_post` stage via the core master-data handler, stamping `created_by_document_id` / `last_updated_by_document_id`.

---

## 8. Activation Validation Rules

A document type failing any ERROR rule MUST remain `DRAFT`.

| Rule | Level | Requirement |
| :--- | :--- | :--- |
| **S1** | ERROR | Aggregate validates against the DTDS Meta-Schema; `version` major is supported. |
| **S2** | ERROR | `formKey` references a form with a `PUBLISHED` revision; `listKey` (if present) references an `ACTIVE` list. |
| **S3** | ERROR | Every `workflowSelectionRules[].workflowKey` references a workflow with an `ACTIVE` revision; exactly one rule omits `condition`. |
| **S4** | ERROR | Every `attachmentRules[].category` and `retentionPolicyCode` (if present) exists. |
| **S5** | ERROR | Numbering template: `{sequence}` exactly once, all tokens recognized, `{department}` present iff `sequenceScope` is `DEPARTMENT_YEAR`. |
| **S6** | ERROR | All `condition` / `requiredIf` logic uses ~~registry operators only~~ only the operators of the registry's **§2.5 conditional tier**, as JWSS §6.2 does (corrected 2026-10-09: *registry operators* read literally as §2.1 and §2.2, the `calculate` sections, which forbid the `<=` and `>` of §4, §5 and §9's examples), and every `{"var": ...}` path resolves within the condition context or the bound form's data keys. |
| **S7** | ERROR | Every `hooks[].hook` is in the lifecycle hook catalogue; handler references resolve (unknown plugin = ERROR, disabled = WARNING). |
| **S8** | ERROR | `masterData` present iff the type writes master data; `category: "MASTER_DATA"` without a `masterData` block is an ERROR. |
| **S9** | WARNING | `hooks[].priority` outside the document-type band 100–299. |
| **S10** | WARNING | Changing `numbering.template` or `sequenceScope` on an active type (already-issued numbers are never reassigned; sequences continue per §3.1). |
| **S11** | ERROR | Every `workflowSelectionRules[].priority` is unique, an omitted one counting as `100`: the first match wins, so two rules at one priority would leave the choice to their order. The fallback rule counts too, though §4 evaluates it last, as Kelir's API counts it (added 2026-12-17, [#1153](https://github.com/sujanto-gaws/kelir/issues/1153)). |

---

## 9. Example

```json
{
  "documentTypeKey": "purchase_requisition",
  "version": "1.0.0",
  "name": "Purchase Requisition",
  "description": "Request to purchase goods or services",
  "category": "PROCUREMENT",
  "formKey": "purchase_requisition_form",
  "listKey": "purchase_requisition_list",
  "numbering": { "template": "PR-{year}-{sequence}", "sequenceScope": "YEAR", "sequencePadding": 6 },
  "workflowSelectionRules": [
    { "workflowKey": "purchase_requisition_standard",
      "condition": { "<=": [ { "var": "formData.amount" }, 10000000 ] }, "priority": 10 },
    { "workflowKey": "purchase_requisition_high_value",
      "condition": { ">":  [ { "var": "formData.amount" }, 10000000 ] }, "priority": 20 },
    { "workflowKey": "purchase_requisition_standard" }
  ],
  "attachmentRules": [
    { "category": "QUOTATION",
      "requiredIf": { ">": [ { "var": "formData.amount" }, 10000000 ] },
      "allowedMimeTypes": ["application/pdf"] }
  ],
  "hooks": [
    { "hook": "before_document_submit", "handler": "core:check_budget", "priority": 150,
      "config": { "budgetSource": "cost_center" } },
    { "hook": "after_document_complete",
      "handler": "plugin:erp-connector:post_purchase_requisition", "priority": 500 }
  ],
  "defaultSecurityLevel": "INTERNAL",
  "retentionPolicyCode": "FINANCE_10Y"
}
```

---

## 10. Companion Documents

| Document | Role |
| :--- | :--- |
| [JSON Form Schema (JFSS)](JSON%20Form%20Schema.md) | The bound form definition (`formKey`) |
| [JSON Workflow Schema (JWSS)](JSON%20Workflow%20Schema.md) | The selectable workflows and the shared condition context |
| [Lifecycle Hook Contract (LHCS)](Lifecycle%20Hook%20Contract.md) | `hooks` entry shape |
| [JFSS Calculation Rule Registry](JFSS%20Calculation%20Rule%20Registry.md) | Permitted condition operators: its §2.5 conditional tier (S6) |
| [architectures/01 §10.4, §12](../architectures/01.%20Basic%20Framework%20Concept%20and%20Architecture.md) | Document type concept and lifecycle |
| [Database Schema §6](../design/02.%20Database%20Schema.md) | Normalized storage tables |

---

## 11. Revision History

This specification is a **`Draft Standard`** ([naming convention](../standards/02.%20Naming%20Convention.md) §10.1), so a change is recorded here rather than by moving the version, as [JWSS](JSON%20Workflow%20Schema.md) §12 records its own. Changes before this table are dated in place (§1.1, §1.3, §4, S6).

| Revision | Date | Change |
| :--- | :--- | :--- |
| **R-1** | 2026-10-21 | **§4's, §5's and §9's examples read the amount as `formData.amount`, not `document.amount`** — [#706](https://github.com/sujanto-gaws/kelir/issues/706), **D-115** B. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. The examples follow the condition context these conditions share with JWSS (§1.1), and [JWSS](JSON%20Workflow%20Schema.md) §6.1 drops `document.amount` in its R-17: a document has no amount of its own, so a condition wanting one reads the form. Nothing in Kelir evaluates a `workflowSelectionRules[].condition` or a `requiredIf` today, so no behaviour changes. |
| **R-2** | 2026-11-07 | **§1's and §4's Kelir notes say a binding naming no workflow definition of the type's tenant is refused at submit** — [#774](https://github.com/sujanto-gaws/kelir/issues/774), construction plan 21 row 30. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. Kelir binds a revision id, which only a row written directly can point at another tenant's revision or at none; a submit selecting such a binding answered 500, and now answers 422 `WORKFLOW_NOT_FOUND` at `documentTypeId`, writing nothing. Which binding is selected is unchanged. |
| **R-3** | 2026-12-10 | **§2 says `type_code` is created upper-case, and that a type stored before may be lower-case** — [#873](https://github.com/sujanto-gaws/kelir/issues/873), the product owner's rulings in plan 23 §8 and of 2026-12-10. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. `documentTypeKey`'s normalization to an upper-cased `type_code` was stated and not enforced: Kelir's `POST /document-types` stored `typeCode` as sent. It now upper-cases it in ASCII after trimming, and refuses with a 409 a create whose code equals a live type's code of the tenant once both are upper-cased. Rows stored before are left as they are. Nothing is struck. |
| **R-4** | 2026-12-16 | **The meta-schema's `numbering.template` pattern accepts `{sequence}` anywhere, once** — [#1138](https://github.com/sujanto-gaws/kelir/issues/1138), found by K1's test (`kelir-backend/tests/dtds_meta_schema.rs`). **No change to the shape but this one pattern**: no property is added, removed or re-typed. Its lookahead `(?=(?:[^{]*\{sequence\}){1}…` matched only when `{sequence}` was the template's first **brace** token, a literal prefix allowed, so `PR-{sequence}` passed and this specification's own `PR-{year}-{sequence}` (§1.2, §3, §9) was refused, which §3.1 and S5 allow. **It also narrows**: the old negative lookahead sat after the first `{sequence}`, so it refused three and wrongly accepted exactly two, `PR-{sequence}-{sequence}`. The pattern is now `(?=.*\{sequence\})(?!.*\{sequence\}.*\{sequence\})` before the same token grammar. It accepts `{sequence}` once anywhere, as S5 and §3.1 already allowed, and refuses it twice, as S5 requires: an aggregate with two `{sequence}` tokens, which S5 already refused, now fails S1 too. Nothing that conformed to S5 is refused. **The version stays 1.0.0**: DTDS is a `Draft Standard`, so this revision is recorded here without moving the version, as [JWSS](JSON%20Workflow%20Schema.md) §12 records its own meta-schema changes at 1.0.0. Kelir's server never ran this meta-schema (it validates its own API shape in `document_type/domain.rs`), so no Kelir behaviour changes. The note under the meta-schema now says it is extracted, where its copies are, and that it needs LHCS's to compile. |
| **R-5** | 2026-12-17 | **`name` holds at most 200 characters, `category` at most 64, and selection priorities are unique (S11)** — [#1153](https://github.com/sujanto-gaws/kelir/issues/1153), the product owner's rulings of 2026-12-17 on the five rules K1's test found this specification and Kelir's API deciding differently. **The meta-schema changes in two places**: `name` gains `maxLength: 200` and `category` gains `maxLength: 64`, both the lengths Kelir already refused past. No property is added, removed or re-typed. **It narrows**: an aggregate with a longer `name` or `category`, or with two rules at one priority, conformed before and does not now; Kelir already refused each of them. S11 is not in the meta-schema, which cannot compare one property across an array's items. **Kelir's API moves to §2 on two**: a `typeCode` outside the `documentTypeKey` grammar once upper-cased, or over 60 characters, and a new or changed `category` outside its pattern are refused with a 422. **Two differences stand** and are noted in place: the default `priority` (§4) and the record types Kelir governs (§7). **The version stays 1.0.0**, as R-4 says why. |
| **R-6** | 2026-12-20 | **§1's Kelir note says Kelir's API does not carry the aggregate** — [#1183](https://github.com/sujanto-gaws/kelir/issues/1183), found while writing the [API Stability Policy](../standards/07.%20API%20Stability%20Policy.md) ([#1144](https://github.com/sujanto-gaws/kelir/issues/1144)). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. §1 said the document type builder edits the aggregate, that import/export and `POST /document-types` carry it, and that `GET /document-types/{id}` re-projects it. In Kelir as built, the create, update and read routes use Kelir's own shape, no import or export of the aggregate exists, and no screen edits it. The note says so in place, and says that §1.3's items 1 and 4 and S1 bind the first Kelir route that accepts or emits the aggregate. [Database Schema](../design/02.%20Database%20Schema.md) §6.2's sentence that the builder and import/export APIs exchange it is restated with it. Nothing is struck, and no Kelir behaviour changes. |

---

# DTDS v1.0.0 Meta-Schema

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://kelir.dev/schemas/dtds-meta-v1.0.0.json",
  "title": "DTDS Document Type Definition",
  "type": "object",
  "required": ["documentTypeKey", "version", "name", "formKey", "numbering", "workflowSelectionRules"],
  "additionalProperties": false,
  "properties": {
    "documentTypeKey": { "type": "string", "pattern": "^[a-z][a-z0-9_]*$", "maxLength": 60 },
    "version": { "type": "string", "pattern": "^1\\.[0-9]+\\.[0-9]+$" },
    "name": { "type": "string", "minLength": 1, "maxLength": 200 },
    "description": { "type": "string" },
    "category": { "type": "string", "pattern": "^[A-Z][A-Z0-9_]*$", "maxLength": 64 },
    "formKey": { "type": "string", "minLength": 1 },
    "listKey": { "type": "string" },
    "numbering": {
      "type": "object",
      "required": ["template"],
      "additionalProperties": false,
      "properties": {
        "template": { "type": "string", "pattern": "^(?=.*\\{sequence\\})(?!.*\\{sequence\\}.*\\{sequence\\})[A-Za-z0-9._/-]*(\\{(year|month|sequence|department|typeCode)\\}[A-Za-z0-9._/-]*)+$" },
        "sequenceScope": { "enum": ["GLOBAL", "YEAR", "MONTH", "DEPARTMENT_YEAR"], "default": "YEAR" },
        "sequencePadding": { "type": "integer", "minimum": 1, "maximum": 12, "default": 6 }
      }
    },
    "workflowSelectionRules": {
      "type": "array",
      "minItems": 1,
      "items": {
        "type": "object",
        "required": ["workflowKey"],
        "additionalProperties": false,
        "properties": {
          "workflowKey": { "type": "string", "pattern": "^[a-z][a-z0-9_]*$" },
          "condition": { "type": "object" },
          "priority": { "type": "integer", "minimum": 0, "default": 100 }
        }
      }
    },
    "attachmentRules": {
      "type": "array",
      "default": [],
      "items": {
        "type": "object",
        "required": ["category"],
        "additionalProperties": false,
        "properties": {
          "category": { "type": "string", "pattern": "^[A-Z][A-Z0-9_]*$" },
          "requiredIf": { "type": "object" },
          "maxFileSize": { "type": "integer", "exclusiveMinimum": 0 },
          "allowedMimeTypes": { "type": "array", "default": [],
                                "items": { "type": "string", "pattern": "^[a-z-]+/[A-Za-z0-9.+*-]+$" } }
        }
      }
    },
    "hooks": {
      "type": "array",
      "default": [],
      "items": {
        "allOf": [
          { "$ref": "https://kelir.dev/schemas/lhcs-meta-v1.0.0.json#/$defs/hookRegistrationEntry" },
          { "required": ["hook", "handler"] }
        ]
      }
    },
    "masterData": {
      "type": "object",
      "required": ["entityType", "allowedActions"],
      "additionalProperties": false,
      "properties": {
        "entityType": { "enum": ["PARTY", "SUPPLIER", "CUSTOMER", "EMPLOYEE",
                                 "FACILITY", "PRODUCT", "SERVICE"] },
        "allowedActions": { "type": "array", "minItems": 1, "uniqueItems": true,
                            "items": { "enum": ["CREATE", "UPDATE", "DEACTIVATE"] } }
      }
    },
    "defaultSecurityLevel": { "enum": ["PUBLIC", "INTERNAL", "CONFIDENTIAL", "RESTRICTED"],
                              "default": "INTERNAL" },
    "defaultPriority": { "enum": ["LOW", "NORMAL", "HIGH", "URGENT"], "default": "NORMAL" },
    "retentionPolicyCode": { "type": "string", "pattern": "^[A-Z][A-Z0-9_]*$" }
  }
}
```

~~The meta-schema will be extracted to `docs/schema/dtds-meta-v1.0.0.json` when the activation validator is implemented; until then, this block is the normative artifact.~~ The meta-schema is extracted to [`docs/schema/dtds-meta-v1.0.0.json`](dtds-meta-v1.0.0.json), with a copy in the `kelir-schema` crate at `kelir-backend/kelir-schema/src/document_type/dtds-meta-v1.0.0.json`, because the release image builds from `kelir-backend/` alone; this block remains the normative artifact ([ADR-0053](../architectures/adr/0053.%20The%20Schema%20Crate%20Is%20a%20Workspace%20Member%20Inside%20kelir-backend%20and%20Carries%20Kelir's%20Release%20Version.md)). `kelir-backend/tests/dtds_meta_schema.rs` holds this block, the extracted file and the copy equal, and compiles the copy. **It is not self-contained**: `hooks` items `$ref` the LHCS meta-schema's `hookRegistrationEntry` by URI~~, and LHCS's meta-schema is not extracted, so a consumer compiling it registers [LHCS](Lifecycle%20Hook%20Contract.md)'s fenced block under `https://kelir.dev/schemas/lhcs-meta-v1.0.0.json` first, as the test does~~. [LHCS](Lifecycle%20Hook%20Contract.md)'s meta-schema is extracted too, with a copy in the crate, and `kelir_schema::document_type::validator()` compiles this one with it registered under `https://kelir.dev/schemas/lhcs-meta-v1.0.0.json`, so a consumer needs nothing outside the crate; the test uses that validator (struck and restated 2026-12-18, [#1154](https://github.com/sujanto-gaws/kelir/issues/1154)). No activation validator exists yet (struck and restated 2026-12-16, [#1138](https://github.com/sujanto-gaws/kelir/issues/1138)). ~~Reference resolution (S2–S4, S7), the single-fallback rule (S3), operator and var-path checks (S6), and master-data consistency (S8) require registry state and MUST be enforced by the activation validator in code.~~ Reference resolution (S2–S4, S7, and S3's `workflowKey` half), operator and var-path checks (S6), and whether the type writes master data (S8's first half) require registry state. S3's single fallback (exactly one rule omits `condition`), S5's `{department}` iff `DEPARTMENT_YEAR`, S8's `category: "MASTER_DATA"` without a `masterData` block, and S11's unique priorities (added 2026-12-17, [#1153](https://github.com/sujanto-gaws/kelir/issues/1153)) are structural, but this meta-schema does not express them. All of these MUST be enforced by the activation validator in code (restated 2026-12-16: the single fallback and the `MASTER_DATA` check were filed under registry state). The `template` pattern approximates §3.1; the validator remains authoritative for token grammar.
