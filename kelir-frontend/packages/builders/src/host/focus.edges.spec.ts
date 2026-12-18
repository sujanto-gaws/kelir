// Each case mounts its own throwaway host component.
/* eslint-disable vue/one-component-per-file */
import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, nextTick, ref } from 'vue'

import { createPointerFocus, useFocusRegistration } from './focus'
import { detailPathToPointer } from './pointer'

/**
 * Focus by JSON Pointer at the edges RFC 6901 allows and a datagrid reaches
 * (ADR-0056 §2; #1142, the studio's third request). `focus.spec.ts` proves the
 * walk; these prove the addresses it walks over: the whole document, escaped
 * tokens, and a row the grid no longer draws.
 *
 * Two cases jsdom would pass for the wrong reason without help. jsdom focuses
 * an element inside a `hidden` panel, which a browser refuses, so the tab case
 * stubs `focus` to refuse it as a browser does. And a field whose row moves
 * must leave its old pointer, or a detail about the old row lands on it.
 *
 * Seen red, 2026-12-18 (test-engineer, K4): focusing at once after
 * `revealHidden`, without `nextTick`, reddens *focuses a field in a hidden tab
 * only once the tab has rendered open*; `useFocusRegistration` without its
 * `unregister?.()` on a new pointer reddens *leaves its old pointer when the
 * row it draws moves*.
 */

afterEach(() => {
  vi.restoreAllMocks()
  document.body.innerHTML = ''
})

function input(id: string): HTMLInputElement {
  const element = document.createElement('input')

  element.id = id
  document.body.append(element)

  return element
}

describe('focusPointer at the edges of a pointer', () => {
  it('treats the empty pointer as the whole document, focused only when registered', () => {
    const focus = createPointerFocus()

    expect(focus.focusPointer('')).toBe(false)

    const form = input('form')

    focus.register('', { element: () => form })

    expect(focus.focusPointer('')).toBe(true)
    expect(document.activeElement).toBe(form)
  })

  it('matches a pointer whose tokens hold `~1` and `~0`, and walks up from it', () => {
    const focus = createPointerFocus()
    const field = input('escaped')

    focus.register(detailPathToPointer('settings.a/b~c')!, { element: () => field })

    expect(focus.focusPointer('/settings/a~1b~0c/maxLength')).toBe(true)
    expect(document.activeElement).toBe(field)
  })

  it('falls back to the datagrid for a row it no longer draws, and for the row itself', () => {
    const focus = createPointerFocus()
    const grid = input('grid')
    const cell = input('cell')

    focus.register(detailPathToPointer('line_items')!, { element: () => grid })
    focus.register(detailPathToPointer('line_items.2.product_sku')!, { element: () => cell })

    expect(focus.focusPointer('/line_items/2/product_sku')).toBe(true)
    expect(document.activeElement).toBe(cell)

    expect(focus.focusPointer('/line_items/7/product_sku')).toBe(true)
    expect(document.activeElement).toBe(grid)

    cell.focus()
    expect(focus.focusPointer('/line_items/2')).toBe(true)
    expect(document.activeElement).toBe(grid)
  })
})

describe('focusPointer across a render', () => {
  it('focuses a field in a hidden tab only once the tab has rendered open', async () => {
    // A browser does not focus what a `hidden` ancestor takes out of the page.
    const focusOf = HTMLElement.prototype.focus

    vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (this: HTMLElement) {
      if (!this.closest('[hidden]')) {
        focusOf.call(this)
      }
    })

    const focus = createPointerFocus()
    const active = ref(0)

    const Tabs = defineComponent({
      setup() {
        const notes = ref<HTMLElement | null>(null)

        useFocusRegistration(() => '/notes', { element: () => notes.value }, focus)

        return () =>
          h('div', [
            h('button', {
              role: 'tab',
              'aria-controls': 'panel-1',
              onClick: () => (active.value = 1),
            }),
            h('div', { id: 'panel-1', hidden: active.value !== 1 }, [
              h('input', { id: 'notes', ref: notes }),
            ]),
          ])
      },
    })

    const wrapper = mount(Tabs, { attachTo: document.body })

    expect(focus.focusPointer('/notes')).toBe(true)
    expect(active.value).toBe(1)

    await nextTick()

    expect(document.activeElement?.id).toBe('notes')

    wrapper.unmount()
  })

  it('leaves its old pointer when the row it draws moves', async () => {
    const focus = createPointerFocus()
    const row = ref(3)
    const grid = input('grid')

    focus.register('/line_items', { element: () => grid })

    const Cell = defineComponent({
      setup() {
        const cell = ref<HTMLElement | null>(null)

        useFocusRegistration(
          () => detailPathToPointer(`line_items.${row.value}.product_sku`),
          { element: () => cell.value },
          focus,
        )

        return () => h('input', { id: 'cell', ref: cell })
      },
    })

    const wrapper = mount(Cell, { attachTo: document.body })

    // Row 2 is removed: the cell that drew row 3 now draws row 2.
    row.value = 2
    await nextTick()

    expect(focus.focusPointer('/line_items/2/product_sku')).toBe(true)
    expect(document.activeElement?.id).toBe('cell')

    expect(focus.focusPointer('/line_items/3/product_sku')).toBe(true)
    expect(document.activeElement?.id).toBe('grid')

    wrapper.unmount()
  })
})
