<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { useBreadcrumbName } from '@/composables/useBreadcrumbName'
import { listUsers } from '@/api/identity'
import { claimTask, decideTask, delegateTask, getTask } from '@/api/tasks'
import { ApiError } from '@/api/error'
import { Alert } from '@kelir/builders/ui/alert'
import { Badge } from '@kelir/builders/ui/badge'
import { Button } from '@kelir/builders/ui/button'
import { Label } from '@kelir/builders/ui/label'
import { SearchSelect, type SearchSource } from '@/components/search-select'
import { Textarea } from '@kelir/builders/ui/textarea'
import { useAuthStore } from '@/stores/auth'
import { DOCUMENT_STATUS_LABELS } from '@/types/document'
import {
  DECISION_LABELS,
  DECISION_VARIANTS,
  TASK_STATUS_LABELS,
  type AvailableDecision,
  type DecisionAction,
  type TaskDetail,
} from '@/types/workflow'
import type { User } from '@/types/identity'

/**
 * One task, and what it is asking (FR-TASK-003, 004, 005, 006; #179 AC4, #182).
 *
 * *"A task that says only 'approve?' is a task its holder cannot responsibly
 * action."* So this screen names the document, the process, the step, and every
 * transition the definition offers from where the process is — with the
 * definition's own words for each, because `MANAGER_APPROVAL` is a code and
 * "Manager approval" is what somebody was told to expect.
 *
 * **The decisions come from the backend, not from a list here.** A workflow's
 * transitions are its own, so a screen that enumerated them would be a screen
 * that only works for the workflows somebody thought of. It also carries
 * `supported`, which is how a transition this release cannot fire is **shown
 * without being offered**: drawing a button that produces a 422 would be the
 * product refusing a control it drew. `RETURN` left that list when #183 built
 * it, and `DELEGATE` is still on it — #184 built delegation and deliberately did
 * not make it a transition, so a definition declaring a `DELEGATE` edge is
 * declaring one nothing fires.
 *
 * # Handing it over is below the decisions, because it is not one
 *
 * FR-WF-009, FR-TASK-008 (#184). Nothing about the document is answered and the
 * process does not move — what changes is who the open task is for. So it is not
 * a fourth button in that row; it is the thing you do *instead* of deciding, and
 * it goes through its own route.
 *
 * # The comment is part of the decision, not a step after it
 *
 * FR-TASK-006. One box, filled before the button is pressed, sent in the same
 * request — because a decision and the reason for it are entered together, and a
 * screen that recorded the decision and then asked for a reason would have
 * already committed the half nobody can take back.
 *
 * **Whether a reason is required is the definition's to say** (JWSS §4.1), and
 * this screen reads `requiresComment` rather than deciding that rejections need
 * one. Deciding it here would be a second rule: the first workflow that marked
 * an `APPROVE` would have this screen sending a request the server refuses, from
 * a button the product itself drew. #182 AC4 is that both ends agree, and they
 * agree by there being one rule.
 *
 * **The client-side refusal is a courtesy and the server's is the control.**
 * Nothing here is trusted — `engine::fire` checks again, against the edge
 * `condition` actually selects, which this screen cannot know in advance.
 */
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const task = ref<TaskDetail | null>(null)
// The trail's name for this record (#968): what was loaded, never the id.
useBreadcrumbName(() => task.value && { key: task.value.id, name: task.value.taskName })
const loading = ref(true)
const failed = ref(false)
const busy = ref(false)
const problem = ref('')
const notice = ref('')
const comment = ref('')
/** Set when the person pressed a decision that needs a reason and gave none. */
const missingComment = ref(false)

const handingOver = ref(false)
const delegateUserId = ref('')
const handOverReason = ref('')
/** The person last picked, so the notice after a hand-over can name them. */
const recipient = ref<User>()

/**
 * One collapsed entry per action, carrying how many edges it came from.
 *
 * `edges` is what lets the button tell *this action goes there* from *this
 * action goes to one of several places, and the engine picks* ([#271]).
 *
 * [#271]: https://github.com/sujanto-gaws/kelir/issues/271
 */
interface OfferedDecision extends AvailableDecision {
  edges: number
}

/**
 * Only what this release can perform, one entry per action.
 *
 * **Collapsed by action**, because a state may declare two transitions for one
 * verb with disjoint conditions (JWSS §4, S7) and the engine picks between them
 * when the decision arrives. Two buttons both saying "Approve" would ask the
 * person to choose something they cannot see, and the request carries the verb
 * rather than the edge.
 *
 * A collapsed entry **requires a comment if any of its edges does**. The screen
 * cannot know which edge will fire, and of the two ways to be wrong, asking for
 * a reason that turns out to be optional costs a sentence — while not asking
 * produces a refusal from a button the product drew.
 *
 * # The destination is named only when there is one
 *
 * **A collapsed entry drops `toStateName` from its button** ([#271]). It used to
 * keep the first edge's, which meant a workflow branching on an amount told
 * every approver their decision went wherever the *first-written* edge led — a
 * request under the threshold, which would complete, read `Approve → Director
 * approval`. The engine chooses the edge when the decision arrives, against a
 * condition over the document; this screen cannot know it in advance and no
 * longer claims to.
 *
 * **What it says instead is the verb alone**, which [#271] AC1 asked be decided
 * and written down rather than assumed. Two alternatives were rejected:
 *
 * * *Listing them* — `Approve → Completed or Director approval` — tells the
 *   person something they cannot act on, and grows without bound with the
 *   number of edges.
 * * *Naming the uncertainty on the button* — `Approve → depends on the request`
 *   — spends a control's label explaining an absence.
 *
 * Saying less is not the same as being unclear: the request carries the verb
 * rather than the edge, which is what the collapse above already rests on.
 *
 * **A single-edge action still names where it goes** (AC2), because that is the
 * informative case and most workflows are made entirely of it.
 *
 * # Every field of a collapse is combined, or cannot differ
 *
 * AC3. `requiresComment` is or-ed, above. `toState` and `toStateName` cannot be
 * combined into one truthful value, so they are **withheld rather than picked**.
 * `supported` cannot differ between edges sharing an action at all — the API
 * derives it from the action — so there is nothing there to combine.
 */
const offered = computed<OfferedDecision[]>(() => {
  const byAction = new Map<string, OfferedDecision>()

  for (const decision of task.value?.decisions ?? []) {
    if (!decision.supported) {
      continue
    }

    const seen = byAction.get(decision.action)

    if (seen) {
      seen.requiresComment = seen.requiresComment || decision.requiresComment
      seen.edges += 1
    } else {
      byAction.set(decision.action, { ...decision, edges: 1 })
    }
  }

  return [...byAction.values()]
})

/**
 * Declared by the definition and **not decided from this screen** — shown, not
 * offered ([#264]).
 *
 * The list exists so a holder comparing the screen against the definition is not
 * left thinking the product has lost a transition. What it used to say about
 * them was *"Those arrive in a later release"*, and that was false in both
 * directions:
 *
 * * **`AUTO` is never anybody's to make.** JWSS §4 forbids `allowedBy` on it
 *   because there is no caller. It no longer reaches this list at all — the API
 *   filters it, which is where [#264] AC1 records the decision belongs.
 * * **`DELEGATE` shipped.** #184 built delegation and deliberately made it a
 *   route rather than a transition, which the header above says in as many
 *   words — so an edge declaring it fires nothing, now and later. *Hand it
 *   over…* is on this screen already and is not that edge.
 *
 * **The remainder is not waiting on a release either**, which is why the
 * sentence stops promising one rather than splitting into two. Of the actions
 * that can land here — `SUBMIT`, `RESUBMIT`, `CANCEL`, `COMPLETE`, `ESCALATE` —
 * none is a decision a task holder is ever given: FR-TASK-004, 005, 006 and 008
 * are the ones that are, and all four are built. `ESCALATE` is FR-WF-010, a
 * scheduler rather than a button. A two-way split would have an empty side.
 *
 * [#264]: https://github.com/sujanto-gaws/kelir/issues/264
 */
const deferred = computed(() =>
  (task.value?.decisions ?? []).filter((decision) => !decision.supported),
)

/** True when any decision on offer would refuse an empty box. */
const commentEverRequired = computed(() =>
  offered.value.some((decision) => decision.requiresComment),
)

/** A task that is no longer open, decided or not, is read, not acted on. */
const open = computed(
  () =>
    task.value !== null &&
    (task.value.status === 'CREATED' ||
      task.value.status === 'ASSIGNED' ||
      task.value.status === 'IN_PROGRESS'),
)

/** Claiming is offered only for work that is going spare. */
const claimable = computed(() => open.value && task.value?.assignment === 'ROLE')

// ---------------------------------------------------------------------------
// Handing it over (FR-WF-009, FR-TASK-008; #184)
// ---------------------------------------------------------------------------

/**
 * **Only a task that is already yours can be handed on.**
 *
 * The server refuses an unclaimed role task with a 409 saying to claim it
 * first — it has no holder, and giving it to one named person would take it out
 * of every other holder's queue without anybody asking. The screen draws the
 * control on the same condition rather than drawing it and being refused.
 */
const handOverable = computed(() => open.value && task.value?.assignment === 'MINE')

/**
 * **The picker borrows `identity:user:read`, and that is a stated limitation.**
 *
 * There is no "people I may hand work to" read in the identity module — the
 * narrowest thing that answers *who could take this* is the user list, which is
 * an administrative permission. A deployment that has not granted it to its
 * approvers therefore gets the panel with a sentence saying why it is empty,
 * rather than a control that opens onto nothing. Inventing a client-side
 * substitute would be worse: who somebody may hand work to is not this screen's
 * to decide.
 */
const canPickPeople = computed(() => auth.can('identity:user:read'))

/**
 * Who it can be handed to, searched on the server (#525).
 *
 * Not yourself, and nobody who cannot sign in: the server refuses both, and
 * offering a choice it declines would be the product drawing a control it then
 * refuses. Sign-in status is a column, so the server is asked for it; "not
 * yourself" is about the caller and stays here.
 */
const peopleSource: SearchSource<User> = {
  fetch: (query) => listUsers({ ...query, status: 'ACTIVE' }),
  value: (person) => person.id,
  label: (person) => `${person.displayName} (${person.username})`,
  exclude: (person) => person.id === auth.user?.id,
}

function startHandOver(): void {
  handingOver.value = true
  problem.value = ''
  notice.value = ''
}

function cancelHandOver(): void {
  handingOver.value = false
  delegateUserId.value = ''
  handOverReason.value = ''
  recipient.value = undefined
}

async function handOver(): Promise<void> {
  if (!task.value || busy.value || !delegateUserId.value) {
    return
  }

  busy.value = true
  problem.value = ''
  notice.value = ''

  const handedTo = recipient.value?.id === delegateUserId.value ? recipient.value : undefined

  try {
    await delegateTask(task.value.id, delegateUserId.value, handOverReason.value)
    const id = task.value.id
    cancelHandOver()
    await load(id)
    notice.value = handedTo
      ? `${handedTo.displayName} has it now. It is still your approval — the record says so.`
      : 'Handed over. It is still your approval — the record says so.'
  } catch (error) {
    report(error)
  } finally {
    busy.value = false
  }
}

async function load(id: string): Promise<void> {
  loading.value = true
  failed.value = false
  problem.value = ''
  notice.value = ''
  missingComment.value = false

  try {
    task.value = await getTask(id)
  } catch {
    // Which failure it was is deliberately not distinguished: a task the caller
    // may not see answers 404, and saying more would confirm it exists.
    failed.value = true
    task.value = null
  } finally {
    loading.value = false
  }
}

// **The comment is cleared here and not in `load`**, because `load` also runs
// after a claim and after a decision — and a person who typed a reason, then
// claimed the task so nobody else took it, should not find the box empty.
// A different task is the one thing that makes a half-written reason wrong.
watch(
  () => route.params.id,
  (id) => {
    comment.value = ''
    cancelHandOver()
    void load(String(id))
  },
  { immediate: true },
)

function report(error: unknown): void {
  problem.value = error instanceof ApiError ? error.message : 'Something went wrong. Try again.'
}

async function claim(): Promise<void> {
  if (!task.value || busy.value) {
    return
  }

  busy.value = true
  problem.value = ''
  notice.value = ''

  try {
    await claimTask(task.value.id)
    await load(task.value.id)
    notice.value = 'This task is yours.'
  } catch (error) {
    // A 409 here is somebody else getting there first, and the backend's own
    // words say which — taken, or already finished. Repeating it in ours would
    // risk contradicting it.
    report(error)
  } finally {
    busy.value = false
  }
}

async function decide(decision: AvailableDecision): Promise<void> {
  if (!task.value || busy.value) {
    return
  }

  // The client half of #182 AC4. Refused here so the person is told beside the
  // box rather than by a round trip — and refused again by the server, which is
  // the half that counts.
  if (decision.requiresComment && !comment.value.trim()) {
    missingComment.value = true
    problem.value = ''
    notice.value = ''
    return
  }

  busy.value = true
  problem.value = ''
  notice.value = ''
  missingComment.value = false

  try {
    const result = await decideTask(task.value.id, decision.action as DecisionAction, comment.value)
    await load(task.value.id)
    notice.value = `Recorded. The document is now ${DOCUMENT_STATUS_LABELS[result.documentStatus]}.`
  } catch (error) {
    report(error)
  } finally {
    busy.value = false
  }
}

/**
 * The deadline as a person reads it. Formatting only — whether it has passed is
 * `isOverdue`, which the server answered.
 */
function dueLabel(dueAt: string): string {
  return new Date(dueAt).toLocaleString()
}

function openDocument(): void {
  if (task.value) {
    void router.push({ name: 'document', params: { id: task.value.documentId } })
  }
}
</script>

<template>
  <section class="space-y-6">
    <p v-if="loading" data-testid="task-loading" class="text-sm text-muted-foreground">Loading…</p>

    <Alert v-else-if="failed" variant="destructive" data-testid="task-error">
      This task could not be opened.
    </Alert>

    <template v-else-if="task">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 class="text-xl font-semibold tracking-tight" data-testid="task-name">
            {{ task.taskName }}
          </h2>
          <p class="mt-1 text-sm text-muted-foreground">
            {{ task.taskRef }} · {{ task.workflowName }} · {{ task.currentStateName }}
          </p>
        </div>

        <div class="flex items-center gap-2">
          <!-- Whose work it is, when the holder is standing in for somebody
               (#184). Beside "Mine" rather than instead of it: the task *is*
               theirs to decide, and whose approval it is is a second fact. -->
          <Badge
            v-if="task.delegatedFromDisplayName"
            variant="secondary"
            data-testid="task-on-behalf-of"
          >
            On {{ task.delegatedFromDisplayName }}’s behalf
          </Badge>
          <!-- Late, as the server judged it (#185 AC4) — never as this screen
               would by comparing `dueAt` to the browser's clock. -->
          <Badge v-if="task.isOverdue" variant="destructive" data-testid="task-overdue">
            Late
          </Badge>
          <Badge v-if="task.assignment === 'MINE'" data-testid="task-assignment">Mine</Badge>
          <Badge v-else variant="secondary" data-testid="task-assignment">
            Unclaimed{{ task.candidateRoleCode ? ` · ${task.candidateRoleCode}` : '' }}
          </Badge>
          <Badge variant="outline">{{ TASK_STATUS_LABELS[task.status] }}</Badge>
        </div>
      </div>

      <Alert v-if="problem" variant="destructive" data-testid="task-problem">{{ problem }}</Alert>
      <Alert v-if="notice" data-testid="task-notice">{{ notice }}</Alert>

      <div class="rounded-md border border-border p-4" data-testid="task-document">
        <h3 class="font-medium">What this is about</h3>
        <dl class="mt-3 grid gap-2 text-sm sm:grid-cols-2">
          <div>
            <dt class="text-muted-foreground">Document</dt>
            <dd class="font-medium">{{ task.documentNumber ?? task.documentRef }}</dd>
          </div>
          <!-- A grid item will not shrink below its longest word either, so the
               title is let to shrink and to break; it stays whole (#961). -->
          <div class="min-w-0">
            <dt class="text-muted-foreground">Title</dt>
            <dd class="font-medium wrap-anywhere" data-testid="task-document-title">
              {{ task.documentTitle }}
            </dd>
          </div>
          <div v-if="task.dueAt">
            <dt class="text-muted-foreground">Due</dt>
            <dd class="font-medium" data-testid="task-due">
              {{ dueLabel(task.dueAt) }}
              <span v-if="task.isOverdue" class="text-destructive"> · past due</span>
            </dd>
          </div>
        </dl>
        <Button
          variant="outline"
          size="sm"
          class="mt-3"
          data-testid="open-document"
          @click="openDocument"
        >
          Open the document
        </Button>
      </div>

      <div class="rounded-md border border-border p-4" data-testid="task-decisions">
        <h3 class="font-medium">What you are being asked</h3>

        <!-- `action` is what tells a decided task from one closed with no
             decision, such as a correction its owner's resubmit closed (#773).
             Both are `COMPLETED`, so the status cannot. -->
        <p v-if="!open" class="mt-2 text-sm text-muted-foreground" data-testid="task-decided">
          {{ task.action ? 'This task has been decided.' : 'This task is no longer open.' }}
          It is here so you can see what happened.
        </p>

        <template v-else>
          <!-- The reason, entered with the decision rather than after it. The
               box is above the buttons because that is the order the two are
               done in, and a field below the control that sends it reads as an
               afterthought. -->
          <div v-if="offered.length" class="mt-3 space-y-2" data-testid="task-comment">
            <Label for="decision-comment">
              Reason
              <span v-if="commentEverRequired" class="text-destructive">*</span>
              <span v-else class="font-normal text-muted-foreground"> (optional)</span>
            </Label>

            <Textarea
              id="decision-comment"
              v-model="comment"
              :rows="3"
              :disabled="busy"
              :invalid="missingComment"
              described-by="decision-comment-help"
              placeholder="Why you are deciding this way"
            />

            <p
              v-if="missingComment"
              id="decision-comment-help"
              class="text-sm text-destructive"
              data-testid="comment-required"
            >
              This decision needs a reason. It is recorded with the decision and shown to whoever
              raised the document.
            </p>
            <p v-else id="decision-comment-help" class="text-sm text-muted-foreground">
              Recorded with the decision and shown in the document's approval history.
            </p>
          </div>

          <div class="mt-3 flex flex-wrap gap-2">
            <Button
              v-if="claimable"
              variant="outline"
              :disabled="busy"
              data-testid="claim-task"
              @click="claim"
            >
              Claim it
            </Button>

            <Button
              v-for="decision in offered"
              :key="decision.action"
              :variant="DECISION_VARIANTS[decision.action as DecisionAction]"
              :disabled="busy"
              :data-testid="`decide-${decision.action}`"
              @click="decide(decision)"
            >
              {{ DECISION_LABELS[decision.action as DecisionAction] }}
              <!-- Only where the action has one edge. Where it has several, the
                   engine chooses when the decision arrives, and a button naming
                   one of them names the wrong one for every document that goes
                   the other way (#271). -->
              <template v-if="decision.edges === 1"> → {{ decision.toStateName }}</template>
              <span v-if="decision.requiresComment" aria-hidden="true"> *</span>
            </Button>
          </div>

          <!-- Handing it over is not a decision, so it is not in the row of
               them: nothing about the document is answered and the process does
               not move. It sits below, as the thing you do *instead* of
               deciding. (FR-WF-009, FR-TASK-008; #184) -->
          <div v-if="handOverable" class="mt-4 border-t border-border pt-4">
            <Button
              v-if="!handingOver"
              variant="outline"
              size="sm"
              :disabled="busy"
              data-testid="start-hand-over"
              @click="startHandOver"
            >
              Hand it over…
            </Button>

            <div v-else class="space-y-3" data-testid="hand-over">
              <p class="text-sm text-muted-foreground">
                They decide it in your place. The record keeps your name beside theirs — it is still
                your approval.
              </p>

              <p
                v-if="!canPickPeople"
                class="text-sm text-destructive"
                data-testid="hand-over-unavailable"
              >
                You cannot see the list of people to hand this to. Ask an administrator for
                permission to view users.
              </p>

              <template v-else>
                <div class="space-y-2">
                  <SearchSelect
                    id="delegate-user"
                    v-model="delegateUserId"
                    label="Hand it to"
                    placeholder="Choose somebody"
                    search-placeholder="Search by name, username or email"
                    :disabled="busy"
                    :source="peopleSource"
                    test-id="delegate-user"
                    @pick="recipient = $event"
                  />
                </div>

                <div class="space-y-2">
                  <Label for="hand-over-reason">
                    Why
                    <span class="font-normal text-muted-foreground">(optional)</span>
                  </Label>
                  <Textarea
                    id="hand-over-reason"
                    v-model="handOverReason"
                    :rows="2"
                    :disabled="busy"
                    described-by="hand-over-reason-help"
                    placeholder="Off from tomorrow"
                  />
                  <p id="hand-over-reason-help" class="text-sm text-muted-foreground">
                    Recorded against this task, not against the document — nothing has been decided.
                  </p>
                </div>
              </template>

              <div class="flex flex-wrap gap-2">
                <Button
                  v-if="canPickPeople"
                  :disabled="busy || !delegateUserId"
                  data-testid="confirm-hand-over"
                  @click="handOver"
                >
                  Hand it over
                </Button>
                <Button
                  variant="outline"
                  :disabled="busy"
                  data-testid="cancel-hand-over"
                  @click="cancelHandOver"
                >
                  Cancel
                </Button>
              </div>
            </div>
          </div>

          <!-- Shown and not offered. A definition may declare a transition this
               screen does not decide; drawing a button for it would produce a
               refusal from a control the product itself put there.

               **The sentence ends after the list rather than before a full
               stop**, which is what fixes the stray space #264 AC4 names: the
               period used to follow the `v-for` on its own line, and the
               template's newline came with it. -->
          <p
            v-if="deferred.length"
            class="mt-3 text-sm text-muted-foreground"
            data-testid="task-deferred"
          >
            The definition also declares
            <template
              v-for="(decision, index) in deferred"
              :key="`${decision.action}-${decision.toState}`"
            >
              <span class="font-medium">{{ decision.action }}</span>
              <span> → {{ decision.toStateName }}</span>
              <span v-if="index < deferred.length - 1">, </span>
            </template>
            from this state. Those are not decided here — a transition this screen does not offer is
            moved by the engine, from the document, or by nothing at all.
          </p>
        </template>
      </div>

      <div>
        <Button variant="outline" size="sm" @click="router.push({ name: 'tasks' })">
          Back to my tasks
        </Button>
      </div>
    </template>
  </section>
</template>
