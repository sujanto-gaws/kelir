//! Routes over workflow definitions, instances and tasks (FR-WF-001..004, 006,
//! 007, 013, 014).
//!
//! Every route requires a token: taking [`Authenticated`] is what enforces it
//! (FR-API-008), and each handler's service names the permission it needs.
//!
//! # Two verb sub-resources, and each is a transaction rather than a field
//!
//! * `POST /definitions/{id}/publication` — publishing, which fixes a revision
//!   for every instance that will run it. `rad::handlers`' spelling for the same
//!   operation on a form; two names for one thing across two modules would be a
//!   difference with no reason behind it.
//! * `POST /definitions/{id}/deprecation` — deprecating a published revision,
//!   so new documents stop routing to it (**D-101** B, #573). The noun form
//!   `/publication` uses, because it is the same kind of act on the same row.
//! * `POST /tasks/{id}/claim`, `POST /tasks/{id}/decision` and
//!   `POST /tasks/{id}/delegation` — taking a task, deciding it, and handing it
//!   to somebody else. Each has its own preconditions, which is why none of them
//!   is a `PUT` of a field.
//! * `POST /tasks/{id}/reassign` — an administrator moving an open task to a
//!   user or a role (FR-WF-017, #512). A verb, as naming convention §5 spells a
//!   non-CRUD action and as #512 named the route.
//!
//! # Why the delegation route is here and not at `/tasks/{id}/delegate`
//!
//! The [System Design Document](../../../../docs/design/01.%20System%20Design%20Document.md)
//! §12.2 planned it under `/tasks`, beside the inbox. It lands here instead, and
//! the design document has been corrected rather than the code bent to it.
//! `/api/v1/tasks` is [`crate::modules::task_inbox`], whose own module
//! documentation says in as many words that **acting on a task is not there** —
//! it surfaces what is waiting for you, and the two things you can already do to
//! a task are the two routes above. A third verb split across two path prefixes
//! would be a difference between endpoints with no reason behind it, and the
//! inbox module would have to grow a service that writes.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use uuid::Uuid;

use super::domain::{
    CreateWorkflowRequest, DecisionRequest, DelegateRequest, ReassignTaskRequest,
    UpdateWorkflowRequest, WorkflowDefinition, WorkflowDefinitionQuery, WorkflowDefinitionSummary,
    WorkflowTask,
};
use super::service::instance::DocumentWorkflow;
use super::service::task::DecisionResult;
use super::service::{
    definition as definition_service, instance as instance_service, task as task_service,
};
use crate::error::AppError;
use crate::extract::{DryRun, DryRunQuery, JsonBody, PathParam, QueryParams};
use crate::middleware::auth::Authenticated;
use crate::response::{DryRunReport, ItemEnvelope, ListEnvelope, Written};
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/definitions",
            get(list_definitions).post(create_definition),
        )
        .route(
            "/definitions/{id}",
            get(get_definition)
                .put(update_definition)
                .delete(delete_definition),
        )
        .route("/definitions/{id}/publication", post(publish_definition))
        .route("/definitions/{id}/deprecation", post(deprecate_definition))
        .route("/definitions/{id}/revisions", post(create_revision))
        .route("/instances/{id}", get(get_instance))
        .route("/tasks/{id}/claim", post(claim_task))
        .route("/tasks/{id}/decision", post(decide_task))
        .route("/tasks/{id}/delegation", post(delegate_task))
        .route("/tasks/{id}/reassign", post(reassign_task))
}

#[utoipa::path(
    get, path = "/api/v1/workflow/definitions", tag = "workflow",
    params(WorkflowDefinitionQuery),
    responses(
        (status = 200, description = "Workflow definitions in the caller's tenant", body = [WorkflowDefinitionSummary]),
        (status = 403, description = "Missing workflow:definition:read"),
        (status = 422, description = "A query parameter that does not parse, such as a status outside the vocabulary")
    ),
    security(("bearer" = []))
)]
async fn list_definitions(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<WorkflowDefinitionQuery>,
) -> Result<Json<ListEnvelope<WorkflowDefinitionSummary>>, AppError> {
    let (definitions, meta) = definition_service::list_definitions(&state, &caller, &query).await?;

    Ok(Json(ListEnvelope::new(definitions, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/workflow/definitions/{id}", tag = "workflow",
    responses(
        (status = 200, description = "The definition, with its JWSS document", body = WorkflowDefinition),
        (status = 404, description = "No such definition")
    ),
    security(("bearer" = []))
)]
async fn get_definition(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<WorkflowDefinition>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        definition_service::get_definition(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/definitions", tag = "workflow",
    params(DryRunQuery),
    request_body = CreateWorkflowRequest,
    responses(
        (status = 200, description = "dryRun=true, and the save would succeed: nothing is stored, and the answer says whether a publish of it would be refused, and why", body = DryRunReport),
        (status = 201, description = "Created as revision 1, in DRAFT", body = WorkflowDefinition),
        (status = 403, description = "Missing workflow:definition:create"),
        (status = 409, description = "That workflow key already has revisions"),
        (status = 422, description = "The definition is not a valid JWSS document, or its graph does not terminate. A blank workflowKey or name is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797)")
    ),
    security(("bearer" = []))
)]
async fn create_definition(
    State(state): State<AppState>,
    caller: Authenticated,
    dry_run: DryRun,
    JsonBody(request): JsonBody<CreateWorkflowRequest>,
) -> Result<Response, AppError> {
    let written = definition_service::create_definition(&state, &caller, request, dry_run).await?;

    Ok(written.respond(StatusCode::CREATED))
}

#[utoipa::path(
    put, path = "/api/v1/workflow/definitions/{id}", tag = "workflow",
    params(DryRunQuery),
    request_body = UpdateWorkflowRequest,
    responses(
        (status = 200, description = "Updated; or, under dryRun=true, nothing is stored and the body is a DryRunReport saying whether a publish of it would be refused, and why", body = Written<WorkflowDefinition>),
        (status = 404, description = "No such definition"),
        (status = 422, description = "The revision is published, or the definition is invalid. A name sent blank is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797). A description sent blank is stored as the empty string")
    ),
    security(("bearer" = []))
)]
async fn update_definition(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    dry_run: DryRun,
    JsonBody(request): JsonBody<UpdateWorkflowRequest>,
) -> Result<Response, AppError> {
    let written =
        definition_service::update_definition(&state, &caller, id, request, dry_run).await?;

    Ok(written.respond(StatusCode::OK))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/definitions/{id}/publication", tag = "workflow",
    responses(
        (status = 200, description = "Published, and its states and transitions projected", body = WorkflowDefinition),
        (status = 403, description = "Missing workflow:definition:publish"),
        (status = 404, description = "No such definition"),
        (status = 409, description = "The revision is not a draft"),
        (status = 422, description = "VALIDATION_ERROR. The stored definition does not satisfy \
                                      the JWSS structural rules; or, each place one detail, in \
                                      this order (JWSS §5.3, §6.4): a ROLE rule carries a \
                                      departmentScope (ROLE_TAKES_NO_SCOPE, D-114); a condition \
                                      or variable source reads a path the engine does not build \
                                      or works one out as it runs (CONDITION_PATH_NOT_BUILT, \
                                      CONDITION_PATH_COMPUTED); a role it names is not live \
                                      (ROLE_NOT_LIVE, D-111); a DEPARTMENT_ROLE names a \
                                      department code that is not a live department of the \
                                      tenant (DEPARTMENT_NOT_LIVE, D-142). The revision stays a \
                                      draft and nothing is written")
    ),
    security(("bearer" = []))
)]
async fn publish_definition(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<WorkflowDefinition>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        definition_service::publish_definition(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/definitions/{id}/deprecation", tag = "workflow",
    responses(
        (status = 200, description = "Deprecated: new documents stop routing to this revision. \
                                      Approvals already running on it carry on, since an instance \
                                      pins its revision. A document type still bound to it stays \
                                      bound, and its next submission is refused with 422 \
                                      WORKFLOW_NOT_PUBLISHED until the type is bound to a published \
                                      revision", body = WorkflowDefinition),
        (status = 403, description = "Missing workflow:definition:deprecate"),
        (status = 404, description = "No such definition in the caller's tenant"),
        (status = 409, description = "The revision is a draft, or is already deprecated")
    ),
    security(("bearer" = []))
)]
async fn deprecate_definition(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<WorkflowDefinition>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        definition_service::deprecate_definition(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/definitions/{id}/revisions", tag = "workflow",
    params(DryRunQuery),
    request_body = UpdateWorkflowRequest,
    responses(
        (status = 200, description = "dryRun=true, and the save would succeed: nothing is stored, and the answer says whether a publish of it would be refused, and why", body = DryRunReport),
        (status = 201, description = "The next revision, as a draft", body = WorkflowDefinition),
        (status = 403, description = "Missing workflow:definition:create"),
        (status = 404, description = "No such definition"),
        (status = 422, description = "A name sent blank is REQUIRED. A description sent blank is stored as the empty string; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797)")
    ),
    security(("bearer" = []))
)]
async fn create_revision(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    dry_run: DryRun,
    JsonBody(request): JsonBody<UpdateWorkflowRequest>,
) -> Result<Response, AppError> {
    let written =
        definition_service::create_revision(&state, &caller, id, request, dry_run).await?;

    Ok(written.respond(StatusCode::CREATED))
}

#[utoipa::path(
    delete, path = "/api/v1/workflow/definitions/{id}", tag = "workflow",
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "No such definition"),
        (status = 409, description = "Approvals are still running against this revision. The \
                                      message names POST /api/v1/workflow/definitions/{id}/deprecation, \
                                      which stops new documents routing to it")
    ),
    security(("bearer" = []))
)]
async fn delete_definition(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<StatusCode, AppError> {
    definition_service::delete_definition(&state, &caller, id).await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workflow/instances/{id}", tag = "workflow",
    responses(
        (status = 200, description = "The running process, its variables and its tasks", body = DocumentWorkflow),
        (status = 403, description = "Missing workflow:instance:read"),
        (status = 404, description = "No such instance")
    ),
    security(("bearer" = []))
)]
async fn get_instance(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<DocumentWorkflow>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        instance_service::get_instance(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/tasks/{id}/claim", tag = "workflow",
    responses(
        (status = 200, description = "Claimed, and now assigned to the caller", body = WorkflowTask),
        (status = 403, description = "Missing workflow:task:execute, or the caller does not hold the candidate role"),
        (status = 404, description = "No such task"),
        (status = 409, description = "Somebody else claimed it, or it is no longer open"),
        (status = 422, description = "Nobody can decide the task: every decision edge out of its state \
                                      names a role, department or person that does not resolve \
                                      (ASSIGNMENT_UNRESOLVED, #761). Checked before the claim is taken, \
                                      so a task already claimed that has become undecidable answers \
                                      this rather than 409")
    ),
    security(("bearer" = []))
)]
async fn claim_task(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<WorkflowTask>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        task_service::claim_task(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/tasks/{id}/decision", tag = "workflow",
    request_body = DecisionRequest,
    responses(
        (status = 200, description = "Decided; the process moved and the document's status followed", body = DecisionResult),
        (status = 403, description = "Missing workflow:task:execute, or this task is not the caller's"),
        (status = 404, description = "No such task"),
        (status = 409, description = "The task was already decided, or the process moved underneath \
                                      the decision, or this document carries a master-data change \
                                      whose record is no longer at PENDING_APPROVAL (#322) or whose \
                                      change holds only blank values and would alter nothing \
                                      (#1045; reject it to close the task)"),
        (status = 422, description = "The definition has no such transition from where the process is, \
                                      or the transition requires a comment and none was given \
                                      (COMMENT_REQUIRED; a blank comment is none, and blank is \
                                      whitespace or a code point that shows nothing, such as \
                                      U+200B or U+FEFF, #797), or the comment is too long")
    ),
    security(("bearer" = []))
)]
async fn decide_task(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<DecisionRequest>,
) -> Result<Json<ItemEnvelope<DecisionResult>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        task_service::decide(&state, &caller, id, request.action, request.comment).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/tasks/{id}/delegation", tag = "workflow",
    request_body = DelegateRequest,
    responses(
        (status = 200, description = "Handed over; it is now the delegate's task and the process has not moved", body = WorkflowTask),
        (status = 403, description = "Missing workflow:task:execute, or this task is somebody else's to hand over"),
        (status = 404, description = "No such task"),
        (status = 409, description = "The task is no longer open, or is unclaimed and so has no holder to hand it over"),
        (status = 422, description = "The delegate is not an active user in this tenant, is the caller, \
                                      or the comment is too long")
    ),
    security(("bearer" = []))
)]
async fn delegate_task(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<DelegateRequest>,
) -> Result<Json<ItemEnvelope<WorkflowTask>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        task_service::delegate(&state, &caller, id, request).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/workflow/tasks/{id}/reassign", tag = "workflow",
    request_body = ReassignTaskRequest,
    responses(
        (status = 200, description = "Reassigned: held by the user named, or offered unclaimed to the role \
                                      named. The process has not moved", body = WorkflowTask),
        (status = 403, description = "Missing workflow:task:reassign"),
        (status = 404, description = "No such task in the caller's tenant"),
        (status = 409, description = "The task is no longer open"),
        (status = 422, description = "The request names both a user and a role, or neither; the user or \
                                      role is not live in this tenant (ASSIGNMENT_UNRESOLVED); the user \
                                      satisfies none of the APPROVE, REJECT or RETURN edges out of the \
                                      current state, or the role is named by none of them \
                                      (TARGET_CANNOT_DECIDE); or the comment is too long")
    ),
    security(("bearer" = []))
)]
async fn reassign_task(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<ReassignTaskRequest>,
) -> Result<Json<ItemEnvelope<WorkflowTask>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        task_service::reassign(&state, &caller, id, request).await?,
    )))
}
