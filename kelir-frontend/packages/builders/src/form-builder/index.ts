/**
 * `@kelir/builders/form-builder`: the form builder, its canvas and its
 * properties panel. **It carries the drag library** (ADR-0046), so only a
 * router-lazy page imports it.
 */
export { default as FormBuilderCanvas } from './FormBuilderCanvas.vue'
export { default as FormBuilderPalette } from './FormBuilderPalette.vue'
export { default as FormPropertiesPanel } from './FormPropertiesPanel.vue'
export * from './builderRegistry'
export * from './expressionScope'
export * from './formTree'
export * from './propertyEdits'
export * from './useFormBuilder'
