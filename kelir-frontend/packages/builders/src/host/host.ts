import { inject, provide, type InjectionKey } from 'vue'

import type { Page } from '../types/api'
import type { LookupOption, LookupQuery } from '../types/rad'

/**
 * What the application lends the builders and the renderer (ADR-0056 §2).
 *
 * **The package imports no API client, store or router.** A component that
 * needs the application reads this object instead, and each host supplies its
 * own: Kelir passes `api/rad.ts`'s functions, Kelir Studio its sample options,
 * a spec a stub. A member is added when a moved component first needs one.
 */
export interface BuildersHost {
  /** A lookup field's choices, paged and searched by the server (FR-RAD-007). */
  listLookupOptions(source: string, query: LookupQuery): Promise<Page<LookupOption>>
}

export const BUILDERS_HOST: InjectionKey<BuildersHost> = Symbol('kelir-builders-host')

/**
 * Provides the host to everything rendered below the caller: once at the
 * application, or per page. Provide/inject rather than a prop or a module-level
 * setting, for the reason **D-23** gave the lookup bindings: the field that
 * reads it sits several levels down, and two hosts can share a page.
 */
export function provideBuildersHost(host: BuildersHost): void {
  provide(BUILDERS_HOST, host)
}

/** The host, or `undefined` when nothing above provided one. */
export function useBuildersHost(): BuildersHost | undefined {
  return inject(BUILDERS_HOST, undefined)
}
