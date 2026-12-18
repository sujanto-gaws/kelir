# JFSS Calculation Rule Registry
**Version:** 1.7.3
**Status:** Active Standard
**Last updated:** 2026-12-18
**Pairs with:** JFSS v2.0.1
**Maintainers:** Full-Stack Engineering Team

## 1. Purpose & The Polyglot Contract

The JFSS Calculation Rule Registry defines the standardized JSON Logic operators that can be utilized within the `calculate` property of any component.

> **Since 2026-08-25 the two runtimes run one engine.** Decision **D-10** adopted `datalogic-rs` on the server and its official WebAssembly build on the client, so parity is a property of the artefact rather than a claim two libraries have to keep agreeing on. The contract below is unchanged and still binding — a custom operator is still written twice, in Rust and in JavaScript, and that is where divergence now lives. See [`parity/`](../../parity/README.md).

The registry exists to prevent the "Polyglot Parity Problem" from breaking the tamper-proof calculation pattern. Without it, a frontend developer could use an operator in a calculation that the Vue frontend renders perfectly but the Rust backend cannot recalculate, causing either a 500 error or a silent security bypass where the backend trusts the frontend's calculated value.

### 1.1 The Polyglot Contract
Kelir runs a Vue frontend and a **Rust** backend, so using a calculation operator is a **binding architectural commitment** across exactly two runtimes.

Two, not three: earlier versions of this registry carried a Go column and Go implementations for a backend that does not exist and is not planned. Two runtimes is not a weaker contract than three — the parity problem lives at the language boundary, and there is still a boundary.

Before using an operator in a `calculate` property, the engineering team must ensure:
1. **Frontend Parity:** The operator is supported by `@goplasmatic/datalogic-wasm` (Vue), or registered as a custom operator there.
2. **Backend Parity:** The operator is supported by `datalogic-rs`, or has been explicitly implemented as a custom operator — and that the library **accepts custom operators at all**, which not every candidate does (Section 4).
3. **Tamper-Proof Guarantee:** The backend can recalculate the exact same expression to overwrite the frontend's submitted value, **and can fail loudly if it cannot** (Section 4).

**If an operator is not in this registry, it is FORBIDDEN from use in the `calculate` property — and, since 1.7.0, in the `conditional.logic` property too (§2.5).** The two properties draw on different tiers and the rule over them is the same one: a name this registry does not list is a name no Kelir runtime evaluates.

> **Where that is enforced (2026-08-25, #156).** `POST /rad/forms` and `PUT /rad/forms/{id}` validate a definition against the meta-schema **and** against §2's operator sets, and refuse a non-conforming one with the error envelope rather than storing it. The second check is not redundant with the first: the meta-schema's `jsonLogic` definition accepts any single-key object and says so — *"deep operator/arity validation is deferred to the runtime libraries and the Calculation Rule Registry"* — so without it the adopted engine's whole proprietary surface (`datetime`, `ext-string`, `ext-array`, `ext-math`, `flagd`) reaches stored schemas and evaluates identically on both sides. **Parity is not governance.** Refusing at save rather than at render is deliberate: a definition is written once and rendered thousands of times, and a form that half-renders is worse than one that was never stored.
>
> **On every component, whatever its role (corrected 2026-11-13, v1.7.2, [#948](https://github.com/sujanto-gaws/kelir/issues/948), D-149 A).** The check reads every component's `conditional.logic` against §2.5, a `data` field's, a display's, a layout's and a button's, and `calculate` against the `calculate` tiers on the two roles that carry it, a `data` field and a display (the meta-schema refuses a `calculate` on a layout or a button before this check), through containers and row templates. An operator outside the tier is refused as 422 `VALIDATION_ERROR` with an `OPERATOR_NOT_REGISTERED` detail at the expression's own path, such as `definition.components.2.calculate`. It is refused when the definition is written and again at publish, which re-validates the stored definition, so a draft stored before the correction cannot go live holding one. From [#344](https://github.com/sujanto-gaws/kelir/issues/344) (2026-09-05) until #948 the check read `data` components only, so a display's `calculate` and a layout's or a button's `conditional.logic` were stored with any operator at all. A form published in that window is not re-checked. **§2.3 reaches a display's `calculate` as it always read**: `cat`, `if` and the comparisons are refused there as in a field's.

> ~~**`conditional.logic` is held to a floor, not to a registry.** This document governs `calculate` only, and the tier `conditional.logic` needs is **D-15**'s. Until that is written, the implementation allows the §2.1 base operators plus the comparison and logical ones — derived from §2.3's own stated reason for forbidding those in `calculate`, which is that they return booleans rather than numbers — and refuses everything else. A floor is not a normative set; D-15 owns replacing it. Leaving the tier unbounded was the alternative and is worse: it reopens the door `calculate` closes.~~ **`conditional.logic` is held to §2.5 since 1.7.0** (D-15), not to a floor (struck and restated 2026-11-13, v1.7.2).

---

## 2. Operator Support Matrix

This matrix defines which JSON Logic operators are approved for use in `calculate` properties across both environments.

### 2.1 Base Operators (Universal Support)

These operators are part of the standard JSON Logic specification (jsonlogic.com).

> **The Rust column was measured, not assumed, by the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) (#31) on 2026-08-21.** Earlier versions of this table named `json-logic-rs`, which **does not exist on crates.io**; the marks below were never checked against anything. Every ✅ records a result from `datalogic-rs` 5.2.0.
>
> **D-10 is decided, and both columns are now one engine (2026-08-25, v1.5.0).** ~~is not yet adopted — decision **D-10** is open on which evaluator Kelir takes~~. Kelir takes `datalogic-rs` 5.2.0 (Apache-2.0) on the server and `@goplasmatic/datalogic-wasm` 5.2.0 — the same Rust core compiled to WebAssembly — on the client, replacing `json-logic-js` (MIT). Both sides pin the version exactly, because a version bump is a parity-affecting change, and [`parity/`](../../parity/README.md) fails the build when they stop agreeing. The Vue column therefore no longer records a second implementation's behaviour; it records the same one.
>
> The Go column is gone as of v1.4.0 (decision **D-11**). It was never measured, and no Go backend exists.

| Operator | Description | Vue (`datalogic-wasm`) | Rust (`datalogic-rs`) |
| :--- | :--- | :---: | :---: |
| `var` | Access data by key (supports dot-notation for arrays) | ✅ | ✅ |
| `+` | Addition | ✅ | ✅ |
| `-` | Subtraction | ✅ | ✅ |
| `*` | Multiplication | ✅ | ✅ |
| `/` | Division | ✅ | ✅ |
| `%` | Modulo | ✅ | ✅ |
| `min` | Minimum of array | ✅ | ✅ |
| `max` | Maximum of array | ✅ | ✅ |
| `map` | Transform each element of an array | ✅ | ✅* |
| `filter` | Filter array elements | ✅ | ✅* |
| `reduce` | Reduce array to single value | ✅ | ✅* |
| `all` | Check if all elements match condition | ✅ | ✅* |
| `some` | Check if any element matches condition | ✅ | ✅* |
| `none` | Check that no element matches condition | ✅ | ✅* |

`none` has its row since 1.7.1. Until then this line said it *falls in this tier if a use case arises*, while `rad::domain::jfss::CALCULATE_OPERATORS` accepted it, [`parity/cases.json`](../../parity/README.md) asserted it and §2.5 listed it as coming from here — so the approved set read one way in the matrix and another in the code.

**Status:** ✅ **APPROVED FOR USE**

\* **CI Parity Requirement:** `map`, `filter`, `reduce`, `all`, `some` and `none` are standard JSON Logic operators, but the exact behaviour of the Rust library (argument evaluation, lambda scoping, edge cases such as empty arrays) **must be verified in CI parity tests** before an expression using them ships. Vue and Rust must return identical results for identical inputs.

That verification is **done for `datalogic-rs` 5.2.0**: all eleven array cases in the spike corpus — including empty arrays, a missing source array, and `none` — return identical results to `json-logic-js` 2.0.5.

**The requirement is now met by a gate rather than by a spike (2026-08-25, #154).** ~~The corpus lives in `spikes/jfss-operator-parity/` and is not yet a CI gate; promoting it is Sprint 7 work and depends on D-10.~~ The corpus is [`parity/cases.json`](../../parity/README.md), and both sides assert it in the test job each already has, so a divergence fails the build in the half that caused it. Two things the gate is honest about: it holds Kelir's two sides to **each other** rather than to `json-logic-js`, and the corpus grew from 51 cases to 55 because a mutation survived the original set.

### 2.2 Extended Operators (Conditional Support)

These operators are **NOT** part of the standard JSON Logic specification. They are extensions added by specific library implementations.

| Operator | Description | Vue (`datalogic-wasm`) | Rust (`datalogic-rs`) |
| :--- | :--- | :---: | :---: |
| `sum` | Sum all numbers in an array | ❌ **NOT SUPPORTED** | ❌ **NOT SUPPORTED** |

`sum` is non-standard and requires a custom implementation in **both** environments — no JSON Logic engine ships it, the adopted one included.

Confirmed by the spike: neither candidate Rust crate ships `sum`, and a custom implementation is about ten lines. What the spike also found is that **not every library can accept one** — `jsonlogic-rs` has no registration API at all, and silently returns an unregistered operator's expression instead of failing (§4.1).

**Status:** ⚠️ **REQUIRES CUSTOM IMPLEMENTATION** (See Section 4)

### 2.3 Forbidden Operators

These operators are **strictly forbidden** in `calculate` properties because they cannot be safely evaluated on the backend.

| Operator | Reason for Ban |
| :--- | :--- |
| `if` / `?:` | Conditional logic belongs in the `conditional` property, not `calculate`. |
| `==`, `!=`, `>`, `<` | Comparison operators return booleans, not numeric values. |
| `and`, `or`, `!` | Logical operators return booleans, not numeric values. |
| `cat` | String concatenation is not a numeric calculation. |
| `in` | Array membership check returns boolean. |
| `log` | Side-effect operator, not a pure calculation. |

**Status:** ❌ **FORBIDDEN** in `calculate`.

> ~~**Every operator in this table is *approved* in `conditional.logic`, and the reason above is why** (§2.5). The ban here rests on these operators returning booleans rather than numeric values; a `conditional.logic` expression is required by JFSS §7.1 to evaluate to a boolean, so **the property that disqualifies them from `calculate` is the property that qualifies them for a conditional.** `log` is the exception and stays forbidden in both: it is banned for being a side effect, which no property makes acceptable.~~ **Every operator in this table except `cat` and `log` is *approved* in `conditional.logic`, and the reason above is why** (§2.5). The ban here rests on these operators returning booleans rather than numeric values; a `conditional.logic` expression is required by JFSS §7.1 to evaluate to a boolean, so **the property that disqualifies them from `calculate` is the property that qualifies them for a conditional.** `cat` is outside that argument: it is banned for returning a string, which neither qualifies nor disqualifies it here, so §2.5's table decides, and that table does not list it. `log` stays forbidden in both: it is banned for being a side effect, which no property makes acceptable. (Struck and restated 2026-11-13, v1.7.3, [#828](https://github.com/sujanto-gaws/kelir/issues/828): the struck text approved `cat`, which §2.5 never listed and `CONDITIONAL_OPERATORS` never held; [#950](https://github.com/sujanto-gaws/kelir/pull/950) (D-149) is what holds the code to §2.5 on every role, a `conditional.logic` using `cat` refused as `OPERATOR_NOT_REGISTERED`.)

### 2.4 Generated (Non-Deterministic) Operators

A fourth tier exists for **non-deterministic, server-side operators**. These are permitted **only** in fields declared with `calculateMode: "generated"` (JFSS v2.0.1, S4.2.3 Case C) and are documented in Section 3.3.

**Status:** 🔒 **SERVER-SIDE ONLY, `calculateMode: "generated"` ONLY**


### 2.5 Conditional Operators (`conditional.logic`)

The operators approved inside a component's `conditional.logic`. **This tier was governed by nothing until decision D-15** ([#393](https://github.com/sujanto-gaws/kelir/issues/393)): §1's rule named `calculate` alone, this registry governed `calculate` alone, and §2.3 forbade there precisely the operators a conditional cannot do without. The [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.6 found the gap on 2026-08-21 and it stood for four sprints.

~~**The tier is §2.1 and §2.2 in full, plus §2.3's set.**~~ **The tier is §2.1 and §2.2 in full, plus §2.3's set less `cat` and `log`** (struck and restated 2026-11-13, v1.7.3, [#828](https://github.com/sujanto-gaws/kelir/issues/828): the struck sentence read literally took both, which the table below never listed). A conditional may read and compute — a threshold is a comparison against an arithmetic result — so nothing approved for `calculate` is withheld from it.

| Group | Operators | Source |
| :--- | :--- | :--- |
| Base | `var`, `+`, `-`, `*`, `/`, `%`, `min`, `max`, `map`, `filter`, `reduce`, `all`, `some`, `none` | §2.1 |
| Extended | `sum` | §2.2 |
| Comparison | `==`, `===`, `!=`, `!==`, `>`, `>=`, `<`, `<=` | §2.3, approved here |
| Logical | `and`, `or`, `!`, `!!`, `if`, `?:` | §2.3, approved here |
| Membership and presence | `in`, `missing`, `missing_some` | §2.3 and JSON Logic's presence operators |

**Thirty-two in total**, of which seventeen are approved here and nowhere else.

**Status:** ✅ **APPROVED in `conditional.logic`.** An operator outside this table is FORBIDDEN there, by §1's rule.

**`log` is not in this tier.** §2.3 bans it as a side effect rather than as a wrong return type, and a conditional evaluating a side effect is the same defect in a different property.

**`cat` is not in this tier.** The table above is the tier, and it has never listed `cat`; by §1's rule an operator it does not list is forbidden here. Its return type is not the reason: a conditional's operands need not be booleans, as `+` shows, only the whole expression (JFSS §7.1). Admitting `cat` would be a change to this table, a minor version, not a reading of §2.3.

**`generateInvoiceId` and every §2.4 operator are not in this tier either.** They are non-deterministic and server-side, and a conditional decides what a person sees while they type — a visibility that depended on a sequence number would differ between the browser and the re-evaluation the server performs at submit (S10.2).

> **Where this is enforced.** `rad::domain::jfss::CONDITIONAL_OPERATORS` is this table in code, and `registry_operator_tiers.rs` asserts the two agree name for name. Before 1.7.0 the constant was a *floor* derived from §2.3's stated reason rather than from a normative list — its own doc comment said so, and said D-15 owned making it normative. This is that.

---

## 3. Approved Operator Catalog

### 3.1 Base Operators (Ready to Use)

#### `var` (Variable Access)
Accesses data from the form payload. Supports dot-notation for nested objects and array indices.

**Syntax:**
```json
{ "var": "key" }
{ "var": "array.0" }
{ "var": "array.0.nestedProperty" }
```

**Example:**
```json
{ "var": "items.0.unit_price" }
```

**Implementation Notes:**
- **Vue:** Native support via `@goplasmatic/datalogic-wasm`
- **Rust:** Native support, verified against `datalogic-rs` 5.2.0 (dot-notation, array indices, nested keys, missing keys, and the `{"var": [key, default]}` form)

---

#### `*` (Multiplication)
Multiplies two or more numbers.

**Syntax:**
```json
{ "*": [value1, value2, ...] }
```

**Example (Line Item Total):**
```json
{
  "calculate": {
    "*": [
      { "var": "unit_price" },
      { "var": "quantity" }
    ]
  }
}
```

**Implementation Notes:**
- **All Environments:** Native support
- **Null Safety:** If any operand is `null` or missing, the result is `0` (not `NaN`). This is a JFSS-mandated normalization applied by the wrapper described in Section 7.3, not native library behaviour.

> ⚠️ **This rule is ambiguous, and the ambiguity is load-bearing.** "The result is `0`" can mean *the null operand is treated as `0`* or *the whole expression collapses to `0`*. For `*` the two readings agree, which is why the example above has never exposed the difference — but for `+` they do not: `{"+": [null, 5]}` is `5` under the operand reading and `0` under the expression reading, and the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.4 measured `json-logic-js` and `datalogic-rs` landing on opposite sides of it. `json-logic-js` is not even self-consistent: it takes the expression reading for `+` and `*` and the operand reading for `-`. **Which reading is normative is unresolved and blocks nothing before the Phase 4 renderer**; it must be settled with D-10, with worked examples for `+`, `-`, `*`, and `/` rather than one for `*`.

---

#### `+` (Addition)
Adds two or more numbers.

**Syntax:**
```json
{ "+": [value1, value2, ...] }
```

**Example (Weighted Sum):**
```json
{
  "calculate": {
    "+": [
      { "*": [{ "var": "a.0" }, 1] },
      { "*": [{ "var": "a.1" }, 2] },
      { "*": [{ "var": "a.2" }, 3] }
    ]
  }
}
```

---

#### `/` (Division)
Divides the first number by the second.

**Syntax:**
```json
{ "/": [numerator, denominator] }
```

**Example (Average):**
```json
{
  "calculate": {
    "/": [
      { "var": "total_score" },
      { "var": "score_count" }
    ]
  }
}
```

> ⚠️ **JS property accessors are FORBIDDEN in JSON Logic paths.** A path such as `{ "var": "scores.length" }` only works by accident in JavaScript (it resolves the `.length` property of the array object) and **breaks polyglot parity** — Rust resolves dot-notation strictly as object keys and array indices, and no `length`/`count` operator is registered. Model counts as explicit data fields (as in `score_count` above) instead.

**Implementation Notes:**
- **Division by Zero:** If the denominator is `0`, the expression **does not produce a value**. Evaluation fails and the caller sees an error rather than a number. Both environments configure the engine with `ThrowError` so that `10 / 0`, `10.5 / 0`, `0 / 0` and `10 % 0` behave identically. A field whose calculation fails renders **blank** and does not block typing; a submission carrying one is refused with the JFSS S10.3 error envelope, naming the field. **Changed in v1.6.0 by decision D-24** — see the note below.
- **Non-finite results generally:** everything else that is not a finite number still normalizes to `0` (Section 7.3). `Infinity` must never reach a user or a numeric column.

> ⚠️ **The rule was "the result is `0`" up to v1.5.1, and decision D-24 changed it to a refusal.** The reason is that `0` was never reachable uniformly: the adopted engine offers `ReturnSaturated`, `ThrowError`, `ReturnNull` and `ReturnInfinity`, and its **integer** division path throws under all of them. Under the `ReturnNull` this registry previously implied, `10.5 / 0` normalized to `0` while `10 / 0` threw — one expression behaving two ways depending on whether the numerator happened to be fractional. Delivering a uniform `0` would have meant catching the error and discriminating on the engine's message text, which is not API. **`0` is also the wrong answer**: an average over zero scores is not zero, and persisting `0` for it is the silent-wrong-answer class the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) was written about — the same shape as §6.2's cap, which both sides already refuse rather than zero.

> ⚠️ **Corrected in v1.3.0, and still true of every non-finite result other than division by zero.** Versions up to 1.2.0 gave that wrapper as `Number(result) || 0` and claimed it implemented this rule. **It does not.** `Number(Infinity) || 0` is `Infinity`, because `Infinity` is truthy — the old wrapper normalized `NaN` and left division by zero untouched, so the field rendered `Infinity` and `JSON.stringify` submitted `null`. Use the finiteness test in Section 7.3. Measured in [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.3.

---

#### `min` / `max` (Minimum / Maximum)
Returns the smallest or largest value from an array or list of arguments.

**Syntax:**
```json
{ "min": [value1, value2, ...] }
{ "max": [value1, value2, ...] }
```

**Example (Discount Cap):**
```json
{
  "calculate": {
    "min": [
      { "*": [{ "var": "subtotal" }, 0.2] },
      100
    ]
  }
}
```

> ⚠️ **A missing operand turns a cap into a zero.** `Math.min(null, 100)` is `0`, so under `json-logic-js` this expression yields `0` — not a capped discount, but no discount — for as long as `subtotal` is empty. The "result is `0`" rule is satisfied and the business answer is wrong. The fix is not a wrapper: a calculation whose inputs are absent should not be evaluated at all, which the renderer's dependency graph (JFSS S12.2, already required for cycle detection) is the right place to enforce. See [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.5.

---

#### `map` (Array Transformation)
Applies an expression to each element of an array, returning a new array.

**Syntax:**
```json
{ "map": [array, expression] }
```

**Example (Calculate Line Totals):**
```json
{
  "calculate": {
    "map": [
      { "var": "items" },
      { "*": [{ "var": "unit_price" }, { "var": "quantity" }] }
    ]
  }
}
```

**How it works:**
1. `{ "var": "items" }` → Fetches the array
2. `{ "map": [...] }` → For each item, calculates `unit_price * quantity`
3. Returns a new array of line totals

**Implementation Notes:**
- **Vue:** Native support via `@goplasmatic/datalogic-wasm`
- **Rust:** Standard operator, verified against `datalogic-rs` 5.2.0 — lambda scoping, empty arrays, and a missing source array all match `json-logic-js`
- **Variable Scope:** Inside the `map` expression, `{ "var": "unit_price" }` refers to `items[n].unit_price`, not the root data

---

### 3.2 Extended Operators (Requires Custom Implementation)

#### `sum` (Array Summation)
Sums all numeric values in an array.

**Syntax:**
```json
{ "sum": [array] }
```

**Example (Grand Total):**
```json
{
  "calculate": {
    "sum": [{ "var": "line_totals" }]
  }
}
```

**Arity.** `sum` takes **exactly one argument** and sums the array that argument evaluates to. JSON Logic's shorthand — the argument given directly rather than wrapped in a list — is also one argument and is equally valid:

```json
{ "sum": [{ "var": "line_totals" }] }     // wrapped
{ "sum": { "var": "line_totals" } }       // shorthand; identical result
```

**What every other shape evaluates to, measured on `datalogic-rs` 5.2.0 and `@goplasmatic/datalogic-wasm` 5.2.0 and identical on both:**

| Shape | Result | Governed by |
|---|---|---|
| `{"sum": [[…]]}` — one array argument | the total | — |
| `{"sum": []}` — no arguments | `0` | **refused at save** |
| `{"sum": [a, b]}` — two or more arguments | `0` | **refused at save** |
| a non-array member inside the array | contributes nothing | evaluated |
| a non-array *argument* (`{"var": "total"}` → `7`) | `0` | evaluated |
| an empty array | `0` (not `null`) | evaluated |

**An argument list of any length but one is refused when the definition is saved** ([#201](https://github.com/sujanto-gaws/kelir/issues/201), decision **D-22**). It is not an evaluation error: both engines answer `0` and agree, which is exactly the problem — JFSS S8.1's server-side re-evaluation catches a client that *disagrees* with the server, so a shape both sides get wrong together is confirmed rather than caught. `{"sum": [a, b]}` is the mistake worth guarding: `+` sits beside `sum` in this registry, in the same allow-list, with the same bracket syntax, and it *does* take a list of operands. A form author who writes one for the other gets a grand total of zero and no error anywhere.

The refusal is at save rather than at evaluation because a definition is written once and rendered thousands of times, and because refusing at evaluation would mean changing both engines in step — a parity-affecting change made to catch an authoring mistake.

**Implementation Notes:**
- **Vue:** ❌ **NOT SUPPORTED natively** — Must register custom operator via `jsonLogic.add_operation`
- **Rust:** ❌ **NOT SUPPORTED natively** — Must register custom operator (see Section 4.1)
- **Empty Array:** Returns `0` (not `null`)
- **Before choosing a library, check that it can accept a custom operator at all.** `jsonlogic-rs` 0.5.0 cannot, and returns `{"sum": …}` unevaluated rather than failing — see Section 4.1.
- **Every row of the table above is a case in [`parity/cases.json`](../../parity/cases.json)**, so a change to either implementation that moves one of them fails the build. Before #201 the corpus carried only the empty array, while both implementations' comments named three edge cases they had to agree on.

---

### 3.3 Generated (Non-Deterministic) Operators

This tier contains operators whose result is **not a pure function of the form payload** — they consult server-side state (sequences, clocks, external services). Because they can never satisfy the recalculate-and-compare parity guarantee, they are governed by strict rules:

1. Generated operators are allowed **only** in fields declared `calculateMode: "generated"` (JFSS v2.0.1, S4.2.3 Case C).
2. They are **server-side only**. The client MUST NOT evaluate them; the Vue renderer treats the field as an empty read-only placeholder until the server populates it.
3. The server evaluates the expression **exactly once**, only when the Existing Payload value is null or absent. A persisted generated value is never recomputed or overwritten.
4. **Generated operators are FORBIDDEN in `derived` calculations.** A `calculateMode: "derived"` (or unspecified) expression containing a generated operator is an invalid schema and MUST be rejected.

#### `generateInvoiceId` (Sequential Document Number)
Generates the next sequential document number for a given numbering rule. The sequence lives in the backend database; concurrency (two submissions racing for the same number) is the server's responsibility.

**Params Schema:**
```json
{ "generateInvoiceId": ["string (numbering-rule identifier, e.g. 'invoice_default')"] }
```

The single argument is a static string naming a server-side numbering rule, which defines the prefix, padding, and reset period (e.g. `INV-2026-00042`).

**Example:**
```json
{
  "id": "field_invoice_number",
  "role": "data",
  "type": "textfield",
  "key": "invoice_number",
  "label": "Invoice #",
  "readOnly": true,
  "validation": { "required": false },
  "calculateMode": "generated",
  "calculate": { "generateInvoiceId": ["invoice_default"] }
}
```

**Implementation Notes:**
- **Vue:** Never evaluated. Renders the persisted value if present, otherwise an empty read-only placeholder.
- **Rust:** Evaluated once at first persistence, inside the same transaction that inserts the document, against an allow-list of known numbering rules. Registering the operator on the **server** engine and not on the client one is what makes rule 2 above enforceable by the engine rather than by convention.

---

## 4. Backend Custom Operator Implementation

Because `sum` is not natively supported by any candidate library, you **must** implement it as a custom operator in **both** environments — `jsonLogic.add_operation` on the Vue side, and the Rust engine's registration API on the backend.

> ⚠️ **Check that the library accepts a custom operator at all, and how it hands over arguments.** The two are separate questions and both have bitten this registry. For `map`-style operators the lambda argument must arrive **unevaluated** (as a raw JSON Logic expression) so it can be applied per-element; a registration API that pre-evaluates every argument silently breaks lambda operators. Confirm both with parity tests before relying on the code below.
>
> Measured for `datalogic-rs` 5.2.0: custom-operator arguments arrive **pre-evaluated**. That is fine for `sum`, which takes a value, and would rule the API out for a custom lambda operator — which is moot, since `map`, `filter`, `reduce`, `all`, `some` and `none` are all built in and verified.

### 4.1 Implementing `sum` in Rust

> **Rewritten in v1.3.0 after the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) (#31); renumbered from 4.3 in v1.4.0 when the Go sections were removed.** Versions up to 1.2.0 carried an illustrative pseudocode block against a `json_logic_rs::add_operator` API. That API does not exist, and neither does the crate: **`json-logic-rs` is not published to crates.io.** The repository of that name publishes as `jsonlogic-rs`, which has no custom-operator registration at all — its operator table is a compile-time static map.

**Do not use `jsonlogic-rs` 0.5.0.** It does not reject an operator it does not know; it returns the expression object unevaluated, wrapped in `Ok`:

```text
{"sum":[[1,2]]}  ->  Ok(Object {"sum": Array [Array [Number(1), Number(2)]]})
```

That breaks JFSS S8.1.1, which requires a `400 Bad Request` for an unknown operator, and it breaks the Tamper-Proof Pattern in the worst available direction. Driving the Section 6.1 invoice pattern through it, the backend "recalculates" a grand total, gets an object back, launders it to `0` through the Section 7.3 wrapper, and persists `0` in place of `42` — with nothing logged and nothing rejected.

**The working shape**, verified against `datalogic-rs` 5.2.0, is the `CustomOperator` trait. Arguments arrive pre-evaluated; the result is allocated into the evaluation arena:

```rust
use bumpalo::Bump;
use datalogic_rs::{operator::EvalContext, CustomOperator, DataValue, Engine};

struct Sum;

impl CustomOperator for Sum {
    fn evaluate<'a>(
        &self,
        args: &[&'a DataValue<'a>],
        _ctx: &mut EvalContext<'_, 'a>,
        arena: &'a Bump,
    ) -> datalogic_rs::Result<&'a DataValue<'a>> {
        let total = args
            .first()
            .and_then(|value| value.as_array())
            .map(|items| items.iter().filter_map(DataValue::as_f64).sum::<f64>())
            .unwrap_or(0.0);
        Ok(arena.alloc(DataValue::from_f64(total)))
    }
}

let engine = Engine::builder().add_operator("sum", Sum).build();
```

The empty-array case falls out of `unwrap_or(0.0)` and of summing an empty iterator, both of which yield `0` as Section 3.2 requires.

**This is the adopted implementation as of 2026-08-25.** ~~Decision D-10 is open on which evaluator Kelir takes; the code above records what the spike verified, not a committed dependency.~~ D-10 took `datalogic-rs` 5.2.0, and the shipped version of the operator above is ~~`kelir-backend/src/modules/rad/evaluator.rs`~~ `kelir-backend/kelir-schema/src/rad/evaluator.rs` (moved 2026-12-16 by [ADR-0053](../architectures/adr/0053.%20The%20Schema%20Crate%20Is%20a%20Workspace%20Member%20Inside%20kelir-backend%20and%20Carries%20Kelir's%20Release%20Version.md)).

### 4.2 Implementing `sum` in Vue

The Vue side needs the same operator and, critically, the **same edge-case behaviour** — an empty array yields `0`, and a non-numeric element contributes `0` rather than poisoning the sum with `NaN`.

The registration API is the engine's, not `json-logic-js`'s: `@goplasmatic/datalogic-wasm` hands the evaluated arguments in as a JSON-array string and requires a JSON string back, and treats a throw or a non-string return as an evaluation error.

The shipped version is in `kelir-frontend/packages/builders/src/engine/jsonlogic.ts`, moved from `kelir-frontend/src/lib/jsonlogic.ts` on 2026-12-18 by [ADR-0056](../architectures/adr/0056.%20The%20Builders%20and%20the%20Form%20Renderer%20Are%20an%20npm%20Workspace%20Package%20Inside%20kelir-frontend,%20Shipped%20as%20Source%20with%20the%20UI%20Primitives.md).

```typescript
// kelir-frontend/packages/builders/src/engine/jsonlogic.ts
export function sumOperator(argsJson: string): string {
  const args: unknown = JSON.parse(argsJson)
  const first = Array.isArray(args) ? args[0] : undefined
  const items = Array.isArray(first) ? first : []

  const total = items.reduce<number>((running, item) => {
    const value = typeof item === 'number' ? item : Number.NaN

    return Number.isFinite(value) ? running + value : running
  }, 0)

  return JSON.stringify(total)
}

new Engine({ customOperators: { sum: sumOperator }, config: JFSS_ENGINE_CONFIG })
```

The two implementations above are the ones the spike ran against each other; they agree on the corpus. Writing them independently is exactly the risk this registry exists to manage — and it is now the **only** place the two runtimes can disagree, since everything else is one engine. Which is why the [parity corpus](../../parity/README.md) is the acceptance test for a custom operator and not the code review.

### 4.3 Do Not Reimplement Standard Operators

`map`, `filter`, `reduce`, `all`, `some` and `none` are **standard** JSON Logic operators. Use the library's built-in implementation on both sides. A hand-written replacement is a second place for the two runtimes to disagree, and the spike verified the built-ins agree on lambda scoping, empty arrays, and a missing source array.

If a parity test ever shows a built-in diverging, the fix is a registry entry recording the divergence and a decision — not a silent local override.

---

## 5. Extending the Registry (Standard Operating Procedure)

If a developer needs to use a new calculation operator (e.g., `average`, `count`, `round`), they must follow this workflow:

1. **Check the Matrix:** Verify the operator is not already in Section 2.
2. **Verify Library Support:** Check whether `json-logic-js` and the Rust library both support it natively.
3. **If Not Supported:**
   - Implement the operator as a custom operator in Rust (see Section 4.1)
   - Implement the operator as a custom operator in Vue (see Section 4.2)
   - Test parity: add the operator to the parity corpus and confirm Vue and Rust return identical results for the same input, edge cases included
4. **Update this Registry:** Add the operator to the appropriate section (2.1, 2.2, 2.3, or 2.4)
5. **Document Examples:** Add usage examples and implementation notes
6. **Code Review:** The PR must be reviewed by at least one frontend and one backend engineer to ensure parity

---

## 6. Common Calculation Patterns

### 6.1 Invoice Pattern (Line Items → Grand Total)

**Schema:**
```json
{
  "components": [
    {
      "id": "field_items",
      "role": "data",
      "type": "datagrid",
      "key": "items",
      "label": "Line Items",
      "validation": { "required": true },
      "components": [
        {
          "id": "field_unit_price",
          "role": "data",
          "type": "number",
          "key": "unit_price",
          "label": "Unit Price",
          "validation": { "required": true }
        },
        {
          "id": "field_quantity",
          "role": "data",
          "type": "number",
          "key": "quantity",
          "label": "Quantity",
          "validation": { "required": true }
        }
      ]
    },
    {
      "id": "field_grand_total",
      "role": "data",
      "type": "number",
      "key": "grand_total",
      "label": "Grand Total",
      "readOnly": true,
      "validation": { "required": false },
      "calculate": {
        "sum": [
          {
            "map": [
              { "var": "items" },
              { "*": [{ "var": "unit_price" }, { "var": "quantity" }] }
            ]
          }
        ]
      }
    }
  ]
}
```

**How it works:**
1. User adds items to the `items` array
2. For each item, Vue calculates `unit_price * quantity`
3. Vue sums all line totals and displays `grand_total`
4. On submission, the Rust backend recalculates the exact same expression
5. The backend overwrites the `grand_total` in the payload with the secure calculation
6. Database stores the tamper-proof value

---

### 6.2 Discount Pattern (Percentage with Cap)

**Schema:**
```json
{
  "calculate": {
    "min": [
      { "*": [{ "var": "subtotal" }, { "var": "discount_percent" }, 0.01] },
      100
    ]
  }
}
```

**How it works:**
- Calculates `subtotal * discount_percent * 0.01` (e.g., $1000 * 20% = $200)
- Caps the discount at $100 maximum
- Result: `min(200, 100) = 100`

---

## 7. Security Boundaries

### 7.1 Never Trust Frontend Calculations
The `calculate` property is evaluated on the frontend for UX, but the backend **must** recalculate it. A malicious user can:
- Modify the JSON schema in their browser
- Submit a tampered `grand_total` value
- Bypass frontend validation

**The backend is the source of truth.** Always overwrite calculated values before database insertion.

### 7.2 Prevent Circular Dependencies
Field A cannot calculate from Field B if Field B calculates from Field A. This creates an infinite loop.

**CI/CD Enforcement:** Add a script to your pipeline that:
1. Parses all `calculate` properties
2. Builds a dependency graph
3. Fails the build if a cycle is detected

### 7.3 Handle Missing Data Gracefully
If `unit_price` is `null` while the user is typing `quantity`, the calculation `null * 5` should return `0`, not `NaN` or crash. **Division by zero is the exception and does not yield `0`** — it fails the evaluation (Section 3.1, decision **D-24**).

This "result is 0" rule is a **JFSS-mandated normalization, not native library behaviour** — `json-logic-js` natively returns `Infinity` for `x / 0`, and other non-finite or non-numeric results are possible. Both environments must therefore wrap raw evaluation results in an identical normalization step. The Vue wrapper below **must have an equivalent Rust implementation**, or parity breaks on the edge cases.

**Implementation (Vue):**
```typescript
// kelir-frontend/packages/builders/src/engine/jsonlogic.ts — normalizeNumeric, applied by evaluateNumeric
const evaluator = await loadEvaluator()
formData.value[component.key] = evaluator.evaluateNumeric(component.calculate, newData)
```

> ⚠️ **Settled in v1.6.0 by decision D-24: division by zero refuses, and the wrapper is not asked to normalize it.** The wrapper still carries every other non-finite shape — an overflow returns `null` and becomes `0` — but `10 / 0`, `10.5 / 0`, `0 / 0` and `10 % 0` all fail evaluation, which both environments obtain by configuring the engine with `ThrowError` rather than by hand-written wrapper code. **This was previously attributed to D-15, which does not cover it:** D-15's text is the ungoverned `conditional.logic` tier and the `regex` constraint. The behaviour stays pinned by tests on both sides so a version bump that changes it is loud.

> ⚠️ **Corrected in v1.3.0.** Versions up to 1.2.0 gave this wrapper as `Number(result) || 0`, which **does not normalize division by zero**: `Infinity` is truthy, so `Number(Infinity) || 0` is `Infinity`. Only `NaN` was ever normalized. The field then rendered `Infinity` and `JSON.stringify` submitted `null`, so the backend received a null for a field the user saw as a number. The finiteness test above is the predicate every environment must use — and note that `0` for a divide-by-zero is a **display and storage** decision, not a claim that the calculation was meaningful. Measured in [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.3.

---

## 8. Critical Reminders

1. **The Registry is the Contract:** If an operator is not in this registry, do not use it. If you need a new operator, follow the SOP in Section 5.

2. **Test Parity Religiously:** Before deploying a calculation, test it in Vue and Rust with the same input data. Both must return identical results, and the edge cases are where they will not — empty arrays, null operands, division by zero.

3. **Prefer Base Operators:** Use `+`, `-`, `*`, `/` whenever possible. They are universally supported and require no custom implementation.

4. **Document Your Choices:** If you implement a custom operator, document it in this registry with examples and implementation notes for both environments.

5. **The Backend Overwrites:** Never, ever trust the frontend's calculated value. The backend must recalculate and overwrite before saving to the database. This is only safe if the recalculation can **fail loudly** — an evaluator that returns an unknown operator instead of rejecting it turns "overwrite" into silent corruption (Section 4.3).

6. ~~**This registry governs `calculate` only.** `conditional.logic` (JFSS §7.1) is also JSON Logic, is also re-evaluated server-side before persistence (JFSS S10.2), and needs precisely the comparison and boolean operators Section 2.3 forbids here — so the operator surface a backend must implement is larger than the matrix above, and **no document currently bounds it**. The [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.6 found all fourteen conditional cases agreeing across every evaluator tested, so this is a documentation gap rather than a live defect. A conditional tier is owed before the Phase 4 renderer.~~ **This registry governs `calculate` and, since 1.7.0, `conditional.logic` (§2.5)** (struck and restated 2026-11-13, v1.7.2).

---

## 9. Changelog

- **1.7.3 (2026-11-13):** **§2.3's note stops approving `cat` in `conditional.logic`** ([#828](https://github.com/sujanto-gaws/kelir/issues/828)). The note said every operator in §2.3's table is approved there, `log` excepted, while §2.5 has never listed `cat` and `CONDITIONAL_OPERATORS` has never held it; since [#950](https://github.com/sujanto-gaws/kelir/pull/950) (decision **D-149**) the check refuses it on every role. The note is struck and restated to except `cat` in its own terms — its argument is that §2.3's operators return booleans, and `cat` returns a string — and §2.5 gains a **`cat` is not in this tier** line beside `log`'s. **The approved set and the rule do not change**; a statement that contradicted §2.5 is corrected, so a patch.
- **1.7.2 (2026-11-13):** **§1 says where the rule is enforced for every role, not only for a `data` field** ([#948](https://github.com/sujanto-gaws/kelir/issues/948), decision **D-149** A). §1 and §2.5 forbid an unlisted operator in `calculate` and `conditional.logic` with no role qualifier, and 1.5.1's enforcement note named no role either, but from [#344](https://github.com/sujanto-gaws/kelir/issues/344) (2026-09-05) the save-time check walked `data` components only: a display's `calculate` and a layout's or a button's `conditional.logic` were stored with any operator. #948 restores the walk over every role, at save and at publish, refusing as `OPERATOR_NOT_REGISTERED` at the expression's path, and §1's note now says so. **The approved set and the rule do not change; the enforcement statement is corrected**, which is 1.5.1's kind of change and so a patch: a conforming implementation was already required to refuse these, and only Kelir's check has moved toward the rule. The visible consequence is §2.3's, applied where it always applied: `cat`, `if` and the comparisons are refused in a display's `calculate`. A form published between #344 and #948 is not re-checked.
- **1.7.1 (2026-09-11):** **`none` gets its §2.1 row.** §2.1 said `none` *falls in this tier if a use case arises* while `CALCULATE_OPERATORS` accepted it, `parity/cases.json` asserted it and §2.5 listed it as sourced from §2.1 — so §2.5's *thirty-two* counted a row the matrix did not have. Found by the `v0.7.0` pre-flight schema check. **The approved set does not change; the matrix now states it.** It could stand because `registry_operator_tiers.rs` compares §2.5 with `CONDITIONAL_OPERATORS` and nothing compares §2.1 with `CALCULATE_OPERATORS` ([Sprint 16 independent pass](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md) §4).
- **1.7.0 (2026-09-09):** **`conditional.logic` gets a tier (§2.5), and §1's *not in this registry, therefore FORBIDDEN* rule reaches it.** Decision **D-15**, [#393](https://github.com/sujanto-gaws/kelir/issues/393), closing a gap the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.6 found on 2026-08-21 and that stood for four sprints: this registry governed `calculate` alone while the backend re-evaluates conditionals too (S10.2), so the operator surface it had to implement was strictly larger than the matrix and nothing bounded it. **A tier here rather than a registry of its own** — a third document governing thirty-two operators that overlap `calculate`'s by fifteen would duplicate the maintenance and add no reader, and §2.3 already carries the reason the two sets differ. **What changes is normativity, not enforcement**: `rad::domain::jfss::CONDITIONAL_OPERATORS` already refused everything outside the floor when a definition was written, and was a floor derived from §2.3's rationale rather than a list anything could be held to — the browser holds no equivalent. `registry_operator_tiers.rs` now asserts the code and this document agree name for name. No operator is added, removed, or re-scoped for `calculate`.
- **1.6.0 (2026-08-26):** **Division by zero refuses instead of yielding `0`** (decision **D-24**). Section 3.1's division entry and Section 7.3 change what they require: both environments configure the engine with `ThrowError`, so `10 / 0`, `10.5 / 0`, `0 / 0` and `10 % 0` all fail evaluation identically. A field whose calculation fails renders blank; a submission carrying one is refused with the JFSS S10.3 envelope. **Why this is a version bump and not an errata:** it changes what a conforming implementation does. The `0` this registry asked for from v1.0.0 was never reachable uniformly — the engine's integer division path throws under every `DivisionByZeroHandling` setting — so v1.5.0 recorded the rule as *not fully delivered* and left the correction open. It is closed here in the direction the rest of the registry already leans: §6.2's cap with an absent operand refuses rather than zeroing, for the same reason. **Also corrects an attribution:** v1.5.0 and Section 7.3 assigned this correction to **D-15**, whose text covers the `conditional.logic` tier and the `regex` constraint and not this. **Unchanged:** the approved operator set, the forbidden tier, the Tamper-Proof Pattern, the finiteness wrapper for every other non-finite result, and the two ambiguities Sections 3.1 and 6.2 flag.

- **1.5.1 (2026-08-25):** Recorded **where** §1's "not in this registry, therefore FORBIDDEN" rule is enforced, now that it is anywhere: the form-definition storage API (#156) checks a definition against the meta-schema and against §2's operator sets on save, and refuses rather than stores. Also records what that check cannot yet be — `conditional.logic` is held to a floor derived from §2.3's reason rather than to a registry, because that registry is **D-15**'s. No operator moves tier and no rule changes; this documents an enforcement point that previously existed nowhere.
- **1.5.0 (2026-08-25):** **Decision D-10 is taken, and the two runtimes now run one engine.** Kelir adopts `datalogic-rs` 5.2.0 on the server and `@goplasmatic/datalogic-wasm` 5.2.0 — the same Rust core compiled to WebAssembly — on the client, replacing `json-logic-js`; the licence for the evaluator is Apache-2.0 on both sides rather than MIT on one. **Applied:** the Section 2.1 and 2.2 matrix columns no longer read "pending **D-10**" and no longer name two implementations; Section 1.1's parity criteria name the adopted packages; Section 4.1 is the shipped Rust operator rather than a spike sample, and Section 4.2 is the shipped Vue one, whose registration API is the engine's JSON-string contract and not `json-logic-js`'s `add_operation`. **Section 2.1's CI parity requirement is satisfied by a gate rather than by a spike:** the corpus moved to [`parity/`](../../parity/README.md), grew from 51 cases to 55 — four added because flipping the engine's NaN handling left the original set green — and is asserted by both sides in the test job each already has. **Section 7.3 is measured against the adopted engine and the "result is 0" rule is recorded as *not fully delivered*:** `10.5 / 0` and an overflow return `null` and normalize to `0`, while `10 / 0`, `0 / 0` and `10 % 0` throw. Both sides throw identically, so parity holds; the correction belongs to the renderer under **D-15**. **Unchanged:** the approved operator set, the forbidden tier, the Tamper-Proof Pattern, and the two open ambiguities Section 3.1 and Section 6.2 already flag.
- **1.4.0 (2026-08-21):** **Removed Go.** Decision **D-11** settles what the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.8 raised: Kelir's backend is Rust, no Go service exists or is planned, and this registry had been carrying a Go column and two Go implementations for it. Dropped the Go column from the Section 2.1 and 2.2 matrices, deleted the Go `sum` and `map` sections (old 4.1 and 4.2), renumbered the Rust `sum` section from 4.3 to **4.1**, and added **4.2** (the Vue `sum` it must agree with, which was previously only implied) and **4.3** (do not reimplement standard operators). Restated the Section 1.1 polyglot contract, the Section 5 extension SOP, and Sections 6.1, 7.3 and 8 for two runtimes. **This is not a relaxation:** the parity problem lives at the language boundary, and one JavaScript runtime plus one Rust runtime still has one. Nothing about the approved operator set, the mandated normalizations, or the Tamper-Proof Pattern changes.
- **1.3.0 (2026-08-21):** Applied the findings of the [JFSS operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) (#31). **Corrections to statements the spike disproved:** the Rust column named `json-logic-rs`, which is not a crates.io package, and its ✅ marks had never been checked — the column is now headed "pending **D-10**" and every mark records a measured `datalogic-rs` 5.2.0 result; Section 4.3's illustrative pseudocode targeted an API that does not exist and is replaced with the verified `CustomOperator` shape plus the reason `jsonlogic-rs` is disqualified (it returns unknown operators instead of rejecting them, inverting the Tamper-Proof Pattern); the Section 7.3 wrapper `Number(result) || 0` did not implement the Section 3.1 division-by-zero rule it was cited for and is replaced with a finiteness test. **Gaps flagged, not yet resolved:** the "result is 0" rule is ambiguous between the operand and whole-expression readings, which `json-logic-js` and `datalogic-rs` answer differently for `+` (Section 3.1); `min`/`max` with a missing operand turns the Section 6.2 discount cap into a zero; this registry governs `calculate` only, while `conditional.logic` needs the operators Section 2.3 forbids and is bounded by nothing (Section 8). Recorded the Section 2.1 CI parity requirement as **satisfied for Rust** by the spike corpus, which is not yet a CI gate.
- **1.2.0 (2026-08-05):** Reclassified the standard JSON Logic array operators (`map`, `filter`, `reduce`, `all`, `some`) from Extended to Base, subject to CI parity verification for Go/Rust; added the Generated (Non-Deterministic) Operators tier (Sections 2.4, 3.3) with `generateInvoiceId` as its first registered operator; fixed the Section 3.1 average example (removed the JS-only `.length` accessor) and added the property-accessor prohibition; documented the division-by-zero and null-operand "result is 0" rule as a JFSS-mandated normalization requiring wrappers in every environment; marked the Rust sample as illustrative pseudocode and added custom-operator semantics caveats; added `validation` objects to the Section 6.1 example; editorial cleanup of conversational framing.
- **1.1.0:** Changes not recorded.
- **1.0.0:** Initial release.
