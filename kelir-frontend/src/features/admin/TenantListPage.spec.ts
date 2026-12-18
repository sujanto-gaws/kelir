import { createPinia, setActivePinia } from 'pinia'
import { flushPromises, mount, type DOMWrapper, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { createMemoryHistory, createRouter, type Router } from 'vue-router'

import TenantListPage from './TenantListPage.vue'
import { registerSessionBridge } from '@/api/session'
import {
  errorBody,
  installFakeBackend,
  type FakeBackendHandle,
  type FakeHandler,
} from '@/lib/testing/fake-backend'
import { useAuthStore } from '@/stores/auth'
import type { PageMeta } from '@kelir/builders/types'
import type { CurrentUser } from '@/types/auth'
import type { Tenant } from '@/types/organization'

/**
 * The backend's refusal, hard-coded rather than imported from the component.
 *
 * Spelling it out is what makes a silent edit on either side fail a test;
 * importing the constant would make the assertion pass for any wording.
 */
const OWN_TENANT_REFUSAL = 'You cannot delete the tenant you administer from'

const platform: Tenant = {
  id: 't-1',
  tenantCode: 'SYSTEM',
  name: 'Kelir Platform',
  status: 'ACTIVE',
  isDefault: true,
  userCount: 3,
  createdAt: '2026-08-01T00:00:00Z',
}

const acme: Tenant = {
  id: 't-2',
  tenantCode: 'ACME',
  name: 'Acme Limited',
  status: 'ACTIVE',
  isDefault: false,
  userCount: 12,
  createdAt: '2026-08-20T00:00:00Z',
}

function listBody(data: unknown[], meta?: PageMeta): unknown {
  return { success: true, data, meta: meta ?? { page: 1, pageSize: 20, total: data.length } }
}

function signIn(permissions: string[]): void {
  const user: CurrentUser = {
    id: 'u-1',
    username: 'ana',
    displayName: 'Ana Putri',
    email: 'ana@example.com',
    roles: ['ROLE-ADMIN'],
    permissions,
  }

  useAuthStore().user = user
}

const blank = { template: '<div />' }

/** The router the last `mountPage` mounted with, so a test can read the URL. */
let router: Router

async function mountPage(permissions: string[], query = ''): Promise<VueWrapper> {
  // Seed before mounting: the controls are gated by these codes.
  signIn(permissions)

  // **The page and the search live in the URL** (#598), so the page mounts at
  // its route and loads from what the route says.
  router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/admin/tenants', name: 'admin-tenants', component: blank }],
  })
  await router.push(`/admin/tenants${query}`)
  await router.isReady()

  const wrapper = mount(TenantListPage, { global: { plugins: [router] } })

  for (let round = 0; round < 4; round += 1) {
    await flushPromises()
  }

  return wrapper
}

function rowsOf(wrapper: VueWrapper): DOMWrapper<Element>[] {
  return wrapper.findAll('tbody tr')
}

function buttonLabelled(
  buttons: DOMWrapper<HTMLButtonElement>[],
  label: string,
): DOMWrapper<HTMLButtonElement> | undefined {
  return buttons.find((button) => button.text() === label)
}

describe('TenantListPage', () => {
  let backend: FakeBackendHandle
  let handler: FakeHandler

  beforeEach(() => {
    setActivePinia(createPinia())
    window.localStorage.clear()

    handler = () => ({ status: 200, body: listBody([platform, acme]) })
    backend = installFakeBackend((request) => handler(request))
  })

  afterEach(() => {
    backend.restore()
    registerSessionBridge(null)
  })

  it('lists every tenant with the users each one holds', async () => {
    const wrapper = await mountPage(['organization:tenant:read', 'organization:tenant:manage'])

    expect(rowsOf(wrapper)).toHaveLength(2)
    expect(wrapper.text()).toContain('ACME')
    expect(wrapper.text()).toContain('Acme Limited')
    expect(wrapper.text()).toContain('12')
  })

  it('hides every action from a caller who can only read', async () => {
    const wrapper = await mountPage(['organization:tenant:read'])
    const buttons = wrapper.findAll('button')

    expect(rowsOf(wrapper)).toHaveLength(2)
    expect(buttonLabelled(buttons, 'New tenant')).toBeUndefined()
    expect(buttonLabelled(buttons, 'Edit')).toBeUndefined()
    expect(buttonLabelled(buttons, 'Delete')).toBeUndefined()
    expect(wrapper.text()).not.toContain('Actions')
  })

  it('marks the tenant administration is performed from and will not delete it', async () => {
    // The backend answers 400 for this, and discovering that by being refused
    // is a worse experience than a control that is visibly unavailable.
    const wrapper = await mountPage(['organization:tenant:read', 'organization:tenant:manage'])

    const [platformRow, acmeRow] = rowsOf(wrapper)

    expect(platformRow.text()).toContain('This deployment')
    expect(acmeRow.text()).not.toContain('This deployment')

    expect(buttonLabelled(platformRow.findAll('button'), 'Delete')?.element.disabled).toBe(true)
    expect(buttonLabelled(acmeRow.findAll('button'), 'Delete')?.element.disabled).toBe(false)
  })

  it('says how many people a deletion shuts out, and how soon, before it is confirmed', async () => {
    // The one number on the screen that changes what the confirmation means.
    // Deleting is not suspending (D-105): the next request from anybody signed
    // in to the tenant is refused, so nobody carries on working in it. The text
    // used to say they could, for a stated number of minutes, and must not now.
    const wrapper = await mountPage(['organization:tenant:read', 'organization:tenant:manage'])

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')

    expect(wrapper.text()).toContain(
      'Acme Limited (ACME) will be removed. ' +
        'Its 12 user(s) are signed out at once and can no longer sign in. ' +
        'Its data is left in place but can no longer be reached.',
    )
    expect(wrapper.text()).not.toContain('can keep working')
    expect(wrapper.text()).not.toContain('16 minutes')
    expect(wrapper.text()).not.toContain('15 minutes')
  })

  it('deletes through the API and reloads the list', async () => {
    const wrapper = await mountPage(['organization:tenant:read', 'organization:tenant:manage'])

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')

    handler = (request) =>
      request.method === 'delete' ? { status: 204 } : { status: 200, body: listBody([platform]) }

    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    expect(backend.requests.some((request) => request.url === '/organization/tenants/t-2')).toBe(
      true,
    )
    expect(rowsOf(wrapper)).toHaveLength(1)
  })

  it('steps back a page when a delete empties the last one', async () => {
    handler = () => ({
      status: 200,
      body: listBody([acme], { page: 2, pageSize: 1, total: 2 }),
    })

    const wrapper = await mountPage(
      ['organization:tenant:read', 'organization:tenant:manage'],
      '?page=2',
    )

    await buttonLabelled(rowsOf(wrapper)[0].findAll('button'), 'Delete')?.trigger('click')

    handler = (request) =>
      request.method === 'delete'
        ? { status: 204 }
        : { status: 200, body: listBody([platform], { page: 1, pageSize: 1, total: 1 }) }

    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ page: '1' })
  })

  it('stays on its page when a delete leaves rows on it (#598)', async () => {
    handler = () => ({
      status: 200,
      body: listBody([platform, acme], { page: 2, pageSize: 2, total: 4 }),
    })

    const wrapper = await mountPage(
      ['organization:tenant:read', 'organization:tenant:manage'],
      '?page=2',
    )

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')

    handler = (request) =>
      request.method === 'delete'
        ? { status: 204 }
        : { status: 200, body: listBody([platform], { page: 2, pageSize: 2, total: 3 }) }

    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ page: '2' })
    expect(rowsOf(wrapper)).toHaveLength(1)
  })

  it('shows the search the URL holds and keeps it across a page turn (#598)', async () => {
    handler = () => ({
      status: 200,
      body: listBody([acme], { page: 1, pageSize: 20, total: 40 }),
    })

    const wrapper = await mountPage(['organization:tenant:read'], '?search=acme')

    expect((wrapper.get('[data-testid="tenants-search"]').element as HTMLInputElement).value).toBe(
      'acme',
    )

    await buttonLabelled(wrapper.findAll('button'), 'Next')?.trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ search: 'acme', page: '2' })
  })

  it('sends the search and the page in the URL to the server (#598)', async () => {
    await mountPage(['organization:tenant:read'], '?search=acme&page=2')

    const reads = backend.requests.filter((request) => request.url === '/organization/tenants')
    const last = reads[reads.length - 1]

    expect(last?.params).toMatchObject({ search: 'acme', page: 2 })
  })

  it('writes a search to the URL and returns to page 1 (#598)', async () => {
    const wrapper = await mountPage(['organization:tenant:read'], '?page=3')
    const search = wrapper.get('[data-testid="tenants-search"]')

    await search.setValue('  acme  ')
    await search.trigger('change')
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ search: 'acme' })
  })

  it('says nothing matches a search, rather than that there is nothing (#598)', async () => {
    handler = () => ({ status: 200, body: listBody([]) })

    const wrapper = await mountPage(['organization:tenant:read'], '?search=nothing')

    expect(wrapper.get('[data-testid="tenants-empty"]').text()).toBe(
      'No tenants match this search.',
    )
  })

  it("keeps the confirmation open and shows the server's refusal when a delete is rejected", async () => {
    // A refusal behind a dismissed toast is a refusal the user never reads.
    const wrapper = await mountPage(['organization:tenant:read', 'organization:tenant:manage'])

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')

    handler = (request) =>
      request.method === 'delete'
        ? { status: 400, body: errorBody('BAD_REQUEST', OWN_TENANT_REFUSAL) }
        : { status: 200, body: listBody([platform, acme]) }

    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    expect(wrapper.find('[role="dialog"] [role="alert"]').text()).toContain(OWN_TENANT_REFUSAL)
    expect(wrapper.find('[role="dialog"]').exists()).toBe(true)
    expect(rowsOf(wrapper)).toHaveLength(2)
  })

  it('offers a retry rather than an empty screen when the list fails', async () => {
    handler = () => ({ status: 500, body: errorBody('INTERNAL_ERROR', 'Something went wrong') })

    const wrapper = await mountPage(['organization:tenant:read'])

    expect(wrapper.text()).toContain('Something went wrong')
    expect(buttonLabelled(wrapper.findAll('button'), 'Try again')).toBeDefined()
  })
})
