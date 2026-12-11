//! Form and list definition storage, through the API (#156).
//!
//! What is asserted here rather than in the domain's unit tests is everything
//! that needs a database and a request: that a refusal is a refusal *at the
//! endpoint*, that a published revision cannot be edited through any route, and
//! that an update's audit record says what changed rather than what was asked
//! for.

mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::{fixtures, TestApp};
use kelir_backend::modules::rad::repository::form as form_repo;
use serde_json::{json, Value};
use uuid::Uuid;

fn definition(form_id: &str) -> Value {
    json!({
        "formId": form_id,
        "version": "2.0.1",
        "title": "Purchase requisition",
        "components": [{
            "id": "quantity",
            "role": "data",
            "type": "number",
            "key": "quantity",
            "label": "Quantity",
            "validation": { "type": "number" }
        }]
    })
}

/// The registry §6.1 invoice, which uses every operator worth exercising.
fn definition_with_invoice_total(form_id: &str) -> Value {
    json!({
        "formId": form_id,
        "version": "2.0.1",
        "components": [{
            "id": "total",
            "role": "data",
            "type": "number",
            "key": "total",
            "label": "Total",
            "validation": { "type": "number" },
            "calculate": {
                "sum": [{"map": [
                    {"var": "items"},
                    {"*": [{"var": "unit_price"}, {"var": "quantity"}]}
                ]}]
            }
        }]
    })
}

async fn create_form(app: &TestApp, token: &str, key: &str, definition: Value) -> Value {
    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(token),
            Some(json!({
                "formKey": key,
                "title": "Purchase requisition",
                "definition": definition,
            })),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "creating {key} failed: {}",
        response.body
    );

    response.body["data"].clone()
}

fn id_of(form: &Value) -> Uuid {
    form["id"]
        .as_str()
        .expect("the response carries an id")
        .parse()
        .expect("the id is a uuid")
}

#[tokio::test]
async fn a_form_is_created_read_back_and_listed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-basic", definition("pr-basic")).await;

    assert_eq!(created["revision"], 1, "a create is revision 1");
    assert_eq!(created["status"], "DRAFT", "a create is a draft");
    assert_eq!(
        created["jfssVersion"], "2.0.1",
        "the spec version is read out of the document, not assumed"
    );

    let id = id_of(&created);
    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(
        read.body["data"]["definition"],
        definition("pr-basic"),
        "the document comes back as it went in"
    );

    let listed = app
        .send(Method::GET, "/api/v1/rad/forms", Some(&token), None)
        .await;

    assert_eq!(listed.status, StatusCode::OK);
    assert!(
        listed.body["data"][0]["definition"].is_null(),
        "a page of forms must not carry the documents; a page of twenty would be \
         twenty JFSS trees to render a table of titles"
    );
}

/// **[#797] through the route: a form key or title.** A key or a title of
/// U+200B alone is `REQUIRED` at its path, on create and on update; a title
/// with a visible character keeps an invisible
/// edge, as `str::trim` leaves it, and reads back so.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_form_key_or_title_that_shows_nothing_is_required() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let forms = "/api/v1/rad/forms";
    let body = |key: &str, title: &str| json!({ "formKey": key, "title": title, "definition": definition("pr-zw") });

    app.post(forms, Some(&token), body("\u{200B}", "Requisition"))
        .await
        .assert_refused_at("formKey", "REQUIRED");
    app.post(forms, Some(&token), body("pr-zw", "\u{FEFF}"))
        .await
        .assert_refused_at("title", "REQUIRED");

    let created = app
        .post(forms, Some(&token), body("pr-zw", " \u{200B}Requisition "))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let uri = format!("{forms}/{}", id_of(&created.body["data"]));

    app.put(&uri, Some(&token), json!({ "title": "\u{200B}" }))
        .await
        .assert_refused_at("title", "REQUIRED");

    let read = app.get(&uri, Some(&token)).await;
    assert_eq!(read.body["data"]["title"], "\u{200B}Requisition");
}

#[tokio::test]
async fn a_definition_that_is_not_jfss_is_refused_rather_than_stored() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "not-jfss",
                "title": "Not JFSS",
                "definition": { "components": "this is not an array" },
            })),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    assert_eq!(response.body["error"]["code"], "VALIDATION_ERROR");

    // And nothing was stored. A refusal that writes first is not a refusal.
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM rad_forms WHERE form_key = 'not-jfss'")
            .fetch_one(&app.pool)
            .await
            .expect("count is queryable");

    assert_eq!(stored, 0);
}

/// The registry's "not in this registry, therefore FORBIDDEN" rule, at the
/// endpoint.
///
/// `datetime` is a real operator in the adopted engine and appears in no
/// registry, so it would evaluate identically on both sides — which is the
/// point. Parity is not governance, and without this check the engine's whole
/// proprietary surface is reachable from a stored schema.
#[tokio::test]
async fn an_operator_the_engine_supports_and_no_registry_approves_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("unregistered");
    document["components"][0]["calculate"] = json!({"datetime": ["2026-08-25"]});

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "unregistered",
                "title": "Unregistered",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);

    let codes: Vec<&str> = response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .map(|detail| detail["code"].as_str().unwrap_or_default())
        .collect();

    assert!(
        codes.contains(&"OPERATOR_NOT_REGISTERED"),
        "the refusal must name the reason, not merely fail; got {codes:?}"
    );
}

/// A `sum` that would evaluate to `0` without meaning to is refused at save
/// ([#201](https://github.com/sujanto-gaws/kelir/issues/201), **D-22**).
///
/// The evaluation is not wrong and both engines agree on it, which is what
/// makes this invisible at runtime: JFSS S8.1's re-evaluation catches a client
/// that disagrees with the server, and here they agree on `0`.
#[tokio::test]
async fn a_sum_that_would_silently_be_zero_is_refused_rather_than_stored() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("silent-zero");
    // `+` takes a list of operands; `sum` takes one argument and sums the array
    // it evaluates to. Writing one where the other was meant is the mistake.
    document["components"][0]["calculate"] =
        json!({"sum": [{"var": "quantity"}, {"var": "unit_price"}]});

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "silent-zero",
                "title": "Silent zero",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        response.body
    );

    let codes: Vec<&str> = response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .map(|detail| detail["code"].as_str().unwrap_or_default())
        .collect();

    assert!(
        codes.contains(&"SUM_TAKES_ONE_ARRAY"),
        "the refusal must name the reason, not merely fail; got {codes:?}"
    );

    // And nothing was stored: a refused definition is not a draft.
    let listed = app.get("/api/v1/rad/forms", Some(&token)).await;
    assert!(
        !listed.body["data"].to_string().contains("silent-zero"),
        "the definition must not be stored: {}",
        listed.body
    );
}

/// The shorthand evaluates correctly on both engines, so it is not refused.
#[tokio::test]
async fn the_sum_shorthand_is_accepted_because_it_works() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("sum-shorthand");
    document["components"][0]["calculate"] = json!({"sum": {"var": "line_totals"}});

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "sum-shorthand",
                "title": "Sum shorthand",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "refusing this would refuse definitions that evaluate correctly; {}",
        response.body
    );
}

#[tokio::test]
async fn the_registry_invoice_calculation_is_accepted() {
    // The other half of the check above: an approved operator set, including
    // the custom `sum`, goes in unmolested.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(
        &app,
        &token,
        "pr-invoice",
        definition_with_invoice_total("pr-invoice"),
    )
    .await;

    assert_eq!(created["status"], "DRAFT");
}

/// **AC1, at the endpoint.** A rule name no registry declares is refused where
/// the definition is *written*, and the refusal names the rule ([#338]).
///
/// It was already refused — S8.1.1 has never let an unknown rule pass — but at
/// submit, against the person filling the form in, who cannot fix a definition.
/// By then the form had been published and used.
///
/// [#338]: https://github.com/sujanto-gaws/kelir/issues/338
#[tokio::test]
async fn a_rule_name_no_registry_declares_is_refused_at_save() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("unregistered-rule");
    document["components"][0]["rules"] = json!([{
        "rule": "looksNice", "scope": "both", "message": "This does not look nice."
    }]);

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "unregistered-rule",
                "title": "Unregistered rule",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);

    let detail = response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .find(|detail| detail["code"] == "RULE_NOT_REGISTERED")
        .cloned()
        .unwrap_or_else(|| panic!("body {}", response.body));

    assert!(
        detail["message"]
            .as_str()
            .is_some_and(|message| message.contains("looksNice")),
        "the refusal must name the rule; got {detail}"
    );
}

/// **[#413] at the seam that reported a `201`.**
///
/// The issue's own table: `caf\b` matches `café` in the browser and not here;
/// `[[:digit:]]` is syntax ECMA-262 does not have, and `\p{Nd}` is syntax it reads
/// only under the `u` flag. All three were
/// stored, so the divergence reached a deployment rather than an author.
///
/// **Each refused pattern sits beside the portable spelling its message names**
/// ([coding standard] §2.9's second subject), so a blanket refusal of anything
/// containing a backslash would fail this rather than pass it.
///
/// **Seen red, 2026-09-13**: `divergent_construct` returning `None` for every
/// arm but `Class` restores the `201` for all three and reddens this.
///
/// [#413]: https://github.com/sujanto-gaws/kelir/issues/413
/// [coding standard]: ../../docs/standards/01.%20Coding%20Standard.md
#[tokio::test]
async fn the_three_constructs_that_decided_one_input_two_ways_are_refused_at_save() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // (pattern, expected code, the portable spelling that must still store)
    let cases = [
        (
            r"caf\b",
            "PATTERN_CONSTRUCT_NOT_PORTABLE",
            "(^|[^A-Za-z0-9_])caf",
        ),
        ("^[[:digit:]]+$", "PATTERN_CLASS_NOT_PINNED", "^[0-9]+$"),
        (r"^\p{Nd}+$", "PATTERN_CLASS_NOT_PINNED", "^[0-9]+$"),
    ];

    for (index, (pattern, code, portable)) in cases.iter().enumerate() {
        let key = format!("divergent-{index}");
        let mut document = definition(&key);
        document["components"][0]["rules"] = json!([{
            "rule": "regex", "scope": "both",
            "params": {"pattern": pattern},
            "message": "No.",
        }]);

        let response = app
            .send(
                Method::POST,
                "/api/v1/rad/forms",
                Some(&token),
                Some(json!({
                    "formKey": key,
                    "title": "Divergent pattern",
                    "definition": document,
                })),
            )
            .await;

        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "`{pattern}` must not be stored; body {}",
            response.body
        );
        assert!(
            response.body["error"]["details"]
                .as_array()
                .expect("details")
                .iter()
                .any(|detail| detail["code"] == *code),
            "`{pattern}` must be refused as {code}; body {}",
            response.body
        );

        // The second subject: the spelling the message names is still stored.
        let portable_key = format!("portable-{index}");
        let mut portable_document = definition(&portable_key);
        portable_document["components"][0]["rules"] = json!([{
            "rule": "regex", "scope": "both",
            "params": {"pattern": portable},
            "message": "No.",
        }]);

        let stored = app
            .send(
                Method::POST,
                "/api/v1/rad/forms",
                Some(&token),
                Some(json!({
                    "formKey": portable_key,
                    "title": "Portable pattern",
                    "definition": portable_document,
                })),
            )
            .await;

        assert_eq!(
            stored.status,
            StatusCode::CREATED,
            "`{portable}` is what the refusal tells an author to write, so it must store; body {}",
            stored.body
        );
    }
}

/// **[#466] at the endpoint that sent the false reasons.**
///
/// Record 16 finding 3 posted five patterns to this route on 2026-09-16 and
/// read a message that was false for each: `^\D+$`, `^\W+$`, `^\S$`, `caf\B`,
/// and `^\p{Nd}+$` under `params.flags` `u`. **This sends the same five** and
/// checks each detail for a phrase only its own reason carries, beside the
/// remedy that reason names, which must store ([coding standard] §2.9's
/// second subject). Since [#944] the fifth is refused for its `flags`, and
/// `^\p{Nd}+$` without them keeps its class reason (`engine.rs`).
///
/// [#466]: https://github.com/sujanto-gaws/kelir/issues/466
/// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
/// [coding standard]: ../../docs/standards/01.%20Coding%20Standard.md
#[tokio::test]
async fn a_negated_construct_and_a_flagged_property_are_refused_with_true_reasons() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // (pattern, flags, code, a phrase only its own reason carries, the remedy)
    let cases = [
        (
            r"^\D+$",
            "",
            "PATTERN_CLASS_NOT_PINNED",
            "passes `^\\D+$` in the browser and fails here",
            "^[^0-9]+$",
        ),
        (
            r"^\W+$",
            "",
            "PATTERN_CLASS_NOT_PINNED",
            "`[^A-Za-z0-9_]`",
            "^[^A-Za-z0-9_]+$",
        ),
        (
            r"^\S$",
            "",
            "PATTERN_CLASS_NOT_PINNED",
            "should not treat as space",
            r"^[^ \t\r\n]$",
        ),
        (
            r"caf\B",
            "",
            "PATTERN_CONSTRUCT_NOT_PORTABLE",
            "`caf\\B` does not match `café` in the browser",
            "caf[A-Za-z0-9_]",
        ),
        // #944 criterion 10: `u` is no longer `flags` that store, so the
        // refusal is the flags' own and the pattern is not judged under them.
        (
            r"^\p{Nd}+$",
            "u",
            "RULE_PARAM_INVALID",
            "use only the letters i, m and s, each once",
            "^[0-9]+$",
        ),
    ];

    for (index, (pattern, flags, code, phrase, remedy)) in cases.iter().enumerate() {
        let key = format!("negated-{index}");
        let mut document = definition(&key);
        document["components"][0]["rules"] = json!([{
            "rule": "regex", "scope": "both",
            "params": {"pattern": pattern, "flags": flags},
            "message": "No.",
        }]);

        let response = app
            .send(
                Method::POST,
                "/api/v1/rad/forms",
                Some(&token),
                Some(json!({"formKey": key, "title": "Negated pattern", "definition": document})),
            )
            .await;

        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "`{pattern}` must not be stored; body {}",
            response.body
        );
        let detail = response.body["error"]["details"]
            .as_array()
            .expect("details")
            .iter()
            .find(|detail| detail["code"] == *code)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "`{pattern}` must be refused as {code}; body {}",
                    response.body
                )
            });
        assert!(
            detail["message"]
                .as_str()
                .is_some_and(|message| message.contains(phrase)),
            "`{pattern}`'s reason must be its own, containing {phrase:?}; got {detail}"
        );

        // The second subject: the remedy the reason names still stores.
        let remedy_key = format!("negated-remedy-{index}");
        let mut remedy_document = definition(&remedy_key);
        remedy_document["components"][0]["rules"] = json!([{
            "rule": "regex", "scope": "both",
            "params": {"pattern": remedy},
            "message": "No.",
        }]);

        let stored = app
            .send(
                Method::POST,
                "/api/v1/rad/forms",
                Some(&token),
                Some(json!({"formKey": remedy_key, "title": "Remedy", "definition": remedy_document})),
            )
            .await;

        assert_eq!(
            stored.status,
            StatusCode::CREATED,
            "`{remedy}` is what `{pattern}`'s refusal tells an author to write, so it must store; body {}",
            stored.body
        );
    }
}

/// **[#391] AC1 and AC3, at the endpoint.** A pattern this backend cannot
/// compile is refused where the definition is written.
///
/// **The defect this ends is a field nobody can fill.** Stored, the rule
/// rejected every value — `matches_pattern` maps a compile error to `false` —
/// with no error naming the pattern, because a rule that could not be applied
/// has not been satisfied. That is right at submit and wrong at save, which is
/// the reasoning [SDD] §8.2.3 gives for checking a definition when it is
/// written.
///
/// **A second subject, because one component cannot tell *refused because
/// uncompilable* from *refused at all***: the ordinary pattern beside it must
/// not be named in the refusal.
///
/// [#391]: https://github.com/sujanto-gaws/kelir/issues/391
/// [SDD]: ../../docs/design/01.%20System%20Design%20Document.md
#[tokio::test]
async fn a_pattern_this_backend_cannot_compile_is_refused_at_save() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("uncompilable-pattern");
    document["components"][0]["rules"] = json!([{
        "rule": "regex", "scope": "both",
        "params": {"pattern": "(?=.*[A-Z])[A-Za-z]{8,}"},
        "message": "Needs a capital.",
    }]);

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "uncompilable-pattern",
                "title": "Uncompilable pattern",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);

    let detail = response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .find(|detail| detail["code"] == "PATTERN_NOT_COMPILABLE")
        .cloned()
        .unwrap_or_else(|| panic!("body {}", response.body));

    assert!(
        detail["message"]
            .as_str()
            .is_some_and(|message| message.contains("look-around")),
        "the refusal must carry the compiler's own reason; got {detail}"
    );

    // The second subject: the same definition with a pattern this crate builds
    // is stored, so the refusal is the pattern rather than the shape of the
    // request.
    let mut ordinary = definition("compilable-pattern");
    ordinary["components"][0]["rules"] = json!([{
        "rule": "regex", "scope": "both",
        "params": {"pattern": "^[A-Z]{2}-[0-9]{4}$"},
        "message": "Two letters, a dash, four digits.",
    }]);

    let accepted = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "compilable-pattern",
                "title": "Compilable pattern",
                "definition": ordinary,
            })),
        )
        .await;

    assert_eq!(
        accepted.status,
        StatusCode::CREATED,
        "a pattern this backend compiles must still be storable: {}",
        accepted.body
    );
}

/// **AC3, at the endpoint.** Two fields that calculate from each other are a
/// definition JFSS S12.2 calls invalid, and it is refused where it is written.
#[tokio::test]
async fn a_cyclic_definition_is_refused_at_save_and_names_both_fields() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("cyclic");
    document["components"] = json!([
        {"id": "a", "role": "data", "type": "number", "key": "a", "label": "A",
         "validation": {"type": "number"}, "calculate": {"+": [{"var": "b"}, 1]}},
        {"id": "b", "role": "data", "type": "number", "key": "b", "label": "B",
         "validation": {"type": "number"}, "calculate": {"+": [{"var": "a"}, 1]}}
    ]);

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "cyclic",
                "title": "Cyclic",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);

    let detail = response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .find(|detail| detail["code"] == "CALCULATION_CYCLE")
        .cloned()
        .unwrap_or_else(|| panic!("body {}", response.body));
    let message = detail["message"].as_str().unwrap_or_default();

    assert!(message.contains("`a`"), "{message}");
    assert!(message.contains("`b`"), "{message}");
}

/// **#789 AC15, at the endpoint.** `reduce`'s initial value is read in the outer
/// scope, so a loop through one is a loop, and it is refused where it is written.
#[tokio::test]
async fn a_loop_through_a_reduces_initial_value_is_refused_at_save() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("cyclic-initial");
    document["components"] = json!([
        {"id": "a", "role": "data", "type": "number", "key": "a", "label": "A",
         "validation": {"type": "number"},
         "calculate": {"reduce": [
             {"var": "rows"},
             {"+": [{"var": "current"}, {"var": "accumulator"}]},
             {"var": "b"}
         ]}},
        {"id": "b", "role": "data", "type": "number", "key": "b", "label": "B",
         "validation": {"type": "number"}, "calculate": {"+": [{"var": "a"}, 1]}}
    ]);

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "cyclic-initial",
                "title": "Cyclic",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    assert!(
        response.body["error"]["details"]
            .as_array()
            .expect("details")
            .iter()
            .any(|detail| detail["code"] == "CALCULATION_CYCLE"),
        "body {}",
        response.body
    );
}

fn number_field(key: &str) -> Value {
    json!({
        "id": key, "role": "data", "type": "number", "key": key, "label": key,
        "validation": {"type": "number"}
    })
}

fn calculated_field(key: &str, calculate: Value) -> Value {
    let mut field = number_field(key);
    field["calculate"] = calculate;
    field
}

fn shown_field(key: &str, logic: Value) -> Value {
    let mut field = number_field(key);
    field["conditional"] = json!({"action": "show", "logic": logic});
    field
}

fn definition_of(form_id: &str, components: Value) -> Value {
    let mut document = definition(form_id);
    document["components"] = components;
    document
}

async fn publish(app: &TestApp, token: &str, id: Uuid) -> common::TestResponse {
    app.send(
        Method::POST,
        &format!("/api/v1/rad/forms/{id}/publish"),
        Some(token),
        None,
    )
    .await
}

/// **#822's *refused*:** a 422 carrying these `(path, code)`s in this order and
/// nothing else, the form still a draft, and no published audit row.
async fn assert_refused(
    app: &TestApp,
    token: &str,
    id: Uuid,
    response: &common::TestResponse,
    expected: &[(&str, &str)],
) {
    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    assert_eq!(response.body["error"]["code"], "VALIDATION_ERROR");

    let details: Vec<(&str, &str)> = response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .map(|detail| {
            (
                detail["path"].as_str().unwrap_or_default(),
                detail["code"].as_str().unwrap_or_default(),
            )
        })
        .collect();

    assert_eq!(details, expected, "body {}", response.body);

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(token),
            None,
        )
        .await;

    assert_eq!(read.body["data"]["status"], "DRAFT", "body {}", read.body);
    assert!(read.body["data"]["publishedAt"].is_null(), "{}", read.body);

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE object_id = $1 AND event_type = 'RadForm.Published'",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the audit trail is countable");

    assert_eq!(audited, 0, "a refused publish leaves no published record");
}

const COMPUTED: &str = "EXPRESSION_PATH_COMPUTED";

/// **#822 AC1**, #789 AC16 turned round. The draft saves, created and updated,
/// because a draft may hold this until it goes live, and the publish refuses.
#[tokio::test]
async fn a_form_with_a_computed_var_saves_and_is_refused_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let components = json!([calculated_field(
        "a",
        json!({"+": [{"var": {"var": "which"}}, 1]})
    )]);
    let created = create_form(
        &app,
        &token,
        "computed-var",
        definition_of("computed-var", components.clone()),
    )
    .await;
    let id = id_of(&created);

    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({
                "title": "Still a draft",
                "definition": definition_of("computed-var", components),
            })),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "body {}", updated.body);

    let refused = publish(&app, &token, id).await;

    assert_refused(
        &app,
        &token,
        id,
        &refused,
        &[("definition.components.0.calculate", COMPUTED)],
    )
    .await;

    let detail = &refused.body["error"]["details"][0];

    assert_eq!(detail["rule"], "expressionPath");
    assert!(
        detail["message"]
            .as_str()
            .is_some_and(|message| !message.contains("which")),
        "the path is what nobody knows: {detail}"
    );
}

/// **#822 AC2, AC3, AC4 and AC6, at the endpoint.** One detail per expression at
/// its own path, in the document's order, whatever is around it: a sound field
/// is not told, two shapes in one expression are told once, and a row is told
/// where its grid is declared.
#[tokio::test]
async fn a_publish_refuses_each_expression_once_at_its_own_path_in_declaration_order() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let jump = json!({"var": [[1], "a"]});
    let computed = json!({"var": {"var": "which"}});
    let mut both = calculated_field("b", json!({"+": [jump, computed]}));
    both["conditional"] = json!({"action": "hide", "logic": {"missing": {"var": "names"}}});

    let components = json!([
        number_field("a"),
        both,
        {"id": "panel", "role": "layout", "type": "fieldset",
         "conditional": {"action": "show", "logic": computed}, "components": [
            number_field("in_panel"),
            calculated_field("c", json!({"var": ["a", {"var": {"var": "b"}}]}))
        ]},
        {"id": "cols", "role": "layout", "type": "columns", "columns": [
            {"components": [
                shown_field("d", json!({"some": [{"var": "rows"}, {"var": [[1], "a"]}]}))
            ]}
        ]},
        {"id": "rows", "role": "data", "type": "datagrid", "key": "rows", "label": "Rows",
         "validation": {"type": "array"}, "components": [
             number_field("qty"),
             calculated_field("e", json!({"reduce": [{"var": "qty"}, {"var": "current"}, computed]})),
             {"id": "row-note", "role": "display", "type": "paragraph", "content": "Note",
              "conditional": {"action": "hide", "logic": computed}}
         ]},
        shown_field("f", json!({"missing_some": [1, {"var": "names"}]}))
    ]);

    let created = create_form(
        &app,
        &token,
        "computed-everywhere",
        definition_of("computed-everywhere", components),
    )
    .await;
    let id = id_of(&created);
    let refused = publish(&app, &token, id).await;

    assert_refused(
        &app,
        &token,
        id,
        &refused,
        &[
            ("definition.components.1.calculate", COMPUTED),
            ("definition.components.1.conditional.logic", COMPUTED),
            ("definition.components.2.conditional.logic", COMPUTED),
            ("definition.components.2.components.1.calculate", COMPUTED),
            (
                "definition.components.3.columns.0.components.0.conditional.logic",
                COMPUTED,
            ),
            ("definition.components.4.components.1.calculate", COMPUTED),
            (
                "definition.components.4.components.2.conditional.logic",
                COMPUTED,
            ),
            ("definition.components.5.conditional.logic", COMPUTED),
        ],
    )
    .await;
}

/// **#822 AC5.** R-18's accepted shapes stay accepted. `""` is left out of
/// `calculate`, where it reads the field it fills and is `CALCULATION_CYCLE`,
/// and so are the operands that read the whole record, which a `calculate` is
/// refused for (#936): those run through a `conditional` only.
#[tokio::test]
async fn a_publish_accepts_every_var_whose_path_can_be_named() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let operands = [
        json!(0),
        json!(null),
        json!([]),
        json!(""),
        json!([1, "a"]),
        json!(["a", 0]),
        json!([null, "a"]),
        json!([true, "a"]),
        json!([false, "a"]),
        json!(["a", {"var": "b"}]),
    ];

    for (index, operand) in operands.into_iter().enumerate() {
        let key = format!("named-path-{index}");
        let read = json!({"var": operand});
        let mut components = vec![
            number_field("a"),
            number_field("b"),
            shown_field("shown", json!({"!!": [read]})),
        ];

        if operand != json!("") && !whole_record_operands().contains(&operand) {
            components.push(calculated_field("t", read));
        }

        let created = create_form(&app, &token, &key, definition_of(&key, json!(components))).await;
        let published = publish(&app, &token, id_of(&created)).await;

        assert_eq!(
            published.status,
            StatusCode::OK,
            "{operand}: {}",
            published.body
        );
        assert_eq!(published.body["data"]["status"], "PUBLISHED");
    }
}

/// **#822 AC6** and **#936 AC-48-7.** A definition that is not valid is told
/// that and only that: the computed shape and the whole-record read wait until
/// there is nothing worse to fix.
#[tokio::test]
async fn a_fault_the_validator_finds_is_the_only_one_a_publish_returns() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let computed = calculated_field("computed", json!({"var": {"var": "which"}}));
    let mut unregistered = number_field("a");
    unregistered["rules"] = json!([{
        "rule": "noSuchRule", "scope": "both", "params": {}, "message": "m"
    }]);

    for (key, fault, path, code) in [
        (
            "with-a-cycle",
            json!([
                calculated_field("a", json!({"var": "b"})),
                calculated_field("b", json!({"var": "a"})),
            ]),
            "definition.components.0",
            "CALCULATION_CYCLE",
        ),
        (
            "with-a-bad-rule",
            json!([unregistered]),
            "definition.components.0.rules.0",
            "RULE_NOT_REGISTERED",
        ),
    ] {
        let created = create_form(&app, &token, key, definition(key)).await;
        let id = id_of(&created);
        let mut components = fault.as_array().expect("a list").clone();

        components.push(computed.clone());
        components.push(calculated_field("whole", json!({"var": null})));
        store_behind_the_api(&app, id, &definition_of(key, json!(components))).await;

        let refused = publish(&app, &token, id).await;

        assert_refused(&app, &token, id, &refused, &[(path, code)]).await;
    }
}

// -- A `calculate` reading the whole record (#936, D-137 B) ----------------

/// The `var` operands that name no path, so read the whole record. `[null, X]`
/// answers `null` and stays accepted (the probe in `engine.rs`).
fn whole_record_operands() -> [Value; 3] {
    [json!(null), json!([]), json!([null])]
}

/// **#936 AC-48-1 and AC-48-8.** Each operand saves in a draft, created and
/// updated, and its `calculate` is refused at publish at its own path.
#[tokio::test]
async fn a_calculate_reading_the_whole_record_saves_and_is_refused_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, operand) in whole_record_operands().into_iter().enumerate() {
        let key = format!("whole-record-{index}");
        let components = json!([
            number_field("a"),
            calculated_field("t", json!({"+": [{"var": operand}, 7]}))
        ]);
        let created =
            create_form(&app, &token, &key, definition_of(&key, components.clone())).await;
        let id = id_of(&created);
        let updated = app
            .send(
                Method::PUT,
                &format!("/api/v1/rad/forms/{id}"),
                Some(&token),
                Some(json!({
                    "title": "Still a draft",
                    "definition": definition_of(&key, components),
                })),
            )
            .await;

        assert_eq!(
            updated.status,
            StatusCode::OK,
            "{operand}: {}",
            updated.body
        );

        let refused = publish(&app, &token, id).await;

        assert_refused(
            &app,
            &token,
            id,
            &refused,
            &[("definition.components.1.calculate", COMPUTED)],
        )
        .await;
        assert_eq!(
            refused.body["error"]["details"][0]["rule"],
            "expressionPath"
        );
    }
}

/// **#936 AC-48-6.** The same reads in a `conditional`, on a data field and on
/// a layout, are no cycle, and the form publishes.
#[tokio::test]
async fn a_conditional_reading_the_whole_record_still_publishes() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, operand) in whole_record_operands().into_iter().enumerate() {
        let key = format!("whole-record-shown-{index}");
        let logic = json!({"!!": [{"var": operand}]});
        let components = json!([
            number_field("a"),
            shown_field("shown", logic.clone()),
            {"id": "panel", "role": "layout", "type": "fieldset",
             "conditional": {"action": "show", "logic": logic},
             "components": [number_field("in_panel")]}
        ]);
        let created = create_form(&app, &token, &key, definition_of(&key, components)).await;
        let published = publish(&app, &token, id_of(&created)).await;

        assert_eq!(
            published.status,
            StatusCode::OK,
            "{operand}: {}",
            published.body
        );
        assert_eq!(published.body["data"]["status"], "PUBLISHED");
    }
}

/// **#936 AC-48-9.** A form that went live with a whole-record `calculate` is
/// not re-checked: it reads, and a submission evaluates the read. Its next
/// revision is refused at publish. Published behind the API, because the API
/// no longer publishes it.
#[tokio::test]
async fn a_form_live_with_a_whole_record_read_keeps_working_and_its_clone_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let components = json!([
        number_field("a"),
        calculated_field("t", json!({"+": [{"var": null}, 7]}))
    ]);
    let created = create_form(
        &app,
        &token,
        "whole-record-live",
        definition_of("whole-record-live", components),
    )
    .await;
    let id = id_of(&created);

    assert_eq!(
        form_repo::publish(&app.pool, fixtures::SYSTEM_TENANT_ID, id, None)
            .await
            .expect("the draft is published behind the API"),
        1
    );

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["data"]["status"], "PUBLISHED");

    let submitted = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/submissions"),
            Some(&token),
            Some(json!({"payload": {"a": 2}})),
        )
        .await;

    assert_eq!(submitted.status, StatusCode::CREATED, "{}", submitted.body);
    assert_eq!(
        submitted.body["data"]["payload"]["t"],
        json!(7.0),
        "{}",
        submitted.body
    );

    let clone = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/revisions"),
            Some(&token),
            Some(json!({})),
        )
        .await;

    assert_eq!(clone.status, StatusCode::CREATED, "{}", clone.body);

    let clone_id = id_of(&clone.body["data"]);
    let refused = publish(&app, &token, clone_id).await;

    assert_refused(
        &app,
        &token,
        clone_id,
        &refused,
        &[("definition.components.1.calculate", COMPUTED)],
    )
    .await;
}

// -- A display reading the whole record as an empty path (#941, D-147 A) ----

/// A display whose `calculate` reads `{"var": operand}`.
fn display_reading(operand: Value) -> Value {
    json!({"id": "note", "role": "display", "type": "paragraph", "content": "Total",
           "calculate": {"var": operand}})
}

/// **#941 AC-49-1 and AC-49-5.** `""` and `[""]` on a display save in a
/// draft, created and updated, and are refused at publish at their own path,
/// as `null` is.
#[tokio::test]
async fn a_display_reading_an_empty_path_saves_and_is_refused_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, operand) in [json!(""), json!([""])].into_iter().enumerate() {
        let key = format!("display-empty-{index}");
        let components = json!([number_field("a"), display_reading(operand.clone())]);
        let created =
            create_form(&app, &token, &key, definition_of(&key, components.clone())).await;
        let id = id_of(&created);
        let updated = app
            .send(
                Method::PUT,
                &format!("/api/v1/rad/forms/{id}"),
                Some(&token),
                Some(json!({
                    "title": "Still a draft",
                    "definition": definition_of(&key, components),
                })),
            )
            .await;

        assert_eq!(
            updated.status,
            StatusCode::OK,
            "{operand}: {}",
            updated.body
        );

        let refused = publish(&app, &token, id).await;

        assert_refused(
            &app,
            &token,
            id,
            &refused,
            &[("definition.components.1.calculate", COMPUTED)],
        )
        .await;
        assert_eq!(
            refused.body["error"]["details"][0]["rule"],
            "expressionPath"
        );
    }
}

/// **#941 AC-49-6.** A data field's `""`, planted in a draft behind the API, is
/// refused at publish as the cycle it is and nothing else: the publish's own
/// check runs over a valid definition only, so it is not told twice.
#[tokio::test]
async fn a_data_field_reading_an_empty_path_is_one_cycle_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let key = "data-empty-path";
    let clean = definition_of(key, json!([number_field("a")]));
    let id = id_of(&create_form(&app, &token, key, clean).await);
    let planted = definition_of(
        key,
        json!([
            number_field("a"),
            calculated_field("t", json!({"+": [{"var": ""}, 1]}))
        ]),
    );

    assert_eq!(
        form_repo::update_draft(
            &app.pool,
            fixtures::SYSTEM_TENANT_ID,
            id,
            &form_repo::FormFields {
                title: None,
                definition_json: Some(&planted),
                entity_id: None,
            },
            None,
        )
        .await
        .expect("the draft is rewritten behind the API"),
        1
    );

    let refused = publish(&app, &token, id).await;

    assert_refused(
        &app,
        &token,
        id,
        &refused,
        &[("definition.components.1", "CALCULATION_CYCLE")],
    )
    .await;
}

/// **#941 AC-49-5.** A form that went live with a display reading `""` is not
/// re-checked: it reads and takes a submission. Its next revision is refused
/// at publish.
#[tokio::test]
async fn a_form_live_with_a_display_reading_an_empty_path_keeps_working() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let key = "display-empty-live";
    let components = json!([number_field("a"), display_reading(json!(""))]);
    let id = id_of(&create_form(&app, &token, key, definition_of(key, components)).await);

    assert_eq!(
        form_repo::publish(&app.pool, fixtures::SYSTEM_TENANT_ID, id, None)
            .await
            .expect("the draft is published behind the API"),
        1
    );

    let submitted = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/submissions"),
            Some(&token),
            Some(json!({"payload": {"a": 2}})),
        )
        .await;

    assert_eq!(submitted.status, StatusCode::CREATED, "{}", submitted.body);

    let clone = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/revisions"),
            Some(&token),
            Some(json!({})),
        )
        .await;

    assert_eq!(clone.status, StatusCode::CREATED, "{}", clone.body);

    let clone_id = id_of(&clone.body["data"]);
    let refused = publish(&app, &token, clone_id).await;

    assert_refused(
        &app,
        &token,
        clone_id,
        &refused,
        &[("definition.components.1.calculate", COMPUTED)],
    )
    .await;
}

// -- Every role's operators against the registries (#948, D-149 A) ----------

const UNREGISTERED: &str = "OPERATOR_NOT_REGISTERED";

/// A display whose `calculate` is `calculate`.
fn display_calculating(calculate: Value) -> Value {
    json!({"id": "note", "role": "display", "type": "paragraph", "content": "Note",
           "calculate": calculate})
}

/// A component of `role`, not `data`, shown while `logic` holds. A layout
/// holds `b`.
fn non_data_shown_when(role: &str, logic: Value) -> Value {
    let mut component = match role {
        "display" => json!({"id": "note", "role": "display", "type": "paragraph",
                            "content": "Note"}),
        "layout" => json!({"id": "panel", "role": "layout", "type": "fieldset",
                           "components": [number_field("b")]}),
        _ => json!({"id": "go", "role": "action", "type": "button", "label": "Go",
                    "action": "submit"}),
    };
    component["conditional"] = json!({"action": "show", "logic": logic});
    component
}

/// The `(path, code)` of each detail of a refusal.
fn details_of(response: &common::TestResponse) -> Vec<(String, String)> {
    response.body["error"]["details"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .map(|detail| {
            (
                detail["path"].as_str().unwrap_or_default().to_owned(),
                detail["code"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

/// `components` written into a draft and published, both behind the API, which
/// since #948 refuses some of them at save: a form that went live before.
async fn live_behind_the_api(app: &TestApp, token: &str, key: &str, components: Value) -> Uuid {
    let clean = definition_of(key, json!([number_field("a")]));
    let id = id_of(&create_form(app, token, key, clean).await);

    store_behind_the_api(app, id, &definition_of(key, components)).await;
    assert_eq!(
        form_repo::publish(&app.pool, fixtures::SYSTEM_TENANT_ID, id, None)
            .await
            .expect("the draft is published behind the API"),
        1
    );

    id
}

async fn submit(app: &TestApp, token: &str, id: Uuid, payload: Value) -> common::TestResponse {
    app.send(
        Method::POST,
        &format!("/api/v1/rad/forms/{id}/submissions"),
        Some(token),
        Some(json!({ "payload": payload })),
    )
    .await
}

/// **#948 AC-50-1, the probe**, measured on `4e88d7f`. On a live form, a
/// layout's and a display's `conditional` holding `datetime` is evaluated at a
/// submit: this build of the engine knows no `datetime`, so it produces no
/// value and the submission is refused at the component. A display's
/// `calculate` holding the same is not evaluated: the form submits.
#[tokio::test]
async fn a_live_non_data_conditional_is_evaluated_at_submit_and_a_display_calculate_is_not() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let datetime = json!({"datetime": ["2026-08-25"]});

    for (role, at) in [("layout", "panel"), ("display", "note")] {
        let key = format!("probe-{role}");
        let components = json!([
            number_field("a"),
            non_data_shown_when(role, datetime.clone())
        ]);
        let id = live_behind_the_api(&app, &token, &key, components).await;
        let refused = submit(&app, &token, id, json!({"a": 1, "b": 5})).await;

        assert_eq!(
            details_of(&refused),
            [(at.to_owned(), "EVALUATION_FAILED".to_owned())],
            "{role}: {}",
            refused.body
        );
    }

    let components = json!([number_field("a"), display_calculating(datetime)]);
    let id = live_behind_the_api(&app, &token, "probe-calculate", components).await;
    let submitted = submit(&app, &token, id, json!({"a": 1})).await;

    assert_eq!(submitted.status, StatusCode::CREATED, "{}", submitted.body);
}

/// **#948 AC-50-2 and AC-50-3.** At save, a display's `calculate` meets the
/// Calculation Rule Registry, and a display's, a layout's and an action's
/// `conditional` the floor, each at its own path; the floor's operators pass.
///
/// **Seen red** on `4e88d7f`: every refusal here stored with a `201`.
#[tokio::test]
async fn a_non_data_operator_no_registry_approves_is_refused_at_save() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let datetime = json!({"datetime": ["2026-08-25"]});
    let mut cases = vec![
        (display_calculating(json!({"Var": ""})), "calculate"),
        (display_calculating(datetime.clone()), "calculate"),
    ];

    for role in ["display", "layout", "action"] {
        cases.push((
            non_data_shown_when(role, datetime.clone()),
            "conditional.logic",
        ));
    }

    for (index, (component, property)) in cases.into_iter().enumerate() {
        let key = format!("non-data-{index}");
        let document = definition_of(&key, json!([number_field("a"), component]));
        let response = post_form(&app, &token, &key, document).await;

        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{key}: {}",
            response.body
        );
        assert_eq!(
            details_of(&response),
            [(
                format!("definition.components.1.{property}"),
                UNREGISTERED.to_owned()
            )],
            "{key}: {}",
            response.body
        );
    }

    let floor = json!({"and": [{">": [{"var": "a"}, 1]}, {"in": ["x", ["x", "y"]]}]});

    for role in ["display", "layout", "action"] {
        let key = format!("floor-{role}");
        let document = definition_of(
            &key,
            json!([number_field("a"), non_data_shown_when(role, floor.clone())]),
        );
        let response = post_form(&app, &token, &key, document).await;

        assert_eq!(
            response.status,
            StatusCode::CREATED,
            "{role}: {}",
            response.body
        );
    }
}

/// **#948 AC-50-5.** A draft stored with the shape before the check is
/// refused at publish, stays a draft and writes no audit row.
///
/// **Seen red** on `4e88d7f`: the draft published.
#[tokio::test]
async fn a_draft_stored_with_a_non_data_operator_is_refused_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let key = "non-data-draft";
    let datetime = json!({"datetime": ["2026-08-25"]});
    let id = id_of(
        &create_form(
            &app,
            &token,
            key,
            definition_of(key, json!([number_field("a")])),
        )
        .await,
    );
    let planted = definition_of(
        key,
        json!([
            number_field("a"),
            display_calculating(datetime.clone()),
            non_data_shown_when("layout", datetime)
        ]),
    );

    store_behind_the_api(&app, id, &planted).await;

    let refused = publish(&app, &token, id).await;

    assert_refused(
        &app,
        &token,
        id,
        &refused,
        &[
            ("definition.components.1.calculate", UNREGISTERED),
            ("definition.components.2.conditional.logic", UNREGISTERED),
        ],
    )
    .await;
}

/// **#948 AC-50-6.** A form live with the shape is not re-checked: it
/// submits, its display's `calculate` unread, and its layout's `conditional`,
/// `cat` in it, is still evaluated and hides `b`. Its next revision's save is
/// refused at both.
///
/// **Seen red** on `4e88d7f`: the revision stored with a `201`.
#[tokio::test]
async fn a_form_live_with_a_non_data_operator_keeps_working_and_its_next_save_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let key = "non-data-live";
    let components = json!([
        number_field("a"),
        non_data_shown_when("layout", json!({"==": [{"cat": ["a", "b"]}, "x"]})),
        display_calculating(json!({"datetime": ["2026-08-25"]}))
    ]);
    let id = live_behind_the_api(&app, &token, key, components.clone()).await;
    let submitted = submit(&app, &token, id, json!({"a": 1, "b": 5})).await;

    assert_eq!(submitted.status, StatusCode::CREATED, "{}", submitted.body);
    assert!(
        submitted.body["data"]["payload"].get("b").is_none(),
        "{}",
        submitted.body
    );

    let revised = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/revisions"),
            Some(&token),
            Some(json!({"definition": definition_of(key, components)})),
        )
        .await;

    assert_eq!(
        details_of(&revised),
        [
            ("definition.components.1.conditional.logic", UNREGISTERED),
            ("definition.components.2.calculate", UNREGISTERED),
        ]
        .map(|(path, code)| (path.to_owned(), code.to_owned())),
        "{}",
        revised.body
    );
}

/// **#822 AC4, past the shapes it names.** The server never runs an `enable` or
/// `disable`, and a browser does; a `generated` field is computed once; an
/// action has a `conditional`; and `type` is an open vocabulary, so a row
/// template is whatever a `data` component's `components` holds. Each is read
/// at its own path, and each was unread by every test before this one.
#[tokio::test]
async fn a_publish_reads_an_action_a_disabled_field_a_generated_one_and_an_odd_type() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let computed = json!({"var": {"var": "which"}});
    let mut generated = calculated_field("generated", computed.clone());
    generated["calculateMode"] = json!("generated");

    let mut disabled = number_field("disabled");
    disabled["conditional"] = json!({"action": "disable", "logic": computed});

    let components = json!([
        {"id": "go", "role": "action", "type": "button", "label": "Go", "action": "submit",
         "conditional": {"action": "enable", "logic": computed}},
        generated,
        disabled,
        {"id": "odd", "role": "data", "type": "repeater", "key": "odd", "label": "Odd",
         "validation": {"type": "array"},
         "components": [calculated_field("in_a_row", computed)]}
    ]);

    let created = create_form(
        &app,
        &token,
        "computed-unnamed",
        definition_of("computed-unnamed", components),
    )
    .await;
    let id = id_of(&created);
    let refused = publish(&app, &token, id).await;

    assert_refused(
        &app,
        &token,
        id,
        &refused,
        &[
            ("definition.components.0.conditional.logic", COMPUTED),
            ("definition.components.1.calculate", COMPUTED),
            ("definition.components.2.conditional.logic", COMPUTED),
            ("definition.components.3.components.0.calculate", COMPUTED),
        ],
    )
    .await;
}

/// **#822 AC7, at the publish itself.** A form that went live holding the shape
/// is told it is not a draft, and is not told about the shape: the status comes
/// first, and the check is for what is about to go live.
#[tokio::test]
async fn a_form_already_live_with_a_computed_var_is_a_conflict_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let components = json!([calculated_field("a", json!({"var": {"var": "which"}}))]);
    let created = create_form(
        &app,
        &token,
        "computed-live",
        definition_of("computed-live", components),
    )
    .await;
    let id = id_of(&created);

    assert_eq!(
        form_repo::publish(&app.pool, fixtures::SYSTEM_TENANT_ID, id, None)
            .await
            .expect("the draft is published behind the API"),
        1
    );

    let again = publish(&app, &token, id).await;

    assert_eq!(again.status, StatusCode::CONFLICT, "body {}", again.body);
}

/// **AC3's other half: the publish itself refuses**, not only the write that
/// preceded it.
///
/// The draft is written through the repository rather than the API, because the
/// API now refuses it — which is exactly the state this guards. A definition
/// stored before a check existed keeps what it was stored with, and publishing
/// is the one-way door: after it, documents pin the revision and the definition
/// can never be corrected in place. So the **stored** definition is what is
/// checked, at the moment it goes live.
#[tokio::test]
async fn publishing_a_definition_the_engine_refuses_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "cyclic-draft", definition("cyclic-draft")).await;
    let id = id_of(&created);

    let mut cyclic = definition("cyclic-draft");
    cyclic["components"] = json!([
        {"id": "a", "role": "data", "type": "number", "key": "a", "label": "A",
         "validation": {"type": "number"}, "calculate": {"+": [{"var": "b"}, 1]}},
        {"id": "b", "role": "data", "type": "number", "key": "b", "label": "B",
         "validation": {"type": "number"}, "calculate": {"+": [{"var": "a"}, 1]}}
    ]);

    assert_eq!(
        form_repo::update_draft(
            &app.pool,
            fixtures::SYSTEM_TENANT_ID,
            id,
            &form_repo::FormFields {
                title: None,
                definition_json: Some(&cyclic),
                entity_id: None,
            },
            None,
        )
        .await
        .expect("the draft is rewritten behind the API"),
        1
    );

    let response = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a cyclic definition must not go live; body {}",
        response.body
    );

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        read.body["data"]["status"], "DRAFT",
        "the refused publish must leave the revision a draft; body {}",
        read.body
    );
}

/// A published revision is immutable, and **two layers hold that**.
///
/// The service reads the row and refuses a published one; the `UPDATE`
/// statement also carries `AND status = 'DRAFT'`, so a publish landing between
/// the read and the write affects no rows and is refused too. That is
/// deliberate — the check-then-act window is real — and it means a mutation of
/// **either layer alone leaves this test green**, which is measured rather than
/// assumed:
///
/// | Mutation | Result |
/// |---|---|
/// | service check removed | green — the statement predicate catches it |
/// | statement predicate removed | green — the service check catches it |
/// | both removed | **red**, here |
///
/// So this test asserts the *behaviour*, and neither layer is redundant. A
/// future edit that deletes one of them and sees green has not proved the
/// other is unnecessary; it has proved this test still works.
#[tokio::test]
async fn a_published_revision_cannot_be_edited() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-published", definition("pr-published")).await;
    let id = id_of(&created);

    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(published.status, StatusCode::OK, "body {}", published.body);
    assert_eq!(published.body["data"]["status"], "PUBLISHED");
    assert!(
        !published.body["data"]["publishedAt"].is_null(),
        "a published revision carries the stamp its immutability rule keys on"
    );

    let edit = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({ "title": "Edited after publication" })),
        )
        .await;

    assert_eq!(
        edit.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a document pins the revision it was created against; body {}",
        edit.body
    );

    // And the row did not move.
    let title: String = sqlx::query_scalar("SELECT title FROM rad_forms WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the form is queryable");

    assert_eq!(title, "Purchase requisition");
}

#[tokio::test]
async fn publishing_twice_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-twice", definition("pr-twice")).await;
    let id = id_of(&created);

    let first = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(first.status, StatusCode::OK);

    let second = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        second.status,
        StatusCode::CONFLICT,
        "the second publish must not overwrite who published it; body {}",
        second.body
    );
}

#[tokio::test]
async fn editing_a_published_form_means_creating_the_next_revision() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-revised", definition("pr-revised")).await;
    let id = id_of(&created);

    app.send(
        Method::POST,
        &format!("/api/v1/rad/forms/{id}/publish"),
        Some(&token),
        None,
    )
    .await;

    let next = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/revisions"),
            Some(&token),
            Some(json!({ "title": "Purchase requisition v2" })),
        )
        .await;

    assert_eq!(next.status, StatusCode::CREATED, "body {}", next.body);
    assert_eq!(next.body["data"]["revision"], 2);
    assert_eq!(next.body["data"]["status"], "DRAFT");
    assert_eq!(
        next.body["data"]["formKey"], "pr-revised",
        "the key is the identity; the revision is what moved"
    );
    assert_eq!(
        next.body["data"]["definition"],
        definition("pr-revised"),
        "a revision that changes only the title carries the definition forward"
    );

    // The published revision is untouched — which is the whole point.
    let first = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(first.body["data"]["revision"], 1);
    assert_eq!(first.body["data"]["title"], "Purchase requisition");
}

#[tokio::test]
async fn creating_a_key_that_already_has_revisions_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    create_form(&app, &token, "pr-duplicate", definition("pr-duplicate")).await;

    let again = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "pr-duplicate",
                "title": "Again",
                "definition": definition("pr-duplicate"),
            })),
        )
        .await;

    assert_eq!(
        again.status,
        StatusCode::CONFLICT,
        "guessing whether a caller meant a second form or a second revision \
         would silently fork a form's history; body {}",
        again.body
    );
}

/// **A form key is taken per tenant, and `highest_revision` is the only thing
/// that says so** (#206).
///
/// The conflict check above reads the highest revision of a key; if that read
/// crosses tenants, tenant A is refused a `formKey` because tenant B uses one
/// by that name — a functional block and an existence disclosure in the same
/// refusal. `uq_rad_forms_tenant_id_form_key_revision` does not backstop it:
/// the index is per-tenant, so it permits exactly the row this refusal would
/// have prevented.
///
/// Seen red (coding standard §2.9) against `highest_revision`'s
/// `tenant_id = $1` weakened to `(tenant_id = $1 OR TRUE)`: the create below
/// answers 409 naming a key this tenant has never used.
#[tokio::test]
async fn a_form_key_another_tenant_uses_is_free_here() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // Written directly rather than through the API: the API is tenant-scoped by
    // the caller's token, which is the thing being probed, so the other
    // tenant's row has to arrive some other way.
    let other = fixtures::create_tenant(&app.pool, "TNT-FORMS", "Another Customer").await;
    sqlx::query(
        "INSERT INTO rad_forms (id, tenant_id, form_key, title, revision, jfss_version, definition_json)
         VALUES ($1, $2, 'pr-shared-key', 'Theirs', 1, '2.0.1', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(other)
    .bind(definition("pr-shared-key"))
    .execute(&app.pool)
    .await
    .expect("the other tenant's form is stored");

    let created = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "pr-shared-key",
                "title": "Ours",
                "definition": definition("pr-shared-key"),
            })),
        )
        .await;

    assert_eq!(
        created.status,
        StatusCode::CREATED,
        "another tenant's key blocked this one: {}",
        created.body
    );
    assert_eq!(created.body["data"]["revision"], 1, "and it starts at 1");
}

/// **The publish that lands between a service's read and its write** (#206).
///
/// `update_draft` and `publish` both carry `AND status = 'DRAFT'` in the
/// statement, and the module comment says why: the service reads the row,
/// refuses a published one, and then writes — and a concurrent publish can land
/// in between. Every existing test exercises the *service* check, which fires
/// first, so both predicates were unexercised while
/// `a_published_revision_cannot_be_edited` and `publishing_twice_is_refused`
/// passed.
///
/// The race is arranged rather than raced for: the publishing transaction takes
/// the row's lock and holds it, the edit blocks on that lock, and the commit
/// releases it. Under `READ COMMITTED` the blocked `UPDATE` re-evaluates its
/// `WHERE` against the committed row — which is exactly the moment the
/// predicate exists for, and the only moment it can be observed in.
///
/// Seen red (coding standard §2.9) against `AND status = 'DRAFT'` removed from
/// each statement in turn: the edit applies to a published revision, and the
/// second publish overwrites the first publisher's stamp.
#[tokio::test]
async fn an_edit_blocked_by_a_publish_applies_to_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-race", definition("pr-race")).await;
    let id = id_of(&created);
    let tenant = fixtures::SYSTEM_TENANT_ID;

    // The publisher, holding the row lock and not yet committed.
    let mut publishing = app.pool.begin().await.expect("a transaction");
    let published = form_repo::publish(&mut *publishing, tenant, id, None)
        .await
        .expect("the publish runs");
    assert_eq!(published, 1, "the publish is the one that wins the row");

    // The editor, blocking on that lock. It reached the statement before the
    // publish committed, which is the interleaving the service check cannot
    // see.
    let pool = app.pool.clone();
    let editing = tokio::spawn(async move {
        form_repo::update_draft(
            &pool,
            tenant,
            id,
            &form_repo::FormFields {
                title: Some("Edited after the publish"),
                definition_json: None,
                entity_id: None,
            },
            None,
        )
        .await
    });

    tokio::time::sleep(Duration::from_millis(200)).await;
    publishing.commit().await.expect("the publish commits");

    let edited = editing
        .await
        .expect("the edit task finishes")
        .expect("the edit runs");

    assert_eq!(
        edited, 0,
        "the edit applied to a revision that had just been published"
    );

    let after = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(after.body["data"]["status"], "PUBLISHED");
    assert_eq!(
        after.body["data"]["title"], "Purchase requisition",
        "the published definition kept the title it was published with"
    );
}

/// **#822: the definition checked is the definition published.** A save is wider
/// than a publish, so a save committing between a publish's read and its write
/// would put a shape no check read live, with a 200. This save has written and
/// not committed: the publish waits on the row, and reads what it committed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_save_landing_inside_a_publish_is_what_the_publish_checks() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "save-race", definition("save-race")).await;
    let id = id_of(&created);
    let computed = definition_of(
        "save-race",
        json!([calculated_field("a", json!({"var": {"var": "which"}}))]),
    );

    let mut save = app.pool.begin().await.expect("a transaction");
    let written = form_repo::update_draft(
        &mut *save,
        fixtures::SYSTEM_TENANT_ID,
        id,
        &form_repo::FormFields {
            title: None,
            definition_json: Some(&computed),
            entity_id: None,
        },
        None,
    )
    .await
    .expect("the save writes");

    assert_eq!(written, 1);

    let commit_once_the_publish_waits = async {
        until_a_request_waits_on_a_lock(&app).await;
        save.commit().await.expect("the save commits");
    };

    let (refused, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(publish(&app, &token, id), commit_once_the_publish_waits)
    })
    .await
    .expect("the publish waits on the save and no longer");

    assert_refused(
        &app,
        &token,
        id,
        &refused,
        &[("definition.components.0.calculate", COMPUTED)],
    )
    .await;
}

async fn until_a_request_waits_on_a_lock(app: &TestApp) {
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&app.pool)
        .await
        .expect("the activity view is readable");

        if waiting > 0 {
            return;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// **#822, the other order.** The publish holds the row, and this save read a
/// draft before it committed, so only `update_draft`'s predicate stands between
/// the save and a published revision. The save waits, matches nothing and is
/// told so; a `PUT` arriving later never reaches the statement.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_save_waiting_on_a_publish_is_told_the_revision_is_not_a_draft() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "publish-race", definition("publish-race")).await;
    let id = id_of(&created);

    let mut publishing = app.pool.begin().await.expect("a transaction");
    let published = form_repo::publish(&mut *publishing, fixtures::SYSTEM_TENANT_ID, id, None)
        .await
        .expect("the publish writes");

    assert_eq!(published, 1);

    let uri = format!("/api/v1/rad/forms/{id}");
    let body = json!({"title": "Edited after the publish"});
    let commit_once_the_save_waits = async {
        until_a_request_waits_on_a_lock(&app).await;
        publishing.commit().await.expect("the publish commits");
    };

    let (refused, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(
            app.send(Method::PUT, &uri, Some(&token), Some(body)),
            commit_once_the_save_waits
        )
    })
    .await
    .expect("the save waits on the publish and no longer");

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    assert_eq!(refused.body["error"]["details"][0]["code"], "NOT_A_DRAFT");

    let read = app.send(Method::GET, &uri, Some(&token), None).await;

    assert_eq!(read.body["data"]["title"], "Purchase requisition");
}

/// **#822: the transaction now opens first, and the answers keep their order.**
/// The permission comes before the row, so a caller without it learns nothing of
/// a form in another tenant, and a caller holding it is told that form is not
/// found. Neither reaches the check, and neither publishes it.
#[tokio::test]
async fn a_publish_answers_for_its_permission_and_its_tenant_before_the_check() {
    let app = TestApp::spawn().await;
    let admin = app.administrator_token().await;

    let computed = json!([calculated_field("a", json!({"var": {"var": "which"}}))]);
    let created = create_form(&app, &admin, "gated", definition_of("gated", computed)).await;
    let id = id_of(&created);

    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "ROLE-FORM-AUTHOR",
        &["rad:form:read", "rad:form:update", "rad:form:create"],
    )
    .await;

    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "author.only",
        "author.only@kelir.test",
        "a-long-enough-author-password",
        &[role],
    )
    .await;

    let author = app
        .sign_in("author.only", "a-long-enough-author-password")
        .await;

    let own = publish(&app, &author, id).await;

    assert_eq!(own.status, StatusCode::FORBIDDEN, "{}", own.body);

    let other = fixtures::create_tenant(&app.pool, "TNT-GATED", "Another tenant").await;

    sqlx::query("UPDATE rad_forms SET tenant_id = $1 WHERE id = $2")
        .bind(other)
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("the form moves to the other tenant");

    for (token, status) in [
        (&author, StatusCode::FORBIDDEN),
        (&admin, StatusCode::NOT_FOUND),
    ] {
        let response = publish(&app, token, id).await;

        assert_eq!(response.status, status, "{}", response.body);
        assert!(
            !response.body.to_string().contains(COMPUTED),
            "{}",
            response.body
        );
    }

    let status: String = sqlx::query_scalar("SELECT status FROM rad_forms WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the form is readable");

    assert_eq!(status, "DRAFT");
}

/// The same interleaving for the other statement: two publishes, one row.
///
/// Without `AND status = 'DRAFT'` the second publish rewrites `published_at`
/// and `published_by`, so the record of who published a revision becomes
/// whoever published it last.
#[tokio::test]
async fn a_publish_blocked_by_a_publish_writes_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(
        &app,
        &token,
        "pr-race-publish",
        definition("pr-race-publish"),
    )
    .await;
    let id = id_of(&created);
    let tenant = fixtures::SYSTEM_TENANT_ID;

    let mut first = app.pool.begin().await.expect("a transaction");
    assert_eq!(
        form_repo::publish(&mut *first, tenant, id, None)
            .await
            .expect("the first publish runs"),
        1
    );

    let pool = app.pool.clone();
    let second = tokio::spawn(async move { form_repo::publish(&pool, tenant, id, None).await });

    tokio::time::sleep(Duration::from_millis(200)).await;
    first.commit().await.expect("the first publish commits");

    assert_eq!(
        second
            .await
            .expect("the second publish task finishes")
            .expect("the second publish runs"),
        0,
        "the second publish rewrote a revision that was already published"
    );
}

/// #135's contract: an update's record says what changed, not what was asked
/// for.
#[tokio::test]
async fn an_update_records_what_changed_and_not_what_was_requested() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-audited", definition("pr-audited")).await;
    let id = id_of(&created);

    // Two fields sent; one of them is the value it already holds.
    let response = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({
                "title": "Renamed",
                "definition": definition("pr-audited"),
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "body {}", response.body);

    let (old_value, new_value): (Value, Value) = sqlx::query_as(
        "SELECT old_value_json, new_value_json FROM audit_events
         WHERE object_id = $1 AND action = 'UPDATE'
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the update was audited");

    assert_eq!(
        old_value["title"], "Purchase requisition",
        "the record carries the value that moved"
    );
    assert_eq!(new_value["title"], "Renamed");
    assert!(
        new_value.get("definition").is_none(),
        "the definition did not change, so it does not appear: a record of what \
         was requested rather than what moved is what #135 rejected; got {new_value}"
    );
}

#[tokio::test]
async fn a_deleted_form_is_gone_from_reads_and_kept_in_storage() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-deleted", definition("pr-deleted")).await;
    let id = id_of(&created);

    let deleted = app
        .send(
            Method::DELETE,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::NOT_FOUND);

    let still_there: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM rad_forms WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the row is still there");

    assert!(
        still_there.is_some(),
        "a delete is a soft delete: a document may still pin this revision"
    );
}

/// A retired revision's number is not reused.
///
/// `uq_rad_forms_tenant_id_form_key_revision` is partial on `deleted_at IS
/// NULL`, so reusing the number would insert without complaint and leave two
/// rows meaning `(formKey, 1)` — one of which a document may still pin.
#[tokio::test]
async fn a_deleted_revision_number_is_not_reused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_form(&app, &token, "pr-numbering", definition("pr-numbering")).await;
    let id = id_of(&created);

    let next = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/revisions"),
            Some(&token),
            Some(json!({ "title": "Second" })),
        )
        .await;
    let second = id_of(&next.body["data"]);

    app.send(
        Method::DELETE,
        &format!("/api/v1/rad/forms/{second}"),
        Some(&token),
        None,
    )
    .await;

    let third = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/revisions"),
            Some(&token),
            Some(json!({ "title": "Third" })),
        )
        .await;

    assert_eq!(third.status, StatusCode::CREATED, "body {}", third.body);
    assert_eq!(
        third.body["data"]["revision"], 3,
        "revision 2 was retired, not freed"
    );
}

// -- A rule with nothing to compare against (#722) -------------------------

/// The five rules whose one parameter decides the verdict, each with the
/// parameter the builder seeds empty when *Add rule* is pressed.
const EMPTY_RULES: [(&str, &str); 5] = [
    ("matchesField", "target"),
    ("notMatchesField", "target"),
    ("regex", "pattern"),
    ("oneOf", "values"),
    ("notOneOf", "values"),
];

/// `definition(form_id)` with one rule on `quantity`, its parameter empty.
fn definition_with_empty_rule(form_id: &str, rule: &str, param: &str) -> Value {
    let empty = if param == "values" {
        json!([])
    } else {
        json!("")
    };
    let mut document = definition(form_id);

    document["components"][0]["rules"] = json!([{
        "rule": rule, "scope": "both", "params": { param: empty }, "message": "No.",
    }]);
    document
}

/// The one detail a refusal carries at `path`, which must be `code` for `rule`.
fn refusal_at<'a>(body: &'a Value, path: &str, code: &str, rule: &str) -> &'a Value {
    let at_path: Vec<&Value> = body["error"]["details"]
        .as_array()
        .unwrap_or_else(|| panic!("no details: {body}"))
        .iter()
        .filter(|detail| detail["path"] == path)
        .collect();

    assert_eq!(at_path.len(), 1, "one detail at {path}; body {body}");
    assert_eq!(at_path[0]["code"], code, "body {body}");
    assert_eq!(at_path[0]["rule"], rule, "body {body}");
    at_path[0]
}

/// Writes `definition` into a draft without the checks the API runs — the
/// state a draft stored before #722 is in.
async fn store_behind_the_api(app: &TestApp, id: Uuid, definition: &Value) {
    let affected = sqlx::query("UPDATE rad_forms SET definition_json = $1 WHERE id = $2")
        .bind(definition)
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("the draft is rewritten behind the API")
        .rows_affected();

    assert_eq!(affected, 1);
}

/// **[#722] AC1–AC3 and AC9, at create.** Each rule the builder seeds empty is
/// refused at its parameter's path, which is where the builder lands it.
///
/// **Seen red, 2026-10-15**: with `check_rule_params` removed from
/// `check_scope`, every rule here stores with a `201`, and the five refusal
/// tests below redden with this one — six of the seven; the filled-in second
/// subject stays green. Making the `RULE_TARGET_NOT_FOUND` guard `false`
/// reddens the scope test alone.
///
/// [#722]: https://github.com/sujanto-gaws/kelir/issues/722
#[tokio::test]
async fn an_empty_rule_parameter_is_refused_at_create() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (rule, param) in EMPTY_RULES {
        let key = format!("empty-create-{}", rule.to_lowercase());
        let response = app
            .send(
                Method::POST,
                "/api/v1/rad/forms",
                Some(&token),
                Some(json!({
                    "formKey": key,
                    "title": "Empty rule",
                    "definition": definition_with_empty_rule(&key, rule, param),
                })),
            )
            .await;

        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{rule} with an empty `{param}` must not be stored; body {}",
            response.body
        );

        let detail = refusal_at(
            &response.body,
            &format!("definition.components.0.rules.0.params.{param}"),
            "RULE_PARAM_MISSING",
            rule,
        );
        let message = detail["message"].as_str().unwrap_or_default();
        assert!(message.contains("`quantity`"), "{message}");
        assert!(message.contains(&format!("`{param}`")), "{message}");
    }
}

/// **AC4 and AC5 at the endpoint**: a row's rule naming a top-level field, and
/// a rule naming its own key, in one answer (AC8).
#[tokio::test]
async fn a_target_outside_the_rules_scope_or_its_own_key_is_refused_at_create() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut document = definition("misdirected-target");
    document["components"][0]["rules"] = json!([{
        "rule": "notMatchesField", "scope": "server",
        "params": {"target": "quantity"}, "message": "No.",
    }]);
    document["components"]
        .as_array_mut()
        .expect("components")
        .push(json!({
            "id": "lines", "role": "data", "type": "datagrid", "key": "lines",
            "label": "Lines", "validation": {"type": "array"},
            "components": [{
                "id": "line_qty", "role": "data", "type": "number", "key": "line_qty",
                "label": "Line quantity", "validation": {"type": "number"},
                "rules": [{
                    "rule": "matchesField", "scope": "both",
                    "params": {"target": "quantity"}, "message": "No.",
                }]
            }]
        }));

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": "misdirected-target",
                "title": "Misdirected target",
                "definition": document,
            })),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    refusal_at(
        &response.body,
        "definition.components.0.rules.0.params.target",
        "RULE_PARAM_INVALID",
        "notMatchesField",
    );
    refusal_at(
        &response.body,
        "definition.components.1.components.0.rules.0.params.target",
        "RULE_TARGET_NOT_FOUND",
        "matchesField",
    );
}

/// **AC9, at update.** The draft is fine; the edit that empties a rule is not.
#[tokio::test]
async fn an_empty_rule_parameter_is_refused_at_update() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (rule, param) in EMPTY_RULES {
        let key = format!("empty-update-{}", rule.to_lowercase());
        let id = id_of(&create_form(&app, &token, &key, definition(&key)).await);

        let response = app
            .send(
                Method::PUT,
                &format!("/api/v1/rad/forms/{id}"),
                Some(&token),
                Some(json!({ "definition": definition_with_empty_rule(&key, rule, param) })),
            )
            .await;

        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{rule}: body {}",
            response.body
        );
        refusal_at(
            &response.body,
            &format!("definition.components.0.rules.0.params.{param}"),
            "RULE_PARAM_MISSING",
            rule,
        );
    }
}

/// **AC9 and AC11, at publish (D-67).** A draft stored before this check keeps
/// what it was stored with, and publishing is the one-way door, so the stored
/// definition is checked there and the revision stays a draft.
#[tokio::test]
async fn a_stored_empty_rule_parameter_is_refused_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (rule, param) in EMPTY_RULES {
        let key = format!("empty-publish-{}", rule.to_lowercase());
        let id = id_of(&create_form(&app, &token, &key, definition(&key)).await);
        store_behind_the_api(&app, id, &definition_with_empty_rule(&key, rule, param)).await;

        let response = app
            .send(
                Method::POST,
                &format!("/api/v1/rad/forms/{id}/publish"),
                Some(&token),
                None,
            )
            .await;

        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{rule}: body {}",
            response.body
        );
        refusal_at(
            &response.body,
            &format!("definition.components.0.rules.0.params.{param}"),
            "RULE_PARAM_MISSING",
            rule,
        );

        let status: String = sqlx::query_scalar("SELECT status FROM rad_forms WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the form is queryable");
        assert_eq!(status, "DRAFT", "{rule}: a refused publish leaves a draft");
    }
}

/// **AC9: a revision copies its source unchecked**, because a request with no
/// definition in it has nothing new to validate — so the copy is caught where
/// it would go live.
#[tokio::test]
async fn a_revision_copying_an_empty_rule_is_refused_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let source =
        id_of(&create_form(&app, &token, "empty-copied", definition("empty-copied")).await);
    store_behind_the_api(
        &app,
        source,
        &definition_with_empty_rule("empty-copied", "oneOf", "values"),
    )
    .await;

    let next = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{source}/revisions"),
            Some(&token),
            Some(json!({ "title": "Copied" })),
        )
        .await;
    assert_eq!(next.status, StatusCode::CREATED, "body {}", next.body);
    let copy = id_of(&next.body["data"]);

    let response = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{copy}/publish"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    refusal_at(
        &response.body,
        "definition.components.0.rules.0.params.values",
        "RULE_PARAM_MISSING",
        "oneOf",
    );
}

/// **AC9 and AC11: a title is not a definition.** A title-only update of a
/// stored draft in this state still saves; the draft is refused at publish
/// until its definition is corrected, and publishes after.
#[tokio::test]
async fn a_stored_empty_rule_keeps_its_title_edits_and_publishes_once_corrected() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id =
        id_of(&create_form(&app, &token, "empty-retitled", definition("empty-retitled")).await);
    store_behind_the_api(
        &app,
        id,
        &definition_with_empty_rule("empty-retitled", "regex", "pattern"),
    )
    .await;

    let retitled = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({ "title": "Retitled" })),
        )
        .await;
    assert_eq!(retitled.status, StatusCode::OK, "body {}", retitled.body);
    assert_eq!(retitled.body["data"]["title"], "Retitled");

    // Retitled, and still not publishable.
    let refused = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        refused.body
    );
    refusal_at(
        &refused.body,
        "definition.components.0.rules.0.params.pattern",
        "RULE_PARAM_MISSING",
        "regex",
    );

    let mut corrected = definition_with_empty_rule("empty-retitled", "regex", "pattern");
    corrected["components"][0]["rules"][0]["params"]["pattern"] = json!("^[0-9]+$");

    let saved = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({ "definition": corrected })),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "body {}", saved.body);

    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "body {}", published.body);
}

/// **The second subject** ([coding standard] §2.9): all five rules filled in,
/// a row's rule naming its sibling among them, still create, update and
/// publish.
///
/// [coding standard]: ../../docs/standards/01.%20Coding%20Standard.md
#[tokio::test]
async fn all_five_rules_filled_in_create_update_and_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let rule = |rule: &str, params: Value| json!({"rule": rule, "scope": "both", "params": params, "message": "No."});
    let mut document = definition("all-five");
    document["components"][0]["rules"] = json!([
        rule("oneOf", json!({"values": [1, 2, 3]})),
        rule("notOneOf", json!({"values": [0]})),
    ]);
    document["components"]
        .as_array_mut()
        .expect("components")
        .extend([
            json!({
                "id": "reference", "role": "data", "type": "textfield", "key": "reference",
                "label": "Reference", "validation": {"type": "string"},
                "rules": [rule("regex", json!({"pattern": "^[A-Z]{2}-[0-9]{4}$"}))]
            }),
            json!({
                "id": "confirm", "role": "data", "type": "textfield", "key": "confirm",
                "label": "Confirm", "validation": {"type": "string"},
                "rules": [rule("matchesField", json!({"target": "reference"}))]
            }),
            json!({
                "id": "lines", "role": "data", "type": "datagrid", "key": "lines",
                "label": "Lines", "validation": {"type": "array"},
                "components": [
                    {"id": "from", "role": "data", "type": "textfield", "key": "from",
                     "label": "From", "validation": {"type": "string"}},
                    {"id": "to", "role": "data", "type": "textfield", "key": "to",
                     "label": "To", "validation": {"type": "string"},
                     "rules": [rule("notMatchesField", json!({"target": "from"}))]}
                ]
            }),
        ]);

    let id = id_of(&create_form(&app, &token, "all-five", document.clone()).await);

    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({ "definition": document })),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "body {}", updated.body);

    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "body {}", published.body);
}

// -- A shape a browser can take exponential time on (#604) ------------------

/// The phrase each shape's refusal names it by, and the limit every refusal
/// carries ([#604], **D-93**).
///
/// [#604]: https://github.com/sujanto-gaws/kelir/issues/604
const REPEATED_QUANTIFIER: &str = "is itself repeated without one";
const REPEATED_ALTERNATION: &str = "alternatives are separated by `|`";
const SHAPE_LIMIT: &str = "says nothing about any other pattern";

/// One text field, `code`, holding `pattern` as a `regex` rule of `scope`
/// (`rule` is `regex`) or as §5's keyword (`rule` is `pattern`).
fn text_field(pattern: &str, rule: &str, scope: &str) -> Value {
    let mut field = json!({
        "id": "code", "role": "data", "type": "textfield", "key": "code",
        "label": "Code", "validation": {"type": "string"},
    });

    if rule == "regex" {
        field["rules"] = json!([{
            "rule": "regex", "scope": scope,
            "params": {"pattern": pattern}, "message": "No.",
        }]);
    } else {
        field["validation"]["pattern"] = json!(pattern);
    }
    field
}

fn definition_holding(form_id: &str, component: Value) -> Value {
    json!({
        "formId": form_id,
        "version": "2.0.1",
        "title": "Code",
        "components": [component],
    })
}

/// `component` as the one field of a datagrid's row template.
fn in_a_row(component: Value) -> Value {
    json!({
        "id": "lines", "role": "data", "type": "datagrid", "key": "lines",
        "label": "Lines", "validation": {"type": "array"},
        "components": [component],
    })
}

async fn post_form(
    app: &TestApp,
    token: &str,
    key: &str,
    definition: Value,
) -> common::TestResponse {
    app.send(
        Method::POST,
        "/api/v1/rad/forms",
        Some(token),
        Some(json!({"formKey": key, "title": "Code", "definition": definition})),
    )
    .await
}

/// The refusal at `path` is the shape's, naming `shape` and carrying the limit.
fn backtracking_refusal_at(body: &Value, path: &str, rule: &str, shape: &str) {
    let detail = refusal_at(body, path, "PATTERN_BACKTRACKING_SHAPE", rule);
    let message = detail["message"].as_str().unwrap_or_default();

    assert!(
        message.contains(shape),
        "the refusal names the shape: {message}"
    );
    assert!(
        message.contains("exponential time"),
        "the refusal says what a browser may do: {message}"
    );
    assert!(message.contains(SHAPE_LIMIT), "{message}");
}

/// **[#604] AC1: a group repeated without an upper bound, around one repeated
/// item or an alternation, is refused where the definition is written.**
///
/// The server's engine never backtracks, and ADR-0038 §1's argument rested on
/// that; the browser evaluates the same rule with an engine that does. Record
/// 17 finding 9 measured `(?:[a-z]|[a-z0-9])*$` splitting in Firefox and
/// WebKit, and every refused case below stored with a `201`.
///
/// **Each refused pattern sits beside one that stores** ([coding standard]
/// §2.9), and the stored ones are the edges the narrow rule leaves open on
/// purpose: a group of more than one item, a bounded repeat, an alternation
/// that is not repeated.
///
/// **`(\w*)*`, which the row's criteria list among the refused, is refused as
/// the divergence it also is**: a pattern both divergent and backtracking
/// reports the divergence alone, so the shape's case is spelled `([a-z]*)*`
/// here and `(\w*)*` is asserted for that precedence below.
///
/// [#604]: https://github.com/sujanto-gaws/kelir/issues/604
/// [coding standard]: ../../docs/standards/01.%20Coding%20Standard.md
#[tokio::test]
async fn a_shape_a_browser_backtracks_on_is_refused_at_save() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // (refused, the shape its message names, a pattern beside it that stores)
    let cases = [
        (
            "^(a+)+$",
            REPEATED_QUANTIFIER,
            r"^([a-z0-9-]+\.)+[a-z]{2,}$",
        ),
        ("([a-z]*)*", REPEATED_QUANTIFIER, r"[a-z]+(\.[a-z]+)*"),
        ("((a+))+", REPEATED_QUANTIFIER, "^(?:[a-z][0-9])*$"),
        ("(?:[a-z]|[a-z0-9])*$", REPEATED_ALTERNATION, "^(png|jpg)$"),
        ("^(cat|dog)+$", REPEATED_ALTERNATION, "^(a+){2}$"),
        // The cost the narrow rule states, beside the list rewrite ADR-0038
        // and the Validation Rule Registry cite for it.
        (
            "^(png|jpg)+$",
            REPEATED_ALTERNATION,
            "^(png|jpg)(,(png|jpg))*$",
        ),
        // A class opening with `]` ends there in the browser, so `(a+)+` is
        // outside it; with a member first, the group is not repeated.
        ("[^](a+)+]", REPEATED_QUANTIFIER, "[^a](a+)"),
    ];
    let places = [
        ("regex", "definition.components.0.rules.0.params.pattern"),
        ("pattern", "definition.components.0.validation.pattern"),
    ];

    for (index, (pattern, shape, accepted)) in cases.iter().enumerate() {
        for (rule, path) in places {
            let key = format!("backtracking-{rule}-{index}");
            let response = post_form(
                &app,
                &token,
                &key,
                definition_holding(&key, text_field(pattern, rule, "both")),
            )
            .await;

            assert_eq!(
                response.status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "`{pattern}` as `{rule}` must not be stored; body {}",
                response.body
            );
            backtracking_refusal_at(&response.body, path, rule, shape);

            let accepted_key = format!("not-named-{rule}-{index}");
            let stored = post_form(
                &app,
                &token,
                &accepted_key,
                definition_holding(&accepted_key, text_field(accepted, rule, "both")),
            )
            .await;

            assert_eq!(
                stored.status,
                StatusCode::CREATED,
                "`{accepted}` as `{rule}` is not a shape the check names, so it stores; body {}",
                stored.body
            );
        }
    }

    // A row template is checked at its own path.
    let response = post_form(
        &app,
        &token,
        "backtracking-row",
        definition_holding(
            "backtracking-row",
            in_a_row(text_field("^(cat|dog)+$", "regex", "both")),
        ),
    )
    .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    backtracking_refusal_at(
        &response.body,
        "definition.components.0.components.0.rules.0.params.pattern",
        "regex",
        REPEATED_ALTERNATION,
    );

    let stored = post_form(
        &app,
        &token,
        "not-named-row",
        definition_holding(
            "not-named-row",
            in_a_row(text_field(r"^([a-z0-9-]+\.)+[a-z]{2,}$", "regex", "both")),
        ),
    )
    .await;
    assert_eq!(stored.status, StatusCode::CREATED, "body {}", stored.body);

    // Divergent and backtracking: the divergence alone.
    let response = post_form(
        &app,
        &token,
        "backtracking-divergent",
        definition_holding(
            "backtracking-divergent",
            text_field(r"(\w*)*", "regex", "both"),
        ),
    )
    .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    refusal_at(
        &response.body,
        "definition.components.0.rules.0.params.pattern",
        "PATTERN_CLASS_NOT_PINNED",
        "regex",
    );
}

/// **[#604] AC6: a `client`-scoped rule is refused too.** The server skips
/// it at submit, and the browser, which runs it, is the engine at risk.
///
/// [#604]: https://github.com/sujanto-gaws/kelir/issues/604
#[tokio::test]
async fn a_client_scoped_regex_with_the_shape_is_refused_at_save() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = post_form(
        &app,
        &token,
        "backtracking-client",
        definition_holding(
            "backtracking-client",
            text_field("^(a+)+$", "regex", "client"),
        ),
    )
    .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a client-scoped rule runs in the browser, so it must not be stored; body {}",
        response.body
    );
    backtracking_refusal_at(
        &response.body,
        "definition.components.0.rules.0.params.pattern",
        "regex",
        REPEATED_QUANTIFIER,
    );

    // The second subject: the same scope, a pattern the check does not name.
    let stored = post_form(
        &app,
        &token,
        "not-named-client",
        definition_holding("not-named-client", text_field("^a+$", "regex", "client")),
    )
    .await;
    assert_eq!(stored.status, StatusCode::CREATED, "body {}", stored.body);
}

/// **[#604] AC4: a draft stored with the shape reads back, and is refused at
/// the next write and at publish.**
///
/// It is written behind the API, as
/// `publishing_a_definition_the_engine_refuses_is_refused` writes its own,
/// because the API now refuses it: this is a draft saved before the check.
///
/// **Green on `main` by design**: the `GET`. The `PUT` and the publish are
/// the halves seen red.
///
/// [#604]: https://github.com/sujanto-gaws/kelir/issues/604
#[tokio::test]
async fn a_draft_stored_with_the_shape_reads_back_and_is_refused_at_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let path = "definition.components.0.rules.0.params.pattern";

    let id = id_of(
        &create_form(
            &app,
            &token,
            "backtracking-draft",
            definition_holding("backtracking-draft", text_field("^a+$", "regex", "both")),
        )
        .await,
    );
    let stored = definition_holding("backtracking-draft", text_field("^(a+)+$", "regex", "both"));

    assert_eq!(
        form_repo::update_draft(
            &app.pool,
            fixtures::SYSTEM_TENANT_ID,
            id,
            &form_repo::FormFields {
                title: None,
                definition_json: Some(&stored),
                entity_id: None,
            },
            None,
        )
        .await
        .expect("the draft is rewritten behind the API"),
        1
    );

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "body {}", read.body);
    assert_eq!(
        read.body["data"]["definition"]["components"][0]["rules"][0]["params"]["pattern"],
        "^(a+)+$",
        "the stored pattern reads back unchanged"
    );

    let rewritten = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({ "definition": stored })),
        )
        .await;
    assert_eq!(
        rewritten.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        rewritten.body
    );
    backtracking_refusal_at(&rewritten.body, path, "regex", REPEATED_QUANTIFIER);

    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(
        published.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the stored shape must not go live; body {}",
        published.body
    );
    backtracking_refusal_at(&published.body, path, "regex", REPEATED_QUANTIFIER);

    let status: String = sqlx::query_scalar("SELECT status FROM rad_forms WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the form is queryable");
    assert_eq!(status, "DRAFT", "a refused publish leaves a draft");
}

/// **[#604] AC5: a revision already published with the shape keeps working,
/// and the revision after it is refused.**
///
/// The server's evaluator is unchanged, so a document is created and
/// submitted against the published revision as before, and a value that does
/// not match is answered rather than left running. A new revision carrying
/// the shape is refused; one with no definition copies it unchecked
/// (`create_revision` in `service/form.rs`), and meets the refusal at publish.
///
/// **Green on `main` by design**: the reads, the document and the two `201`s.
/// The revision carrying the shape and the copy's publish are the halves seen
/// red.
///
/// [#604]: https://github.com/sujanto-gaws/kelir/issues/604
#[tokio::test]
async fn a_published_revision_with_the_shape_works_and_its_next_revision_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let path = "definition.components.0.rules.0.params.pattern";
    let corrected = definition_holding("backtracking-live", text_field("^a+$", "regex", "both"));
    let shape = definition_holding("backtracking-live", text_field("^(a+)+$", "regex", "both"));

    let form = id_of(&create_form(&app, &token, "backtracking-live", corrected.clone()).await);
    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{form}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "body {}", published.body);
    store_behind_the_api(&app, form, &shape).await;

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/forms/{form}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "body {}", read.body);
    assert_eq!(read.body["data"]["definition"], shape);

    // A document against it: created, submitted, and a value that does not
    // match answered.
    let created = app
        .send(
            Method::POST,
            "/api/v1/document-types",
            Some(&token),
            Some(json!({"typeCode": "BACKTRACKING", "name": "Backtracking", "formId": form})),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "body {}", created.body);
    let type_id = id_of(&created.body["data"]);

    let rule = app
        .send(
            Method::PUT,
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(&token),
            Some(json!({
                "ruleTemplate": "BT-{year}-{sequence}",
                "sequenceScope": "YEAR",
                "gapPolicy": "GAPLESS",
            })),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "body {}", rule.body);

    let draft = app
        .send(
            Method::POST,
            "/api/v1/documents",
            Some(&token),
            Some(json!({"documentTypeId": type_id, "title": "Matches", "formData": {"code": "aaaa"}})),
        )
        .await;
    assert_eq!(draft.status, StatusCode::CREATED, "body {}", draft.body);
    let document = id_of(&draft.body["data"]);

    let submitted = app
        .send(
            Method::POST,
            &format!("/api/v1/documents/{document}/submission"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(submitted.status, StatusCode::OK, "body {}", submitted.body);
    assert_eq!(submitted.body["data"]["status"], "SUBMITTED");

    let not_matching = format!("{}!", "a".repeat(29));
    let refused = tokio::time::timeout(
        Duration::from_secs(10),
        app.send(
            Method::POST,
            "/api/v1/documents",
            Some(&token),
            Some(json!({
                "documentTypeId": type_id,
                "title": "Does not match",
                "formData": {"code": not_matching},
            })),
        ),
    )
    .await
    .expect("a 30-character value that does not match is answered");
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the rule still refuses what it does not match; body {}",
        refused.body
    );

    // The next revision: carrying the shape, corrected, and copied.
    let revisions = format!("/api/v1/rad/forms/{form}/revisions");
    let revise = |body: Value| app.send(Method::POST, &revisions, Some(&token), Some(body));

    let carrying = revise(json!({ "definition": shape })).await;
    assert_eq!(
        carrying.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        carrying.body
    );
    backtracking_refusal_at(&carrying.body, path, "regex", REPEATED_QUANTIFIER);

    let fixed = revise(json!({ "definition": corrected })).await;
    assert_eq!(fixed.status, StatusCode::CREATED, "body {}", fixed.body);

    let copied = revise(json!({ "title": "Copied" })).await;
    assert_eq!(copied.status, StatusCode::CREATED, "body {}", copied.body);
    let copy = id_of(&copied.body["data"]);

    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{copy}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(
        published.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the copy is checked where it would go live; body {}",
        published.body
    );
    backtracking_refusal_at(&published.body, path, "regex", REPEATED_QUANTIFIER);
}

// -- A `regex` rule's `flags` (#735) and an empty keyword pattern (#736) ------
//
// Criteria: construction plan 21 row 24, on #735. The server half: AC8–AC13.

/// The five non-string shapes a `flags` can take, each refused (#735 AC8).
fn non_string_flags() -> [(&'static str, Value); 5] {
    [
        ("null", json!(null)),
        ("boolean", json!(true)),
        ("number", json!(5)),
        ("array", json!(["i"])),
        ("object", json!({"i": true})),
    ]
}

const FLAGS_PATH: &str = "definition.components.0.rules.0.params.flags";
const KEYWORD_PATH: &str = "definition.components.0.validation.pattern";

/// `definition_holding(form_id, …)` with one `regex` rule on `code`, its
/// pattern digits only and its `flags` as given.
fn definition_with_flags(form_id: &str, flags: Value) -> Value {
    let mut field = text_field("^[0-9]+$", "regex", "both");
    field["rules"][0]["params"]["flags"] = flags;
    definition_holding(form_id, field)
}

/// `definition_holding(form_id, …)` with `code`'s keyword pattern as given.
fn definition_with_keyword(form_id: &str, pattern: &str) -> Value {
    definition_holding(form_id, text_field(pattern, "keyword", "both"))
}

/// The one detail at `path`, which must be `code` for `rule` — and nothing
/// else in the answer, so a refusal said twice or beside a pattern refusal is
/// red (#735 AC9, #736 AC10).
fn only_refusal(body: &Value, path: &str, code: &str, rule: &str) {
    refusal_at(body, path, code, rule);
    let details = body["error"]["details"].as_array().expect("details");
    assert_eq!(details.len(), 1, "one detail in all; body {body}");
}

/// **#735 AC8 and AC13, at create, update and publish.** Each non-string
/// `flags` is `RULE_PARAM_INVALID` at its own path, and nothing else. Publish
/// re-checks the stored draft (D-67), and a refused publish leaves a draft.
#[tokio::test]
async fn a_non_string_flags_is_refused_at_create_update_and_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (kind, flags) in non_string_flags() {
        let key = format!("flags-{kind}");

        let created = app
            .send(
                Method::POST,
                "/api/v1/rad/forms",
                Some(&token),
                Some(json!({
                    "formKey": key,
                    "title": "Flags",
                    "definition": definition_with_flags(&key, flags.clone()),
                })),
            )
            .await;
        assert_eq!(
            created.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "create, {kind}: body {}",
            created.body
        );
        only_refusal(&created.body, FLAGS_PATH, "RULE_PARAM_INVALID", "regex");

        let id =
            id_of(&create_form(&app, &token, &key, definition_with_keyword(&key, "^a$")).await);
        let updated = app
            .send(
                Method::PUT,
                &format!("/api/v1/rad/forms/{id}"),
                Some(&token),
                Some(json!({ "definition": definition_with_flags(&key, flags.clone()) })),
            )
            .await;
        assert_eq!(
            updated.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "update, {kind}: body {}",
            updated.body
        );
        only_refusal(&updated.body, FLAGS_PATH, "RULE_PARAM_INVALID", "regex");

        store_behind_the_api(&app, id, &definition_with_flags(&key, flags.clone())).await;
        let published = app
            .send(
                Method::POST,
                &format!("/api/v1/rad/forms/{id}/publish"),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(
            published.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "publish, {kind}: body {}",
            published.body
        );
        only_refusal(&published.body, FLAGS_PATH, "RULE_PARAM_INVALID", "regex");

        let status: String = sqlx::query_scalar("SELECT status FROM rad_forms WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the form is queryable");
        assert_eq!(status, "DRAFT", "{kind}: a refused publish leaves a draft");
    }
}

/// **#735 AC9, the second subject**: an absent `flags` and `""` store and
/// publish, as does a string of the letters the server reads.
///
/// **#944 criterion 1**: `i`, `m` and `s` in any order, each at most once,
/// create, update and publish.
#[tokio::test]
async fn an_absent_or_string_flags_stores_and_publishes() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (name, definition) in [
        (
            "flags-absent",
            definition_holding("flags-absent", text_field("^[0-9]+$", "regex", "both")),
        ),
        (
            "flags-empty",
            definition_with_flags("flags-empty", json!("")),
        ),
        (
            "flags-ims",
            definition_with_flags("flags-ims", json!("ims")),
        ),
        ("flags-i", definition_with_flags("flags-i", json!("i"))),
        ("flags-ms", definition_with_flags("flags-ms", json!("ms"))),
        (
            "flags-sim",
            definition_with_flags("flags-sim", json!("sim")),
        ),
    ] {
        let id = id_of(&create_form(&app, &token, name, definition.clone()).await);
        let updated = app
            .send(
                Method::PUT,
                &format!("/api/v1/rad/forms/{id}"),
                Some(&token),
                Some(json!({ "definition": definition })),
            )
            .await;
        assert_eq!(
            updated.status,
            StatusCode::OK,
            "{name}: body {}",
            updated.body
        );
        let published = app
            .send(
                Method::POST,
                &format!("/api/v1/rad/forms/{id}/publish"),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(
            published.status,
            StatusCode::OK,
            "{name}: body {}",
            published.body
        );
    }
}

/// **#944 criteria 2–5 and 8, at create, update and publish.** A string
/// `flags` holding any character but `i`, `m` and `s`, or one of them twice,
/// is `RULE_PARAM_INVALID` at its own path and nothing else, its message
/// naming the character. A draft stored with it behind the API reads back
/// unchanged; an update leaving it and its publish are refused; fixing it
/// stores and publishes.
#[tokio::test]
async fn a_string_flags_outside_i_m_and_s_is_refused_at_create_update_and_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // (flags, the character its message names)
    for (index, (flags, named)) in [
        ("u", "'u'"),
        ("g", "'g'"),
        ("y", "'y'"),
        ("d", "'d'"),
        ("v", "'v'"),
        ("I", "'I'"),
        (" ", "' '"),
        ("é", "'é'"),
        ("ii", "'i'"),
        ("imm", "'m'"),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("string-flags-{index}");
        let refused = definition_with_flags(&key, json!(flags));
        let expect_refusal = |step: &str, response: &common::TestResponse| {
            assert_eq!(
                response.status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{step}, {flags:?}: body {}",
                response.body
            );
            only_refusal(&response.body, FLAGS_PATH, "RULE_PARAM_INVALID", "regex");
            let message = response.body["error"]["details"][0]["message"]
                .as_str()
                .unwrap_or_default();
            assert!(
                message.contains(named)
                    && message.contains("use only the letters i, m and s, each once"),
                "{step}, {flags:?}: {message}"
            );
        };

        let created = post_form(&app, &token, &key, refused.clone()).await;
        expect_refusal("create", &created);

        let id =
            id_of(&create_form(&app, &token, &key, definition_with_keyword(&key, "^a$")).await);
        let form = format!("/api/v1/rad/forms/{id}");
        let put = |definition: &Value| {
            app.send(
                Method::PUT,
                &form,
                Some(&token),
                Some(json!({ "definition": definition })),
            )
        };
        expect_refusal("update", &put(&refused).await);

        store_behind_the_api(&app, id, &refused).await;
        let read = app.send(Method::GET, &form, Some(&token), None).await;
        assert_eq!(read.status, StatusCode::OK, "{flags:?}: body {}", read.body);
        assert_eq!(read.body["data"]["definition"], refused, "{flags:?}");

        expect_refusal("update leaving it", &put(&refused).await);
        let publish = format!("{form}/publish");
        let published = app.send(Method::POST, &publish, Some(&token), None).await;
        expect_refusal("publish", &published);

        let fixed = put(&definition_with_flags(&key, json!("i"))).await;
        assert_eq!(
            fixed.status,
            StatusCode::OK,
            "{flags:?}: body {}",
            fixed.body
        );
        let published = app.send(Method::POST, &publish, Some(&token), None).await;
        assert_eq!(
            published.status,
            StatusCode::OK,
            "{flags:?}: body {}",
            published.body
        );
    }
}

/// **#736 AC10 and AC13, at create, update and publish.** An empty keyword
/// pattern is `RULE_PARAM_MISSING` at the keyword's path, once.
#[tokio::test]
async fn an_empty_keyword_pattern_is_refused_at_create_update_and_publish() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let key = "keyword-empty";

    let created = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(&token),
            Some(json!({
                "formKey": key,
                "title": "Keyword",
                "definition": definition_with_keyword(key, ""),
            })),
        )
        .await;
    assert_eq!(
        created.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "create: body {}",
        created.body
    );
    only_refusal(&created.body, KEYWORD_PATH, "RULE_PARAM_MISSING", "pattern");

    let id = id_of(&create_form(&app, &token, key, definition_with_keyword(key, "^a$")).await);
    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/forms/{id}"),
            Some(&token),
            Some(json!({ "definition": definition_with_keyword(key, "") })),
        )
        .await;
    assert_eq!(
        updated.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "update: body {}",
        updated.body
    );
    only_refusal(&updated.body, KEYWORD_PATH, "RULE_PARAM_MISSING", "pattern");

    store_behind_the_api(&app, id, &definition_with_keyword(key, "")).await;
    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(
        published.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "publish: body {}",
        published.body
    );
    only_refusal(
        &published.body,
        KEYWORD_PATH,
        "RULE_PARAM_MISSING",
        "pattern",
    );

    let status: String = sqlx::query_scalar("SELECT status FROM rad_forms WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the form is queryable");
    assert_eq!(status, "DRAFT", "a refused publish leaves a draft");
}

/// A document of a new type bound to `form`, created with `code` and
/// submitted; the two statuses are returned.
async fn submit_code(
    app: &TestApp,
    token: &str,
    type_id: Uuid,
    code: &str,
) -> (StatusCode, Option<StatusCode>, Value) {
    let draft = app
        .send(
            Method::POST,
            "/api/v1/documents",
            Some(token),
            Some(json!({"documentTypeId": type_id, "title": code, "formData": {"code": code}})),
        )
        .await;
    if draft.status != StatusCode::CREATED {
        return (draft.status, None, draft.body);
    }

    let document = id_of(&draft.body["data"]);
    let submitted = app
        .send(
            Method::POST,
            &format!("/api/v1/documents/{document}/submission"),
            Some(token),
            None,
        )
        .await;
    (draft.status, Some(submitted.status), submitted.body)
}

/// A document type named `type_code`, bound to `form`, with a numbering rule.
async fn type_bound_to(app: &TestApp, token: &str, form: Uuid, type_code: &str) -> Uuid {
    let created = app
        .send(
            Method::POST,
            "/api/v1/document-types",
            Some(token),
            Some(json!({"typeCode": type_code, "name": type_code, "formId": form})),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "body {}", created.body);
    let type_id = id_of(&created.body["data"]);

    let rule = app
        .send(
            Method::PUT,
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(token),
            Some(json!({
                "ruleTemplate": format!("{type_code}-{{year}}-{{sequence}}"),
                "sequenceScope": "YEAR",
                "gapPolicy": "GAPLESS",
            })),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "body {}", rule.body);
    type_id
}

/// **#735 and #736 AC11, and #944 criterion 9: a published revision of any
/// of these shapes is unchanged.**
/// It is read back as stored and still takes documents as submit read it
/// before: `flags: true` is the flags `"true"`, so the digits pattern still
/// refuses letters, and an empty keyword accepts every value. Its next
/// revision carrying the shape is refused, and a copy meets the refusal at
/// publish.
///
/// **Green on `main` by design** for the reads and the documents; the
/// revision carrying the shape and the copy's publish are the halves that
/// change.
#[tokio::test]
async fn a_published_revision_of_either_shape_works_and_its_next_revision_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let cases = [
        (
            "flags-live",
            "FLAGSLIVE",
            definition_with_flags("flags-live", json!(true)),
            FLAGS_PATH,
            "RULE_PARAM_INVALID",
            "regex",
            // Letters are still refused: `"true"` holds none of `i`, `m`, `s`.
            Some(StatusCode::UNPROCESSABLE_ENTITY),
        ),
        // #944 criterion 9: `u` and a repeat are dropped at submit as before,
        // so digits pass and letters are refused.
        (
            "flags-u-live",
            "FLAGSULIVE",
            definition_with_flags("flags-u-live", json!("u")),
            FLAGS_PATH,
            "RULE_PARAM_INVALID",
            "regex",
            Some(StatusCode::UNPROCESSABLE_ENTITY),
        ),
        (
            "flags-ii-live",
            "FLAGSIILIVE",
            definition_with_flags("flags-ii-live", json!("ii")),
            FLAGS_PATH,
            "RULE_PARAM_INVALID",
            "regex",
            Some(StatusCode::UNPROCESSABLE_ENTITY),
        ),
        (
            "keyword-live",
            "KEYWORDLIVE",
            definition_with_keyword("keyword-live", ""),
            KEYWORD_PATH,
            "RULE_PARAM_MISSING",
            "pattern",
            // An empty pattern matches everything, as before.
            None,
        ),
    ];

    for (key, type_code, shape, path, code, rule, letters_refused) in cases {
        let corrected = definition_holding(key, text_field("^[0-9]+$", "regex", "both"));
        let form = id_of(&create_form(&app, &token, key, corrected.clone()).await);
        let published = app
            .send(
                Method::POST,
                &format!("/api/v1/rad/forms/{form}/publish"),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(
            published.status,
            StatusCode::OK,
            "{key}: body {}",
            published.body
        );
        store_behind_the_api(&app, form, &shape).await;

        let read = app
            .send(
                Method::GET,
                &format!("/api/v1/rad/forms/{form}"),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(read.status, StatusCode::OK, "{key}: body {}", read.body);
        assert_eq!(read.body["data"]["definition"], shape, "{key}");

        let type_id = type_bound_to(&app, &token, form, type_code).await;

        let (created, submitted, body) = submit_code(&app, &token, type_id, "123").await;
        assert_eq!(created, StatusCode::CREATED, "{key}, digits: body {body}");
        assert_eq!(
            submitted,
            Some(StatusCode::OK),
            "{key}, digits: body {body}"
        );
        assert_eq!(body["data"]["status"], "SUBMITTED", "{key}");

        let (created, submitted, body) = submit_code(&app, &token, type_id, "abc").await;
        match letters_refused {
            Some(refused) => assert_eq!(created, refused, "{key}, letters: body {body}"),
            None => {
                assert_eq!(created, StatusCode::CREATED, "{key}, letters: body {body}");
                assert_eq!(
                    submitted,
                    Some(StatusCode::OK),
                    "{key}, letters: body {body}"
                );
            }
        }

        let revisions = format!("/api/v1/rad/forms/{form}/revisions");
        let carrying = app
            .send(
                Method::POST,
                &revisions,
                Some(&token),
                Some(json!({ "definition": shape })),
            )
            .await;
        assert_eq!(
            carrying.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{key}: body {}",
            carrying.body
        );
        only_refusal(&carrying.body, path, code, rule);

        let copied = app
            .send(
                Method::POST,
                &revisions,
                Some(&token),
                Some(json!({ "title": "Copied" })),
            )
            .await;
        assert_eq!(
            copied.status,
            StatusCode::CREATED,
            "{key}: body {}",
            copied.body
        );
        let copy = id_of(&copied.body["data"]);

        let republished = app
            .send(
                Method::POST,
                &format!("/api/v1/rad/forms/{copy}/publish"),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(
            republished.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{key}: the copy is checked where it would go live; body {}",
            republished.body
        );
        only_refusal(&republished.body, path, code, rule);
    }
}

/// **[#944] criteria 9 and 11, where the letters change a verdict.** The
/// builder's published cases hold `u` and `ii` over a digits pattern, which
/// no case-folding reaches, so submit honouring a letter it dropped before,
/// or dropping one it honoured, passed them. Here the pattern is `^abc$` and
/// the value `ABC`: submit honours `i` given twice as `i`, and drops `I`
/// and `u`, exactly as before the save refused them. Each revision is
/// published clean and rewritten behind the API, as one stored before
/// Registry 1.9.0 would be.
///
/// **Seen red, 2026-12-11**: with `compile_pattern` reading `I` as `i`, at
/// `I`.
///
/// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
#[tokio::test]
async fn a_published_revision_s_refused_flags_decide_letter_case_as_before() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // (form key, type code, stored flags, whether `ABC` is accepted)
    for (key, type_code, flags, upper_accepted) in [
        ("case-upper-i", "CASEUPPERI", "I", false),
        ("case-u", "CASEU", "u", false),
        ("case-ii", "CASEII", "ii", true),
    ] {
        let mut field = text_field("^abc$", "regex", "both");
        let clean = definition_holding(key, field.clone());
        let form = id_of(&create_form(&app, &token, key, clean).await);
        let published = app
            .send(
                Method::POST,
                &format!("/api/v1/rad/forms/{form}/publish"),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(
            published.status,
            StatusCode::OK,
            "{key}: {}",
            published.body
        );

        field["rules"][0]["params"]["flags"] = json!(flags);
        store_behind_the_api(&app, form, &definition_holding(key, field)).await;
        let type_id = type_bound_to(&app, &token, form, type_code).await;

        let (created, submitted, body) = submit_code(&app, &token, type_id, "abc").await;
        assert_eq!(
            (created, submitted),
            (StatusCode::CREATED, Some(StatusCode::OK)),
            "{flags:?}, `abc`: body {body}"
        );

        let (created, submitted, body) = submit_code(&app, &token, type_id, "ABC").await;
        if upper_accepted {
            assert_eq!(
                (created, submitted),
                (StatusCode::CREATED, Some(StatusCode::OK)),
                "{flags:?} reads `i`, so `ABC` passes: body {body}"
            );
        } else {
            assert_eq!(
                created,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{flags:?} reads no `i`, so `ABC` is refused: body {body}"
            );
        }
    }
}

// -- The row 24 server-half `test-engineer` campaign (#735, #736) -------------

/// A `regex` rule on digits, in `scope`, with `flags` as given.
fn regex_rule(scope: &str, flags: Value) -> Value {
    json!({
        "rule": "regex", "scope": scope,
        "params": {"pattern": "^[0-9]+$", "flags": flags}, "message": "No.",
    })
}

/// `field` under another `key` (and `id`), so one definition can hold several.
fn keyed_as(mut field: Value, key: &str) -> Value {
    field["id"] = json!(key);
    field["key"] = json!(key);
    field
}

/// **#735 AC8: the refusal reads neither the rule's `scope` nor its place.** A
/// `client`-scoped rule still runs in the browser, which throws on the flags,
/// and a `server`-scoped one is read by `js_string` at submit; AC8 refuses any
/// `regex` rule's non-string `flags`. Each detail names its own rule's index,
/// behind a rule that is not a `regex`.
///
/// **Seen red, 2026-11-05**, each mutant alone: `check_regex_flags` called only
/// for a rule whose `scope` is `"both"` (no detail at all, `201`); and its path
/// written with `rules.0` for `rules.{index}` (both details at `rules.0`).
/// Every other test of the refusal uses one `both`-scoped rule at index 0, and
/// stayed green under both.
#[tokio::test]
async fn a_non_string_flags_is_refused_in_either_scope_at_its_own_rule_index() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut field = text_field("^[0-9]+$", "regex", "both");
    field["rules"] = json!([
        {"rule": "oneOf", "scope": "both", "params": {"values": ["1"]}, "message": "No."},
        regex_rule("client", json!(true)),
        regex_rule("server", json!(5)),
    ]);
    let response = post_form(
        &app,
        &token,
        "flags-scoped",
        definition_holding("flags-scoped", field),
    )
    .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    for index in [1, 2] {
        refusal_at(
            &response.body,
            &format!("definition.components.0.rules.{index}.params.flags"),
            "RULE_PARAM_INVALID",
            "regex",
        );
    }
    let details = response.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(
        details.len(),
        2,
        "two details in all; body {}",
        response.body
    );
}

/// **#735 AC8 and #736 AC10, wherever a component can stand, in one answer.**
/// A `flags` in a fieldset and in a tab, an empty keyword in a column, and both
/// defects on one data grid row field: five details, each once at its own
/// path, none of them a pattern refusal beside it.
///
/// **Seen red, 2026-11-05**: the empty-keyword branch of `check_patterns`
/// disabled (`if false && pattern.is_empty()`) leaves three details, with none
/// at the column's or the row's `validation.pattern`.
#[tokio::test]
async fn both_defects_inside_layouts_and_a_row_are_each_reported_once_in_one_answer() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let flagged = |key: &str, flags: Value| {
        let mut field = keyed_as(text_field("^[0-9]+$", "regex", "both"), key);
        field["rules"][0]["params"]["flags"] = flags;
        field
    };
    let mut row = keyed_as(text_field("", "keyword", "both"), "line");
    row["rules"] = json!([regex_rule("both", json!(["i"]))]);

    let definition = json!({
        "formId": "flags-everywhere", "version": "2.0.1", "title": "Everywhere",
        "components": [
            {"id": "panel", "role": "layout", "type": "fieldset",
             "components": [flagged("in_panel", json!(true))]},
            {"id": "cols", "role": "layout", "type": "columns",
             "columns": [{"components": [
                 keyed_as(text_field("", "keyword", "both"), "in_column"),
             ]}]},
            {"id": "tabs", "role": "layout", "type": "tabs",
             "tabs": [{"title": "One", "components": [flagged("in_tab", json!(null))]}]},
            in_a_row(row),
        ],
    });
    let response = post_form(&app, &token, "flags-everywhere", definition).await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    for (path, code, rule) in [
        (
            "definition.components.0.components.0.rules.0.params.flags",
            "RULE_PARAM_INVALID",
            "regex",
        ),
        (
            "definition.components.1.columns.0.components.0.validation.pattern",
            "RULE_PARAM_MISSING",
            "pattern",
        ),
        (
            "definition.components.2.tabs.0.components.0.rules.0.params.flags",
            "RULE_PARAM_INVALID",
            "regex",
        ),
        (
            "definition.components.3.components.0.rules.0.params.flags",
            "RULE_PARAM_INVALID",
            "regex",
        ),
        (
            "definition.components.3.components.0.validation.pattern",
            "RULE_PARAM_MISSING",
            "pattern",
        ),
    ] {
        refusal_at(&response.body, path, code, rule);
    }
    let details = response.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(
        details.len(),
        5,
        "five details in all; body {}",
        response.body
    );
}

/// **#735 AC11: a published revision's non-string `flags` is still read as
/// before**, as its JavaScript string. `["i"]` is `"i"` to `js_string` and to
/// the browser's `String(...)`, so the rule is case-insensitive on both sides
/// and `ABC` passes a lowercase pattern at create and submit.
///
/// The AC11 test above pins `flags: true`, which reads as no flags whether
/// submit reads it as `"true"` or as `""`; this one tells the two apart.
///
/// **Seen red, 2026-11-05**: `registry_rule`'s `regex` reading `flags` through
/// `Value::as_str` (a non-string as `""`) refuses `ABC` with a `422` at create.
#[tokio::test]
async fn a_published_revision_reads_a_list_flags_as_its_javascript_string() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let key = "flags-list-live";

    let corrected = definition_holding(key, text_field("^[a-z]+$", "regex", "both"));
    let form = id_of(&create_form(&app, &token, key, corrected).await);
    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{form}/publish"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "body {}", published.body);

    let mut code = text_field("^[a-z]+$", "regex", "both");
    code["rules"][0]["params"]["flags"] = json!(["i"]);
    store_behind_the_api(&app, form, &definition_holding(key, code)).await;
    let type_id = type_bound_to(&app, &token, form, "FLAGSLIST").await;

    let (created, submitted, body) = submit_code(&app, &token, type_id, "ABC").await;
    assert_eq!(created, StatusCode::CREATED, "upper case: body {body}");
    assert_eq!(submitted, Some(StatusCode::OK), "upper case: body {body}");

    let (created, _, body) = submit_code(&app, &token, type_id, "123").await;
    assert_eq!(
        created,
        StatusCode::UNPROCESSABLE_ENTITY,
        "digits: body {body}"
    );
}
