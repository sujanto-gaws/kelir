<script setup lang="ts">
import { computed, ref, useId } from 'vue'

import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'

/**
 * The raw-JSON box, marked advanced (#686 C11, C12).
 *
 * It is the box the form builder's expressions were before #688 part 2, kept
 * honest in the same two ways. **Half-typed JSON is the normal state of a text box**, so text that
 * does not parse leaves the held value alone and reports itself as unparsed.
 * **A value that parses is emitted as parsed** — never re-indented, re-sorted
 * or normalised — and the text the user typed stays exactly as they typed it.
 *
 * **A number JSON cannot hold does not parse** (#861). `JSON.parse` reads
 * `1e400` as `Infinity`, which `JSON.stringify` writes as `null`, so a rule
 * typed with one would be saved meaning something else. A value holding a
 * non-finite number at any depth is treated as text that does not parse, as
 * `JsonLogicNode`'s number input already treats it. Its hint says which it
 * is: JSON's grammar accepts `1e400` (RFC 8259 §6), so text holding one is
 * not "not valid JSON" but a number out of range, and the hint says so.
 *
 * The text is the box's own from the moment it mounts. Its holder remounts it
 * (by `key`) when the value changes from outside, so there is no watcher here
 * that could overwrite what somebody is in the middle of typing.
 */

const props = withDefaults(
  defineProps<{
    modelValue?: unknown
    label: string
    /** Whether an empty box means "no expression". An operand cannot be empty. */
    allowEmpty?: boolean
    disabled?: boolean
  }>(),
  { modelValue: undefined, allowEmpty: false, disabled: false },
)

const emit = defineEmits<{
  parsed: [value: unknown]
  unparsed: [text: string]
}>()

const id = useId()
const hintId = `${id}-hint`

/**
 * The value as text, or `undefined` when it cannot be written out: a value
 * nested deeper than `JSON.stringify` can recurse (past `MAX_VISUAL_DEPTH`, a
 * subtree is held whole). It is still held, and emitted, exactly as it is.
 */
function display(value: unknown): string | undefined {
  if (value === undefined) {
    return ''
  }

  try {
    return JSON.stringify(value, null, 2)
  } catch {
    return undefined
  }
}

/**
 * Whether every number in a parsed value is finite, at any depth. The walk
 * keeps its own stack, not the call stack, so text nested deeper than a
 * recursive walk could follow is still read whole.
 */
function holdsOnlyFiniteNumbers(value: unknown): boolean {
  const pending: unknown[] = [value]

  while (pending.length > 0) {
    const next = pending.pop()

    if (typeof next === 'number') {
      if (!Number.isFinite(next)) {
        return false
      }
    } else if (next !== null && typeof next === 'object') {
      // One at a time: spreading a long array into `push` can pass more
      // arguments than a call may take.
      for (const item of Array.isArray(next) ? next : Object.values(next)) {
        pending.push(item)
      }
    }
  }

  return true
}

const shown = display(props.modelValue)
const unshowable = shown === undefined
const text = ref(shown ?? '')
/**
 * Why the text does not stand as the value: `syntax` when `JSON.parse`
 * refuses it, `range` when it parses but holds a number JSON cannot hold.
 */
const problem = ref<'syntax' | 'range' | undefined>(undefined)
const invalid = computed(() => problem.value !== undefined)

function onInput(next: string): void {
  text.value = next

  const trimmed = next.trim()

  if (trimmed === '' && props.allowEmpty) {
    problem.value = undefined
    emit('parsed', undefined)

    return
  }

  let value: unknown

  try {
    value = JSON.parse(trimmed)
  } catch {
    problem.value = 'syntax'
    emit('unparsed', next)

    return
  }

  if (!holdsOnlyFiniteNumbers(value)) {
    problem.value = 'range'
    emit('unparsed', next)

    return
  }

  problem.value = undefined
  emit('parsed', value)
}
</script>

<template>
  <div class="space-y-1">
    <div class="flex items-center gap-2">
      <Label :for="id">{{ label }}</Label>
      <Badge variant="outline">Advanced</Badge>
    </div>
    <Textarea
      :id="id"
      :model-value="text"
      :rows="4"
      class="font-mono text-xs"
      :invalid="invalid"
      :disabled="disabled || unshowable"
      :described-by="hintId"
      @update:model-value="onInput"
    />
    <p :id="hintId" class="text-xs" :class="invalid ? 'text-destructive' : 'text-muted-foreground'">
      {{
        unshowable
          ? 'Nested too deeply to show as text. It is kept exactly as it is.'
          : problem === 'range'
            ? 'A number here is too large for JSON to hold; it would be saved as null. The expression keeps its last valid value.'
            : problem === 'syntax'
              ? 'Not valid JSON yet. The expression keeps its last valid value until it is.'
              : 'Kept exactly as written. The server checks it when the definition is saved.'
      }}
    </p>
  </div>
</template>
