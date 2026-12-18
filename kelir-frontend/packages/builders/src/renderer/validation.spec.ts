import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  UnknownValidationRuleError,
  VALIDATION_RULES,
  applyRule,
  validateField,
  type FieldViolation,
  type UndecidedRule,
} from './validation'
import type { JfssAdvancedRule, JfssDataComponent, JfssScope, JfssValidation } from '../types/jfss'

/**
 * The rule catalogue, case for case against the two documents that define it
 * (#163 AC1, AC3).
 *
 * **Pure, so every case is a case rather than a rendered form.** The composable
 * that runs these over a live payload has its own spec; what is asserted here
 * is what JFSS §5 and the [Validation Rule
 * Registry](../../../../../docs/schema/JFSS%20Validation%20Rule%20Registry.md)
 * §3 say a value is worth, which is the part a browser is a poor place to read.
 *
 * **The registry's own §3.3 rules are covered here and not in the fixture**,
 * deliberately. A `unique` rule in the shared purchase-requisition definition
 * would oblige #164 to implement a real uniqueness check against a real table
 * before that fixture could be submitted at all, which is scope this issue has
 * no business creating. The behaviour that matters — the frontend does not
 * decide a `server`-scoped rule, and does not report it as passed — is a
 * property of this function and is asserted directly.
 */

function field(validation: JfssValidation, extra: Partial<JfssDataComponent> = {}) {
  return {
    id: 'f',
    role: 'data',
    type: 'textfield',
    key: 'f',
    label: 'F',
    validation,
    ...extra,
  } as JfssDataComponent
}

/** The verdict alone, which is what nearly every case below is about. */
function verdict(
  component: JfssDataComponent,
  value: unknown,
  scope: Record<string, unknown> = {},
): FieldViolation | undefined {
  return validateField(component, value, scope).violation
}

describe('JFSS §5, the basic validation keywords', () => {
  it('refuses an empty required field and accepts an empty optional one', () => {
    expect(verdict(field({ type: 'string', required: true }), '')?.rule).toBe('required')
    expect(verdict(field({ type: 'string' }), '')).toBeUndefined()
  })

  it('treats null, an empty string and an empty array as empty and false as a value', () => {
    const required = field({ type: 'boolean', required: true })

    expect(verdict(field({ type: 'string', required: true }), null)?.rule).toBe('required')
    expect(verdict(field({ type: 'array', required: true }), [])?.rule).toBe('required')

    // The parity-preserving reading, and the one JFSS §5 supports: `false` is
    // present and non-empty, and the backend's `serde_json` agrees. A client
    // that called it empty would refuse submissions the server accepts.
    expect(verdict(required, false)).toBeUndefined()
  })

  it('gives a tick-box that must be ticked the mechanism that already exists', () => {
    // `enum: [true]` says "must be ticked" without giving `required` a second
    // meaning that only one of the two runtimes would know about.
    const consent = field({ type: 'boolean', enum: [true] })

    expect(verdict(consent, false)?.rule).toBe('enum')
    expect(verdict(consent, true)).toBeUndefined()
  })

  it('checks the declared type of a present value', () => {
    expect(verdict(field({ type: 'number' }), '12')?.rule).toBe('type')
    expect(verdict(field({ type: 'integer' }), 1.5)?.rule).toBe('type')
    expect(verdict(field({ type: 'integer' }), 2)).toBeUndefined()
    expect(verdict(field({ type: 'array' }), { a: 1 })?.rule).toBe('type')
  })

  it('applies the string keywords', () => {
    expect(verdict(field({ type: 'string', minLength: 3 }), 'ab')?.rule).toBe('minLength')
    expect(verdict(field({ type: 'string', maxLength: 3 }), 'abcd')?.rule).toBe('maxLength')
    expect(verdict(field({ type: 'string', pattern: '^[A-Z]+$' }), 'abc')?.rule).toBe('pattern')
    expect(verdict(field({ type: 'string', pattern: '^[A-Z]+$' }), 'ABC')).toBeUndefined()
  })

  it('applies the numeric bounds', () => {
    expect(verdict(field({ type: 'number', minimum: 1 }), 0)?.rule).toBe('minimum')
    expect(verdict(field({ type: 'number', maximum: 10 }), 11)?.rule).toBe('maximum')
    expect(verdict(field({ type: 'number', minimum: 0 }), 0)).toBeUndefined()
  })

  it('decides every format §5 lists', () => {
    const cases: [JfssValidation['format'], string, string][] = [
      ['email', 'someone@example.com', 'someone@'],
      ['uri', 'https://example.com/a', 'not a uri'],
      ['date', '2026-08-26', '2026-08-32'],
      ['time', '09:30', '9:30'],
      ['date-time', '2026-08-26T09:30:00Z', 'yesterday'],
      ['uuid', '3f2504e0-4f89-41d3-9a0c-0305e82c3301', '3f2504e0'],
    ]

    for (const [format, good, bad] of cases) {
      expect(
        verdict(field({ type: 'string', format }), good),
        `${format} accepts ${good}`,
      ).toBeUndefined()
      expect(
        verdict(field({ type: 'string', format }), bad)?.rule,
        `${format} refuses ${bad}`,
      ).toBe('format')
    }
  })

  it('refuses a date that matches the shape and is not a day', () => {
    // `2026-02-31` passes every pattern anyone writes for a date.
    expect(verdict(field({ type: 'string', format: 'date' }), '2026-02-31')?.rule).toBe('format')
  })

  it('pins digit classes to [0-9] rather than \\d', () => {
    // The Validation Rule Registry's interim guidance under the `regex`
    // warning. ECMA-262 reads `\d` as ASCII and the Rust crate reads it as
    // Unicode `Nd`, so a date format written with `\d` would accept
    // Arabic-Indic digits here and the two sides would disagree with nothing
    // raised on either. This asserts the pin rather than the intention.
    expect(verdict(field({ type: 'string', format: 'date' }), '٢٠٢٦-٠٨-٢٦')?.rule).toBe('format')
  })

  it('applies enum, uniqueItems and uniqueBy', () => {
    expect(verdict(field({ type: 'string', enum: ['A', 'B'] }), 'C')?.rule).toBe('enum')
    expect(verdict(field({ type: 'array', uniqueItems: true }), [1, 2, 1])?.rule).toBe(
      'uniqueItems',
    )
    expect(
      verdict(field({ type: 'array', uniqueBy: 'sku' }), [{ sku: 'A' }, { sku: 'A' }])?.rule,
    ).toBe('uniqueBy')
  })

  it('reads uniqueBy with several keys as one combination', () => {
    // §5 allows a string or an array, and the meta-schema's `oneOf` is what
    // makes the array form storable. Two keys mean the *pair* is unique — each
    // column repeating on its own is fine.
    const component = field({ type: 'array', uniqueBy: ['sku', 'warehouse'] })

    expect(
      verdict(component, [
        { sku: 'A', warehouse: 'N' },
        { sku: 'A', warehouse: 'S' },
      ]),
    ).toBeUndefined()

    expect(
      verdict(component, [
        { sku: 'A', warehouse: 'N' },
        { sku: 'A', warehouse: 'N' },
      ])?.rule,
    ).toBe('uniqueBy')
  })

  it('skips every other keyword for an empty optional value', () => {
    // JSON Schema's own semantics, and what keeps an optional field optional: a
    // blank date is not a malformed date.
    expect(verdict(field({ type: 'string', format: 'date', minLength: 4 }), '')).toBeUndefined()
  })

  it('reports one violation per field, in the order a person would want them', () => {
    // "too short" about an empty box says the same thing as "required" and
    // answers the wrong question.
    expect(verdict(field({ type: 'string', required: true, minLength: 3 }), '')?.rule).toBe(
      'required',
    )
  })

  it('takes the message the definition supplies over its own', () => {
    const supplied = field({
      type: 'string',
      required: true,
      messages: { required: 'Every request needs a title.' },
    })

    expect(verdict(supplied, '')?.message).toBe('Every request needs a title.')
    // And a keyword the definition says nothing about still says something.
    expect(verdict(field({ type: 'string', required: true }), '')?.message).not.toBe('')
  })
})

describe('the Validation Rule Registry §3, the advanced rules', () => {
  const withRule = (rule: string, scope: 'client' | 'server' | 'both', params: object = {}) =>
    field(
      { type: 'string' },
      { rules: [{ rule, scope, params: params as Record<string, unknown>, message: 'No.' }] },
    )

  it('decides matchesField and notMatchesField against the current scope', () => {
    const matches = withRule('matchesField', 'both', { target: 'password' })

    expect(verdict(matches, 'secret', { password: 'secret' })).toBeUndefined()
    expect(verdict(matches, 'secret', { password: 'other' })?.rule).toBe('matchesField')

    const differs = withRule('notMatchesField', 'both', { target: 'old_password' })

    expect(verdict(differs, 'new', { old_password: 'old' })).toBeUndefined()
    expect(verdict(differs, 'old', { old_password: 'old' })?.rule).toBe('notMatchesField')
  })

  it('decides regex, and treats a pattern it cannot compile as unmet', () => {
    const cost = withRule('regex', 'both', { pattern: '^[A-Z]{2}-[0-9]{4}$' })

    expect(verdict(cost, 'FN-0142')).toBeUndefined()
    expect(verdict(cost, 'fn-142')?.rule).toBe('regex')

    // A rule that could not be applied has not been satisfied.
    expect(verdict(withRule('regex', 'both', { pattern: '([' }), 'anything')?.rule).toBe('regex')
  })

  it('fails every value under a stored flags that repeats or capitalises a letter (#944)', () => {
    // Save refuses these since Registry 1.9.0, but a revision stored before
    // may carry one, and #944 criterion 11 leaves this side reading it as
    // before: `new RegExp` throws, so the rule is unmet whatever the value.
    for (const flags of ['ii', 'imm', 'sis', 'I', 'M', 'S']) {
      const flagged = withRule('regex', 'both', { pattern: '^a$', flags })

      expect(verdict(flagged, 'a')?.rule, flags).toBe('regex')
    }

    // Each of `i`, `m` and `s` once still builds, and `i` is read.
    expect(
      verdict(withRule('regex', 'both', { pattern: '^a$', flags: 'ims' }), 'A'),
    ).toBeUndefined()
  })

  it('decides oneOf and notOneOf', () => {
    expect(verdict(withRule('oneOf', 'both', { values: ['a', 'b'] }), 'c')?.rule).toBe('oneOf')
    expect(verdict(withRule('oneOf', 'both', { values: ['a', 'b'] }), 'a')).toBeUndefined()
    expect(verdict(withRule('notOneOf', 'both', { values: ['admin'] }), 'admin')?.rule).toBe(
      'notOneOf',
    )
  })

  it('shows the message the rule carries, which §6.2 makes required', () => {
    expect(verdict(withRule('oneOf', 'both', { values: ['a'] }), 'z')?.message).toBe('No.')
  })

  it('leaves a server-scoped rule to the server, and does not report it as passed', () => {
    // §3.3: the frontend shows the error only after the backend refuses the
    // submission. Not a violation here, and not silence either — the rule is
    // returned as undecided, which is what lets the form say so.
    const outcome = validateField(withRule('unique', 'server', { table: 'users' }), 'taken', {})

    expect(outcome.violation).toBeUndefined()
    expect(outcome.undecided).toEqual([])
  })

  it('names a client-scoped rule it cannot decide rather than skipping it', () => {
    // Registry §3.2's `passwordStrength` wants a scoring library Kelir does not
    // carry. Adding one is a decision; reporting the check as passed is a
    // defect, and this is the difference.
    const outcome = validateField(withRule('passwordStrength', 'client', { minScore: 3 }), 'x', {})

    expect(outcome.violation).toBeUndefined()
    expect(outcome.undecided.map((entry) => entry.rule)).toEqual(['passwordStrength'])
    expect(outcome.undecided[0].reason).not.toBe('')
  })

  it('skips the verdict of an advanced rule on an empty optional field', () => {
    // The same JSON Schema semantics §5's keywords get. An unfilled cost centre
    // is not a malformed one.
    expect(verdict(withRule('oneOf', 'both', { values: ['a'] }), '')).toBeUndefined()
  })
})

/**
 * #737: a rule's parameter reads as the server reads it, on a filled value.
 *
 * **Each row's `server` is the server's verdict**, read from `registry_rule` in
 * `kelir-backend/kelir-schema/src/rad/domain/validation.rs`: an absent `pattern` or
 * `target` is `""` (`.unwrap_or_default()`), a present one is `js_string`'s,
 * which spells `null` as `"null"`, and an absent scope key is `Null`, which no
 * filled value equals. The renderer must give the same verdict.
 *
 * A save since Registry 1.6.0 refuses a missing `pattern`, `target` or `values`,
 * so these are revisions published before it, which are still rendered.
 */
describe('a rule parameter reads as the server reads it (#737)', () => {
  interface Row {
    case: string
    rule: string
    params: Record<string, unknown>
    scope?: Record<string, unknown>
    value: string
    server: 'accepts' | 'refuses'
  }

  const decide = ({ rule, params, scope = {}, value }: Row) =>
    verdict(
      field({ type: 'string' }, { rules: [{ rule, scope: 'both', params, message: 'No.' }] }),
      value,
      scope,
    )

  /** One case per row, named for the server's verdict, which the renderer must give. */
  const pinServerVerdicts = (rows: Row[]) => {
    for (const row of rows) {
      it(`${row.rule} with ${row.case}: the server ${row.server}, and so does the renderer`, () => {
        if (row.server === 'accepts') {
          expect(decide(row)).toBeUndefined()
        } else {
          expect(decide(row)?.rule).toBe(row.rule)
        }
      })
    }
  }

  // AC1, AC2 and AC5. Each `undefined`-keyed scope is the field the old
  // `String(params.target)` read as the target.
  pinServerVerdicts([
    { case: 'no pattern', rule: 'regex', params: {}, value: 'FN-0142', server: 'accepts' },
    {
      case: 'no pattern, and flags',
      rule: 'regex',
      params: { flags: 'i' },
      value: 'FN-0142',
      server: 'accepts',
    },
    {
      case: 'no target, and a field keyed undefined',
      rule: 'matchesField',
      params: {},
      scope: { undefined: 'secret' },
      value: 'secret',
      server: 'refuses',
    },
    {
      case: 'no target, and a field keyed undefined',
      rule: 'notMatchesField',
      params: {},
      scope: { undefined: 'secret' },
      value: 'secret',
      server: 'accepts',
    },
    {
      case: 'no target, and a field keyed ""',
      rule: 'matchesField',
      params: {},
      scope: { '': 'secret' },
      value: 'secret',
      server: 'accepts',
    },
    {
      case: 'no target, and a field keyed ""',
      rule: 'notMatchesField',
      params: {},
      scope: { '': 'secret' },
      value: 'secret',
      server: 'refuses',
    },
    // Already aligned before #737: a missing list is an empty one on both sides.
    { case: 'no values', rule: 'oneOf', params: {}, value: 'a', server: 'refuses' },
    { case: 'no values', rule: 'notOneOf', params: {}, value: 'a', server: 'accepts' },
  ])

  // AC3: `null` is present, so it stays `"null"`, which is `js_string(Null)`.
  // Reading it as `""` would split the two sides on it.
  pinServerVerdicts([
    {
      case: 'a null pattern, on a value holding "null"',
      rule: 'regex',
      params: { pattern: null },
      value: 'nullable',
      server: 'accepts',
    },
    {
      case: 'a null pattern, on a value without it',
      rule: 'regex',
      params: { pattern: null },
      value: 'FN-0142',
      server: 'refuses',
    },
    {
      case: 'a null target, and a field keyed null',
      rule: 'matchesField',
      params: { target: null },
      scope: { null: 'secret' },
      value: 'secret',
      server: 'accepts',
    },
    {
      case: 'a null target, and a field keyed null',
      rule: 'notMatchesField',
      params: { target: null },
      scope: { null: 'secret' },
      value: 'secret',
      server: 'refuses',
    },
  ])

  // AC4: `flags` is read as before. `null` is `""` here and `"null"` on the
  // server, which honours only `i`, `m` and `s`, so neither side applies a flag.
  pinServerVerdicts([
    {
      case: 'null flags, on a match',
      rule: 'regex',
      params: { pattern: '^a', flags: null },
      value: 'abc',
      server: 'accepts',
    },
    {
      case: 'null flags, on a match only i would give',
      rule: 'regex',
      params: { pattern: '^a', flags: null },
      value: 'ABC',
      server: 'refuses',
    },
  ])
})

/**
 * The predicates beside #737's parameter reads, each against the server's
 * verdict (`validation.rs`: `registry_rule`, `param_values`, `scope_target`,
 * `check_validation`, `matches_format`, `compile_pattern`).
 *
 * Each case here is a mutation of `validation.ts` that no other case in this
 * folder failed on, in the row 24 `test-engineer` campaign, and each verdict
 * asserted is the server's, read from the Rust rather than run. The next
 * block is the same campaign's, over §5's keywords.
 */
describe('the reads beside a rule parameter, against the server (#737)', () => {
  const rule = (name: string, params: Record<string, unknown>): JfssAdvancedRule => ({
    rule: name,
    scope: 'both',
    params,
    message: 'No.',
  })

  const withRules = (rules: JfssAdvancedRule[]) => field({ type: 'string' }, { rules })

  it('decides an empty value as the server does: regex accepts it without matching', () => {
    // `registry_rule`'s `regex` returns `true` for `is_empty` before reading
    // the pattern. `validateField` discards an empty field's verdicts anyway,
    // so the rule itself is asked.
    const upper = rule('regex', { pattern: '^[A-Z]+$' })

    expect(applyRule(upper, { value: '', scope: {} })).toBeUndefined()
    expect(applyRule(upper, { value: null, scope: {} })).toBeUndefined()
    expect(applyRule(upper, { value: undefined, scope: {} })).toBeUndefined()
  })

  it('reports the first failing rule, as the server does', () => {
    // `validate_field` keeps the first violation (`advanced.is_none()`).
    const two = withRules([
      { ...rule('oneOf', { values: ['a'] }), message: 'First.' },
      { ...rule('notOneOf', { values: ['z'] }), message: 'Second.' },
    ])

    expect(verdict(two, 'z')).toEqual({ rule: 'oneOf', message: 'First.' })
  })

  it('reads values that are not a list as no values, as param_values does', () => {
    // `as_array` is `None` for a string, so the list is empty on the server. A
    // string's own `.includes` would find a substring in it instead.
    expect(verdict(withRules([rule('oneOf', { values: 'abc' })]), 'a')?.rule).toBe('oneOf')
    expect(verdict(withRules([rule('notOneOf', { values: 'admin' })]), 'adm')).toBeUndefined()
  })

  it('compares oneOf, notOneOf and the field rules strictly, as Value equality does', () => {
    // `"1"` and `1` are a JSON string and a JSON number, which `==` on
    // `serde_json::Value` tells apart.
    expect(verdict(withRules([rule('oneOf', { values: [1] })]), '1')?.rule).toBe('oneOf')
    expect(verdict(withRules([rule('notOneOf', { values: [1] })]), '1')).toBeUndefined()
    expect(
      verdict(withRules([rule('matchesField', { target: 'count' })]), '1', { count: 1 })?.rule,
    ).toBe('matchesField')
    expect(
      verdict(withRules([rule('notMatchesField', { target: 'count' })]), '1', { count: 1 }),
    ).toBeUndefined()
  })

  it('passes no u flag unless the rule asks for one, on both pattern paths', () => {
    // `\-` is an identity escape the browser refuses under `u`, and the
    // server's crate compiles. Without `u` both sides accept the value.
    const dashed = '^[A-Z]{2}\\-[0-9]{4}$'

    expect(verdict(withRules([rule('regex', { pattern: dashed })]), 'FN-0142')).toBeUndefined()
    expect(verdict(field({ type: 'string', pattern: dashed }), 'FN-0142')).toBeUndefined()
  })

  it('runs the pattern keyword with no flags, as check_validation does', () => {
    // `matches_pattern(pattern, "", text)`: `^` and `$` anchor the whole value,
    // and `.` does not match a line break.
    expect(verdict(field({ type: 'string', pattern: '^B$' }), 'A\nB')?.rule).toBe('pattern')
    expect(verdict(field({ type: 'string', pattern: '^A.B$' }), 'A\nB')?.rule).toBe('pattern')
  })
})

describe('the length, range and format keywords at their edges, against the server', () => {
  it('accepts a length exactly at minLength and maxLength', () => {
    expect(verdict(field({ type: 'string', minLength: 3 }), 'abc')).toBeUndefined()
    expect(verdict(field({ type: 'string', maxLength: 3 }), 'abc')).toBeUndefined()
  })

  it('counts length in UTF-16 code units, as check_validation does', () => {
    // `encode_utf16().count()`: one emoji is two units on both sides.
    expect(verdict(field({ type: 'string', maxLength: 1 }), '😀')?.rule).toBe('maxLength')
    expect(verdict(field({ type: 'string', minLength: 2 }), '😀')).toBeUndefined()
  })

  it('accepts a number exactly at minimum and maximum', () => {
    expect(verdict(field({ type: 'number', minimum: 1 }), 1)).toBeUndefined()
    expect(verdict(field({ type: 'number', maximum: 10 }), 10)).toBeUndefined()
  })

  it('reads the date, time and date-time spellings the server reads', () => {
    const accepts: [JfssValidation['format'], string][] = [
      ['date-time', '2026-08-26 09:30:00'],
      ['time', '09:30:15'],
      ['uuid', '3F2504E0-4F89-41D3-9A0C-0305E82C3301'],
    ]
    const refuses: [JfssValidation['format'], string][] = [
      ['time', '24:00'],
      ['date-time', '2026-08-26Tnoon'],
      // A date-time is not a date, though it round-trips through `toISOString`.
      ['date', '2026-08-26T00:00:00.000Z'],
    ]

    for (const [format, value] of accepts) {
      expect(
        verdict(field({ type: 'string', format }), value),
        `${format} ${value}`,
      ).toBeUndefined()
    }

    for (const [format, value] of refuses) {
      expect(verdict(field({ type: 'string', format }), value)?.rule, `${format} ${value}`).toBe(
        'format',
      )
    }
  })
})

/**
 * #496: a pattern the browser gives up on is left to the server, and a rule is
 * not matched once a keyword has already failed. #624: unless the rule is
 * scoped to `client`, when nothing decides it.
 *
 * **The give-up is simulated rather than provoked.** Only a throw is caught,
 * and jsdom runs on V8, which does not throw on the pattern Firefox throws on.
 * So `RegExp.prototype.test` throws for one pattern and runs for every other;
 * `e2e/tests/a-pattern-the-browser-gives-up-on.spec.ts` is where Firefox
 * throws for real, on the same pattern and a value 10,001 characters long.
 */
describe('a pattern the browser gives up on (#496)', () => {
  const slow = '[a-z]*[a-z]*$'
  const original = RegExp.prototype.test

  /** Calls to `.test()` for the slow pattern, whatever they then did. */
  let slowMatches = 0

  beforeEach(() => {
    slowMatches = 0
    vi.spyOn(RegExp.prototype, 'test').mockImplementation(function (this: RegExp, input) {
      if (this.source === slow) {
        slowMatches += 1
        throw new Error('too much recursion')
      }

      return original.call(this, input)
    })
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  const withRegex = (pattern: string, validation: Partial<JfssValidation> = {}) =>
    field(
      { type: 'string', ...validation },
      { rules: [{ rule: 'regex', scope: 'both', params: { pattern }, message: 'No.' }] },
    )

  it('leaves a regex rule whose match throws undecided, and names it', () => {
    const outcome = validateField(withRegex(slow), `${'a'.repeat(28)}!`, {})

    expect(slowMatches).toBe(1)
    expect(outcome.violation).toBeUndefined()
    expect(outcome.undecided).toEqual([
      { rule: 'regex', scope: 'both', reason: expect.stringContaining('gave up') },
    ])
  })

  /**
   * #624: who decides the rule after a give-up is the definition's `scope`.
   *
   * The server skips a rule scoped to `client` (`validation.rs`,
   * `a_rule_the_definition_scopes_to_the_client_does_not_run_here`), so a
   * give-up there is decided by nobody, and saying *the server decides it*
   * would be false.
   */
  const regexRule = (scope: JfssScope): JfssAdvancedRule => ({
    rule: 'regex',
    scope,
    params: { pattern: slow },
    message: 'No.',
  })

  const gaveUp = { value: `${'a'.repeat(28)}!`, scope: {} }

  it('says nothing decides a client-scoped regex rule whose match throws (#624)', () => {
    const outcome = applyRule(regexRule('client'), gaveUp) as UndecidedRule

    expect(slowMatches).toBe(1)
    expect(outcome.scope).toBe('client')
    expect(outcome.reason).toContain('gave up')
    expect(outcome.reason).toContain('nothing decides it')
    expect(outcome.reason).not.toContain('the server decides')

    // Not a violation either: no later verdict could accept a refused value.
    const component = field({ type: 'string' }, { rules: [regexRule('client')] })
    const fieldOutcome = validateField(component, gaveUp.value, {})

    expect(fieldOutcome.violation).toBeUndefined()
    expect(fieldOutcome.undecided.map((entry) => entry.scope)).toEqual(['client'])
  })

  it('still says the server decides a both-scoped regex rule whose match throws (#624)', () => {
    const outcome = applyRule(regexRule('both'), gaveUp) as UndecidedRule

    expect(outcome.scope).toBe('both')
    expect(outcome.reason).toContain('the server decides it')
    expect(outcome.reason).not.toContain('nothing decides it')
  })

  it('never matches a server-scoped regex rule at all (#624)', () => {
    expect(applyRule(regexRule('server'), gaveUp)).toBeUndefined()
    expect(slowMatches).toBe(0)
  })

  it('still says the server decides a pattern keyword whose match throws (#624)', () => {
    // §5's keyword has no `scope`, and the server always runs it, so only a
    // `regex` rule's own scope can leave a give-up to nobody.
    const outcome = validateField(field({ type: 'string', pattern: slow }), gaveUp.value, {})

    expect(outcome.undecided).toEqual([
      { rule: 'pattern', scope: 'both', reason: expect.stringContaining('the server decides it') },
    ])
    expect(outcome.undecided[0].reason).not.toContain('nothing decides it')
  })

  it('leaves a pattern keyword whose match throws undecided, and checks the keywords after it', () => {
    const outcome = validateField(field({ type: 'string', pattern: slow }), 'aaaa!', {})

    expect(outcome.violation).toBeUndefined()
    expect(outcome.undecided.map((entry) => entry.rule)).toEqual(['pattern'])

    // It has not failed, so `format` after it still decides.
    const email = field({ type: 'string', pattern: slow, format: 'email' })

    expect(verdict(email, 'not an address')?.rule).toBe('format')
  })

  it('still refuses a pattern that does not compile, on both paths', () => {
    // ADR-0016: a check that could not be applied has not been met. Only a
    // throw from `.test()` is a give-up; a throw from `new RegExp` is this.
    expect(verdict(withRegex('(['), 'anything')?.rule).toBe('regex')
    expect(verdict(field({ type: 'string', pattern: '([' }), 'anything')?.rule).toBe('pattern')

    // A flag the engine does not know fails to compile in the same place.
    const badFlag = field(
      { type: 'string' },
      { rules: [{ rule: 'regex', scope: 'both', params: { pattern: 'a', flags: 'Q' } }] },
    )

    expect(verdict(badFlag, 'a')?.rule).toBe('regex')
  })

  it('does not match a regex rule once maxLength has failed', () => {
    const outcome = validateField(withRegex(slow, { maxLength: 10 }), 'a'.repeat(100), {})

    expect(slowMatches).toBe(0)
    expect(outcome.violation?.rule).toBe('maxLength')
    expect(outcome.undecided).toEqual([])
  })

  it('keeps the verdict the keyword gave, whatever the rule would have said', () => {
    // The pattern would pass, and would fail: the keyword decides both.
    const digits = withRegex('^[0-9]+$', { maxLength: 3 })

    expect(verdict(digits, '12345')?.rule).toBe('maxLength')
    expect(verdict(digits, 'abcde')?.rule).toBe('maxLength')
    expect(verdict(digits, 'abc')?.rule).toBe('regex')
    expect(verdict(digits, '123')).toBeUndefined()

    // `minLength`, `type` and `required` outrank the rule the same way.
    expect(verdict(withRegex('^[0-9]+$', { minLength: 4 }), 'ab')?.rule).toBe('minLength')
    expect(verdict(withRegex('^[0-9]+$'), 42)?.rule).toBe('type')
    expect(verdict(withRegex('^[0-9]+$', { required: true }), '')?.rule).toBe('required')

    // And so does a failed `pattern` keyword, over a rule that would also fail.
    const both = withRegex('^[0-9]+$', { pattern: '^[a-z]+$' })

    expect(verdict(both, 'ABC')?.rule).toBe('pattern')
  })

  it('still names a rule this side never decides, and still raises on one nobody defines', () => {
    const named = field(
      { type: 'string', maxLength: 1 },
      {
        rules: [
          { rule: 'passwordStrength', scope: 'client', params: { minScore: 3 }, message: 'No.' },
        ],
      },
    )

    expect(validateField(named, 'too long', {}).undecided.map((entry) => entry.rule)).toEqual([
      'passwordStrength',
    ])

    const mistyped = field(
      { type: 'string', maxLength: 1 },
      { rules: [{ rule: 'regexp', scope: 'both', params: { pattern: 'a' }, message: 'No.' }] },
    )

    expect(() => validateField(mistyped, 'too long', {})).toThrow(UnknownValidationRuleError)
  })
})

describe('a rule name nobody defines', () => {
  /**
   * #163 AC3, and the one assertion in this file that is about a defect in the
   * *definition* rather than in what somebody typed.
   *
   * The operator-parity spike found the previously-named crate returning
   * unknown operators instead of rejecting them; the reference implementation
   * has the same shape one layer up, where an unknown server rule returns
   * `true` and is commented as failing open. A rule that fails open is a rule
   * that is not there, reported as a rule that passed.
   */
  const mistyped = field(
    { type: 'string' },
    {
      rules: [
        { rule: 'matchesFeild', scope: 'both', params: { target: 'password' }, message: 'No.' },
      ],
    },
  )

  it('raises rather than skipping the branch', () => {
    expect(() => validateField(mistyped, 'x', { password: 'x' })).toThrow(
      UnknownValidationRuleError,
    )
  })

  it('names the rule, so the person fixing the definition knows which', () => {
    expect(() => validateField(mistyped, 'x', {})).toThrow(/matchesFeild/)
  })

  it('raises even when the field is empty and nothing else would have run', () => {
    // Otherwise a defect in the definition hides behind whatever the user has
    // not typed yet, and appears the day somebody fills that box in.
    expect(() => validateField(mistyped, '', {})).toThrow(UnknownValidationRuleError)
  })
})

describe('the catalogue itself', () => {
  it('carries every rule the registry defines and nothing else', () => {
    // Listed rather than discovered, because the registry is prose: there is no
    // machine-readable form of it to walk. What this catches is the catalogue
    // drifting from the document — a rule added to one and not the other.
    expect(Object.keys(VALIDATION_RULES).sort()).toEqual(
      [
        'async',
        'authorized',
        'exists',
        'matchesField',
        'notMatchesField',
        'notOneOf',
        'oneOf',
        'passwordStrength',
        'regex',
        'unique',
      ].sort(),
    )
  })

  it('gives every entry either a decision or a stated reason, never neither and never both', () => {
    for (const [name, entry] of Object.entries(VALIDATION_RULES)) {
      const decides = entry.decide !== undefined

      expect(decides || Boolean(entry.undecidable), `"${name}" does neither`).toBe(true)
      expect(decides && Boolean(entry.undecidable), `"${name}" does both`).toBe(false)
    }
  })

  it('decides exactly the §3.1 rules, which are the ones scoped both', () => {
    const decided = Object.entries(VALIDATION_RULES)
      .filter(([, entry]) => entry.decide !== undefined)
      .map(([name]) => name)

    expect(decided.sort()).toEqual(
      ['matchesField', 'notMatchesField', 'notOneOf', 'oneOf', 'regex'].sort(),
    )
  })
})
