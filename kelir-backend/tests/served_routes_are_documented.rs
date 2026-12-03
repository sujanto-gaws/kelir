//! **The (method, path) pairs the router serves are the pairs the OpenAPI
//! document lists, both ways** (FR-API-004, [#963](https://github.com/sujanto-gaws/kelir/issues/963)).
//!
//! Two checks held this before, and neither compares pairs.
//! `router::tests::every_annotated_route_reaches_the_document` compares the
//! **paths** of every `.route(` literal with the annotations by `ends_with`, so
//! `.route("/{id}", …)` passes against any of sixteen paths ending that way.
//! `no_token_walk::every_served_method_is_in_the_document` compares **counts**,
//! so one extra method and one phantom operation cancel. And both read `.route(`
//! only: a `route_service`, a `nest_service` or a `fallback` served what it
//! liked unseen.
//!
//! This test names no route. It builds three sets and holds them equal.
//! - **The document's**: `(METHOD, template)` for every operation of
//!   `ApiDoc::openapi()`.
//! - **The probe's**: the router actually built, as [`TestApp`] builds it, asked
//!   each of the five methods at every documented template with its captures
//!   filled. An answer is **not served** when it is a 405, or a 404 with no
//!   body, which is what the router's own miss sends: `api_not_found` inside
//!   the nest and axum's default outside it. A handler's 404 for a missing row
//!   carries the error envelope, and reads as served. No token is sent, so a
//!   protected handler answers 401 and does nothing.
//! - **The source's**: production `src/` (cut at `#[cfg(test)]`, as
//!   `no_token_walk` cuts it) read from `create_router` down. Each `.route(` gives
//!   its methods at the path composed from every `.nest(` above it, through the
//!   router functions each nest calls. This is what finds a route the document
//!   does not know: the probe asks only at templates the document names.
//!
//! **Every method of the registration family is read**: any `.route…(`,
//! `.nest…(`, `.merge…(`, `.fallback…(` or `.method_not_allowed_fallback…(`.
//! - `route_service`, `nest_service`, `fallback`, `fallback_service` and
//!   `method_not_allowed_fallback` are excused only when the service is the
//!   nest's miss **in one of the exact forms `router.rs` registers it**
//!   (`api_not_found`, `api_not_found.into_service()`, or that wrapped in
//!   `SetResponseHeader::if_not_present(…, header::CACHE_CONTROL, NO_STORE)`).
//!   That is the nest's miss by another door, not an operation.
//! - `route_layer` registers nothing and is passed over.
//! - A family member the reading does not know by name fails.
//! - A `.merge(` is read through: its argument is a router expression and its
//!   registrations are judged like any other, except a bare local name bound by
//!   `let <name> = Router::new()` in the same function, whose `.route(` calls the
//!   function's own reading has already taken.
//! - In a `.nest(` or `.merge(` argument, every call that is not a method call
//!   and not `Router::new` must resolve to a router function, or it fails.
//!
//! Every registration call in production `src/` must be reached from
//! `create_router`, so a router the reading cannot follow fails rather than
//! vanishing.
//!
//! **One served pair is excused, by the constant and not by a path list**:
//! `GET` [`THE_DOCUMENT_ITSELF`], which serves the document and is not part of
//! the API it describes.
//!
//! # What it does not hold
//!
//! - The reading is textual. `//` comments are blanked, full-line or trailing
//!   (a `//` inside a one-line string literal stays). A `.route(` inside a
//!   string literal or a `/* */` comment reads as a registration, which fails
//!   loudly rather than hiding anything.
//! - A router function is found by its signature mentioning `Router`. A call to
//!   it is resolved by its path as written from the crate root
//!   (`identity::handlers::routes`, as `router.rs` writes it), with `crate::`,
//!   `crate::modules::`, `self::` and `super::` normalised, or relative to the
//!   calling module, or by its bare name in the same file. A router reached
//!   through a `use … as` alias is not followed: inside a `.nest(` or `.merge(`
//!   argument the unresolved call fails. Anywhere else, such as the base of a
//!   chain, its registrations fail as unreached **only if no other mount
//!   reaches them**: a router also mounted by its plain name elsewhere is
//!   served a second time, unseen.
//! - The miss is excused by the name `api_not_found` as text, not by which
//!   function it is, so a module's own function of that name would be excused.
//! - A `.layer(` is not a registration. A middleware that answers a path
//!   itself, at a template the document does not name, is not seen. In a
//!   `.nest(` or `.merge(` argument, an unresolved call inside a `.layer(`
//!   fails, so the first layer added on a nested router errs red.
//! - `any(` and `on(` read as methods named `ANY` and `ON`, which no document
//!   lists, so either fails as served but not documented.
//!
//! # Seen to fail under mutation
//!
//! Each mutation was made alone, this file run, and the mutation reverted
//! (`test-engineer`'s M-series for #963, 2026-12-03). The mutations and the
//! message each gave are in the row's PR.

mod common;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use regex::Regex;
use tower::ServiceExt;

use common::operations::{every_operation, METHODS, THE_DOCUMENT_ITSELF};
use common::TestApp;

/// A served or documented operation: `(METHOD, full template)`.
type Pair = (String, String);

/// **The registration family**: every method of `axum::Router` whose name
/// starts with one of these is read, and one the reading does not know by its
/// full name fails rather than being skipped.
const FAMILY: &str = r"route|nest|merge|fallback|method_not_allowed_fallback";

/// The registrations that serve a service rather than an operation, and are
/// excused only when the service is the nest's miss ([`THE_NEST_MISS`]). The
/// `*_service` ones take a path first.
const SERVICES: [&str; 5] = [
    "route_service",
    "nest_service",
    "fallback",
    "fallback_service",
    "method_not_allowed_fallback",
];

/// **The nest's miss, in exactly the forms `router.rs` registers it**, with
/// whitespace and trailing commas removed. Anything else, a comment that names
/// `api_not_found` included, is not excused.
const THE_NEST_MISS: [&str; 3] = [
    "api_not_found",
    "api_not_found.into_service()",
    "SetResponseHeader::if_not_present(api_not_found.into_service(),header::CACHE_CONTROL,NO_STORE)",
];

/// One production source file, cut at `#[cfg(test)]`, with `//` comments
/// blanked so offsets still mean the same character.
struct Source {
    file: PathBuf,
    /// The module path a caller qualifies a router function with:
    /// `identity::handlers` for `src/modules/identity/handlers.rs`.
    module: String,
    text: String,
}

/// A function whose signature names `Router`, and the span of its body.
struct RouterFn {
    source: usize,
    start: usize,
    end: usize,
}

/// What reading the routers found.
#[derive(Default)]
struct Reading {
    served: BTreeSet<Pair>,
    failures: Vec<String>,
    /// `(source, offset)` of every registration call the reading reached.
    reached: HashSet<(usize, usize)>,
}

fn production_sources() -> Vec<Source> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("src");
    let mut files = Vec::new();
    collect(&root, &mut files);
    files.sort();

    files
        .into_iter()
        .map(|file| {
            let text = std::fs::read_to_string(&file).expect("the source reads");
            let production = text.split("#[cfg(test)]").next().unwrap_or_default();
            let text = production
                .lines()
                .map(without_comment)
                .collect::<Vec<_>>()
                .join("\n");

            let relative = file.strip_prefix(&root).expect("under src");
            let module = relative
                .with_extension("")
                .components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .filter(|part| part != "modules" && part != "mod")
                .collect::<Vec<_>>()
                .join("::");

            let file = file
                .strip_prefix(manifest)
                .expect("under the crate")
                .to_owned();
            Source { file, module, text }
        })
        .collect()
}

/// `line` with its `//` comment blanked, full-line or trailing. A `//` after an
/// odd number of unescaped double quotes is inside a string (`"https://…"`) and
/// stays.
fn without_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut quotes = 0;
    for index in 0..bytes.len() {
        match bytes[index] {
            b'"' if index == 0 || bytes[index - 1] != b'\\' => quotes += 1,
            b'/' if quotes % 2 == 0 && bytes.get(index + 1) == Some(&b'/') => {
                return format!("{}{}", &line[..index], " ".repeat(line.len() - index));
            }
            _ => {}
        }
    }
    line.to_owned()
}

/// `expression` with its whitespace and trailing commas removed, so that a
/// service reads the same however `rustfmt` lays it out.
fn normalised(expression: &str) -> String {
    let compact: String = expression.split_whitespace().collect();
    compact.replace(",)", ")").trim_end_matches(',').to_owned()
}

fn collect(directory: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("the directory reads") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// Every router function, keyed by `module::name`.
fn router_functions(sources: &[Source]) -> BTreeMap<String, RouterFn> {
    let start =
        Regex::new(r"(?m)^(?:pub(?:\([^)]*\))? )?(?:async )?fn (\w+)").expect("a valid pattern");
    let mut functions = BTreeMap::new();

    for (index, source) in sources.iter().enumerate() {
        let starts: Vec<(usize, String)> = start
            .captures_iter(&source.text)
            .map(|found| (found.get(0).expect("a match").start(), found[1].to_owned()))
            .collect();

        for (position, (begin, name)) in starts.iter().enumerate() {
            let next = starts
                .get(position + 1)
                .map_or(source.text.len(), |(next, _)| *next);
            let body = &source.text[*begin..next];
            let Some(brace) = body.find('{') else {
                continue;
            };
            let signature = &body[..brace];
            // The body ends at its balancing brace, so the attributes of the
            // function after it are not read as part of it.
            let end = balanced_from(&source.text, begin + brace + 1, '{', '}').min(next);
            if signature.contains("Router") {
                functions.insert(
                    format!("{}::{name}", source.module),
                    RouterFn {
                        source: index,
                        start: *begin,
                        end,
                    },
                );
            }
        }
    }

    functions
}

/// The text from `open` (just past an opening parenthesis) to its balancing
/// parenthesis.
fn balanced(text: &str, open: usize) -> usize {
    balanced_from(text, open, '(', ')')
}

/// As [`balanced`], for any pair of delimiters.
fn balanced_from(text: &str, open: usize, opening: char, closing: char) -> usize {
    let mut depth = 1;
    for (offset, character) in text[open..].char_indices() {
        if character == opening {
            depth += 1;
        } else if character == closing {
            depth -= 1;
        }
        if depth == 0 {
            return open + offset;
        }
    }
    text.len()
}

fn first_quoted(text: &str) -> Option<&str> {
    let start = text.find('"')? + 1;
    let end = text[start..].find('"')? + start;
    Some(&text[start..end])
}

/// `prefix` and `path` as axum nests them: a nested `"/"` is the prefix itself.
fn join(prefix: &str, path: &str) -> String {
    match (prefix, path) {
        ("", path) => path.to_owned(),
        (prefix, "/") => prefix.to_owned(),
        (prefix, path) => format!("{prefix}{path}"),
    }
}

struct Reader<'a> {
    sources: &'a [Source],
    functions: &'a BTreeMap<String, RouterFn>,
    token: Regex,
    method: Regex,
    reading: Reading,
    /// The router functions being read, innermost last: a function's own
    /// signature reads as a call to itself.
    stack: Vec<String>,
    /// Whether the text being read is a `.nest(` or `.merge(` argument, where
    /// every call that is not a method call must resolve to a router function.
    strict: bool,
}

impl Reader<'_> {
    /// Read `source.text[start..end]`, a router expression or a router
    /// function's body, as served under `prefix`. `within` is the router
    /// function the text belongs to, for local names and bare calls.
    fn read(&mut self, source: usize, start: usize, end: usize, prefix: &str, within: &str) {
        let sources = self.sources;
        let text = &sources[source].text;
        let module = &sources[source].module;
        let mut cursor = start;

        while let Some(found) = self.token.captures(&text[cursor..end]) {
            let whole = found.get(0).expect("a match");
            let at = cursor + whole.start();
            let open = cursor + whole.end();

            if let Some(kind) = found.get(1) {
                let kind = kind.as_str().to_owned();
                let close = balanced(text, open).min(end);
                self.reading.reached.insert((source, at));
                let where_ = format!(
                    "{}, in {within} under {:?}",
                    sources[source].file.display(),
                    if prefix.is_empty() { "/" } else { prefix }
                );
                self.registration(&kind, source, open, close, prefix, within, &where_);
                cursor = close.max(open);
                continue;
            }

            let called = found.get(2).expect("a call").as_str();
            let is_method = at > 0 && text.as_bytes()[at - 1] == b'.';
            match self.resolve(module, called) {
                Some(key) if !is_method => {
                    if !self.stack.contains(&key) {
                        let function = &self.functions[&key];
                        let (inner_source, inner_start, inner_end) =
                            (function.source, function.start, function.end);
                        self.stack.push(key.clone());
                        // A function body is not an argument: its own calls
                        // are whatever the function needs.
                        let strict = std::mem::replace(&mut self.strict, false);
                        self.read(inner_source, inner_start, inner_end, prefix, &key);
                        self.strict = strict;
                        self.stack.pop();
                    }
                }
                None if self.strict && !is_method && !called.ends_with("Router::new") => {
                    self.reading.failures.push(format!(
                        "a call to `{called}` in a router argument that the reading cannot \
                         resolve to a router function ({}, in {within} under {:?})",
                        sources[source].file.display(),
                        if prefix.is_empty() { "/" } else { prefix }
                    ));
                }
                _ => {}
            }
            cursor = open;
        }
    }

    /// The router function `called` names from `module`, with `crate::`,
    /// `crate::modules::`, `self::` and `super::` taken as Rust takes them, and
    /// a path relative to `module` tried after an absolute one.
    fn resolve(&self, module: &str, called: &str) -> Option<String> {
        let mut base: Vec<&str> = module.split("::").collect();
        let path = if let Some(rest) = called.strip_prefix("crate::") {
            base.clear();
            rest.strip_prefix("modules::").unwrap_or(rest)
        } else if let Some(rest) = called.strip_prefix("self::") {
            rest
        } else if called.starts_with("super::") {
            let mut rest = called;
            while let Some(next) = rest.strip_prefix("super::") {
                rest = next;
                base.pop();
            }
            rest
        } else {
            // A qualified path as `router.rs` writes one, from the root, first.
            if called.contains("::") && self.functions.contains_key(called) {
                return Some(called.to_owned());
            }
            called
        };
        let key = if base.is_empty() {
            path.to_owned()
        } else {
            format!("{}::{path}", base.join("::"))
        };
        self.functions.contains_key(&key).then_some(key)
    }

    /// Read an argument of `.nest(` or `.merge(` strictly.
    fn read_argument(
        &mut self,
        source: usize,
        start: usize,
        end: usize,
        prefix: &str,
        within: &str,
    ) {
        let strict = std::mem::replace(&mut self.strict, true);
        self.read(source, start, end, prefix, within);
        self.strict = strict;
    }

    #[allow(clippy::too_many_arguments)]
    fn registration(
        &mut self,
        kind: &str,
        source: usize,
        open: usize,
        close: usize,
        prefix: &str,
        within: &str,
        where_: &str,
    ) {
        let text = &self.sources[source].text;
        let arguments = &text[open..close];

        match kind {
            "route" => {
                let Some(path) = first_quoted(arguments) else {
                    self.reading.failures.push(format!(
                        "a `.route(` whose path is not a literal ({where_})"
                    ));
                    return;
                };
                let path = join(prefix, path);
                let methods: Vec<String> = self
                    .method
                    .captures_iter(arguments)
                    .map(|found| found[1].to_uppercase())
                    .collect();
                if methods.is_empty() {
                    self.reading.failures.push(format!(
                        "a `.route(` at {path} with no method the reading knows ({where_})"
                    ));
                }
                for method in methods {
                    self.reading.served.insert((method, path.clone()));
                }
            }
            "nest" => {
                let Some(nested) = first_quoted(arguments) else {
                    self.reading.failures.push(format!(
                        "a `.nest(` whose prefix is not a literal ({where_})"
                    ));
                    return;
                };
                let nested = join(prefix, nested);
                let rest = open + arguments.find(',').map_or(arguments.len(), |at| at + 1);
                let before = self.reading.served.len();
                let failures = self.reading.failures.len();
                self.read_argument(source, rest, close, &nested, within);
                if self.reading.served.len() == before && self.reading.failures.len() == failures {
                    self.reading.failures.push(format!(
                        "a `.nest(` at {nested} whose router the reading cannot follow ({where_})"
                    ));
                }
            }
            "merge" => {
                let argument = arguments.trim();
                let is_ident = !argument.is_empty()
                    && argument
                        .chars()
                        .all(|character| character == '_' || character.is_alphanumeric());
                if is_ident {
                    let function = &self.functions[within];
                    let body = &text[function.start..function.end];
                    if body.contains(&format!("let {argument} = Router::new()")) {
                        // Its `.route(` calls are in this function's body, and
                        // the body is being read already.
                        return;
                    }
                }
                let before = self.reading.served.len();
                let failures = self.reading.failures.len();
                self.read_argument(source, open, close, prefix, within);
                if self.reading.served.len() == before && self.reading.failures.len() == failures {
                    self.reading.failures.push(format!(
                        "a `.merge({argument})` whose router the reading cannot follow ({where_})"
                    ));
                }
            }
            // A layer on the routes above it, which registers nothing.
            "route_layer" => {}
            service if SERVICES.contains(&service) => {
                let takes_path = service.ends_with("_service") && service != "fallback_service";
                let (at, expression) = if takes_path {
                    let comma = arguments.find(',').unwrap_or(arguments.len());
                    let at = first_quoted(&arguments[..comma]).map_or_else(
                        || "a path that is not a literal".to_owned(),
                        |path| join(prefix, path),
                    );
                    (at, &arguments[(comma + 1).min(arguments.len())..])
                } else {
                    let at = if prefix.is_empty() { "/" } else { prefix };
                    (at.to_owned(), arguments)
                };
                if !THE_NEST_MISS.contains(&normalised(expression).as_str()) {
                    self.reading.failures.push(format!(
                        "served but not documented (a `.{service}(` at {at}, which serves \
                         something other than the nest's miss `api_not_found`; {where_})"
                    ));
                }
            }
            unknown => {
                self.reading.failures.push(format!(
                    "a `.{unknown}(`, a router registration the reading does not know, so it \
                     cannot say what it serves ({where_})"
                ));
            }
        }
    }
}

/// The source's set: every pair served from `create_router` down.
fn read_the_routers() -> Reading {
    let sources = production_sources();
    let functions = router_functions(&sources);
    let registration = format!(r"(?:{FAMILY})\w*");

    let mut reader = Reader {
        sources: &sources,
        functions: &functions,
        token: Regex::new(&format!(r"\.({registration})\(|\b((?:\w+::)*\w+)\("))
            .expect("a pattern"),
        method: Regex::new(r"\b(get|post|put|patch|delete|any|on)\(").expect("a pattern"),
        reading: Reading::default(),
        stack: vec!["router::create_router".to_owned()],
        strict: false,
    };

    let entry = functions
        .get("router::create_router")
        .expect("src/router.rs has create_router");
    let (source, start, end) = (entry.source, entry.start, entry.end);
    reader.read(source, start, end, "", "router::create_router");

    let mut reading = reader.reading;

    // Every registration call in production `src/` is reached, so none can sit
    // in a router this reading did not follow.
    let anywhere = Regex::new(&format!(r"\.({registration})\(")).expect("a pattern");
    for (index, source) in sources.iter().enumerate() {
        for found in anywhere.find_iter(&source.text) {
            if !reading.reached.contains(&(index, found.start())) {
                let line = source.text[..found.start()].lines().count();
                reading.failures.push(format!(
                    "a `{}` at {}:{line} that the reading from `create_router` never reached",
                    found.as_str(),
                    source.file.display()
                ));
            }
        }
    }

    reading
}

/// Whether the router built answers `method` at `path` with something other
/// than its own miss, or `Err` with the status when the answer cannot say.
///
/// **Each probe comes from its own peer address.** The authentication rate
/// limiter is a `route_layer` over the metered `/auth` routes, so it stands in
/// front of their 405 as well as their handlers, and it keys on the peer: from
/// one address, the probes' own refused sign-ins would spend the budget and
/// every later method would read 429, served or not.
async fn served(
    app: &TestApp,
    peer: u32,
    method: axum::http::Method,
    path: &str,
) -> Result<bool, StatusCode> {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .expect("the request builds");
    let [_, b, c, d] = peer.to_be_bytes();
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([10, b, c, d], 40_963))));

    let response = app
        .router()
        .oneshot(request)
        .await
        .unwrap_or_else(|never| match never {});
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");

    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(status);
    }
    Ok(!(status == StatusCode::METHOD_NOT_ALLOWED
        || (status == StatusCode::NOT_FOUND && body.is_empty())))
}

#[tokio::test]
async fn the_served_method_and_path_pairs_are_the_documented_pairs() {
    let operations = every_operation();
    let documented: BTreeSet<Pair> = operations
        .iter()
        .map(|operation| (operation.method.to_string(), operation.template.clone()))
        .collect();
    assert!(
        documented.len() > 100,
        "the document has {} operations, so it is not ApiDoc",
        documented.len()
    );

    // One filled path per documented template.
    let filled: BTreeMap<&str, &str> = operations
        .iter()
        .map(|operation| (operation.template.as_str(), operation.path.as_str()))
        .collect();

    let app = TestApp::spawn().await;
    let mut probed = BTreeSet::new();
    let mut unreadable = Vec::new();
    let mut peer = 0;
    for (template, path) in &filled {
        for (_, method) in &METHODS {
            peer += 1;
            match served(&app, peer, method.clone(), path).await {
                Ok(true) => {
                    probed.insert((method.to_string(), (*template).to_owned()));
                }
                Ok(false) => {}
                Err(status) => unreadable.push(format!("{method} {template}: {status}")),
            }
        }
    }
    assert!(
        unreadable.is_empty(),
        "a probe was rate limited, so it cannot say whether the pair is served:\n{}",
        unreadable.join("\n")
    );

    let reading = read_the_routers();
    let mut registered = reading.served;
    assert!(
        registered.len() > 100,
        "the reading found {} served pairs, so it is not reading the routers: {:?}",
        registered.len(),
        reading.failures
    );
    registered.remove(&("GET".to_owned(), THE_DOCUMENT_ITSELF.to_owned()));

    let mut failures = reading.failures;
    for (method, path) in &documented {
        let pair = (method.clone(), path.clone());
        if !probed.contains(&pair) {
            failures.push(format!(
                "documented but not served ({method} {path}): the router answers its own miss"
            ));
        }
        if !registered.contains(&pair) {
            failures.push(format!(
                "documented but not served ({method} {path}): no `.route(` registers this template"
            ));
        }
    }
    for (method, path) in probed.union(&registered) {
        if !documented.contains(&(method.clone(), path.clone())) {
            failures.push(format!("served but not documented ({method} {path})"));
        }
    }

    assert!(
        failures.is_empty(),
        "the router and the OpenAPI document disagree, {} documented pairs:\n{}",
        documented.len(),
        failures.join("\n")
    );
}
