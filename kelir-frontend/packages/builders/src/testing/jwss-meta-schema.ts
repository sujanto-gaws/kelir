import { metaSchemaValidator, type MetaSchemaOptions } from './metaSchema'

/**
 * Test support — never imported by application code.
 *
 * Checks a document against `docs/schema/jwss-meta-v1.0.0.json`, the normative
 * JWSS meta-schema (JWSS §1.3), **read from the file itself** so a test cannot
 * drift from it. It is how #426 AC2 — *what the editor writes validates against
 * the meta-schema* — is asserted in this suite.
 *
 * **It is not a validator in the browser**, which AC3 rules out: nothing in
 * `src/` outside tests imports it, and the editor shows the server's verdict.
 *
 * **Ajv 6 is an optional peer of this package**, which kelir-frontend lists
 * in its devDependencies at the version ESLint already brought, and Ajv 6
 * evaluates every keyword this meta-schema uses (`$ref` by JSON pointer into
 * `$defs`, `if`/`then`/`else`, `const`, `oneOf`, `pattern`, `exclusiveMinimum`).
 * Only the `$schema` line is dropped, because Ajv 6 does not know the 2020-12
 * dialect's URI and nothing below depends on the dialect. The schema is read on
 * the first call, not on import (`metaSchema.ts`).
 */
/** The meta-schema's complaints about a document, as `instancePath message`; empty when it conforms. */
export function jwssViolations(document: unknown, options?: MetaSchemaOptions): string[] {
  const validate = metaSchemaValidator('jwss-meta-v1.0.0.json', options)

  if (validate(document)) {
    return []
  }

  return (validate.errors ?? []).map((error) => `${error.dataPath} ${error.message}`)
}
