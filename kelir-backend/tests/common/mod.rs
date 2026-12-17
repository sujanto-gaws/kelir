//! Integration test harness (coding standard §2.9).
//!
//! Provides a [`TestApp`]: a private, freshly migrated PostgreSQL database plus
//! the real Axum router built over the real [`AppState`], driven in-process
//! through `tower::ServiceExt::oneshot` so no port is bound and nothing is
//! mocked. Repository and service behaviour is therefore exercised against the
//! actual DDL in `kelir-backend/migrations/`, not against a stand-in.
//!
//! # Isolation: one database per test
//!
//! Cargo runs tests in parallel by default, so every test needs its own data.
//! Three options were available:
//!
//! * **Transactional rollback** — impossible here without changing application
//!   code. [`AppState`] holds a `PgPool`, and the services under test open their
//!   own transactions (`state.pool.begin()`); a test cannot hand them an
//!   enclosing transaction to roll back. Forcing it would mean threading a
//!   connection through `AppState`, which would change production code to suit
//!   the tests and would make it impossible to test transactionality — the
//!   thing this suite most needs to be able to test (outbox atomicity, hook
//!   `REJECT` rollback) once those exist.
//! * **Schema per test** — fast, but `search_path` is per connection, so every
//!   pooled connection would need an `after_connect` hook, and any future
//!   migration that names `public` explicitly would silently escape the
//!   sandbox. It also cannot isolate anything database-scoped.
//! * **Database per test** — chosen. Complete isolation including sequences,
//!   advisory locks and `_sqlx_migrations`; the only cost is running four small
//!   migration files per test, which measures in the tens of milliseconds. It
//!   is also the only option under which concurrency tests (parallel document
//!   numbering, optimistic task races) mean anything.
//!
//! Each database is named `kelir_test_<uuid>` and dropped in [`Drop`], which
//! runs on assertion failure as well as on success. A killed process (Ctrl-C,
//! CI cancellation) can still leave one behind; they are harmless and are
//! removed by dropping the server's databases matching that prefix.
//!
//! # Harness failure is not assertion failure
//!
//! Anything the harness itself needs — reaching PostgreSQL, creating the
//! database, migrating, signing in a fixture user — fails through
//! [`harness_failure`], which prints a banner naming the step and the fix. A
//! developer with no database running gets that, not a puzzling assertion.

// Each integration test binary includes this module and uses only the part it
// needs, so "unused here" is normal and is not dead code.
#![allow(
    dead_code,
    reason = "shared harness; each test binary uses a different subset"
)]

pub mod audit_chain;
pub mod definition_fixtures;
pub mod fixtures;
pub mod gate;
pub mod operations;

use std::env;
use std::net::SocketAddr;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use serde_json::Value;
use sqlx::{Connection, PgConnection, PgPool};
use tower::ServiceExt;
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

use kelir_backend::config::{AppConfig, AppEnv, BootstrapAdmin};
use kelir_backend::mail::{Mail, Mailer};
use kelir_backend::state::AppState;
use kelir_backend::{db, modules, router};

/// Username of the administrator every [`TestApp`] starts with.
pub const ADMIN_USERNAME: &str = "admin.kelir";

/// Its password. Above `MIN_PASSWORD_LENGTH` and not one of the placeholder
/// secrets `AppConfig` refuses outside development.
pub const ADMIN_PASSWORD: &str = "bootstrap-administrator-password";

/// Signing secret for the harness. Fixed so a token minted in one place in a
/// test verifies in another.
pub const JWT_SECRET: &str = "integration-test-signing-secret-at-least-32-bytes";

/// Connections one test instance may hold.
///
/// Each test spawns its own application and so its own pool, and they run
/// concurrently against one PostgreSQL. At the production ceiling of ten, a
/// runner wide enough for twenty tests asks for two hundred connections from a
/// server that allows a hundred by default, and the failure surfaces as an
/// acquire timeout in an unrelated test. Five is above what any single test
/// here uses at once and low enough to keep the arithmetic safe.
pub const TEST_POOL_MAX_CONNECTIONS: u32 = 5;

/// The socket peer every request appears to come from.
///
/// `oneshot` binds no socket, so there is no real peer to report; the router
/// still needs one, because that address is the caller's identity to the
/// authentication rate limiter and to the audit trail. TEST-NET-1
/// (RFC 5737) — never routable, so it cannot be mistaken for a real client.
pub const TEST_PEER: SocketAddr = SocketAddr::new(
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1)),
    41234,
);

/// A running application over a private database.
pub struct TestApp {
    /// **The owner's pool**: the role that migrated the database and owns its
    /// tables. Exposed so tests can arrange and assert against the database
    /// directly — what the API reports and what was actually stored are
    /// different claims — including what only an owner may do, such as a
    /// test's own trigger or [`fixtures::write_past_the_audit_trigger`].
    pub pool: PgPool,
    /// **The pool the router serves on**, as [`SERVING_ROLE`]: a role that
    /// owns no relation, function, schema or type and may not change
    /// `audit_events` (ADR-0051 §2, #842).
    /// **A test that starves the router of connections holds these**, not
    /// [`TestApp::pool`]'s: the two pools are separate since #842.
    pub serving_pool: PgPool,
    pub state: AppState,
    /// The database this instance owns, for diagnostics.
    pub database_name: String,
    /// Connection string to the *server*, used to create and drop the above.
    maintenance_url: String,
}

impl TestApp {
    /// Provisions a database, applies every migration, runs the first-run
    /// bootstrap and returns the application over it.
    ///
    /// **The bootstrap is used, not bypassed.** `modules::auth::bootstrap`
    /// is the only path by which a real deployment acquires its first
    /// administrator, so exercising it here means the administrator these tests
    /// authorise with is the same account production would have, and a
    /// regression in the bootstrap (wrong role, missing grant, failing insert)
    /// surfaces as a test failure rather than a live incident.
    ///
    /// The credentials reach it through a constructed [`AppConfig`] rather than
    /// through `KELIR_BOOTSTRAP_ADMIN_*` in the process environment: environment
    /// variables are process-global, and tests running in parallel would race
    /// on them. `AppConfig::from_env`'s own parsing of those variables is
    /// covered by its unit tests.
    pub async fn spawn() -> Self {
        Self::spawn_with(|_| {}).await
    }

    /// A [`TestApp::spawn`] whose configuration the caller adjusts first.
    ///
    /// Exists for one setting: `multi_tenant`. Tenancy is a deployment
    /// property, so the behaviour that depends on it — sign-in requiring a
    /// tenant code, and a second tenant's administrator being able to sign in
    /// at all — cannot be reached from a fixture. Everything else about the
    /// instance is unchanged, including the bootstrap, so a test that adjusts
    /// nothing is exactly `spawn`.
    ///
    /// The adjustment runs *before* the bootstrap, which is what makes it
    /// meaningful: `KELIR_DEFAULT_TENANT_CODE` decides which tenant the first
    /// administrator lands in, and that is the tenant every tenant-administration
    /// check compares against.
    pub async fn spawn_with(adjust: impl FnOnce(&mut AppConfig)) -> Self {
        Self::spawn_with_mailer(adjust, Mailer::captured()).await
    }

    /// A [`TestApp::spawn_with`] whose mailer the caller supplies.
    ///
    /// Exists for one mailer: a [`Mailer::captured_taking`] with a delay, which
    /// is the slow transport #202 needed and could not inject. Everything else
    /// wants the default captured one.
    pub async fn spawn_with_mailer(adjust: impl FnOnce(&mut AppConfig), mailer: Mailer) -> Self {
        capture_backend_logs();

        let maintenance_url = server_url();
        let database_name = format!("kelir_test_{}", Uuid::now_v7().simple());

        create_database(&maintenance_url, &database_name).await;

        let database_url = with_database(&maintenance_url, &database_name);
        let pool = db::create_pool_with_max_connections(&database_url, TEST_POOL_MAX_CONNECTIONS)
            .unwrap_or_else(|error| {
                harness_failure(
                    "build a connection pool for the test database",
                    &error.to_string(),
                    &database_url,
                )
            });

        // Before the migrations, so the default privileges grant every table
        // they create, as the provisioner's do on a host.
        provision_the_serving_role(&pool, &database_name, &database_url).await;

        // The real migration runner over the real migration directory: whatever
        // a developer's database has drifted to is irrelevant, this is the
        // committed schema.
        db::run_migrations(&pool).await.unwrap_or_else(|error| {
            harness_failure(
                "apply kelir-backend/migrations to the test database",
                &error.to_string(),
                &database_url,
            )
        });

        // **The router serves as the serving role**, as the binary does: the
        // narrowing and the posture check below are the binary's own.
        let serving_url = as_the_serving_role(&database_url);
        let serving_pool =
            db::create_pool_with_max_connections(&serving_url, TEST_POOL_MAX_CONNECTIONS)
                .unwrap_or_else(|error| {
                    harness_failure(
                        "build the serving role's pool for the test database",
                        &error.to_string(),
                        &serving_url,
                    )
                });

        let mut owner = pool.acquire().await.unwrap_or_else(|error| {
            harness_failure(
                "take an owner's connection to narrow with",
                &error.to_string(),
                &database_url,
            )
        });
        db::narrow_serving_role(&mut owner, &serving_pool)
            .await
            .unwrap_or_else(|error| {
                harness_failure(
                    "narrow the serving role's privileges",
                    &error.to_string(),
                    &database_url,
                )
            });
        drop(owner);
        db::check_serving_posture(&serving_pool)
            .await
            .unwrap_or_else(|error| {
                harness_failure(
                    "check the serving role's posture",
                    &error.to_string(),
                    &serving_url,
                )
            });

        let mut config = test_config(&serving_url, &database_url);
        adjust(&mut config);

        modules::auth::bootstrap::ensure_administrator(&serving_pool, &config)
            .await
            .unwrap_or_else(|error| {
                harness_failure(
                    "create the first-run administrator",
                    &error.to_string(),
                    &database_url,
                )
            });

        // A captured mailer rather than a real one: the reset flow's tests
        // read the link out of the delivered message, which is how a person
        // gets it. Fetching the token from `password_reset_tokens` instead
        // would prove the row was written and nothing about whether anybody
        // could have used it.
        let state = AppState::with_mailer(serving_pool.clone(), config, mailer);

        Self {
            pool,
            serving_pool,
            state,
            database_name,
            maintenance_url,
        }
    }

    /// The application router. Rebuilt per call because `oneshot` consumes the
    /// service; the state behind it is shared, so this is not a fresh app.
    ///
    /// A caller driving this directly must put a [`ConnectInfo`] in the
    /// request's extensions, as [`TestApp::send`] does — see [`TEST_PEER`].
    pub fn router(&self) -> Router {
        router::create_router(self.state.clone())
    }

    /// Sends a request through the whole stack: routing, CORS layer,
    /// extractors, handler, service, repository, database.
    pub async fn send(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> TestResponse {
        self.send_from(TEST_PEER, method, uri, token, body).await
    }

    /// As [`TestApp::send`], from a chosen peer address.
    ///
    /// The address is what the authentication rate limiter keys on, so a test
    /// that needs two callers distinguishes them here rather than by sending a
    /// header — `X-Forwarded-For` is deliberately ignored unless the deployment
    /// says how many proxies wrote it (`middleware::client_address`).
    pub async fn send_from(
        &self,
        peer: SocketAddr,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> TestResponse {
        let mut builder = Request::builder().method(method).uri(uri);

        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }

        let mut request = match body {
            Some(json) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string())),
            None => builder.body(Body::empty()),
        }
        .unwrap_or_else(|error| harness_failure("build a test request", &error.to_string(), uri));

        // What `axum::serve` supplies through `into_make_service_with_connect_info`
        // and `oneshot` does not. Handlers on `/auth` resolve the caller's
        // address from it and fail closed without it, deliberately: there is no
        // safe fallback, and inventing a shared one is the defect that made the
        // login rate limit steerable in the first place.
        request.extensions_mut().insert(ConnectInfo(peer));

        let response = self
            .router()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});

        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap_or_else(|error| {
                harness_failure("read a response body", &error.to_string(), uri)
            });

        TestResponse {
            status,
            // A 204 has no body, and an unparseable body is worth seeing rather
            // than panicking over: the status is usually the assertion.
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// A `multipart/form-data` POST, with one file part and an optional
    /// `description`.
    ///
    /// **Built by hand rather than with a crate.** The body is three lines of
    /// formatting; a dependency that exists only to write them is a dependency
    /// to keep in step, and the point of this helper is that the bytes on the
    /// wire are the ones the test wrote. The boundary is fixed for the same
    /// reason — nothing here is guessing what the parser will see.
    pub async fn post_multipart(
        &self,
        uri: &str,
        token: Option<&str>,
        file_name: &str,
        content_type: &str,
        content: &[u8],
        description: Option<&str>,
    ) -> TestResponse {
        const BOUNDARY: &str = "kelirtestboundary";

        let mut body: Vec<u8> = Vec::new();

        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n");

        if let Some(description) = description {
            body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
            body.extend_from_slice(b"Content-Disposition: form-data; name=\"description\"\r\n\r\n");
            body.extend_from_slice(description.as_bytes());
            body.extend_from_slice(b"\r\n");
        }

        body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());

        self.send_raw(
            uri,
            token,
            &format!("multipart/form-data; boundary={BOUNDARY}"),
            body,
        )
        .await
    }

    /// A `multipart/form-data` POST carrying a `categoryId` part beside the
    /// file — the shape the upload form takes once a person has filed what
    /// they are attaching ([#254](https://github.com/sujanto-gaws/kelir/issues/254)
    /// AC1).
    ///
    /// A separate method rather than a seventh parameter on
    /// [`Self::post_multipart`]: three test files call that one and none of
    /// them is about categories.
    pub async fn post_multipart_with_category(
        &self,
        uri: &str,
        token: Option<&str>,
        file_name: &str,
        content_type: &str,
        content: &[u8],
        category_id: &str,
    ) -> TestResponse {
        const BOUNDARY: &str = "kelirtestboundary";

        let mut body: Vec<u8> = Vec::new();

        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n");

        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"categoryId\"\r\n\r\n");
        body.extend_from_slice(category_id.as_bytes());
        body.extend_from_slice(b"\r\n");

        body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());

        self.send_raw(
            uri,
            token,
            &format!("multipart/form-data; boundary={BOUNDARY}"),
            body,
        )
        .await
    }

    /// A `multipart/form-data` POST with **no** file part — the shape a form
    /// takes when its file input was left empty.
    pub async fn post_multipart_without_file(
        &self,
        uri: &str,
        token: Option<&str>,
        description: &str,
    ) -> TestResponse {
        const BOUNDARY: &str = "kelirtestboundary";

        let mut body: Vec<u8> = Vec::new();

        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"description\"\r\n\r\n");
        body.extend_from_slice(description.as_bytes());
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());

        self.send_raw(
            uri,
            token,
            &format!("multipart/form-data; boundary={BOUNDARY}"),
            body,
        )
        .await
    }

    /// A GET whose response is **not** JSON.
    ///
    /// Every other helper here parses the body into a `Value`, which is right
    /// for an API that answers in one envelope — and wrong for the one route
    /// that answers with a file. This returns the bytes and the headers, because
    /// for a download those *are* the response: the content type and the
    /// disposition are the security-relevant half.
    pub async fn get_raw(&self, uri: &str, token: Option<&str>) -> RawResponse {
        let mut builder = Request::builder().method(Method::GET).uri(uri);

        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }

        let mut request = builder.body(Body::empty()).unwrap_or_else(|error| {
            harness_failure("build a test request", &error.to_string(), uri)
        });

        request.extensions_mut().insert(ConnectInfo(TEST_PEER));

        let response = self
            .router()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});

        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap_or_else(|error| {
                harness_failure("read a response body", &error.to_string(), uri)
            })
            .to_vec();

        RawResponse {
            status,
            headers,
            bytes,
        }
    }

    /// A POST of a body this harness does not build for you.
    async fn send_raw(
        &self,
        uri: &str,
        token: Option<&str>,
        content_type: &str,
        body: Vec<u8>,
    ) -> TestResponse {
        let mut builder = Request::builder().method(Method::POST).uri(uri);

        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }

        let mut request = builder
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(body))
            .unwrap_or_else(|error| {
                harness_failure("build a test request", &error.to_string(), uri)
            });

        request.extensions_mut().insert(ConnectInfo(TEST_PEER));

        let response = self
            .router()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});

        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap_or_else(|error| {
                harness_failure("read a response body", &error.to_string(), uri)
            });

        TestResponse {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// A request carrying headers this harness does not normally send.
    ///
    /// Exists for one class of test: proving that a header a **caller** wrote
    /// does not reach somewhere it should not. `X-Forwarded-For` is the case —
    /// `middleware::client_address` ignores it entirely unless the deployment
    /// says how many proxies wrote it, and the only way to assert that is to
    /// send one.
    pub async fn send_with_headers(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> TestResponse {
        let mut builder = Request::builder().method(method).uri(uri);

        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }

        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }

        let mut request = match body {
            Some(json) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string())),
            None => builder.body(Body::empty()),
        }
        .unwrap_or_else(|error| harness_failure("build a test request", &error.to_string(), uri));

        request.extensions_mut().insert(ConnectInfo(TEST_PEER));

        let response = self
            .router()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});

        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap_or_else(|error| {
                harness_failure("read a response body", &error.to_string(), uri)
            });

        TestResponse {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    pub async fn get(&self, uri: &str, token: Option<&str>) -> TestResponse {
        self.send(Method::GET, uri, token, None).await
    }

    pub async fn post(&self, uri: &str, token: Option<&str>, body: Value) -> TestResponse {
        self.send(Method::POST, uri, token, Some(body)).await
    }

    pub async fn put(&self, uri: &str, token: Option<&str>, body: Value) -> TestResponse {
        self.send(Method::PUT, uri, token, Some(body)).await
    }

    pub async fn delete(&self, uri: &str, token: Option<&str>) -> TestResponse {
        self.send(Method::DELETE, uri, token, None).await
    }

    /// The messages delivered once `count` of them have arrived.
    ///
    /// **Why waiting is now part of reading.** The reset flow hands its send to
    /// the runtime rather than awaiting it (#202), so a message is delivered
    /// shortly *after* the response the test just read. Reading
    /// `captured_messages()` straight away would be a race whose green result
    /// depends on the scheduler.
    ///
    /// Panics as a harness failure if the count does not arrive, because a test
    /// that hangs here is a broken send path rather than a slow one.
    pub async fn mail_delivered(&self, count: usize) -> Vec<Mail> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

        loop {
            let delivered = self.state.mailer.captured_messages();

            if delivered.len() >= count {
                return delivered;
            }

            if std::time::Instant::now() >= deadline {
                harness_failure(
                    &format!("wait for {count} delivered message(s)"),
                    &format!("{} arrived", delivered.len()),
                    &self.database_name,
                );
            }

            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
    }

    /// Whatever has been delivered once any detached send has had its turn.
    ///
    /// For the assertions that no mail was sent. There is no arrival to wait
    /// for, so this yields to the runtime and gives a queued send a window
    /// instead — small, because it is paid by every test that calls it, and
    /// enough for an in-process captured send whose only cost is a lock.
    pub async fn mail_settled(&self) -> Vec<Mail> {
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        self.state.mailer.captured_messages()
    }

    /// Runs one delivery pass of the notification sender
    /// ([#257](https://github.com/sujanto-gaws/kelir/issues/257)).
    ///
    /// **The worker's work with the waiting taken out.** `worker::run` is a loop
    /// with a sleep in it, which a test can only wait on; `pass` is the same
    /// work, and driving it here means a test asserts what a delivery did rather
    /// than how long it took to happen — the seam
    /// `attachment::worker::pass` exists for, used the same way.
    pub async fn deliver_notifications(&self) {
        kelir_backend::modules::notification::worker::pass(&self.state)
            .await
            .expect("the delivery pass");
    }

    /// Runs one pass of the outbox worker (ADR-0041), and returns how many
    /// events it claimed.
    ///
    /// The seam [`Self::deliver_notifications`] uses, for the same reason: the
    /// worker's loop sleeps, and a test asserts what a delivery did.
    pub async fn deliver_outbox(&self) -> usize {
        kelir_backend::modules::outbox::worker::pass(&self.state)
            .await
            .expect("the outbox pass")
    }

    /// What the captured mailer holds right now.
    ///
    /// No waiting: [`Self::deliver_notifications`] has already returned, so a
    /// message that was going to be sent has been.
    pub fn sent_mail(&self) -> Vec<Mail> {
        self.state.mailer.captured_messages()
    }

    /// Signs in naming a tenant, as a multi-tenant deployment's client does.
    ///
    /// Separate from [`TestApp::sign_in`] rather than an `Option` parameter on
    /// it, because the two are different claims: `sign_in` asserts that the
    /// unchanged single-tenant login contract still works, and this asserts
    /// that the tenant-code half does. Every existing test uses the first, and
    /// should keep proving that.
    pub async fn sign_in_to(&self, tenant_code: &str, username: &str, password: &str) -> String {
        let response = self
            .post(
                "/api/v1/auth/login",
                None,
                serde_json::json!({
                    "username": username,
                    "password": password,
                    "tenantCode": tenant_code,
                }),
            )
            .await;

        if response.status != StatusCode::OK {
            sign_in_failure(username, &response);
        }

        response.body["data"]["accessToken"]
            .as_str()
            .unwrap_or_else(|| {
                harness_failure(
                    "read accessToken from the sign-in response",
                    &response.body.to_string(),
                    &self.database_name,
                )
            })
            .to_owned()
    }

    /// Signs in through `POST /api/v1/auth/login` and returns the access token.
    ///
    /// **A failure here is not a harness failure.** Every test in this suite
    /// gets its token this way, so a broken login path breaks all of them at
    /// this line — and the harness banner's claim that "nothing about the code
    /// under test has been proven or disproven" would then be flatly false. It
    /// panics through [`sign_in_failure`] instead, which says so (#59).
    pub async fn sign_in(&self, username: &str, password: &str) -> String {
        let response = self
            .post(
                "/api/v1/auth/login",
                None,
                serde_json::json!({ "username": username, "password": password }),
            )
            .await;

        if response.status != StatusCode::OK {
            sign_in_failure(username, &response);
        }

        response.body["data"]["accessToken"]
            .as_str()
            .unwrap_or_else(|| {
                harness_failure(
                    "read accessToken from the sign-in response",
                    &response.body.to_string(),
                    &self.database_name,
                )
            })
            .to_owned()
    }

    /// An access token for the bootstrap administrator, which holds every
    /// permission in the catalogue.
    pub async fn administrator_token(&self) -> String {
        self.sign_in(ADMIN_USERNAME, ADMIN_PASSWORD).await
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        let maintenance_url = self.maintenance_url.clone();
        let database_name = self.database_name.clone();

        // Drop is synchronous and may run while unwinding from a failed
        // assertion, so teardown gets its own thread with its own runtime, and
        // is joined so the database is gone before the process moves on.
        //
        // The application pool is deliberately *not* closed here. Its sockets
        // are registered with the test's own current-thread runtime, and that
        // runtime's only thread is the one blocked on this join — awaiting
        // anything on those connections from here would deadlock. `WITH (FORCE)`
        // makes that unnecessary: the server terminates the remaining backends,
        // and the pool's connections are discarded when this struct's fields
        // drop a moment later.
        let cleanup = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("test cleanup runtime builds");

            runtime.block_on(async move {
                let Ok(mut connection) = PgConnection::connect(&maintenance_url).await else {
                    return Err("could not reach the server to drop the database".to_owned());
                };

                let forced = sqlx::query(&format!(
                    r#"DROP DATABASE IF EXISTS "{database_name}" WITH (FORCE)"#
                ))
                .execute(&mut connection)
                .await;

                // WITH (FORCE) needs PostgreSQL 13 or later. Fall back so an
                // older developer install fails on its own merits rather than on
                // a syntax error during teardown.
                let outcome = match forced {
                    Ok(_) => Ok(()),
                    Err(_) => sqlx::query(&format!(r#"DROP DATABASE IF EXISTS "{database_name}""#))
                        .execute(&mut connection)
                        .await
                        .map(|_| ())
                        .map_err(|error| error.to_string()),
                };

                let _ = connection.close().await;
                outcome
            })
        });

        let outcome = cleanup.join();

        // Never panic from Drop: during unwinding that aborts the process and
        // the real assertion failure is never reported.
        let message = match outcome {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error),
            Err(_) => Some("the cleanup thread panicked".to_owned()),
        };

        if let Some(message) = message {
            eprintln!(
                "warning: test database {} was not dropped ({message}); \
                 remove it manually",
                self.database_name
            );
        }
    }
}

/// A response, decoded far enough to assert on.
pub struct TestResponse {
    pub status: StatusCode,
    pub body: Value,
}

impl TestResponse {
    /// The stable machine-readable code from the error envelope
    /// (naming convention §5), if this is an error response.
    pub fn error_code(&self) -> Option<&str> {
        self.body["error"]["code"].as_str()
    }

    /// The `data` member of a success envelope.
    pub fn data(&self) -> &Value {
        &self.body["data"]
    }

    /// Asserts a 422 `VALIDATION_ERROR` whose one detail at `path` carries
    /// `code`. Details at other paths are allowed.
    pub fn assert_refused_at(&self, path: &str, code: &str) {
        assert_eq!(
            self.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "expected a 422 at `{path}`: {}",
            self.body
        );
        assert_eq!(self.error_code(), Some("VALIDATION_ERROR"), "{}", self.body);
        let at_path: Vec<&Value> = self.body["error"]["details"]
            .as_array()
            .expect("details")
            .iter()
            .filter(|detail| detail["path"] == path)
            .collect();
        assert_eq!(at_path.len(), 1, "one detail at `{path}`: {}", self.body);
        assert_eq!(at_path[0]["code"], code, "{}", self.body);
    }
}

/// A response this harness did not parse — the file routes answer with bytes.
pub struct RawResponse {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub bytes: Vec<u8>,
}

impl RawResponse {
    /// One header as a `String`, or `None` when it is absent or not text.
    pub fn header(&self, name: header::HeaderName) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned)
    }
}

// ---------------------------------------------------------------------------
// Provisioning
// ---------------------------------------------------------------------------

/// Sends the backend's own `tracing` output to the test harness, once per test
/// binary ([#274]).
///
/// # The log that was not there
///
/// [#274] is an unexplained 500 seen once in a full suite run and never since.
/// Its first acceptance criterion is *a failing run is captured with the
/// backend's log*, and that could not be satisfied by trying harder: **no test
/// binary installed a subscriber**, so `error.rs`'s
/// `tracing::error!(error = ?source, "request failed with an internal error")`
/// — which carries the `sqlx` error behind every `INTERNAL_ERROR` — was written
/// to nothing at all. A rerun would have produced the same generic envelope and
/// the same absence.
///
/// # Why it is on by default, and quiet anyway
///
/// The failure this exists for happens **once in some number of runs**, so a
/// flag somebody remembers to set for the run that fails is a flag for the run
/// that already failed. The filter is `error` and above, and `with_test_writer`
/// routes it through libtest's per-test capture — so a passing run prints
/// nothing, and a run where the server failed prints why, under the test that
/// failed.
///
/// `KELIR_TEST_LOG` overrides the filter for somebody chasing something
/// specific: `KELIR_TEST_LOG=kelir_backend=debug,sqlx=warn`, with
/// `--nocapture` to see it from a passing test too.
///
/// [#274]: https://github.com/sujanto-gaws/kelir/issues/274
fn capture_backend_logs() {
    static ONCE: std::sync::Once = std::sync::Once::new();

    ONCE.call_once(|| {
        let filter = EnvFilter::try_from_env("KELIR_TEST_LOG")
            .unwrap_or_else(|_| EnvFilter::new("kelir_backend=error"));

        // `try_init` rather than `init`: a test binary that has already set a
        // subscriber some other way keeps it, and the harness does not panic
        // over logging.
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_test_writer()
            .with_target(true)
            .try_init();
    });
}

/// Configuration for a test instance.
///
/// Built here rather than reusing `AppConfig::test_default()`, which is
/// `#[cfg(test)]` and so exists only inside the library's own unit tests.
fn test_config(serving_url: &str, owner_url: &str) -> AppConfig {
    AppConfig {
        app_name: "Kelir".to_owned(),
        app_env: AppEnv::Test,
        bind_address: "127.0.0.1:0".to_owned(),
        // The two URLs the binary would be given (ADR-0051 §2). The harness
        // opens its pools itself, so the owner's is here for a test that
        // reads it, such as one that starts the database as the binary does.
        database_url: serving_url.to_owned(),
        database_migration_url: Some(owner_url.to_owned()),
        // The pool above is built from the URL alone, as these leave it.
        database_ssl_mode: None,
        database_ssl_root_cert: None,
        jwt_secret: JWT_SECRET.to_owned(),
        storage_driver: "local".to_owned(),
        // **Real object storage, not a double.** This harness's own header says
        // nothing is mocked, and it already requires a live PostgreSQL for the
        // same reason: a repository verified against a stand-in is verified
        // against the stand-in. `KELIR_STORAGE_ENDPOINT` points at the MinIO the
        // compose stack runs and CI starts beside `postgres`; the bucket is
        // provisioned by whoever started it, because this process holds
        // credentials that can put and get objects and not credentials that can
        // create buckets.
        storage_endpoint: env::var("KELIR_STORAGE_ENDPOINT")
            .unwrap_or_else(|_| "http://localhost:9000".to_owned()),
        storage_bucket: env::var("KELIR_STORAGE_BUCKET")
            .unwrap_or_else(|_| "kelir-test".to_owned()),
        storage_access_key: env::var("KELIR_STORAGE_ACCESS_KEY")
            .unwrap_or_else(|_| "minioadmin".to_owned()),
        storage_secret_key: env::var("KELIR_STORAGE_SECRET_KEY")
            .unwrap_or_else(|_| "minioadmin".to_owned()),
        storage_region: env::var("KELIR_STORAGE_REGION").unwrap_or_else(|_| "us-east-1".to_owned()),
        // **A limit the tests can exceed without sending 25 MB.** The production
        // default is 25 MB; a test that had to reach it would spend a second of
        // wall clock proving a number. The refusal is the same one either way —
        // the layer, not the size.
        storage_max_upload_bytes: env::var("KELIR_STORAGE_MAX_UPLOAD_BYTES")
            .ok()
            .and_then(|raw| raw.parse().ok())
            .unwrap_or(4096),
        storage_allowed_mime_types: vec!["application/pdf".to_owned(), "image/png".to_owned()],
        // **The harness does not run the scan worker**, so these address a
        // scanner that is not there — which is the point for every test but the
        // one that starts its own listener and passes the address in. An
        // attachment stays `PENDING` unless a test says otherwise, which is
        // exactly what a deployment with no scanner does.
        clamav_host: env::var("KELIR_CLAMAV_HOST").unwrap_or_else(|_| "127.0.0.1".to_owned()),
        clamav_port: env::var("KELIR_CLAMAV_PORT")
            .ok()
            .and_then(|raw| raw.parse().ok())
            .unwrap_or(3310),
        clamav_poll_seconds: 1,
        notification_poll_seconds: 1,
        // The harness uses a captured mailer, so this is never dialled — but a
        // host is left set deliberately: an empty one would exercise the
        // no-SMTP path rather than the one a deployment runs.
        smtp_host: "localhost".to_owned(),
        smtp_port: 1025,
        mail_from: "no-reply@kelir.test".to_owned(),
        frontend_url: "http://localhost:5173".to_owned(),
        multi_tenant: false,
        default_tenant_code: "SYSTEM".to_owned(),
        // Nothing sits in front of the router here, so the peer address below is
        // the whole truth and X-Forwarded-For must not be read. This is also the
        // production default (see `middleware::client_address`).
        trusted_proxy_hops: 0,
        api_token_max_life_days: 90,
        // The production default: no private range is reachable, and loopback
        // is refused. A test that calls a mock server on 127.0.0.1 turns the
        // seam on through `TestApp::spawn_with` — see
        // `tests/integration_test_call.rs`.
        integration_allowed_cidrs: Vec::new(),
        integration_allow_loopback: false,
        // The system resolver answers every name; a test that needs a name to
        // resolve to chosen addresses fills this through `spawn_with`.
        integration_dns_overrides: std::collections::HashMap::new(),
        bootstrap_admin: Some(BootstrapAdmin {
            username: ADMIN_USERNAME.to_owned(),
            email: "admin@kelir.test".to_owned(),
            password: ADMIN_PASSWORD.to_owned(),
        }),
    }
}

/// Where the PostgreSQL server is.
///
/// `DATABASE_URL` first: it is what CI sets and what `sqlx::query!` verifies
/// against at compile time, so the database the tests run on is the database the
/// queries were checked against. `KELIR_DATABASE_URL` is accepted as a fallback
/// because that is what a developer running the app already has set.
pub fn server_url() -> String {
    std::env::var("DATABASE_URL")
        .or_else(|_| std::env::var("KELIR_DATABASE_URL"))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            harness_failure(
                "find a PostgreSQL to run against",
                "neither DATABASE_URL nor KELIR_DATABASE_URL is set",
                "<unset>",
            )
        })
}

/// The serving role every test database grants (ADR-0051 §2).
///
/// Roles are per cluster, so it is one role for every test database, created
/// by the first test that needs it. **The server's role needs `CREATEROLE`**,
/// or this role created beforehand with [`SERVING_ROLE_PASSWORD`]
/// (Installation guide §3). CI's role is the service container's superuser.
pub const SERVING_ROLE: &str = "kelir_test_app";

/// Its password. The role reaches nothing but test databases.
pub const SERVING_ROLE_PASSWORD: &str = "kelir-test-app-password";

/// `database_url`, signed in as [`SERVING_ROLE`].
pub fn as_the_serving_role(database_url: &str) -> String {
    signed_in_as(database_url, SERVING_ROLE)
}

/// `database_url`, signed in as `role` with [`SERVING_ROLE_PASSWORD`].
fn signed_in_as(database_url: &str, role: &str) -> String {
    let mut url = url::Url::parse(database_url).unwrap_or_else(|error| {
        harness_failure("parse the database URL", &error.to_string(), database_url)
    });

    if url.set_username(role).is_err() || url.set_password(Some(SERVING_ROLE_PASSWORD)).is_err() {
        harness_failure(
            "sign the database URL in as the serving role",
            "the URL has no host to sign in to",
            database_url,
        );
    }

    url.into()
}

/// A serving role of one test's own (ADR-0051 §2, #842).
///
/// **For a test that gives a serving role what is granted per cluster**: a
/// role attribute, a membership, a predefined role such as
/// `pg_execute_server_program`. Granted to [`SERVING_ROLE`], which every test
/// database shares, any of those would reach every test running beside it,
/// and the harness's own posture check would refuse them. A grant on a table
/// is per database and needs none of this.
///
/// Provisioned on the test's database as [`SERVING_ROLE`] is, with the grants
/// a host's `GRANT … ON ALL TABLES` gives, and narrowed by the binary's own
/// [`db::narrow_serving_role`]. **As made, it passes the posture check**: a
/// test that sees it refused after one change has seen that change refused.
pub struct ScratchServingRole {
    /// The role's name, unique to the test.
    pub name: String,
    /// The test database's URL, signed in as the role.
    pub url: String,
    /// A small pool, signed in as the role.
    pub pool: PgPool,
}

impl TestApp {
    /// A [`ScratchServingRole`] on this application's database. The test
    /// calls [`ScratchServingRole::drop_from`] when it is done; a test that
    /// panics first leaves a role behind that owns no relation, function,
    /// schema or type and reaches no database, since its database is
    /// dropped.
    pub async fn scratch_serving_role(&self) -> ScratchServingRole {
        // The whole id: a v7's leading digits are its timestamp, shared by
        // tests that start together. 51 characters, with room for a suffix.
        let name = format!("kelir_test_scratch_{}", Uuid::now_v7().simple());

        let statements = [
            format!("CREATE ROLE {name} WITH LOGIN PASSWORD '{SERVING_ROLE_PASSWORD}'"),
            format!(
                r#"GRANT CONNECT ON DATABASE "{}" TO {name}"#,
                self.database_name
            ),
            format!("GRANT USAGE ON SCHEMA public TO {name}"),
            format!(
                "GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO {name}"
            ),
            format!("GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO {name}"),
        ];

        for statement in &statements {
            sqlx::query(statement)
                .execute(&self.pool)
                .await
                .unwrap_or_else(|error| {
                    harness_failure(
                        &format!("provision the scratch serving role {name}"),
                        &error.to_string(),
                        &self.state.config.database_url,
                    )
                });
        }

        let url = signed_in_as(&self.state.config.database_url, &name);
        let pool = db::create_pool_with_max_connections(&url, 2).unwrap_or_else(|error| {
            harness_failure(
                "build the scratch serving role's pool",
                &error.to_string(),
                &url,
            )
        });

        let mut owner = self.pool.acquire().await.unwrap_or_else(|error| {
            harness_failure(
                "take an owner's connection to narrow with",
                &error.to_string(),
                &url,
            )
        });
        db::narrow_serving_role(&mut owner, &pool)
            .await
            .unwrap_or_else(|error| {
                harness_failure("narrow the scratch serving role", &error.to_string(), &url)
            });
        drop(owner);

        ScratchServingRole { name, url, pool }
    }
}

impl ScratchServingRole {
    /// Closes the role's pool, and drops the role and whatever it was granted
    /// or came to own, through the owner's pool. Best effort: a role left
    /// behind is a role that reaches nothing.
    pub async fn drop_from(self, app: &TestApp) {
        self.pool.close().await;

        for statement in [
            format!("DROP OWNED BY {}", self.name),
            format!("DROP ROLE IF EXISTS {}", self.name),
        ] {
            let _ = sqlx::query(&statement).execute(&app.pool).await;
        }
    }
}

/// Creates [`SERVING_ROLE`] if the cluster has none, and grants it this
/// database as the provisioner grants `kelir_app` a host's (ADR-0051 §2 and
/// §4), through the owner's pool.
///
/// The narrowing is not here: it is the binary's, and the harness calls the
/// binary's after migrating.
async fn provision_the_serving_role(owner: &PgPool, database_name: &str, database_url: &str) {
    // Tests start in parallel, in several processes, and two may race to
    // create the role; the loser finds it made.
    let create_the_role = format!(
        "DO $$
         BEGIN
             CREATE ROLE {SERVING_ROLE} WITH LOGIN PASSWORD '{SERVING_ROLE_PASSWORD}';
         EXCEPTION
             WHEN duplicate_object OR unique_violation THEN NULL;
         END
         $$"
    );

    let statements = [
        create_the_role,
        format!(r#"GRANT CONNECT ON DATABASE "{database_name}" TO {SERVING_ROLE}"#),
        "REVOKE CREATE ON SCHEMA public FROM PUBLIC".to_owned(),
        format!("GRANT USAGE ON SCHEMA public TO {SERVING_ROLE}"),
        format!(
            "ALTER DEFAULT PRIVILEGES IN SCHEMA public
                 GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO {SERVING_ROLE}"
        ),
        format!(
            "ALTER DEFAULT PRIVILEGES IN SCHEMA public
                 GRANT USAGE, SELECT ON SEQUENCES TO {SERVING_ROLE}"
        ),
    ];

    for statement in &statements {
        sqlx::query(statement)
            .execute(owner)
            .await
            .unwrap_or_else(|error| {
                harness_failure(
                    &format!("provision the serving role {SERVING_ROLE}"),
                    &error.to_string(),
                    database_url,
                )
            });
    }
}

async fn create_database(maintenance_url: &str, database_name: &str) {
    // Eager, unlike the application pool: a database that is not reachable must
    // be reported here, as a harness failure, rather than surfacing later as a
    // request that mysteriously returns 500.
    let mut connection = PgConnection::connect(maintenance_url)
        .await
        .unwrap_or_else(|error| {
            harness_failure("connect to PostgreSQL", &error.to_string(), maintenance_url)
        });

    // The name is a generated UUID, so it cannot carry an injection; quoted
    // regardless, because CREATE DATABASE takes no bind parameters and the
    // habit is worth keeping.
    sqlx::query(&format!(r#"CREATE DATABASE "{database_name}""#))
        .execute(&mut connection)
        .await
        .unwrap_or_else(|error| {
            harness_failure(
                &format!("create the test database {database_name}"),
                &error.to_string(),
                maintenance_url,
            )
        });

    let _ = connection.close().await;
}

/// Replaces the database in a connection string, preserving query parameters.
///
/// Public so `tests/harness.rs` can verify it directly. A `#[cfg(test)] mod`
/// here would run in every test binary that includes this module, reporting the
/// same tests two or three times.
pub fn with_database(url: &str, database_name: &str) -> String {
    let (before_query, query) = match url.split_once('?') {
        Some((base, query)) => (base, format!("?{query}")),
        None => (url, String::new()),
    };

    // Skip the scheme so the "//" of "postgres://" is not mistaken for the
    // separator before the database name.
    let authority_start = before_query.find("://").map_or(0, |index| index + 3);
    let prefix = match before_query[authority_start..].find('/') {
        Some(index) => &before_query[..authority_start + index],
        None => before_query,
    };

    format!("{prefix}/{database_name}{query}")
}

/// Hides the password between `://` and `@` in a connection string.
pub fn redact(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_owned();
    };
    let authority_start = scheme_end + 3;
    let Some(at) = url[authority_start..].find('@') else {
        return url.to_owned();
    };
    let credentials = &url[authority_start..authority_start + at];

    match credentials.split_once(':') {
        Some((user, _)) => format!(
            "{}{user}:***{}",
            &url[..authority_start],
            &url[authority_start + at..]
        ),
        None => url.to_owned(),
    }
}

/// Aborts a test because the harness could not do its job.
///
/// Deliberately loud and deliberately distinct from an assertion: the failure
/// is in the setup, so nothing about the code under test has been proven either
/// way, and reading it as a product defect would be wrong.
/// A fixture sign-in was refused.
///
/// Deliberately not a [`harness_failure`]: the login endpoint is application
/// code, and it just answered wrongly. Reporting that as a setup problem would
/// send a reader to check their PostgreSQL while the auth path is broken.
fn sign_in_failure(username: &str, response: &TestResponse) -> ! {
    panic!(
        "
         ==================== SIGN-IN REFUSED ====================
         This is a real failure of POST /api/v1/auth/login, not a setup
         problem. Every test takes its token through this call, so expect the
         rest of the suite to fail here too.
         
         username: {username}
         status:   {}
         body:     {}
         
         If the credentials are right, look at the authentication path before
         looking at the harness.
         =========================================================
",
        response.status, response.body
    )
}

fn harness_failure(step: &str, cause: &str, context: &str) -> ! {
    panic!(
        "\n\
         ==================== INTEGRATION TEST HARNESS FAILURE ====================\n\
         This is a setup failure, NOT a failed assertion. Nothing about the code\n\
         under test has been proven or disproven by this result.\n\
         \n\
         could not: {step}\n\
         cause:     {cause}\n\
         context:   {}\n\
         \n\
         The harness needs a reachable PostgreSQL and permission to create\n\
         databases on it. From the repository root:\n\
         \n\
           docker compose -f deploy/docker/docker-compose.yml up -d postgres\n\
           export DATABASE_URL=postgres://postgres:postgres@localhost:5432/kelir\n\
         \n\
         A natively installed PostgreSQL also listens on 5432; if sign-in fails\n\
         rather than the connection, publish the container on a free port and\n\
         point DATABASE_URL at that (README, 'Port conflicts').\n\
         ==========================================================================\n",
        redact(context)
    )
}

/// The EES v1.0.0 meta-schema, read from the specification itself.
///
/// **From the document, not from a copy**: EES says the fenced block under
/// *EES v1.0.0 Meta-Schema* is the normative artefact until it is extracted to
/// its own file, so a test validating envelopes against anything else would be
/// validating them against a second opinion. When the file exists, this reads
/// it instead.
///
/// Compiled with format assertions on, so `eventId`'s `uuid` and `occurredAt`'s
/// `date-time` are checked rather than annotated.
pub fn ees_validator() -> jsonschema::Validator {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/schema/Event Envelope Schema.md");
    let document = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));

    let after_heading = document
        .split("# EES v1.0.0 Meta-Schema")
        .nth(1)
        .expect("the EES carries its meta-schema heading");
    let block = after_heading
        .split("```json")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .expect("the meta-schema is a fenced json block");

    let schema: Value = serde_json::from_str(block).expect("the EES meta-schema parses");

    jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .expect("the EES meta-schema compiles")
}

// ---------------------------------------------------------------------------
// Deadlocks, counted by PostgreSQL (task_inbox.rs's guard, shared for #712)
// ---------------------------------------------------------------------------

/// The deadlocks PostgreSQL has counted in this test's database so far.
pub async fn deadlocks_so_far(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()")
        .fetch_one(&app.pool)
        .await
        .expect("read pg_stat_database")
}

/// The deadlocks PostgreSQL has counted in `app`'s database, **read once every
/// client backend on it has exited**. Closes the application's pool.
///
/// A backend counts a deadlock in its own pending statistics and flushes them
/// when it has been idle long enough, which can be ten seconds after the
/// abort. A backend that exits flushes them before it leaves
/// `pg_stat_activity`, so waiting for the database's backends to be gone makes
/// the read final rather than early.
///
/// **An idle backend the closed pool left behind is ended here** ([#637]),
/// because sqlx-core 0.8.6's `Pool::close()` can return with a connection
/// still in its idle queue ([#645], launchbadge/sqlx#3217). Dropping a
/// `PoolConnection` spawns `return_to_pool` (`src/pool/connection.rs`), which
/// checks `is_closed()` and then pings the connection before `release()` pushes
/// it onto `idle_conns` and returns its permit. `PoolInner::close`
/// (`src/pool/inner.rs`) drains `idle_conns`, then waits for each permit
/// count up to `max_connections`, and returns after the last wait without
/// draining again. A return whose `is_closed()` came before the close and
/// whose `release()` comes after the last drain is therefore left behind: the
/// pool reports itself closed and still counts the connection, and its backend
/// sits idle in `ClientRead` until the last `Pool` handle drops. In CI that was
/// one run in four. Nothing was going to hang it up, so waiting for it timed
/// out. It holds no lock and no transaction, and ending it flushes its
/// statistics as any exit does.
///
/// launchbadge/sqlx#3952 fixes `close()` in the 0.9 line, and no 0.8 release
/// has it. `tests/pool_close.rs` pins the leak: **when it goes red after a sqlx
/// upgrade, this ending of idle backends is to be removed**.
///
/// **A backend that is not idle is never ended**: one that is running a
/// statement, is inside a transaction or waits on a lock is work the closed
/// pool should not have, and a lock wait there is #619's own shape. The guard
/// waits for it and, at the deadline, fails naming it.
///
/// [#637]: https://github.com/sujanto-gaws/kelir/issues/637
/// [#645]: https://github.com/sujanto-gaws/kelir/issues/645
pub async fn deadlocks_once_settled(app: &TestApp) -> i64 {
    use std::time::Duration;
    use tokio::time::Instant;

    // Both pools: the router's backends are the serving pool's.
    app.serving_pool.close().await;
    app.pool.close().await;

    let server = std::env::var("DATABASE_URL")
        .or_else(|_| std::env::var("KELIR_DATABASE_URL"))
        .expect("the server's URL");
    let mut connection = sqlx::PgConnection::connect(&server)
        .await
        .expect("reach the server");

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        // Each backend that is left: whether it is idle, and one line that
        // says what it is doing, so a timeout names what it waited for.
        let left: Vec<(i32, bool, String)> = sqlx::query_as(
            "SELECT pid,
                    COALESCE(state = 'idle', false),
                    format(
                        'pid %s, %s, %s, waiting on %s/%s, started %s ago, in this state for %s: %s',
                        pid,
                        COALESCE(NULLIF(application_name, ''), 'no application name'),
                        COALESCE(state, 'no state'),
                        COALESCE(wait_event_type, '-'),
                        COALESCE(wait_event, '-'),
                        now() - backend_start,
                        now() - state_change,
                        left(query, 300))
             FROM pg_stat_activity
             WHERE datname = $1 AND backend_type = 'client backend'
             ORDER BY backend_start",
        )
        .bind(&app.database_name)
        .fetch_all(&mut connection)
        .await
        .expect("read pg_stat_activity");
        if left.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the test database's backends never exited; the pool is closed: {},              and it counts {} connections, {} of them idle:
{}",
            app.pool.is_closed(),
            app.pool.size(),
            app.pool.num_idle(),
            left.iter()
                .map(|(_, _, line)| line.as_str())
                .collect::<Vec<_>>()
                .join("
")
        );
        for (pid, _, _) in left.iter().filter(|(_, idle, _)| *idle) {
            // Guarded by the state again, so a backend that took up work
            // between the read and here is left to finish it.
            sqlx::query(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
                 WHERE pid = $1 AND datname = $2 AND state = 'idle'",
            )
            .bind(pid)
            .bind(&app.database_name)
            .execute(&mut connection)
            .await
            .expect("end an idle backend the closed pool left");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let deadlocks = sqlx::query_scalar("SELECT deadlocks FROM pg_stat_database WHERE datname = $1")
        .bind(&app.database_name)
        .fetch_one(&mut connection)
        .await
        .expect("read pg_stat_database");
    connection.close().await.expect("close the connection");
    deadlocks
}

// ---------------------------------------------------------------------------
// Lock waits, read from a live row (#865)
// ---------------------------------------------------------------------------

/// The pid and statement of a backend waiting on a lock `blocker` holds, or
/// `None` if none is seen yet. `None` means "not yet": a caller polls it under
/// its own deadline and fails when the deadline passes.
///
/// **Why the guards and the re-read.** A backend reads `state` and `query`
/// from a snapshot of `pg_stat_activity` it takes once per transaction, while
/// `wait_event_type` and `pg_blocking_pids(pid)` are read live. A backend that
/// ran `BEGIN` and now waits therefore shows as `BEGIN`, idle in its
/// transaction, beside a live wait on `blocker`; `state = 'active'` rejects
/// that row. A stale row of an earlier *active* statement still passes every
/// guard, and only the re-read rejects it: on a pool connection it is a new
/// transaction and so a new snapshot, and the answer stands only if it returns
/// the same statement. Call this on a pool, not inside an open transaction
/// (`lock_wait_snapshot.rs` does so only to show the stale snapshot), and poll
/// with a fresh pair of statements each time.
pub async fn lock_wait<'a, A>(db: A, blocker: i32) -> Option<(i32, String)>
where
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
{
    let mut connection = db.acquire().await.expect("take a connection");
    let (pid, query): (i32, String) = sqlx::query_as(
        "SELECT pid, query FROM pg_stat_activity
         WHERE datname = current_database() AND state = 'active'
           AND wait_event_type = 'Lock' AND $1 = ANY(pg_blocking_pids(pid))",
    )
    .bind(blocker)
    .fetch_optional(&mut *connection)
    .await
    .expect("read pg_stat_activity")?;
    let confirmed: Option<String> = sqlx::query_scalar(
        "SELECT query FROM pg_stat_activity
         WHERE pid = $2 AND state = 'active'
           AND wait_event_type = 'Lock' AND $1 = ANY(pg_blocking_pids(pid))",
    )
    .bind(blocker)
    .bind(pid)
    .fetch_optional(&mut *connection)
    .await
    .expect("re-read pg_stat_activity");
    (confirmed.as_deref() == Some(query.as_str())).then_some((pid, query))
}

/// Whether any backend is blocked by `blocker`, from `pg_blocking_pids` alone:
/// nothing about the row's `state` or `query` is asked, so a stale snapshot
/// cannot hide a wait. For a test that passes only when nothing waits.
pub async fn blocks_any<'a, A>(db: A, blocker: i32) -> bool
where
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
{
    let mut connection = db.acquire().await.expect("take a connection");
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                        WHERE datname = current_database()
                          AND $1 = ANY(pg_blocking_pids(pid)))",
    )
    .bind(blocker)
    .fetch_one(&mut *connection)
    .await
    .expect("read pg_blocking_pids")
}
