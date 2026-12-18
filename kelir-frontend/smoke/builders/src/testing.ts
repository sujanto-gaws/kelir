/**
 * `@kelir/builders/testing`, type-checked by package name and **loaded by
 * `run.mjs` from a working directory outside Kelir's checkout**, as a spec
 * runner would. Not imported by `main.ts` and so not built: its meta-schema
 * helpers read files with `node:fs`, and are for a consumer's specs.
 */
import { jfssViolations, jwssViolations, press, tab, type } from '@kelir/builders/testing'

export const testing = { jfssViolations, jwssViolations, press, tab, type }
