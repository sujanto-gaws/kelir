/**
 * `@kelir/builders/workflow-graph`: the read-only workflow graph, alone
 * (ADR-0046, ADR-0056 §2). Its default export is the component, so
 * `defineAsyncComponent(() => import('@kelir/builders/workflow-graph'))`
 * splits it, Vue Flow, dagre and Vue Flow's stylesheets into their own chunk.
 */
export { default, default as WorkflowGraph } from './WorkflowGraph.vue'
export * from './workflowGraphLayout'
