//! `Deprecation` and `Sunset` on a deprecated operation's answers
//! (API Stability Policy §3.2, [#1205]).
//!
//! The policy announces a deprecation in `CHANGELOG.md` and by the OpenAPI
//! document's `deprecated` flag. A client that reads neither was told nothing
//! at run time. From here on every answer the API's routes give for a
//! deprecated operation, a refusal included, and a `HEAD` as its `GET`,
//! carries:
//!
//! - **`Deprecation: @<seconds>`** (RFC 9745): midnight UTC of the tag date
//!   of the release that announced it, as a structured-field date;
//! - **`Sunset: <HTTP-date>`** (RFC 8594), once the date its window ends is
//!   known: midnight UTC of the first day it may stop working.
//!
//! # One place states the dates
//!
//! [`DEPRECATED`]. `tests::the_table_is_the_documents_deprecated_operations`
//! holds its `(method, path)` pairs equal to the operations the OpenAPI
//! document marks `deprecated`, both ways, so the flag and the header cannot
//! disagree; the changelog entry quotes the same two dates. **The table is
//! empty**: nothing under `/api/v1` is deprecated.
//!
//! # What this does not do
//!
//! - **A deprecated field or parameter gets no header.** The header speaks of
//!   the resource, and an operation that merely carries a deprecated field is
//!   not itself going away. The document's flag and the changelog say it.
//! - **A browser script on another origin cannot read them**: the CORS layer
//!   exposes no response header. Kelir's own frontend ships with the backend
//!   and never meets a deprecated operation it still calls.
//! - **Two answers are not the operation's and carry neither**: a CORS
//!   preflight, which the CORS layer answers at the root, and the 503 a
//!   request cut off at the shutdown deadline gets, from outside the router.
//!   Nor does the 405 of another method on the path, or a 404.
//! - **It does not check the window.** That a `sunset` is at least six months
//!   and two minor releases after `since` (policy §3.1) is for review; the
//!   test asks only that it is later.
//!
//! # Adding the first entry
//!
//! Three things in one change: the entry here; the handler's `#[deprecated]`,
//! which utoipa turns into the document's flag; and `#[allow(deprecated)]`
//! where the router registers that handler, since CI denies warnings and the
//! registration is a use. **That a table path is the route's own template**,
//! parameter names included, rests on `tests/served_routes_are_documented.rs`,
//! which needs a database, and on the document test here.
//!
//! [#1205]: https://github.com/sujanto-gaws/kelir/issues/1205

use axum::extract::{MatchedPath, Request};
use axum::http::{HeaderName, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::Response;
use chrono::NaiveDate;

/// One deprecated operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deprecated {
    /// The operation's method, as the OpenAPI document spells it in upper
    /// case: `"GET"`.
    pub method: &'static str,
    /// Its path as the document has it, `/api/v1` and `{captures}` included.
    pub path: &'static str,
    /// The tag date of the release that announced it, `YYYY-MM-DD`.
    pub since: &'static str,
    /// The first day it may stop working, `YYYY-MM-DD`, once that is known.
    pub sunset: Option<&'static str>,
}

/// Every deprecated operation under `/api/v1`. See the module.
pub const DEPRECATED: &[Deprecated] = &[];

/// RFC 9745's header. Not in `http`'s constants.
pub const DEPRECATION: HeaderName = HeaderName::from_static("deprecation");
/// RFC 8594's header.
pub const SUNSET: HeaderName = HeaderName::from_static("sunset");

/// Midnight UTC of a `YYYY-MM-DD` date.
fn midnight(date: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .map(|at| at.and_utc())
}

/// The two header values of an entry: `Deprecation`, and `Sunset` when it has
/// one. `None` for a date that does not parse, which
/// `tests::every_entry_states_dates_that_parse_in_order` refuses.
pub fn headers_of(entry: &Deprecated) -> Option<(HeaderValue, Option<HeaderValue>)> {
    let since = midnight(entry.since)?;
    let deprecation = HeaderValue::from_str(&format!("@{}", since.timestamp())).ok()?;

    let sunset = match entry.sunset {
        None => None,
        Some(day) => {
            let at = midnight(day)?;
            // IMF-fixdate, the one HTTP-date form a sender may write.
            let text = at.format("%a, %d %b %Y %H:%M:%S GMT").to_string();
            Some(HeaderValue::from_str(&text).ok()?)
        }
    };

    Some((deprecation, sunset))
}

/// The entry of `table` for an operation, by its method and matched route.
///
/// **`HEAD` is read as `GET`**: axum serves it from the `GET` route, the
/// document lists no `HEAD` of its own, and RFC 9110 §9.3.2 has a `HEAD`
/// answer carry the header fields its `GET` would.
pub fn entry_for<'a>(
    table: &'a [Deprecated],
    method: &Method,
    route: &str,
) -> Option<&'a Deprecated> {
    let method = if method == Method::HEAD {
        Method::GET.as_str()
    } else {
        method.as_str()
    };

    table
        .iter()
        .find(|entry| entry.method == method && entry.path == route)
}

/// The layer over a table. The router mounts it over [`DEPRECATED`]
/// (`router::without_caching`); a test passes its own.
pub async fn announce(table: &'static [Deprecated], request: Request, next: Next) -> Response {
    // The route's template, `/api/v1/rad/forms/{id}`, which is how the table
    // and the document name an operation. Absent where no route matched.
    let headers = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|route| entry_for(table, request.method(), route.as_str()))
        .and_then(headers_of);

    let mut response = next.run(request).await;

    if let Some((deprecation, sunset)) = headers {
        response.headers_mut().insert(DEPRECATION, deprecation);
        if let Some(sunset) = sunset {
            response.headers_mut().insert(SUNSET, sunset);
        }
    }

    response
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use axum::body::Body;
    use axum::http::StatusCode;
    use axum::routing::get;
    use axum::Router;
    use tower::ServiceExt;
    use utoipa::OpenApi;

    use super::*;
    use crate::router::ApiDoc;

    const PLANTED: &[Deprecated] = &[
        Deprecated {
            method: "GET",
            path: "/api/v1/old/{id}",
            since: "2027-03-01",
            sunset: Some("2027-09-01"),
        },
        Deprecated {
            method: "GET",
            path: "/api/v1/undated",
            since: "2027-03-01",
            sunset: None,
        },
    ];

    async fn planted(request: Request, next: Next) -> Response {
        announce(PLANTED, request, next).await
    }

    /// A nest under `/api/v1` with the layer on the nest, as the router has it.
    fn app() -> Router {
        // `/old` is a nest inside the nest, as each module's router is: the
        // route the layer is told of is still the whole template.
        //
        // The paths are named, not written in the call:
        // `router::tests::every_annotated_route_reaches_the_document` reads
        // every route written with a literal in `src/` as one the API serves.
        // Handlers too: the scan reads the first literal in the call.
        let (by_id, refused, undated, new) = ("/{id}", "/{id}/refused", "/undated", "/new");
        let served = || async { StatusCode::OK };
        let forbidden = || async { StatusCode::FORBIDDEN };
        let old = Router::new()
            .route(by_id, get(served).post(served))
            .route(refused, get(forbidden));
        let api = Router::new()
            .nest("/old", old)
            .route(undated, get(served))
            .route(new, get(served))
            .layer(axum::middleware::from_fn(planted));

        Router::new().nest("/api/v1", api)
    }

    async fn answer(method: Method, uri: &str) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("a request");

        app().oneshot(request).await.expect("an answer")
    }

    fn header<'a>(response: &'a Response, name: &HeaderName) -> Option<&'a str> {
        response
            .headers()
            .get(name)
            .map(|value| value.to_str().expect("ASCII"))
    }

    #[tokio::test]
    async fn a_deprecated_operation_says_so_on_every_answer_and_no_other_does() {
        // 2027-03-01T00:00:00Z and 2027-09-01, a Wednesday.
        let old = answer(Method::GET, "/api/v1/old/7").await;
        assert_eq!(old.status(), StatusCode::OK);
        assert_eq!(header(&old, &DEPRECATION), Some("@1803859200"));
        assert_eq!(header(&old, &SUNSET), Some("Wed, 01 Sep 2027 00:00:00 GMT"));

        // Whatever stands in the capture, and with a query.
        let other = answer(Method::GET, "/api/v1/old/another?x=1").await;
        assert_eq!(header(&other, &DEPRECATION), Some("@1803859200"));

        // No sunset known yet: the one header.
        let undated = answer(Method::GET, "/api/v1/undated").await;
        assert_eq!(header(&undated, &DEPRECATION), Some("@1803859200"));
        assert_eq!(header(&undated, &SUNSET), None);

        // Another method on the path, a longer path, a path beside it, and a
        // path that matches nothing: none is the operation.
        for (method, uri) in [
            (Method::POST, "/api/v1/old/7"),
            (Method::GET, "/api/v1/old/7/refused"),
            (Method::GET, "/api/v1/new"),
            (Method::GET, "/api/v1/nowhere"),
            (Method::DELETE, "/api/v1/old/7"),
        ] {
            let response = answer(method.clone(), uri).await;
            assert_eq!(header(&response, &DEPRECATION), None, "{method} {uri}");
            assert_eq!(header(&response, &SUNSET), None, "{method} {uri}");
        }
    }

    #[test]
    fn the_dates_are_written_as_the_two_rfcs_write_them() {
        let (deprecation, sunset) = headers_of(&PLANTED[0]).expect("dates that parse");
        assert_eq!(deprecation, "@1803859200");
        assert_eq!(sunset.expect("a sunset"), "Wed, 01 Sep 2027 00:00:00 GMT");

        // The epoch's own day, and a date that is none.
        let epoch = Deprecated {
            since: "1970-01-01",
            ..PLANTED[1]
        };
        assert_eq!(headers_of(&epoch).expect("parses").0, "@0");
        for bad in ["2027-02-30", "2027-3-1x", "01/03/2027", ""] {
            assert!(
                headers_of(&Deprecated {
                    since: bad,
                    ..PLANTED[1]
                })
                .is_none(),
                "{bad}"
            );
            let entry = Deprecated {
                sunset: Some(bad),
                ..PLANTED[1]
            };
            assert!(headers_of(&entry).is_none(), "{bad}");
        }
    }

    /// The table's operations are the document's deprecated ones, both ways,
    /// so no flag stands without its header and no header without its flag.
    #[test]
    fn the_table_is_the_documents_deprecated_operations() {
        let document = serde_json::to_value(ApiDoc::openapi()).expect("serializes");
        let mut flagged = BTreeSet::new();
        let mut operations = 0;

        for (path, item) in document["paths"].as_object().expect("paths") {
            for (method, operation) in item.as_object().expect("a path item") {
                if !operation.is_object() || operation.get("responses").is_none() {
                    continue;
                }
                operations += 1;
                if operation["deprecated"] == true {
                    flagged.insert((method.to_ascii_uppercase(), path.clone()));
                }
            }
        }

        let table: BTreeSet<_> = DEPRECATED
            .iter()
            .map(|entry| (entry.method.to_owned(), entry.path.to_owned()))
            .collect();

        assert_eq!(table, flagged);
        assert_eq!(
            table.len(),
            DEPRECATED.len(),
            "an operation is listed twice"
        );
        assert!(operations > 150, "the document was read: {operations}");
    }

    #[test]
    fn every_entry_states_dates_that_parse_in_order() {
        for entry in DEPRECATED.iter().chain(PLANTED) {
            assert!(headers_of(entry).is_some(), "{entry:?}");
            assert!(entry.path.starts_with("/api/v1/"), "{entry:?}");
            assert_eq!(entry.method, entry.method.to_ascii_uppercase(), "{entry:?}");
            if let Some(sunset) = entry.sunset {
                assert!(midnight(sunset) > midnight(entry.since), "{entry:?}");
            }
        }
    }
}
