import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { createMemoryHistory, createRouter, type Router } from 'vue-router'

import DocumentTypeListPage from './DocumentTypeListPage.vue'
import { apiClient } from '@/api/client'
import {
  errorBody,
  installFakeBackend,
  type FakeBackendHandle,
  type RecordedRequest,
} from '@/lib/testing/fake-backend'
import { useAuthStore } from '@/stores/auth'
import type { CurrentUser } from '@/types/auth'

/**
 * The document type builder (#341).
 *
 * **What is asserted here is the client's half.** Which types exist, whether a
 * code is taken and whether a form may be bound are the backend's — and
 * `kelir-backend/tests/document_types.rs` is what holds them. A spec that
 * checked them against a stub would be asserting that a fake returned what it
 * was told to.
 *
 * What the client owns is the part the backend cannot see: an action is offered
 * only to somebody who holds its permission, the dialog is populated from the
 * *whole* type rather than from the list row, and a refusal is shown rather
 * than swallowed.
 */

function summary(overrides: Record<string, unknown> = {}) {
  return {
    id: '0199a1a0-0000-7000-8000-0000000000t1',
    typeCode: 'PURCHASE_REQUISITION',
    name: 'Purchase requisition',
    category: 'PROCUREMENT',
    formId: '0199a1a0-0000-7000-8000-0000000000f1',
    status: 'ACTIVE',
    createdAt: '2026-09-06T00:00:00Z',
    updatedAt: '2026-09-06T00:00:00Z',
    ...overrides,
  }
}

function principal(permissions: string[]): CurrentUser {
  return {
    id: '0199a1a0-0000-7000-8000-0000000000u1',
    username: 'admin',
    displayName: 'Administrator',
    email: 'admin@example.test',
    roles: [],
    permissions,
  }
}

const EVERY_PERMISSION = [
  'document-type:read',
  'document-type:create',
  'document-type:update',
  'document-type:delete',
]

const blank = { template: '<div />' }

describe('DocumentTypeListPage', () => {
  let backend: FakeBackendHandle
  let router: Router
  let rows: unknown[]
  /** The list's `meta`; unset, one page holding every row. */
  let listMeta: { page: number; pageSize: number; total: number } | undefined
  /** What a `GET /document-types/{id}` answers. */
  let detail: { status: number; body: unknown }

  beforeEach(() => {
    setActivePinia(createPinia())
    window.localStorage.clear()

    rows = [summary()]
    listMeta = undefined
    detail = {
      status: 200,
      body: {
        success: true,
        data: {
          ...summary(),
          description: null,
          listId: null,
          defaultSecurityLevel: 'INTERNAL',
          retentionPolicyId: null,
          targetEntityType: null,
          workflows: [],
        },
      },
    }

    backend = installFakeBackend((request: RecordedRequest) => {
      if (/\/document-types\/[^/]+$/.test(request.url)) {
        return detail
      }

      if (
        request.url.includes('/rad/forms') ||
        request.url.includes('/rad/lists') ||
        request.url.includes('/workflow/definitions')
      ) {
        return {
          status: 200,
          body: { success: true, data: [], meta: { page: 1, pageSize: 20, total: 0 } },
        }
      }

      return {
        status: 200,
        body: {
          success: true,
          data: rows,
          meta: listMeta ?? { page: 1, pageSize: 20, total: rows.length },
        },
      }
    })
  })

  afterEach(() => backend.restore())

  async function render(permissions: string[] = EVERY_PERMISSION, query = ''): Promise<VueWrapper> {
    useAuthStore().$patch({ user: principal(permissions) })

    // **The page and the search live in the URL** (#598).
    router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: '/admin/document-types', name: 'admin-document-types', component: blank }],
    })
    await router.push(`/admin/document-types${query}`)
    await router.isReady()

    const wrapper = mount(DocumentTypeListPage, { global: { plugins: [router] } })

    for (let round = 0; round < 5; round += 1) {
      await flushPromises()
    }

    return wrapper
  }

  /** Confirms the open delete dialog and lets the list read itself again. */
  async function confirmIn(wrapper: VueWrapper): Promise<void> {
    const confirm = wrapper
      .find('[role="dialog"]')
      .findAll('button')
      .find((button) => button.text() === 'Delete')

    await confirm?.trigger('click')

    for (let round = 0; round < 5; round += 1) {
      await flushPromises()
    }
  }

  it('sends the search and the page in the URL to the server (#598)', async () => {
    await render(undefined, '?search=acme&page=2')

    const reads = backend.requests.filter((request) => request.url === '/document-types')
    const last = reads[reads.length - 1]

    expect(last?.params).toMatchObject({ search: 'acme', page: 2 })
  })

  it('writes a search to the URL and returns to page 1 (#598)', async () => {
    const wrapper = await render(undefined, '?page=3')
    const search = wrapper.get('[data-testid="types-search"]')

    await search.setValue('  acme  ')
    await search.trigger('change')
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ search: 'acme' })
  })

  it('says nothing matches a search, rather than that there is nothing (#598)', async () => {
    rows = []

    const wrapper = await render(undefined, '?search=nothing')

    expect(wrapper.text()).toContain('No document types match this search.')
  })

  it('shows the search the URL holds and keeps it across a page turn (#598)', async () => {
    listMeta = { page: 1, pageSize: 20, total: 40 }

    const wrapper = await render(undefined, '?search=acme')

    expect((wrapper.get('[data-testid="types-search"]').element as HTMLInputElement).value).toBe(
      'acme',
    )

    await wrapper.get('[data-testid="next-page"]').trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ search: 'acme', page: '2' })
  })

  it('steps back a page when a delete empties the last one (#598)', async () => {
    listMeta = { page: 2, pageSize: 1, total: 2 }

    const wrapper = await render(undefined, '?page=2')

    await wrapper.get('[data-testid="delete-PURCHASE_REQUISITION"]').trigger('click')

    listMeta = { page: 1, pageSize: 1, total: 1 }

    await confirmIn(wrapper)

    expect(router.currentRoute.value.query).toEqual({ page: '1' })
  })

  it('stays on its page when a delete leaves rows on it (#598)', async () => {
    rows = [summary(), summary({ id: 'other', typeCode: 'EXPENSE_CLAIM' })]
    listMeta = { page: 2, pageSize: 2, total: 4 }

    const wrapper = await render(undefined, '?page=2')

    await wrapper.get('[data-testid="delete-PURCHASE_REQUISITION"]').trigger('click')

    rows = [summary({ id: 'other', typeCode: 'EXPENSE_CLAIM' })]
    listMeta = { page: 2, pageSize: 2, total: 3 }

    await confirmIn(wrapper)

    expect(router.currentRoute.value.query).toEqual({ page: '2' })
    expect(wrapper.find('[data-testid="type-PURCHASE_REQUISITION"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="type-EXPENSE_CLAIM"]').exists()).toBe(true)
  })

  it('lists the types the API returned', async () => {
    const wrapper = await render()

    expect(wrapper.find('[data-testid="type-PURCHASE_REQUISITION"]').exists()).toBe(true)
  })

  /**
   * A type with no form is legal — a type is configured before its form exists
   * as often as after — and saying so beats a blank cell.
   */
  it('says a type has no form rather than showing an empty cell', async () => {
    rows = [summary({ formId: null })]

    const wrapper = await render()

    expect(wrapper.find('[data-testid="type-PURCHASE_REQUISITION"]').text()).toContain('No form')
  })

  // -- AC3: gated the way the other admin screens are ---------------------

  it('offers no action a caller cannot perform', async () => {
    const wrapper = await render(['document-type:read'])

    expect(wrapper.find('[data-testid="new-document-type"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="edit-PURCHASE_REQUISITION"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="delete-PURCHASE_REQUISITION"]').exists()).toBe(false)
  })

  it('offers each action to a caller who holds its own permission', async () => {
    // The paired assertion: without it, a screen that offered nothing to
    // anybody would pass the test above.
    const wrapper = await render()

    expect(wrapper.find('[data-testid="new-document-type"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="edit-PURCHASE_REQUISITION"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="delete-PURCHASE_REQUISITION"]').exists()).toBe(true)
  })

  it('offers the numbering rule to a caller who may update, and not otherwise', async () => {
    expect((await render()).find('[data-testid="numbering-PURCHASE_REQUISITION"]').exists()).toBe(
      true,
    )
    expect(
      (await render(['document-type:read', 'document-type:delete']))
        .find('[data-testid="numbering-PURCHASE_REQUISITION"]')
        .exists(),
    ).toBe(false)
  })

  // -- The dialog is populated from the whole type ------------------------

  /**
   * **The list returns a summary and the dialog needs the whole type.** The
   * bindings and the workflows are not on the row, so opening the dialog
   * fetches — one populated from the summary would silently drop every binding
   * it could not see.
   */
  it('fetches the whole type before opening the edit dialog', async () => {
    const wrapper = await render()

    await wrapper.get('[data-testid="edit-PURCHASE_REQUISITION"]').trigger('click')
    await flushPromises()
    await flushPromises()

    expect(backend.requests.map((request) => request.url)).toContain(
      '/document-types/0199a1a0-0000-7000-8000-0000000000t1',
    )
    expect(wrapper.find('[data-testid="document-type-dialog"]').exists()).toBe(true)
  })

  // -- Two Edit clicks before the first read returns (#814) ----------------

  /**
   * **The dialog's fields and its `PUT` must name the same type.** The dialog
   * stays mounted and is reopened per type, so a second *Edit* whose read lands
   * while the first one's dialog is open used to change `editing` without the
   * fields following it: A's fields went to B's id.
   *
   * Each read is held until the test lets it go, in the order the test names,
   * so both orders a slow network can produce are covered.
   */
  describe('two Edit clicks before the first read returns (#814)', () => {
    const FIRST = summary({
      id: '0199a1a0-0000-7000-8000-0000000000a1',
      typeCode: 'FIRST_TYPE',
      name: 'First type',
    })
    const SECOND = summary({
      id: '0199a1a0-0000-7000-8000-0000000000b2',
      typeCode: 'SECOND_TYPE',
      name: 'Second type',
    })

    function full(row: ReturnType<typeof summary>) {
      return {
        ...row,
        description: null,
        listId: null,
        defaultSecurityLevel: 'INTERNAL',
        retentionPolicyId: null,
        targetEntityType: null,
        workflows: [],
      }
    }

    /** Releases the held read of one type, by its id. */
    let release: Map<string, () => void>
    /** The ids whose read, once released, is refused rather than answered. */
    let failing: Set<string>

    beforeEach(() => {
      rows = [FIRST, SECOND]
      release = new Map()
      failing = new Set()

      const inner = apiClient.defaults.adapter as (config: unknown) => Promise<unknown>

      // Held in front of the fake backend, which answers at once: only a
      // detail read waits, and only until the test releases it.
      apiClient.defaults.adapter = (config) => {
        const match = /\/document-types\/([^/]+)$/.exec(config.url ?? '')

        if (config.method === 'get' && match) {
          const id = match[1] as string
          const row = id === FIRST.id ? FIRST : SECOND

          return new Promise((resolve) => {
            release.set(id, () => {
              detail = failing.has(id)
                ? { status: 403, body: errorBody('FORBIDDEN', `Cannot read ${row.name}`, []) }
                : { status: 200, body: { success: true, data: full(row) } }
              resolve(inner(config))
            })
          }) as never
        }

        return inner(config) as never
      }
    })

    async function settle(): Promise<void> {
      for (let round = 0; round < 5; round += 1) {
        await flushPromises()
      }
    }

    async function editBothThenRelease(order: string[]): Promise<VueWrapper> {
      const wrapper = await render()

      await wrapper.get('[data-testid="edit-FIRST_TYPE"]').trigger('click')
      await wrapper.get('[data-testid="edit-SECOND_TYPE"]').trigger('click')
      await settle()

      for (const id of order) {
        release.get(id)?.()
        await settle()
      }

      return wrapper
    }

    async function putUrlAfterSaving(wrapper: VueWrapper): Promise<string | undefined> {
      await wrapper.get('form').trigger('submit')
      await settle()

      return backend.requests.find((request) => request.method === 'put')?.url
    }

    function shownName(wrapper: VueWrapper): string {
      return (wrapper.get('[data-testid="type-name"]').element as HTMLInputElement).value
    }

    it('shows and saves the type clicked last when its read lands last', async () => {
      const wrapper = await editBothThenRelease([FIRST.id, SECOND.id])

      expect(shownName(wrapper)).toBe('Second type')
      expect(await putUrlAfterSaving(wrapper)).toBe(`/document-types/${SECOND.id}`)
    })

    it('shows and saves the type clicked last when its read lands first', async () => {
      const wrapper = await editBothThenRelease([SECOND.id, FIRST.id])

      expect(shownName(wrapper)).toBe('Second type')
      expect(await putUrlAfterSaving(wrapper)).toBe(`/document-types/${SECOND.id}`)
    })

    // test-engineer, #814 AC4: the error path's guard. A superseded read that
    // fails after the latest one opened the dialog says nothing.
    it('shows no error for a superseded read that fails after the latest one lands', async () => {
      failing.add(FIRST.id)
      const wrapper = await editBothThenRelease([SECOND.id, FIRST.id])

      expect(wrapper.find('[data-testid="editing-error"]').exists()).toBe(false)
      expect(shownName(wrapper)).toBe('Second type')
    })

    // test-engineer, #814 AC4: the latest read's failure is the one shown, and
    // the superseded read that succeeds does not open the dialog instead.
    it('shows the latest read’s failure and opens nothing for the superseded one', async () => {
      failing.add(SECOND.id)
      const wrapper = await editBothThenRelease([SECOND.id, FIRST.id])

      expect(wrapper.get('[data-testid="editing-error"]').text()).toContain(
        'Cannot read Second type',
      )
      expect(wrapper.find('[data-testid="document-type-dialog"]').exists()).toBe(false)
    })

    it('keeps the create dialog a create when an Edit read lands after New', async () => {
      const wrapper = await render()
      await wrapper.get('[data-testid="edit-FIRST_TYPE"]').trigger('click')
      await settle()
      await wrapper.get('[data-testid="new-document-type"]').trigger('click')
      await settle()
      await wrapper.get('[data-testid="type-name"]').setValue('Brand new type')
      release.get(FIRST.id)?.()
      await settle()
      expect(wrapper.get('[data-testid="document-type-dialog"]').attributes('aria-label')).toBe(
        'New document type',
      )
      expect(shownName(wrapper)).toBe('Brand new type')
    })

    it('shows no error for an Edit read that fails after New', async () => {
      failing.add(FIRST.id)
      const wrapper = await render()
      await wrapper.get('[data-testid="edit-FIRST_TYPE"]').trigger('click')
      await settle()
      await wrapper.get('[data-testid="new-document-type"]').trigger('click')
      await settle()
      release.get(FIRST.id)?.()
      await settle()
      expect(wrapper.find('[data-testid="editing-error"]').exists()).toBe(false)
      expect(wrapper.get('[data-testid="document-type-dialog"]').attributes('aria-label')).toBe(
        'New document type',
      )
    })
  })

  it('shows the refusal rather than opening a dialog it could not fill', async () => {
    detail = { status: 403, body: errorBody('FORBIDDEN', 'Forbidden', []) }

    const wrapper = await render()

    await wrapper.get('[data-testid="edit-PURCHASE_REQUISITION"]').trigger('click')
    await flushPromises()
    await flushPromises()

    expect(wrapper.find('[data-testid="editing-error"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="document-type-dialog"]').exists()).toBe(false)
  })

  // test-engineer, #814 AC6 (kept behaviour): a failed Edit's message does
  // not outlive the next Edit, which clears it as it starts.
  it('clears the last Edit’s refusal when another Edit is clicked', async () => {
    const answered = detail

    detail = { status: 403, body: errorBody('FORBIDDEN', 'Forbidden', []) }
    const wrapper = await render()

    await wrapper.get('[data-testid="edit-PURCHASE_REQUISITION"]').trigger('click')
    await flushPromises()
    await flushPromises()
    expect(wrapper.find('[data-testid="editing-error"]').exists()).toBe(true)

    detail = answered
    await wrapper.get('[data-testid="edit-PURCHASE_REQUISITION"]').trigger('click')
    await flushPromises()
    await flushPromises()

    expect(wrapper.find('[data-testid="editing-error"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="document-type-dialog"]').exists()).toBe(true)
  })

  it('says the list is empty rather than showing nothing', async () => {
    rows = []

    const wrapper = await render()

    expect(wrapper.text()).toContain('No document types yet')
  })

  // -- The governed-entity chooser ----------------------------------------

  /**
   * **`document_types.target_entity_type` is free text with no `CHECK`**, so a
   * row really can hold a value this build does not implement — the backend's
   * `GovernedEntity::from_db` refuses one rather than guessing, and a type
   * carrying it governs nothing.
   *
   * The chooser has to say the same thing. Showing the unknown value as the
   * selection would claim a governance that does not happen, and saving the
   * dialog unchanged would then write it back.
   */
  it('shows a governed entity it does not implement as no governance at all', async () => {
    detail = {
      status: 200,
      body: {
        success: true,
        data: {
          ...summary(),
          description: null,
          listId: null,
          defaultSecurityLevel: 'INTERNAL',
          retentionPolicyId: null,
          targetEntityType: 'SOMETHING_A_PLUGIN_WROTE',
          workflows: [],
        },
      },
    }

    const wrapper = await render()

    await wrapper.get('[data-testid="edit-PURCHASE_REQUISITION"]').trigger('click')
    await flushPromises()
    await flushPromises()

    expect((wrapper.find('[data-testid="type-governs"]').element as HTMLSelectElement).value).toBe(
      '',
    )
  })

  /** The paired assertion: one it does implement is selected. */
  it('shows a governed entity it does implement as the selection', async () => {
    detail = {
      status: 200,
      body: {
        success: true,
        data: {
          ...summary(),
          description: null,
          listId: null,
          defaultSecurityLevel: 'INTERNAL',
          retentionPolicyId: null,
          targetEntityType: 'PARTY',
          workflows: [],
        },
      },
    }

    const wrapper = await render()

    await wrapper.get('[data-testid="edit-PURCHASE_REQUISITION"]').trigger('click')
    await flushPromises()
    await flushPromises()

    expect((wrapper.find('[data-testid="type-governs"]').element as HTMLSelectElement).value).toBe(
      'PARTY',
    )
  })
})
