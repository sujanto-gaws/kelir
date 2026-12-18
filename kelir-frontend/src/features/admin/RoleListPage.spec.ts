import { createPinia, setActivePinia } from 'pinia'
import { flushPromises, mount, type DOMWrapper, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { createMemoryHistory, createRouter, type Router } from 'vue-router'

import RoleListPage from './RoleListPage.vue'
import { registerSessionBridge } from '@/api/session'
import {
  errorBody,
  installFakeBackend,
  itemBody,
  type FakeBackendHandle,
  type FakeHandler,
  type FakeReply,
} from '@/lib/testing/fake-backend'
import { useAuthStore } from '@/stores/auth'
import type { PageMeta } from '@kelir/builders/types'
import type { CurrentUser } from '@/types/auth'
import type { Permission, Role } from '@/types/identity'

/**
 * The backend's refusal, hard-coded rather than imported from the component.
 *
 * `RoleListPage.vue` mirrors this string from
 * `kelir-backend/src/modules/identity/service.rs`. Importing the constant would
 * make the assertion pass for any wording at all; spelling it out here is what
 * makes a silent edit on either side fail a test.
 */
const SYSTEM_ROLE_REFUSAL =
  'System roles cannot be deleted; a tenant would be left unable to grant permissions'

const readUsers: Permission = {
  id: 'p-1',
  permissionCode: 'identity:user:read',
  module: 'identity',
  description: 'Read users',
}

const createUsers: Permission = {
  id: 'p-2',
  permissionCode: 'identity:user:create',
  module: 'identity',
  description: null,
}

const adminRole: Role = {
  id: 'r-1',
  roleCode: 'ROLE-ADMIN',
  name: 'Administrator',
  description: 'Full access',
  isSystem: true,
  permissions: [readUsers, createUsers],
}

const clerkRole: Role = {
  id: 'r-2',
  roleCode: 'ROLE-CLERK',
  name: 'Clerk',
  description: null,
  isSystem: false,
  permissions: [readUsers],
}

/** A list envelope. `itemBody` covers the item shape; lists carry `meta` as well. */
function listBody(data: unknown[], meta?: PageMeta): unknown {
  return { success: true, data, meta: meta ?? { page: 1, pageSize: 20, total: data.length } }
}

function rolesReply(items: Role[], meta?: PageMeta): FakeReply {
  return { status: 200, body: listBody(items, meta) }
}

/** The catalogue answers with an item envelope wrapping an array — no `meta`. */
function permissionsReply(items: Permission[]): FakeReply {
  return { status: 200, body: itemBody(items) }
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
    routes: [{ path: '/admin/roles', name: 'admin-roles', component: blank }],
  })
  await router.push(`/admin/roles${query}`)
  await router.isReady()

  const wrapper = mount(RoleListPage, { global: { plugins: [router] } })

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

describe('RoleListPage', () => {
  let backend: FakeBackendHandle
  let handler: FakeHandler

  beforeEach(() => {
    setActivePinia(createPinia())
    window.localStorage.clear()

    handler = (request) =>
      request.url === '/identity/permissions'
        ? permissionsReply([readUsers, createUsers])
        : rolesReply([adminRole, clerkRole])
    backend = installFakeBackend((request) => handler(request))
  })

  afterEach(() => {
    backend.restore()
    registerSessionBridge(null)
  })

  it('sends the search and the page in the URL to the server (#598)', async () => {
    await mountPage(['identity:role:read'], '?search=acme&page=2')

    const reads = backend.requests.filter((request) => request.url === '/identity/roles')
    const last = reads[reads.length - 1]

    expect(last?.params).toMatchObject({ search: 'acme', page: 2 })
  })

  it('writes a search to the URL and returns to page 1 (#598)', async () => {
    const wrapper = await mountPage(['identity:role:read'], '?page=3')
    const search = wrapper.get('[data-testid="roles-search"]')

    await search.setValue('  acme  ')
    await search.trigger('change')
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ search: 'acme' })
  })

  it('says nothing matches a search, rather than that there is nothing (#598)', async () => {
    handler = (request) =>
      request.url === '/identity/permissions' ? permissionsReply([]) : rolesReply([])

    const wrapper = await mountPage(['identity:role:read'], '?search=nothing')

    expect(wrapper.get('[data-testid="roles-empty"]').text()).toBe('No roles match this search.')
  })

  it('shows the search the URL holds and keeps it across a page turn (#598)', async () => {
    handler = (request) =>
      request.url === '/identity/permissions'
        ? permissionsReply([])
        : rolesReply([clerkRole], { page: 1, pageSize: 20, total: 40 })

    const wrapper = await mountPage(['identity:role:read'], '?search=acme')

    expect((wrapper.get('[data-testid="roles-search"]').element as HTMLInputElement).value).toBe(
      'acme',
    )

    await buttonLabelled(wrapper.findAll('button'), 'Next')?.trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ search: 'acme', page: '2' })
  })

  it('steps back a page when a delete empties the last one (#598)', async () => {
    handler = (request) =>
      request.url === '/identity/permissions'
        ? permissionsReply([])
        : rolesReply([clerkRole], { page: 2, pageSize: 1, total: 2 })

    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'], '?page=2')

    await buttonLabelled(rowsOf(wrapper)[0].findAll('button'), 'Delete')?.trigger('click')

    handler = (request) => {
      if (request.method === 'delete') {
        return { status: 204 }
      }

      return request.url === '/identity/permissions'
        ? permissionsReply([])
        : rolesReply([adminRole], { page: 1, pageSize: 1, total: 1 })
    }

    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ page: '1' })
  })

  it('stays on its page when a delete leaves rows on it (#598)', async () => {
    handler = (request) =>
      request.url === '/identity/permissions'
        ? permissionsReply([])
        : rolesReply([adminRole, clerkRole], { page: 2, pageSize: 2, total: 4 })

    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'], '?page=2')

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')

    handler = (request) => {
      if (request.method === 'delete') {
        return { status: 204 }
      }

      return request.url === '/identity/permissions'
        ? permissionsReply([])
        : rolesReply([adminRole], { page: 2, pageSize: 2, total: 3 })
    }

    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    expect(router.currentRoute.value.query).toEqual({ page: '2' })
    expect(rowsOf(wrapper)).toHaveLength(1)
  })

  it('hides every action from a caller who can only read', async () => {
    const wrapper = await mountPage(['identity:role:read'])
    const buttons = wrapper.findAll('button')

    expect(rowsOf(wrapper)).toHaveLength(2)
    expect(buttonLabelled(buttons, 'New role')).toBeUndefined()
    expect(buttonLabelled(buttons, 'Edit')).toBeUndefined()
    expect(buttonLabelled(buttons, 'Delete')).toBeUndefined()
    expect(wrapper.text()).not.toContain('Actions')
  })

  it('renders the rows but no controls for a caller holding no permissions at all', async () => {
    const wrapper = await mountPage([])
    const labels = wrapper.findAll('button').map((button) => button.text())

    expect(rowsOf(wrapper)).toHaveLength(2)
    // Pagination is navigation, not an action, so it is all that survives.
    expect(labels).toEqual(['Previous', 'Next'])
  })

  it('shows the create control to a caller who may create', async () => {
    const wrapper = await mountPage(['identity:role:read', 'identity:role:create'])

    expect(buttonLabelled(wrapper.findAll('button'), 'New role')).toBeDefined()
  })

  it('renders each role with its description and permission count', async () => {
    const wrapper = await mountPage(['identity:role:read'])
    const rows = rowsOf(wrapper)

    expect(rows).toHaveLength(2)

    const admin = rows[0].findAll('td')
    expect(admin[0].text()).toContain('ROLE-ADMIN')
    expect(admin[1].text()).toBe('Administrator')
    expect(admin[2].text()).toBe('Full access')
    expect(admin[3].text()).toBe('2')

    const clerk = rows[1].findAll('td')
    expect(clerk[0].text()).toContain('ROLE-CLERK')
    // A null description is a dash, not a blank cell that reads as a layout bug.
    expect(clerk[2].text()).toBe('—')
    expect(clerk[3].text()).toBe('1')
  })

  it('marks a system role and refuses to delete it', async () => {
    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'])
    const rows = rowsOf(wrapper)

    expect(rows[0].text()).toContain('System')
    expect(rows[1].text()).not.toContain('System')

    const systemDelete = buttonLabelled(rows[0].findAll('button'), 'Delete')
    const ordinaryDelete = buttonLabelled(rows[1].findAll('button'), 'Delete')

    expect(systemDelete?.element.disabled).toBe(true)
    expect(ordinaryDelete?.element.disabled).toBe(false)
  })

  it('states why a system role cannot be deleted', async () => {
    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'])

    // Literal, not imported: this is the drift guard against the backend's
    // wording in `identity/service.rs`.
    expect(wrapper.text()).toContain(SYSTEM_ROLE_REFUSAL)
  })

  it('keeps the confirmation open and shows the refusal when a delete is rejected', async () => {
    handler = (request) => {
      if (request.method === 'delete') {
        return {
          status: 409,
          body: errorBody('CONFLICT', 'That role is still granted to 3 users'),
        }
      }

      return request.url === '/identity/permissions'
        ? permissionsReply([readUsers, createUsers])
        : rolesReply([adminRole, clerkRole])
    }

    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'])

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')

    const dialog = wrapper.find('[role="dialog"]')
    expect(dialog.exists()).toBe(true)

    await buttonLabelled(dialog.findAll('button'), 'Delete')?.trigger('click')
    await flushPromises()

    // The server's own words, next to the button that caused them, with the
    // dialog still open so they can be read.
    expect(wrapper.find('[role="dialog"] [role="alert"]').text()).toContain(
      'That role is still granted to 3 users',
    )
    expect(wrapper.find('[role="dialog"]').exists()).toBe(true)
  })

  it('lists the open tasks when a delete is refused for them, and keeps the role', async () => {
    const refusal =
      '1 open task needs this role to be decided. Deleting the role would leave it offered to ' +
      'nobody, or with a decision nobody could make. It needs to be decided or reassigned first'

    handler = (request) => {
      if (request.method === 'delete') {
        return { status: 409, body: errorBody('ROLE_HAS_OPEN_TASKS', refusal) }
      }

      if (request.url === '/identity/roles/r-2/open-tasks') {
        return {
          status: 200,
          body: listBody([
            {
              id: 't-1',
              taskRef: 'TSK-0001',
              documentNumber: 'PR-2026-0007',
              documentTitle: 'Printer paper',
              currentState: 'APPROVAL',
              status: 'ASSIGNED',
              assigneeUserId: 'u-9',
              assigneeDisplayName: 'Budi Santoso',
              why: 'a decision out of APPROVAL is allowedBy the role',
            },
          ]),
        }
      }

      return request.url === '/identity/permissions'
        ? permissionsReply([readUsers, createUsers])
        : rolesReply([adminRole, clerkRole])
    }

    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'])

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')
    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    // The confirmation gives way to the list: one dialog, and it is the tasks.
    const dialogs = wrapper.findAll('[role="dialog"]')
    expect(dialogs).toHaveLength(1)
    expect(dialogs[0].text()).toContain('Open tasks need Clerk')
    expect(dialogs[0].find('[role="alert"]').text()).toBe(refusal)

    const task = dialogs[0].find('[data-testid="role-open-task"]')
    expect(task.text()).toContain('Printer paper')
    expect(task.text()).toContain('APPROVAL')
    expect(task.find('[data-testid="role-open-task-holder"]').text()).toBe('Budi Santoso')

    // Nothing was deleted, so the roles were not re-read: the row is still there.
    expect(backend.countOf('/identity/roles')).toBe(1)
    expect(rowsOf(wrapper).some((row) => row.text().includes('ROLE-CLERK'))).toBe(true)
  })

  describe('reassigning a listed task (#512)', () => {
    const refusal =
      '1 open task needs this role to be decided. Deleting the role would leave it offered to ' +
      'nobody, or with a decision nobody could make. It needs to be decided or reassigned first'

    const openTask = {
      id: 't-1',
      taskRef: 'TSK-0001',
      documentNumber: 'PR-2026-0007',
      documentTitle: 'Printer paper',
      currentState: 'APPROVAL',
      status: 'CREATED',
      assigneeUserId: null,
      assigneeDisplayName: null,
      why: 'offered to the role, and unclaimed',
    }

    const financeRole: Role = { ...clerkRole, id: 'r-3', roleCode: 'ROLE-FINANCE', name: 'Finance' }

    /** Refuses the delete, and lists the task until it has been reassigned. */
    function blockedBy(): void {
      let reassigned = false

      handler = (request) => {
        if (request.method === 'delete') {
          return { status: 409, body: errorBody('ROLE_HAS_OPEN_TASKS', refusal) }
        }

        if (request.url === '/identity/roles/r-2/open-tasks') {
          return { status: 200, body: listBody(reassigned ? [] : [openTask]) }
        }

        if (request.url === '/workflow/tasks/t-1/reassign') {
          reassigned = true

          return { status: 200, body: itemBody({ id: 't-1', candidateRoleCode: 'ROLE-FINANCE' }) }
        }

        if (request.url === '/identity/users') {
          return { status: 200, body: listBody([]) }
        }

        return request.url === '/identity/permissions'
          ? permissionsReply([readUsers, createUsers])
          : rolesReply([adminRole, clerkRole, financeRole])
      }
    }

    async function refuseDelete(permissions: string[]): Promise<VueWrapper> {
      const wrapper = await mountPage(permissions)

      await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')
      await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
        'click',
      )
      await flushPromises()

      return wrapper
    }

    it('offers no reassign without workflow:task:reassign', async () => {
      blockedBy()

      const wrapper = await refuseDelete(['identity:role:read', 'identity:role:delete'])
      const dialog = wrapper.find('[role="dialog"]')

      expect(dialog.find('[data-testid="role-open-task"]').exists()).toBe(true)
      expect(dialog.findAll('th').map((cell) => cell.text())).not.toContain('Actions')
      expect(buttonLabelled(dialog.findAll('button'), 'Reassign')).toBeUndefined()
    })

    it('reassigns a task from the list, and reads the list again', async () => {
      blockedBy()

      const wrapper = await refuseDelete([
        'identity:role:read',
        'identity:role:delete',
        'workflow:task:reassign',
      ])

      const task = wrapper.find('[data-testid="role-open-task"]')
      await buttonLabelled(task.findAll('button'), 'Reassign')?.trigger('click')
      await flushPromises()

      const reassign = wrapper
        .findAll('[role="dialog"]')
        .find((dialog) => dialog.text().includes('Reassign TSK-0001'))
      expect(reassign).toBeDefined()

      await reassign?.find('#reassign-task-role').setValue('ROLE-FINANCE')
      await reassign?.find('form').trigger('submit')
      await flushPromises()

      expect(
        backend.requests.find((request) => request.url === '/workflow/tasks/t-1/reassign')?.body,
      ).toEqual({ roleCode: 'ROLE-FINANCE' })

      // The reassign dialog closed, and the list was read again: now empty, it
      // says the delete can be tried again.
      const dialogs = wrapper.findAll('[role="dialog"]')
      expect(dialogs).toHaveLength(1)
      expect(backend.countOf('/identity/roles/r-2/open-tasks')).toBe(2)
      expect(dialogs[0].find('[data-testid="role-open-tasks-empty"]').text()).toContain(
        'can be tried again',
      )
    })
  })

  describe('a role nobody holds while open tasks need it (#508)', () => {
    const openTask = {
      id: 't-1',
      taskRef: 'TSK-0001',
      documentNumber: 'PR-2026-0007',
      documentTitle: 'Printer paper',
      currentState: 'APPROVAL',
      status: 'CREATED',
      assigneeUserId: null,
      assigneeDisplayName: null,
      why: 'offered to the role, and unclaimed',
    }

    const financeRole: Role = {
      ...clerkRole,
      id: 'r-3',
      roleCode: 'ROLE-FINANCE',
      name: 'Finance',
      liveHolders: 2,
      openTasks: 0,
    }

    /** The clerk role stranded with one task, until that task is reassigned. */
    function strandedClerk(): void {
      let reassigned = false

      handler = (request) => {
        if (request.url === '/identity/roles/r-2/open-tasks') {
          return { status: 200, body: listBody(reassigned ? [] : [openTask]) }
        }

        if (request.url === '/workflow/tasks/t-1/reassign') {
          reassigned = true

          return { status: 200, body: itemBody({ id: 't-1', candidateRoleCode: 'ROLE-FINANCE' }) }
        }

        if (request.url === '/identity/users') {
          return { status: 200, body: listBody([]) }
        }

        if (request.url === '/identity/permissions') {
          return permissionsReply([readUsers, createUsers])
        }

        return rolesReply([
          { ...adminRole, liveHolders: 1, openTasks: 0 },
          { ...clerkRole, liveHolders: 0, openTasks: reassigned ? 0 : 1 },
          financeRole,
        ])
      }
    }

    const REASSIGNER = ['identity:role:read', 'identity:role:delete', 'workflow:task:reassign']

    function noticesOf(wrapper: VueWrapper): DOMWrapper<Element>[] {
      return wrapper.findAll('[data-testid="role-stranded-tasks"]')
    }

    it('marks only the stranded role, on its row', async () => {
      strandedClerk()

      const wrapper = await mountPage(REASSIGNER)
      const rows = rowsOf(wrapper)

      expect(noticesOf(wrapper)).toHaveLength(1)
      expect(rows[1].find('[data-testid="role-stranded-tasks"]').text()).toBe(
        '1 open task, 0 active holders',
      )
    })

    it('draws nothing without workflow:task:reassign, even were the counts sent', async () => {
      strandedClerk()

      const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'])

      expect(noticesOf(wrapper)).toHaveLength(0)
    })

    it('draws nothing when the server sends no counts', async () => {
      // The default handler's roles carry neither field, as for a caller the
      // server does not tell.
      const wrapper = await mountPage(REASSIGNER)

      expect(noticesOf(wrapper)).toHaveLength(0)
    })

    it('opens the open-task list from the notice, with no delete tried', async () => {
      strandedClerk()

      const wrapper = await mountPage(REASSIGNER)

      await wrapper.find('[data-testid="role-stranded-tasks-open"]').trigger('click')
      await flushPromises()

      const dialogs = wrapper.findAll('[role="dialog"]')
      expect(dialogs).toHaveLength(1)
      expect(dialogs[0].text()).toContain('Open tasks need Clerk')
      // No refusal, since nothing was refused: the dialog says why instead.
      expect(dialogs[0].find('[role="alert"]').exists()).toBe(false)
      expect(dialogs[0].find('[data-testid="role-open-tasks-stranded"]').exists()).toBe(true)
      expect(dialogs[0].find('[data-testid="role-open-task"]').text()).toContain('Printer paper')
      expect(backend.requests.some((request) => request.method === 'delete')).toBe(false)
    })

    it('offers no list to a reassigner who may not delete roles', async () => {
      strandedClerk()

      const wrapper = await mountPage(['identity:role:read', 'workflow:task:reassign'])

      expect(noticesOf(wrapper)).toHaveLength(1)
      expect(wrapper.find('[data-testid="role-stranded-tasks-open"]').exists()).toBe(false)
      expect(wrapper.find('[data-testid="role-stranded-tasks-unlisted"]').exists()).toBe(true)
    })

    it("drops an earlier delete's refusal when the list is opened from the notice", async () => {
      const refusal =
        '1 open task needs this role to be decided. Deleting the role would leave it offered ' +
        'to nobody, or with a decision nobody could make. It needs to be decided or reassigned first'

      strandedClerk()
      const stranded = handler
      handler = (request) =>
        request.method === 'delete' && request.url === '/identity/roles/r-3'
          ? { status: 409, body: errorBody('ROLE_HAS_OPEN_TASKS', refusal) }
          : request.url === '/identity/roles/r-3/open-tasks'
            ? { status: 200, body: listBody([{ ...openTask, id: 't-3', taskRef: 'TSK-0003' }]) }
            : stranded(request)

      const wrapper = await mountPage(REASSIGNER)

      // A refused delete of Finance opens its list, under the refusal.
      await buttonLabelled(rowsOf(wrapper)[2].findAll('button'), 'Delete')?.trigger('click')
      await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
        'click',
      )
      await flushPromises()

      expect(wrapper.find('[role="dialog"] [role="alert"]').text()).toBe(refusal)

      await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Close')?.trigger(
        'click',
      )
      await flushPromises()
      expect(wrapper.find('[role="dialog"]').exists()).toBe(false)

      // Then Clerk's notice: nothing was refused for Clerk, so no refusal shows.
      await wrapper.find('[data-testid="role-stranded-tasks-open"]').trigger('click')
      await flushPromises()

      const dialog = wrapper.find('[role="dialog"]')
      expect(dialog.text()).toContain('Open tasks need Clerk')
      expect(dialog.find('[role="alert"]').exists()).toBe(false)
      expect(dialog.find('[data-testid="role-open-tasks-stranded"]').exists()).toBe(true)
      expect(dialog.text()).not.toContain('decided or reassigned first')
    })

    it('reads the roles again after a reassign, and the notice goes', async () => {
      strandedClerk()

      const wrapper = await mountPage(REASSIGNER)
      const rolesReadBefore = backend.countOf('/identity/roles')

      await wrapper.find('[data-testid="role-stranded-tasks-open"]').trigger('click')
      await flushPromises()

      const task = wrapper.find('[data-testid="role-open-task"]')
      await buttonLabelled(task.findAll('button'), 'Reassign')?.trigger('click')
      await flushPromises()

      const reassign = wrapper
        .findAll('[role="dialog"]')
        .find((dialog) => dialog.text().includes('Reassign TSK-0001'))
      await reassign?.find('#reassign-task-role').setValue('ROLE-FINANCE')
      await reassign?.find('form').trigger('submit')
      await flushPromises()

      expect(
        backend.requests.find((request) => request.url === '/workflow/tasks/t-1/reassign')?.body,
      ).toEqual({ roleCode: 'ROLE-FINANCE' })
      // The reassign dialog reads the roles for its own choices, so count the
      // page's own read: at least one more after the reassign than before it.
      expect(backend.countOf('/identity/roles')).toBeGreaterThan(rolesReadBefore + 1)
      expect(noticesOf(wrapper)).toHaveLength(0)
      expect(wrapper.find('[data-testid="role-open-tasks-empty"]').text()).toBe(
        'No open task needs this role any more.',
      )
    })
  })

  it('keeps a plain conflict in the confirmation and reads no task list', async () => {
    handler = (request) => {
      if (request.method === 'delete') {
        return { status: 409, body: errorBody('CONFLICT', SYSTEM_ROLE_REFUSAL) }
      }

      return request.url === '/identity/permissions'
        ? permissionsReply([readUsers, createUsers])
        : rolesReply([adminRole, clerkRole])
    }

    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'])

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')
    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    // The status is the same 409; the code is what tells the two apart.
    expect(wrapper.find('[role="dialog"]').text()).toContain('Delete role')
    expect(wrapper.find('[role="dialog"] [role="alert"]').text()).toContain(SYSTEM_ROLE_REFUSAL)
    expect(backend.requests.some((request) => request.url.endsWith('/open-tasks'))).toBe(false)
  })

  it("shows a published definition's refusal in the confirmation, as the server wrote it", async () => {
    const refusal =
      'The role is named by a published workflow definition: purchase_approval ' +
      '(Purchase approval), revision 3'

    handler = (request) => {
      if (request.method === 'delete') {
        return { status: 409, body: errorBody('ROLE_NAMED_BY_PUBLISHED_DEFINITION', refusal) }
      }

      return request.url === '/identity/permissions'
        ? permissionsReply([readUsers, createUsers])
        : rolesReply([adminRole, clerkRole])
    }

    const wrapper = await mountPage(['identity:role:read', 'identity:role:delete'])

    await buttonLabelled(rowsOf(wrapper)[1].findAll('button'), 'Delete')?.trigger('click')
    await buttonLabelled(wrapper.find('[role="dialog"]').findAll('button'), 'Delete')?.trigger(
      'click',
    )
    await flushPromises()

    // No open task needs the role, so there is no list to read: the refusal is
    // the whole answer, and it stays beside the button that caused it.
    expect(wrapper.find('[role="dialog"]').text()).toContain('Delete role')
    expect(wrapper.find('[role="dialog"] [role="alert"]').text()).toBe(refusal)
    expect(backend.requests.some((request) => request.url.endsWith('/open-tasks'))).toBe(false)
  })

  it('still lists the roles when the permission catalogue cannot be loaded', async () => {
    handler = (request) =>
      request.url === '/identity/permissions'
        ? {
            status: 500,
            body: errorBody('INTERNAL_ERROR', 'The permission catalogue is unavailable'),
          }
        : rolesReply([adminRole, clerkRole])

    const wrapper = await mountPage(['identity:role:read', 'identity:role:update'])

    // The two loads are independent: losing the catalogue costs the editor its
    // permission picker, not the page its rows.
    expect(rowsOf(wrapper)).toHaveLength(2)
    expect(wrapper.text()).toContain('The permission catalogue could not be loaded')
    expect(wrapper.text()).toContain('The permission catalogue is unavailable')
  })
})
