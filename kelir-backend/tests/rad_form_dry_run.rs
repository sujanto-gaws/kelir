//! `?dryRun=true` on the three form writes: create, update and new revision
//! (FR-API-009, [#1140], Kelir Studio's K5).
//!
//! A dry run runs the write's own save path and rolls it back. Where the save
//! would be refused it answers that refusal, status and details alike; where it
//! would succeed it answers 200 `{valid, publishable, publishDetails}`, the
//! last being what `POST /forms/{id}/publish` would refuse the saved revision
//! for. Nothing is stored, audited or numbered. `workflow_definition_dry_run.rs`
//! holds the same for workflows.
//!
//! [#1140]: https://github.com/sujanto-gaws/kelir/issues/1140

mod common;

use axum::http::{Method, StatusCode};
use common::definition_fixtures::{
    assert_documented, assert_same_refusal, caller_holding, dry, ledger, post, put, reported,
    row_text, three_writes, unapproved_form,
};
use common::TestApp;
use serde_json::{json, Value};
use uuid::Uuid;

const FORMS: &str = "/api/v1/rad/forms";

fn valid_form(key: &str) -> Value {
    json!({
        "formId": key, "version": "2.0.1",
        "components": [{
            "id": "amount", "role": "data", "type": "number", "key": "amount",
            "label": "Amount", "validation": {"type": "number"}
        }]
    })
}

/// A form a save stores and a publish refuses: its `calculate` reads the
/// whole record (`engine::computed_path_errors`, D-137 B).
fn whole_record_form(key: &str) -> Value {
    let mut definition = valid_form(key);
    definition["components"]
        .as_array_mut()
        .expect("components")
        .push(json!({
            "id": "t", "role": "data", "type": "number", "key": "t", "label": "T",
            "validation": {"type": "number"},
            "calculate": {"+": [{"var": null}, 1]}
        }));
    definition
}

fn body(key: &str, definition: Value) -> Value {
    json!({ "formKey": key, "title": key, "definition": definition })
}

fn id_of(response: &common::TestResponse) -> Uuid {
    assert!(response.status.is_success(), "{}", response.body);
    response.body["data"]["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

async fn draft(app: &TestApp, token: &str, key: &str, definition: Value) -> Uuid {
    id_of(&app.post(FORMS, Some(token), body(key, definition)).await)
}

async fn publish(app: &TestApp, token: &str, id: Uuid) -> common::TestResponse {
    app.post(&format!("{FORMS}/{id}/publish"), Some(token), json!({}))
        .await
}

/// **Criterion 2: every refusal answers the same with and without the flag.**
/// `rad_jfss_fixtures.rs`'s refused definition, sent to all three writes, and
/// the refusals that are not about the definition: a key that exists (409), a
/// published revision edited (422 `NOT_A_DRAFT`), an id that names nothing
/// (404), a blank title (422 `REQUIRED`).
///
/// **Seen red** with `validate_create_form` skipped under a dry run: the dry
/// run answered 200 to the unapproved definition the write refused 422.
#[tokio::test]
async fn every_refusal_answers_the_same_with_and_without_dry_run() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let draft_id = draft(&app, &token, "fx_draft", valid_form("fx_draft")).await;
    let live_id = draft(&app, &token, "fx_live", valid_form("fx_live")).await;
    assert_eq!(publish(&app, &token, live_id).await.status, StatusCode::OK);
    let nothing = Uuid::now_v7();

    let unapproved = json!({ "definition": unapproved_form() });
    let mut cases = three_writes(
        FORMS,
        body("fx_new", unapproved_form()),
        draft_id,
        unapproved,
    )
    .to_vec();
    let blank = json!({ "formKey": "b", "title": "\u{200B}", "definition": valid_form("b") });
    cases.extend([
        post(FORMS, body("fx_draft", valid_form("x"))),
        put(format!("{FORMS}/{live_id}"), json!({ "title": "Renamed" })),
        put(format!("{FORMS}/{nothing}"), json!({ "title": "T" })),
        post(format!("{FORMS}/{nothing}/revisions"), json!({})),
        post(FORMS, blank),
    ]);

    let mut statuses = Vec::new();
    for (method, uri, request) in cases {
        let case = format!("{method} {uri}");
        let refused = assert_same_refusal(&app, &token, method, &uri, request, &case).await;
        statuses.push(refused.status.as_u16());
    }
    assert_eq!(statuses, [422, 422, 422, 409, 422, 404, 404, 422]);
}

/// **Criterion 3 and the update and revision halves: a dry run stores nothing,
/// audits nothing, numbers nothing, and leaves the revision it read
/// byte-identical.**
///
/// **Seen red** with `transaction.rollback()` in `checked` made a `commit()`:
/// the create's dry run added a `rad_forms` row.
#[tokio::test]
async fn a_dry_run_of_each_write_stores_nothing_and_changes_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let draft_id = draft(&app, &token, "fx_kept", valid_form("fx_kept")).await;
    let live_id = draft(&app, &token, "fx_kept_live", valid_form("fx_kept_live")).await;
    assert_eq!(publish(&app, &token, live_id).await.status, StatusCode::OK);

    let draft_row = row_text(&app, "rad_forms", draft_id).await;
    let live_row = row_text(&app, "rad_forms", live_id).await;
    let before = ledger(&app).await;

    let checks = [
        app.post(
            &dry(FORMS),
            Some(&token),
            body("fx_unborn", valid_form("u")),
        )
        .await,
        app.put(
            &dry(&format!("{FORMS}/{draft_id}")),
            Some(&token),
            json!({ "title": "Renamed", "definition": valid_form("changed") }),
        )
        .await,
        app.post(
            &dry(&format!("{FORMS}/{live_id}/revisions")),
            Some(&token),
            json!({ "title": "Next" }),
        )
        .await,
    ];
    for (index, check) in checks.iter().enumerate() {
        assert!(reported(check, &format!("write {index}")).is_empty());
    }

    assert_eq!(ledger(&app).await, before, "a dry run wrote");
    assert_eq!(row_text(&app, "rad_forms", draft_id).await, draft_row);
    assert_eq!(row_text(&app, "rad_forms", live_id).await, live_row);

    // The revision counter: the real revision after the dry one is 2, not 3.
    let next = app
        .post(
            &format!("{FORMS}/{live_id}/revisions"),
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(next.status, StatusCode::CREATED, "{}", next.body);
    assert_eq!(next.body["data"]["revision"], 2, "{}", next.body);

    // And the flag absent or `false` is the write as it was.
    let written = app
        .post(
            &format!("{FORMS}?dryRun=false"),
            Some(&token),
            body("fx_false", valid_form("f")),
        )
        .await;
    assert_eq!(written.status, StatusCode::CREATED, "{}", written.body);
    assert_eq!(written.body["data"]["formKey"], "fx_false");
}

/// **A value other than `true` or `false` is refused as a bad query value is,
/// and writes nothing.**
#[tokio::test]
async fn a_dry_run_flag_that_is_not_true_or_false_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let before = ledger(&app).await;

    for query in [
        "dryRun=yes",
        "dryRun=TRUE",
        "dryRun=",
        "dryRun=true&dryRun=false",
    ] {
        app.post(
            &format!("{FORMS}?{query}"),
            Some(&token),
            body("fx_bad", valid_form("b")),
        )
        .await
        .assert_refused_at("dryRun", "INVALID_TYPE");
    }
    assert_eq!(ledger(&app).await, before);
}

/// **Criterion 4: the write's own permission, not a weaker one.** A caller who
/// may read forms gets 403 on each write's dry run as on the write.
///
/// **Seen red** with `create_revision`'s `FORM_CREATE` skipped under a dry
/// run: the reader's dry run answered 200 where the write answered 403.
#[tokio::test]
async fn a_dry_run_needs_the_writes_own_permission() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let id = draft(&app, &token, "fx_guarded", valid_form("fx_guarded")).await;

    let reader = caller_holding(&app, false, &["rad:form:read"]).await;

    let edit = json!({ "title": "R" });
    for (method, uri, request) in three_writes(FORMS, body("fx_reader", valid_form("r")), id, edit)
    {
        let refused = assert_same_refusal(&app, &reader, method, &uri, request, &uri).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{uri}");
    }

    // The read the role grants works, so the 403s are the write's.
    let read = app.get(&format!("{FORMS}/{id}"), Some(&reader)).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
}

/// **Another tenant's form is 404 to a dry run, as to the write.**
#[tokio::test]
async fn another_tenants_form_is_not_found_by_a_dry_run() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;
    let id = draft(&app, &token, "fx_theirs", valid_form("fx_theirs")).await;

    let outsider = caller_holding(
        &app,
        true,
        &["rad:form:create", "rad:form:update", "rad:form:read"],
    )
    .await;

    for (method, uri) in [
        (Method::PUT, format!("{FORMS}/{id}")),
        (Method::POST, format!("{FORMS}/{id}/revisions")),
    ] {
        let refused =
            assert_same_refusal(&app, &outsider, method, &uri, json!({ "title": "X" }), &uri).await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{uri}");
    }
}

/// **The publish-only check, reported: `publishDetails` is the publish
/// route's own 422 for a draft holding the same definition**, from each of the
/// three writes.
///
/// **Seen red** with `checked` reporting `DryRunReport::new(vec![])`: the dry
/// run said `publishable: true` and the publish refused it.
#[tokio::test]
async fn a_computed_path_is_reported_as_the_publish_refuses_it() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let stored = draft(&app, &token, "fx_whole", whole_record_form("fx_whole")).await;
    let refused = publish(&app, &token, stored).await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    let expected = refused.body["error"]["details"].clone();
    assert_eq!(
        expected[0]["code"], "EXPRESSION_PATH_COMPUTED",
        "{expected}"
    );

    let plain = draft(&app, &token, "fx_plain", valid_form("fx_plain")).await;
    let definition = whole_record_form("fx_whole");
    let edit = json!({ "definition": definition });
    for (method, uri, request) in three_writes(FORMS, body("fx_whole_2", definition), plain, edit) {
        let checked = app
            .send(method, &dry(&uri), Some(&token), Some(request))
            .await;
        assert_eq!(json!(reported(&checked, &uri)), expected, "{uri}");
        assert_eq!(checked.body["data"]["publishable"], false);
    }
}

/// **Criterion 5: the flag and its answer are in the document**, on all three.
#[test]
fn the_dry_run_is_documented_on_each_form_write() {
    assert_documented(&[
        ("post", "/api/v1/rad/forms"),
        ("put", "/api/v1/rad/forms/{id}"),
        ("post", "/api/v1/rad/forms/{id}/revisions"),
    ]);
}
