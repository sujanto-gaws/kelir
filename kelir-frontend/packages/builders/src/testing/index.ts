/**
 * `@kelir/builders/testing`: helpers for specs, never for application code
 * (`boundaries.spec.ts` refuses an application import of this subpath). The
 * meta-schema helpers read their schema on first call, from `{ schemaDir }` or
 * `../docs/schema` beside the working directory, which is `kelir-frontend` in
 * Kelir's vitest run. They need `ajv`, an optional peer, **and so does any
 * import of this subpath**: the barrel loads it at module top level (#1198).
 */
export * from './jfss-meta-schema'
export * from './jwss-meta-schema'
export * from './keyboard'
export type { MetaSchemaOptions } from './metaSchema'
