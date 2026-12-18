import type { BuildersHost } from '@kelir/builders'

import { listLookupOptions } from './rad'

/**
 * What Kelir lends `@kelir/builders` (ADR-0056 §2): a lookup field's options
 * come from `/rad/lookups`, which pages, searches and checks the permission
 * each master-data source requires (FR-RAD-007, **D-12**).
 *
 * Each member calls through rather than holding the function, so a spec that
 * mocks `@/api/rad` without it still mounts a page that provides this.
 */
export const kelirBuildersHost: BuildersHost = {
  listLookupOptions: (source, query) => listLookupOptions(source, query),
}
