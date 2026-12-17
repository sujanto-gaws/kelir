//! Routes over form and list definitions (FR-RAD-002, FR-RAD-003).
//!
//! Every route here requires a token: taking [`Authenticated`] is what enforces
//! it (FR-API-008), and each handler's service names the permission it needs.
//!
//! **There is no builder UI behind these and this does not narrow one.** The
//! builder is FR-RAD-004 and stays in Phase 7 under decision **D-2**; what this
//! module offers is storage and retrieval of a definition somebody produced,
//! which is what #157's document type binds and what Sprint 8's renderer reads.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use uuid::Uuid;

use super::domain::action::{Action, ActionContext};
use super::domain::menu::{CreateMenuRequest, MenuEntry, UpdateMenuRequest};
use super::domain::render::RenderableList;
use super::domain::submission::{Submission, SubmitFormRequest};
use super::domain::{
    CreateFormRequest, CreateListRequest, Form, FormQuery, FormSummary, ListDefinition,
    ListDefinitionQuery, ListSummary, LookupOption, LookupQuery, LookupSource, UpdateFormRequest,
    UpdateListRequest,
};
use super::service;
use super::service::render::{ListRow, RowQuery};
use crate::error::AppError;
use crate::extract::{DryRun, DryRunQuery, JsonBody, PathParam, QueryParams};
use crate::middleware::auth::Authenticated;
use crate::response::{DryRunReport, ItemEnvelope, ListEnvelope, Written};
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/forms", get(list_forms).post(create_form))
        .route(
            "/forms/{id}",
            get(get_form).put(update_form).delete(delete_form),
        )
        // Publishing is a verb sub-resource rather than a field on the update
        // payload, for the reason a lifecycle transition is one (#99, naming
        // convention §5): it is not a field edit, it needs its own permission,
        // and a `status` a caller could set to PUBLISHED would be a way past
        // that permission.
        .route("/forms/{id}/publish", post(publish_form))
        // Its opposite number, spelled as its sibling is (#1139, FR-RAD-014).
        .route("/forms/{id}/deprecate", post(deprecate_form))
        // A new revision is a new row, so it is a POST that creates something
        // under the revision it is derived from.
        .route("/forms/{id}/revisions", post(create_revision))
        // A filled-in form, as a sub-collection of the revision it was filled
        // in against (naming convention §5). Not `POST /forms/{id}/submit`: the
        // request creates a row that can be read back, which is a resource
        // rather than a verb — and the row is what makes JFSS S8.1's overwrite
        // provable rather than merely performed.
        .route("/forms/{id}/submissions", post(submit_form))
        .route("/lists", get(list_lists).post(create_list))
        .route(
            "/lists/{id}",
            get(get_list).put(update_list).delete(delete_list),
        )
        // The options a lookup field offers, as a sub-collection of the source
        // that produces them (naming convention §5). There is deliberately no
        // `GET /lookups` beside it: the sources are a static allow-list rather
        // than stored rows, and a form author discovers them from the refusal a
        // bad binding earns, which names every one of them. An endpoint whose
        // whole answer is four constants would be a surface to keep in step
        // with them for no reader that needs it.
        // **The render read, and it is deliberately not `/lists/{id}`.** That
        // route serves the builder: any status, `rad:list:read`, the definition
        // as stored. This one serves a renderer: `ACTIVE` only, `document:read`
        // — the permission of the rows behind it — and the definition resolved
        // against what can actually be drawn. A `?for=render` on the first
        // would be one endpoint answering two questions with two permissions,
        // which is the shape a reader cannot tell apart from a bug.
        //
        // By key rather than by id because a rendered list is reached from a
        // URL somebody bookmarks, and §5.6's unique index makes the key the
        // name a menu and a document type already use.
        .route("/lists/by-key/{list_key}", get(get_renderable_list))
        // The rows, as a sub-collection of the list that arranges them (naming
        // convention §5). By id: the caller has just been handed one by the
        // read above, and paging through a key would resolve it again per page.
        .route("/lists/{id}/rows", get(list_rows))
        .route("/lookups/{source}/options", get(list_lookup_options))
        // The configured actions of one context (§5.10). A query parameter
        // rather than `/actions/list`, because `context` selects a subset of
        // one collection rather than naming a different resource — naming
        // convention §5, and the same reading `GET /documents?status=` takes.
        .route("/actions", get(list_actions))
        // The configured navigation (§5.9, FR-RAD-004). Not paged, and the
        // handler says why.
        .route("/menus", get(list_menus).post(create_menu))
        .route(
            "/menus/{id}",
            get(get_menu).put(update_menu).delete(delete_menu),
        )
}

#[utoipa::path(
    get, path = "/api/v1/rad/forms", tag = "rad",
    params(FormQuery),
    responses(
        (status = 200, description = "Form definitions, without their documents", body = [FormSummary]),
        (status = 403, description = "Missing rad:form:read"),
        (status = 422, description = "A query parameter that does not parse, such as a status outside the vocabulary")
    ),
    security(("bearer" = []))
)]
async fn list_forms(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<FormQuery>,
) -> Result<Json<ListEnvelope<FormSummary>>, AppError> {
    let (forms, meta) = service::form::list_forms(&state, &caller, &query).await?;

    Ok(Json(ListEnvelope::new(forms, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/rad/forms/{id}", tag = "rad",
    responses(
        (status = 200, description = "The form definition, JFSS document included", body = Form),
        (status = 404, description = "No such form definition")
    ),
    security(("bearer" = []))
)]
async fn get_form(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<Form>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::form::get_form(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/rad/forms", tag = "rad",
    params(DryRunQuery),
    request_body = CreateFormRequest,
    responses(
        (status = 200, description = "dryRun=true, and the save would succeed: nothing is stored, and the answer says whether a publish of it would be refused, and why", body = DryRunReport),
        (status = 201, description = "Created as revision 1, in DRAFT", body = Form),
        (status = 409, description = "That formKey already has revisions"),
        (status = 422, description = "The definition is not JFSS, or uses an operator no registry approves. A blank formKey or title is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797)")
    ),
    security(("bearer" = []))
)]
async fn create_form(
    State(state): State<AppState>,
    caller: Authenticated,
    dry_run: DryRun,
    JsonBody(request): JsonBody<CreateFormRequest>,
) -> Result<Response, AppError> {
    let written = service::form::create_form(&state, &caller, request, dry_run).await?;

    Ok(written.respond(StatusCode::CREATED))
}

#[utoipa::path(
    put, path = "/api/v1/rad/forms/{id}", tag = "rad",
    params(DryRunQuery),
    request_body = UpdateFormRequest,
    responses(
        (status = 200, description = "Updated; or, under dryRun=true, nothing is stored and the body is a DryRunReport saying whether a publish of it would be refused, and why", body = Written<Form>),
        (status = 404, description = "No such form definition"),
        (status = 422, description = "The revision is published, or the definition is invalid. A title sent blank is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797)")
    ),
    security(("bearer" = []))
)]
async fn update_form(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    dry_run: DryRun,
    JsonBody(request): JsonBody<UpdateFormRequest>,
) -> Result<Response, AppError> {
    let written = service::form::update_form(&state, &caller, id, request, dry_run).await?;

    Ok(written.respond(StatusCode::OK))
}

#[utoipa::path(
    post, path = "/api/v1/rad/forms/{id}/publish", tag = "rad",
    responses(
        (status = 200, description = "Published; the revision is now immutable", body = Form),
        (status = 403, description = "Missing rad:form:publish"),
        (status = 404, description = "No such form definition"),
        (status = 409, description = "Only a draft can be published")
    ),
    security(("bearer" = []))
)]
async fn publish_form(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<Form>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::form::publish_form(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/rad/forms/{id}/deprecate", tag = "rad",
    responses(
        (status = 200, description = "Deprecated: a new document of a type bound to this revision \
                                      is refused with 422 NOT_PUBLISHED at documentTypeId until the \
                                      type is bound to a published revision. Documents already \
                                      pinned to it keep reading it; it stays listed, and a revision \
                                      can still be created from it", body = Form),
        (status = 403, description = "Missing rad:form:deprecate"),
        (status = 404, description = "No such form definition in the caller's tenant"),
        (status = 409, description = "The revision is a draft, or is already deprecated")
    ),
    security(("bearer" = []))
)]
async fn deprecate_form(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<Form>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::form::deprecate_form(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/rad/forms/{id}/revisions", tag = "rad",
    params(DryRunQuery),
    request_body = UpdateFormRequest,
    responses(
        (status = 200, description = "dryRun=true, and the save would succeed: nothing is stored, and the answer says whether a publish of it would be refused, and why", body = DryRunReport),
        (status = 201, description = "The next revision, in DRAFT", body = Form),
        (status = 404, description = "No such form definition"),
        (status = 422, description = "The definition is invalid")
    ),
    security(("bearer" = []))
)]
async fn create_revision(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    dry_run: DryRun,
    JsonBody(request): JsonBody<UpdateFormRequest>,
) -> Result<Response, AppError> {
    let written = service::form::create_revision(&state, &caller, id, request, dry_run).await?;

    Ok(written.respond(StatusCode::CREATED))
}

#[utoipa::path(
    post, path = "/api/v1/rad/forms/{id}/submissions", tag = "rad",
    request_body = SubmitFormRequest,
    responses(
        (status = 201, description = "Stored, carrying the server's own re-evaluated payload", body = Submission),
        (status = 403, description = "Missing rad:form:submit"),
        (status = 404, description = "No such form definition"),
        (status = 409, description = "That revision is not published"),
        (status = 422, description = "The payload failed validation, or an expression produced no value")
    ),
    security(("bearer" = []))
)]
async fn submit_form(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<SubmitFormRequest>,
) -> Result<(StatusCode, Json<ItemEnvelope<Submission>>), AppError> {
    let submission = service::submission::submit_form(&state, &caller, id, request).await?;

    Ok((StatusCode::CREATED, Json(ItemEnvelope::new(submission))))
}

#[utoipa::path(
    delete, path = "/api/v1/rad/forms/{id}", tag = "rad",
    responses(
        (status = 204, description = "Retired; the revision is soft-deleted"),
        (status = 404, description = "No such form definition")
    ),
    security(("bearer" = []))
)]
async fn delete_form(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<StatusCode, AppError> {
    service::form::delete_form(&state, &caller, id).await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/rad/lists", tag = "rad",
    params(ListDefinitionQuery),
    responses(
        (status = 200, description = "List definitions, without their columns and filters", body = [ListSummary]),
        (status = 403, description = "Missing rad:list:read"),
        (status = 422, description = "A query parameter that does not parse, such as a status outside the vocabulary")
    ),
    security(("bearer" = []))
)]
async fn list_lists(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<ListDefinitionQuery>,
) -> Result<Json<ListEnvelope<ListSummary>>, AppError> {
    let (lists, meta) = service::list::list_lists(&state, &caller, &query).await?;

    Ok(Json(ListEnvelope::new(lists, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/rad/lists/{id}", tag = "rad",
    responses(
        (status = 200, description = "The list definition with its columns and filters", body = ListDefinition),
        (status = 404, description = "No such list definition")
    ),
    security(("bearer" = []))
)]
async fn get_list(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<ListDefinition>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::list::get_list(&state, &caller, id).await?,
    )))
}

#[utoipa::path(
    post, path = "/api/v1/rad/lists", tag = "rad",
    request_body = CreateListRequest,
    responses(
        (status = 201, description = "Created", body = ListDefinition),
        (status = 409, description = "That listKey is already in use"),
        (status = 422, description = "Validation failed. A blank listKey or title, or a blank columnKey, filterKey or label of a column or filter, is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797). A column's dataType, format and width are each at most 40 characters, counted on the trimmed value that is stored, or TOO_LONG (#972); one sent blank is absent: it is not checked, is stored NULL and reads back null")
    ),
    security(("bearer" = []))
)]
async fn create_list(
    State(state): State<AppState>,
    caller: Authenticated,
    JsonBody(request): JsonBody<CreateListRequest>,
) -> Result<(StatusCode, Json<ItemEnvelope<ListDefinition>>), AppError> {
    let list = service::list::create_list(&state, &caller, request).await?;

    Ok((StatusCode::CREATED, Json(ItemEnvelope::new(list))))
}

#[utoipa::path(
    put, path = "/api/v1/rad/lists/{id}", tag = "rad",
    request_body = UpdateListRequest,
    responses(
        (status = 200, description = "Updated; a collection that is sent replaces the stored set", body = ListDefinition),
        (status = 404, description = "No such list definition"),
        (status = 422, description = "Validation failed. A title, columnKey, filterKey or label sent blank is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797). A column's dataType, format and width are each at most 40 characters, counted on the trimmed value that is stored, or TOO_LONG (#972); one sent blank is absent: it is not checked, is stored NULL and reads back null")
    ),
    security(("bearer" = []))
)]
async fn update_list(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<UpdateListRequest>,
) -> Result<Json<ItemEnvelope<ListDefinition>>, AppError> {
    Ok(Json(ItemEnvelope::new(
        service::list::update_list(&state, &caller, id, request).await?,
    )))
}

#[utoipa::path(
    delete, path = "/api/v1/rad/lists/{id}", tag = "rad",
    responses(
        (status = 204, description = "Retired; the list is soft-deleted"),
        (status = 404, description = "No such list definition")
    ),
    security(("bearer" = []))
)]
async fn delete_list(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<StatusCode, AppError> {
    service::list::delete_list(&state, &caller, id).await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/rad/lookups/{source}/options", tag = "rad",
    params(
        ("source" = String, Path,
         description = "Master-data source: customer, employee, facility or supplier",
         example = "supplier"),
        LookupQuery,
    ),
    responses(
        (status = 200, description = "One page of the options this lookup offers", body = [LookupOption]),
        (status = 403, description = "Missing the permission that opens the underlying master data"),
        (status = 404, description = "No such lookup source"),
        (status = 422, description = "The search is longer than anything it could match, or `source` holds a NUL")
    ),
    security(("bearer" = []))
)]
async fn list_lookup_options(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(source): PathParam<String>,
    QueryParams(query): QueryParams<LookupQuery>,
) -> Result<Json<ListEnvelope<LookupOption>>, AppError> {
    // Resolved before the service runs, and this is not a read: the sources are
    // four constants, so nothing about the caller's data has been touched when
    // an unknown one answers 404. The permission check still comes first over
    // anything stored, inside `master_data::service`.
    let source = LookupSource::from_key(&source).ok_or_else(|| AppError::not_found("Lookup"))?;

    let (options, meta) = service::lookup::list_options(&state, &caller, source, &query).await?;

    Ok(Json(ListEnvelope::new(options, meta)))
}

/// What a `context` query names, and the refusal a wrong one earns.
///
/// A typed `context` rather than a free string, so an unknown value is a 422
/// naming the four rather than an empty list — which would read as *this
/// deployment has configured no actions* and is the failure
/// [#326](https://github.com/sujanto-gaws/kelir/issues/326) took in a different
/// panel: nothing distinguishes "none" from "you asked the wrong question".
///
/// Documented as query parameters: without `parameter_in = Query`, utoipa
/// wrote both as required path parameters ([#601]'s walk found it).
///
/// [#601]: https://github.com/sujanto-gaws/kelir/issues/601
#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
struct ActionQuery {
    context: ActionContext,
    /// Narrows a `LIST` catalogue to one list, without excluding the
    /// tenant-wide rows ([#348](https://github.com/sujanto-gaws/kelir/issues/348)).
    ///
    /// **Absent is the tenant-wide actions alone** — the rows configured for
    /// every list of this context, which is what every row was before `0042`
    /// and what a renderer that has not been told about scoping still gets.
    /// **Deliberately not *every* action**: a caller that did not say which
    /// list it is drawing must not be handed buttons configured for one.
    list_id: Option<uuid::Uuid>,
}

#[utoipa::path(
    get, path = "/api/v1/rad/actions", tag = "rad",
    params(ActionQuery),
    responses(
        (status = 200, description = "The actions this caller may invoke in that context", body = [Action]),
        (status = 422, description = "`context` is not one of LIST, DETAIL, DOCUMENT or TASK")
    ),
    security(("bearer" = []))
)]
async fn list_actions(
    State(state): State<AppState>,
    caller: Authenticated,
    QueryParams(query): QueryParams<ActionQuery>,
) -> Result<Json<ListEnvelope<Action>>, AppError> {
    let actions =
        service::action::list_actions(&state, &caller, query.context, query.list_id).await?;
    // Every row the caller may invoke, so the count is the length rather than a
    // second query: the filter is applied in the service and a `total` from the
    // database would be the *unfiltered* count, which would tell the caller how
    // many actions they were not shown.
    let total = actions.len() as u64;
    let meta = crate::response::PageMeta::new(1, total.max(1) as u32, total);

    Ok(Json(ListEnvelope::new(actions, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/rad/lists/by-key/{list_key}", tag = "rad",
    params(("list_key" = String, Path, description = "The list's tenant-unique key")),
    responses(
        (status = 200, description = "The list as a renderer needs it", body = RenderableList),
        (status = 403, description = "Missing document:read"),
        (status = 404, description = "No such list"),
        (status = 409, description = "The list is a draft or is deprecated"),
        (status = 422, description = "The definition declares something this renderer cannot serve, or `list_key` holds a NUL")
    ),
    security(("bearer" = []))
)]
async fn get_renderable_list(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(list_key): PathParam<String>,
) -> Result<Json<ItemEnvelope<RenderableList>>, AppError> {
    let list = service::render::renderable_list(&state, &caller, &list_key).await?;

    Ok(Json(ItemEnvelope::new(list)))
}

#[utoipa::path(
    get, path = "/api/v1/rad/lists/{id}/rows", tag = "rad",
    params(RowQuery),
    responses(
        (status = 200, description = "One page of the rows the list arranges", body = [ListRow]),
        (status = 403, description = "Missing document:read"),
        (status = 404, description = "No such list, or it is not ACTIVE"),
        (status = 422, description = "A filter or sort the definition does not declare")
    ),
    security(("bearer" = []))
)]
async fn list_rows(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    QueryParams(query): QueryParams<RowQuery>,
) -> Result<Json<ListEnvelope<ListRow>>, AppError> {
    let (rows, meta) = service::render::list_rows(&state, &caller, id, &query).await?;

    Ok(Json(ListEnvelope::new(rows, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/rad/menus", tag = "rad",
    responses(
        (status = 200, description = "Every configured navigation entry, in render order", body = [MenuEntry]),
        (status = 403, description = "Missing rad:menu:read")
    ),
    security(("bearer" = []))
)]
async fn list_menus(
    State(state): State<AppState>,
    caller: Authenticated,
) -> Result<Json<ListEnvelope<MenuEntry>>, AppError> {
    let menus = service::menu::list_menus(&state, &caller).await?;
    // **Not paged**, which is why the meta is built here rather than by a
    // `Pagination`: a navigation is read whole on every page load, and a second
    // page of it would be navigation nobody found. The envelope keeps the shape
    // every other list has so one client can read them all.
    let total = menus.len() as u64;
    let meta = crate::response::PageMeta::new(1, total.max(1) as u32, total);

    Ok(Json(ListEnvelope::new(menus, meta)))
}

#[utoipa::path(
    get, path = "/api/v1/rad/menus/{id}", tag = "rad",
    responses(
        (status = 200, description = "One navigation entry", body = MenuEntry),
        (status = 404, description = "No such entry")
    ),
    security(("bearer" = []))
)]
async fn get_menu(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<Json<ItemEnvelope<MenuEntry>>, AppError> {
    let menu = service::menu::get_menu(&state, &caller, id).await?;

    Ok(Json(ItemEnvelope::new(menu)))
}

#[utoipa::path(
    post, path = "/api/v1/rad/menus", tag = "rad",
    request_body = CreateMenuRequest,
    responses(
        (status = 201, description = "Created, as a CONFIG entry", body = MenuEntry),
        (status = 403, description = "Missing rad:menu:create"),
        (status = 422, description = "The key is taken, the route is not relative, or the parent is not this tenant's. A blank menuKey or label is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797). A blank icon, routePath or requiredPermission is absent: it is not checked and is stored NULL")
    ),
    security(("bearer" = []))
)]
async fn create_menu(
    State(state): State<AppState>,
    caller: Authenticated,
    JsonBody(request): JsonBody<CreateMenuRequest>,
) -> Result<(StatusCode, Json<ItemEnvelope<MenuEntry>>), AppError> {
    let menu = service::menu::create_menu(&state, &caller, &request).await?;

    Ok((StatusCode::CREATED, Json(ItemEnvelope::new(menu))))
}

#[utoipa::path(
    put, path = "/api/v1/rad/menus/{id}", tag = "rad",
    request_body = UpdateMenuRequest,
    responses(
        (status = 200, description = "The entry as it now stands", body = MenuEntry),
        (status = 403, description = "Missing rad:menu:update"),
        (status = 404, description = "No such entry"),
        (status = 422, description = "The move would make a loop, or the parent is not this tenant's. A label sent blank is REQUIRED; blank is whitespace or a code point that shows nothing, such as U+200B or U+FEFF (#797). An icon, routePath or requiredPermission sent blank is cleared, and is not checked")
    ),
    security(("bearer" = []))
)]
async fn update_menu(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
    JsonBody(request): JsonBody<UpdateMenuRequest>,
) -> Result<Json<ItemEnvelope<MenuEntry>>, AppError> {
    let menu = service::menu::update_menu(&state, &caller, id, &request).await?;

    Ok(Json(ItemEnvelope::new(menu)))
}

#[utoipa::path(
    delete, path = "/api/v1/rad/menus/{id}", tag = "rad",
    responses(
        (status = 204, description = "Removed; its children move up to its own parent"),
        (status = 403, description = "Missing rad:menu:delete"),
        (status = 404, description = "No such entry")
    ),
    security(("bearer" = []))
)]
async fn delete_menu(
    State(state): State<AppState>,
    caller: Authenticated,
    PathParam(id): PathParam<Uuid>,
) -> Result<StatusCode, AppError> {
    service::menu::delete_menu(&state, &caller, id).await?;

    Ok(StatusCode::NO_CONTENT)
}
