//! A `dryRun` flag is honoured or refused, never ignored (FR-API-009, [#1196]).
//!
//! [`crate::extract::DryRun`] reads the flag on six definition writes, spelt
//! exactly. Verification record 30 (finding 5) read what stood one step over:
//! `?dryrun=true` on one of the six, or `?dryRun=true` on a publish or a
//! delete, was a query string the route never took, so it was ignored and the
//! write was real. A caller who asks only to check must not store.
//!
//! So, by the product owner's ruling of 2026-12-21, **every write under
//! `/api/v1` refuses a query key that reads as the flag** unless it is the
//! flag itself on a route that takes it. A read is left alone: it stores
//! nothing either way.
//!
//! **Before authentication and before routing**, since a layer runs first: a
//! write carrying a stray flag is a 422 whoever sent it and whatever the path,
//! one that matches no route included. It names the key and nothing else.
//!
//! [#1196]: https://github.com/sujanto-gaws/kelir/issues/1196

use axum::extract::{OriginalUri, Request};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::{AppError, ValidationDetail};

/// The flag, as [`crate::extract::DryRun`] reads it.
const FLAG: &str = "dryRun";

/// The two resources whose create, edit and new revision take the flag.
/// `tests::the_routes_that_take_the_flag_are_the_documents` holds this to the
/// OpenAPI document, so a seventh route cannot take the flag and be refused
/// here, nor one stop taking it and be let through.
const DEFINITIONS: [[&str; 2]; 2] = [["rad", "forms"], ["workflow", "definitions"]];

/// Whether a key is the flag to a person reading it: `dryrun`, `DryRun`,
/// `dry_run`, `dry-run`. The flag itself is one of them.
fn reads_as_the_flag(key: &str) -> bool {
    let mut letters = key.chars().filter(|c| !matches!(c, '_' | '-'));
    "dryrun".chars().all(|expected| {
        letters
            .next()
            .is_some_and(|c| c.to_ascii_lowercase() == expected)
    }) && letters.next().is_none()
}

/// Whether `method` on `path` is one of the six writes that take the flag.
/// `path` is the whole path, `/api/v1` included.
pub fn takes_the_flag(method: &Method, path: &str) -> bool {
    let segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    let ["api", "v1", module, resource, rest @ ..] = segments.as_slice() else {
        return false;
    };
    if !DEFINITIONS.contains(&[*module, *resource]) {
        return false;
    }

    match rest {
        [] => method == Method::POST,
        [id] => method == Method::PUT && !id.is_empty(),
        [id, "revisions"] => method == Method::POST && !id.is_empty(),
        _ => false,
    }
}

/// The stray key of a write, if it carries one.
fn stray_flag(method: &Method, path: &str, query: &str) -> Option<String> {
    if !matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return None;
    }
    let taken = takes_the_flag(method, path);

    form_urlencoded::parse(query.as_bytes())
        .map(|(key, _)| key)
        .find(|key| reads_as_the_flag(key) && !(taken && key == FLAG))
        .map(|key| key.into_owned())
}

/// The layer. See the module.
pub async fn refuse_a_stray_dry_run(request: Request, next: Next) -> Response {
    // Inside a nest the request's own URI has lost its prefix.
    let path = request
        .extensions()
        .get::<OriginalUri>()
        .map_or_else(|| request.uri().path(), |original| original.0.path());
    let query = request.uri().query().unwrap_or_default();

    let Some(key) = stray_flag(request.method(), path, query) else {
        return next.run(request).await;
    };

    let message = if key == FLAG {
        "This route does not take `dryRun`, so the write would be real. \
         Nothing was done"
            .to_owned()
    } else {
        format!(
            "`{key}` is not a parameter. The flag is spelt `dryRun`, and it is \
             read only on the writes that document it. Nothing was done"
        )
    };

    AppError::validation(vec![ValidationDetail::new(
        key,
        "allowed",
        "NOT_ALLOWED",
        message,
    )])
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::ApiDoc;
    use utoipa::OpenApi;

    #[test]
    fn a_key_that_reads_as_the_flag_is_found_and_no_other() {
        for key in [
            "dryRun", "dryrun", "DryRun", "DRYRUN", "dry_run", "dry-run", "Dry_Run", "_dryRun",
        ] {
            assert!(reads_as_the_flag(key), "{key}");
        }
        for key in [
            "", "dry", "dryRuns", "dryRun2", "xdryRun", "dry run", "dry.run", "page",
        ] {
            assert!(!reads_as_the_flag(key), "{key}");
        }
    }

    #[test]
    fn only_a_write_is_refused_and_only_for_a_stray_key() {
        let forms = "/api/v1/rad/forms";
        let stray = |method: Method, path: &str, query: &str| stray_flag(&method, path, query);

        // The flag where it is taken, whatever its value: the extractor judges that.
        assert_eq!(stray(Method::POST, forms, "dryRun=true"), None);
        assert_eq!(stray(Method::POST, forms, "dryRun=yes&dryRun=no"), None);
        assert_eq!(stray(Method::POST, forms, "other=1"), None);
        assert_eq!(stray(Method::POST, forms, ""), None);
        // A read stores nothing.
        assert_eq!(stray(Method::GET, forms, "dryrun=true"), None);

        // Misspelt on one of the six, the right one beside it included.
        for query in [
            "dryrun=true",
            "dry_run=true",
            "dryRun=true&DryRun=true",
            "a=1&dry%5Frun=",
        ] {
            assert!(stray(Method::POST, forms, query).is_some(), "{query}");
        }
        // Spelt right where it is not taken.
        for (method, path) in [
            (Method::POST, "/api/v1/rad/forms/1/publish"),
            (Method::DELETE, "/api/v1/workflow/definitions/1"),
            (Method::POST, "/api/v1/rad/lists"),
            (Method::PATCH, "/api/v1/rad/forms/1"),
            (Method::PUT, "/api/v1/rad/forms/"),
            (Method::POST, "/api/v1/nowhere"),
        ] {
            assert_eq!(
                stray(method.clone(), path, "dryRun=true").as_deref(),
                Some("dryRun"),
                "{method} {path}"
            );
        }
    }

    /// Every write the document lists, with its captures filled in: the flag
    /// is taken here exactly where the document gives the operation a `dryRun`
    /// query parameter.
    #[test]
    fn the_routes_that_take_the_flag_are_the_documents() {
        let document = serde_json::to_value(ApiDoc::openapi()).expect("serializes");
        let paths = document["paths"].as_object().expect("paths");
        let mut taking = 0;
        let mut writes = 0;

        for (template, item) in paths {
            let path: String = template
                .split('/')
                .map(|segment| {
                    if segment.starts_with('{') {
                        "7"
                    } else {
                        segment
                    }
                })
                .collect::<Vec<_>>()
                .join("/");
            for (name, method) in [
                ("post", Method::POST),
                ("put", Method::PUT),
                ("patch", Method::PATCH),
                ("delete", Method::DELETE),
            ] {
                let Some(operation) = item.get(name) else {
                    continue;
                };
                writes += 1;
                let documented = operation["parameters"]
                    .as_array()
                    .is_some_and(|all| all.iter().any(|p| p["in"] == "query" && p["name"] == FLAG));
                taking += usize::from(documented);
                assert_eq!(
                    takes_the_flag(&method, &path),
                    documented,
                    "{name} {template}"
                );
            }
        }

        assert_eq!(taking, 6, "the six definition writes");
        assert!(writes > 60, "the document was read: {writes} writes");
    }
}
