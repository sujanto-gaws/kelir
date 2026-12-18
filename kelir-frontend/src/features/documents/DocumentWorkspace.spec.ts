import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { createMemoryHistory, createRouter, type Router } from 'vue-router'

import DocumentWorkspace from './DocumentWorkspace.vue'
import {
  errorBody,
  installFakeBackend,
  itemBody,
  type FakeBackendHandle,
  type FakeReply,
  type RecordedRequest,
} from '@/lib/testing/fake-backend'
import { useAuthStore } from '@/stores/auth'
import { ALLOWED_TRANSITIONS } from '@/types/document'
import { type DocumentStatus } from '@kelir/builders/types'

/**
 * The document workspace (#172).
 *
 * **Driven through the real API client** — `fake-backend.ts` replaces the axios
 * adapter and nothing else, so envelope unwrapping, `ApiError` classification
 * and the S10.3 `details` all run for real. A spec that stubbed `getDocument`
 * would be asserting that the workspace calls a function.
 *
 * What is **not** here is whether the backend numbers, validates or refuses
 * correctly: that is `kelir-backend/tests/documents*.rs`. What is here is the
 * workspace's half of AC1–AC4 — the right mode for the status, the refusal
 * reaching the screen, and a tab that says what will fill it.
 */

const blank = { template: '<div />' }

const DOCUMENT_ID = '0199a1a0-0000-7000-8000-0000000000d1'
const FORM_ID = '0199a1a0-0000-7000-8000-0000000000f1'

/** A definition small enough to assert over, carrying one required field. */
const DEFINITION = {
  formId: 'purchase-requisition',
  version: '2.0.1',
  title: 'Purchase requisition',
  components: [
    {
      id: 'subject-field',
      role: 'data',
      type: 'textfield',
      key: 'subject',
      label: 'Subject',
      validation: { type: 'string', required: true, maxLength: 200 },
    },
    {
      id: 'submit-button',
      role: 'action',
      type: 'button',
      label: 'Submit',
      action: 'submit',
    },
  ],
}

function document(overrides: Record<string, unknown> = {}): unknown {
  return {
    id: DOCUMENT_ID,
    documentRef: 'DOC-2026-000001',
    documentNumber: null,
    documentTypeId: '0199a1a0-0000-7000-8000-0000000000t1',
    formId: FORM_ID,
    title: 'Two standing desks',
    status: 'DRAFT',
    priority: 'NORMAL',
    formData: { subject: 'Two standing desks' },
    metadata: {},
    entityType: null,
    entityId: null,
    requestedForDepartmentId: null,
    requestedForFacilityId: null,
    requestedBy: null,
    submittedAt: null,
    createdBy: null,
    createdAt: '2026-08-27T00:00:00Z',
    updatedAt: '2026-08-27T00:00:00Z',
    ...overrides,
  }
}

function form(): unknown {
  return {
    id: FORM_ID,
    formKey: 'purchase-requisition',
    title: 'Purchase requisition',
    revision: 1,
    jfssVersion: '2.0.1',
    status: 'PUBLISHED',
    entityId: null,
    definition: DEFINITION,
    publishedAt: '2026-08-27T00:00:00Z',
    publishedBy: null,
    createdAt: '2026-08-27T00:00:00Z',
    updatedAt: '2026-08-27T00:00:00Z',
  }
}

describe('DocumentWorkspace', () => {
  let backend: FakeBackendHandle
  let router: Router
  let current: Record<string, unknown>
  let onSubmit: (request: RecordedRequest) => FakeReply
  let onUpdate: (request: RecordedRequest) => FakeReply
  let onWorkflow: (request: RecordedRequest) => FakeReply

  beforeEach(() => {
    setActivePinia(createPinia())
    window.localStorage.clear()

    // **Signed in, and with the two workflow reads.** This spec created a store
    // and left it empty, so `auth.can` answered false for everything — which
    // was invisible until the Workflow tab started asking
    // ([#263](https://github.com/sujanto-gaws/kelir/issues/263)). The workflow
    // scenario below is a person reading the steps a process has generated, so
    // the caller it depicts is one who may; an empty store made it a caller who
    // may not, and the test passed anyway because the tab did not ask.
    //
    // Only these two. Every other permission stays denied, so no other
    // assertion here moves.
    useAuthStore().user = {
      id: '0199a1a0-0000-7000-8000-0000000000f8',
      username: 'ani',
      displayName: 'Ani Wijaya',
      email: 'ani@example.com',
      roles: ['APPROVER'],
      permissions: ['workflow:instance:read', 'workflow:task:read'],
    }

    current = document() as Record<string, unknown>

    onSubmit = () => ({
      status: 200,
      body: itemBody({ ...current, status: 'SUBMITTED', documentNumber: 'PR-2026-000001' }),
    })
    onUpdate = () => ({ status: 200, body: itemBody(current) })
    // Nothing is deciding this document unless a test says otherwise, which is
    // the ordinary case: a type that binds no workflow has no process, and the
    // API answers 404. See `the Workflow tab` below.
    onWorkflow = () => ({
      status: 404,
      body: errorBody('NOT_FOUND', 'Workflow instance not found'),
    })

    backend = installFakeBackend((request) => {
      if (request.url.includes('/submission')) {
        return onSubmit(request)
      }

      if (request.url.includes('/workflow')) {
        return onWorkflow(request)
      }

      if (request.url.includes('/status-history')) {
        return {
          status: 200,
          body: itemBody([
            {
              previousStatus: null,
              status: 'DRAFT',
              changedBy: null,
              reason: null,
              changedAt: '2026-08-27T00:00:00Z',
            },
          ]),
        }
      }

      if (request.url.includes('/rad/forms/')) {
        return { status: 200, body: itemBody(form()) }
      }

      if (request.method === 'put') {
        return onUpdate(request)
      }

      return { status: 200, body: itemBody(current) }
    })

    router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: '/documents/:id', name: 'document', component: blank },
        { path: '/documents', name: 'documents', component: blank },
      ],
    })
  })

  afterEach(() => backend.restore())

  async function render(): Promise<VueWrapper> {
    await router.push(`/documents/${DOCUMENT_ID}`)
    await router.isReady()

    const wrapper = mount(DocumentWorkspace, { global: { plugins: [router] } })

    // The document fetch, the form fetch, the history fetch, the engine's
    // dynamic import, and the calculation pass its arrival wakes.
    for (let round = 0; round < 8; round += 1) {
      await flushPromises()
    }

    return wrapper
  }

  it('renders a draft in edit mode', async () => {
    // AC1. The `fieldset` is what closes every control at once, so its
    // `disabled` is the mode.
    const wrapper = await render()

    expect(wrapper.get('[data-testid="document-form"]').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('[data-testid="save-draft"]').exists()).toBe(true)
  })

  it('renders a submitted document in read mode', async () => {
    current = document({ status: 'SUBMITTED', documentNumber: 'PR-2026-000001' }) as Record<
      string,
      unknown
    >

    const wrapper = await render()

    expect(wrapper.get('[data-testid="document-form"]').attributes('disabled')).toBeDefined()
    // And no Save, because there is nothing to save into.
    expect(wrapper.find('[data-testid="save-draft"]').exists()).toBe(false)
  })

  it('shows the status, the number and the reference without opening a tab', async () => {
    // AC2. The things a person opening a document is looking for.
    current = document({ status: 'SUBMITTED', documentNumber: 'PR-2026-000001' }) as Record<
      string,
      unknown
    >

    const wrapper = await render()

    expect(wrapper.get('[data-testid="document-status"]').text()).toBe('Submitted')
    expect(wrapper.get('[data-testid="document-number"]').text()).toBe('PR-2026-000001')
    expect(wrapper.get('[data-testid="document-ref"]').text()).toBe('DOC-2026-000001')
  })

  /**
   * **A long title wraps inside its row; it is never cut** (#1026,
   * NFR-USE-001). The `<h1>` is a flex item, which will not shrink below its
   * longest word, so one unbroken title pushed the page past a tablet's width.
   * jsdom lays nothing out: what is pinned is the pair of classes that lets it
   * shrink and break, and that the whole title is the text. The width itself is
   * `the-shell-and-a-document-fit-a-tablet.spec.ts`'s.
   */
  it('keeps a long unbroken title whole, and lets it wrap inside its row', async () => {
    const title = 'PR-' + 'X'.repeat(160)
    current = document({ title }) as Record<string, unknown>

    const wrapper = await render()
    const heading = wrapper.get('[data-testid="document-title"]')

    expect(heading.element.tagName).toBe('H1')
    expect(heading.text()).toBe(title)
    expect(heading.classes()).toEqual(expect.arrayContaining(['min-w-0', 'wrap-anywhere']))
    expect(heading.classes()).not.toContain('truncate')
  })

  /**
   * **Every tab opens its own panel** (NFR-USE-003, #961 AC5). One list of all
   * six, so a seventh tab added without a panel — or a panel left without an
   * id to find it by — fails here. History keeps `document-history`, the id
   * two e2e specs already read.
   */
  it('opens each of the six tabs onto its own panel, and hides the others', async () => {
    const panels = {
      form: 'panel-form',
      history: 'document-history',
      workflow: 'panel-workflow',
      attachments: 'panel-attachments',
      comments: 'panel-comments',
      activity: 'panel-activity',
    } as const

    const wrapper = await render()

    expect(
      wrapper.findAll('[data-testid^="tab-"]').map((tab) => tab.attributes('data-testid')),
    ).toEqual(Object.keys(panels).map((key) => `tab-${key}`))

    for (const key of Object.keys(panels)) {
      await wrapper.get(`[data-testid="tab-${key}"]`).trigger('click')

      for (const [other, otherPanel] of Object.entries(panels)) {
        // `v-show`'s inline style, read directly: `isVisible()` needs the
        // wrapper attached to a document, and this one is not.
        const style = wrapper.get(`[data-testid="${otherPanel}"]`).attributes('style') ?? ''

        expect(!style.includes('display: none'), `with ${key} open, ${other}'s panel`).toBe(
          other === key,
        )
      }
    }
  })

  it('says a draft has no number yet rather than showing an empty cell', async () => {
    // An empty cell reads as a value that failed to load, which sends somebody
    // looking for a fault that is not there.
    const wrapper = await render()

    expect(wrapper.get('[data-testid="document-number"]').text()).toContain('submitted')
  })

  it('shows the refusal the API returned rather than a generic failure', async () => {
    // AC3, and the case that is easiest to get wrong: a 422 whose details name
    // `documentTypeId` has nothing on the form to attach to, so a workspace
    // that only placed details by `path` would show nothing at all.
    onSubmit = () => ({
      status: 422,
      body: errorBody('VALIDATION_ERROR', 'Validation failed', [
        {
          path: 'documentTypeId',
          rule: 'required',
          code: 'NO_NUMBERING_RULE',
          message:
            'this document type has no active numbering rule, so a number cannot be assigned',
        },
      ]),
    })

    const wrapper = await render()
    await press(wrapper, 'Submit')

    expect(wrapper.get('[data-testid="document-problem"]').text()).toContain('numbering rule')
  })

  it('promises nothing a later phase will fill, because nothing is left to', async () => {
    // AC4 was: neither an empty tab nor a silent one, and every unfilled tab
    // names the phase that fills it. **Phase 6 emptied the list.** Workflow left
    // it in Sprint 10 (#178), attachments in #295 and comments in #296, so the
    // assertion inverts rather than disappears: what this now guards is a
    // placeholder being *added* and left, which is the same defect from the
    // other end.
    //
    // A test whose subjects have all been delivered is a test to rewrite, not
    // to delete — deleting it would retire the guard at the moment the promise
    // it watched was finally kept.
    const wrapper = await render()

    for (const tab of ['attachments', 'comments', 'workflow']) {
      await wrapper.get(`[data-testid="tab-${tab}"]`).trigger('click')

      expect(
        wrapper.find(`[data-testid="panel-${tab}"] [data-testid="empty-tab"]`).exists(),
        `the ${tab} tab still promises a later phase`,
      ).toBe(false)
    }
  })

  it('says so plainly when nothing is deciding the document', async () => {
    // A type that binds no workflow has no process, which is a valid
    // configuration (#187 AC4) rather than a failure — so the panel says it in
    // words. A screen that showed an error here would report a defect on every
    // document of every unrouted type.
    const wrapper = await render()

    await wrapper.get('[data-testid="tab-workflow"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-testid="workflow-none"]').text()).toContain('No approval')
  })

  it('shows the process deciding the document, and the steps it has generated', async () => {
    // #178's seam, from the side a person sees it: the workflow's own name for
    // the state it is in, beside the steps the process has produced.
    onWorkflow = () => ({
      status: 200,
      body: itemBody({
        instance: {
          id: '0199a1a0-0000-7000-8000-0000000000e1',
          instanceRef: 'WFI-2026-000001',
          documentId: DOCUMENT_ID,
          workflowDefinitionId: '0199a1a0-0000-7000-8000-0000000000e2',
          workflowKey: 'purchase_requisition_standard',
          workflowName: 'Standard approval',
          definitionVersion: 1,
          status: 'RUNNING',
          currentState: 'MANAGER_APPROVAL',
          currentStateName: 'Manager approval',
          outcome: null,
          businessKey: 'PR-2026-000001',
          startedBy: null,
          startedAt: '2026-08-28T00:00:00Z',
          completedAt: null,
          variables: [{ key: 'amount', dataType: 'NUMBER', value: 45000000 }],
        },
        tasks: [
          {
            id: '0199a1a0-0000-7000-8000-0000000000e3',
            taskRef: 'TASK-2026-000001',
            workflowInstanceId: '0199a1a0-0000-7000-8000-0000000000e1',
            documentId: DOCUMENT_ID,
            taskDefinitionKey: 'manager_approval',
            taskName: 'Approve the request',
            taskType: 'APPROVAL_TASK',
            status: 'CREATED',
            assigneeUserId: null,
            candidateRoleId: null,
            candidateRoleCode: 'APPROVER',
            candidateDepartmentId: null,
            priority: 'NORMAL',
            dueAt: null,
            action: null,
            completedBy: null,
            completedAt: null,
            createdAt: '2026-08-28T00:00:00Z',
          },
        ],
      }),
    })

    const wrapper = await render()

    await wrapper.get('[data-testid="tab-workflow"]').trigger('click')
    await flushPromises()

    // The definition's own name for the step, not its code: `MANAGER_APPROVAL`
    // is what the database holds and "Manager approval" is what somebody was
    // told to expect.
    expect(wrapper.get('[data-testid="workflow-state"]').text()).toBe('Manager approval')
    expect(wrapper.get('[data-testid="workflow-instance"]').text()).toContain('Standard approval')
    expect(wrapper.get('[data-testid="workflow-task-TASK-2026-000001"]').text()).toContain(
      'Approve the request',
    )
  })

  it('offers only the transitions the backend will accept', async () => {
    // The client's copy of the legality table is advisory — the backend refuses
    // anything it gets wrong — but a button that always 422s is worse than none.
    current = document({ status: 'SUBMITTED', documentNumber: 'PR-2026-000001' }) as Record<
      string,
      unknown
    >

    const wrapper = await render()
    await wrapper.get('[data-testid="tab-history"]').trigger('click')

    for (const status of ALLOWED_TRANSITIONS.SUBMITTED) {
      expect(
        wrapper.find(`[data-testid="transition-${status}"]`).exists(),
        `${status} is offered from SUBMITTED`,
      ).toBe(true)
    }

    // And nothing outside it. COMPLETED from SUBMITTED is the case the backend
    // refuses by name.
    expect(wrapper.find('[data-testid="transition-COMPLETED"]').exists()).toBe(false)
  })

  it('offers no transition out of a terminal status', async () => {
    current = document({ status: 'COMPLETED', documentNumber: 'PR-2026-000001' }) as Record<
      string,
      unknown
    >

    const wrapper = await render()
    await wrapper.get('[data-testid="tab-history"]').trigger('click')

    const terminal: DocumentStatus[] = ['COMPLETED', 'CANCELLED', 'ARCHIVED', 'PENDING_APPROVAL']

    for (const status of terminal) {
      expect(ALLOWED_TRANSITIONS[status]).toEqual([])
    }

    expect(wrapper.findAll('[data-testid^="transition-"]')).toHaveLength(0)
  })

  it('saves the draft before submitting it', async () => {
    // The submit re-evaluates and numbers what is *stored*, so submitting
    // without saving would attach the number to the payload as it was before
    // the last keystroke.
    const wrapper = await render()
    await press(wrapper, 'Submit')

    const calls = backend.requests.map((request) => `${request.method} ${request.url}`)
    const save = calls.findIndex((call) => call === `put /documents/${DOCUMENT_ID}`)
    const submit = calls.findIndex((call) => call.endsWith('/submission'))

    expect(save, 'the draft is saved').toBeGreaterThanOrEqual(0)
    expect(submit, 'the draft is submitted').toBeGreaterThan(save)
  })
})

async function press(wrapper: VueWrapper, label: string): Promise<void> {
  const button = wrapper.findAll('button').find((candidate) => candidate.text() === label)

  expect(button, `the workspace renders a "${label}" button`).toBeTruthy()

  await button!.trigger('click')

  for (let round = 0; round < 4; round += 1) {
    await flushPromises()
  }
}
