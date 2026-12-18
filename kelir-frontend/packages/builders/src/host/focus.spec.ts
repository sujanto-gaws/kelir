import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'
import { defineComponent, h, nextTick, ref } from 'vue'

import { createPointerFocus, revealHidden, useFocusRegistration } from './focus'

/**
 * Focus by JSON Pointer, apart from any builder (ADR-0056 §2).
 *
 * Seen red, 2026-12-18: walking no further than the pointer itself reddens
 * *falls back to the nearest registered ancestor*; `revealHidden` without its
 * `aria-expanded` check reddens *leaves an open disclosure alone*.
 */

afterEach(() => {
  document.body.innerHTML = ''
})

function input(id: string): HTMLInputElement {
  const element = document.createElement('input')

  element.id = id
  document.body.append(element)

  return element
}

describe('createPointerFocus', () => {
  it('focuses the element registered at the pointer', () => {
    const focus = createPointerFocus()
    const amount = input('amount')

    focus.register('/amount', { element: () => amount })

    expect(focus.focusPointer('/amount')).toBe(true)
    expect(document.activeElement).toBe(amount)
  })

  it('falls back to the nearest registered ancestor', () => {
    const focus = createPointerFocus()
    const grid = document.createElement('fieldset')
    const first = document.createElement('input')

    grid.append(first)
    document.body.append(grid)
    focus.register('/line_items', { element: () => grid })

    expect(focus.focusPointer('/line_items/7/product_sku')).toBe(true)
    expect(document.activeElement).toBe(first)
  })

  it('returns false when nothing at or above the pointer is registered', () => {
    const focus = createPointerFocus()

    focus.register('/amount', { element: () => input('amount') })

    expect(focus.focusPointer('/line_items/0')).toBe(false)
  })

  it('forgets an entry once it is unregistered', () => {
    const focus = createPointerFocus()
    const unregister = focus.register('/amount', { element: () => input('amount') })

    unregister()

    expect(focus.focusPointer('/amount')).toBe(false)
  })

  it('follows `parentOf` where the drawing parent is not the pointer’s parent', () => {
    const focus = createPointerFocus({
      parentOf: (pointer) => (pointer === '/transitions/0' ? '/states/1' : undefined),
    })
    const card = input('card')

    focus.register('/states/1', { element: () => card })

    expect(focus.focusPointer('/transitions/0/condition')).toBe(true)
    expect(document.activeElement).toBe(card)
  })

  it('expands an ancestor that holds the target undrawn, then focuses the target', async () => {
    const focus = createPointerFocus()
    const open = ref(false)

    const Card = defineComponent({
      setup() {
        const card = ref<HTMLElement | null>(null)
        const code = ref<HTMLElement | null>(null)

        // The row: drawn only once its state opens, and registered while drawn.
        useFocusRegistration(
          () => (open.value ? '/states/0/code' : null),
          { element: () => code.value },
          focus,
        )

        useFocusRegistration(
          () => '/states/0',
          {
            element: () => card.value,
            expand: () => {
              const changed = !open.value

              open.value = true

              return changed
            },
          },
          focus,
        )

        return () =>
          h('section', { ref: card }, [
            h('button', { id: 'toggle' }, 'State'),
            open.value ? h('input', { id: 'code', ref: code }) : null,
          ])
      },
    })

    const wrapper = mount(Card, { attachTo: document.body })

    expect(focus.focusPointer('/states/0/code')).toBe(true)
    expect(open.value).toBe(true)

    await nextTick()

    expect(document.activeElement?.id).toBe('code')

    wrapper.unmount()
  })
})

describe('revealHidden', () => {
  it('selects the tab whose panel hides the element', () => {
    document.body.innerHTML = `
      <button role="tab" aria-controls="panel-1" id="tab-1">Second</button>
      <div id="panel-1" role="tabpanel" hidden><input id="inside" /></div>`

    let clicked = false

    document.getElementById('tab-1')!.addEventListener('click', () => (clicked = true))

    expect(revealHidden(document.getElementById('inside')!)).toBe(true)
    expect(clicked).toBe(true)
  })

  it('presses the collapsed disclosure that owns a hidden body', () => {
    document.body.innerHTML = `
      <button aria-expanded="false" aria-controls="body" id="toggle">Open</button>
      <div id="body" hidden><input id="inside" /></div>`

    let clicked = false

    document.getElementById('toggle')!.addEventListener('click', () => (clicked = true))

    expect(revealHidden(document.getElementById('inside')!)).toBe(true)
    expect(clicked).toBe(true)
  })

  it('leaves an open disclosure alone, and reports nothing opened', () => {
    document.body.innerHTML = `
      <button aria-expanded="true" aria-controls="body" id="toggle">Close</button>
      <div id="body" hidden><input id="inside" /></div>`

    expect(revealHidden(document.getElementById('inside')!)).toBe(false)
  })
})
