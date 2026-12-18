# Lifecycle Hook Contract Specification (LHCS)
**Version:** 1.0.0
**Status:** Draft Standard
**Target Stack:** Rust (Hook Resolver / Engine), Plugin Runtimes
**Last updated:** 2026-12-18

---

## 1. Introduction

The Lifecycle Hook Contract Specification (LHCS) defines the three JSON shapes shared by every participant in the document lifecycle hook system of [architectures/01 §12](../architectures/01.%20Basic%20Framework%20Concept%20and%20Architecture.md):

1. the **Hook Registration Entry** — how a handler is attached to a hook, identical across all four authoring surfaces (core, document type configuration, workflow definition `guards`/`actions`, plugin manifest);
2. the **Hook Invocation Payload** — the context object every handler receives;
3. the **Hook Result** — what a `before_*` handler returns (`CONTINUE` / `MODIFY` / `REJECT`).

This contract is the **plugin ABI** of the lifecycle: a handler written against it runs unchanged whether registered by a plugin, a document type, or a workflow transition. Breaking changes to these shapes are major-version changes to this specification.

### 1.1 Definitions

| Term | Definition |
| :--- | :--- |
| **Hook** | A named extension point at a lifecycle stage (`before_document_submit`). The catalogue is architectures/01 §12.3. |
| **Handler** | The unit of code invoked for one registration entry. Identified by a Handler Reference (§2). |
| **Chain** | All handlers registered for one hook name, merged across sources, ordered by priority. |
| **Before Hook** | Synchronous, inside the caller's transaction; may veto or mutate. Names start `before_`. |
| **After Hook** | Asynchronous, post-commit, dispatched via the outbox; fire-and-forget with retries. Names start `after_`. |
| **Source** | Where a registration came from: `CORE`, `DOCUMENT_TYPE`, `WORKFLOW`, `PLUGIN`. |

### 1.2 Conformance

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**, **MAY**, and **OPTIONAL** are to be interpreted as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

An implementation is **conformant** if it:

1. Validates every registration entry against the LHCS Meta-Schema before accepting it (publish, plugin enable, or configuration save).
2. Delivers to every handler an invocation payload valid against §4, and interprets results exactly per §5.
3. Executes chains with the ordering, timeout, isolation, and logging rules of architectures/01 §12.5 — those execution semantics are normative for this contract even though they are specified there.
4. Records every execution in `document_hook_executions` regardless of source.

Where this document and the Meta-Schema disagree, **the Meta-Schema is normative**.

---

## 2. Handler Reference Grammar

A handler reference is a string naming executable code:

```text
core:<handler_name>                     e.g. core:require_attachment
plugin:<pluginId>:<handler_name>        e.g. plugin:erp-connector:reserve_budget
```

- `<pluginId>` is the kebab-case plugin id (the `plugin.json` `pluginId` field, stored as `plugins.plugin_code`).
- `<handler_name>` is `snake_case`.
- Pattern: `^(core:[a-z][a-z0-9_]*|plugin:[a-z][a-z0-9-]*:[a-z][a-z0-9_]*)$`
- A reference MUST resolve at registration time: unknown `core:` handlers are an ERROR; `plugin:` handlers of an unknown plugin are an ERROR, of a disabled plugin a WARNING (the entry stays registered but inert until the plugin is enabled).

---

## 3. Hook Registration Entry

The single shape used by document type configuration (`document_lifecycle_hooks`), workflow `guards`/`actions` (JWSS §7), and plugin manifests (`plugin_hooks`).

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `hook` | `string` | Yes* | Hook name from the catalogue (architectures/01 §12.3). *In JWSS `guards`/`actions` the hook name is implied (`before_workflow_transition` / `after_workflow_transition`) and MAY be omitted; if present it MUST match the implied name. |
| `handler` | `string` | Yes | Handler Reference (§2). |
| `priority` | `integer` | No | Execution order, ascending. Defaults to the floor of the source's band (§3.1). |
| `config` | `object` | No (default `{}`) | Handler-specific configuration, passed verbatim in the invocation payload. |
| `isEnabled` | `boolean` | No (default `true`) | Disabled entries stay registered but are skipped by the resolver. |

### 3.1 Priority Bands

| Band | Source |
| :--- | :--- |
| 0 – 99 | `CORE` |
| 100 – 299 | `DOCUMENT_TYPE` |
| 300 – 499 | `WORKFLOW` |
| 500 + | `PLUGIN` |

Lower runs first; ties resolve by registration order. Entries outside their source's band are accepted with a WARNING — the bands are a convention that keeps merged chains predictable, not a hard constraint.

### 3.2 Kind Constraint

A `before_*` hook name MUST NOT be registered with an after-only semantic expectation and vice versa; the validator rejects a registration whose hook name is not in the catalogue for the entry's position (e.g. an `after_*` name inside JWSS `guards`). The same constraint applies to the **handler** as well as the hook name: a handler declares the kind it serves, and one that cannot serve the entry's position is rejected (§5.3).

---

## 4. Hook Invocation Payload

Every handler receives one JSON object. Field availability varies by stage; fields not applicable to the stage are `null`, never absent — handlers can rely on the full shape.

| Property | Type | Description |
| :--- | :--- | :--- |
| `hookName` | `string` | The hook being executed. |
| `stage` | `string` | Lifecycle stage enum: `CREATE`, `UPDATE`, `VALIDATE`, `ATTACHMENT`, `COMMENT`, `VERSION`, `SUBMIT`, `NUMBERING`, `WORKFLOW_SELECT`, `TRANSITION`, `TASK_ASSIGN`, `DECIDE`, `TASK_COMPLETE`, `DELEGATE`, `ESCALATE`, `POST`, `COMPLETE`, `CANCEL`, `ARCHIVE`, `PURGE`. |
| `source` | `string` | Registration source of this handler: `CORE`, `DOCUMENT_TYPE`, `WORKFLOW`, `PLUGIN`. |
| `tenantId` | `string` | — |
| `documentId` | `string` | — |
| `documentTypeKey` | `string` | The document type's `document_types.type_code` exactly as stored, upper-case as [DTDS](Document%20Type%20Definition%20Schema.md) §2 normalizes it (`"PURCHASE_REQUISITION"`) for a type created since [#873](https://github.com/sujanto-gaws/kelir/issues/873), and possibly lower-case for one stored before, which is given as stored; never DTDS §2's lower-case key (`"purchase_requisition"`) for a type created upper-case (added 2026-11-04, R-4). |
| `currentStatus` | `string` \| `null` | Platform status before the action. |
| `targetStatus` | `string` \| `null` | Platform status after the action, when the action changes status. |
| `actorUserId` | `string` \| `null` | `null` for system/scheduler-initiated stages (e.g. `PURGE`). |
| `formData` | `object` | Current form data payload (JFSS payload shape). |
| `metadata` | `object` | Promoted document metadata key–values. |
| `workflowContext` | `object` \| `null` | `{ "workflowKey", "workflowRevision", "instanceId", "state", "transition": { "from", "to", "action" } \| null, "taskId": string \| null }`. `null` before an instance exists and after it completes. |
| `subject` | `object` \| `null` | Stage-specific subject: the attachment (`ATTACHMENT`), comment (`COMMENT`), task (`TASK_*`, `DECIDE`), or version (`VERSION`) being acted on. `null` elsewhere. |
| `config` | `object` | The registration entry's `config`, verbatim. |
| `correlationId` | `string` | Propagated to logs, outbox events, and integration calls. |
| `invokedAt` | `string` (date-time) | — |

The payload is **read-only** except through the `MODIFY` result (§5). Handlers MUST NOT write `documents.status` or other engine-owned state directly (architectures/01 §12.5).

---

## 5. Hook Result

### 5.1 Before Hooks

A `before_*` handler MUST return:

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `result` | `string` | Yes | Enum: `CONTINUE`, `MODIFY`, `REJECT`. |
| `formData` | `object` | Conditional | REQUIRED for `MODIFY` when mutating form data; the engine replaces the payload's `formData` for the remainder of the chain and the action. MUST be omitted otherwise. |
| `metadata` | `object` | No | With `MODIFY`: replacement promoted metadata. |
| `rejectCode` | `string` | Conditional | REQUIRED for `REJECT`. Machine-readable, `SCREAMING_SNAKE_CASE` (e.g. `BUDGET_EXCEEDED`). |
| `rejectMessage` | `string` | Conditional | REQUIRED for `REJECT`. Human-readable. |
| `details` | `array` | No | With `REJECT`: `[{ "field", "message" }]` entries for field-level surfacing. |

Semantics:

- `CONTINUE` — chain proceeds unchanged.
- `MODIFY` — chain proceeds with the returned data. Later handlers see the modified payload. Modifications MUST still validate against the document's form schema; the engine re-validates after the chain.
- `REJECT` — chain stops, the transaction rolls back, the API returns the error of §6. A timeout is treated as `REJECT` with `rejectCode: "HOOK_TIMEOUT"`.

### 5.2 After Hooks

An `after_*` handler returns nothing meaningful to the chain — the action is already committed. It MUST be **idempotent** (delivery is at-least-once via the outbox) and reports only success/failure; failure triggers the outbox retry schedule and, on repeated failure, the circuit breaker (architectures/01 §12.5).

- **Success** is recorded in the execution log (§7) as `CONTINUE`.
- **Failure or timeout** is recorded as `ERROR`, with the error message. A timeout is a retryable failure, not a `REJECT` (architectures/01 §12.5).
- `MODIFY` and `REJECT` are never recorded for an after-hook. Nothing it returns can change or veto what has committed.
- **An after-hook's payload (§4) is read at delivery, not at commit** ([SDD](../design/01.%20System%20Design%20Document.md) §8.5.4): `currentStatus`, `formData`, `metadata`, `workflowContext` and its `state` are the document and the instance as they stand when the event is delivered, which a later transition may already have moved, so `workflowContext` is present even for an instance that completed before delivery; only `workflowContext.transition` and `targetStatus` are the delivered transition's.

The retry schedule, the dead letter and the circuit breaker are the outbox worker's, not the handler's; Kelir's are in [SDD](../design/01.%20System%20Design%20Document.md) §8.5.4.

### 5.3 Handler Kind

Every handler declares the kind of position it serves: **before**, **after**, or **both**. A handler whose only meaningful results are `MODIFY` or `REJECT` is before-only, because after commit a write is not a write and a veto is not a veto.

- A registration placing a before-only handler in an `after_*` position (including JWSS `actions`) MUST be rejected at registration time with `HANDLER_KIND_MISMATCH`.
- A before-only handler reached in an after position anyway — by an entry accepted before this rule — MUST be recorded as `ERROR` and MUST NOT make the delivery retryable: the failure is permanent, and the rest of the chain runs.

| Kelir `core:` handler | Kind |
| :--- | :--- |
| `core:continue_always` | both |
| `core:set_form_field` | before |
| `core:reject_when` | before |

---

## 6. Rejection Error Mapping

A `REJECT` from any before-handler surfaces as the standard error envelope (SDD §12.3) with the hook's code and message nested:

```json
{
  "success": false,
  "error": {
    "code": "HOOK_REJECTED",
    "message": "Budget exceeded for cost center CC-4400",
    "details": [
      { "field": "amount", "message": "Remaining budget is 8,500,000" },
      { "field": "_hook",  "message": "BUDGET_EXCEEDED by core:check_budget (before_document_submit)" }
    ]
  }
}
```

- `error.code` is always `HOOK_REJECTED`; the handler's `rejectCode` appears in the `_hook` detail entry together with the handler reference and hook name.
- `error.message` is the handler's `rejectMessage`.
- Handler-supplied `details` entries pass through ahead of the `_hook` entry.

---

## 7. Execution Log Shape

Every execution — any source, any result — is recorded in `document_hook_executions` ([Database Schema](../design/02.%20Database%20Schema.md) §6.12) with the handler's `source`, `hook_name`, `handler_reference`, `result` (`CONTINUE` / `MODIFY` / `REJECT` / `ERROR`; an after-hook is only ever `CONTINUE` or `ERROR`, §5.2), `duration_ms`, `error_message` when the result is `ERROR`, and for workflow-sourced handlers the `workflow_transition_ref` (`<workflowKey>@<revision>:<from>-><to>`). `GET /documents/{id}/hooks/resolved` exposes the merged chain for debugging (architectures/01 §12.7).

The log is also the **circuit breaker's input**: consecutive failures are counted from it for every source, not from a plugin-only table ([Database Schema](../design/02.%20Database%20Schema.md) §13.7).

---

## 8. Companion Documents

| Document | Role |
| :--- | :--- |
| [architectures/01 §12](../architectures/01.%20Basic%20Framework%20Concept%20and%20Architecture.md) | Hook catalogue, lifecycle stages, execution rules (normative for execution semantics) |
| [JSON Workflow Schema](JSON%20Workflow%20Schema.md) | `guards`/`actions` authoring surface embedding the Registration Entry |
| [architectures/04 §4.6](../architectures/04.%20Kelir%20Plugin%20and%20Extension%20Management%20Concept.md) | Plugin hook subscription and sandboxing |
| [Database Schema §6.11–6.12](../design/02.%20Database%20Schema.md) | Registry and execution log tables |

---

## 9. Revision History

This specification is a **`Draft Standard`** ([naming convention](../standards/02.%20Naming%20Convention.md) §10.1), so a change is recorded here rather than by moving the version, as [JWSS](JSON%20Workflow%20Schema.md) §12 does. The version starts carrying that signal when the specification becomes an `Active Standard`.

| Revision | Date | Change |
| :--- | :--- | :--- |
| **R-1** | 2026-09-24 | **§5.2 says how an after-hook's success and failure are logged, §5.3 gives a handler a kind, and §7 says the log feeds the circuit breaker** — [#519](https://github.com/sujanto-gaws/kelir/issues/519), [ADR-0041](../architectures/adr/0041.%20Every%20Workflow%20Transition%20Writes%20an%20Outbox%20Event,%20and%20After-Hooks%20Are%20Its%20First%20Consumer.md). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. §5.2 settles a mapping `document_hook_executions.result` could not express before (success is `CONTINUE`, failure `ERROR`). §5.3 is a **narrowing at registration**: `actions` naming a before-only handler was accepted and is now refused, and one stored before the rule logs `ERROR` rather than doing nothing silently. |
| **R-2** | 2026-10-08 | **§5.2 says an after-hook's payload is read at delivery**: `currentStatus`, `formData`, `metadata`, `workflowContext` and `workflowContext.state` as they stand when the event is delivered, `workflowContext.transition` and `targetStatus` as the delivered transition's. It states what [ADR-0041](../architectures/adr/0041.%20Every%20Workflow%20Transition%20Writes%20an%20Outbox%20Event,%20and%20After-Hooks%20Are%20Its%20First%20Consumer.md) built and SDD §8.5.4 already said; found by the `v0.9.0` schema gate. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. §4's *`null` … after it completes* does not reach an after-hook delivered once its instance has completed: it is given the instance's context. |
| **R-3** | 2026-10-21 | **A guard's `targetStatus` is the target state's `mapsToDocumentStatus`, as §4 says** — [#679](https://github.com/sujanto-gaws/kelir/issues/679). A code-conformance note: the engine gave a `before_workflow_transition` guard the edge's target state code, so a guard comparing `targetStatus` to a platform status matched only where a state was named after its status. It now gives the status, as the after-chain already did (§5.2), so a guard and an after-hook on one transition read the same value. Found by the `v0.9.0` schema gate. **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched. No shipped handler reads the field. |
| **R-4** | 2026-11-04 | **§4 says which spelling `documentTypeKey` carries: the stored `document_types.type_code`, not [DTDS](Document%20Type%20Definition%20Schema.md) §2's lower-case key** — [#768](https://github.com/sujanto-gaws/kelir/issues/768). Found by the `schema-guardian` gate on Sprint 24 row 14 ([#706](https://github.com/sujanto-gaws/kelir/issues/706) with [#755](https://github.com/sujanto-gaws/kelir/issues/755)). **No change to the shape**: no property is added, removed or re-typed, and the meta-schema is untouched; it gains no `pattern`, because the stored code's case is not checked (below). §4 gave the field no spelling, and the payload example in [architectures/01](../architectures/01.%20Basic%20Framework%20Concept%20and%20Architecture.md) §12.2 showed the DTDS key, `"purchase_requisition"`, which no handler is given, so a handler written from it never matched. Kelir gives both chains it runs the stored code: an after-hook through `hook_subject` (`hook/repository.rs`), and since #755 a guard through `document.documentTypeKey`, as [JWSS](JSON%20Workflow%20Schema.md) §6.1 states (R-17). **Consumers changed with it**: architectures/01 §12.2's example now reads `"PURCHASE_REQUISITION"`, with a dated note. Its §10.4 and §12.4.1 examples author a DTDS aggregate, where the lower-case key is the one DTDS §2's pattern requires, and are unchanged. **The upper case is DTDS's normalization and the convention, not a check**: Kelir's `POST /document-types` stores `typeCode` trimmed, in the case it was sent, and a payload carries it as stored. Giving a handler the lower-case key instead would be a code change and a revision of its own. (Superseded in part by R-5: Kelir now upper-cases a new code.) |
| **R-5** | 2026-12-10 | **§4's `documentTypeKey` is upper-case for a type created since [#873](https://github.com/sujanto-gaws/kelir/issues/873), and drops "which `POST /document-types` does not enforce"** — the product owner's rulings in plan 23 §8 and of 2026-12-10. **No change to the shape**: the value is still the stored `type_code`. `POST /document-types` now upper-cases a new code and refuses a case twin of a live one; a type stored before keeps its spelling. |
| **R-6** | 2026-12-18 | **The meta-schema is extracted to `docs/schema/lhcs-meta-v1.0.0.json`**, with a copy in the `kelir-schema` crate — [#1154](https://github.com/sujanto-gaws/kelir/issues/1154). **No change to the shape**: the block is extracted unchanged. The `kelir-schema` crate's DTDS meta-schema `$ref`s its `hookRegistrationEntry`, and a consumer of the crate had no copy to register; the crate now ships one and compiles DTDS's with it. ~~[JWSS](JSON%20Workflow%20Schema.md) still defines its own registration entry, which is looser than §3's (its note after the meta-schema says how).~~ [JWSS](JSON%20Workflow%20Schema.md)'s `guards` and `actions` entries reference this meta-schema's `hookRegistrationEntry` since its R-30 (restated 2026-12-18, [#1167](https://github.com/sujanto-gaws/kelir/issues/1167)). |

---

# LHCS v1.0.0 Meta-Schema

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://kelir.dev/schemas/lhcs-meta-v1.0.0.json",
  "title": "LHCS Lifecycle Hook Contract",
  "$defs": {
    "handlerReference": {
      "type": "string",
      "pattern": "^(core:[a-z][a-z0-9_]*|plugin:[a-z][a-z0-9-]*:[a-z][a-z0-9_]*)$"
    },
    "hookName": {
      "type": "string",
      "pattern": "^(before|after)_[a-z][a-z0-9_]*$"
    },
    "hookRegistrationEntry": {
      "type": "object",
      "required": ["handler"],
      "additionalProperties": false,
      "properties": {
        "hook": { "$ref": "#/$defs/hookName" },
        "handler": { "$ref": "#/$defs/handlerReference" },
        "priority": { "type": "integer", "minimum": 0, "maximum": 32767 },
        "config": { "type": "object", "default": {} },
        "isEnabled": { "type": "boolean", "default": true }
      }
    },
    "invocationPayload": {
      "type": "object",
      "required": ["hookName", "stage", "source", "tenantId", "documentId", "documentTypeKey",
                   "currentStatus", "targetStatus", "actorUserId", "formData", "metadata",
                   "workflowContext", "subject", "config", "correlationId", "invokedAt"],
      "additionalProperties": false,
      "properties": {
        "hookName": { "$ref": "#/$defs/hookName" },
        "stage": { "enum": ["CREATE", "UPDATE", "VALIDATE", "ATTACHMENT", "COMMENT", "VERSION",
                            "SUBMIT", "NUMBERING", "WORKFLOW_SELECT", "TRANSITION", "TASK_ASSIGN",
                            "DECIDE", "TASK_COMPLETE", "DELEGATE", "ESCALATE", "POST", "COMPLETE",
                            "CANCEL", "ARCHIVE", "PURGE"] },
        "source": { "enum": ["CORE", "DOCUMENT_TYPE", "WORKFLOW", "PLUGIN"] },
        "tenantId": { "type": "string" },
        "documentId": { "type": "string" },
        "documentTypeKey": { "type": "string" },
        "currentStatus": { "type": ["string", "null"] },
        "targetStatus": { "type": ["string", "null"] },
        "actorUserId": { "type": ["string", "null"] },
        "formData": { "type": "object" },
        "metadata": { "type": "object" },
        "workflowContext": {
          "type": ["object", "null"],
          "required": ["workflowKey", "workflowRevision", "instanceId", "state", "transition", "taskId"],
          "additionalProperties": false,
          "properties": {
            "workflowKey": { "type": "string" },
            "workflowRevision": { "type": "integer" },
            "instanceId": { "type": "string" },
            "state": { "type": "string" },
            "transition": {
              "type": ["object", "null"],
              "required": ["from", "to", "action"],
              "additionalProperties": false,
              "properties": {
                "from": { "type": "string" },
                "to": { "type": "string" },
                "action": { "type": "string" }
              }
            },
            "taskId": { "type": ["string", "null"] }
          }
        },
        "subject": { "type": ["object", "null"] },
        "config": { "type": "object" },
        "correlationId": { "type": "string" },
        "invokedAt": { "type": "string", "format": "date-time" }
      }
    },
    "beforeHookResult": {
      "type": "object",
      "required": ["result"],
      "additionalProperties": false,
      "properties": {
        "result": { "enum": ["CONTINUE", "MODIFY", "REJECT"] },
        "formData": { "type": "object" },
        "metadata": { "type": "object" },
        "rejectCode": { "type": "string", "pattern": "^[A-Z][A-Z0-9_]*$" },
        "rejectMessage": { "type": "string", "minLength": 1 },
        "details": {
          "type": "array",
          "items": {
            "type": "object",
            "required": ["field", "message"],
            "additionalProperties": false,
            "properties": {
              "field": { "type": "string" },
              "message": { "type": "string" }
            }
          }
        }
      },
      "allOf": [
        { "if": { "properties": { "result": { "const": "REJECT" } } },
          "then": { "required": ["result", "rejectCode", "rejectMessage"] } },
        { "if": { "properties": { "result": { "const": "CONTINUE" } } },
          "then": { "not": { "anyOf": [ { "required": ["formData"] }, { "required": ["metadata"] } ] } } }
      ]
    }
  }
}
```

~~The meta-schema will be extracted to `docs/schema/lhcs-meta-v1.0.0.json` when the registration validator is implemented; until then, this block is the normative artifact.~~ The meta-schema is extracted to [`docs/schema/lhcs-meta-v1.0.0.json`](lhcs-meta-v1.0.0.json), with a copy in the `kelir-schema` crate at `kelir-backend/kelir-schema/src/hook/lhcs-meta-v1.0.0.json`, because the release image builds from `kelir-backend/` alone; this block remains the normative artifact. It is extracted for [DTDS](Document%20Type%20Definition%20Schema.md), whose `hooks` items `$ref` its `hookRegistrationEntry`~~: the crate registers the copy under this `$id` when it compiles DTDS's meta-schema.~~, and since [JWSS](JSON%20Workflow%20Schema.md) R-30 for JWSS, whose `guards` and `actions` entries do too: the crate registers the copy under this `$id` when it compiles either meta-schema (`hook::compile_with_lhcs`; restated 2026-12-18, [#1167](https://github.com/sujanto-gaws/kelir/issues/1167)). `kelir-backend/tests/lhcs_meta_schema.rs` holds this block, the extracted file and the copy equal (struck and restated 2026-12-18, [#1154](https://github.com/sujanto-gaws/kelir/issues/1154)). Handler-reference resolution (§2), band warnings (§3.1), and kind constraints (§3.2, §5.3) require registry state and MUST be enforced by the registration validator in code.
