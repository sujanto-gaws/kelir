import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'

import Ajv from 'ajv'

/** Where a meta-schema helper reads its schema from. */
export interface MetaSchemaOptions {
  /**
   * The directory holding `jfss-meta-*.json` and `jwss-meta-*.json`. Defaults
   * to `../docs/schema` from the working directory, which is where it is when
   * the suite runs in Kelir's `kelir-frontend`.
   */
  schemaDir?: string
}

type Validate = ReturnType<InstanceType<typeof Ajv>['compile']>

const LHCS_FILE = 'lhcs-meta-v1.0.0.json'
const LHCS_ID = 'https://kelir.dev/schemas/lhcs-meta-v1.0.0.json'

/** A meta-schema file, parsed, without the `$schema` line Ajv 6 does not know. */
function readSchema(path: string): Record<string, unknown> {
  if (!existsSync(path)) {
    throw new Error(
      `Cannot read the meta-schema at ${path}: no such file. ` +
        'Pass { schemaDir } naming the directory that holds it.',
    )
  }

  const schema = JSON.parse(readFileSync(path, 'utf8')) as Record<string, unknown>

  // Ajv 6 does not know the 2020-12 dialect's URI, and nothing depends on it.
  delete schema.$schema

  return schema
}

const compiled = new Map<string, Validate>()

/**
 * The compiled validator for one meta-schema file, read **on first use**, not
 * on import: `@kelir/builders/testing` is imported by suites outside Kelir's
 * checkout, where `docs/schema/` is not, and importing `press` must not fail
 * there (#1142). Cached per path. A file that cannot be read fails with the
 * path that was tried.
 */
export function metaSchemaValidator(file: string, options: MetaSchemaOptions = {}): Validate {
  const path = resolve(options.schemaDir ?? resolve(process.cwd(), '../docs/schema'), file)
  const cached = compiled.get(path)

  if (cached) {
    return cached
  }

  const schema = readSchema(path)
  const ajv = new Ajv({ allErrors: true })

  // JWSS's hook entries `$ref` LHCS's `hookRegistrationEntry` by URI (#1167),
  // so LHCS's meta-schema, beside it in the same directory, is registered
  // under its `$id` first.
  if (JSON.stringify(schema).includes(LHCS_ID)) {
    ajv.addSchema(readSchema(resolve(path, '..', LHCS_FILE)))
  }

  const validate = ajv.compile(schema)

  compiled.set(path, validate)

  return validate
}
