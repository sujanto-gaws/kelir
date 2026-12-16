//! Routes over documents (FR-DOC-001..007, 011, 013, 014).
//!
//! Every route requires a token: taking [`Authenticated`] is what enforces it
//! (FR-API-008), and each handler's service names the permission it needs.
//!
//! # Three sub-resources, and each is a verb or a part rather than a field
//!
//! * `POST /{id}/submission` — the submit. A **verb sub-resource** (naming
//!   convention §5), because it is a transaction that takes a number rather than
//!   a value somebody sets.
//! * `PUT /{id}/status` — the transition, for the same reason and with its own
//!   permission (#169 AC2, the shape #99 established).
//! * `GET /{id}/linked-entity` — the resolution, separate because it is the one
//!   read on this surface that another module's permission governs
//!   ([`super::service::link`]).
//!
//! `GET /{id}/status-history` is a part of the document rather than a resource
//! beside it, and it needs nothing but the document's own read permission.
//!
//! `GET /{id}/workflow` is the other side of the seam and is **not** a part of
//! the document: it reads the workflow module's rows, so it requires that
//! module's `workflow:instance:read` and delegates to its service. The route
//! lives here because a workspace asks "what is deciding *this document*", and
//! the answer is addressed by the document's id.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use uuid::Uuid;

use super::domain::{
    CreateDocumentRequest, Document, DocumentQuery, DocumentSummary, ResolvedEntity,
    TransitionRequest, TransitionResult, UpdateDocumentRequest,
};
use super::service::{self, StatusHistoryEntry};
use crate::error::AppError;
use crate::extract::{JsonBody, PathParam, QueryParams};
use crate::middleware::auth::Authenticated;
use crate::modules::workflow::domain::WorkflowHistoryEntry;
use crate::modules::workflow::service::instance::{self as workflow_instance, DocumentWorkflow};
use crate::response::{ItemEnvelope, ListEnvelope, Pagination};
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list_documents).post(create_document))
        .route(
            "/{id}",
            get(get_document)
                .put(update_document)
                .delete(delete_document),
        )
        .route("/{id}/submission", post(submit_document))
        .route("/{id}/status", put(transition_document))
        .route("/{id}/status-history", get(status_history))
        .route("/{id}/linked-entity", get(resolve_linked_entity))
        .route("/{id}/workflow", get(document_workflow))
        .route("/{id}/workflow/history", get(document_workflow_history))
}

#[utoipa::path(
    get, path = "/api/v1/documents", tag = "document",
    params(DocumentQuery),
    responses(
        (status = 200, description = "Documents in the caller's tenant, newest first", body = [DocumentSummary]),
        (status = 403, description = "Missing document:read"),
        (status = 422, description = "A filter names a value that is not one of the allowed ones")
    ),
    security(("bearer" = []))
)]
async fn list_documents(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<DocumentQuery>,
) -> Result<Json<ListEnvelope<DocumentSummary>>, AppError> {
    let (documents, meta) = service::list_documents(&state, &caller, &query).await?;

    Ok(Json(ListEnvelope::new(documents, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/documents/{id}", tag = "document",
    responses(
        (status = 200, description = "The document with its metadata and its link identifiers", body = Document),
        (status = 404, description = "No such document")
    ),
    security(("bearer" = []))
)]
async fn get_document(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<Document>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::get_document(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/documents", tag = "document",
    request_body = CreateDocumentRequest,
    responses(
        (status = 201, description = "Created as a draft, with its reference assigned and its form revision pinned", body = Document),
        (status = 403, description = "Missing document:create"),
        (status = 422, description = "Validation failed, the type does not exist, the type binds a form revision that is deprecated (NOT_PUBLISHED at documentTypeId, #1139), or the form data is not what its definition accepts. A blank title is REQUIRED and a blank metadata key EMPTY_KEY; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797). A requestedForDepartmentId that is not a live department of the caller's tenant (another tenant's, a soft-deleted one, or none; an INACTIVE one is accepted), or a requestedForFacilityId that is not a live facility of the caller's tenant (another tenant's, a soft-deleted one, or none; any record status is accepted), is a NOT_FOUND detail at that field, the same for each (#906, #902, #1112)")
    ),
    security(("bearer" = []))
)]
async fn create_document(
    State(state): State<AppState>,
    caller: Authenticated,
    JsonBody(request): JsonBody<CreateDocumentRequest>,
) -> Result<(StatusCode, Json<ItemEnvelope<Document>>), AppError> {
    let document = service::create_document(&state, &caller, request).await?;

    Ok((StatusCode::CREATED, Json(ItemEnvelope::new(document))))
}

#[utoipa::path(
    put, path = "/api/v1/documents/{id}", tag = "document",
    request_body = UpdateDocumentRequest,
    responses(
        (status = 200, description = "Updated; a metadata object that is sent replaces the stored set", body = Document),
        (status = 404, description = "No such document"),
        (status = 409, description = "The document is no longer a draft"),
        (status = 422, description = "Validation failed, or the form data is not what its definition accepts. A blank title is REQUIRED and a blank metadata key EMPTY_KEY; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797). A requestedForDepartmentId that is not a live department of the caller's tenant (another tenant's, a soft-deleted one, or none; an INACTIVE one is accepted), or a requestedForFacilityId that is not a live facility of the caller's tenant (another tenant's, a soft-deleted one, or none; any record status is accepted), is a NOT_FOUND detail at that field, the same for each (#906, #902, #1112); one the request does not name is not checked")
    ),
    security(("bearer" = []))
)]
async fn update_document(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<UpdateDocumentRequest>,
) -> Result<Json<ItemEnvelope<Document>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::update_document(&state, &caller, id, request).await?,
    )))
}

#[utoipa::path(
    delete, path = "/api/v1/documents/{id}", tag = "document",
    responses(
        (status = 204, description = "The draft is discarded"),
        (status = 404, description = "No such document"),
        (status = 409, description = "The document is not a draft; cancel it through PUT /status instead")
    ),
    security(("bearer" = []))
)]
async fn delete_document(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<StatusCode, AppError> {
    service::delete_document(&state, &caller, id).await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/api/v1/documents/{id}/submission", tag = "document",
    responses(
        (status = 200, description = "Submitted, with its number assigned and the server's own form data stored", body = Document),
        (status = 403, description = "Missing document:submit"),
        (status = 404, description = "No such document"),
        (status = 409, description = "The document is not a draft or a returned document, or its workflow changed while it was being submitted, or, for a governed master-data change: another change to its record is in flight, a returned document now links a record other than the one its open change was raised against, or that record is no longer at PENDING_APPROVAL (#1017)"),
        (status = 422, description = "The form data does not satisfy its definition, the type has no numbering rule, or its selected workflow binding cannot start an approval: WORKFLOW_NOT_PUBLISHED at documentTypeId for a deleted or deprecated revision of the tenant, WORKFLOW_NOT_FOUND there for one of another tenant or none (#774), or a governed master-data change would alter nothing (CHANGE_EMPTY at formData; a blank value is no change, so a change of only blanks is empty, #1045)")
    ),
    security(("bearer" = []))
)]
async fn submit_document(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<Document>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::submit_document(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    put, path = "/api/v1/documents/{id}/status", tag = "document",
    request_body = TransitionRequest,
    responses(
        (status = 200, description = "Moved; both ends are reported", body = TransitionResult),
        (status = 403, description = "Missing document:transition"),
        (status = 404, description = "No such document"),
        (status = 409, description = "The document changed while the transition was being applied"),
        (status = 422, description = "That transition is not legal from where the document is")
    ),
    security(("bearer" = []))
)]
async fn transition_document(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<TransitionRequest>,
) -> Result<Json<ItemEnvelope<TransitionResult>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::transition(&state, &caller, id, request).await?,
    )))
}

#[utoipa::path(
    get, path = "/api/v1/documents/{id}/status-history", tag = "document",
    responses(
        (status = 200, description = "How the document got where it is, oldest first", body = [StatusHistoryEntry]),
        (status = 404, description = "No such document")
    ),
    security(("bearer" = []))
)]
async fn status_history(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<Vec<StatusHistoryEntry>>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::status_history(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    get, path = "/api/v1/documents/{id}/linked-entity", tag = "document",
    responses(
        (status = 200, description = "The linked record, resolved", body = ResolvedEntity),
        (status = 403, description = "Missing the linked entity's own read permission — a document does not open what the master-data surface does not"),
        (status = 404, description = "No such document, no link on it, or the linked record has been retired")
    ),
    security(("bearer" = []))
)]
async fn resolve_linked_entity(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<ResolvedEntity>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::resolve_link(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    get, path = "/api/v1/documents/{id}/workflow", tag = "document",
    responses(
        (status = 200, description = "The process deciding this document, its variables and its tasks", body = DocumentWorkflow),
        (status = 403, description = "Missing workflow:instance:read"),
        (status = 404, description = "No such document, or no process has been started for it")
    ),
    security(("bearer" = []))
)]
async fn document_workflow(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<DocumentWorkflow>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        workflow_instance::workflow_of_document(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    get, path = "/api/v1/documents/{id}/workflow/history", tag = "document",
    params(Pagination),
    responses(
        (status = 200, description = "How this document got here: one entry per transition, oldest first", body = [WorkflowHistoryEntry]),
        (status = 403, description = "Missing workflow:instance:read"),
        (status = 404, description = "No such document")
    ),
    security(("bearer" = []))
)]
async fn document_workflow_history(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    QueryParams(pagination): QueryParams<Pagination>,
) -> Result<Json<ListEnvelope<WorkflowHistoryEntry>>, AppError> {
    let (entries, meta) =
        workflow_instance::history_of_document(&state, &caller, id, &pagination).await?;

    Ok(Json(ListEnvelope::new(entries, meta)))
}
