import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'
import { computed, defineComponent, h, provide, reactive, ref } from 'vue'

import type { JwssDefinition } from '../types/workflow'

import {
  createWorkflowPointerFocus,
  WORKFLOW_EDITOR,
  type WorkflowEditorContext,
} from './editorContext'
import { useWorkflowDraft } from './useWorkflowDraft'
import WorkflowStateCard from './WorkflowStateCard.vue'

/**
 * The workflow builder's focus by JSON Pointer into the definition (ADR-0056
 * §2): state cards and transition rows register their pointers, and a
 * transition is reached through the state it leaves.
 *
 * Seen red, 2026-12-18: `createWorkflowPointerFocus` without its `parentOf`
 * reddens *opens a state never drawn …*; the card's `expand` returning `false`
 * reddens it too.
 */

const definition: JwssDefinition = {
  workflowKey: 'w',
  version: '1.0.0',
  name: 'W',
  initialState: 'REVIEW',
  states: [
    { code: 'REVIEW', name: 'Review', mapsToDocumentStatus: 'IN_REVIEW' },
    { code: 'DONE', name: 'Done', mapsToDocumentStatus: 'COMPLETED', isFinal: true },
  ],
  transitions: [{ from: 'REVIEW', to: 'DONE', action: 'APPROVE' }],
}

afterEach(() => {
  document.body.innerHTML = ''
})

/** The editor page's context, as `WorkflowEditorPage.vue` builds it, collapsible. */
function render() {
  let context: WorkflowEditorContext | undefined
  const opened = reactive(new Set<string>())
  const drawn = reactive(new Set<string>())

  const Host = defineComponent({
    setup() {
      const draft = useWorkflowDraft(structuredClone(definition))

      context = {
        draft,
        fieldErrors: ref({}),
        readOnly: computed(() => false),
        variables: computed(() => []),
        clearField: () => {},
        resetErrors: () => {},
        setValidity: () => {},
        collapsible: ref(true),
        isOpen: (key) => opened.has(key),
        isDrawn: (key) => drawn.has(key),
        setOpen: (key, open) => {
          if (open) {
            opened.add(key)
            drawn.add(key)
          } else {
            opened.delete(key)
          }
        },
        pointers: createWorkflowPointerFocus(() => draft.definition.value),
      }
      provide(WORKFLOW_EDITOR, context)

      return () =>
        h(
          'div',
          definition.states.map((_, index) => h(WorkflowStateCard, { key: index, index })),
        )
    },
  })

  mount(Host, { attachTo: document.body })

  return { context: context!, opened }
}

const inside = (testId: string) =>
  document.activeElement?.closest(`[data-testid="${testId}"]`) != null

describe('the workflow builder’s focusPointer', () => {
  it('focuses a state’s card, and falls back to it from a field under it', async () => {
    const { context } = render()

    expect(context.pointers!.focusPointer('/states/1/task/assignment/roleCode')).toBe(true)

    await flushPromises()

    expect(inside('state-1')).toBe(true)
  })

  it('opens a state never drawn, then focuses the transition row in it', async () => {
    const { context, opened } = render()

    expect(document.querySelector('[data-testid="transition-0"]')).toBeNull()
    expect(context.pointers!.focusPointer('/transitions/0/condition')).toBe(true)

    await flushPromises()

    expect(opened.size).toBe(1)
    expect(inside('transition-0')).toBe(true)
  })

  it('opens a closed state whose row is drawn but hidden', async () => {
    const { context, opened } = render()
    const key = context.draft.current.value.stateKeys[0]

    context.setOpen(key, true)
    await flushPromises()
    context.setOpen(key, false)
    await flushPromises()

    expect(context.pointers!.focusPointer('/transitions/0')).toBe(true)

    await flushPromises()

    expect(opened.has(key)).toBe(true)
    expect(inside('transition-0')).toBe(true)
  })

  it('returns false for a malformed pointer, without a leading slash, rather than throwing', () => {
    const { context } = render()

    expect(context.pointers!.focusPointer('states/1')).toBe(false)
    expect(context.pointers!.focusPointer('transitions/0')).toBe(false)
  })

  it('returns false for a pointer nothing is drawn at or above', () => {
    const { context } = render()

    expect(context.pointers!.focusPointer('/variables/0')).toBe(false)
  })
})
