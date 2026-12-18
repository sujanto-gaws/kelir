import { createApp, defineAsyncComponent, h } from 'vue'

import {
  BUILDERS_HOST,
  createPointerFocus,
  detailPathToPointer,
  type BuildersHost,
} from '@kelir/builders'
import { FormBuilderCanvas, createFormBuilder } from '@kelir/builders/form-builder'
import { JsonLogicBuilder } from '@kelir/builders/logic-builder'
import { JfssForm } from '@kelir/builders/renderer'
import type {
  DocumentStatus,
  JfssDefinition,
  JwssDefinition,
  LookupOption,
  Page,
  ValidationDetail,
} from '@kelir/builders/types'
import { Alert } from '@kelir/builders/ui/alert'
import { Badge } from '@kelir/builders/ui/badge'
import { Button } from '@kelir/builders/ui/button'
import { Checkbox } from '@kelir/builders/ui/checkbox'
import { ConfirmDialog } from '@kelir/builders/ui/confirm-dialog'
import { Dialog } from '@kelir/builders/ui/dialog'
import { Input } from '@kelir/builders/ui/input'
import { Label } from '@kelir/builders/ui/label'
import { Select } from '@kelir/builders/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@kelir/builders/ui/table'
import { Textarea } from '@kelir/builders/ui/textarea'
import { cn } from '@kelir/builders/ui/utils'
import {
  createWorkflowPointerFocus,
  WorkflowStateCard,
  WorkflowTransitionRow,
} from '@kelir/builders/workflow-builder'

import './main.css'

/** Lazy, as Kelir's editor page loads it, so the graph keeps its own chunk. */
const WorkflowGraph = defineAsyncComponent(() => import('@kelir/builders/workflow-graph'))

/** Sample options, as Kelir Studio's lookup preview shows them. */
const host: BuildersHost = {
  listLookupOptions: async (): Promise<Page<LookupOption>> => ({
    items: [{ value: 'sample-1', label: 'Sample supplier', description: 'SUP-0001' }],
    meta: { page: 1, pageSize: 20, total: 1 },
  }),
}

const definition: JfssDefinition = {
  formId: 'smoke',
  version: '2.0.1',
  title: 'Smoke',
  components: [
    {
      id: 'title',
      role: 'data',
      type: 'textfield',
      key: 'title',
      label: 'Title',
      validation: { type: 'string', required: true },
    },
  ],
} as unknown as JfssDefinition

const workflow = { states: [], transitions: [] } as unknown as JwssDefinition
const status: DocumentStatus = 'DRAFT'
const details: ValidationDetail[] = [
  { path: 'title', rule: 'required', code: 'REQUIRED', message: 'Title is required' },
]

/** Everything else the subpaths export that this page does not draw, so each is compiled. */
export const surface = {
  createFormBuilder,
  createPointerFocus,
  createWorkflowFocus: () => createWorkflowPointerFocus(() => workflow),
  components: [
    Badge,
    Button,
    Checkbox,
    ConfirmDialog,
    Dialog,
    FormBuilderCanvas,
    Input,
    JsonLogicBuilder,
    Label,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeader,
    TableRow,
    Textarea,
    WorkflowGraph,
    WorkflowStateCard,
    WorkflowTransitionRow,
  ],
}

createApp({
  render: () =>
    h('main', { class: cn('space-y-4 p-6', status === 'DRAFT' && 'bg-background') }, [
      h(Alert, null, () => `First detail at ${detailPathToPointer(details[0].path)}`),
      h(JfssForm, { definition, serverViolations: details }),
    ]),
})
  .provide(BUILDERS_HOST, host)
  .mount('#app')
