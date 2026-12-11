//! The release Caddyfile proxies every route the backend serves at its root
//! ([#883](https://github.com/sujanto-gaws/kelir/issues/883), FR-IDM-009).
//!
//! **Catches:** a `.route("…")` registered in `create_router` before
//! `.nest("/api/v1", …)` that no pattern on the Caddyfile's `@backend path`
//! line matches. Such a path falls into the single-page `handle`, which
//! answers it with `index.html` and a 200: `/deployment` did, so the login
//! form read `multiTenant` from a document and showed no tenant field.
//! A pattern that is neither a root route nor a `/…/*` directory holding one,
//! such as `/deployment*`, which would take paths the bundle serves.
//! **Does not catch:** the order of the `handle` blocks, which Caddy sorts
//! itself (a `handle` with no matcher goes last wherever it is written, and
//! `caddy adapt` gives the same JSON either way), or what the backend
//! answers. `deploy.sh`'s `check_deployment_route` reads `/deployment`
//! through a running Caddy.
//!
//! **The reading.** A pattern ending in `*` matches any path that starts with
//! what comes before it, as Caddy's `path` matcher reads a trailing `*`; any
//! other pattern matches its own path only, so `/version` does not take
//! `/version.json`. It fails closed: on a Caddyfile with no `@backend path`
//! line or more than one, on a `*` anywhere but at the end, and on a router
//! whose `create_router`, its nest or its root routes cannot be found.

use std::{fs, path::PathBuf};

fn read(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// The paths of the `.route("…")` calls between `pub fn create_router` and
/// its `.nest("/api/v1"`, comment lines skipped.
fn root_routes(router: &str) -> Vec<String> {
    let start = router
        .find("pub fn create_router")
        .expect("router.rs: no `pub fn create_router`");
    let body = &router[start..];
    let end = body
        .find(".nest(\"/api/v1\"")
        .expect("router.rs: create_router has no `.nest(\"/api/v1\"`");

    let routes: Vec<String> = body[..end]
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with("//"))
        .filter_map(|line| {
            let rest = line.strip_prefix(".route(\"")?;
            Some(rest[..rest.find('"')?].to_string())
        })
        .collect();
    assert!(
        !routes.is_empty(),
        "router.rs: no `.route(\"…\")` before the /api/v1 nest; the reading is wrong"
    );
    routes
}

/// The patterns on the Caddyfile's one `@backend path` line.
fn backend_patterns(caddyfile: &str) -> Vec<String> {
    let lines: Vec<&str> = caddyfile
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("@backend"))
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "Caddyfile: expected one `@backend` line, found {lines:?}"
    );
    let patterns: Vec<String> = lines[0]
        .strip_prefix("@backend path ")
        .unwrap_or_else(|| panic!("Caddyfile: `{}` is not `@backend path …`", lines[0]))
        .split_whitespace()
        .map(str::to_string)
        .collect();
    for pattern in &patterns {
        assert!(
            pattern.starts_with('/') && !pattern.trim_end_matches('*').contains('*'),
            "Caddyfile: `{pattern}` is a pattern this test cannot read"
        );
    }
    patterns
}

fn matches(pattern: &str, path: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => path.starts_with(prefix),
        None => path == pattern,
    }
}

/// The paths no pattern matches.
fn unproxied(routes: &[String], patterns: &[String]) -> Vec<String> {
    routes
        .iter()
        .filter(|route| !patterns.iter().any(|pattern| matches(pattern, route)))
        .cloned()
        .collect()
}

#[test]
fn every_root_route_reaches_the_backend_through_the_release_caddyfile() {
    let routes = root_routes(&read("src/router.rs"));
    let patterns = backend_patterns(&read("../deploy/staging/Caddyfile"));
    eprintln!("root routes {routes:?}; @backend {patterns:?}");

    let missing = unproxied(&routes, &patterns);
    assert!(
        missing.is_empty(),
        "deploy/staging/Caddyfile: `@backend path` matches none of {missing:?}, which the \
         backend serves at its root; the single-page app would answer each with index.html"
    );
}

/// **No pattern takes more than the backend's root routes** (#883, AC-883-1:
/// `/deployment` as an exact path). A pattern is a root route itself, or a
/// directory, `/…/*`, that holds one. So `/deployment*` and `/version*`,
/// which pass the test above, fail here: the second would take
/// `/version.json` from the bundle, which `deploy.sh` reads to tell which
/// image is serving. Added by `test-engineer`'s campaign, 2026-12-11, where
/// both survived.
#[test]
fn every_backend_pattern_is_a_root_route_or_a_directory_holding_one() {
    let routes = root_routes(&read("src/router.rs"));
    let patterns = backend_patterns(&read("../deploy/staging/Caddyfile"));

    let loose: Vec<&String> = patterns
        .iter()
        .filter(|pattern| match pattern.strip_suffix('*') {
            Some(prefix) => {
                !prefix.ends_with('/') || !routes.iter().any(|route| route.starts_with(prefix))
            }
            None => !routes.contains(pattern),
        })
        .collect();
    assert!(
        loose.is_empty(),
        "deploy/staging/Caddyfile: `@backend path` patterns {loose:?} are neither a root route \
         nor a `/…/*` directory holding one, so they take paths the single-page app serves"
    );

    let bundle = [
        "/",
        "/index.html",
        "/version.json",
        "/assets/index.js",
        "/login",
    ]
    .map(String::from);
    assert_eq!(
        unproxied(&bundle, &patterns),
        bundle,
        "deploy/staging/Caddyfile: `@backend path` takes a path the bundle serves"
    );
}

#[test]
fn a_trailing_star_is_a_prefix_and_anything_else_is_exact() {
    let patterns = ["/api/*", "/version"].map(String::from);
    let routes = [
        "/api/docs/openapi.json",
        "/version",
        "/version.json",
        "/versions",
    ];
    assert_eq!(
        unproxied(&routes.map(String::from), &patterns),
        ["/version.json", "/versions"]
    );
}

#[test]
#[should_panic(expected = "is a pattern this test cannot read")]
fn a_star_inside_a_pattern_fails_closed() {
    backend_patterns("@backend path /api/* /he*lth\n");
}

#[test]
#[should_panic(expected = "expected one `@backend` line")]
fn a_caddyfile_without_the_matcher_fails_closed() {
    backend_patterns("handle {\n}\n");
}

#[test]
#[should_panic(expected = "is not `@backend path …`")]
fn a_block_form_matcher_fails_closed() {
    backend_patterns("@backend {\n\tpath /api/*\n}\n");
}

#[test]
fn comment_lines_and_routes_after_the_nest_are_not_root_routes() {
    let router = "pub fn create_router() {\n  Router::new()\n    // .route(\"/commented\")\n    \
                  .route(\"/health\", get(h))\n    .nest(\"/api/v1\", v1())\n    \
                  .route(\"/after\", get(a))\n}\n";
    assert_eq!(root_routes(router), ["/health"]);
}
