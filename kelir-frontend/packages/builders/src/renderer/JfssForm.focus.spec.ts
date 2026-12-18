import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { BUILDERS_HOST, type BuildersHost } from '../host/host'
import type { JfssDefinition } from '../types/jfss'

import JfssForm from './JfssForm.vue'

/**
 * `JfssForm`'s focus by JSON Pointer into the form's data, and its lookups
 * through the host (ADR-0056 §2).
 *
 * Seen red, 2026-12-18: `FieldShell` registering nothing reddens every
 * *focuses* case; `focusPointer` without `revealHidden` reddens *opens the tab
 * that hides the field*; `LookupField` treating a missing host as no request
 * reddens *shows the failed-request state with no host*.
 */

const text = (id: string, key: string, label: string) => ({
  id,
  role: 'data',
  type: 'textfield',
  key,
  label,
  validation: { type: 'string' },
})

const definition = {
  formId: 'focus',
  version: '2.0.1',
  title: 'Focus',
  components: [
    text('title-field', 'title', 'Title'),
    {
      id: 'sections',
      role: 'layout',
      type: 'tabs',
      tabs: [
        { title: 'First', components: [text('first-field', 'first', 'First')] },
        { title: 'Second', components: [text('hidden-field', 'later', 'Later')] },
      ],
    },
    {
      id: 'lines',
      role: 'data',
      type: 'datagrid',
      key: 'line_items',
      label: 'Lines',
      validation: { type: 'array' },
      components: [text('sku-field', 'product_sku', 'SKU')],
    },
  ],
} as unknown as JfssDefinition

afterEach(() => {
  document.body.innerHTML = ''
})

async function render(values: Record<string, unknown> = {}) {
  const wrapper = mount(JfssForm, {
    props: { definition, initialValues: values },
    attachTo: document.body,
  })

  await flushPromises()

  return wrapper
}

function focusPointer(wrapper: Awaited<ReturnType<typeof render>>, pointer: string): boolean {
  return (wrapper.vm as unknown as { focusPointer(pointer: string): boolean }).focusPointer(pointer)
}

describe('JfssForm.focusPointer', () => {
  it('focuses the field at a top-level pointer', async () => {
    const wrapper = await render()

    expect(focusPointer(wrapper, '/title')).toBe(true)
    expect(document.activeElement?.id).toBe('jfss-title-field')
  })

  it('opens the tab that hides the field, then focuses it', async () => {
    const wrapper = await render()
    const panel = () => document.getElementById('jfss-hidden-field')!.closest('[role="tabpanel"]')!

    expect(panel().hasAttribute('hidden')).toBe(true)
    expect(focusPointer(wrapper, '/later')).toBe(true)

    await flushPromises()

    expect(panel().hasAttribute('hidden')).toBe(false)
    expect(document.activeElement?.id).toBe('jfss-hidden-field')
  })

  it('focuses a datagrid row’s field by its row pointer', async () => {
    const wrapper = await render({ line_items: [{ product_sku: 'A' }, { product_sku: 'B' }] })

    await flushPromises()

    expect(focusPointer(wrapper, '/line_items/1/product_sku')).toBe(true)
    expect(document.activeElement?.id).toBe('jfss-row-1-sku-field')
  })

  it('falls back to the nearest field above a pointer nothing draws', async () => {
    const wrapper = await render({ line_items: [] })

    expect(focusPointer(wrapper, '/line_items/4/product_sku')).toBe(true)
    expect(document.activeElement?.closest('fieldset')).not.toBeNull()
  })

  it('returns false for a malformed pointer, without a leading slash, rather than throwing', async () => {
    const wrapper = await render()

    expect(focusPointer(wrapper, 'title')).toBe(false)
  })

  it('returns false for a pointer with nothing drawn at or above it', async () => {
    const wrapper = await render()

    expect(focusPointer(wrapper, '/nowhere/0')).toBe(false)
  })
})

describe('the lookup field’s host', () => {
  const lookup = {
    formId: 'lookup',
    version: '2.0.1',
    title: 'Lookup',
    settings: { lookups: { 'supplier-field': 'supplier' } },
    components: [
      {
        id: 'supplier-field',
        role: 'data',
        type: 'lookup',
        key: 'supplier',
        label: 'Supplier',
        validation: { type: 'string' },
      },
    ],
  } as unknown as JfssDefinition

  it('asks the host for the options', async () => {
    const host: BuildersHost = {
      listLookupOptions: vi.fn().mockResolvedValue({
        items: [{ value: 's-1', label: 'Acme', description: null }],
        meta: { page: 1, pageSize: 20, total: 1 },
      }),
    }
    const wrapper = mount(JfssForm, {
      props: { definition: lookup },
      global: { provide: { [BUILDERS_HOST]: host } },
    })

    await flushPromises()

    expect(host.listLookupOptions).toHaveBeenCalledWith('supplier', { search: '' })
    expect(wrapper.text()).toContain('Acme')
    expect(wrapper.text()).not.toContain('could not be loaded')
  })

  it('shows the failed-request state with no host, never an empty chooser', async () => {
    const wrapper = mount(JfssForm, { props: { definition: lookup } })

    await flushPromises()

    expect(wrapper.text()).toContain('These choices could not be loaded.')
  })
})
