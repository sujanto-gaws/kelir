import { inject, nextTick, onBeforeUnmount, provide, watch, type InjectionKey } from 'vue'

import { parentPointer } from './pointer'

/**
 * Focus by JSON Pointer (ADR-0056 §2).
 *
 * Every rendered data field, form canvas node, workflow state card and
 * transition row registers the pointer it draws. `focusPointer` then focuses
 * the element at a pointer or, when none is registered there, its nearest
 * registered ancestor, opening what hides it first — an inactive tab, a closed
 * state — and says whether it focused anything. A caller lists a detail whose
 * pointer returns `false` as unplaced (coding standard §3.4).
 */
export interface FocusEntry {
  /** The element drawn for the pointer; its first focusable control takes focus. */
  element(): HTMLElement | null | undefined
  /**
   * Draws what this entry holds but has not drawn yet, as a closed state's
   * transitions. `true` when it changed something, so the pointer is looked up
   * again once Vue has rendered.
   */
  expand?(): boolean
}

export interface PointerFocus {
  /** Registers an entry; the returned function removes it. */
  register(pointer: string, entry: FocusEntry): () => void
  /**
   * Focuses the element at `pointer`, or its nearest registered ancestor.
   * `false` when neither is registered. When something had to be opened
   * first, focus lands after Vue's next render.
   */
  focusPointer(pointer: string): boolean
}

export interface PointerFocusOptions {
  /**
   * The pointer whose entry draws this one, when it is not the RFC 6901 parent:
   * a workflow transition is drawn inside the card of the state it leaves.
   * Return `undefined` to use the parent.
   */
  parentOf?(pointer: string): string | null | undefined
}

const FOCUSABLE =
  'input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), [tabindex]:not([tabindex="-1"])'

/** The element itself when it takes focus, as one with a `tabindex` does; else its first control. */
function focusable(element: HTMLElement): HTMLElement {
  return element.matches(FOCUSABLE) || element.hasAttribute('tabindex')
    ? element
    : (element.querySelector<HTMLElement>(FOCUSABLE) ?? element)
}

/**
 * Opens every `hidden` ancestor of an element that a control owns: a tab
 * panel by selecting its tab, a disclosure by pressing its collapsed button.
 * Both are found by `aria-controls`, which is how the tabs and the state cards
 * already name what they open. `true` when anything was opened.
 */
export function revealHidden(element: HTMLElement): boolean {
  let opened = false
  let hidden = element.closest<HTMLElement>('[hidden]')

  while (hidden) {
    const id = hidden.id
    const control = id
      ? Array.from(element.ownerDocument.querySelectorAll<HTMLElement>('[aria-controls]')).find(
          (candidate) => candidate.getAttribute('aria-controls')?.split(/\s+/).includes(id),
        )
      : undefined

    if (
      control &&
      (control.getAttribute('role') === 'tab' || control.getAttribute('aria-expanded') === 'false')
    ) {
      control.click()
      opened = true
    }

    hidden = hidden.parentElement?.closest<HTMLElement>('[hidden]') ?? null
  }

  return opened
}

export function createPointerFocus(options: PointerFocusOptions = {}): PointerFocus {
  const entries = new Map<string, FocusEntry[]>()

  function register(pointer: string, entry: FocusEntry): () => void {
    const list = entries.get(pointer) ?? []

    list.push(entry)
    entries.set(pointer, list)

    return () => {
      const current = entries.get(pointer) ?? []
      const remaining = current.filter((candidate) => candidate !== entry)

      if (remaining.length > 0) {
        entries.set(pointer, remaining)
      } else {
        entries.delete(pointer)
      }
    }
  }

  /** The first entry at `pointer` whose element is drawn. */
  function drawn(pointer: string): HTMLElement | null {
    for (const entry of entries.get(pointer) ?? []) {
      const element = entry.element()

      if (element) {
        return element
      }
    }

    return null
  }

  function up(pointer: string): string | null {
    return options.parentOf?.(pointer) ?? parentPointer(pointer)
  }

  /** The registered pointer nearest `pointer`, itself included. */
  function nearest(pointer: string): string | null {
    for (let at: string | null = pointer; at !== null; at = up(at)) {
      if (drawn(at)) {
        return at
      }
    }

    return null
  }

  function focusElement(element: HTMLElement): void {
    focusable(element).focus()
  }

  function focusAt(at: string): boolean {
    const element = drawn(at)

    if (!element) {
      return false
    }

    if (revealHidden(element)) {
      void nextTick(() => focusElement(drawn(at) ?? element))
    } else {
      focusElement(element)
    }

    return true
  }

  function focusPointer(pointer: string): boolean {
    // RFC 6901 §3: a pointer is empty or starts with `/`. Anything else
    // addresses nothing, which is `false`, never a throw from a builder's walk.
    if (pointer !== '' && !pointer.startsWith('/')) {
      return false
    }

    const at = nearest(pointer)

    if (at === null) {
      return false
    }

    if (at !== pointer && (entries.get(at) ?? []).some((entry) => entry.expand?.() === true)) {
      // What the pointer names is drawn only once its ancestor opens. Opening
      // that is synchronous, the drawing is not: look again after the render.
      const element = drawn(at)

      if (element) {
        revealHidden(element)
      }

      void nextTick(() => {
        const after = nearest(pointer) ?? at

        focusAt(after)
      })

      return true
    }

    return focusAt(at)
  }

  return { register, focusPointer }
}

const POINTER_FOCUS: InjectionKey<PointerFocus> = Symbol('kelir-pointer-focus')

/** Provides a registry to every field, node or row rendered below the caller. */
export function providePointerFocus(focus: PointerFocus): void {
  provide(POINTER_FOCUS, focus)
}

/**
 * Registers what a component draws at a pointer, for as long as it is mounted,
 * following the pointer as it changes (a row moved, a field in a new row).
 * Without a registry above it, it registers nowhere and costs nothing.
 */
export function useFocusRegistration(
  pointer: () => string | null,
  entry: FocusEntry,
  focus: PointerFocus | undefined = inject(POINTER_FOCUS, undefined),
): void {
  if (!focus) {
    return
  }

  let unregister: (() => void) | undefined

  watch(
    pointer,
    (next) => {
      unregister?.()
      unregister = next === null ? undefined : focus.register(next, entry)
    },
    { immediate: true },
  )

  onBeforeUnmount(() => unregister?.())
}
