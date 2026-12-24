use axum::handler::HandlerWithoutStateExt;
use axum::http::{header, HeaderValue, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use tower_http::set_header::{SetResponseHeader, SetResponseHeaderLayer};
use utoipa::OpenApi;

use crate::error::ValidationDetail;
use crate::health;
use crate::middleware::cors::cors_layer;
use crate::modules::{
    activity, attachment, audit, auth, comment, document, document_type, identity, integration,
    master_data, notification, organization, rad, reporting, task_inbox, workflow,
};
use crate::response::{DryRunReport, ErrorBody, ErrorEnvelope, PageMeta};
use crate::state::AppState;

/// The generated OpenAPI document (FR-API-004).
///
/// Never hand-edited (coding standard §2.6): endpoints are added by annotating
/// their handler with `#[utoipa::path]` **and** listing it here. Both halves
/// are load-bearing and only one of them is visible from the handler: an
/// annotation whose handler is missing from `paths(...)` compiles, routes,
/// serves traffic, and reaches no generated client. Nine of them did, for a
/// whole sprint (#138).
///
/// `every_annotated_route_reaches_the_document` is what now holds the two
/// halves together. It reads the source rather than a list of routes, because
/// the test it replaced was a list of routes and aged out of usefulness while
/// still passing.
#[derive(OpenApi)]
#[openapi(
    paths(
        health::healthcheck,
        health::liveness,
        health::readiness,
        health::version,
        health::deployment,
        auth::handlers::sign_in,
        auth::handlers::refresh,
        auth::handlers::sign_out,
        auth::handlers::me,
        auth::handlers::change_password,
        auth::handlers::forgot_password,
        auth::handlers::reset_password,
        identity::handlers::list_users,
        identity::handlers::get_user,
        identity::handlers::create_user,
        identity::handlers::update_user,
        identity::handlers::deactivate_user,
        identity::handlers::set_password,
        identity::handlers::list_roles,
        identity::handlers::get_role,
        identity::handlers::create_role,
        identity::handlers::update_role,
        identity::handlers::delete_role,
        identity::handlers::list_open_tasks_of_role,
        identity::handlers::list_permissions,
        identity::handlers::list_delegations,
        identity::handlers::create_delegation,
        identity::handlers::end_delegation,
        identity::handlers::list_service_accounts,
        identity::handlers::get_service_account,
        identity::handlers::create_service_account,
        identity::handlers::update_service_account,
        identity::handlers::delete_service_account,
        identity::handlers::list_api_tokens,
        identity::handlers::issue_api_token,
        identity::handlers::revoke_api_token,
        master_data::handlers::list_parties,
        master_data::handlers::get_party,
        master_data::handlers::create_party,
        master_data::handlers::update_party,
        master_data::handlers::delete_party,
        master_data::handlers::get_party_roles,
        master_data::handlers::assign_role,
        master_data::handlers::remove_role,
        master_data::handlers::list_suppliers,
        master_data::handlers::list_customers,
        master_data::handlers::list_employees,
        master_data::handlers::list_facilities,
        master_data::handlers::get_facility,
        master_data::handlers::create_facility,
        master_data::handlers::update_facility,
        master_data::handlers::delete_facility,
        master_data::handlers::transition_party,
        master_data::handlers::transition_facility,
        master_data::handlers::party_audit,
        master_data::handlers::facility_audit,
        rad::handlers::list_forms,
        rad::handlers::get_form,
        rad::handlers::create_form,
        rad::handlers::update_form,
        rad::handlers::publish_form,
        rad::handlers::deprecate_form,
        rad::handlers::create_revision,
        rad::handlers::submit_form,
        rad::handlers::delete_form,
        rad::handlers::list_lists,
        rad::handlers::get_list,
        rad::handlers::create_list,
        rad::handlers::update_list,
        rad::handlers::delete_list,
        rad::handlers::get_renderable_list,
        rad::handlers::list_rows,
        rad::handlers::list_actions,
        rad::handlers::list_menus,
        rad::handlers::get_menu,
        rad::handlers::create_menu,
        rad::handlers::update_menu,
        rad::handlers::delete_menu,
        rad::handlers::list_lookup_options,
        document_type::handlers::list_types,
        document_type::handlers::get_type,
        document_type::handlers::create_type,
        document_type::handlers::update_type,
        document_type::handlers::delete_type,
        document_type::handlers::get_numbering_rule,
        document_type::handlers::set_numbering_rule,
        document_type::handlers::clear_numbering_rule,
        attachment::handlers::upload_attachment,
        attachment::handlers::list_attachments,
        attachment::handlers::download_attachment,
        activity::handlers::list_activity,
        audit::handlers::search_audit,
        audit::handlers::object_types,
        notification::handlers::list_notifications,
        notification::handlers::unread_count,
        notification::handlers::mark_read,
        notification::handlers::mark_all_read,
        attachment::handlers::delete_attachment,
        attachment::handlers::add_reference,
        attachment::handlers::list_references,
        attachment::handlers::delete_reference,
        attachment::handlers::list_categories,
        master_data::handlers::list_party_change_requests,
        master_data::handlers::list_facility_change_requests,
        comment::handlers::add_comment,
        comment::handlers::list_comments,
        comment::handlers::edit_comment,
        comment::handlers::delete_comment,
        document::handlers::list_documents,
        document::handlers::get_document,
        document::handlers::create_document,
        document::handlers::update_document,
        document::handlers::delete_document,
        document::handlers::submit_document,
        document::handlers::transition_document,
        document::handlers::status_history,
        document::handlers::resolve_linked_entity,
        workflow::handlers::list_definitions,
        workflow::handlers::get_definition,
        workflow::handlers::create_definition,
        workflow::handlers::update_definition,
        workflow::handlers::publish_definition,
        workflow::handlers::deprecate_definition,
        workflow::handlers::create_revision,
        workflow::handlers::delete_definition,
        workflow::handlers::get_instance,
        workflow::handlers::claim_task,
        workflow::handlers::decide_task,
        workflow::handlers::delegate_task,
        workflow::handlers::reassign_task,
        document::handlers::document_workflow,
        document::handlers::document_workflow_history,
        task_inbox::handlers::list_tasks,
        task_inbox::handlers::get_task,
        reporting::handlers::dashboard_summary,
        organization::handlers::list_departments,
        organization::handlers::get_department,
        organization::handlers::create_department,
        organization::handlers::update_department,
        organization::handlers::delete_department,
        organization::handlers::list_tenants,
        organization::handlers::get_tenant,
        organization::handlers::create_tenant,
        organization::handlers::update_tenant,
        organization::handlers::delete_tenant,
        integration::handlers::list_external_systems,
        integration::handlers::get_external_system,
        integration::handlers::register_external_system,
        integration::handlers::update_external_system,
        integration::handlers::deactivate_external_system,
        integration::handlers::activate_external_system,
        integration::handlers::list_endpoints,
        integration::handlers::get_endpoint,
        integration::handlers::create_endpoint,
        integration::handlers::update_endpoint,
        integration::handlers::test_call_endpoint,
        integration::handlers::list_credentials,
        integration::handlers::get_credential,
        integration::handlers::create_credential,
        integration::handlers::update_credential,
        integration::handlers::delete_credential,
        integration::handlers::list_logs,
        integration::handlers::get_log,
    ),
    components(schemas(
        attachment::domain::Attachment,
        attachment::domain::VirusScanStatus,
        activity::domain::ActivityEvent,
        reporting::domain::DashboardSummary,
        activity::domain::EventCategory,
        audit::domain::AuditEvent,
        notification::domain::Notification,
        notification::domain::NotificationType,
        notification::domain::UnreadCount,
        attachment::domain::AddReferenceRequest,
        attachment::domain::AttachmentCategory,
        attachment::domain::ExternalReference,
        master_data::domain::ChangeAttempt,
        comment::domain::AddCommentRequest,
        comment::domain::EditCommentRequest,
        comment::domain::Comment,
        health::HealthBody,
        health::ReadyBody,
        health::VersionBody,
        health::DeploymentBody,
        auth::handlers::SignInRequest,
        auth::handlers::RefreshRequest,
        auth::handlers::SignOutRequest,
        auth::handlers::SessionResponse,
        auth::handlers::CurrentUser,
        auth::handlers::ChangePasswordRequest,
        auth::reset::RequestResetRequest,
        auth::reset::ResetPasswordRequest,
        identity::domain::User,
        identity::domain::UserStatus,
        identity::domain::RoleSummary,
        identity::domain::Role,
        identity::domain::Permission,
        identity::domain::CreateUserRequest,
        identity::domain::UpdateUserRequest,
        identity::domain::CreateRoleRequest,
        identity::domain::UpdateRoleRequest,
        identity::handlers::SetPasswordRequest,
        identity::delegation::Delegation,
        identity::delegation::DelegationScope,
        identity::delegation::CreateDelegationRequest,
        identity::service_account::ServiceAccount,
        identity::service_account::ServiceAccountStatus,
        identity::service_account::CreateServiceAccountRequest,
        identity::service_account::UpdateServiceAccountRequest,
        identity::service_account::ApiToken,
        identity::service_account::IssueApiTokenRequest,
        identity::service_account::IssuedApiToken,
        master_data::domain::PartyAggregate,
        master_data::domain::PartySummary,
        master_data::domain::PartyType,
        master_data::domain::PartyStatusCode,
        master_data::domain::Gender,
        master_data::domain::ContactMechType,
        master_data::domain::Person,
        master_data::domain::PartyGroup,
        master_data::domain::PartyIdentification,
        master_data::domain::PartyStatus,
        master_data::domain::PartyRelationship,
        master_data::domain::PartyClassification,
        master_data::domain::PartyContactMech,
        master_data::domain::ContactMechDetail,
        master_data::domain::PostalAddress,
        master_data::domain::TelecomNumber,
        master_data::domain::CreatePartyRequest,
        master_data::domain::UpdatePartyRequest,
        master_data::domain::PersonInput,
        master_data::domain::PartyGroupInput,
        master_data::domain::PartyIdentificationInput,
        master_data::domain::PartyRelationshipInput,
        master_data::domain::PartyClassificationInput,
        master_data::domain::PartyContactMechInput,
        master_data::domain::PartyRoles,
        master_data::domain::PartyRole,
        master_data::domain::AssignedRole,
        master_data::domain::PartyRoleStatus,
        master_data::domain::PartyProfiles,
        master_data::domain::SupplierProfile,
        master_data::domain::CustomerProfile,
        master_data::domain::EmployeeProfile,
        master_data::domain::ContactProfile,
        master_data::domain::SupplierApprovalStatus,
        master_data::domain::EmploymentType,
        master_data::domain::AssignRoleRequest,
        master_data::domain::RoleProfileInput,
        master_data::domain::SupplierProfileInput,
        master_data::domain::CustomerProfileInput,
        master_data::domain::EmployeeProfileInput,
        master_data::domain::ContactProfileInput,
        master_data::domain::RoleViewRow,
        master_data::domain::Facility,
        master_data::domain::FacilitySummary,
        master_data::domain::FacilityType,
        master_data::domain::CreateFacilityRequest,
        master_data::domain::UpdateFacilityRequest,
        master_data::domain::RecordStatus,
        master_data::domain::TransitionRequest,
        master_data::domain::TransitionResult,
        master_data::domain::AuditRecord,
        rad::domain::Form,
        rad::domain::FormSummary,
        rad::domain::FormStatus,
        rad::domain::CreateFormRequest,
        rad::domain::UpdateFormRequest,
        rad::domain::ListDefinition,
        rad::domain::ListSummary,
        rad::domain::ListStatus,
        rad::domain::ListColumnInput,
        rad::domain::ListFilterInput,
        rad::domain::list::FilterType,
        rad::domain::CreateListRequest,
        rad::domain::UpdateListRequest,
        rad::domain::LookupOption,
        rad::domain::submission::Submission,
        rad::domain::submission::SubmitFormRequest,
        document_type::domain::DocumentType,
        document_type::domain::DocumentTypeSummary,
        document_type::domain::DocumentTypeStatus,
        document_type::domain::SecurityLevel,
        document_type::domain::WorkflowBinding,
        document_type::domain::CreateDocumentTypeRequest,
        document_type::domain::UpdateDocumentTypeRequest,
        document_type::numbering::NumberingRule,
        document_type::numbering::SetNumberingRuleRequest,
        document_type::numbering::SequenceScope,
        document_type::numbering::GapPolicy,
        document::domain::Document,
        document::domain::DocumentSummary,
        document::domain::RecentlyTouchedDocument,
        document::domain::DocumentStatus,
        document::domain::DocumentStatusCount,
        document::domain::DocumentPriority,
        document::domain::CreateDocumentRequest,
        document::domain::UpdateDocumentRequest,
        document::domain::TransitionRequest,
        document::domain::TransitionResult,
        document::domain::EntityType,
        document::domain::EntityLink,
        document::domain::ResolvedEntity,
        document::domain::MetadataEntry,
        document::domain::MetadataType,
        document::service::StatusHistoryEntry,
        workflow::domain::WorkflowDefinition,
        workflow::domain::WorkflowDefinitionSummary,
        workflow::domain::WorkflowDefinitionStatus,
        workflow::domain::CreateWorkflowRequest,
        workflow::domain::UpdateWorkflowRequest,
        workflow::domain::WorkflowInstance,
        workflow::domain::WorkflowVariable,
        workflow::domain::InstanceStatus,
        workflow::domain::InstanceOutcome,
        workflow::domain::ApprovalTime,
        workflow::domain::WorkflowTask,
        workflow::domain::OpenTaskNeedingRole,
        workflow::domain::TaskStatus,
        workflow::domain::DecisionAction,
        workflow::domain::DecisionRequest,
        workflow::domain::DelegateRequest,
        workflow::domain::ReassignTaskRequest,
        workflow::domain::Assignment,
        workflow::service::instance::DocumentWorkflow,
        workflow::domain::WorkflowHistoryEntry,
        workflow::service::task::DecisionResult,
        workflow::service::inbox::InboxTask,
        workflow::service::inbox::TaskDetail,
        workflow::service::inbox::AvailableDecision,
        organization::department::Department,
        organization::department::DepartmentStatus,
        organization::department::CreateDepartmentRequest,
        organization::department::UpdateDepartmentRequest,
        organization::domain::TenantView,
        organization::domain::TenantStatus,
        organization::domain::CreateTenantRequest,
        organization::domain::TenantAdministratorInput,
        organization::domain::UpdateTenantRequest,
        integration::domain::ExternalSystem,
        integration::domain::ExternalSystemStatus,
        integration::domain::ExternalSystemType,
        integration::domain::AuthType,
        integration::domain::RetryPolicy,
        integration::domain::RegisterExternalSystemRequest,
        integration::domain::UpdateExternalSystemRequest,
        integration::domain::IntegrationEndpoint,
        integration::domain::HttpMethod,
        integration::domain::EndpointStatus,
        integration::domain::CreateIntegrationEndpointRequest,
        integration::domain::UpdateIntegrationEndpointRequest,
        integration::domain::TestCallResponse,
        integration::domain::TestCallStatus,
        integration::domain::IntegrationCredential,
        integration::domain::CreateIntegrationCredentialRequest,
        integration::domain::UpdateIntegrationCredentialRequest,
        integration::domain::IntegrationLogSummary,
        integration::domain::IntegrationLog,
        integration::domain::IntegrationLogStatus,
        integration::domain::IntegrationDirection,
        ErrorEnvelope,
        ErrorBody,
        ValidationDetail,
        PageMeta,
        DryRunReport,
    )),
    modifiers(&BearerCredentials),
    tags(
        (name = "operations", description = "Health, readiness and build information"),
        (name = "auth", description = "Sign in, sign out, session refresh"),
        (name = "identity", description = "Users, roles and permissions, and service accounts with their API tokens"),
        (
            name = "organization",
            description = "Tenants, departments, and the organizational structure a user or an employee belongs to. Tenant routes are administrable only from the deployment's default tenant"
        ),
        (
            name = "document-type",
            description = "Document types and the form, list and workflow bindings that configure them"
        ),
        (
            name = "document",
            description = "Documents — created from a type, filled through its form, submitted with a number, and moved through their own statuses"
        ),
        (
            name = "workflow",
            description = "Workflow definitions, the processes running against them, and the tasks they generate"
        ),
        (
            name = "task",
            description = "The caller's own task inbox — what is waiting for them, and what one task is asking"
        ),
        (
            name = "rad",
            description = "Form and list definitions — the metadata a document type binds and a renderer reads"
        ),
        (
            name = "master-data",
            description = "Parties, facilities, their governance lifecycle and their change history"
        ),
        (
            name = "integration",
            description = "The external system registry — systems, their endpoints, and references to where their secrets live. A reference is checked for its shape only when it is saved. One route resolves one: an endpoint's test call, which reads an `env://` reference under the caller's tenant's `KELIR_INTEGRATION_SECRET_<CODE>__<NAME>` at call time and fails a `vault://` reference as `SECRET_BACKEND_NOT_CONFIGURED`"
        )
    ),
    info(
        title = "Kelir API",
        description = "Metadata-driven, document-centric, workflow-enabled platform API.",
        version = env!("CARGO_PKG_VERSION"),
    )
)]
pub struct ApiDoc;

/// Says what the `bearer` every protected operation names may carry.
struct BearerCredentials;

impl utoipa::Modify for BearerCredentials {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};

        let scheme = HttpBuilder::new()
            .scheme(HttpAuthScheme::Bearer)
            .description(Some(
                "Either an access token from `/api/v1/auth/login`, or a service account's API \
                 token, which starts with `kelir_sat_` (FR-AUTH-009). An API token may do what \
                 its scope and its account's roles both grant at the request. One that is \
                 revoked, expired, or of an account that is disabled or deleted is the 401 an \
                 expired access token gets. Ten refused API tokens from one address in a minute \
                 block every API token from it for 15 minutes: 429 with `Retry-After`, on any \
                 operation.",
            ))
            .build();

        openapi
            .components
            .get_or_insert_default()
            .add_security_scheme("bearer", SecurityScheme::Http(scheme));
    }
}

/// Builds the application router.
///
/// Operational endpoints stay at the root; everything else is versioned under
/// `/api/v1` (naming convention §5). Phase 2 mounts the module routers onto
/// `api_v1_router`.
pub fn create_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health::healthcheck))
        .route("/health/live", get(health::liveness))
        .route("/health/ready", get(health::readiness))
        .route("/version", get(health::version))
        // Operational, and at the root beside `/version` for the same reason:
        // it identifies the deployment rather than serving its data, and it
        // answers outside the response envelope. Unauthenticated because the
        // login form reads it before there is anything to authenticate with
        // (#67, decision D-18). See `health::deployment`.
        .route("/deployment", get(health::deployment))
        .route("/api/docs/openapi.json", get(openapi_document))
        // **`no-store` on the nest, and on nothing above it** (#881, SDD
        // §11.4). Every route above is exempt because it is outside the nest,
        // and each is a decision that its answer may be cached:
        // - `/health`, `/health/live`, `/health/ready`: a probe's answer, and
        //   no data;
        // - `/version`: the build, which `deploy.sh` reads;
        // - `/deployment`: unauthenticated by D-18, and it identifies the
        //   deployment only;
        // - `/api/docs/openapi.json`: the public contract.
        // A route moved into the nest gains the header. The layer is not on
        // the root router, where it would reach all four.
        .nest("/api/v1", without_caching(api_v1_router(state.clone())))
        // **The one path the nest cannot answer: its own prefix with a
        // trailing slash.** axum maps a nested `"/"` to `/api/v1` and the
        // nest's fallback to `/api/v1` and `/api/v1/{*rest}`, and `{*rest}`
        // needs at least one character, so `/api/v1/` would fall to the root's
        // default 404 without `no-store`. It gets the nest's empty 404 under
        // the same layer, for every method. A `route_service` and not a
        // `.route`, because it is the nest's fallback by another door and not
        // an operation: the scans that hold every `.route` to the OpenAPI
        // document (`every_annotated_route_reaches_the_document`,
        // `no_token_walk`) have nothing to document here.
        .route_service(
            "/api/v1/",
            SetResponseHeader::if_not_present(
                api_not_found.into_service(),
                header::CACHE_CONTROL,
                NO_STORE,
            ),
        )
        // Applied last so it wraps every route, including the 404 fallback and
        // the preflight requests the browser sends before anything else. A
        // preflight is answered here, before the nest, so it carries no
        // `Cache-Control`.
        .layer(cors_layer(&state.config.frontend_url))
        .with_state(state)
}

/// **`Cache-Control: no-store` on every response from `api`**, refusals
/// included, unless the route set a `Cache-Control` of its own
/// (`if_not_present`; no route does today). An API answer is one caller's data
/// at one moment, and a copy outlives the session that fetched it.
///
/// **The nest gets its own fallback, and that is what makes the unmatched path
/// carry the header.** A nested router with no fallback borrows the root's,
/// and axum answers `/api/v1/nope` from there, outside every layer on the
/// nest: the 404 would go out without `no-store`. A fallback set here sits
/// under the layer, and answers as the root's default does, an empty 404, so
/// the contract does not move. Matching the `/api/v1` prefix in a root-level
/// layer would also cover it, at the price of a path list that can drift from
/// the nest it describes; this keeps the rule the router's shape.
///
/// **The call in `create_router` keeps its one argument and its one line**:
/// `tests/caddy_proxies_every_root_route.rs` and
/// `tests/served_routes_are_documented.rs` both read it from this source.
fn without_caching(api: Router<AppState>) -> Router<AppState> {
    without_caching_marking(api, crate::middleware::deprecation::DEPRECATED)
}

/// [`without_caching`] over a table of deprecated operations. The router's is
/// [`DEPRECATED`](crate::middleware::deprecation::DEPRECATED), and a test
/// passes its own, so the mounting is tested while the real table is empty.
fn without_caching_marking(
    api: Router<AppState>,
    deprecated: &'static [crate::middleware::deprecation::Deprecated],
) -> Router<AppState> {
    api.fallback(api_not_found)
        // Under the header's layer, so its 422 carries `no-store` too. A
        // write with a stray `dryRun` is refused before it is routed (#1196).
        .layer(axum::middleware::from_fn(
            crate::middleware::dry_run::refuse_a_stray_dry_run,
        ))
        // `Deprecation` and `Sunset` on a deprecated operation's answers,
        // its refusals included (policy §3.2, #1205). Outside the layer
        // above, so a stray `dryRun`'s 422 on such an operation carries them.
        .layer(axum::middleware::from_fn(move |request, next| {
            crate::middleware::deprecation::announce(deprecated, request, next)
        }))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            NO_STORE,
        ))
}

/// The one value, shared by the nest and by `/api/v1/` beside it.
const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

/// axum's default fallback, inside the nest: the status and no body.
async fn api_not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

/// The versioned API surface. Module routers mount here as each is built.
///
/// Authentication is per-route rather than a blanket layer: `/auth/login` and
/// `/auth/refresh` must stay reachable without a token, and a handler that takes
/// `Authenticated` cannot be reached without one (FR-API-008). Making the rule
/// visible in each handler's signature beats a layer whose exceptions live
/// somewhere else.
///
/// The state is passed in as well as applied at the end, because the auth module
/// puts a stateful layer over its metered routes.
fn api_v1_router(state: AppState) -> Router<AppState> {
    // Read before the state is handed to the auth routes, which consume it.
    let max_upload_bytes = state.config.storage_max_upload_bytes;

    Router::new()
        .nest("/auth", auth::handlers::routes(state))
        .nest("/identity", identity::handlers::routes())
        .nest("/master-data", master_data::handlers::routes())
        .nest("/rad", rad::handlers::routes())
        .nest("/document-types", document_type::handlers::routes())
        // **Composed here rather than inside any of the three modules**, so the
        // document module does not import the two that hang off it and neither
        // of those has to know its own prefix. The parameter is `{id}` and not
        // `{document_id}` because the router they nest into already binds `{id}`
        // at that position, and axum refuses two names for one segment.
        .nest(
            "/documents",
            document::handlers::routes()
                .nest(
                    "/{id}/attachments",
                    attachment::handlers::routes(max_upload_bytes),
                )
                .nest("/{id}/references", attachment::handlers::reference_routes())
                .nest("/{id}/comments", comment::handlers::routes())
                .nest("/{id}/activity", activity::handlers::routes()),
        )
        // **Beside the documents rather than under one**, because a category is
        // the tenant's vocabulary and not one document's: the picker beside an
        // upload asks the same question on every document there is (#254).
        .nest(
            "/attachment-categories",
            attachment::handlers::category_routes(),
        )
        .nest("/workflow", workflow::handlers::routes())
        .nest("/tasks", task_inbox::handlers::routes())
        // Top level and subject-less like the inbox above it: the dashboard
        // is the caller's own screen and the token is what says whose
        // (#431). **`/dashboard/…` rather than `/reporting/…`** because the
        // module is an implementation and the screen is the resource, and
        // because ADR-0039 puts every FR-RPT widget behind this one path
        // rather than beside it.
        .nest("/dashboard", reporting::handlers::routes())
        // Top level and subject-less, beside the inbox rather than under a
        // document: the caller's token is what says whose these are (#251).
        .nest("/notifications", notification::handlers::routes())
        // Module-wide and filtered, which is the question the per-record
        // history under a party deliberately does not answer (#252).
        .nest("/audit", audit::handlers::routes())
        .nest("/organization", organization::handlers::routes())
        .nest("/integration", integration::handlers::routes())
}

async fn openapi_document() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use axum::body::{to_bytes, Body};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    fn test_state() -> AppState {
        let pool = crate::db::create_pool("postgres://postgres:postgres@localhost:5432/kelir")
            .expect("lazy pool builds without a server");

        AppState::new(pool, AppConfig::test_default())
    }

    async fn get(uri: &str) -> (StatusCode, serde_json::Value) {
        let response = create_router(test_state())
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("router responds");

        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body reads");
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);

        (status, json)
    }

    #[tokio::test]
    async fn serves_health() {
        let (status, body) = get("/health").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
    }

    #[tokio::test]
    async fn serves_liveness_without_a_database() {
        // Liveness must not depend on PostgreSQL; no server is running here.
        let (status, body) = get("/health/live").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
    }

    #[tokio::test]
    async fn serves_version() {
        let (status, body) = get("/version").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["version"], health::VERSION);
        assert_eq!(body["environment"], "test");
    }

    #[tokio::test]
    async fn publishes_the_openapi_document() {
        let (status, body) = get("/api/docs/openapi.json").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["info"]["title"], "Kelir API");
        assert!(
            body["paths"]["/health"].is_object(),
            "health is documented in the generated spec"
        );
    }

    #[tokio::test]
    async fn the_openapi_document_lists_every_auth_route() {
        // The Definition of Done says "API changes reflected in OpenAPI", and
        // `publishes_the_openapi_document` checks `/health` only — so the auth
        // surface could vanish from the document without a test noticing
        // (#60). Every path is listed, and the operation carries the method
        // that serves it.
        //
        // **This test does not catch a route added to the router and
        // documented nowhere; three others do.** The expectation below is
        // written by hand, so a new auth route reaches it only when someone
        // adds it. What it catches is a documented auth route quietly losing
        // its annotation. An undocumented route is caught by
        // `every_annotated_route_reaches_the_document` below (a `.route` path
        // with no annotation), by `every_served_method_is_in_the_document` in
        // `tests/no_token_walk.rs` (more method handlers than operations), and
        // by `the_served_method_and_path_pairs_are_the_documented_pairs` in
        // `tests/served_routes_are_documented.rs`, which holds every served
        // (method, path) pair, whatever registered it, equal to the document's.
        let (_, body) = get("/api/docs/openapi.json").await;

        let expected = [
            ("/api/v1/auth/login", "post"),
            ("/api/v1/auth/refresh", "post"),
            ("/api/v1/auth/logout", "post"),
            ("/api/v1/auth/me", "get"),
            ("/api/v1/auth/change-password", "post"),
            ("/api/v1/auth/forgot-password", "post"),
            ("/api/v1/auth/reset-password", "post"),
        ];

        for (path, method) in expected {
            assert!(
                body["paths"][path][method].is_object(),
                "{method} {path} is missing from the published document"
            );
        }

        let documented: Vec<&str> = body["paths"]
            .as_object()
            .expect("paths is an object")
            .keys()
            .filter(|path| path.starts_with("/api/v1/auth/"))
            .map(String::as_str)
            .collect();

        assert_eq!(
            documented.len(),
            expected.len(),
            "the document has auth paths this test does not know about: {documented:?}"
        );
    }

    /// Every route the source annotates reaches the published document, and
    /// every route the source serves is annotated (#138).
    ///
    /// **This test names no routes, because the test it replaces did.** Eleven
    /// party paths were listed here and asserted for a whole sprint while nine
    /// routes it had never heard of — every facility route, both lifecycle
    /// transitions and both change-history routes — reached no generated client
    /// at all. A `#[utoipa::path]` annotation is inert unless the handler is
    /// also listed in `paths(...)` above, nothing warns when it is not, and a
    /// checklist of routes ages exactly as fast as the list it is checking.
    ///
    /// So it reads the source instead. Both directions matter and they catch
    /// different mistakes: annotate-and-forget-to-register is what happened,
    /// and route-without-annotating is the way the same hole opens from the
    /// other side.
    ///
    /// Two literals are skipped, and both are named here rather than filtered
    /// by a pattern that might quietly grow: `/api/docs/openapi.json` serves the
    /// document itself and is not part of the API it describes, and `"/"`
    /// appears only in `extract.rs`'s own test scaffolding.
    #[tokio::test]
    async fn every_annotated_route_reaches_the_document() {
        use std::collections::BTreeSet;

        let (_, body) = get("/api/docs/openapi.json").await;
        let documented: BTreeSet<String> = body["paths"]
            .as_object()
            .map(|paths| paths.keys().cloned().collect())
            .unwrap_or_default();

        let sources = rust_sources("src".as_ref());
        assert!(
            sources.len() > 10,
            "the source scan found {} files, so it is not reading the crate",
            sources.len()
        );

        let mut annotated = BTreeSet::new();
        let mut served = BTreeSet::new();

        for text in &sources {
            for capture in between(text, "#[utoipa::path", "]") {
                if let Some(path) = quoted_after(&capture, "path = ") {
                    annotated.insert(path);
                }
            }

            for capture in between(text, ".route(", ")") {
                if let Some(path) = first_quoted(&capture) {
                    served.insert(path);
                }
            }
        }

        served.remove("/api/docs/openapi.json");
        served.remove("/");

        assert!(
            !annotated.is_empty() && !served.is_empty(),
            "the scan found no routes at all — annotated: {annotated:?}, served: {served:?}"
        );

        let undocumented: Vec<&String> = annotated
            .iter()
            .filter(|path| !documented.contains(*path))
            .collect();
        assert!(
            undocumented.is_empty(),
            "annotated but absent from the published document — the handler is \
             probably missing from `paths(...)`: {undocumented:?}"
        );

        // A served route is mounted under a prefix its annotation spells out in
        // full, so the annotation ends with the literal the router registers.
        let unannotated: Vec<&String> = served
            .iter()
            .filter(|literal| {
                !annotated
                    .iter()
                    .any(|path| path.ends_with(literal.as_str()))
            })
            .collect();
        assert!(
            unannotated.is_empty(),
            "served but carrying no `#[utoipa::path]` annotation: {unannotated:?}"
        );
    }

    /// Every `.rs` file under a directory, read.
    fn rust_sources(dir: &std::path::Path) -> Vec<String> {
        let mut out = Vec::new();
        let entries = std::fs::read_dir(dir)
            .unwrap_or_else(|error| panic!("reading {}: {error}", dir.display()));

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(rust_sources(&path));
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push(std::fs::read_to_string(&path).unwrap_or_default());
            }
        }

        out
    }

    /// Each slice of `text` that starts after `open` and ends before the next
    /// `close`.
    ///
    /// A needle immediately preceded by a double quote is skipped: this file
    /// contains the scanner, so it contains the literals the scanner looks for,
    /// and without this the test reports its own source as an undocumented
    /// route. That is a real hazard of scanning source rather than a nuisance —
    /// it is the first thing this test did.
    fn between(text: &str, open: &str, close: &str) -> Vec<String> {
        let mut out = Vec::new();
        let bytes = text.as_bytes();
        let mut offset = 0;

        while let Some(found) = text[offset..].find(open) {
            let start = offset + found;
            let after = start + open.len();
            let end = text[after..]
                .find(close)
                .map_or(text.len(), |index| after + index);

            if !(start > 0 && bytes[start - 1] == b'"') {
                out.push(text[after..end].to_owned());
            }

            offset = end.max(after);
        }

        out
    }

    /// The first double-quoted string in `text`.
    fn first_quoted(text: &str) -> Option<String> {
        let start = text.find('"')? + 1;
        let end = text[start..].find('"')? + start;

        Some(text[start..end].to_owned())
    }

    /// The double-quoted string that follows `key`.
    fn quoted_after(text: &str, key: &str) -> Option<String> {
        let at = text.find(key)? + key.len();

        first_quoted(&text[at..])
    }

    #[tokio::test]
    async fn the_master_data_document_carries_the_shapes_a_client_needs() {
        // Which master-data *routes* are published is
        // `every_annotated_route_reaches_the_document`'s job, and it does not
        // need updating when one is added. What is left here is what only this
        // surface can assert: that the published operations carry the query
        // parameters and the response shape the API actually serves.
        //
        // This test used to name eleven party routes. That enumeration passed
        // for the whole of Sprint 6 while nine routes it did not know about
        // reached no client at all (#138) — a list of routes has the same
        // failure mode as the list it is checking.
        let (_, body) = get("/api/docs/openapi.json").await;

        // The role views are the API half of FR-MDM-008, so the parameters that
        // make them searchable have to be in the document a client generates
        // from: an endpoint published without them reads as a list that cannot
        // be filtered, and #101 is written against this spec.
        let parameters = body["paths"]["/api/v1/master-data/suppliers"]["get"]["parameters"]
            .as_array()
            .map(|parameters| {
                parameters
                    .iter()
                    .filter_map(|parameter| parameter["name"].as_str().map(str::to_owned))
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();

        for parameter in [
            "page",
            "pageSize",
            "search",
            "statusId",
            "partyTypeId",
            "roleStatusId",
        ] {
            assert!(
                parameters.iter().any(|name| name == parameter),
                "the supplier view is published without {parameter}: {parameters:?}"
            );
        }

        // The aggregate is the payload shape (architecture 05), so the schema a
        // client generates from has to carry its collections — a response type
        // trimmed to the party row would document a contract the API does not
        // serve.
        let aggregate = &body["components"]["schemas"]["PartyAggregate"]["properties"];
        for property in [
            "partyId",
            "partyTypeId",
            "identifications",
            "statuses",
            "relationshipsFrom",
            "relationshipsTo",
            "classifications",
            "contactMechanisms",
            "roles",
            "profiles",
        ] {
            assert!(
                aggregate[property].is_object(),
                "PartyAggregate is missing {property}: {aggregate}"
            );
        }
    }

    #[tokio::test]
    async fn assigning_a_role_documents_both_of_its_outcomes() {
        // `PUT` is idempotent here: the first call creates the assignment and
        // the rest update it. A generated client that only knew about 201 would
        // treat every repeat as a failure.
        let (_, body) = get("/api/docs/openapi.json").await;

        let responses = &body["paths"]["/api/v1/master-data/parties/{id}/roles/{roleTypeId}"]
            ["put"]["responses"];

        assert!(
            responses["201"].is_object(),
            "the created outcome is undocumented: {responses}"
        );
        assert!(
            responses["200"].is_object(),
            "the already-held outcome is undocumented: {responses}"
        );

        // And both outcomes answer with the assignment this call stated, not
        // with every role and profile the party holds and not with the stored
        // row. The published shape is the contract a client is generated from,
        // so a response documented as `PartyRoles` would have clients expecting
        // the bank accounts #104 took out of it, and one documented as
        // `PartyRole` would have them expecting the merged `comments` and
        // `additionalAttributes` #119 took out after it. Either would be the
        // first sign of the leak coming back.
        for outcome in ["200", "201"] {
            let schema = &responses[outcome]["content"]["application/json"]["schema"];
            let referenced = schema["$ref"].as_str().unwrap_or_default();

            assert!(
                referenced.ends_with("/AssignedRole"),
                "{outcome} is documented as {schema}, not as the assignment it returns"
            );
        }
    }

    #[tokio::test]
    async fn assigning_a_role_publishes_which_fields_it_replaces_and_which_it_merges() {
        // #120. `update_party_role` treats five columns two ways in one
        // statement, deliberately and for a good reason: `starts_at`/`ends_at`
        // are the assignment's period, a PUT states the period, and a
        // `thruDate` that could be set but never cleared would make an ended
        // role impossible to reopen. The reason is sound and was written down —
        // in a doc comment on the repository function. **No caller can read
        // that.** The behaviour was discoverable only by losing a `thruDate`.
        //
        // This asserts the published contract carries it. The behaviour itself
        // is pinned by
        // `a_restatement_that_omits_everything_optional_clears_the_end_date_and_keeps_the_rest`
        // in `master_data_party_roles.rs`; the two together are what stops the
        // contract and the code drifting apart.
        let (_, body) = get("/api/docs/openapi.json").await;

        let description = body["paths"]["/api/v1/master-data/parties/{id}/roles/{roleTypeId}"]
            ["put"]["description"]
            .as_str()
            .expect("the operation carries a description");

        for field in ["fromDate", "thruDate"] {
            assert!(
                description.contains(field),
                "the contract does not name {field} as replaced: {description}"
            );
        }
        for field in ["statusId", "comments", "additionalAttributes"] {
            assert!(
                description.contains(field),
                "the contract does not name {field} as merged: {description}"
            );
        }
        assert!(
            description.contains("replaced") && description.contains("merged"),
            "the contract does not say which fields are which: {description}"
        );
        assert!(
            description.contains("clears it"),
            "the contract does not say what omitting thruDate does: {description}"
        );
    }

    /// **No description in the published contract carries a run of spaces
    /// inside a line** (#558's sweep).
    ///
    /// A `description = "..."` continued across source lines without `\` keeps
    /// the next line's indentation in the text a client generator and the docs
    /// page both print. Two of `identity`'s did. Read from the served document
    /// rather than from the source, so it holds for an attribute literal and a
    /// doc comment alike, and for a route added tomorrow.
    ///
    /// A line break is not refused here: a description may be several
    /// paragraphs, and `master_data`'s role assignment is. Indentation at the
    /// start of a line is not refused either, which is how a doc comment
    /// nests a list. Nor is a fenced code block, where `WorkflowHistoryEntry`
    /// aligns the members of its example.
    #[tokio::test]
    async fn no_published_description_carries_a_run_of_spaces_inside_a_line() {
        /// Prose only: the lines outside a fenced code block.
        fn has_a_run_of_spaces(text: &str) -> bool {
            let mut fenced = false;

            text.lines().any(|line| {
                if line.trim_start().starts_with("```") {
                    fenced = !fenced;

                    return false;
                }

                !fenced && line.trim().contains("  ")
            })
        }

        fn walk(value: &serde_json::Value, pointer: &str, found: &mut Vec<String>) {
            match value {
                serde_json::Value::Object(members) => {
                    for (key, member) in members {
                        let pointer = format!("{pointer}/{key}");

                        match member.as_str() {
                            Some(text) if key == "description" || key == "summary" => {
                                if has_a_run_of_spaces(text) {
                                    found.push(format!("{pointer}: {text:?}"));
                                }
                            }
                            _ => walk(member, &pointer, found),
                        }
                    }
                }
                serde_json::Value::Array(items) => {
                    for (index, item) in items.iter().enumerate() {
                        walk(item, &format!("{pointer}/{index}"), found);
                    }
                }
                _ => {}
            }
        }

        let (_, body) = get("/api/docs/openapi.json").await;
        let mut found = Vec::new();

        walk(&body, "", &mut found);

        assert!(
            found.is_empty(),
            "{} description(s) carry a run of two or more spaces inside a line:\n{}",
            found.len(),
            found.join("\n")
        );
        // Not vacuous: the walk reads the descriptions it claims to.
        assert!(
            body["paths"]["/api/v1/identity/roles"]["get"]["responses"]["200"]["description"]
                .as_str()
                .is_some_and(|text| text.contains("liveHolders"))
        );
    }

    #[tokio::test]
    async fn the_change_password_contract_does_not_promise_more_than_it_delivers() {
        // #60: the 204 read "every session for the account ends", while only
        // refresh tokens are revoked — false for up to fifteen minutes, in the
        // shared-machine case the doc comment gives as its justification. The
        // wording was narrowed rather than the behaviour changed
        // (architecture 01 §18.1 keeps authorization off the database), and
        // `an_access_token_issued_before_a_password_change_still_works` pins
        // the behaviour this description now matches.
        let (_, body) = get("/api/docs/openapi.json").await;

        let description = body["paths"]["/api/v1/auth/change-password"]["post"]["responses"]["204"]
            ["description"]
            .as_str()
            .expect("the 204 carries a description");

        assert!(
            description.contains("refresh token"),
            "the description no longer says which tokens are revoked: {description}"
        );
        assert!(
            !description.contains("every session"),
            "the overstated wording is back: {description}"
        );
    }

    #[tokio::test]
    async fn the_two_reset_contracts_do_not_promise_more_than_they_deliver() {
        // #697, decision D-107 A: the change-password test above, extended to
        // the two other ways a password is replaced. The administrator's 204
        // read "every session for that user ends", and the self-service one
        // "every other session for that account is signed out", while each
        // path revokes refresh tokens only. `identity_users.rs` and
        // `auth_password_reset.rs` each pin that an access token issued before
        // the reset still works; these descriptions now say so.
        //
        // Seen to fail (coding standard 2.9), 2026-10-16: each old description
        // put back in its handler, one at a time. This test reddened, naming
        // the route and the missing sentence. Restored, green.
        //
        // The "15 minutes" below is a literal in an attribute, which cannot
        // interpolate the constant, so the constant is checked here, naming
        // every text that repeats it. Seen to fail, 2026-10-16, with the
        // constant at 20.
        assert_eq!(
            crate::modules::auth::token::ACCESS_TOKEN_TTL_MINUTES,
            15,
            "the access-token lifetime changed: the three password 204 texts \
             (`auth/handlers.rs`, `identity/handlers.rs`), `ResetPasswordPage.vue`, \
             SDD §11.1 and User Manual §2 say 15 minutes, and change with it"
        );
        let (_, body) = get("/api/docs/openapi.json").await;

        for (path, revoked) in [
            (
                "/api/v1/identity/users/{id}/password",
                "every refresh token for that user is revoked",
            ),
            (
                "/api/v1/auth/reset-password",
                "every refresh token for the account is revoked",
            ),
        ] {
            let description = body["paths"][path]["post"]["responses"]["204"]["description"]
                .as_str()
                .unwrap_or_else(|| panic!("{path}'s 204 carries a description"));

            for sentence in [
                revoked,
                "An access token already issued remains valid until it expires, at most 15 \
                 minutes after issue.",
            ] {
                assert!(
                    description.contains(sentence),
                    "{path}'s 204 no longer says `{sentence}`: {description}"
                );
            }

            let lower = description.to_lowercase();
            for overclaim in ["every session", "every other session", "signed out"] {
                assert!(
                    !lower.contains(overclaim),
                    "{path}'s 204 claims more than a reset does (`{overclaim}`): {description}"
                );
            }
        }
    }

    #[tokio::test]
    async fn the_tenant_code_is_visible_in_the_published_contract() {
        // The reason tenancy travels in the request body rather than a header
        // (FR-IDM-009): a header carries the same trust as a body field while
        // being invisible to every client generated from this document. If the
        // field ever stops appearing here, that rationale has quietly lapsed.
        let (_, body) = get("/api/docs/openapi.json").await;

        let properties = &body["components"]["schemas"]["SignInRequest"]["properties"];

        assert!(
            properties["tenantCode"].is_object(),
            "tenantCode is missing from the published SignInRequest: {properties}"
        );

        // Optional in the contract, so single-tenant clients that never send it
        // remain conformant.
        let required = &body["components"]["schemas"]["SignInRequest"]["required"];
        assert!(
            !required
                .as_array()
                .is_some_and(|names| names.iter().any(|name| name == "tenantCode")),
            "tenantCode must stay optional; existing clients do not send it"
        );
    }

    #[tokio::test]
    async fn unknown_routes_are_not_found() {
        let (status, _) = get("/api/v1/does-not-exist").await;

        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    /// **The real nest marks a deprecated operation's answers** (#1205), by
    /// the `without_caching_marking` that the router's `without_caching` is, over the real `/api/v1`
    /// routes and a planted table: the real one is empty. Removing the layer
    /// there, or moving it inside the dry-run refusal, reddens this.
    ///
    /// Each answer is a refusal, since nothing here has a database: the 401
    /// of a request with no token, by `GET` and by `HEAD`, and the 422 of a
    /// stray `dryRun`, which is refused before it is routed.
    #[tokio::test]
    async fn the_nest_marks_the_answers_of_a_deprecated_operation() {
        use crate::middleware::deprecation::{Deprecated, DEPRECATION, SUNSET};

        const PLANTED: &[Deprecated] = &[
            Deprecated {
                method: "GET",
                path: "/api/v1/auth/me",
                since: "2027-03-01",
                sunset: Some("2027-09-01"),
            },
            Deprecated {
                method: "POST",
                path: "/api/v1/auth/logout",
                since: "2027-03-01",
                sunset: None,
            },
        ];

        let state = test_state();
        let app = Router::new()
            .nest(
                "/api/v1",
                without_caching_marking(api_v1_router(state.clone()), PLANTED),
            )
            .with_state(state);

        let answer = |method: Method, uri: &'static str| {
            let app = app.clone();
            async move {
                let response = app
                    .oneshot(
                        Request::builder()
                            .method(method)
                            .uri(uri)
                            .body(Body::empty())
                            .expect("request builds"),
                    )
                    .await
                    .expect("router responds");
                let header = |name| {
                    response
                        .headers()
                        .get(name)
                        .map(|value| value.to_str().expect("text").to_owned())
                };

                (response.status(), header(DEPRECATION), header(SUNSET))
            }
        };
        let since = Some("@1803859200".to_owned());
        let sunset = Some("Wed, 01 Sep 2027 00:00:00 GMT".to_owned());

        assert_eq!(
            answer(Method::GET, "/api/v1/auth/me").await,
            (StatusCode::UNAUTHORIZED, since.clone(), sunset.clone())
        );
        // `HEAD` is served by the `GET` route, and is the same operation.
        assert_eq!(
            answer(Method::HEAD, "/api/v1/auth/me").await,
            (StatusCode::UNAUTHORIZED, since.clone(), sunset)
        );
        assert_eq!(
            answer(Method::POST, "/api/v1/auth/logout?dryRun=true").await,
            (StatusCode::UNPROCESSABLE_ENTITY, since, None)
        );

        // Not the operation: another method on its path, a neighbour, and a
        // path no route matches.
        for (method, uri, status) in [
            (
                Method::DELETE,
                "/api/v1/auth/me",
                StatusCode::METHOD_NOT_ALLOWED,
            ),
            (
                Method::GET,
                "/api/v1/auth/logout",
                StatusCode::METHOD_NOT_ALLOWED,
            ),
            (Method::GET, "/api/v1/auth/me/", StatusCode::NOT_FOUND),
            (Method::GET, "/api/v1/nope", StatusCode::NOT_FOUND),
        ] {
            assert_eq!(
                answer(method.clone(), uri).await,
                (status, None, None),
                "{method} {uri}"
            );
        }
    }

    /// **A route's own `Cache-Control` stands** (#881 AC6). No route sets one
    /// today, so the clause is pinned on a test-local route through the same
    /// `without_caching` the nest goes through; `overriding` in its place
    /// reddens the first assertion.
    ///
    /// The route is `"/"`, which `every_annotated_route_reaches_the_document`
    /// excuses as scaffolding, and its `POST` is the control: the same path,
    /// saying nothing of its own.
    #[tokio::test]
    async fn a_route_that_sets_its_own_cache_control_keeps_it() {
        let api = without_caching(
            Router::new().route(
                "/",
                axum::routing::get(|| async {
                    ([(header::CACHE_CONTROL, "private, max-age=60")], "own")
                })
                .post(|| async { "plain" }),
            ),
        )
        .with_state(test_state());

        let cache_control = |method: Method, uri: &'static str| {
            let api = api.clone();
            async move {
                let response = api
                    .oneshot(
                        Request::builder()
                            .method(method)
                            .uri(uri)
                            .body(Body::empty())
                            .expect("request builds"),
                    )
                    .await
                    .expect("router responds");

                response
                    .headers()
                    .get_all(header::CACHE_CONTROL)
                    .iter()
                    .map(|value| value.to_str().expect("text").to_owned())
                    .collect::<Vec<_>>()
            }
        };

        assert_eq!(
            cache_control(Method::GET, "/").await,
            ["private, max-age=60"]
        );
        assert_eq!(cache_control(Method::POST, "/").await, ["no-store"]);
        // And the fallback, which is this router's own and not the root's.
        assert_eq!(cache_control(Method::GET, "/nope").await, ["no-store"]);
    }
}
