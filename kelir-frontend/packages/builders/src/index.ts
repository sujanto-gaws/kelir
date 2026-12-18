/**
 * `@kelir/builders`: the host seam and the pointer helpers (ADR-0056 §2).
 *
 * Nothing here reaches the JSON Logic engine, the workflow graph or the drag
 * library, so an application may import it on its first-load path. The
 * builders, the renderer and the primitives each have their own subpath.
 */
export { BUILDERS_HOST, provideBuildersHost, useBuildersHost, type BuildersHost } from './host/host'
export {
  createPointerFocus,
  providePointerFocus,
  revealHidden,
  useFocusRegistration,
  type FocusEntry,
  type PointerFocus,
  type PointerFocusOptions,
} from './host/focus'
export {
  detailPathToPointer,
  escapeToken,
  formatPointer,
  parentPointer,
  parsePointer,
  unescapeToken,
} from './host/pointer'
