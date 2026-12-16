//! Workflow domain types (FR-WF-001..004, 006, 007, 013, 014).

pub mod approval_time;
pub mod definition;
pub mod instance;
pub mod task;

pub use kelir_schema::workflow::domain::{graph, jwss, task_type};

pub use approval_time::ApprovalTime;
pub use definition::{
    validate_create, validate_update, CreateWorkflowRequest, DefinitionNamingRole,
    UpdateWorkflowRequest, WorkflowDefinition, WorkflowDefinitionQuery, WorkflowDefinitionStatus,
    WorkflowDefinitionSummary,
};
pub use graph::{
    department_references, role_references, AssigneeType, AssignmentRule, DepartmentReference,
    Graph, RoleReference, State, TaskSpec, Transition, TransitionAction,
};
pub use instance::{
    InstanceOutcome, InstanceStatus, WorkflowHistoryEntry, WorkflowInstance, WorkflowVariable,
};
pub use task::{
    Assignment, DecisionAction, DecisionRequest, DelegateRequest, OpenTaskNeedingRole,
    ReassignTarget, ReassignTaskRequest, TaskStatus, WorkflowTask,
};
pub use task_type::{TaskType, TaskTypeRefusal};
