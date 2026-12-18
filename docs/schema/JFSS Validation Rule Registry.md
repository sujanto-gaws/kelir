# JFSS Validation Rule Registry
**Version:** 1.9.0  
**Status:** Active Standard  
**Last updated:** 2026-12-18  
**Pairs with:** JFSS v2.0.1  
**Maintainers:** Full-Stack Engineering Team

## 1. Purpose & The Polyglot Contract
The JFSS Validation Rule Registry defines the standardized, advanced validation rules that can be utilized within the `rules` array of any `role: "data"` component. 

### 1.1 The Polyglot Contract
Kelir runs a Vue frontend and a **Rust** backend, so adding a new rule to this registry is a **binding architectural commitment** across exactly two runtimes. Two, not three: earlier versions named Go alongside Rust, for a backend that does not exist and is not planned (decision **D-11**).

Before adding a new rule to this document, the engineering team must ensure:
1. **Frontend Parity:** ~~The rule can be evaluated using Vue/Zod/Yup.~~ The rule can be evaluated in the browser by the renderer's rule catalogue, ~~`kelir-frontend/src/features/rad/renderer/validation.ts`~~ `kelir-frontend/packages/builders/src/renderer/validation.ts` (moved 2026-12-18 by [ADR-0056](../architectures/adr/0056.%20The%20Builders%20and%20the%20Form%20Renderer%20Are%20an%20npm%20Workspace%20Package%20Inside%20kelir-frontend,%20Shipped%20as%20Source%20with%20the%20UI%20Primitives.md)), which uses no validation library (1.5.7).
2. **Backend Parity:** The rule can be evaluated natively in Rust without relying on an embedded JavaScript engine.
3. **Semantic Parity:** For a rule scoped `both`, the two implementations agree on the **edge cases**, not just the happy path — a rule that both sides evaluate but decide differently is worse than one only the server enforces, because nothing surfaces the disagreement. See the `regex` warning below for a live example.
4. **Security Boundary:** The rule's `scope` correctly reflects whether it is a UX enhancement (`client`), a strict security boundary (`server`), or a shared data-integrity check (`both`).

---

## 2. Rule Anatomy
Every rule in the schema must conform to this structure:
```json
{
  "rule": "string (Must match an identifier in this registry)",
  "scope": "client | server | both",
  "params": { /* Object defined by the specific rule below */ },
  "message": "string (Displayed to user on failure)"
}
```

---

## 3. Standard Rule Catalog

### 3.1 Scope: `both` (Shared Data Integrity)
*These rules enforce fundamental data relationships. They are evaluated in real-time by the frontend for immediate UX feedback, and strictly re-evaluated by the backend upon submission to prevent tampering.*

**Each rule below has one required parameter, and Kelir refuses a definition without it when the definition is written** (1.6.0, [#722](https://github.com/sujanto-gaws/kelir/issues/722)). A rule whose parameter is absent or empty raises nothing at submit: it accepts every filled-in value, or refuses every one with a message the author wrote for another reason, and nothing says why. So the check runs at create, at update and at publish, which re-checks the stored definition (**D-67**), through the S10.3 envelope, at the seam that already refuses an unregistered rule name:

| Rule | Required parameter | It must be | Empty, the rule |
|---|---|---|---|
| `matchesField` | `target` | A non-empty string naming a data `key` in the rule's scope, other than the rule's own | Refuses every value |
| `notMatchesField` | `target` | The same | Accepts every value |
| `regex` | `pattern` | A non-empty string, which the pattern checks under the warning below then judge | Accepts every value |
| `oneOf` | `values` | A non-empty array. Its elements are not checked | Refuses every value |
| `notOneOf` | `values` | The same | Accepts every value |

*Every value* means every filled-in value: a rule decides only a value that is not empty, and an empty one is `required`'s to decide ([JFSS](JSON%20Form%20Schema.md) §5). **The last column is the server's verdict.** ~~The browser agrees for an empty `""`, but a `regex` with no `pattern` at all reads there as the text `undefined`, so the renderer refuses most values the server accepts ([#737](https://github.com/sujanto-gaws/kelir/issues/737)).~~ **The browser agrees, a missing parameter included** (corrected 2026-11-04 in 1.7.1, [#737](https://github.com/sujanto-gaws/kelir/issues/737)). **A missing `pattern` or `target` is `""` on both sides**, as an empty one is. A present one is read as JavaScript's `String(...)` spells it, so a `null` one is the text `null` on both sides, not `""`. A missing `values` is an empty list on both sides.

| Refused | Code | Why |
|---|---|---|
| The parameter is absent, or empty: `""` for `target` and `pattern`, `[]` for `values` | `RULE_PARAM_MISSING` | The server decides every filled-in value the same way, as the last column above says |
| The parameter is the wrong JSON type: a `target` or `pattern` that is not a string, `[]` included, or `values` that is not an array, `""` included | `RULE_PARAM_INVALID` | The rule cannot read it. The type is checked before emptiness |
| A `target` that is the rule's own `key` | `RULE_PARAM_INVALID` | The rule compares a value with itself, so it does the reverse of an empty one: `matchesField` accepts every value and `notMatchesField` refuses every value |
| A `target` that names no data `key` in the rule's scope | `RULE_TARGET_NOT_FOUND` | At submit the rule looks in its record, finds nothing, and decides as an empty one does |
| A `regex` rule's `flags` that is present and not a string: `null`, a boolean, a number, an array or an object (1.8.0, [#735](https://github.com/sujanto-gaws/kelir/issues/735)) | `RULE_PARAM_INVALID` | The parameter is typed as a string, and most other shapes split the sides: the server reads `true` as the flags `"true"`, of which it honours none, and the browser cannot build a `RegExp` with them. `null` and an array such as `["i"]` read alike on both sides, and are refused with the rest because `flags` is a string or absent. The path is `…params.flags`, and no pattern-check code is reported beside it |
| A `regex` rule's string `flags` holding any character but `i`, `m` and `s`, or one of those more than once: `u`, `g`, `y`, `d`, `v`, `I`, a space, `ii`, `imm` (1.9.0, [#944](https://github.com/sujanto-gaws/kelir/issues/944)) | `RULE_PARAM_INVALID` | The server honours `i`, `m` and `s` and drops every other letter, and the browser throws on a letter it does not know or one given twice and reads `u`, `v` and `y` as changing the match, so the two decide such a rule differently. `g` and `d` change nothing for a single test and are refused with the rest, so the rule is the three letters, each at most once. The message names each offending character or repeated letter. The path is `…params.flags`, and no pattern-check code is reported beside it. An absent `flags` and `""` still store |
| An empty `validation.pattern` keyword, `""` (1.8.0, [#736](https://github.com/sujanto-gaws/kelir/issues/736)) | `RULE_PARAM_MISSING` | The keyword is not a rule, but its empty pattern is the same defect as an empty `regex` `pattern`: it compiles and accepts every filled-in value. The path is `definition.components.N.validation.pattern`, and the detail's `rule` is `pattern`. A keyword left out is not refused, and a non-string one is the meta-schema's |

**The scope is the record the rule is read against at submit.** A rule on a top-level field reads the form's top-level data keys, through any layout, a data grid's own `key` included. A rule on a field in a data grid's row reads that row's keys. So a row's rule naming a top-level field is refused, and so is the reverse, whatever the rule's `scope` (`client`, `server` or `both`). A field hidden by its `conditional` is still a target. While it is hidden, the server reads it as absent (JFSS §9.2) and the browser reads its live value.

**The path is `definition.components.N.rules.M.params.<param>`**, given even when the key is absent, and the detail's `rule` is the rule's name. Every problem in a definition is reported in one response. **What is not checked here:** a rule with no `params`, or `params` that is not an object, is the meta-schema's `INVALID_DEFINITION`; a name outside this registry is `RULE_NOT_REGISTERED`, and its parameters are not read; `regex`'s `flags` is optional (an absent `flags` and `""` both store; one present and not a string is refused, the table above, 1.8.0); ~~`flags` letters other than `i`, `m` and `s` are not refused here (§3.1's `regex` warning);~~ **a string `flags` holding anything but `i`, `m` and `s`, each at most once, is refused too** (corrected in 1.9.0, [#944](https://github.com/sujanto-gaws/kelir/issues/944); the table above); and the rules of §3.2 and §3.3 are not checked. **A revision already published is not re-checked, and submit is unchanged**: a published revision cannot change, so the remedy is a new revision, corrected and published. **That holds for the two 1.8.0 refusals too**: a published revision with a non-string `flags` or an empty keyword pattern is still returned and still takes documents, read at submit as before, and is refused at its next revision or at the publish of a copy. **And for the 1.9.0 one**: a published revision whose `flags` is `u` or `ii` is returned and takes documents, and submit still honours `i`, `m` and `s` in it and drops the rest.

**Not the meta-schema's.** `advancedRule.params` is any object, JFSS 2.0.1 freezes the meta-schema, and no `if`/`then` per rule name could say that a `target` names a key in the rule's own record. [JFSS](JSON%20Form%20Schema.md) §6.2 points here (erratum E-4).

#### `matchesField`
Ensures the current field's value exactly matches the value of another data component.
* **Use Case:** Password confirmation, email confirmation.
* **Params Schema:**
  ```json
  { "target": "string (The `key` of the target data component)" }
  ```
* **Required:** `target`, a non-empty string naming a data `key` in the rule's scope other than its own (1.6.0; the table above).
* **Example:**
  ```json
  { "rule": "matchesField", "scope": "both", "params": { "target": "password" }, "message": "Passwords do not match." }
  ```
* **Implementation Notes:**
  * **Vue:** ~~Use Zod's `superRefine` or Yup's `oneOf([Yup.ref('target')])` to access the global form context.~~ The renderer's catalogue compares the value with the value at the target key in the scope the component's `key` addresses (the form payload, or the row inside a datagrid), which the renderer is given with the value (`validation.ts`; 1.5.7).
  * **Rust:** Compare `payload[current_key] == payload[&params.target]` on `serde_json::Value`, whose `PartialEq` is structural — note that a missing key and an explicit `null` are both `Value::Null` and therefore compare equal, which is the correct outcome here only because S10.1 requires every data `key` to be submitted.

#### `notMatchesField`
Ensures the current field's value does *not* match another field.
* **Use Case:** Ensuring a new password is different from the old password.
* **Params Schema:** `{ "target": "string" }`
* **Required:** `target`, as for `matchesField` (1.6.0).
* **Example:**
  ```json
  { "rule": "notMatchesField", "scope": "both", "params": { "target": "old_password" }, "message": "New password must be different from the old password." }
  ```

#### `regex`
Applies a custom regular expression. (Use this when the base `validation.pattern` is insufficient, or to provide a highly specific, user-friendly error message for a complex pattern).
* **Use Case:** Complex string formatting (e.g., specific ID formats).
* **Params Schema:**
  ```json
  { "pattern": "string (ECMA 262 regex)", "flags": "string (only `i`, `m` and `s`, each at most once; for a `both` rule, read the warning below before setting any)" }
  ```
* **Required:** `pattern`, a non-empty string (1.6.0; the table above). `flags` is optional, **and is a string or absent**: one present and not a string is refused as `RULE_PARAM_INVALID` at `…params.flags` (1.8.0, [#735](https://github.com/sujanto-gaws/kelir/issues/735); §3.1's table). **A string holds only `i`, `m` and `s`, in any order, each at most once**: any other character, `g` and `d` included, and a repeated letter are refused the same way, at the same path (1.9.0, [#944](https://github.com/sujanto-gaws/kelir/issues/944)).
* **A missing `pattern` is `""` on both sides, so the rule accepts every filled-in value; a `null` one is the text `null` on both** (1.7.1, [#737](https://github.com/sujanto-gaws/kelir/issues/737); the note under §3.1's table). **`flags` is not covered by that.** A `null` one applies no flag on either side, so the two agree; a `flags` of `true` is one the server reads as no flags and the browser cannot build, so the browser refuses what the server accepts ([#735](https://github.com/sujanto-gaws/kelir/issues/735)). **Since 1.8.0 no save stores one**, nor a `null` one, though the two sides agree on it: `flags` is a string or absent. So that split is left only on a definition stored before it, a published revision included.
* **Implementation Notes:**
  * ~~**Vue:** `new RegExp(params.pattern, params.flags).test(value)`~~ **Struck in 1.8.0**: read literally, a `null` `flags` would throw, and the renderer does not read either parameter that way.
  * **Vue:** `new RegExp(paramText(params.pattern), String(params.flags ?? '')).test(String(value))`, where `paramText` reads a missing parameter as `""` and a present one as `String(...)` (1.7.1). A `null` `flags` is `""`. An empty value is accepted before the pattern is read. A `new RegExp` that throws is a violation, and a `.test` that throws is undecided ([#496](https://github.com/sujanto-gaws/kelir/issues/496)).
  * **Rust:** `regex::Regex::new(&params.pattern)?.is_match(value)` — **but see the warning below. The Rust `regex` crate cannot honour the full ECMA-262 params schema, and the divergences are not all loud.**

> ⚠️ **"ECMA 262 regex" is not a cross-language contract.** This rule is scoped `both`, so the frontend and the backend each decide it. Measured by the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) §2.7 on 2026-08-21:
>
> | Pattern | ECMA-262 | Rust `regex` 1.x |
> |---|---|---|
> | `^[A-Z]{3}-\d{4}$` | matches | matches |
> | `(?i)^abc$` | matches | matches |
> | `^(?=.*[A-Z])(?=.*\d).{8,}$` — password complexity | matches | **refuses to compile** |
> | `^(\w+)-\1$` — backreference | matches | **refuses to compile** |
> | `^\d+$` against `٣٤٥` | **false** | **true** |
>
> Lookahead and backreferences fail loudly: the Rust `regex` crate rejects them by design, and a password-complexity pattern — the commonest custom `regex` rule there is — cannot be compiled at all. The character-class divergence fails **silently**: ECMA-262 `\d` is ASCII-only, Rust's `\d` is Unicode `Nd`, so the same rule rejects Arabic-Indic digits in the browser and accepts them on the server with no error on either side.
>
> **Decided 2026-09-09 as decision D-15, and the guidance below is now a rule the server enforces — which closes the loud half and the commonest silent case, not every silent one.** Of the two candidates — constrain the params schema and check it at save, or adopt a backtracking engine (`fancy-regex`) — **the first is taken and the second is rejected on the NFR rather than on the capability**: a pattern is written by a tenant's configuration author, so backtracking makes catastrophic backtracking a denial of service reachable from a stored form definition. A linear-time guarantee is worth more than lookahead in a rule a browser also has to agree with.
>
> **~~Not every divergence is closed (1.4.1).~~ ~~Closed in 1.5.0~~ Narrowed in 1.5.0, not closed (1.5.1)** ([#413](https://github.com/sujanto-gaws/kelir/issues/413), [#465](https://github.com/sujanto-gaws/kelir/issues/465)). The server refused a bare `\d`, `\w` or `\s` and **did not** refuse `\b`, a POSIX bracket expression such as `[[:digit:]]`, or a Unicode property such as `\p{Nd}` — constructs the `regex` crate compiles and ECMA-262 reads differently or not at all. **All three are now refused at the same seam**, and the table below carries them.
>
> **What 1.5.0 did not close, measured 2026-09-16** ([record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md) finding 2, node v24.15.0 against `regex` 1.13.1). **The refusal is a list of constructs, not a definition of agreement**, so a construct the list does not name is still stored and still divergent. Each of these is saved with a `201` today and decides at least one input differently on the two sides:
>
> | Construct | Example | Where they part |
> |---|---|---|
> | `.` | `^.{1,3}$` | A character outside the BMP is two units in the browser and one here; `\r` and U+2028 match here and not there |
> | A literal astral character in a class | `^[😀]$` | Two units in the browser, one here |
> | Nested classes and set operations | `[[a-c]]`, `[a-z&&[^aeiou]]`, `[a-z--b]`; and, added in 1.5.2, `[a~~b]` and `[&&]` | Crate syntax; an ordinary class in the browser |
> | Braced and 8-digit escapes | `\x{41}`, `\u{41}`, `\U00000041` | Crate syntax; literal characters in the browser |
> | Crate-only anchors and `\a` | `\A`, `\z`, `\<`, `\>`, `\a` | Anchors here; identity escapes there, and `\a` the other way |
> | Inline flags and named groups | `(?i)abc`, `(?P<x>a)`, `(?x) a b` | Compile here; a `SyntaxError` in the browser, **so the browser fails every value** |
> | Case folding under `i` | `^k$` against U+212A; `^[a-z]+$` against U+017F | The crate folds more code points, **and two of them fold onto ASCII letters**: U+212A onto `k` and U+017F onto `s`. So `i` splits a pattern of ASCII literals whenever it can match `k` or `s` |
> | `$` under `m` | `^a$` against `a\r\nb` | ECMA-262 treats `\r` as a line terminator |
>
> **Measured again 2026-09-17, and also stored** ([record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md) finding 1, [#482](https://github.com/sujanto-gaws/kelir/issues/482), then the probe described below). **The first row and the flags row were inside, or outside the reach of, the subset 1.5.1 recommended**:
>
> | Construct | Example | Where they part |
> |---|---|---|
> | A negated class | `^[^,]{1,3}$` against two emoji | A character outside the BMP is two units in the browser and one here, so `[^,]` matches half of one there |
> | A class opening with `]` | `[]a]` | A literal `]` or `a` here; in the browser an empty class, which never matches, then the text `a]` |
> | A space inside a counted repetition | `a{1, 3}` | A repetition here; the literal text `a{1, 3}` in the browser |
> | Two quantifiers on one atom, or a quantified anchor | `a**`, `a{2}{3}`, `^*`, `$+` | Compile here; a `SyntaxError` in the browser, **so the browser fails every value** |
> | A flag other than `i`, `m` and `s` | `y`, `u`, `v`, `q`, `ii` | **Ignored here**: `compile_pattern` reads `i`, `m` and `s` and no other letter. The browser anchors the match at the start under `y`, refuses identity escapes such as `\-` under `u` and `v`, and throws on a letter it does not know or one given twice, **so it fails every value**. **No longer stored since 1.9.0** ([#944](https://github.com/sujanto-gaws/kelir/issues/944)): the save refuses each of these as `RULE_PARAM_INVALID` at `…params.flags` (§3.1's table), so the split is left only on a definition stored before it, a published revision included |
>
> ~~**Until the list is extended or the dialect is redefined, write a `both`-scoped pattern from ASCII literals, written-out classes, `^`, `$` without `m`, and the ordinary quantifiers.**~~ **Corrected in 1.5.2: that subset was not safe** ([#482](https://github.com/sujanto-gaws/kelir/issues/482)). A negated class was inside it, it said nothing about flags, and it did not exclude `i`, which the table above already showed splitting ASCII literals.
>
> ~~**Until the list is extended or the dialect is redefined, write a `both`-scoped pattern inside the subset below.** It is the subset no probe has split, which is less than a proof. **Corrected in 1.5.3** ([#493](https://github.com/sujanto-gaws/kelir/issues/493), [record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md) §7 finding 9): **a probe has split it**, by backtracking and not by grammar (below). **What was measured is that the two sides read its grammar alike, in the engines and at the value lengths named here, whenever the browser finishes the match.** On 2026-09-17, 1,200,000 random pairs of a pattern drawn from it and a value (100,000 patterns, node v24.15.0 against `regex` 1.13.1 built as `compile_pattern` builds it) were decided the same way on both sides. The values mixed ASCII with characters outside the BMP, `\r`, `\n`, U+2028, U+0085, U+212A, U+017F, `é` and Arabic-Indic digits. **The same generator, allowed negated classes, found splits**, and allowed the flag `i`, found 201. That run used V8 alone and values of six characters or fewer. [Record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md) §7 widened it the same day: 1,200,000 V8 pairs with values up to 40 code points, 160,000 more in each of Chromium 151, Firefox 153 and WebKit 26.5, and 59 hand-picked edges. One pattern split, in Firefox and in WebKit, and it was finding 9's backtracking. **The probe is [`scripts/pattern-parity/`](../../scripts/pattern-parity/README.md)**, and its README gives the commands behind each figure. **The last column is not a list of known divergences.** Most of it was split by a fixed probe or is refused at save, but some was simply left out of the probe (`\x41` and `\t` agreed where they were tried), and it stays out until something draws from it:~~
>
> **Struck in 1.5.4, not corrected** ([#499](https://github.com/sujanto-gaws/kelir/issues/499), [record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md) §8 finding 11, decision **D-88**). **Kelir makes no claim that any subset of patterns is decided the same way in the browser and on the server.** Four such claims were made, and a probe split each of them: 1.5.0's *closed*, 1.5.1's *safe*, 1.5.2's *no probe has split*, and 1.5.3's *removes the shape that gives out soonest*. The last was split at 22 characters by `[a-z]*` written twelve times, then `1`. **D-88 decided that a fourth split claim is struck, not rewritten.** The subset table 1.5.2 and 1.5.3 carried is removed, and it can be read at `c1fa91f`. **Every table in this warning is a measurement of the patterns and values it names, and says nothing about any other pattern.**
>
> **Agreement also depends on the browser finishing the match** (1.5.3, [#493](https://github.com/sujanto-gaws/kelir/issues/493); 1.5.3's closing clause, *and inside the subset it may not*, struck in 1.5.4). The `regex` crate matches in time linear in the value, and that is [ADR-0038](../architectures/adr/0038.%20Kelir%20Patterns%20Are%20the%20Linear-Time%20Subset.md)'s reason for it. The browsers backtrack, and each handles a match that runs long in its own way. **V8 keeps going, and the tab is frozen until it answers.** **SpiderMonkey throws after about seven seconds.** ~~The renderer counts an exception as a violation (`validation.ts`, the `regex` rule's `catch`), so the form refuses the value.~~ **Corrected in 1.5.6** ([#496](https://github.com/sujanto-gaws/kelir/issues/496)): the renderer leaves a match that throws **undecided**. ~~The form names the rule, or `validation.pattern`, as checked when it is submitted, and the server decides the value.~~ **Restated in 1.7.0** ([#624](https://github.com/sujanto-gaws/kelir/issues/624)): for `validation.pattern` and a `both`-scoped `regex` rule, the form names the keyword or the rule as checked when it is submitted, and the server decides the value. **For a `client`-scoped `regex` rule nothing decides it**: the server skips a `client` rule (§3.2), so the form's headline for it reads *`regex` could not be checked.*, its reason says that the rule runs in the browser only, so nothing decides it, and the value is not refused for it. Every other entry keeps the headline *… is checked when this form is submitted, not as you type.* A `server`-scoped rule is never matched in the browser. **A pattern the browser cannot compile is still a violation**: that throw comes from building the pattern, not from matching it, and the renderer tells the two apart. **JavaScriptCore can stop and answer *no match***. Measured 2026-09-17 in Playwright's builds, against the crate built as `compile_pattern` builds it. "Over 20 s" means the probe stopped waiting, not that the engine had given up:
>
> | Pattern | Value | Chromium 151 (V8) | Firefox 153 (SpiderMonkey) | WebKit 26.5 (JavaScriptCore) | Server |
> |---|---|---|---|---|---|
> | `(?:[a-z]\|[a-z0-9])*$` | `a` × 24, then `!` | match, 1.7 s | match, 2.5 s | match, 0.4 s | match |
> | `(?:[a-z]\|[a-z0-9])*$` | `a` × 28, then `!` | over 20 s | **throws after 7 s: refused** | **no match, 0.7 s** | match |
> | `^(a+)+$` | `a` × 28, then `!` | no match, 10.5 s | throws after 7 s: refused | no match, 0.5 s | no match |
> | `[a-z]*[a-z]*$` | `a` × 10,000, then `!` | over 20 s | **throws after 7 s: refused** | over 20 s | match |
> | `^[a-z]*[a-z]*[a-z]*$` | `a` × 3,000, then `!` | no match, 7.0 s | throws after 7 s: refused | no match, 7.5 s | no match |
> | `[a-z]*$` | `a` × 100,000, then `!` | match, 7.9 s | **throws after 7 s: refused** | match, 6.5 s | match |
> | Control: `^(?:[a-z][0-9])*$` | `a1` × 50,000, then `!` | no match, under 1 ms | no match, 2 ms | no match, 1 ms | no match |
>
> **The Firefox column's *refused* is the renderer as it was measured, before 1.5.6** (#496). The rows are left as measured. What 1.5.6 changes is only what the renderer does with a throw: the value is ~~left to the server~~ left undecided, and for a `client`-scoped rule nothing decides it (corrected in 1.7.0, [#624](https://github.com/sujanto-gaws/kelir/issues/624)), rather than refused. **Nothing else in the table is changed by it.** V8 still keeps the tab busy for as long as it matches, and JavaScriptCore's *no match* is still a violation, because nothing tells it from a real one. ~~Whether the save seam refuses the exponential shape is decision **D-93**, and it is not part of 1.5.6.~~ **Restated in 1.7.0 (2026-10-30, [#604](https://github.com/sujanto-gaws/kelir/issues/604))**: the save seam refuses the exponential-backtracking shape, by decision **D-93** A, as `PATTERN_BACKTRACKING_SHAPE` in the table of refused forms below. **So the first three rows' patterns, `(?:[a-z]|[a-z0-9])*$` and `^(a+)+$`, are refused when a definition is written**, and the rows stay as measured. The next three rows' patterns are not refused, and neither is the control's. A definition stored before 1.7.0 keeps its pattern until its next revision (below).
>
> **Since 1.5.6, once a keyword has failed on the field, the renderer runs none of the rules it decides itself** (#496): `matchesField`, `notMatchesField`, `oneOf`, `notOneOf` and `regex`. A value longer than `validation.maxLength` is then not matched by a `regex` rule in the browser. No verdict changes, because the keyword's violation already outranked every rule's.
>
> ~~**Three things follow, and none of them is a guarantee:**~~ **Struck in 1.5.4 with the subset** (#499). All three were written as guidance for patterns inside it, and a probe split the first at 22 characters.
>
> - ~~**The group rule above removes the shape that gives out soonest**: an exponential one, at under thirty characters. Without that shape the backtracking left is polynomial in the value's length, and it still gives out on a long enough value. In Firefox one unanchored `[a-z]*$` was refused at 100,000 characters.~~
> - ~~**Give the field a `validation.maxLength`.** Both sides decide it before `validation.pattern`, and its violation outranks any rule's, so a value over it is refused the same way whatever a pattern does. **A `validation.pattern` is then never run on a value longer than `maxLength`.** **A `regex` rule still is**: its verdict is ignored, but the browser still pays for it. Every split and every wait in the table above needed a value longer than 1,000 characters, except the exponential rows the group rule excludes. At 1,000, `[a-z]*[a-z]*$` and `^[a-z]*[a-z]*[a-z]*$` took at most 0.3 s in each browser.~~
> - ~~**Anchoring kept the verdicts here, not the time.** Every anchored row agreed, because no value in them matched, and a browser that gives up reads as refused, just as a non-match does. The browser took just as long to get there. **A value that does match an anchored pattern was not measured.**~~
>
> ~~**A pattern outside the subset is not known to diverge. It is just not known to agree.**~~ What the refusal promises is narrower than *the two sides agree*: **a pattern the server refuses ~~would certainly have diverged~~ for a construct would certainly have diverged (1.7.0); a pattern it accepts may still diverge.** A pattern refused for its shape, `PATTERN_BACKTRACKING_SHAPE` (1.7.0), is refused for what it may cost a browser, whether or not the two sides would decide it alike, and a pattern it accepts may still backtrack. [ADR-0038](../architectures/adr/0038.%20Kelir%20Patterns%20Are%20the%20Linear-Time%20Subset.md) §2 records which dialect Kelir means.
>
> **What Kelir refuses when a definition is written** ([#391](https://github.com/sujanto-gaws/kelir/issues/391), through the S10.3 envelope, at the same seam that already refuses an unregistered rule name):
>
> | Refused | Code | Why |
> |---|---|---|
> | A pattern this backend cannot compile — lookahead, backreferences, a syntax error | `PATTERN_NOT_COMPILABLE` | Stored, it **rejects every value**: the evaluator maps a compile error to *no match*, which is correct at submit (a rule that could not be applied has not been satisfied) and is a field nobody can fill |
> | A bare `\d`, `\w` or `\s`, in either case | `PATTERN_CLASS_NOT_PINNED` | It compiles on both sides and **means different things**, so the two runtimes decide one input opposite ways with nothing raised on either side — §1's Semantic Parity requirement, failing silently |
> | A POSIX bracket expression — `[[:digit:]]`, `[[:^alpha:]]` and the rest | `PATTERN_CLASS_NOT_PINNED` | **ECMA-262 has no such syntax.** Where this crate reads a named class, the browser reads an ordinary class containing `[`, `:` and the letters of the name — a different set rather than a wider or narrower one. Write the class out |
> | A Unicode property — `\p{…}` or `\P{…}` | `PATTERN_CLASS_NOT_PINNED` | **ECMA-262 reads these only under the `u` flag**, which the renderer passes only if the rule's `params.flags` asks for it; without it `\p` is an identity escape and the browser reads a literal `p`. **Refused under `u` as well** (1.5.5, [#466](https://github.com/sujanto-gaws/kelir/issues/466)): both sides then read a property, but they accept different spellings. `\p{nd}` and `\pN` compile here and throw in the browser, which fails every value. So this backend refuses the construct rather than decide which spellings both sides share. Write the class out. **Since 1.9.0 `u` is itself refused** ([#944](https://github.com/sujanto-gaws/kelir/issues/944)): a rule carrying it is refused at `…params.flags` and its pattern is not judged, so this row is reported under the flags that store, none of which is `u` |
> | `\b` or `\B` | `PATTERN_CONSTRUCT_NOT_PORTABLE` | ECMA-262 defines the boundary over `[A-Za-z0-9_]` and this crate over Unicode word characters, so `caf\b` matches `café` in the browser and not here. **A separate code because the remedy is different in kind**: a class can be written out, a boundary has to be re-expressed with the characters around it, such as `(^\|[^A-Za-z0-9_])` |
> | A group repeated without an upper bound (`*`, `+` or `{n,}`, each also lazy) whose body is **one atom carrying an unbounded quantifier**: `(a+)+`, `([a-z]*)*`, `(a+?)+`, `((?:ab)+)*`, and `((a+))+`, read through the wrapping group | `PATTERN_BACKTRACKING_SHAPE` | **The three browser engines measured here backtrack**, and this shape lets one try exponentially many ways to split some values: `^(a+)+$` held V8 for 10.5 s on 29 characters (the table above), and an unanchored pattern can be as slow on a value it matches. The server's crate does not backtrack, so the browser filling the form pays. **A separate code because the remedy differs in kind** from a class's: the pattern has to be restructured, by repeating once (`(a+)+` matches the values `a+` does), by dropping the repeat, or by repeating a group of more than one atom (1.7.0, [#604](https://github.com/sujanto-gaws/kelir/issues/604), **D-93** A). The refusal names this shape and says nothing about any other pattern |
> | The same repeat whose body is **an alternation at its top level**: `(?:[a-z]\|[a-z0-9])*`, `(cat\|dog)+` | `PATTERN_BACKTRACKING_SHAPE` | The same reason. `(?:[a-z]\|[a-z0-9])*$` split Firefox and WebKit from the server (the table above). **The scan reads the shape, not what the alternatives match**, so `(png\|jpg)+` is refused although no text matches both. Rewrite it as `^(png\|jpg)$` where one is meant, or `^(png\|jpg)(,(png\|jpg))*$` for a list; the scan does not name either, and that is all this registry says about them |
>
> ~~Both apply~~ Every code in the table applies (1.7.0) to `validation.pattern` as well as to this rule, because one evaluator decides both. **`PATTERN_BACKTRACKING_SHAPE` applies whatever the rule's `scope`**, `client` included, because the browser is the engine it protects. It is checked after the compile check and the divergence scan, so a pattern that does not compile, or that is refused for a construct, reports that alone. The detail's `path` is `definition.components.N.validation.pattern` for the keyword and `definition.components.N.rules.M.params.pattern` for the rule, nested as the component is.
>
> **A definition stored before 1.7.0 stays readable**: it is returned, and documents are created and submitted against it, because the server's evaluator is unchanged. **It is refused at its next revision**: an update to a draft, a new revision created with a body, or the publish of a draft. A new revision created with no body copies its source unchecked, so it is refused at its publish. A published revision is not reopened ([ADR-0038](../architectures/adr/0038.%20Kelir%20Patterns%20Are%20the%20Linear-Time%20Subset.md) §4).
>
> **A `regex` rule with no `pattern`, or an empty one, is refused before this table is read**, as `RULE_PARAM_MISSING` (§3.1's table, 1.6.0), so it is never reported twice. An empty pattern compiles, so none of these codes would catch it. ~~**An empty `validation.pattern` is not refused**: the keyword is not a rule, and its empty pattern is the same silent no-op ([#736](https://github.com/sujanto-gaws/kelir/issues/736)).~~ **An empty `validation.pattern` is refused the same way since 1.8.0** ([#736](https://github.com/sujanto-gaws/kelir/issues/736)): `RULE_PARAM_MISSING` at `definition.components.N.validation.pattern`, before this table is read, so it too is reported once. **A `regex` rule whose `flags` is present and not a string, or since 1.9.0 a string holding anything but `i`, `m` and `s` once each, is not judged by this table at all**: no code of this table is reported beside its `RULE_PARAM_INVALID`, because a pattern judged under flags neither side reads the same way would be judged under the wrong flags.
>
> **What the check covers, and what it does not** — the edge an absence of findings needs to mean anything ([coding standard](../standards/01.%20Coding%20Standard.md) §2.9):
>
> - **Covered:** `\d \D \w \W \s \S` anywhere in the pattern; `\p{…}` and `\P{…}` anywhere; POSIX bracket expressions inside a bracket expression; `\b` and `\B` **outside** one.
> - **Not covered, deliberately:** `\b` *inside* a bracket expression, which is a backspace escape on both sides and agrees.
> - **Not covered, and a limit rather than a decision:** a divergence neither engine expresses as syntax. Case folding under the `i` flag differs on a handful of code points and nothing detects it.
> - **Covered by the shape scan** (1.7.0): the two shapes in the table, found as the divergence scan finds constructs. The character after a backslash is consumed, so `\(a+\)+` and `a\|b+` hold no group or alternation; inside a bracket expression `(`, `*`, `+` and `|` are literals, so `[(a+)+]` holds no group. **A class opening with `]` is read as ECMA-262 reads it**: `[]` is an empty class and `[^]` is any character, each ending at that `]`, so `[^](a+)+]`, which a browser reads as `[^]`, then `(a+)+`, then `]`, is refused. The divergence scan keeps its own reading, so a class opening with `]` stays the known divergence 1.5.2 tabulated, and is not refused for it. A brace is a repeat only as ECMA-262 reads one, digits with no spaces, so `a{1, 3}` is not a repeat. Capturing, `(?:…)`, `(?P<n>…)` and flag groups such as `(?i:…)` are all groups.
> - **Not refused by the shape scan, and claimed nothing about:** a repeated group whose body is more than one atom, such as `^([a-z0-9-]+\.)+[a-z]{2,}$`, `[a-z]+(\.[a-z]+)*`, `((a)b+)*` and **`(a+b?)+`, which is exponential and is not caught**; a bounded outer repeat, such as `(a|b){0,3}` or `(a+){2}`; a group with no repeat, such as `(a+)` or `(a|b)`; and polynomial shapes, such as `[a-z]*[a-z]*$`. **A pattern the scan accepts is one it does not name, not one known to be fast.** A wider rule, refusing any repeated group that holds a quantifier or `|`, was declined on 2026-10-30, because it would refuse `([a-z]+\.)+` and its rewrite and leave no way to write dot-separated labels ([ADR-0038](../architectures/adr/0038.%20Kelir%20Patterns%20Are%20the%20Linear-Time%20Subset.md) §2's 2026-10-30 amendment).
>
> **The capability limit, stated where you meet it: Kelir patterns carry no lookahead and no backreferences.** So **server-side password complexity is several rules rather than one** — a `minLength` and one pattern per class, or a single pinned pattern per requirement. **`passwordStrength` does not cover this**: its own Rust note says the backend ignores it and relies on `validation.minLength` and `validation.pattern`, which is the keyword this decision constrains. That is a real narrowing, taken deliberately.

#### `oneOf`
Ensures the value is strictly within a provided array.
* **Use Case:** Restricting input to a dynamic list of allowed codes.
* **Params Schema:** `{ "values": ["array", "of", "allowed", "values"] }`
* **Required:** `values`, a non-empty array (1.6.0; the table above).
* **Example:**
  ```json
  { "rule": "oneOf", "scope": "both", "params": { "values": ["standard", "express", "overnight"] }, "message": "Please select a valid shipping method." }
  ```

#### `notOneOf`
Ensures the value is strictly excluded from a provided array.
* **Use Case:** Blocking reserved or disallowed values (e.g., reserved usernames).
* **Params Schema:** `{ "values": ["array", "of", "disallowed", "values"] }`
* **Required:** `values`, as for `oneOf` (1.6.0).
* **Example:**
  ```json
  { "rule": "notOneOf", "scope": "both", "params": { "values": ["admin", "root", "system"] }, "message": "This username is reserved." }
  ```

**`oneOf`/`notOneOf` vs. `validation.enum`:** Use `validation.enum` for static value sets that are baked into the schema itself — the meta-schema can then validate them, and a `select` can auto-generate its `options` from them. Use the `oneOf` rule when the allowed set is resolved at validation time (e.g., from configuration or a lookup) or when you need a custom failure `message` or an explicit `scope`.

---

### 3.2 Scope: `client` (UX Enhancements)
*These rules are evaluated exclusively by the Vue frontend to improve the user experience. The backend completely ignores these rules during payload validation.*

#### `passwordStrength`
Evaluates the complexity of a password for a visual strength meter.
* **Use Case:** Real-time visual feedback (e.g., red/yellow/green bar) as the user types.
* **Params Schema:**
  ```json
  { "minScore": "integer (1-4)" }
  ```
* **Implementation Notes:**
  * **Vue:** Use a library like `zxcvbn` to calculate the score. If `score < params.minScore`, trigger the error message.
  * **Rust:** Ignored. The backend relies on the base `validation.minLength` and `validation.pattern` for actual password security.

#### `async`
Triggers a debounced, read-only API call to provide real-time UX feedback.
* **Use Case:** Checking username availability or validating a promo code format while the user is typing.
* **Params Schema:**
  ```json
  { 
    "endpoint": "string (Relative API path)", 
    "method": "string (GET or POST)", 
    "debounce": "integer (milliseconds)" 
  }
  ```
* **Security Warning:** The frontend must only call endpoints explicitly allow-listed in the Vue router/API client. The backend must treat this endpoint as strictly read-only and rate-limited.
* **Request/Response Contract:** The endpoint is called via `POST` with the body:
  ```json
  { "key": "username", "value": "current field value", "formId": "user_registration_v1" }
  ```
  and must respond with:
  ```json
  { "valid": true }
  ```
  or, on failure, `{ "valid": false, "message": "Optional override for the rule's message" }`.
* **Implementation Notes:**
  * **Vue:** ~~Wrap the fetch call in a Zod `refine` or Yup `test` that returns a Promise. Apply the debounce at the component level. Note that Zod integration requires the async parse path — `parseAsync`/`safeParseAsync` — because a synchronous `parse` throws on async refinements.~~ The renderer does not decide this rule yet, and says so: no endpoint is allow-listed (`validation.ts`). The registry's contract above is unchanged: the endpoint must be allow-listed, read-only and rate-limited, and the debounce sits at the component level (1.5.7).

---

### 3.3 Scope: `server` (Security & Business Logic)
*These rules contain sensitive business logic or require database access. They are evaluated exclusively by the Rust backend. The frontend will only display the error message if the backend returns a `400 Bad Request` upon form submission.*

#### `unique`
Verifies that the submitted value does not already exist in a specific database table/column.
* **Use Case:** Ensuring usernames, email addresses, or slug identifiers are globally unique.
* **Params Schema:**
  ```json
  { "table": "string", "column": "string", "ignoreId": "string (Optional, for edit forms)" }
  ```
* **Example:**
  ```json
  { "rule": "unique", "scope": "server", "params": { "table": "users", "column": "email" }, "message": "This email is already registered." }
  ```
* **Implementation Notes:**
  * **Rust:** Execute a parameterized `SELECT COUNT(*)`. *Never* interpolate the `table` or `column` strings into the SQL; map them to an allow-list of known tables and columns first. The [coding standard](../standards/01.%20Coding%20Standard.md) §2.5 requires compile-time-verified queries, and `sqlx::query!` cannot take a runtime table name at all — so the allow-list is not merely advice here, it is the only shape that compiles: match the pair to a fixed `sqlx::query_scalar!` per known target.

#### `exists` (Foreign Key Validation)
Verifies that the submitted value corresponds to a valid primary key in a related database table.
* **Use Case:** Ensuring a submitted `department_id` or `category_id` actually exists in the database.
* **Params Schema:** `{ "table": "string", "column": "string" }`
* **Example:**
  ```json
  { "rule": "exists", "scope": "server", "params": { "table": "departments", "column": "id" }, "message": "The selected department does not exist." }
  ```
* **Implementation Notes:**
  * **Rust:** Execute a parameterized `SELECT COUNT(*)`. *Never* interpolate the `table` or `column` strings into the SQL; map them to an allow-list of known tables and columns first. The [coding standard](../standards/01.%20Coding%20Standard.md) §2.5 requires compile-time-verified queries, and `sqlx::query!` cannot take a runtime table name at all — so the allow-list is not merely advice here, it is the only shape that compiles: match the pair to a fixed `sqlx::query_scalar!` per known target.

#### `authorized` (RBAC / Permission Check)
Verifies that the currently authenticated user session has the required permissions to submit the specific value for this field.
* **Use Case:** Preventing a standard user from tampering with the payload to set `role: "admin"`.
* **Params Schema:**
  ```json
  { "requiredPermission": "string", "allowedValues": ["array", "of", "values"] }
  ```
* **Implementation Notes:**
  * **Rust:** Take the caller's permissions from the request's authenticated claims — the same `Authenticated` extractor every protected route uses, never a value read out of the payload. If `payload[current_key]` is not in `allowedValues`, or the caller lacks `requiredPermission`, reject the payload.

---

## 4. Extending the Registry (Standard Operating Procedure)

If a developer needs to introduce a new validation rule (e.g., `validateCryptoAddress`), they must follow this workflow:

1. **Draft the Rule:** Define the `rule` name, `scope`, and `params` schema, **and which of its parameters are required**: those without which it accepts every value or refuses every value (1.6.0).
2. **Update this Registry:** Add the rule to the appropriate scope section in this document.
3. **Implement in Vue:** Add the logic to ~~the `zodBuilder.ts` (or equivalent) switch statement~~ the renderer's rule catalogue, ~~`kelir-frontend/src/features/rad/renderer/validation.ts`~~ `kelir-frontend/packages/builders/src/renderer/validation.ts` (1.5.7; moved 2026-12-18 by ADR-0056).
4. **Implement in Rust:** Add the logic to the backend's server-rule evaluator (`evaluate_server_rules` or equivalent) as a new `match` arm. An unrecognised rule name MUST be an error, not a skipped arm — a rule the backend silently ignores is a `server`-scoped check that does not run.
5. ~~**Update Meta-Schema (Optional):** If the rule requires strict parameter validation, update the `advancedRule` definition in `jfss-meta-v2.0.1.json` to include an `if/then` block for the new `rule` string.~~ **Declare its required parameters in the write-time check** (1.6.0, [#722](https://github.com/sujanto-gaws/kelir/issues/722)): an entry in `REQUIRED_PARAMS` in ~~`kelir-backend/src/modules/rad/domain/engine.rs`~~ `kelir-backend/kelir-schema/src/rad/domain/engine.rs` (moved 2026-12-16 by [ADR-0053](../architectures/adr/0053.%20The%20Schema%20Crate%20Is%20a%20Workspace%20Member%20Inside%20kelir-backend%20and%20Carries%20Kelir's%20Release%20Version.md)), which refuses a definition without them at create, update and publish (§3.1), and the same entry in the form builder's `REQUIRED_PARAMS` in ~~`kelir-frontend/src/features/admin/form-builder/propertyEdits.ts`~~ `kelir-frontend/packages/builders/src/form-builder/propertyEdits.ts` (moved 2026-12-18 by [ADR-0056](../architectures/adr/0056.%20The%20Builders%20and%20the%20Form%20Renderer%20Are%20an%20npm%20Workspace%20Package%20Inside%20kelir-frontend,%20Shipped%20as%20Source%20with%20the%20UI%20Primitives.md)), which seeds the empty shape and flags it. **Not the meta-schema**: JFSS 2.0.1 is a Final Standard, so `jfss-meta-v2.0.1.json` changes only with a new major version, and an `if/then` per rule name could still not say that a `target` names a key in the rule's scope.
6. **Code Review:** The PR must be reviewed by at least one frontend and one backend engineer to ensure parity.

---

## 5. Error Code Mapping (Backend to Frontend)

When the backend rejects a payload due to a `server` or `both` scoped rule, it must return a standardized error response so the Vue frontend can map the error back to the correct field. This contract is defined normatively in JFSS v2.0.1, Section 10.3; the summary below must not diverge from it.

Each entry in `details` carries a `path` (a **Dot-Notation Path** — for array rows this is not a bare `key`, e.g. `line_items.2.product_sku`), the `rule` that failed, a stable machine-readable `code`, and a server-rendered fallback `message`.

**Standard Backend Error Response:**
```json
{
  "status": 400,
  "error": "VALIDATION_FAILED",
  "details": [
    {
      "path": "email",
      "rule": "unique",
      "code": "DUPLICATE_VALUE",
      "message": "This email is already registered."
    },
    {
      "path": "line_items.2.product_sku",
      "rule": "unique",
      "code": "DUPLICATE_VALUE",
      "message": "Duplicate SKU."
    }
  ]
}
```

**Frontend Handling:**
The Vue submission handler must catch the `400` response, iterate through the `details` array, and inject the `message` into the reactive `errors` state by resolving the `path` to the exact field (including the array row), triggering the UI to display the error beneath the correct field.

---

## 6. Changelog

- **1.9.0 (2026-12-11):** **The save refuses a `regex` rule's string `flags` holding anything but `i`, `m` and `s`, each at most once** ([#944](https://github.com/sujanto-gaws/kelir/issues/944), [construction plan 23](../../projects/planning/23.%20Sprint%2027%20Kelir%20Studio%20Prerequisites%20Construction%20Plan.md) batch B10). 1.8.0 refused a non-string `flags` and passed any string through, so a rule with `u`, `y` or `ii` stored: submit honoured `i`, `m` and `s` and dropped the rest, and the browser threw on an unknown or repeated letter, failing every value, or read `u`, `v` and `y` as changing the match. Such a `flags` is now `RULE_PARAM_INVALID` at `…params.flags` at create, update and publish, the shape 1.8.0 gave a non-string one, with a message naming each offending character or repeated letter; its pattern is not also judged. `g` and `d` are refused with the rest. An absent `flags`, `""` and `i`, `m` and `s` in any order, each once, still store. §3.1's table gains a row; its note on what is not checked, which said such letters were not refused here, is struck in place and restated; the `regex` entry's `flags` lines, the divergence table's flags row, the `\p{…}` row and the note under the pattern-check table are amended in place. **A minor version**, as 1.8.0 was: a refusal is added. **Published revisions and submit are unchanged**: a stored revision with `u` or `ii` still takes documents, read as before. [JFSS](JSON%20Form%20Schema.md) §13 takes erratum E-9, and the meta-schema is unchanged.
- **1.8.0 (2026-11-05):** **The save refuses a `regex` rule's non-string `flags` and an empty `validation.pattern`** ([#735](https://github.com/sujanto-gaws/kelir/issues/735), [#736](https://github.com/sujanto-gaws/kelir/issues/736), [construction plan 21](../../projects/planning/21.%20Sprint%2025%20Hardening%20Construction%20Plan.md) row 24's server half). The save-time pattern check read a non-string `flags` as no flags, and submit read it as its JavaScript string, so `true` was checked as one thing and built as another, and the browser could not build it at all. It is now `RULE_PARAM_INVALID` at `…params.flags` at create, update and publish, and its pattern is not also judged; an absent `flags` and `""` still store. An empty keyword pattern, which compiles and accepts every filled-in value, is `RULE_PARAM_MISSING` at `…validation.pattern`, the code an empty rule pattern carries. §3.1's table gains both rows, and its note on what is not checked and the `regex` entry are amended in place; the note under the pattern-check table and the `regex` entry's Vue note, which read as if a `null` `flags` would throw, are struck in place and restated. **A minor version**, as 1.6.0 was: two refusals are added. **Published revisions and submit are unchanged**, as for 1.6.0 and 1.7.0. [JFSS](JSON%20Form%20Schema.md) §13 takes erratum E-6 for the keyword, and the meta-schema is unchanged.
- **1.7.1 (2026-11-04):** **The renderer reads a missing `pattern` or `target` as the server does** ([#737](https://github.com/sujanto-gaws/kelir/issues/737), [construction plan 21](../../projects/planning/21.%20Sprint%2025%20Hardening%20Construction%20Plan.md) row 24). §3.1's note under the parameter table said a `regex` with no `pattern` reads in the browser as the text `undefined`, so the renderer refused most values the server accepted, and `matchesField` and `notMatchesField` with no `target` read a field keyed `undefined`. The renderer now reads a missing `pattern` or `target` as `""`, as the server does, and the note is struck in place and restated as one reading rule: a missing `pattern` or `target` is `""` on both sides, and a `null` one is the text `null` on both. The `regex` entry says the same, and says `flags` is not covered by it. **A patch version**, as 1.5.7 was: no rule, code or refusal changed, and the save already refuses a missing parameter (1.6.0), so the reading matters for definitions stored before it. The 1.6.0 entry below is left as written.
- **1.7.0 (2026-10-30):** **The save seam refuses the exponential-backtracking shape** ([#604](https://github.com/sujanto-gaws/kelir/issues/604), decision **D-93** A, [construction plan 21](../../projects/planning/21.%20Sprint%2025%20Hardening%20Construction%20Plan.md) row 12), as an amendment to [ADR-0038](../architectures/adr/0038.%20Kelir%20Patterns%20Are%20the%20Linear-Time%20Subset.md). **A minor version**, as 1.4.0, 1.5.0 and 1.6.0 were, because it adds a refusal and a code. `PATTERN_BACKTRACKING_SHAPE` refuses a group repeated without an upper bound whose body is one atom carrying an unbounded quantifier, or an alternation at its top level, in `validation.pattern` and in a `regex` rule of any `scope`, at create, update and publish. **The narrow rule is the product owner's choice of 2026-10-30**, within D-93 A: the broad one, any repeated group holding a quantifier or `|`, was declined because it leaves no way to write dot-separated labels. **The warning names the shapes refused and claims nothing about the patterns accepted**: the check's boundary lists what the scan does not refuse, `(a+b?)+` among them, which is exponential and is not caught, and no subset is restated (**D-88**). 1.5.6's sentence that the refusal is D-93's and not part of 1.5.6 is struck and restated, and the refusal's one-directional promise is narrowed to the constructs. **The give-up paragraph is corrected for a `client`-scoped rule** ([#624](https://github.com/sujanto-gaws/kelir/issues/624)): 1.5.6 said the server decides a match the browser gives up on, and the server skips a `client` rule, so nothing decides one. The 1.5.6 entry below is left as written. **Definitions already stored stay readable and are refused at their next revision.** Submit is unchanged, and no rule is added, removed or re-scoped.
- **1.6.0 (2026-10-15):** **Each §3.1 rule's required parameter is marked, and a definition without it is refused when it is written** ([#722](https://github.com/sujanto-gaws/kelir/issues/722), Sprint 24 row 4). The meta-schema requires `params` and accepts any object in it, so `{"rule": "oneOf", "scope": "both", "params": {"values": []}, "message": "Pick one."}` was stored, published, and then refused every value anybody typed, with a message the author wrote for another reason. An empty `regex`, `notMatchesField` or `notOneOf` accepted every value. **A minor version**, as 1.4.0 and 1.5.0 were, because it adds refusals and codes. **§3.1 now marks the parameter each rule cannot work without**: `target` for `matchesField` and `notMatchesField`, a non-empty string naming a data key in the rule's scope other than its own; `pattern` for `regex`, a non-empty string; `values` for `oneOf` and `notOneOf`, a non-empty array. It tabulates three new S10.3 codes, `RULE_PARAM_MISSING`, `RULE_PARAM_INVALID` and `RULE_TARGET_NOT_FOUND`, refused at create, update and publish. The scope is the record the rule is read against at submit, so a row's rule naming a top-level field is refused. A note under the table says the verdicts are the server's, on filled-in values, and that the browser reads a `regex` with no `pattern` differently ([#737](https://github.com/sujanto-gaws/kelir/issues/737)). **§4's step 5 is struck**: a rule's parameters are no longer sent to the meta-schema, which JFSS 2.0.1 freezes, and a new rule declares its required parameters in the write-time check. The `regex` warning says an empty `pattern` is refused before its table is read. JFSS §6.2 points here, as erratum E-4. **Revisions already published are not re-checked, and submit is unchanged.** No rule is added, removed, or re-scoped.
- **1.5.7 (2026-10-01):** **The Vue notes stop prescribing Zod and Yup** ([#626](https://github.com/sujanto-gaws/kelir/issues/626), record 20 finding 9). Kelir's renderer uses neither: it decides the rules in its own catalogue, `kelir-frontend/src/features/rad/renderer/validation.ts`, and the server validates every submission. [#577](https://github.com/sujanto-gaws/kelir/pull/577) removed them from the architecture documents, the SDD and the coding standard, and missed this registry. §1.1's frontend-parity condition, the `matchesField` and `async` implementation notes, and §4's step 3 are struck in place beside what the renderer does. The `async` note now says the renderer does not decide the rule yet. No rule, scope, code or refusal changed.
- **1.4.1 (2026-09-11):** **1.4.0 called the `regex` question resolved, and it is not wholly.** The save-time refusal closes lookahead, backreferences and a bare `\d`, `\w` or `\s`; `\b`, POSIX bracket expressions and `\p{…}` still compile on the server and diverge silently in the browser ([#413](https://github.com/sujanto-gaws/kelir/issues/413), the [Sprint 16 independent pass](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md) finding 1). The warning under `regex` now says which. Found again by the `v0.7.0` pre-flight schema check; 1.4.0's entry below is left as written. No rule is added, removed, or re-scoped.
- **1.5.6 (2026-09-26):** **A match the browser throws on is left to the server, not refused** ([#496](https://github.com/sujanto-gaws/kelir/issues/496), the product owner's 2026-09-25 decision, options 2A and 1A). The warning under `regex` said the renderer counts an exception as a violation, and it now leaves the rule, or `validation.pattern`, undecided, and the server decides on submit. **A pattern the browser cannot compile still fails**: the renderer compiles first, and treats only a throw from the match as undecided. **Once a keyword has failed on the field, the renderer also runs none of the rules it decides itself** (`matchesField`, `notMatchesField`, `oneOf`, `notOneOf` and `regex`), which changes no verdict. The measured table is left as measured, with a note that its *refused* is the renderer before this version. **This fixes only the engine that throws.** It says nothing about which patterns the two sides decide alike (**D-88**), and changes nothing for an engine that keeps matching or answers *no match*. No rule, code or refusal changed.
- **1.5.5 (2026-09-17):** **The `\p{…}` refusal row says what happens under `u`** ([#466](https://github.com/sujanto-gaws/kelir/issues/466), record 16 finding 3). The row explained the refusal only for a rule without the flag, and the refusal's message told a rule carrying `u` that it did not. **The refusal did not change, and neither did any other row**: `\p` is refused whatever the flags. What changed is the reason, and the reasons for a negated class (`\D`, `\W`, `\S`) and for `\B`, which had been their positive forms' reasons. Those needed no table change, because the rows already name the constructs and not their messages. No rule is added, removed, or re-scoped.
- **1.5.4 (2026-09-17):** **The subset claim is struck, not corrected** ([#499](https://github.com/sujanto-gaws/kelir/issues/499), [record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md) §8 finding 11, **D-88**). 1.5.3 said its group rule removed *"the shape that gives out soonest"*. `[a-z]*` written twelve times, then `1`, has no group, is inside 1.5.3's subset, and makes Firefox refuse a 22-character value that the server accepts. This is the fourth claim about the subset that a probe has split, and D-88 decided the fourth is struck. **The `regex` warning now claims no subset of agreeing patterns**: the subset table is removed (it is at `c1fa91f`), and the advice, its three inferences and the sentence about patterns outside it are struck in place. The measured tables stay, as measurements of what they name. No rule, code or refusal changed. **Nobody read this version before `v0.8.0` was tagged**, as D-88 decided. *Amended the same day, in the `v0.8.0` release run's schema gate*: the params example still sent authors to *the subset below*, which this version removed, so it now points at the warning.
- **1.5.3 (2026-09-17):** **1.5.2 said *no probe has split* the subset, and one has.** [#493](https://github.com/sujanto-gaws/kelir/issues/493), [record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md) §7 finding 9: `(?:[a-z]|[a-z0-9])*$` is inside 1.5.2's subset. Against 28 `a`s and a `!`, WebKit answers *no match*, Firefox throws (which the renderer counts as a violation), Chrome runs past 20 seconds, and the server matches. **The warning now says what was measured**: grammar, in named engines and at named lengths, provided the browser finishes. **It tabulates what happens when the browser does not**, measured in all three engines. **The subset excludes a quantified group holding `|` or a quantifier**, and **it recommends `validation.maxLength`** as the bound on both the split and the wait, with the limit that a `regex` rule is still run past it. The flags row stops implying `s` has a row. **The probe moves into the tree at `scripts/pattern-parity/`** ([#494](https://github.com/sujanto-gaws/kelir/issues/494)), with the two control characters the published copy had lost written as `\u` escapes. No rule, code or refusal changed.
- **1.5.2 (2026-09-17):** **1.5.1 called a subset safe, and it was not.** [#482](https://github.com/sujanto-gaws/kelir/issues/482), [record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md) finding 1: `^[^,]{1,3}$`, built only from what 1.5.1 recommended, rejects two emoji in the browser and accepts them on the server. The subset said nothing about flags, and the server reads only `i`, `m` and `s`. **The warning under `regex` now carries a subset probed on both engines and says it is measured, not proven**, with its method, its size and a positive control. It also tabulates five more stored constructs: a negated class, a class opening with `]`, a space inside `{n, m}`, stacked quantifiers, and flags other than `i`, `m` and `s`. `~~` and `&&` join the set-operation row. `i` over ASCII is now named (U+212A onto `k`, U+017F onto `s`), and the params example stops suggesting `i`. No rule, code or refusal changed; two code comments that repeated a wrong claim are corrected in the same change.
- **1.5.1 (2026-09-16):** **1.5.0 said *Closed*, and it was not.** [#465](https://github.com/sujanto-gaws/kelir/issues/465), [record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md) finding 2: about twenty constructs outside the refusal's list are still stored and still decide inputs differently on the two sides. `.` against a character outside the BMP is the ordinary one, and inline flags such as `(?i)` are the worst, because the browser cannot build them and fails every value. **The warning under `regex` now tabulates them, states what the refusal does and does not promise, and gives the subset an author can rely on.** No rule, code or refusal changed; this is a correction to a claim.
- **1.5.0 (2026-09-13):** **Closed the three divergences 1.4.1 recorded as open** ([#413](https://github.com/sujanto-gaws/kelir/issues/413), Sprint 18 item 1). `\b`/`\B`, POSIX bracket expressions and `\p{…}`/`\P{…}` are refused where a definition is written, joining the bare classes. **`\b` earns its own code**, `PATTERN_CONSTRUCT_NOT_PORTABLE`, because it has no portable spelling — a class can be transcribed and a boundary has to be re-expressed. **The check's boundary is now stated** rather than left to be inferred. **And the refusal's explanation is corrected**: one message had served `\d`, `\w` and `\s`, saying *ECMA-262's classes are ASCII and this crate's are Unicode* and ending *write `[0-9]`* whatever the pattern was. **For `\s` both halves were wrong** — both sides read it as Unicode whitespace, differing at exactly U+0085 and U+FEFF in opposite directions, and a digit class is not a remedy for a whitespace one. Each construct now carries its own reason.
- **1.4.0 (2026-09-09):** **Resolved the `regex` rule's open question as decision D-15.** The "ECMA 262 regex" params schema is constrained to what the Rust `regex` crate honours, checked when a form definition is written rather than when it is filled in ([#391](https://github.com/sujanto-gaws/kelir/issues/391)): an uncompilable pattern is `PATTERN_NOT_COMPILABLE` and a bare `\d`, `\w` or `\s` is `PATTERN_CLASS_NOT_PINNED`, both through the S10.3 envelope and both applying to `validation.pattern` too. **`fancy-regex` was the rejected alternative**, on the ReDoS exposure a tenant-authored pattern would open rather than on what it can express. The interim guidance under the `regex` warning becomes the rule; the capability limit — no lookahead, no backreferences, so server-side password complexity is several rules — is stated there. No rule is added, removed, or re-scoped.
- **1.3.0 (2026-08-21):** **Removed Go.** Decision **D-11**: Kelir's backend is Rust, and this registry had been naming Go alongside it throughout. Restated §1.1 for two runtimes and added a **Semantic Parity** requirement — for a `scope: "both"` rule the two implementations must agree on the edge cases, which is what the `regex` entry had been quietly failing. Converted every `Go/Rust` implementation note to Rust and made them concrete rather than generic: `matchesField` gains the `serde_json::Value` equality caveat; `unique` and `exists` state why the allow-list is the only shape that compiles under `sqlx::query!`; `authorized` names the authenticated claims rather than "the JWT/Session context"; §4 step 4 requires an unrecognised rule name to be an error rather than a skipped `match` arm. No rule is added, removed, or re-scoped.
- **1.2.0 (2026-08-21):** Recorded the [operator-parity spike](../../projects/spikes/01.%20JFSS%20Operator%20Parity.md) (#31) finding against the `regex` rule: the "ECMA 262 regex" params schema is not honourable by the Rust `regex` crate — lookahead and backreferences are rejected at compile time, and `\d` diverges silently between the ASCII ECMA-262 class and Rust's Unicode `Nd`, which for a `scope: "both"` rule means the two sides reach opposite verdicts on the same input. Added Rust implementation notes and interim guidance; the two candidate resolutions are open.
- **1.1.0 (2026-08-05):** Aligned the Section 5 error-response contract with JFSS v2.0.1 Section 10.3 (`path` with dot-notation, plus `rule`, `code`, `message`); added the document header and title; added examples for `notMatchesField`, `oneOf`, `notOneOf`, and `exists` (with the SQL-injection allow-list warning); split `oneOf`/`notOneOf` into separate entries; clarified `oneOf`/`notOneOf` vs. `validation.enum`; defined the `async` rule's request/response contract and Zod async-parse note; fixed the stale `jfss-meta.json` filename reference.
- **1.0.0:** Initial release.

---
