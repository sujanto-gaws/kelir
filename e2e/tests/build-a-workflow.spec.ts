import * as os from 'node:os'

import { expect, test, type Page } from '@playwright/test'

import { runSuffix, signInOverApi, type ApiSession } from '../support/api'
import { chooseDocumentType, chooseOption } from '../support/choosers'
import { giveNumberingRule } from '../support/documents'
import { API_PREFIX, credentials } from '../support/env'
import { publishForm, type SeededForm } from '../support/forms'
import { tabTo } from '../support/keyboard'
import { createApprover, type SeededApprover } from '../support/workflow'

/**
 * An administrator builds a workflow in the editor, publishes it and binds it
 * to a document type, and a document is then approved through it from somebody
 * else's inbox (#426 AC6; FR-RAD-009, FR-WF-004/006/013/015, and FR-WF-018
 * for create, edit and publish; deprecate is built, #715, and covered by the
 * Vue specs, not by AC6).
 *
 * **The assertion is not that the editor renders.** It is the rule
 * `build-a-form.spec.ts` follows: *a criterion that says X can is not met by
 * an endpoint*. So this flow ends on **a document status that only the
 * condition authored here could have produced**. The workflow was authored,
 * published and bound in the browser, and `e2e/support/workflow.ts` seeded no
 * definition. That file keeps its API seeding for the other specs, which are
 * about approvals, not about this screen.
 *
 * # The condition decides the final status
 *
 * The approval state gets two `APPROVE` edges:
 *
 * - The starter's edge has no condition, and goes to `COMPLETED`.
 * - The edge built here has `formData.amount > 1000`, and goes to a final
 *   state mapped to `APPROVED`.
 *
 * S7 evaluates conditioned edges first. The document carries 45000, so it ends
 * **Approved**. Had the editor written no condition, S7 would refuse the save,
 * because only one fallback may leave a state on one action. Had it written a
 * wrong condition, or had the engine read it as false, the document would end
 * *Completed*. So a flow asserting only that the document was decided would
 * pass on either.
 *
 * **A second document carries 900, and ends *Completed*.** That proves the
 * other branch: the condition is false at or below the threshold, so the
 * fallback decides. Without it, a condition that held for every document
 * would pass the first leg.
 *
 * # The logic builder is driven by keyboard alone
 *
 * Two criteria #426 inherits from #695's trace:
 *
 * 1. **Keyboard, in a real browser.** #695 proved the keyboard path only in
 *    jsdom, through a helper that performs default key actions. Here the
 *    condition is built with Tab and Shift+Tab, typeahead on a native select,
 *    arrow keys, typing, Enter and Space, and nothing else. Every chooser in
 *    the builder is a native `<select>`, so in Chromium on Windows and Linux,
 *    the platforms this suite runs on, typeahead and arrows commit a choice
 *    without opening a popup. On macOS an arrow opens the popup instead.
 * 2. **The editor's real `v-model`.** The number is typed after the variable,
 *    so every keystroke completes the expression and is written through the
 *    editor's draft. The test asserts that focus and the text survive the
 *    echo. Then an operand is emptied, the editor writes elsewhere, and the
 *    test asserts the unfilled operand is still unfilled: a host that cloned
 *    on write would reload the builder and put the last complete value back.
 *
 * The other fields are filled with ordinary `fill` and `selectOption` calls.
 * Their keyboard paths are the browser's own, and no criterion asks for them.
 *
 * # What is seeded over the API, and why
 *
 * - **The form**, because building one is `build-a-form.spec.ts`'s subject.
 * - **The approver and their role**, because the role screen is
 *   `sign-out-and-the-roles-screen.spec.ts`'s. The role must exist before the
 *   publish, which refuses a definition naming a dead role (**D-111**).
 * - **The numbering rule**, because driving it is
 *   `configure-a-document-type.spec.ts`'s subject.
 *
 * The binding itself is made on the document type screen.
 */
const suffix = runSuffix()

const roleCode = `E2E-BUILT-WF-${suffix}`.toUpperCase()
const workflowKey = `e2e_built_wf_${suffix}`.toLowerCase()
const workflowName = `Built in the browser ${suffix}`
const typeCode = `E2E_BUILT_WF_${suffix}`.toUpperCase()
const title = `Six monitor arms ${suffix}`

const TASK_NAME = 'Approve the requisition'
const BRANCH_STATE = 'Approved above the threshold'
const THRESHOLD = 1000
const AMOUNT = 45_000
/** At or below the threshold, so the condition is false and the fallback decides. */
const SMALL_AMOUNT = 900
const smallTitle = `Two desk lamps ${suffix}`

/**
 * How long a click waits for the request it should send. Bounded below the
 * test's own timeout so that a button that sends nothing fails at its step,
 * naming it, rather than as the whole test running out.
 */
const RESPONSE_TIMEOUT = 15_000

/** What the keyboard builds, as the server must store it. */
const CONDITION = { '>': [{ var: 'formData.amount' }, THRESHOLD] }

/** One number field: the smallest form a condition on `formData.amount` can read. */
const definition = {
  formId: `e2e-built-wf-${suffix}`,
  version: '2.0.1',
  title: 'Purchase requisition',
  components: [
    {
      id: 'amount-field',
      role: 'data',
      type: 'number',
      key: 'amount',
      label: 'Amount',
      validation: { type: 'number', minimum: 0 },
    },
    {
      id: 'submit-button',
      role: 'action',
      type: 'button',
      label: 'Submit request',
      action: 'submit',
    },
  ],
}

let session: ApiSession
let form: SeededForm
let approver: SeededApprover

test.beforeAll(async () => {
  session = await signInOverApi()
  // **The title carries the suffix** (#521): the type screen's chooser picks by
  // label, and a fixed title would match every earlier run's form.
  form = await publishForm(session, definition, `Built workflow requisition ${suffix}`)
  approver = await createApprover(session, roleCode)
})

test.afterAll(async () => {
  await session?.context.dispose()
})

async function signIn(page: Page, username: string, password: string): Promise<void> {
  await page.goto('/login')
  await page.getByLabel('Username or email').fill(username)
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button', { name: 'Sign in' }).click()

  await expect(page).toHaveURL(/\/$/)
}

test('an administrator builds a workflow in the editor, and a document is approved through it', async ({
  browser,
}) => {
  const admin = await browser.newPage()
  const decider = await browser.newPage()

  try {
    const { username, password } = credentials()
    await signIn(admin, username, password)

    // --- The editor is reachable from the navigation -------------------------
    await admin.getByRole('link', { name: 'Workflows' }).click()
    await expect(admin).toHaveURL(/\/admin\/workflows$/)

    await admin.getByTestId('new-workflow').click()
    await expect(admin).toHaveURL(/\/admin\/workflows\/new$/)
    await expect(admin.getByTestId('status')).toHaveText('DRAFT')

    // --- The starter: one approval, approved or rejected ---------------------
    //
    // States 0–2 are PENDING_APPROVAL, COMPLETED and REJECTED, and transitions
    // 1 and 2 are its APPROVE and REJECT. **The deciding role is left blank by
    // design** (`starterDefinition`), so the role fields are filled here.
    await admin.getByTestId('workflow-key').fill(workflowKey)
    await admin.getByTestId('workflow-name').fill(workflowName)

    const approval = admin.getByTestId('state-0')
    await expect(admin.getByTestId('state-code-0')).toHaveValue('PENDING_APPROVAL')
    await approval.getByLabel('Task name').fill(TASK_NAME)
    await admin
      .getByLabel('State PENDING_APPROVAL task assigned to: role code', { exact: true })
      .fill(roleCode)
    await admin.getByLabel('Transition 1 allowed by: role code', { exact: true }).fill(roleCode)
    await admin.getByLabel('Transition 2 allowed by: role code', { exact: true }).fill(roleCode)

    // --- A final state the condition routes to -------------------------------
    await admin.getByTestId('add-state-final').click()
    await expect(admin.getByTestId('state-code-3')).toHaveValue('DONE')
    await admin.getByTestId('state-name-3').fill(BRANCH_STATE)
    await admin.getByTestId('state-3').getByLabel('Document status').selectOption('APPROVED')

    // --- A second APPROVE out of the approval, to that state -----------------
    await approval.getByTestId('add-transition-0').click()
    await expect(admin.getByTestId('transition-2')).toBeVisible()
    await expect(admin.getByLabel('Transition 3: action', { exact: true })).toHaveValue('APPROVE')
    await admin.getByLabel('Transition 3: to', { exact: true }).selectOption('DONE')
    await admin.getByLabel('Transition 3 allowed by: role code', { exact: true }).fill(roleCode)

    // --- Its condition, built by keyboard alone ------------------------------
    //
    // Every control below is named by the builder from the transition's label,
    // so the names are the accessible names a screen reader announces.
    const condition = 'Transition 3 condition'
    const control = (name: string) => admin.getByLabel(`${condition}${name}`, { exact: true })
    const unfilled = admin.getByTestId('unfilled-expressions')

    // The flow starts the keyboard at the control just before the builder, and
    // from there it is Tab.
    await admin.getByTestId('requires-comment-2').focus()
    await tabTo(admin, control(': kind'), { limit: 6 })
    await expect(control(': kind')).toHaveValue('')

    // Typeahead: "c" is *Comparison*. The chooser is replaced by the expression
    // it started, a comparison with both operands unfilled, so focus moves on.
    await admin.keyboard.press('c')
    await expect(control(': operator')).toHaveValue('===')
    await expect(control(', operand 1: kind')).toHaveValue('')
    await expect(control(', operand 2: kind')).toHaveValue('')
    // The editor hears that the expression is incomplete.
    await expect(unfilled).toContainText('1 expression has an operand not filled in')

    // Arrows: *is* → *is not* → *equals (loose)* → *not equal (loose)* →
    // *greater than*. Each arrow commits a choice, and focus stays on it.
    await tabTo(admin, control(': operator'))
    for (let step = 0; step < 4; step += 1) {
      await admin.keyboard.press('ArrowDown')
    }
    await expect(control(': operator')).toHaveValue('>')
    await expect(control(': operator')).toBeFocused()

    // Operand 1: a variable, typed as a path. The editor cannot list a form's
    // fields, so `formData.<key>` is typed and counts as offered (User Manual
    // §10.6). The tab order inside the operand is fixed, so each stop is
    // asserted.
    await tabTo(admin, control(', operand 1: kind'))
    await admin.keyboard.press('v')
    await expect(control(', operand 1: kind')).toHaveValue('var')
    await expect(control(', operand 1: kind')).toBeFocused()

    await admin.keyboard.press('Tab')
    await expect(control(', operand 1: variable')).toBeFocused()
    await admin.keyboard.press('Tab')
    await expect(control(', operand 1: variable path')).toBeFocused()

    await admin.keyboard.type('formData.amount')
    await expect(control(', operand 1: variable path')).toHaveValue('formData.amount')
    await expect(control(', operand 1: variable path')).toBeFocused()
    await expect(
      admin.getByTestId('transition-2-detail').getByText('Not in the offered variables'),
    ).toHaveCount(0)

    // Operand 2: a number. "nu" is *Number*, not *Not*.
    await admin.keyboard.press('Tab')
    await expect(control(', operand 2: kind')).toBeFocused()
    await admin.keyboard.type('nu')
    await expect(control(', operand 2: kind')).toHaveValue('number')

    await admin.keyboard.press('Tab')
    const number = control(', operand 2: number')
    await expect(number).toBeFocused()

    // **Through the editor's v-model** (#695, criterion 1). The first digit
    // completes the expression, so each of the four keystrokes is emitted,
    // written to the editor's draft and handed back. A builder that took its own
    // echo for a new value would rebuild its controls under the cursor: focus
    // would leave the field and the text would lose digits.
    await admin.keyboard.type(String(THRESHOLD))
    await expect(number).toHaveValue(String(THRESHOLD))
    await expect(number).toBeFocused()
    await expect(control(', operand 1: variable path')).toHaveValue('formData.amount')
    await expect(unfilled).toHaveCount(0)

    // **An unfilled operand survives a write elsewhere.** Emptying the number
    // leaves the editor holding the last complete expression, `> 1`. The
    // description is then typed, which writes a new draft. An editor that
    // cloned on write would hand the builder an equal copy of what it last
    // emitted, and the builder would reload it and put the 1 back.
    for (let digit = 0; digit < String(THRESHOLD).length; digit += 1) {
      await admin.keyboard.press('Backspace')
    }
    await expect(number).toHaveValue('')
    await expect(unfilled).toContainText('1 expression has an operand not filled in')

    await admin.getByLabel('Description', { exact: true }).fill('Built by #426 AC6.')

    await expect(number).toHaveValue('')
    await expect(unfilled).toContainText('1 expression has an operand not filled in')
    await expect(control(', operand 1: variable path')).toHaveValue('formData.amount')
    await expect(control(': operator')).toHaveValue('>')

    // And back into the builder by Tab, to finish it.
    await tabTo(admin, number, { limit: 80 })
    await admin.keyboard.type(String(THRESHOLD))
    await expect(unfilled).toHaveCount(0)

    // Enter collapses the expression to its summary, and Space opens it again.
    const collapse = admin.getByRole('button', { name: `Collapse ${condition}`, exact: true })
    const expand = admin.getByRole('button', { name: `Expand ${condition}`, exact: true })

    await tabTo(admin, collapse, { backward: true })
    await admin.keyboard.press('Enter')
    await expect(expand).toBeFocused()
    await expect(expand).toHaveAttribute('aria-expanded', 'false')
    await expect(admin.getByTestId('transition-2-detail')).toContainText(
      `(formData.amount > ${THRESHOLD})`,
    )

    await admin.keyboard.press('Space')
    await expect(collapse).toBeFocused()
    await expect(number).toBeVisible()

    // --- Save: what the server stored is what was built ----------------------
    //
    // The save's response names what was stored, which is a stronger claim than
    // the notice. It is a check of the editor's write, not of a list: README
    // rule 2's assertion that matters is the final status, in the browser.
    const created = admin.waitForResponse(
      (response) =>
        response.request().method() === 'POST' &&
        new URL(response.url()).pathname === `${API_PREFIX}/workflow/definitions`,
      { timeout: RESPONSE_TIMEOUT },
    )
    await admin.getByTestId('save-workflow').click()

    const createdResponse = await created
    expect(createdResponse.status(), await createdResponse.text()).toBe(201)
    const stored = (
      (await createdResponse.json()) as {
        data: {
          id: string
          version: number
          definition: { transitions: { condition?: unknown }[] }
        }
      }
    ).data
    expect(stored.definition.transitions[2]?.condition).toEqual(CONDITION)

    await expect(admin).toHaveURL(new RegExp(`/admin/workflows/${stored.id}$`))
    await expect(admin.getByTestId('notice')).toContainText('what the server stored')
    // The editor reloads from the stored definition, and the builder draws it.
    await expect(control(': operator')).toHaveValue('>')
    await expect(control(', operand 1: variable path')).toHaveValue('formData.amount')
    await expect(control(', operand 2: number')).toHaveValue(String(THRESHOLD))

    // --- Publish -------------------------------------------------------------
    //
    // Nothing is unsaved, so the button says *Publish*, not *Save and publish*.
    const publishButton = admin.getByTestId('publish-workflow')
    await expect(publishButton).toHaveText('Publish')

    const published = admin.waitForResponse(
      (response) =>
        response.request().method() === 'POST' &&
        new URL(response.url()).pathname ===
          `${API_PREFIX}/workflow/definitions/${stored.id}/publication`,
      { timeout: RESPONSE_TIMEOUT },
    )
    await publishButton.click()

    const publishedResponse = await published
    expect(publishedResponse.status(), await publishedResponse.text()).toBe(200)

    // AC5's side of it: a published revision is read-only, and says so.
    await expect(admin.getByTestId('status')).toHaveText('ACTIVE')
    await expect(admin.getByTestId('published-notice')).toBeVisible()
    await expect(admin.getByTestId('save-workflow')).toHaveCount(0)
    await expect(admin.getByTestId('new-revision')).toBeVisible()

    // --- Bind it to a document type, on the type screen ----------------------
    await admin.getByRole('link', { name: 'Document Types' }).click()
    await expect(admin).toHaveURL(/\/admin\/document-types$/)
    await admin.getByTestId('new-document-type').click()
    await expect(admin.getByTestId('document-type-dialog')).toBeVisible()

    await admin.getByTestId('type-code').fill(typeCode)
    await admin.getByTestId('type-name').fill(`Built workflow requisition ${suffix}`)
    await chooseOption(admin, 'type-form', form.formKey, `${form.title} (r1)`)
    // The chooser offers only published revisions, and is searched by this
    // run's key, so the option is this run's workflow and no other (#521).
    await chooseOption(admin, 'type-workflow', workflowKey, `${workflowName} (r${stored.version})`)
    await admin.getByTestId('type-status').selectOption('ACTIVE')

    // **Confirmed by the response, not by the row** (#503, #521): it names the
    // workflow bound, which is this run's revision and not merely a workflow.
    const typeCreated = admin.waitForResponse(
      (response) =>
        response.request().method() === 'POST' &&
        new URL(response.url()).pathname === `${API_PREFIX}/document-types`,
      { timeout: RESPONSE_TIMEOUT },
    )
    await admin.getByTestId('save-document-type').click()

    const typeResponse = await typeCreated
    expect(typeResponse.status(), await typeResponse.text()).toBe(201)
    const type = (
      (await typeResponse.json()) as {
        data: {
          id: string
          typeCode: string
          formId: string
          workflows: { workflowDefinitionId: string }[]
        }
      }
    ).data
    expect(type.typeCode).toBe(typeCode)
    expect(type.formId).toBe(form.id)
    expect(type.workflows.map((binding) => binding.workflowDefinitionId)).toEqual([stored.id])
    await expect(admin.getByTestId('document-type-dialog')).toBeHidden()

    await giveNumberingRule(session, type.id, `WF-${suffix}-{sequence}`)

    // --- A document of that type is submitted --------------------------------
    await admin.goto('/documents/new')
    await chooseDocumentType(admin, typeCode)
    await admin.getByTestId('new-document-title').fill(title)
    await admin.getByTestId('create-document').click()

    await expect(admin).toHaveURL(/\/documents\/[0-9a-f-]{36}$/)
    await expect(admin.getByTestId('document-status')).toHaveText('Draft')
    const documentUrl = admin.url()

    await admin.locator('#jfss-amount-field').fill(String(AMOUNT))
    await admin.getByRole('button', { name: 'Submit request' }).click()

    // The initial state maps to PENDING_APPROVAL, so that is the status a
    // submit leaves: the built workflow started.
    await expect(admin.getByTestId('document-status')).toHaveText('Pending approval')
    await expect(admin.getByTestId('document-number')).toContainText(`WF-${suffix}-`)
    const documentNumber = (await admin.getByTestId('document-number').textContent())?.trim() ?? ''

    await admin.getByTestId('tab-workflow').click()
    await expect(admin.getByTestId('workflow-instance')).toContainText(workflowName)
    await expect(admin.getByTestId('workflow-state')).toHaveText('Pending approval')
    await expect(admin.getByTestId('workflow-tasks')).toContainText(TASK_NAME)

    // --- Somebody else approves it from their inbox --------------------------
    //
    // The approver holds only this run's role, so their inbox holds only this
    // run's task.
    await signIn(decider, approver.username, approver.password)
    await decider.goto('/tasks')

    const row = decider.getByRole('row').filter({ hasText: documentNumber })
    await expect(row).toHaveCount(1)
    await row.getByRole('button', { name: 'Open' }).click()

    await expect(decider.getByTestId('task-name')).toHaveText(TASK_NAME)
    await expect(decider.getByTestId('task-document')).toContainText(title)

    // Two APPROVE edges leave the state, so the engine chooses the target and
    // the button names the verb alone (#271).
    const approve = decider.getByTestId('decide-APPROVE')
    await expect(approve).toContainText('Approve')
    await expect(approve).not.toContainText('→')
    await approve.click()

    await expect(decider.getByTestId('task-notice')).toContainText('The document is now Approved')
    await expect(decider.getByTestId('task-decided')).toContainText('has been decided')

    // --- **The assertion AC6 rests on** --------------------------------------
    //
    // Approved, by the conditioned edge, and not Completed, by the fallback.
    // The requester did nothing: the page is reloaded, not acted on.
    await admin.goto(documentUrl)

    await expect(admin.getByTestId('document-status')).toHaveText('Approved')

    await admin.getByTestId('tab-workflow').click()
    await expect(admin.getByTestId('workflow-state')).toHaveText(BRANCH_STATE)

    const history = admin.getByTestId('workflow-history')
    await expect(history).toContainText('PENDING_APPROVAL')
    await expect(history).toContainText('APPROVE')
    await expect(history).toContainText(approver.username)

    // --- **And the other branch: at or below the threshold, the fallback** ----
    //
    // The same type and workflow, and 900. The condition is false, so the
    // unconditioned edge is taken and the document ends *Completed*.
    await admin.goto('/documents/new')
    await chooseDocumentType(admin, typeCode)
    await admin.getByTestId('new-document-title').fill(smallTitle)
    await admin.getByTestId('create-document').click()

    await expect(admin).toHaveURL(/\/documents\/[0-9a-f-]{36}$/)
    const smallUrl = admin.url()

    await admin.locator('#jfss-amount-field').fill(String(SMALL_AMOUNT))
    await admin.getByRole('button', { name: 'Submit request' }).click()

    await expect(admin.getByTestId('document-status')).toHaveText('Pending approval')
    await expect(admin.getByTestId('document-number')).toContainText(`WF-${suffix}-`)
    const smallNumber = (await admin.getByTestId('document-number').textContent())?.trim() ?? ''

    await decider.goto('/tasks')

    const smallRow = decider.getByRole('row').filter({ hasText: smallNumber })
    await expect(smallRow).toHaveCount(1)
    await smallRow.getByRole('button', { name: 'Open' }).click()

    await expect(decider.getByTestId('task-document')).toContainText(smallTitle)
    await decider.getByTestId('decide-APPROVE').click()

    await expect(decider.getByTestId('task-notice')).toContainText('The document is now Completed')

    // Reloaded, not acted on, as above.
    await admin.goto(smallUrl)

    await expect(admin.getByTestId('document-status')).toHaveText('Completed')

    await admin.getByTestId('tab-workflow').click()
    await expect(admin.getByTestId('workflow-state')).toHaveText('Completed')
  } finally {
    await admin.close()
    await decider.close()
  }
})

// ---------------------------------------------------------------------------
// #721: the graph's ceiling, in Chromium — timed under it, declined above it
// ---------------------------------------------------------------------------

/**
 * The read-only graph lays a definition out with dagre, synchronously, on the
 * main thread (ADR-0046 §3.3). #772 measured that here at five sizes, and the
 * product owner chose the remedy on its numbers (#721, 2026-10-26): **a
 * ceiling of 80 states or 240 transitions, whichever is reached first**. Above
 * it the *Graph* tab lays nothing out and says so in a sentence, and the editor
 * does not fetch the graph's chunk at all. This test holds both sides of it in
 * a real browser, and ~~still asserts nothing about time~~ asserts no time about
 * the graph (restated 2026-11-09).
 *
 * - **At 20, 40 and 80 states the layout is timed, as #772 timed it.** All
 *   three are at or under the ceiling on both counts (80 states and 232
 *   transitions is the largest), so they are still laid out, and 80 pins the
 *   boundary's lower side from the inside.
 * - **At 150 and 300 states the decline is asserted, and nothing is timed.**
 *   Both are above on both counts (442 and 892 transitions). They are no longer
 *   laid out, so there is no layout to time: what they cost before the ceiling
 *   (7.6 s and 45 s on the laptop, #772) is what the ceiling removed, and most
 *   of what #772 added to the `End-to-end (browser)` job. Each asserts the
 *   sentence with its seeded counts, no graph and no caption, and **no file
 *   under `/assets/` requested after the click**: the chunk holding dagre and
 *   Vue Flow is not fetched for a draft it would not draw (#721 AC3).
 * - **At 150 and 300 states the list is timed, and its targets asserted**
 *   (#800, AC-38-7). Both are above the list's threshold of 40 states or 112
 *   transitions, so each state's body is drawn only once it is opened.
 *   `measureList` logs a `#800 editor` line and asserts AC-38-2 on the page
 *   clock: the load, the DOM nodes, the tab switch each way, and opening one
 *   state.
 *
 * # What the timed number is, and what it is not
 *
 * **Wall time from the click on *Graph* to the caption**, taken with
 * `performance.now()` in the page: a capture listener stamps the click and a
 * `MutationObserver` stamps the caption showing this draft's counts. In that
 * window run dagre's layout **and** Vue Flow's first render of the nodes and
 * edges, in one synchronous render: `WorkflowGraph.vue` reads the layout while
 * it builds the nodes it hands Vue Flow, and draws the caption in the same
 * pass. Dagre alone cannot be timed without instrumenting the product.
 *
 * Beside it, **the long tasks that overlap the window**: their summed
 * duration, their count and the longest. A long task is 50 ms or more of main
 * thread the page could not answer input in, so the longest is how long the
 * tab froze. Then the long tasks **after** the caption until the page is quiet,
 * which is Vue Flow measuring the nodes, drawing the edges and fitting the
 * view. Recorded, not asserted.
 *
 * # The shape, and why it is not quite `large()`'s
 *
 * `workflowGraph.shapes.spec.ts`'s `large()`: steps approving forward, each
 * step after the first returning to the first step and rejecting to one final
 * `REJECTED` state. **A draft save refuses that shape**: the save runs the
 * structural rules, S9 among them, and `large()` maps no state to `COMPLETED`
 * or `CANCELLED`. Posted on 2026-10-22, it came back `422` `S9`
 * `NO_TERMINAL_STATUS`. So the last step approves into a final `COMPLETED`
 * state, and N states are N−2 steps, `REJECTED` and `COMPLETED`, with 3N−8
 * transitions. The counts are read from the definition built, and logged
 * beside each size. Every edge names the first test's role in `allowedBy` (S5)
 * and every step offers its task to it; a draft is never published, so the
 * role check at publish (D-111) does not apply.
 *
 * # One layout per timed size, and the chunk already fetched
 *
 * One page, so one browser context, throughout. The *Graph* tab is opened
 * once on the smallest draft first, which fetches the graph's lazy chunk
 * (ADR-0046); that open is logged as a warm-up and is not a timed size. Each
 * size is then a fresh page load with the tab closed, smallest to largest.
 *
 * **A fresh load did not keep the chunk warm by itself.** The release stack
 * served the bundle with no `Cache-Control` until #771, so Chromium held the
 * chunk only as long as its heuristic freshness lasted, and then asked for it
 * again on the click. The stack now marks a hashed file immutable for a year;
 * the preload below is kept, so the timed window does not depend on what the
 * browser's cache holds. The warm-up records which files the click fetched,
 * and each **timed** load is given them before its click: the scripts as
 * `modulepreload`, which puts them in the page's module map where the click's
 * `import()` finds them, and the stylesheet as a stylesheet. The test then
 * asserts that nothing was fetched inside the timed window, so a cold chunk
 * fails the measurement rather than joining it. **The declined sizes are not
 * given the chunk**: a fresh load has an empty module map, so a page that
 * reached for the graph would have to request it, and the test asserts it did
 * not.
 *
 * # Chromium only, on the engine (#1033)
 *
 * **The limits stay a Chromium measurement.** #772 and #800 measured them in
 * Chromium, and the DOM nodes are counted over CDP, which Firefox does not
 * have. So the test skips itself when `browserName` is not `chromium`, keyed
 * on the engine and not the project, and the `chrome` and `edge` projects,
 * which are Chromium, still run it. Calibrating limits for Firefox would be an
 * issue of its own (product owner, 2026-12-11).
 */
const TIMED_SIZES = [20, 40, 80] as const

/** Above the ceiling on both counts: declined, and not timed. */
const DECLINED_SIZES = [150, 300] as const

/**
 * The ceiling as the reader is told it, **written here and not imported**:
 * `WORKFLOW_GRAPH_CEILING` is the product's, and a spec that read it would
 * move with it. A ceiling moved in the product fails the sentence below, and
 * the sizes' sides are checked against these numbers before anything is
 * clicked, so a change to the seeded shape cannot carry a size across unseen.
 */
const CEILING = { states: 80, transitions: 240 } as const

/**
 * The test's own timeout, above the config's 60 s. ~~**About twice the whole
 * test as last measured**: 2.3 min on the laptop on 2026-10-27, loaded by a
 * `cargo` build beside it, so a slow figure. Nearly all of it is the six
 * editor loads (`EDITOR_TIMEOUT`) and the waits for quiet around the timed
 * layouts~~ **About six times the whole test as last measured** (restated
 * 2026-11-09, #800): 20.5 s on the i5-12450H laptop, unloaded, now that no
 * editor load takes more than a second. Most of it is the waits for quiet
 * around the timed layouts; no layout above 80 states is left in it. #772's
 * ten minutes held a 45 s layout at 300 states, which the ceiling removed
 * (#721 AC9). The 300-state round trip uses it too, and took 2.7 s.
 */
const LAYOUT_TEST_TIMEOUT = 2 * 60_000

/**
 * The wait for the caption, explicit because the config's 15 s `expect`
 * timeout would otherwise govern it. **Ten times the slowest layout still
 * timed**: 80 states, 2.0 s at worst of five on the laptop (#772; its median
 * 1.9 s, CI's runner 0.89 s). #772's one outlier was 2.7 times its median, at
 * 150 states, which ten times leaves room for.
 */
const CAPTION_TIMEOUT = 20_000

/**
 * ~~Loading the editor on a draft lists every state, and the 300-state draft is
 * still loaded to see its decline, so this is the slowest step left. **About
 * 3.4 times the slowest such load measured**: 19.9–26.5 s by Playwright's
 * clock on the laptop on 2026-10-27, loaded by a `cargo` build beside it, and
 * 22.9 s in the whole suite on four pinned threads in Linux.~~ **The editor's
 * load is no longer the slowest step** (restated 2026-11-09, #800): above 40
 * states or 112 transitions the list draws each state's header and draws its
 * body only when the state is opened, so the 300-state draft loads in 0.47 s
 * by Playwright's clock (median of five on the i5-12450H laptop, unloaded;
 * 16.3 s before), and the slowest load left is the 40-state draft, drawn whole,
 * at 0.71 s at worst. The slowest step left is the 80-state layout
 * (`CAPTION_TIMEOUT`). **The config's 15 s `expect` timeout, about 20 times
 * that load**, so no wait here is tighter than an ordinary assertion's. The
 * 57–66 s loads of the 150-state draft seen before `whenPresent` were
 * Playwright's failure snapshot, not the editor (see `whenPresent`). Every
 * load logs a `#721 editor:` line, so the next reading of this figure is in
 * the run's own log. It also bounds the waits for quiet, which follow loads no
 * larger than 80 states.
 */
const EDITOR_TIMEOUT = 15_000

/** How long without a long task counts as quiet: before the click, and after the caption. */
const QUIET_MS = 1_500

/** The fixed tail of the caption `WorkflowGraph.vue` draws. */
const CAPTION_TAIL = '. Read-only: change the workflow in the list.'

/** A seeded draft, with the counts read from the definition that was posted. */
interface LayoutDraft {
  readonly id: string
  readonly workflowKey: string
  readonly size: number
  readonly states: number
  readonly transitions: number
}

/** What the page records. Stamps are `performance.now()`, in milliseconds. */
interface LayoutProbe {
  clickAt: number | null
  captionAt: number | null
  frameAt: number | null
  longTasks: { start: number; duration: number }[]
}

type ProbedWindow = Window & { __layoutProbe?: LayoutProbe }

/** The approval chain at `size` states, as described in the test's header. */
function approvalChain(size: number, workflowKey: string) {
  const steps = Array.from({ length: size - 2 }, (_, at) => `STEP_${at}`)
  const allowedBy = `ROLE:${roleCode}`

  const states: Record<string, unknown>[] = steps.map((code, at) => ({
    code,
    name: `Approval step ${at + 1}`,
    mapsToDocumentStatus: 'PENDING_APPROVAL',
    task: {
      taskDefinitionKey: `step_${at}`,
      taskName: `Approve at step ${at + 1}`,
      assignment: { assigneeType: 'ROLE', roleCode },
    },
  }))
  states.push(
    { code: 'REJECTED', name: 'Rejected', mapsToDocumentStatus: 'REJECTED', isFinal: true },
    // What S9 needs and `large()` lacks: the chain approves into it.
    { code: 'COMPLETED', name: 'Completed', mapsToDocumentStatus: 'COMPLETED', isFinal: true },
  )

  const transitions: Record<string, unknown>[] = []
  steps.forEach((code, at) => {
    transitions.push({ from: code, to: steps[at + 1] ?? 'COMPLETED', action: 'APPROVE', allowedBy })

    if (at > 0) {
      transitions.push(
        { from: code, to: steps[0], action: 'RETURN', allowedBy },
        { from: code, to: 'REJECTED', action: 'REJECT', allowedBy },
      )
    }
  })

  return {
    workflowKey,
    version: '1.0.0',
    name: `Layout at ${size} states ${suffix}`,
    initialState: steps[0],
    states,
    transitions,
  }
}

/** Posts one draft. Saved, never published. */
async function seedLayoutDraft(size: number, use = 'layout'): Promise<LayoutDraft> {
  const workflowKey = `e2e_${use}_${size}_${suffix}`.toLowerCase()
  const definition = approvalChain(size, workflowKey)

  const created = await session.context.post(`${API_PREFIX}/workflow/definitions`, {
    data: { workflowKey, name: definition.name, definition },
  })

  expect(
    created.ok(),
    `seeding the ${size}-state draft failed: ${created.status()} ${await created.text()}`,
  ).toBeTruthy()

  return {
    id: ((await created.json()) as { data: { id: string } }).data.id,
    workflowKey,
    size,
    states: definition.states.length,
    transitions: definition.transitions.length,
  }
}

/** Whether a draft is above the ceiling: either count alone, strictly above. */
function isAboveCeiling(draft: LayoutDraft): boolean {
  return draft.states > CEILING.states || draft.transitions > CEILING.transitions
}

function captionOf(draft: LayoutDraft): string {
  return `${draft.states} states, ${draft.transitions} transitions${CAPTION_TAIL}`
}

/**
 * The sentence the *Graph* tab shows above the ceiling (#721 AC5). Every code
 * the chain names is declared, so no `(N not declared)` follows the states.
 */
function declineOf(draft: LayoutDraft): string {
  return (
    `This workflow has ${draft.states} states and ${draft.transitions} transitions. ` +
    `The graph shows up to ${CEILING.states} states or ${CEILING.transitions} transitions, ` +
    'whichever is reached first, so it is not drawn. ' +
    'Use the List tab to read and change the workflow.'
  )
}

/**
 * Waits until an element with this test id is in the page, **by the browser's
 * own `querySelector`, and only then lets an `expect` read it.**
 *
 * **Why not `expect(locator)` alone, on these pages** (#801's first CI run).
 * Each poll of a locator `expect` that does not match takes an ARIA snapshot
 * for the failure message, and one whose element is not found yet takes it of
 * the whole `document.body` (`ariaSnapshotForExpectFailure`, Playwright
 * 1.62). A poll that misses while the editor is still loading, and whose
 * snapshot then runs once the list is drawn, walks the whole list computing
 * an accessible name for every element. Profiled on a 4-thread Linux run of
 * the whole suite, that was 48.8 s of a 55.8 s wait at 150 states; at 300
 * states (3.5 million DOM nodes) it held the page for the rest of the test, so
 * the `expect` failed with *element(s) not found* on an editor already drawn,
 * and the page could not even be closed. **This wait never snapshots**, and
 * the `expect` after it finds its element on the first poll; if the value is
 * wrong, its snapshot is of that one element.
 */
async function whenPresent(page: Page, testId: string, timeout: number): Promise<void> {
  await page.waitForFunction(
    (id) => document.querySelector(`[data-testid="${id}"]`) !== null,
    testId,
    { timeout, polling: 250 },
  )
}

/**
 * A fresh load of the editor on a draft, with every state listed and the graph
 * closed. Returns how long that took, by Playwright's clock, from the
 * navigation to the last state listed: the figure `EDITOR_TIMEOUT` is sized on.
 *
 * The last state's row is waited for first (`whenPresent`): the starter
 * definition the page holds while loading has no row of that index, so it is
 * there only once this draft is drawn.
 *
 * **It reads the last state's header, not its code input** (#800): above 40
 * states or 112 transitions the list draws each state's body only once the
 * state is opened, so the input is not there. The header's heading carries the
 * code at every size.
 */
async function openEditor(page: Page, draft: LayoutDraft): Promise<EditorLoad> {
  const last = `state-${draft.states - 1}`

  // The page clock (#800): stamped where the last state's header is inserted,
  // and again two animation frames later, once it has been laid out and painted.
  await page.addInitScript((testId: string) => {
    const stamps = ((window as EditorProbedWindow).__editorProbe ??= {})
    const watcher = new MutationObserver(() => {
      if (document.querySelector(`[data-testid="${testId}"]`)) {
        watcher.disconnect()
        requestAnimationFrame(() =>
          requestAnimationFrame(() => {
            stamps[testId] = performance.now()
          }),
        )
      }
    })
    watcher.observe(document, { childList: true, subtree: true })
  }, last)

  const start = Date.now()

  await page.goto(`/admin/workflows/${draft.id}`)

  await whenPresent(page, `state-${draft.states - 1}`, EDITOR_TIMEOUT)
  await expect(page.getByTestId('workflow-key')).toHaveValue(draft.workflowKey)
  await expect(
    page.getByTestId(`state-${draft.states - 1}`).getByRole('heading', { level: 4 }),
  ).toHaveText('COMPLETED')

  const loadMs = Date.now() - start

  await expect(page.getByTestId('workflow-graph')).toHaveCount(0)
  record(
    '#721 editor',
    `#721 editor: size=${draft.size} states=${draft.states} transitions=${draft.transitions} ` +
      `load_ms=${loadMs} (Playwright clock)`,
  )

  await page.waitForFunction(
    (testId) => typeof (window as EditorProbedWindow).__editorProbe?.[testId] === 'number',
    last,
    { timeout: EDITOR_TIMEOUT },
  )
  const paintedMs = await page.evaluate(
    (testId) => Math.round((window as EditorProbedWindow).__editorProbe?.[testId] ?? Number.NaN),
    last,
  )

  return { loadMs, paintedMs }
}

/** An editor load, by Playwright's clock and by the page's (#800). */
interface EditorLoad {
  readonly loadMs: number
  /** From the navigation to two frames after the last state's header is inserted. */
  readonly paintedMs: number
}

type EditorProbedWindow = Window & { __editorProbe?: Record<string, number> }

/**
 * AC-38-2's targets for a draft above the list's threshold (#800, amended on
 * the issue 2026-11-09), read on the page clock and asserted as written. **The
 * margin is in the targets themselves**, as `EDITOR_TIMEOUT`'s is in its
 * multiple: each is at least 6.8 times the slowest figure measured after the
 * change on the i5-12450H laptop, unloaded, five runs each (300 states: load
 * 191 ms, Graph back to List 49 ms, opening state 250 34 ms; 150 states: load
 * 159 ms, opening state 125 44 ms). The node counts are exact for the seeded
 * shape: 21,695 at 150 states and 42,245 at 300.
 */
const LIST_TARGETS: Record<number, { loadMs: number; nodes: number }> = {
  150: { loadMs: 1_500, nodes: 150_000 },
  300: { loadMs: 3_000, nodes: 300_000 },
}
const SWITCH_TARGET_MS = 1_000
const OPEN_TARGET_MS = 300

/**
 * Times the list above its threshold on the page clock, and asserts AC-38-2;
 * returns the `#800 editor` line. Called after `checkDecline`, so the *Graph*
 * tab is showing.
 *
 * - **DOM nodes** by CDP `Memory.getDOMCounters`, the counter #800 used, read
 *   on the load as drawn, before any state is opened.
 * - **The tab switch each way**, from a click dispatched in the page to two
 *   frames after it: *Graph back to List* first, then *List to Graph*, then
 *   back to the list. The click is the page's own, not Playwright's, whose
 *   actionability checks walk the page (#800).
 * - **Opening one state**, five sixths of the way down, from the click on its
 *   header to two frames after, its transitions drawn.
 */
async function measureList(page: Page, draft: LayoutDraft, load: EditorLoad, nodes: number) {
  const timeClick = (testId: string) =>
    page.evaluate(async (id) => {
      const frame = () => new Promise<number>((done) => requestAnimationFrame(() => done(0)))
      const start = performance.now()
      ;(document.querySelector(`[data-testid="${id}"]`) as HTMLElement).click()
      await frame()
      await frame()

      return Math.round(performance.now() - start)
    }, testId)

  const toListMs = await timeClick('view-list')
  await expect(page.locator('#workflow-view-list')).toBeVisible()
  const toGraphMs = await timeClick('view-graph')
  await expect(page.getByTestId('workflow-graph-declined')).toBeVisible()
  await timeClick('view-list')

  const opened = Math.floor((draft.states * 5) / 6)
  const openMs = await timeClick(`open-state-${opened}`)
  const card = page.getByTestId(`state-${opened}`)
  await expect(page.getByTestId(`open-state-${opened}`)).toHaveAttribute('aria-expanded', 'true')
  await expect(card.locator('[data-testid^="transition-"][data-testid$="-detail"]')).toHaveCount(3)

  const line = [
    `#800 editor: size=${draft.size}`,
    `states=${draft.states}`,
    `transitions=${draft.transitions}`,
    `load_ms=${load.loadMs}`,
    `page_ms=${load.paintedMs}`,
    `dom_nodes=${nodes}`,
    `to_graph_ms=${toGraphMs}`,
    `to_list_ms=${toListMs}`,
    `open_state=${opened}`,
    `open_ms=${openMs}`,
    '(page clock but load_ms)',
  ].join(' ')

  const target = LIST_TARGETS[draft.size]
  expect(load.paintedMs, `${line}: the load`).toBeLessThanOrEqual(target.loadMs)
  expect(nodes, `${line}: DOM nodes`).toBeLessThanOrEqual(target.nodes)
  expect(toGraphMs, `${line}: List to Graph`).toBeLessThanOrEqual(SWITCH_TARGET_MS)
  expect(toListMs, `${line}: Graph back to List`).toBeLessThanOrEqual(SWITCH_TARGET_MS)
  expect(openMs, `${line}: opening a state`).toBeLessThanOrEqual(OPEN_TARGET_MS)

  return line
}

/** The page's DOM node count, by CDP, as #800 counted it. */
async function domNodes(page: Page): Promise<number> {
  const cdp = await page.context().newCDPSession(page)

  try {
    await cdp.send('HeapProfiler.enable')
    await cdp.send('HeapProfiler.collectGarbage')

    return ((await cdp.send('Memory.getDOMCounters')) as { nodes: number }).nodes
  } finally {
    await cdp.detach()
  }
}

/**
 * Installs the page's clocks before the click.
 *
 * **The window is from the click to the element `testId` names showing the
 * text expected**: the caption with this draft's counts under the ceiling, the
 * sentence that declines above it. The click is stamped by a capture
 * listener, before the tab's own handler runs; the caption by a
 * `MutationObserver`, which runs once the render that inserted it has
 * finished. One frame later, two animation frames after the caption,
 * `frameAt` is stamped, and the observer is read only after that.
 */
async function installProbe(page: Page, testId: string, text: string): Promise<void> {
  await page.evaluate(
    ([testId, expected]) => {
      const probe: LayoutProbe = { clickAt: null, captionAt: null, frameAt: null, longTasks: [] }
      ;(window as ProbedWindow).__layoutProbe = probe

      // `buffered`, so the page load's long tasks are there to wait out.
      new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) {
          probe.longTasks.push({ start: entry.startTime, duration: entry.duration })
        }
      }).observe({ type: 'longtask', buffered: true })

      document.addEventListener(
        'click',
        (event) => {
          if (
            probe.clickAt === null &&
            event.target instanceof Element &&
            event.target.closest('[data-testid="view-graph"]')
          ) {
            probe.clickAt = performance.now()
          }
        },
        { capture: true },
      )

      const watcher = new MutationObserver(() => {
        const shown = document.querySelector(`[data-testid="${testId}"]`)

        // Whitespace collapsed, as Playwright's `toHaveText` reads it.
        const text = shown?.textContent?.replace(/\s+/g, ' ').trim()

        if (probe.clickAt === null || probe.captionAt !== null || text !== expected) {
          return
        }

        probe.captionAt = performance.now()
        watcher.disconnect()
        requestAnimationFrame(() =>
          requestAnimationFrame(() => {
            probe.frameAt = performance.now()
          }),
        )
      })
      watcher.observe(document.body, { childList: true, subtree: true, characterData: true })
    },
    [testId, text] as const,
  )
}

/** Waits until no long task has run for `QUIET_MS`, counting from the caption once it shows. */
async function waitForQuiet(page: Page): Promise<void> {
  await page.waitForFunction(
    (quiet) => {
      const probe = (window as ProbedWindow).__layoutProbe

      if (probe === undefined) {
        return false
      }

      const lastEnd = probe.longTasks.reduce(
        (end, task) => Math.max(end, task.start + task.duration),
        probe.captionAt ?? 0,
      )

      return performance.now() - lastEnd >= quiet
    },
    QUIET_MS,
    { timeout: EDITOR_TIMEOUT, polling: 250 },
  )
}

/**
 * Clicks *Graph*, waits for the caption, and checks what was drawn; returns
 * one greppable line.
 *
 * **The caption reading exactly the seeded counts proves the mapping counted
 * them and the layout ran**, and no more: the caption is computed from the
 * mapping (`workflowGraphCountOf`), and it renders in the same pass as the
 * nodes, which read the layout. It does not prove that anything was drawn.
 * **What Vue Flow drew is counted separately**, once the page is quiet and
 * outside the timed window: one `.vue-flow__node` per seeded state and one
 * `.vue-flow__edge` per seeded transition (#791). Where dagre placed them is
 * not checked here; `WorkflowGraph.spec.ts` and `workflowGraphLayout`'s specs
 * own that.
 */
async function measureLayout(
  page: Page,
  draft: LayoutDraft,
  chromium: string,
): Promise<{ line: string; fetched: string[] }> {
  const caption = captionOf(draft)

  await installProbe(page, 'workflow-graph-summary', caption)
  await waitForQuiet(page)

  await page.getByTestId('view-graph').click()

  await whenPresent(page, 'workflow-graph-summary', CAPTION_TIMEOUT)
  await expect(page.getByTestId('workflow-graph-summary')).toHaveText(caption)
  await page.waitForFunction(
    () => typeof (window as ProbedWindow).__layoutProbe?.frameAt === 'number',
    null,
    { timeout: CAPTION_TIMEOUT },
  )
  await waitForQuiet(page)

  const drawn = page.getByTestId('workflow-graph')
  await expect(drawn.locator('.vue-flow__node')).toHaveCount(draft.states)
  await expect(drawn.locator('.vue-flow__edge')).toHaveCount(draft.transitions)
  await expect(page.getByTestId('workflow-graph-declined')).toHaveCount(0)

  const { probe, fetched } = await page.evaluate(() => {
    const probe = (window as ProbedWindow).__layoutProbe as LayoutProbe
    const fetched = performance
      .getEntriesByType('resource')
      .filter(
        (entry) =>
          entry.startTime >= (probe.clickAt ?? 0) &&
          entry.startTime <= (probe.captionAt ?? 0) &&
          (entry as PerformanceResourceTiming).transferSize > 0,
      )
      .map((entry) => new URL(entry.name).pathname)

    return { probe, fetched }
  })

  const clickAt = probe.clickAt as number
  const captionAt = probe.captionAt as number
  const frameAt = probe.frameAt as number

  // A task overlapping the window counts whole. The click's own task began
  // before the listener stamped it, and the render ends after the observer
  // stamped the caption, so the layout's task straddles both edges.
  const within = probe.longTasks.filter(
    (task) => task.start <= captionAt && task.start + task.duration >= clickAt,
  )
  const after = probe.longTasks.filter((task) => task.start > captionAt)
  const settledAt = after.reduce((end, task) => Math.max(end, task.start + task.duration), frameAt)

  const sum = (tasks: { duration: number }[]) =>
    Math.round(tasks.reduce((total, task) => total + task.duration, 0))
  const longest = Math.round(Math.max(0, ...within.map((task) => task.duration)))

  const line = [
    `#721 layout: size=${draft.size}`,
    `states=${draft.states}`,
    `transitions=${draft.transitions}`,
    `wall_ms=${Math.round(captionAt - clickAt)}`,
    `longtask_ms=${sum(within)}`,
    `longtasks=${within.length}`,
    `longtask_max_ms=${longest}`,
    `frame_ms=${Math.round(frameAt - clickAt)}`,
    `after_longtask_ms=${sum(after)}`,
    `after_longtasks=${after.length}`,
    `settled_ms=${Math.round(settledAt - clickAt)}`,
    // What the page fetched inside the window, by path. The graph's chunk
    // here would mean the warm-up did not warm it.
    `fetched=${fetched.length}${fetched.length > 0 ? `[${fetched.join(',')}]` : ''}`,
    `chromium=${chromium}`,
  ].join(' ')

  return { line, fetched }
}

/**
 * Clicks *Graph* on a draft above the ceiling and checks the decline; returns
 * one greppable line. No time is asserted, and the page is not waited quiet
 * before the click: the times are logged for the log's sake only. `wall_ms` is
 * the page's clock from the click's dispatch to the sentence, as `wall_ms` is
 * for a layout; `click_to_sentence_ms` is Playwright's, from the call to the
 * sentence, so it also holds whatever the click's dispatch waited behind: the
 * page load's long tasks (`before_longtask_ms`) and Playwright's own
 * actionability checks on a page listing every state (`of_which_click_ms`).
 *
 * **Two witnesses that the chunk was not requested.** The test's resource
 * timing read (`assetsFetchedSince`) sees a file once its response has ended,
 * so it is read after a pause of `QUIET_MS`, time enough for a chunk on the
 * stack's own network to arrive; Playwright's `request` event sees a request
 * as it is sent, so one still in flight is counted too. Both must be empty.
 */
async function checkDecline(page: Page, draft: LayoutDraft): Promise<string> {
  const requested: string[] = []
  const onRequest = (request: { url(): string }) => {
    const path = new URL(request.url()).pathname

    if (path.startsWith('/assets/')) {
      requested.push(path)
    }
  }

  const expected = declineOf(draft)
  await installProbe(page, 'workflow-graph-declined', expected)
  const clickFrom = await page.evaluate(() => performance.now())
  page.on('request', onRequest)

  try {
    const start = Date.now()
    await page.getByTestId('view-graph').click()
    const clickedMs = Date.now() - start

    const sentence = page.getByTestId('workflow-graph-declined')
    await whenPresent(page, 'workflow-graph-declined', CAPTION_TIMEOUT)
    await expect(sentence).toHaveText(expected)
    const shownMs = Date.now() - start

    await expect(sentence).toHaveAttribute('role', 'status')
    await expect(page.getByTestId('workflow-graph')).toHaveCount(0)
    await expect(page.getByTestId('workflow-graph-summary')).toHaveCount(0)

    // The one fixed wait in this test, and not a time asserted: see above.
    await page.waitForTimeout(QUIET_MS)
    const fetched = await assetsFetchedSince(page, clickFrom)
    const probe = await page.evaluate(() => (window as ProbedWindow).__layoutProbe as LayoutProbe)
    const clickAt = probe.clickAt ?? Number.NaN
    const shownAt = probe.captionAt ?? Number.NaN
    const sum = (tasks: { duration: number }[]) =>
      Math.round(tasks.reduce((total, task) => total + task.duration, 0))
    const within = probe.longTasks.filter(
      (task) => task.start <= shownAt && task.start + task.duration >= clickAt,
    )
    const before = probe.longTasks.filter(
      (task) => task.start + task.duration >= clickFrom && task.start + task.duration <= clickAt,
    )

    const line = [
      `#721 decline: size=${draft.size}`,
      `states=${draft.states}`,
      `transitions=${draft.transitions}`,
      `shown=${await sentence.isVisible()}`,
      `fetched=${fetched.length}${fetched.length > 0 ? `[${fetched.join(',')}]` : ''}`,
      `requested=${requested.length}${requested.length > 0 ? `[${requested.join(',')}]` : ''}`,
      `wall_ms=${Math.round(shownAt - clickAt)}`,
      `longtask_ms=${sum(within)}`,
      `longtasks=${within.length}`,
      `before_longtask_ms=${sum(before)}`,
      `click_to_sentence_ms=${shownMs}`,
      `of_which_click_ms=${clickedMs}`,
      '(not asserted)',
    ].join(' ')

    expect(fetched, `files under /assets/ fetched after the click at ${draft.size} states`).toEqual(
      [],
    )
    expect(
      requested,
      `files under /assets/ requested after the click at ${draft.size} states`,
    ).toEqual([])

    return line
  } finally {
    page.off('request', onRequest)
  }
}

/** The files under `/assets/` the page fetched since `since`, by path. */
async function assetsFetchedSince(page: Page, since: number): Promise<string[]> {
  return page.evaluate(
    (from) =>
      performance
        .getEntriesByType('resource')
        .filter((entry) => entry.startTime >= from)
        .map((entry) => new URL(entry.name).pathname)
        .filter((path) => path.startsWith('/assets/')),
    since,
  )
}

/**
 * Hands a fresh load the graph's chunk before its click (see the test's
 * header). The `href` is the path, as the bundle's own preload helper writes
 * it, so the helper finds the links and adds none of its own.
 */
async function preloadChunk(page: Page, chunk: readonly string[]): Promise<void> {
  await page.evaluate(
    (paths) =>
      Promise.all(
        paths.map(
          (path) =>
            new Promise<void>((resolve, reject) => {
              const link = document.createElement('link')
              link.rel = path.endsWith('.css') ? 'stylesheet' : 'modulepreload'
              link.href = path
              link.onload = () => resolve()
              link.onerror = () => reject(new Error(`could not preload ${path}`))
              document.head.append(link)
            }),
        ),
      ).then(() => undefined),
    [...chunk],
  )
}

/** Records a line where a reader of the run will find it. */
function record(type: string, line: string): void {
  console.log(line)
  test.info().annotations.push({ type, description: line })
}

test('the graph is laid out and timed at or under its ceiling, and declined above it without fetching its chunk', async ({
  browser,
  browserName,
}) => {
  test.skip(
    browserName !== 'chromium',
    '#1033: the DOM node count is read over CDP, which only Chromium has, and the limits are Chromium measurements',
  )
  test.setTimeout(LAYOUT_TEST_TIMEOUT)

  const chromium = browser.version()
  const cpus = os.cpus()
  record(
    '#721 machine',
    `#721 layout machine: chromium=${chromium} cpu="${cpus[0]?.model.trim() ?? 'unknown'}" ` +
      `threads=${cpus.length} memory_gb=${Math.round(os.totalmem() / 2 ** 30)} ` +
      `os=${os.platform()}-${os.release()}`,
  )

  const timed: LayoutDraft[] = []
  for (const size of TIMED_SIZES) {
    timed.push(await seedLayoutDraft(size))
  }
  const declined: LayoutDraft[] = []
  for (const size of DECLINED_SIZES) {
    declined.push(await seedLayoutDraft(size))
  }

  // Each size on the side of the ceiling this test takes it for, on the
  // counts actually posted: a shape that grew a transition would otherwise
  // carry 80 states across without a word.
  for (const draft of timed) {
    expect(isAboveCeiling(draft), `${draft.size} states, ${draft.transitions} transitions`).toBe(
      false,
    )
  }
  for (const draft of declined) {
    expect(
      draft.states > CEILING.states && draft.transitions > CEILING.transitions,
      `${draft.size} states, ${draft.transitions} transitions, above on both counts`,
    ).toBe(true)
  }

  const page = await browser.newPage()

  try {
    const { username, password } = credentials()
    await signIn(page, username, password)

    // --- Warm-up: the chunk is fetched here, and this open is not a size ----
    const smallest = timed[0]
    await openEditor(page, smallest)
    const warmFrom = await page.evaluate(() => performance.now())
    const warmStart = Date.now()
    await page.getByTestId('view-graph').click()
    await whenPresent(page, 'workflow-graph-summary', CAPTION_TIMEOUT)
    await expect(page.getByTestId('workflow-graph-summary')).toHaveText(captionOf(smallest))
    const warmMs = Date.now() - warmStart
    const chunk = await assetsFetchedSince(page, warmFrom)
    record(
      '#721 warm-up',
      `#721 layout warm-up, not a measurement: size=${smallest.size} ` +
        `click_to_caption_ms=${warmMs} (Playwright clock) chunk=[${chunk.join(',')}]`,
    )
    expect(chunk, 'opening the graph fetched no chunk, so there is nothing to warm').not.toEqual([])

    // --- One layout per timed size, each on a fresh load, smallest first ----
    for (const draft of timed) {
      await openEditor(page, draft)
      await preloadChunk(page, chunk)

      const { line, fetched } = await measureLayout(page, draft, chromium)
      record('#721 layout', line)
      // Not a time: whether the number is the layout's alone.
      expect(fetched, `fetched inside the measured window at ${draft.size} states`).toEqual([])
    }

    // --- Above the ceiling: a fresh load, no chunk handed to it, no layout --
    for (const draft of declined) {
      const load = await openEditor(page, draft)
      const nodes = await domNodes(page)

      record('#721 decline', await checkDecline(page, draft))
      // The list above its threshold (#800): one state's body drawn on opening.
      record('#800 editor', await measureList(page, draft, load, nodes))
    }
  } finally {
    await page.close()
  }
})

/**
 * **A round trip through a collapsed state** (#800, AC-38-7): a 300-state
 * draft is opened, state 250 is opened from its header and its name edited,
 * the draft is saved, and a fresh load, with state 250 opened again, shows the
 * name the server stored. The save keeps the state open, by its position.
 */
test('a 300-state draft is edited in an opened state, saved, and read back', async ({
  browser,
}) => {
  test.setTimeout(LAYOUT_TEST_TIMEOUT)

  // Its own key: the layout test has already seeded `e2e_layout_300_<run>`.
  const draft = await seedLayoutDraft(300, 'round_trip')
  const renamed = `Step 251, renamed ${suffix}`
  const page = await browser.newPage()

  try {
    const { username, password } = credentials()
    await signIn(page, username, password)

    await openEditor(page, draft)
    await expect(page.getByTestId('state-code-250')).toHaveCount(0)
    await page.getByTestId('open-state-250').click()
    await page.getByTestId('state-name-250').fill(renamed)

    const saved = page.waitForResponse(
      (response) =>
        response.request().method() === 'PUT' &&
        response.url().includes(`/workflow/definitions/${draft.id}`),
      { timeout: RESPONSE_TIMEOUT },
    )
    await page.getByTestId('save-workflow').click()
    expect((await saved).ok()).toBe(true)
    await expect(page.getByTestId('notice')).toContainText('Saved.')
    await expect(page.getByTestId('state-name-250')).toHaveValue(renamed)

    await openEditor(page, draft)
    await page.getByTestId('open-state-250').click()
    await expect(page.getByTestId('state-name-250')).toHaveValue(renamed)
    await expect(page.getByTestId('state-name-249')).toHaveCount(0)
  } finally {
    await page.close()
  }
})
