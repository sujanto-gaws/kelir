import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'
import { defineComponent, h, ref } from 'vue'

import type { ValidationDetail } from '../types/api'
import type { JfssDefinition } from '../types/jfss'

import FormBuilderCanvas from './FormBuilderCanvas.vue'
import { createFormBuilder, provideFormBuilder, type FormBuilder } from './useFormBuilder'

/**
 * The form builder's focus by JSON Pointer into the definition (ADR-0056 §2):
 * each drawn canvas node registers the pointer of its path.
 *
 * Seen red, 2026-12-18: `FormCanvasNode` registering nothing reddens every
 * case here but the last.
 */

const field = (id: string, key: string) => ({
  id,
  role: 'data',
  type: 'textfield',
  key,
  label: key,
  validation: { type: 'string' },
})

const definition = {
  formId: 'focus',
  version: '2.0.1',
  title: 'Focus',
  components: [
    field('title_1', 'title'),
    {
      id: 'tabs_1',
      role: 'layout',
      type: 'tabs',
      tabs: [{ title: 'More', components: [field('notes_1', 'notes')] }],
    },
  ],
} as unknown as JfssDefinition

afterEach(() => {
  document.body.innerHTML = ''
})

function render(): FormBuilder {
  let builder: FormBuilder | undefined

  const Host = defineComponent({
    setup() {
      builder = createFormBuilder({
        definition: ref(structuredClone(definition)),
        readOnly: ref(false),
        details: ref<ValidationDetail[]>([]),
      })
      provideFormBuilder(builder)

      return () => h(FormBuilderCanvas)
    },
  })

  mount(Host, { attachTo: document.body })

  return builder!
}

const focusedNode = () =>
  (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('[data-node-id]')?.dataset
    .nodeId

describe('the form builder’s focusPointer', () => {
  it('focuses the canvas node at a pointer, inside a tab slot', () => {
    const builder = render()

    expect(builder.focusPointer('/components/1/tabs/0/components/0')).toBe(true)
    expect(focusedNode()).toBe('notes_1')
  })

  it('falls back to the node a property pointer is under', () => {
    const builder = render()

    expect(builder.focusPointer('/components/0/validation/maxLength')).toBe(true)
    expect(focusedNode()).toBe('title_1')
  })

  it('returns false for a malformed pointer, without a leading slash, rather than throwing', () => {
    const builder = render()

    expect(builder.focusPointer('components/0')).toBe(false)
  })

  it('returns false for a pointer no node is at or above', () => {
    const builder = render()

    expect(builder.focusPointer('/settings/lookups')).toBe(false)
  })
})
