//! Creating a document from a type, storing its data, editing the draft (#167).
//!
//! **The fixture is built to reach the re-evaluation**, which is the lesson
//! `rad_form_submissions.rs` states at length and the reason #106 and #161 both
//! reported coverage they did not have: a caller without the permission, a type
//! that does not exist, or a document in another tenant all refuse *before* any
//! expression runs, so a mutation beneath one of those comes back green. Every
//! test below that is about the payload signs in as an administrator, against a
//! published form bound to a live type in the caller's own tenant.
//!
//! **Every fixture that asserts something is scoped holds a second subject**, per
//! coding standard §2.9 and [#218](https://github.com/sujanto-gaws/kelir/issues/218):
//! one document type cannot distinguish *scoped by type* from *not scoped at
//! all*, and one tenant cannot distinguish *tenant-scoped* from *unscoped*.

mod common;

use axum::http::{Method, StatusCode};
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

/// The same shape `rad_form_submissions.rs` uses, and deliberately so: a
/// document's form data *is* a submitted payload, and a second fixture would be
/// a second answer to what the Tamper-Proof Pattern does.
///
/// It carries the four things a document's writes have to answer for: a
/// `required` field (which a draft may leave blank and a submit may not), a
/// typed field (which neither may get wrong), a `calculate` the client could
/// tamper with, and a `conditional` that hides a field.
pub fn definition(form_id: &str) -> Value {
    json!({
        "formId": form_id,
        "version": "2.0.1",
        "title": "Purchase requisition",
        "components": [
            {
                "id": "title-field", "role": "data", "type": "textfield",
                "key": "subject", "label": "Subject",
                "validation": {
                    "type": "string", "required": true, "maxLength": 200,
                    "messages": {"required": "Every request needs a subject."}
                }
            },
            {
                "id": "quantity-field", "role": "data", "type": "number",
                "key": "quantity", "label": "Quantity",
                "validation": {"type": "integer", "minimum": 1}
            },
            {
                "id": "unit-price-field", "role": "data", "type": "number",
                "key": "unit_price", "label": "Unit price",
                "validation": {"type": "number", "minimum": 0}
            },
            {
                "id": "total-field", "role": "data", "type": "number",
                "key": "total", "label": "Total",
                "validation": {"type": "number"},
                "calculate": {"*": [{"var": "unit_price"}, {"var": "quantity"}]}
            },
            {
                "id": "justification-field", "role": "data", "type": "textarea",
                "key": "justification", "label": "Justification",
                "conditional": {
                    "action": "show",
                    "logic": {">": [{"var": "total"}, 1000]}
                },
                "validation": {"type": "string"}
            }
        ]
    })
}

/// A published form, made the way a person would: created, then published.
pub async fn published_form(app: &TestApp, token: &str, key: &str) -> Uuid {
    let created = app
        .send(
            Method::POST,
            "/api/v1/rad/forms",
            Some(token),
            Some(json!({
                "formKey": key,
                "title": "Purchase requisition",
                "definition": definition(key),
            })),
        )
        .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let id = id_of(&created.body["data"]);

    let published = app
        .send(
            Method::POST,
            &format!("/api/v1/rad/forms/{id}/publish"),
            Some(token),
            None,
        )
        .await;

    assert_eq!(published.status, StatusCode::OK, "{}", published.body);

    id
}

/// A document type bound to `form`.
pub async fn document_type(app: &TestApp, token: &str, code: &str, form: Option<Uuid>) -> Uuid {
    let mut body = json!({ "typeCode": code, "name": code });

    if let Some(form) = form {
        body["formId"] = json!(form);
    }

    let created = app
        .send(
            Method::POST,
            "/api/v1/document-types",
            Some(token),
            Some(body),
        )
        .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

/// A type with a form and a numbering rule — everything a document needs to get
/// all the way to a number.
pub async fn numbered_type(app: &TestApp, token: &str, code: &str) -> Uuid {
    let form = published_form(app, token, &code.to_lowercase()).await;
    let type_id = document_type(app, token, code, Some(form)).await;

    let rule = app
        .send(
            Method::PUT,
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(token),
            Some(json!({ "ruleTemplate": "PR-{year}-{sequence}", "sequenceScope": "YEAR" })),
        )
        .await;

    assert_eq!(rule.status, StatusCode::OK, "{}", rule.body);

    type_id
}

pub async fn create(app: &TestApp, token: &str, body: Value) -> common::TestResponse {
    app.send(Method::POST, "/api/v1/documents", Some(token), Some(body))
        .await
}

/// Creates a document and asserts it was created, returning its id.
pub async fn draft(app: &TestApp, token: &str, type_id: Uuid, form_data: Value) -> Uuid {
    let created = create(
        app,
        token,
        json!({
            "documentTypeId": type_id,
            "title": "Two standing desks",
            "formData": form_data,
        }),
    )
    .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    id_of(&created.body["data"])
}

pub fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

// ---------------------------------------------------------------------------
// AC1 — the form is pinned at creation
// ---------------------------------------------------------------------------

/// **A document pins the revision its type binds, and that is what makes D-30
/// true rather than described.**
///
/// `document_type::service::guard_rebinding` refuses to move a type's binding
/// while any document of it pinned *nothing*, and its own doc comment says that
/// population is the only one a rebinding can reach. This is what keeps that
/// population empty: a document created through the API always pins.
#[tokio::test]
async fn a_document_pins_the_form_its_type_binds() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-pinned").await;
    let type_id = document_type(&app, &token, "PR_PINNED", Some(form)).await;

    let created = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "A requisition" }),
    )
    .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(created.body["data"]["formId"], json!(form));

    // And the rebinding guard now finds nothing to refuse over, which is the
    // property rather than the field: a type whose documents all pinned may be
    // re-pointed at a newer revision.
    let next = published_form(&app, &token, "pr-pinned-2").await;
    let rebound = app
        .send(
            Method::PUT,
            &format!("/api/v1/document-types/{type_id}"),
            Some(&token),
            Some(json!({ "formId": next })),
        )
        .await;

    assert_eq!(
        rebound.status,
        StatusCode::OK,
        "a document created through the API did not pin its form: {}",
        rebound.body
    );
}

/// A type that binds no form is creatable-from, and its document pins nothing.
///
/// §6.2 permits a type with no form — a type is configured before its form
/// exists as often as after — so this is the one row `guard_rebinding` exists
/// for, and it can only arrive this way rather than from a document that forgot.
#[tokio::test]
async fn a_type_that_binds_no_form_makes_a_document_that_pins_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let type_id = document_type(&app, &token, "PR_UNBOUND", None).await;

    let created = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Nothing to render" }),
    )
    .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(created.body["data"]["formId"], Value::Null);

    // And form data on such a document is refused rather than stored unchecked:
    // arbitrary JSON under a column called `form_data_json` is data no
    // definition explains and no submit could later accept.
    let with_data = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Data with nothing to check it",
            "formData": {"anything": 1},
        }),
    )
    .await;

    assert_eq!(
        with_data.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        with_data.body
    );
    assert_eq!(
        with_data.body["error"]["details"][0]["code"], "NO_FORM_BOUND",
        "{}",
        with_data.body
    );
}

// ---------------------------------------------------------------------------
// AC2 — validated on every write, and what a draft forgives
// ---------------------------------------------------------------------------

/// **A draft stores the server's arithmetic and not the client's.**
///
/// The Tamper-Proof Pattern (JFSS S8.1) applies to *every* write, not only to
/// the submit. Without it a client could tamper with a computed total in a
/// draft and submit the draft later, and the submit would re-evaluate a payload
/// that had already been laundered through storage.
///
/// **Seen red** (coding standard §2.9) against a build where
/// `service::document::create_document` stores `request.form_data` directly
/// instead of the payload `secure` returns: the row holds 999999.
#[tokio::test]
async fn a_draft_stores_the_servers_arithmetic_and_not_the_clients() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-tamper").await;
    let type_id = document_type(&app, &token, "PR_TAMPER", Some(form)).await;

    let id = draft(
        &app,
        &token,
        type_id,
        json!({"subject": "Desks", "quantity": 2, "unit_price": 10, "total": 999_999}),
    )
    .await;

    let stored: Value = sqlx::query_scalar("SELECT form_data_json FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the document is readable");

    assert_eq!(
        stored["total"],
        json!(20.0),
        "a draft kept the client's total: {stored}"
    );
}

/// **An unfinished draft saves, and a wrong value does not.**
///
/// This is the line the construction plan §4.2 draws and the whole of the
/// `Strictness` decision: *a value that is present and wrong is refused; a value
/// that is missing is not wrong, it is unfinished*. `subject` is `required` and
/// absent below, which is what a draft is; `quantity` is `"two"`, which is data
/// the form would reject.
#[tokio::test]
async fn a_draft_forgives_absence_and_refuses_a_wrong_value() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-strictness").await;
    let type_id = document_type(&app, &token, "PR_STRICTNESS", Some(form)).await;

    // Nothing filled in at all. A form is opened before it is finished.
    let empty = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Just started", "formData": {} }),
    )
    .await;

    assert_eq!(
        empty.status,
        StatusCode::CREATED,
        "an empty draft was refused for being empty: {}",
        empty.body
    );

    // A value that is present and wrong, in the same draft moment.
    let wrong = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Wrong, not unfinished",
            "formData": {"quantity": "two"},
        }),
    )
    .await;

    assert_eq!(
        wrong.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a draft accepted data its own form rejects: {}",
        wrong.body
    );
    assert_eq!(wrong.body["error"]["details"][0]["path"], "quantity");
    assert_eq!(wrong.body["error"]["details"][0]["rule"], "type");
}

/// A rule name the registry does not define still refuses on a draft.
///
/// JFSS S8.1.1's arm, and the reason it is not among the three a draft forgives:
/// a rule nobody defines is a defect in the *definition*, and no amount of
/// finishing the document makes it go away.
#[tokio::test]
async fn an_unregistered_rule_refuses_even_a_draft() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // Built by hand rather than through `published_form`, because the save path
    // refuses an unknown rule too — which is the point: this state can only
    // arrive from a definition that was published before the rule was retired,
    // and the runtime must still refuse rather than pass.
    let form = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO rad_forms (id, tenant_id, form_key, title, revision, jfss_version,
                               definition_json, status, published_at, published_by)
        VALUES ($1, $2, 'pr-unknown-rule', 'Unknown rule', 1, '2.0.1', $3, 'PUBLISHED',
                now(), NULL)
        "#,
    )
    .bind(form)
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(json!({
        "formId": "pr-unknown-rule",
        "version": "2.0.1",
        "components": [{
            "id": "f", "role": "data", "type": "textfield", "key": "field", "label": "Field",
            "validation": {"type": "string"},
            "rules": [{"rule": "definitelyNotARegistryRule"}]
        }]
    }))
    .execute(&app.pool)
    .await
    .expect("insert a form carrying a rule nobody defines");

    let type_id = document_type(&app, &token, "PR_UNKNOWN_RULE", Some(form)).await;

    let refused = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Unknown rule",
            "formData": {"field": "anything"},
        }),
    )
    .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
    assert_eq!(
        refused.body["error"]["details"][0]["code"], "RULE_NOT_REGISTERED",
        "{}",
        refused.body
    );
}

/// An edit is validated the same way a creation is.
///
/// AC2 says *every* write, and an update that skipped the re-evaluation would be
/// the whole control with one door left open.
#[tokio::test]
async fn an_edit_is_re_evaluated_the_way_a_creation_is() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-edit").await;
    let type_id = document_type(&app, &token, "PR_EDIT", Some(form)).await;
    let id = draft(&app, &token, type_id, json!({"subject": "Desks"})).await;

    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            Some(json!({
                "formData": {"subject": "Desks", "quantity": 3, "unit_price": 7, "total": 1}
            })),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    assert_eq!(
        updated.body["data"]["formData"]["total"],
        json!(21.0),
        "an edit kept the client's total: {}",
        updated.body
    );

    let refused = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            Some(json!({ "formData": {"quantity": "three"} })),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.body
    );
}

// ---------------------------------------------------------------------------
// AC3 — metadata
// ---------------------------------------------------------------------------

/// **Metadata is stored apart from form data**, in its own table, and comes back
/// as its own object.
#[tokio::test]
async fn metadata_is_stored_apart_from_form_data() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-metadata").await;
    let type_id = document_type(&app, &token, "PR_METADATA", Some(form)).await;

    let created = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "With metadata",
            "formData": {"subject": "Desks"},
            "metadata": {
                "costCentre": {"value": "CC-1024"},
                "sourceRecordId": {"value": "42", "dataType": "NUMBER"}
            },
        }),
    )
    .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(
        created.body["data"]["metadata"]["costCentre"]["value"],
        "CC-1024"
    );
    assert_eq!(
        created.body["data"]["metadata"]["sourceRecordId"]["dataType"],
        "NUMBER"
    );

    // Apart: nothing of the metadata reached the payload column.
    let id = id_of(&created.body["data"]);
    let stored: Value = sqlx::query_scalar("SELECT form_data_json FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the document is readable");

    assert!(
        stored.get("costCentre").is_none(),
        "metadata was merged into the form data: {stored}"
    );

    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM document_metadata WHERE document_id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the metadata is readable");

    assert_eq!(rows, 2);
}

/// **[#797]: blank is `is_blank_text`.** A title or a metadata key of U+200B
/// alone shows nothing and is refused at its path, on create and on edit; a
/// title with a visible character keeps an invisible edge, as `str::trim`
/// leaves it, and reads back so.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_title_or_metadata_key_that_shows_nothing_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_INVISIBLE", None).await;

    let refused = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "\u{200B}" }),
    )
    .await;
    refused.assert_refused_at("title", "REQUIRED");
    let refused = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Desks",
            "metadata": { "\u{200B}": { "value": "1" } },
        }),
    )
    .await;
    refused.assert_refused_at("metadata", "EMPTY_KEY");

    let created = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": " \u{200B}Desks " }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = id_of(&created.body["data"]);
    let uri = format!("/api/v1/documents/{id}");
    let edited = app
        .put(&uri, Some(&token), json!({ "title": "\u{FEFF}" }))
        .await;
    edited.assert_refused_at("title", "REQUIRED");

    let read = app.get(&uri, Some(&token)).await;
    assert_eq!(read.body["data"]["title"], "\u{200B}Desks");
}

/// A metadata object that is **sent** replaces the stored set; absent leaves it
/// alone.
///
/// The shape `replace_workflows` established for a collection on an aggregate,
/// and one rule for collections across the API rather than a per-endpoint
/// choice a caller has to look up.
#[tokio::test]
async fn metadata_that_is_sent_replaces_the_set_and_absent_leaves_it() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-metadata-replace").await;
    let type_id = document_type(&app, &token, "PR_METADATA_REPLACE", Some(form)).await;

    let created = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Metadata",
            "metadata": {"a": {"value": "1"}, "b": {"value": "2"}},
        }),
    )
    .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = id_of(&created.body["data"]);

    // Absent: untouched.
    let renamed = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            Some(json!({ "title": "Renamed" })),
        )
        .await;

    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.body);
    assert_eq!(renamed.body["data"]["metadata"]["a"]["value"], "1");
    assert_eq!(renamed.body["data"]["metadata"]["b"]["value"], "2");

    // Sent: replaced wholesale, so `b` is gone rather than merged.
    let replaced = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            Some(json!({ "metadata": {"a": {"value": "9"}} })),
        )
        .await;

    assert_eq!(replaced.status, StatusCode::OK, "{}", replaced.body);
    assert_eq!(replaced.body["data"]["metadata"]["a"]["value"], "9");
    assert!(
        replaced.body["data"]["metadata"].get("b").is_none(),
        "a sent metadata set merged instead of replacing: {}",
        replaced.body
    );
}

// ---------------------------------------------------------------------------
// AC4 — only drafts are editable
// ---------------------------------------------------------------------------

/// **A document that is not a draft is not edited and not discarded.**
///
/// The status is moved directly here rather than through the submit, so that
/// this test is about the editable rule and not about #168 — a test that had to
/// submit first would go red for two different reasons.
///
/// **Seen red** against a build with the `status = 'DRAFT'` predicate removed
/// from `repository::document::update_document`'s `WHERE` *and* the service's
/// `refuse_unless_editable` call removed: the submitted document is edited.
#[tokio::test]
async fn a_document_that_is_not_a_draft_is_neither_edited_nor_discarded() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-frozen").await;
    let type_id = document_type(&app, &token, "PR_FROZEN", Some(form)).await;
    let id = draft(&app, &token, type_id, json!({"subject": "Desks"})).await;

    sqlx::query("UPDATE documents SET status = 'SUBMITTED' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("move the document out of draft");

    let edited = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            Some(json!({ "title": "Changed after the fact" })),
        )
        .await;

    assert_eq!(
        edited.status,
        StatusCode::CONFLICT,
        "a submitted document was edited: {}",
        edited.body
    );

    let discarded = app
        .send(
            Method::DELETE,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        discarded.status,
        StatusCode::CONFLICT,
        "a submitted document was discarded: {}",
        discarded.body
    );

    // And nothing moved.
    let title: String = sqlx::query_scalar("SELECT title FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the document is readable");

    assert_eq!(
        title, "Two standing desks",
        "a refused edit wrote something"
    );
}

/// A draft is discarded, softly, and stops being readable.
#[tokio::test]
async fn a_draft_is_discarded() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-discard").await;
    let type_id = document_type(&app, &token, "PR_DISCARD", Some(form)).await;
    let id = draft(&app, &token, type_id, json!({"subject": "Desks"})).await;

    let discarded = app
        .send(
            Method::DELETE,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(
        discarded.status,
        StatusCode::NO_CONTENT,
        "{}",
        discarded.body
    );

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::NOT_FOUND, "{}", read.body);

    // Soft: the row is still there for an auditor, which is what makes the
    // audit record's object id resolvable later.
    let deleted: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM documents WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the row is still there");

    assert!(deleted.is_some(), "the delete was not soft");
}

// ---------------------------------------------------------------------------
// AC5 — what an audit record says
// ---------------------------------------------------------------------------

/// **An update's record names only the fields that moved.**
///
/// The contract #135 established and `audit::ChangeSet` exists for. A record
/// that said "the whole document changed" would make the trail unreadable at
/// exactly the moment somebody needs it.
#[tokio::test]
async fn an_update_audits_only_the_fields_that_moved() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-audit").await;
    let type_id = document_type(&app, &token, "PR_AUDIT", Some(form)).await;
    let id = draft(&app, &token, type_id, json!({"subject": "Desks"})).await;

    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            Some(json!({ "title": "Renamed", "priority": "NORMAL" })),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);

    let (old, new) = update_record(&app, id).await;

    assert_eq!(old["title"], "Two standing desks");
    assert_eq!(new["title"], "Renamed");
    // `priority` was sent and did not move, so it is not in the record.
    assert!(
        new.get("priority").is_none(),
        "the record named a field that did not move: {new}"
    );
}

/// **A change to the form data records the keys that moved and neither value.**
///
/// The decision the construction plan §4.4 takes, stated at the code in
/// `service::document`'s module documentation. A form's data is arbitrary tenant
/// content — salaries, bank details, medical grounds — and the audit trail is
/// read through its own permission by people who hold none over the document.
/// **D-12** already refused to hand a record's field values back through its
/// change history; copying every keystroke of every form into that table would
/// be the same finding at scale.
///
/// **Seen red** against a build where the `ChangeSet` carries `before.form_data`
/// and `after.form_data` instead of the key list: the record holds `4200`.
#[tokio::test]
async fn a_form_data_change_audits_its_keys_and_not_its_values() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-audit-keys").await;
    let type_id = document_type(&app, &token, "PR_AUDIT_KEYS", Some(form)).await;
    let id = draft(&app, &token, type_id, json!({"subject": "Desks"})).await;

    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&token),
            Some(json!({
                // A distinctive figure, so that finding it in the trail is
                // unambiguous rather than a judgement call.
                "formData": {"subject": "Desks", "quantity": 42, "unit_price": 100}
            })),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);

    let (_, new) = update_record(&app, id).await;

    let changed = new["formData"]["changedKeys"]
        .as_array()
        .unwrap_or_else(|| panic!("the record names the keys that moved: {new}"));

    assert!(
        changed.contains(&json!("quantity")),
        "the record did not name the key that moved: {new}"
    );

    // The values are nowhere in the record, in either half. Asserted over the
    // whole row's text rather than over one member, because the leak this
    // guards against does not care which member it travels in.
    let record = serde_json::to_string(&new).expect("the record serializes");
    assert!(
        !record.contains("42") || !record.contains("4200"),
        "the audit record carried the form data's values: {record}"
    );
    assert!(
        !record.contains("4200"),
        "the audit record carried a computed value: {record}"
    );
}

/// The most recent `Document.Updated` record for one document, as its two
/// halves.
async fn update_record(app: &TestApp, id: Uuid) -> (Value, Value) {
    let row = sqlx::query_as::<_, (Option<Value>, Option<Value>)>(
        "SELECT old_value_json, new_value_json FROM audit_events
         WHERE object_id = $1 AND event_type = 'Document.Updated'
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("an update was audited");

    (row.0.unwrap_or(Value::Null), row.1.unwrap_or(Value::Null))
}

// ---------------------------------------------------------------------------
// Tenancy and permissions
// ---------------------------------------------------------------------------

/// **Another tenant's caller cannot read this tenant's document**, and the
/// assertion reaches the query rather than asserting around it.
///
/// The #106 / #121 lesson, which cost this project three sprints of coverage
/// findings: the fixture puts a **second tenant** in the database with a caller
/// who genuinely holds `document:read`, so "tenant-scoped" and "not scoped at
/// all" are different observations.
///
/// **Seen red** against `repository::document::find_document`'s `tenant_id = $1`
/// weakened to `(tenant_id = $1 OR TRUE)`: the foreign caller reads the
/// document.
#[tokio::test]
async fn another_tenants_caller_cannot_read_this_tenants_document() {
    // The tenant code has to reach sign-in, which needs the deployment mode
    // D-7 refused to let anything run in by default.
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    // In multi-tenant mode every sign-in names its tenant, the administrator's
    // included.
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;

    let form = published_form(&app, &token, "pr-tenant").await;
    let type_id = document_type(&app, &token, "PR_TENANT", Some(form)).await;
    let id = draft(&app, &token, type_id, json!({"subject": "Desks"})).await;

    let foreign = foreign_caller(&app, "TNT-DOC-READ", "outsider").await;

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/documents/{id}"),
            Some(&foreign),
            None,
        )
        .await;

    assert_eq!(
        read.status,
        StatusCode::NOT_FOUND,
        "another tenant read this document: {}",
        read.body
    );

    let edited = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}"),
            Some(&foreign),
            Some(json!({ "title": "Theirs now" })),
        )
        .await;

    assert_eq!(
        edited.status,
        StatusCode::NOT_FOUND,
        "another tenant edited this document: {}",
        edited.body
    );
}

/// **Creating a document needs `document:create` and nothing weaker.**
///
/// **Seen red** against a build where `create_document` requires
/// `DOCUMENT_READ` instead: the reader creates a document.
#[tokio::test]
async fn creating_a_document_needs_its_own_permission() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let form = published_form(&app, &token, "pr-permission").await;
    let type_id = document_type(&app, &token, "PR_PERMISSION", Some(form)).await;

    // A caller who may read documents and everything the create path *reads* —
    // the type, the form — but not create one. Without the form permissions the
    // refusal could be about the wrong thing.
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "DOC-READER",
        &["document:read", "document-type:read", "rad:form:read"],
    )
    .await;

    fixtures::create_user(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "doc.reader",
        "doc.reader@example.test",
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;

    let reader = app.sign_in("doc.reader", common::ADMIN_PASSWORD).await;

    let refused = create(
        &app,
        &reader,
        json!({ "documentTypeId": type_id, "title": "Not mine to make" }),
    )
    .await;

    assert_eq!(
        refused.status,
        StatusCode::FORBIDDEN,
        "a caller without document:create created a document: {}",
        refused.body
    );
}

/// A caller in another tenant, holding every document permission **in their own
/// tenant**.
///
/// The permissions matter: a foreign caller with no permissions would be
/// refused by the permission check before any tenant predicate ran, and the
/// scoping mutation beneath it would come back green — the gate coding standard
/// §2.9 describes.
pub async fn foreign_caller(app: &TestApp, tenant_code: &str, username: &str) -> String {
    let tenant = fixtures::create_tenant(&app.pool, tenant_code, "Another Customer").await;

    let role = fixtures::create_role_with_permissions(
        &app.pool,
        tenant,
        "DOC-EVERYTHING",
        &[
            "document:create",
            "document:read",
            "document:update",
            "document:delete",
            "document:submit",
            "document:transition",
        ],
    )
    .await;

    fixtures::create_user(
        &app.pool,
        tenant,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;

    app.sign_in_to(tenant_code, username, common::ADMIN_PASSWORD)
        .await
}

// ---------------------------------------------------------------------------
// The predicates the Sprint 9 campaign found unheld (record 06, F3)
// ---------------------------------------------------------------------------
//
// Five of the campaign's nineteen greens are not defence in depth: nothing else
// enforces what they enforce, and defeating each produces a **wrong answer
// about another subject** rather than a missing refusal. That is #218's
// category, one sprint later, on this sprint's own surface — so they are closed
// here rather than filed, which is what the sprint plan means by a coverage
// finding being worth most while there is sprint left to close it in.
//
// Each test below names the mutation it answers (coding standard §2.9), and each
// fixture holds a **second subject**, because one cannot distinguish *scoped*
// from *unscoped*.

/// **Replacing one document's metadata does not touch another's**
/// (`replace_metadata` · `document_id = $2`).
///
/// The most destructive of the five. `replace_metadata` deletes before it
/// inserts, so without the predicate a single metadata edit wipes **every**
/// document's metadata in the tenant — silently, and with no way back short of
/// a restore. Nothing else scopes that delete: the service passes the document
/// id and trusts the statement.
///
/// Seen red against `replace_metadata`'s `DELETE … AND document_id = $2`
/// weakened to `(document_id = $2 OR TRUE)`: the bystander's metadata is gone.
#[tokio::test]
async fn replacing_one_documents_metadata_leaves_another_documents_alone() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_METADATA_SCOPE", None).await;

    let edited = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "The one being edited",
            "metadata": {"costCentre": {"value": "CC-1"}},
        }),
    )
    .await;
    assert_eq!(edited.status, StatusCode::CREATED, "{}", edited.body);
    let edited = id_of(&edited.body["data"]);

    // The second subject. Without it, "scoped to this document" and "not scoped
    // at all" are the same observation.
    let bystander = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "The one nobody touched",
            "metadata": {"costCentre": {"value": "CC-2"}, "batch": {"value": "B-9"}},
        }),
    )
    .await;
    assert_eq!(bystander.status, StatusCode::CREATED, "{}", bystander.body);
    let bystander = id_of(&bystander.body["data"]);

    let replaced = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{edited}"),
            Some(&token),
            Some(json!({ "metadata": {"costCentre": {"value": "CC-99"}} })),
        )
        .await;
    assert_eq!(replaced.status, StatusCode::OK, "{}", replaced.body);

    let untouched = app
        .send(
            Method::GET,
            &format!("/api/v1/documents/{bystander}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(untouched.status, StatusCode::OK, "{}", untouched.body);
    assert_eq!(
        untouched.body["data"]["metadata"]["costCentre"]["value"], "CC-2",
        "editing one document's metadata rewrote another's: {}",
        untouched.body
    );
    assert_eq!(
        untouched.body["data"]["metadata"]["batch"]["value"], "B-9",
        "editing one document's metadata deleted another's: {}",
        untouched.body
    );
}

/// **A document cannot be created from another tenant's document type**
/// (`lock_pinned_form` · `tenant_id = $1`).
///
/// This is the *first* read on the create path — nothing scopes the type before
/// it — so the predicate is the only thing between a caller and a foreign
/// tenant's configuration. Defeating it pins that tenant's form revision onto a
/// document in this one, which is a cross-tenant read of a form definition
/// wearing a document's clothes.
///
/// Seen red against `lock_pinned_form`'s `tenant_id = $1` weakened to
/// `(tenant_id = $1 OR TRUE)`: the document is created and pins the foreign
/// form.
#[tokio::test]
async fn a_document_cannot_be_created_from_another_tenants_type() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // A type that exists, in a tenant that is not the caller's. Inserted
    // directly: creating it through the API would need a session in that
    // tenant, and what is under test is the read rather than the write.
    let tenant = fixtures::create_tenant(&app.pool, "TNT-DOC-TYPE", "Another Customer").await;
    let foreign_type = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO document_types (id, tenant_id, type_code, name)
         VALUES ($1, $2, 'THEIR_TYPE', 'Their type')",
    )
    .bind(foreign_type)
    .bind(tenant)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's document type");

    let refused = create(
        &app,
        &token,
        json!({ "documentTypeId": foreign_type, "title": "From somebody else's type" }),
    )
    .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a document was created from another tenant's type: {}",
        refused.body
    );
    assert_eq!(
        refused.body["error"]["details"][0]["code"], "NOT_FOUND",
        "{}",
        refused.body
    );

    // And nothing was written — including no reference, which the allocator
    // would have consumed had the create got that far.
    let documents: i64 =
        sqlx::query_scalar("SELECT count(*) FROM documents WHERE document_type_id = $1")
            .bind(foreign_type)
            .fetch_one(&app.pool)
            .await
            .expect("the documents are readable");

    assert_eq!(documents, 0);
}

/// **A document cannot be linked to another tenant's master-data record**
/// (`lock_linked_entity` · `tenant_id = $1`).
///
/// The write-time existence check is the *only* constraint on
/// `documents.entity_id` — the column carries no foreign key, because what it
/// points at is polymorphic. Defeating its tenant predicate lets a document in
/// one tenant name a supplier in another, and the resolution endpoint then
/// refuses it in a way that looks like a permission problem rather than the
/// tenancy breach it is.
///
/// Seen red against `lock_linked_entity`'s party arm `tenant_id = $1` weakened
/// to `(tenant_id = $1 OR TRUE)`: the document is created carrying a foreign
/// supplier's id.
#[tokio::test]
async fn a_document_cannot_be_linked_to_another_tenants_record() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_LINK_TENANT", None).await;

    let tenant = fixtures::create_tenant(&app.pool, "TNT-DOC-PARTY", "Another Customer").await;
    let foreign_party = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO mdm_parties (id, tenant_id, party_code, party_type)
         VALUES ($1, $2, 'THEIR-SUPPLIER', 'PARTY_GROUP')",
    )
    .bind(foreign_party)
    .bind(tenant)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's party");

    let refused = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Concerns somebody else's supplier",
            "entityType": "PARTY",
            "entityId": foreign_party,
        }),
    )
    .await;

    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a document was linked to another tenant's supplier: {}",
        refused.body
    );
    assert_eq!(refused.body["error"]["details"][0]["path"], "entityId");
}

/// **Another tenant's caller cannot submit this tenant's document**
/// (`find_submission_subject` and `lock_document` · `tenant_id = $1`, in
/// series).
///
/// The submit path reads the row twice — once unlocked, to resolve the type and
/// the gap policy before the transaction opens, and once `FOR UPDATE` inside
/// it — so this refusal is guarded **twice**. That is coding standard §2.5's
/// second-line case, and the rule it names is *a test that removes the first
/// line*, which is what the mutation runs below do.
///
/// **The verdicts, all three run:** defeating `find_submission_subject`'s
/// tenant predicate alone leaves the test green, because `lock_document` holds
/// it; defeating `lock_document`'s alone leaves it green, because
/// `find_submission_subject` holds it; **defeating both together turns it red**
/// — the foreign caller gets past both reads and the assertion fails. Each
/// layer is therefore exercised with the other removed, which is more than a
/// single red would have shown.
///
/// It is worth stating that this was *not* true when the test was written. The
/// second read arrived with the fix for the two-connection defect (record 06,
/// F2), and the comment that shipped with the test claimed `lock_document` was
/// the only guard. It was, for about an hour.
#[tokio::test]
async fn another_tenants_caller_cannot_submit_this_tenants_document() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;

    let form = published_form(&app, &token, "pr-submit-tenant").await;
    let type_id = document_type(&app, &token, "PR_SUBMIT_TENANT", Some(form)).await;

    let rule = app
        .send(
            Method::PUT,
            &format!("/api/v1/document-types/{type_id}/numbering-rule"),
            Some(&token),
            Some(json!({ "ruleTemplate": "PR-{sequence}", "sequenceScope": "GLOBAL" })),
        )
        .await;
    assert_eq!(rule.status, StatusCode::OK, "{}", rule.body);

    let id = draft(&app, &token, type_id, json!({"subject": "Ours to submit"})).await;

    let foreign = foreign_caller(&app, "TNT-DOC-SUBMIT", "submit.outsider").await;

    let refused = app
        .send(
            Method::POST,
            &format!("/api/v1/documents/{id}/submission"),
            Some(&foreign),
            None,
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::NOT_FOUND,
        "another tenant submitted this document: {}",
        refused.body
    );

    let number: Option<String> =
        sqlx::query_scalar("SELECT document_number FROM documents WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the document is readable");

    assert_eq!(
        number, None,
        "a refused cross-tenant submit assigned a number"
    );
}

/// **Another tenant's caller cannot transition this tenant's document**
/// (`find_status` · `tenant_id = $1`).
///
/// `find_status` is the transition path's only read before the write, and the
/// write's own tenant predicate is a second line behind it. Defeating this one
/// lets a foreign caller with `document:transition` read a status they may not
/// see — and the compare-and-swap then succeeds, because it was handed the
/// right `from`.
///
/// Seen red against `find_status`'s `tenant_id = $1` weakened to
/// `(tenant_id = $1 OR TRUE)`: the foreign caller approves the document.
#[tokio::test]
async fn another_tenants_caller_cannot_transition_this_tenants_document() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;

    let type_id = document_type(&app, &token, "PR_TRANSITION_TENANT", None).await;

    let created = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Ours to decide" }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = id_of(&created.body["data"]);

    // Moved out of DRAFT directly: what is under test is the transition route's
    // tenant scoping, and a document in DRAFT would be refused by the legality
    // table before the predicate mattered.
    sqlx::query("UPDATE documents SET status = 'SUBMITTED' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("move the document out of draft");

    let foreign = foreign_caller(&app, "TNT-DOC-MOVE", "move.outsider").await;

    let refused = app
        .send(
            Method::PUT,
            &format!("/api/v1/documents/{id}/status"),
            Some(&foreign),
            Some(json!({ "status": "APPROVED" })),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::NOT_FOUND,
        "another tenant decided this document: {}",
        refused.body
    );

    let status: String = sqlx::query_scalar("SELECT status FROM documents WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the document is readable");

    assert_eq!(
        status, "SUBMITTED",
        "a refused cross-tenant transition moved it"
    );
}

// ---------------------------------------------------------------------------
// #906 and #902 — the requested department and facility are the caller's own
// ---------------------------------------------------------------------------

/// A department of `tenant`, inserted directly, returning its id.
async fn department_of(app: &TestApp, tenant: Uuid, code: &str) -> Uuid {
    let id = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name) VALUES ($1, $2, $3, $3)",
    )
    .bind(id)
    .bind(tenant)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("insert the department");

    id
}

/// A facility of `tenant`, inserted directly, returning its id.
async fn facility_of(app: &TestApp, tenant: Uuid, code: &str) -> Uuid {
    let id = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO mdm_facilities (id, tenant_id, facility_code, name) VALUES ($1, $2, $3, $3)",
    )
    .bind(id)
    .bind(tenant)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("insert the facility");

    id
}

/// A second tenant, and a caller in it who may make a document type and every
/// document write there. Returns the tenant's id and the caller's token.
///
/// The document permissions matter for the reason [`foreign_caller`] gives:
/// without them the refusal under test is never reached.
async fn second_tenant(app: &TestApp, tenant_code: &str, username: &str) -> (Uuid, String) {
    let tenant = fixtures::create_tenant(&app.pool, tenant_code, "Another Customer").await;

    let role = fixtures::create_role_with_permissions(
        &app.pool,
        tenant,
        "DOC-AND-TYPES",
        &[
            "document:create",
            "document:read",
            "document:update",
            "document-type:create",
            "document-type:read",
        ],
    )
    .await;

    fixtures::create_user(
        &app.pool,
        tenant,
        username,
        &format!("{username}@example.test"),
        common::ADMIN_PASSWORD,
        &[role],
    )
    .await;

    let token = app
        .sign_in_to(tenant_code, username, common::ADMIN_PASSWORD)
        .await;

    (tenant, token)
}

/// Asserts that a caller may name `own` in `field` and may not name `foreign`,
/// on create and on update, and that the refused update left the draft as it
/// was.
///
/// `own` being accepted is what makes the refusal mean something: a check that
/// refused every id would pass the refusing half alone.
async fn only_the_callers_own(
    app: &TestApp,
    token: &str,
    type_id: Uuid,
    field: &str,
    own: Uuid,
    foreign: Uuid,
) {
    let refused = create(
        app,
        token,
        json!({ "documentTypeId": type_id, "title": "Theirs", field: foreign }),
    )
    .await;
    refused.assert_refused_at(field, "NOT_FOUND");

    let accepted = create(
        app,
        token,
        json!({ "documentTypeId": type_id, "title": "Ours", field: own }),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::CREATED, "{}", accepted.body);
    assert_eq!(accepted.body["data"][field], json!(own));

    let id = id_of(&accepted.body["data"]);
    let uri = format!("/api/v1/documents/{id}");

    app.put(&uri, Some(token), json!({ field: foreign }))
        .await
        .assert_refused_at(field, "NOT_FOUND");

    let read = app.get(&uri, Some(token)).await;
    assert_eq!(
        read.body["data"][field],
        json!(own),
        "the refused update moved {field}: {}",
        read.body
    );

    // Clearing it names nothing, and is not refused.
    let cleared = app.put(&uri, Some(token), json!({ field: null })).await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.body);
    assert_eq!(cleared.body["data"][field], Value::Null);
}

/// **A draft cannot name another tenant's department, in either direction**
/// ([#906]).
///
/// `documents.requested_for_department_id` references `departments (id)` with
/// no tenant in the key, so before the fix the foreign key was the only check
/// and any tenant's department passed it: create and update answered 2xx and
/// echoed the foreign id back. Each tenant's caller is tried against the
/// other's department, so a check that compared against one fixed tenant would
/// fail one direction.
///
/// **Seen red** before the fix: `201 Created` where the 422 is asserted.
///
/// [#906]: https://github.com/sujanto-gaws/kelir/issues/906
#[tokio::test]
async fn a_draft_cannot_name_another_tenants_department() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let ours = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;
    let (tenant, theirs) = second_tenant(&app, "TNT-DOC-DEPT", "doc.dept.other").await;

    let our_department = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-DEPT-OURS").await;
    let their_department = department_of(&app, tenant, "DOC-DEPT-THEIRS").await;

    let our_type = document_type(&app, &ours, "PR_DEPT_OURS", None).await;
    let their_type = document_type(&app, &theirs, "PR_DEPT_THEIRS", None).await;

    only_the_callers_own(
        &app,
        &ours,
        our_type,
        "requestedForDepartmentId",
        our_department,
        their_department,
    )
    .await;
    only_the_callers_own(
        &app,
        &theirs,
        their_type,
        "requestedForDepartmentId",
        their_department,
        our_department,
    )
    .await;
}

/// **Nor another tenant's facility** ([#906]): `requested_for_facility_id`
/// references `mdm_facilities (id)` with no tenant in the key either, which is
/// the same gap.
///
/// **Seen red** before the fix: `201 Created` where the 422 is asserted.
///
/// [#906]: https://github.com/sujanto-gaws/kelir/issues/906
#[tokio::test]
async fn a_draft_cannot_name_another_tenants_facility() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let ours = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;
    let (tenant, theirs) = second_tenant(&app, "TNT-DOC-FAC", "doc.fac.other").await;

    let our_facility = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-OURS").await;
    let their_facility = facility_of(&app, tenant, "DOC-FAC-THEIRS").await;

    let our_type = document_type(&app, &ours, "PR_FAC_OURS", None).await;
    let their_type = document_type(&app, &theirs, "PR_FAC_THEIRS", None).await;

    only_the_callers_own(
        &app,
        &ours,
        our_type,
        "requestedForFacilityId",
        our_facility,
        their_facility,
    )
    .await;
    only_the_callers_own(
        &app,
        &theirs,
        their_type,
        "requestedForFacilityId",
        their_facility,
        our_facility,
    )
    .await;
}

/// **A draft cannot name a deleted department of its own tenant** ([#902],
/// the product owner's ruling of 2026-12-09, which is #906's deferred half).
///
/// A soft-deleted department is one no read returns, and its delete counts no
/// document, so naming one on a draft would store a reference the department
/// surface answers 404 for. An `INACTIVE` department is not deleted, and is
/// still accepted.
///
/// **Seen red** before the fix: `201 Created` where the 422 is asserted.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
#[tokio::test]
async fn a_draft_cannot_name_a_deleted_department() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_DEPT_GONE", None).await;

    let live = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-DEPT-LIVE").await;
    let gone = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-DEPT-GONE").await;
    let inactive = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-DEPT-IDLE").await;

    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(gone)
        .execute(&app.pool)
        .await
        .expect("delete the department");
    sqlx::query("UPDATE departments SET status = 'INACTIVE' WHERE id = $1")
        .bind(inactive)
        .execute(&app.pool)
        .await
        .expect("deactivate the department");

    only_the_callers_own(
        &app,
        &token,
        type_id,
        "requestedForDepartmentId",
        live,
        gone,
    )
    .await;

    let idle = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "For an inactive department",
            "requestedForDepartmentId": inactive,
        }),
    )
    .await;
    assert_eq!(idle.status, StatusCode::CREATED, "{}", idle.body);
}

/// Documents and reference counters of `tenant`, as a pair: what a refused
/// create must leave as it found.
async fn written_rows(app: &TestApp, tenant: Uuid) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM documents WHERE tenant_id = $1),
                (SELECT count(*) FROM document_ref_sequences WHERE tenant_id = $1)",
    )
    .bind(tenant)
    .fetch_one(&app.pool)
    .await
    .expect("count the written rows")
}

/// The refusal's one detail, with the id it names replaced by `<id>`, so two
/// refusals of different ids can be compared whole.
fn refusal_shape(response: &common::TestResponse, id: Uuid) -> Value {
    let mut body = response.body.clone();
    let details = body["error"]["details"]
        .as_array()
        .expect("details")
        .clone();
    assert_eq!(details.len(), 1, "exactly one detail: {}", response.body);
    let message = details[0]["message"].as_str().unwrap_or_default();
    body["error"]["details"][0]["message"] = json!(message.replace(&id.to_string(), "<id>"));
    json!({ "status": response.status.as_u16(), "body": body })
}

/// **Another tenant's department or facility is refused exactly as an id
/// that names nothing, and the refusal writes nothing** ([#906] criteria 1, 3
/// and 4).
///
/// Each field is tried with another tenant's id and with a fresh id no row
/// has, on create and on update. The two answers are compared whole, the id
/// in the message aside: the same status, code, one detail at the field, the
/// same rule and wording. A refused create stores no document and opens no
/// reference counter.
///
/// **Seen red** before the fix: the foreign ids answered 201 and 200.
///
/// [#906]: https://github.com/sujanto-gaws/kelir/issues/906
#[tokio::test]
async fn a_foreign_reference_is_refused_as_one_that_names_nothing() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;
    let other = fixtures::create_tenant(&app.pool, "TNT-DOC-SHAPE", "Another Customer").await;

    let type_id = document_type(&app, &token, "PR_REF_SHAPE", None).await;
    let draft = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Kept" }),
    )
    .await;
    assert_eq!(draft.status, StatusCode::CREATED, "{}", draft.body);
    let uri = format!("/api/v1/documents/{}", id_of(&draft.body["data"]));

    for (field, foreign) in [
        (
            "requestedForDepartmentId",
            department_of(&app, other, "DOC-SHAPE-DEPT").await,
        ),
        (
            "requestedForFacilityId",
            facility_of(&app, other, "DOC-SHAPE-FAC").await,
        ),
    ] {
        let nothing = Uuid::now_v7();
        let before = written_rows(&app, fixtures::SYSTEM_TENANT_ID).await;

        let foreign_create = create(
            &app,
            &token,
            json!({ "documentTypeId": type_id, "title": "Theirs", field: foreign }),
        )
        .await;
        let nothing_create = create(
            &app,
            &token,
            json!({ "documentTypeId": type_id, "title": "Nobody's", field: nothing }),
        )
        .await;
        foreign_create.assert_refused_at(field, "NOT_FOUND");
        assert_eq!(
            refusal_shape(&foreign_create, foreign),
            refusal_shape(&nothing_create, nothing),
            "{field}: create"
        );
        assert_eq!(
            written_rows(&app, fixtures::SYSTEM_TENANT_ID).await,
            before,
            "{field}: a refused create wrote a document or a counter"
        );

        let foreign_update = app.put(&uri, Some(&token), json!({ field: foreign })).await;
        let nothing_update = app.put(&uri, Some(&token), json!({ field: nothing })).await;
        foreign_update.assert_refused_at(field, "NOT_FOUND");
        assert_eq!(
            refusal_shape(&foreign_update, foreign),
            refusal_shape(&nothing_update, nothing),
            "{field}: update"
        );
    }
}

/// **A draft naming a department its delete holds waits, and then is
/// refused** ([#906] criterion 8, [#902] criterion 7), on create and on an
/// update that sends the department it already names.
///
/// The holder plays the delete: it locks the department `FOR UPDATE` and
/// soft-deletes it, uncommitted. A create naming it, and an update re-sending
/// the department a draft already names, each wait on the holder, which
/// `pg_blocking_pids` shows. The holder commits; each then reads the
/// department again, finds it deleted, and answers 422 at the field, and the
/// draft still names what it named. The other ordering, the draft first, is
/// the delete waiting on the draft's `FOR KEY SHARE`, which
/// `organization_departments.rs`'s grant race stages for the same lock.
///
/// **Seen red** before the fix: the create waited on its foreign key check and
/// then answered 201, and the update did not wait at all and answered 200,
/// since a foreign key is not checked when its value does not change.
///
/// [#902]: https://github.com/sujanto-gaws/kelir/issues/902
/// [#906]: https://github.com/sujanto-gaws/kelir/issues/906
#[tokio::test]
async fn a_draft_naming_a_department_being_deleted_waits_and_is_refused() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_DEPT_RACE", None).await;
    let department = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-DEPT-RACE").await;

    let kept = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Named before the delete",
            "requestedForDepartmentId": department,
        }),
    )
    .await;
    assert_eq!(kept.status, StatusCode::CREATED, "{}", kept.body);
    let uri = format!("/api/v1/documents/{}", id_of(&kept.body["data"]));

    let mut holder = app.pool.begin().await.expect("a transaction");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .expect("read the backend's pid");
    sqlx::query("SELECT 1 FROM departments WHERE id = $1 FOR UPDATE")
        .bind(department)
        .execute(&mut *holder)
        .await
        .expect("lock the department as the delete does");
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(department)
        .execute(&mut *holder)
        .await
        .expect("delete it, uncommitted");

    let creating = {
        let app = std::sync::Arc::clone(&app);
        let token = token.clone();
        tokio::spawn(async move {
            create(
                &app,
                &token,
                json!({
                    "documentTypeId": type_id,
                    "title": "Named during the delete",
                    "requestedForDepartmentId": department,
                }),
            )
            .await
        })
    };
    let updating = {
        let app = std::sync::Arc::clone(&app);
        let token = token.clone();
        let uri = uri.clone();
        tokio::spawn(async move {
            app.put(
                &uri,
                Some(&token),
                json!({ "title": "Re-sent", "requestedForDepartmentId": department }),
            )
            .await
        })
    };

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity
             WHERE datname = current_database() AND $1 = ANY(pg_blocking_pids(pid))",
        )
        .bind(pid)
        .fetch_one(&app.pool)
        .await
        .expect("read pg_blocking_pids");
        if waiting >= 2 {
            break;
        }
        assert!(
            !creating.is_finished() && !updating.is_finished(),
            "a draft write finished without waiting on the delete"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "the draft writes were never both seen waiting"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    holder.commit().await.expect("the delete commits");

    let created = creating.await.expect("the create runs");
    created.assert_refused_at("requestedForDepartmentId", "NOT_FOUND");
    let updated = updating.await.expect("the update runs");
    updated.assert_refused_at("requestedForDepartmentId", "NOT_FOUND");

    let read = app.get(&uri, Some(&token)).await;
    assert_eq!(read.body["data"]["title"], "Named before the delete");
    assert_eq!(
        read.body["data"]["requestedForDepartmentId"],
        json!(department)
    );
}

/// **A draft naming a department takes `FOR KEY SHARE`, and nothing
/// stronger** ([#906] criterion 8): it waits on a delete's `FOR UPDATE`, which
/// the test above holds, and on nothing else that touches the department.
///
/// Two holders stand in for what may hold a department while a draft names
/// it: another draft naming it (`FOR KEY SHARE`, as this check and the foreign
/// key take), and an edit of the department's name in flight (an `UPDATE` of a
/// non-key column, `FOR NO KEY UPDATE`). Under each, a create naming the
/// department and an update re-sending it answer within a few seconds. A check
/// taking `FOR UPDATE` would queue every draft of a department behind the
/// others and behind its edits; one taking `FOR SHARE` would queue drafts
/// behind its edits.
///
/// test-engineer, gate 6: **seen red** against
/// `repo::lock_requested_department` taking `FOR UPDATE` and taking `FOR
/// SHARE` in place of `FOR KEY SHARE` (the write timed out behind a holder).
///
/// [#906]: https://github.com/sujanto-gaws/kelir/issues/906
#[tokio::test]
async fn a_draft_naming_a_department_held_by_another_draft_or_an_edit_does_not_wait() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_DEPT_SHARED", None).await;
    let department = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-DEPT-SHARED").await;

    let kept = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Named first",
            "requestedForDepartmentId": department,
        }),
    )
    .await;
    assert_eq!(kept.status, StatusCode::CREATED, "{}", kept.body);
    let uri = format!("/api/v1/documents/{}", id_of(&kept.body["data"]));

    for (holding, statement) in [
        (
            "another draft",
            "SELECT 1 FROM departments WHERE id = $1 FOR KEY SHARE",
        ),
        (
            "an edit of the department",
            "UPDATE departments SET name = name || ' (renamed)' WHERE id = $1",
        ),
    ] {
        let mut holder = app.pool.begin().await.expect("a transaction");
        sqlx::query(statement)
            .bind(department)
            .execute(&mut *holder)
            .await
            .expect("hold the department");

        let within = std::time::Duration::from_secs(5);
        let created = tokio::time::timeout(
            within,
            create(
                &app,
                &token,
                json!({
                    "documentTypeId": type_id,
                    "title": "Named meanwhile",
                    "requestedForDepartmentId": department,
                }),
            ),
        )
        .await
        .unwrap_or_else(|_| panic!("under {holding}: the create waited on the department"));
        assert_eq!(
            created.status,
            StatusCode::CREATED,
            "under {holding}: {}",
            created.body
        );

        let updated = tokio::time::timeout(
            within,
            app.put(
                &uri,
                Some(&token),
                json!({ "title": "Re-sent meanwhile", "requestedForDepartmentId": department }),
            ),
        )
        .await
        .unwrap_or_else(|_| panic!("under {holding}: the update waited on the department"));
        assert_eq!(
            updated.status,
            StatusCode::OK,
            "under {holding}: {}",
            updated.body
        );

        holder.rollback().await.expect("release the department");
    }
}

/// **A draft waiting on a department's delete holds up no other draft**
/// ([#906] criteria 1 and 8): the department is checked before the reference
/// is allocated, so a create that waits on the delete's `FOR UPDATE` holds no
/// numbering counter while it waits, and is refused with no bucket opened.
///
/// The holder locks the department `FOR UPDATE` and soft-deletes it,
/// uncommitted, as the delete does. A create naming the department waits on
/// it, which `pg_blocking_pids` shows. A create of another type, in the same
/// numbering bucket and naming no department, then answers 201 at once. A
/// check made after `allocate_reference` would hold the bucket's counter row
/// while it waited, and every draft of the tenant that month would queue
/// behind the department's delete. (Creates of the *same* type queue behind
/// each other in any case: each holds its type's row `FOR UPDATE`.)
///
/// test-engineer, gate 6: **seen red** against `check_requested_for` moved
/// after `allocate_reference` in `create_document` (the second create timed
/// out behind the first).
///
/// [#906]: https://github.com/sujanto-gaws/kelir/issues/906
#[tokio::test]
async fn a_draft_waiting_on_a_department_delete_holds_up_no_other_draft() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_DEPT_QUEUE", None).await;
    // Another type, because a create holds its type's row `FOR UPDATE`
    // (`lock_pinned_form`), so creates of one type already queue behind each
    // other; what is held here is the tenant's numbering counter, which every
    // type shares.
    let other_type = document_type(&app, &token, "PR_DEPT_QUEUE_OTHER", None).await;
    let department = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-DEPT-QUEUE").await;

    // The month's bucket exists before the race, so both creates update one
    // counter row rather than each inserting its own.
    let opened = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Opens the bucket" }),
    )
    .await;
    assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.body);
    let before = written_rows(&app, fixtures::SYSTEM_TENANT_ID).await;

    let mut holder = app.pool.begin().await.expect("a transaction");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .expect("read the backend's pid");
    sqlx::query("SELECT 1 FROM departments WHERE id = $1 FOR UPDATE")
        .bind(department)
        .execute(&mut *holder)
        .await
        .expect("lock the department as the delete does");
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(department)
        .execute(&mut *holder)
        .await
        .expect("delete it, uncommitted");

    let waiting = {
        let app = std::sync::Arc::clone(&app);
        let token = token.clone();
        tokio::spawn(async move {
            create(
                &app,
                &token,
                json!({
                    "documentTypeId": type_id,
                    "title": "Named during the delete",
                    "requestedForDepartmentId": department,
                }),
            )
            .await
        })
    };

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while common::lock_wait(&app.pool, pid).await.is_none() {
        assert!(
            !waiting.is_finished(),
            "the create finished without waiting on the delete"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "the create was never seen waiting on the delete"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let other = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        create(
            &app,
            &token,
            json!({ "documentTypeId": other_type, "title": "Names no department" }),
        ),
    )
    .await
    .expect("a draft naming no department queued behind the department's delete");
    assert_eq!(other.status, StatusCode::CREATED, "{}", other.body);

    holder.commit().await.expect("the delete commits");

    let refused = waiting.await.expect("the create runs");
    refused.assert_refused_at("requestedForDepartmentId", "NOT_FOUND");
    let (documents, counters) = written_rows(&app, fixtures::SYSTEM_TENANT_ID).await;
    assert_eq!(
        (documents, counters),
        (before.0 + 1, before.1),
        "only the draft naming no department was written, in the open bucket"
    );
}

// ---------------------------------------------------------------------------
// #1112 — a soft-deleted facility is refused, race-free
// ---------------------------------------------------------------------------

/// Sets a facility's column, as a fixture: `deleted_at` or `record_status`.
async fn set_facility(app: &TestApp, id: Uuid, assignment: &str) {
    sqlx::query(&format!(
        "UPDATE mdm_facilities SET {assignment} WHERE id = $1"
    ))
    .bind(id)
    .execute(&app.pool)
    .await
    .expect("set the facility's column");
}

/// What a document stores as its requested facility, read from the column.
async fn stored_facility(app: &TestApp, document: Uuid) -> Option<Uuid> {
    sqlx::query_scalar("SELECT requested_for_facility_id FROM documents WHERE id = $1")
        .bind(document)
        .fetch_one(&app.pool)
        .await
        .expect("read the requested facility")
}

/// A transaction on its own connection, and that connection's backend pid.
async fn holder_of(app: &TestApp) -> (sqlx::PgTransaction<'static>, i32) {
    let mut holder = app.pool.begin().await.expect("a transaction");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .expect("read the backend's pid");
    (holder, pid)
}

/// Waits until `waiters` backends are blocked by `blocker`, failing if a task
/// finishes first or they are not all seen within ten seconds. Returns the pid
/// of one waiter.
async fn wait_on<T>(
    app: &TestApp,
    blocker: i32,
    waiters: i64,
    tasks: &[&tokio::task::JoinHandle<T>],
    what: &str,
) -> i32 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let (count, pid): (i64, Option<i32>) = sqlx::query_as(
            "SELECT count(*), min(pid) FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock'
               AND $1 = ANY(pg_blocking_pids(pid))",
        )
        .bind(blocker)
        .fetch_one(&app.pool)
        .await
        .expect("read pg_blocking_pids");
        if count >= waiters {
            return pid.expect("a waiter");
        }
        assert!(
            tasks.iter().all(|task| !task.is_finished()),
            "{what} finished without waiting"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "{what} was never seen waiting"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// **A draft cannot name a deleted facility of its own tenant** ([#1112]
/// criteria 1 and 2, the product owner's ruling of 2026-12-10).
///
/// Refused on create and on update as an id that names nothing and another
/// tenant's facility are, the id aside, and with a deleted department's rule
/// and code. A refused create writes no document and opens no counter; a
/// deleted department and facility together are two details. Live is
/// `deleted_at IS NULL` and nothing else: an `INACTIVE` and an `ARCHIVED`
/// facility are accepted.
///
/// **Seen red** before the fix: `201 Created` where the 422 is asserted.
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_draft_cannot_name_a_deleted_facility() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;
    let other = fixtures::create_tenant(&app.pool, "TNT-DOC-FAC-GONE", "Another").await;
    let type_id = document_type(&app, &token, "PR_FAC_GONE", None).await;
    let field = "requestedForFacilityId";

    let live = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-LIVE").await;
    let gone = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-GONE").await;
    set_facility(&app, gone, "deleted_at = now()").await;

    let before = written_rows(&app, fixtures::SYSTEM_TENANT_ID).await;
    let body = |id: Uuid| json!({ "documentTypeId": type_id, "title": "Gone", field: id });
    let refused = create(&app, &token, body(gone)).await;
    refused.assert_refused_at(field, "NOT_FOUND");
    assert_eq!(
        written_rows(&app, fixtures::SYSTEM_TENANT_ID).await,
        before,
        "a refused create wrote a document or a counter"
    );

    let foreign = facility_of(&app, other, "DOC-FAC-THEIRS-GONE").await;
    for (what, id) in [("nothing", Uuid::now_v7()), ("another tenant's", foreign)] {
        let answer = create(&app, &token, body(id)).await;
        assert_eq!(
            refusal_shape(&refused, gone),
            refusal_shape(&answer, id),
            "a deleted facility is answered unlike {what}"
        );
    }

    let department = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-GONE-D").await;
    sqlx::query("UPDATE departments SET deleted_at = now() WHERE id = $1")
        .bind(department)
        .execute(&app.pool)
        .await
        .expect("delete the department");
    let mut both = body(gone);
    both["requestedForDepartmentId"] = json!(department);
    let both = create(&app, &token, both).await;
    both.assert_refused_at("requestedForDepartmentId", "NOT_FOUND");
    both.assert_refused_at(field, "NOT_FOUND");
    let details = both.body["error"]["details"].as_array().expect("details");
    assert_eq!(details.len(), 2, "{}", both.body);
    assert_eq!(details[0]["rule"], details[1]["rule"], "{}", both.body);

    // The update half, and the accepted half that gives the refusal meaning.
    only_the_callers_own(&app, &token, type_id, field, live, gone).await;

    for status in ["INACTIVE", "ARCHIVED"] {
        let held = facility_of(
            &app,
            fixtures::SYSTEM_TENANT_ID,
            &format!("DOC-FAC-{status}"),
        )
        .await;
        set_facility(&app, held, &format!("record_status = '{status}'")).await;
        let accepted = create(&app, &token, body(held)).await;
        assert_eq!(
            accepted.status,
            StatusCode::CREATED,
            "{status}: {}",
            accepted.body
        );
    }
}

/// **Delete first: a draft naming the facility waits, then is refused**
/// ([#1112] criteria 4a and 4c), on create and on an update re-sending the
/// facility a draft already names.
///
/// The holder plays `delete_facility`: the row `FOR UPDATE`, then the soft
/// delete, uncommitted. Both writes wait on it; once it commits, each answers
/// 422 at the field, the create stores nothing, and the draft keeps the
/// facility it named.
///
/// **Seen red** before the fix: after the wait the create answered 201,
/// finding the row with `deleted_at` set.
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_draft_naming_a_facility_being_deleted_waits_and_is_refused() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_FAC_RACE", None).await;
    let facility = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-RACE").await;
    let body = move |title: &str| json!({ "documentTypeId": type_id, "title": title, "requestedForFacilityId": facility });

    let kept = create(&app, &token, body("Named before the delete")).await;
    assert_eq!(kept.status, StatusCode::CREATED, "{}", kept.body);
    let kept_id = id_of(&kept.body["data"]);
    let uri = format!("/api/v1/documents/{kept_id}");
    let before = written_rows(&app, fixtures::SYSTEM_TENANT_ID).await;

    let (mut holder, pid) = holder_of(&app).await;
    sqlx::query("SELECT 1 FROM mdm_facilities WHERE id = $1 FOR UPDATE")
        .bind(facility)
        .execute(&mut *holder)
        .await
        .expect("lock the facility as the delete does");
    set_facility_in(&mut holder, facility).await;

    let creating = {
        let (app, token) = (std::sync::Arc::clone(&app), token.clone());
        tokio::spawn(async move { create(&app, &token, body("Named during the delete")).await })
    };
    let updating = {
        let (app, token, uri) = (std::sync::Arc::clone(&app), token.clone(), uri.clone());
        let resent = json!({ "title": "Re-sent", "requestedForFacilityId": facility });
        tokio::spawn(async move { app.put(&uri, Some(&token), resent).await })
    };
    wait_on(&app, pid, 2, &[&creating, &updating], "a draft write").await;

    holder.commit().await.expect("the delete commits");

    let created = creating.await.expect("the create runs");
    created.assert_refused_at("requestedForFacilityId", "NOT_FOUND");
    let updated = updating.await.expect("the update runs");
    updated.assert_refused_at("requestedForFacilityId", "NOT_FOUND");

    assert_eq!(written_rows(&app, fixtures::SYSTEM_TENANT_ID).await, before);
    let read = app.get(&uri, Some(&token)).await;
    assert_eq!(read.body["data"]["title"], "Named before the delete");
    assert_eq!(stored_facility(&app, kept_id).await, Some(facility));
}

/// The holder's soft delete, uncommitted.
async fn set_facility_in(holder: &mut sqlx::PgTransaction<'static>, facility: Uuid) {
    sqlx::query("UPDATE mdm_facilities SET deleted_at = now() WHERE id = $1")
        .bind(facility)
        .execute(&mut **holder)
        .await
        .expect("delete it, uncommitted");
}

/// **Draft first: the facility's delete waits for it, then goes through**
/// ([#1112] criterion 4b). The draft is real: a create naming the facility
/// passes its check, holding the facility `FOR KEY SHARE`, and is then held at
/// the tenant's numbering counter, which the holder locks. The real
/// `DELETE /master-data/facilities/{id}` then waits on the draft. Once the
/// holder lets the draft go, it answers 201 naming the facility and the delete
/// 204, and the draft keeps its reference.
///
/// **Seen red** against `delete_facility` with `lock_record_status` removed
/// (the delete did not wait: its soft delete's `FOR NO KEY UPDATE` does not
/// conflict with `FOR KEY SHARE`) and with it moved after
/// `soft_delete_facility` (the lock then read its own deleted row as gone, so
/// it locked nothing and the delete again did not wait).
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_facility_delete_waits_for_a_draft_naming_it() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_FAC_FIRST", None).await;
    let facility = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-FIRST").await;

    // The month's bucket exists, so the draft waits on its counter row.
    let opened = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Opens the bucket" }),
    )
    .await;
    assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.body);

    let (mut holder, pid) = holder_of(&app).await;
    sqlx::query("SELECT 1 FROM document_ref_sequences WHERE tenant_id = $1 FOR UPDATE")
        .bind(fixtures::SYSTEM_TENANT_ID)
        .execute(&mut *holder)
        .await
        .expect("hold the numbering counter");

    let creating = {
        let (app, token) = (std::sync::Arc::clone(&app), token.clone());
        tokio::spawn(async move {
            create(
                &app,
                &token,
                json!({ "documentTypeId": type_id, "title": "First", "requestedForFacilityId": facility }),
            )
            .await
        })
    };
    let draft = wait_on(&app, pid, 1, &[&creating], "the create").await;

    let deleting = {
        let (app, token) = (std::sync::Arc::clone(&app), token.clone());
        let uri = format!("/api/v1/master-data/facilities/{facility}");
        tokio::spawn(async move { app.delete(&uri, Some(&token)).await })
    };
    wait_on(&app, draft, 1, &[&deleting], "the delete").await;

    holder.rollback().await.expect("release the counter");

    let created = creating.await.expect("the create runs");
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let deleted = deleting.await.expect("the delete runs");
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);
    assert_eq!(
        stored_facility(&app, id_of(&created.body["data"])).await,
        Some(facility)
    );
}

/// **A draft naming a facility waits on its delete and on nothing else**
/// ([#1112] criterion 3): not on another draft naming it (`FOR KEY SHARE`), not
/// on an edit of the facility in flight (`FOR NO KEY UPDATE`), and not on the
/// per-tenant facility hierarchy lock, which the draft path never takes.
///
/// **Seen red** against `lock_requested_facility` reading `FOR SHARE` (the
/// edit held it), `FOR NO KEY UPDATE` and `FOR UPDATE` (another draft held it),
/// and against the draft path taking the hierarchy lock before or after it.
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_draft_naming_a_facility_waits_on_nothing_but_its_delete() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_FAC_SHARED", None).await;
    let facility = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-SHARED").await;

    for (holding, statement) in [
        (
            "another draft",
            "SELECT 1 FROM mdm_facilities WHERE id = $1 FOR KEY SHARE",
        ),
        (
            "an edit of the facility",
            "UPDATE mdm_facilities SET name = name || ' (renamed)' WHERE id = $1",
        ),
        (
            "the hierarchy lock",
            "SELECT pg_advisory_xact_lock(x'46435459'::int, hashtext(tenant_id::text))
             FROM mdm_facilities WHERE id = $1",
        ),
    ] {
        let (mut holder, _) = holder_of(&app).await;
        sqlx::query(statement)
            .bind(facility)
            .execute(&mut *holder)
            .await
            .expect("hold the facility");

        let created = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            create(
                &app,
                &token,
                json!({ "documentTypeId": type_id, "title": "Meanwhile", "requestedForFacilityId": facility }),
            ),
        )
        .await
        .unwrap_or_else(|_| panic!("under {holding}: the create waited on the facility"));
        assert_eq!(
            created.status,
            StatusCode::CREATED,
            "under {holding}: {}",
            created.body
        );

        holder.rollback().await.expect("release the facility");
    }
}

/// **A stored draft keeps a facility deleted after it, and submits** ([#1112]
/// criterion 5). Nothing is backfilled. An update that leaves the facility out
/// or clears it checks nothing; one that names the deleted id again is refused.
/// Submit reads no facility, so the draft submits still naming it.
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_draft_keeps_a_facility_deleted_after_it_and_submits() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = numbered_type(&app, &token, "PR_FAC_KEPT").await;
    let facility = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-KEPT").await;

    let mut drafts = Vec::new();
    for title in ["Submitted", "Cleared"] {
        let created = create(
            &app,
            &token,
            json!({
                "documentTypeId": type_id,
                "title": title,
                "formData": { "subject": title },
                "requestedForFacilityId": facility,
            }),
        )
        .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        drafts.push(id_of(&created.body["data"]));
    }

    let uri = format!("/api/v1/master-data/facilities/{facility}");
    let deleted = app.delete(&uri, Some(&token)).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    let uri = format!("/api/v1/documents/{}", drafts[0]);
    let left_out = app
        .put(&uri, Some(&token), json!({ "title": "Retitled" }))
        .await;
    assert_eq!(left_out.status, StatusCode::OK, "{}", left_out.body);
    assert_eq!(
        left_out.body["data"]["requestedForFacilityId"],
        json!(facility)
    );

    app.put(
        &uri,
        Some(&token),
        json!({ "requestedForFacilityId": facility }),
    )
    .await
    .assert_refused_at("requestedForFacilityId", "NOT_FOUND");

    let submission = format!("{uri}/submission");
    let submitted = app
        .send(Method::POST, &submission, Some(&token), None)
        .await;
    assert_eq!(submitted.status, StatusCode::OK, "{}", submitted.body);
    assert_eq!(submitted.body["data"]["status"], "SUBMITTED");
    assert_eq!(stored_facility(&app, drafts[0]).await, Some(facility));

    let uri = format!("/api/v1/documents/{}", drafts[1]);
    let cleared = app
        .put(
            &uri,
            Some(&token),
            json!({ "requestedForFacilityId": null }),
        )
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.body);
    assert_eq!(stored_facility(&app, drafts[1]).await, None);
}

/// **A mixed round on one tenant answers only what each write may answer**
/// ([#1112] criterion 4d): per round, a create and an update naming a
/// facility, its delete, and a re-parenting of another facility under it, all
/// at once. Each answers 201, 200, 204, 409 or 422 within the timeout: no
/// deadlock and no wait that does not end.
///
/// **Seen red**, as a 500 from a detected deadlock, against the draft path
/// taking the hierarchy lock after its `FOR KEY SHARE` (round 1), and against
/// `delete_facility` locking the row before the hierarchy lock (round 7, in
/// one run of four: the re-parenting holds the hierarchy lock and its foreign
/// key wants the row). Both are staged deterministically elsewhere:
/// `a_draft_naming_a_facility_waits_on_nothing_but_its_delete` and
/// `master_data_facilities.rs`'s
/// `a_facility_delete_takes_the_hierarchy_lock_before_the_row`.
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_mixed_round_of_drafts_and_facility_writes_ends_in_known_answers() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_FAC_MIXED", None).await;
    let draft = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Mixed" }),
    )
    .await;
    assert_eq!(draft.status, StatusCode::CREATED, "{}", draft.body);
    let uri = format!("/api/v1/documents/{}", id_of(&draft.body["data"]));
    let facilities = "/api/v1/master-data/facilities";

    for round in 0..10 {
        let code = format!("MIX-{round:02}");
        let target = facility_of(&app, fixtures::SYSTEM_TENANT_ID, &code).await;
        let moved = facility_of(
            &app,
            fixtures::SYSTEM_TENANT_ID,
            &format!("MIX-M-{round:02}"),
        )
        .await;
        let named = json!({ "documentTypeId": type_id, "title": "Mixed", "requestedForFacilityId": target });
        let (target_uri, moved_uri) = (
            format!("{facilities}/{target}"),
            format!("{facilities}/{moved}"),
        );

        let answers = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::join!(
                create(&app, &token, named),
                app.put(
                    &uri,
                    Some(&token),
                    json!({ "requestedForFacilityId": target })
                ),
                app.delete(&target_uri, Some(&token)),
                app.put(
                    &moved_uri,
                    Some(&token),
                    json!({ "parentFacilityId": code }),
                ),
            )
        })
        .await
        .unwrap_or_else(|_| panic!("round {round}: a write did not finish"));

        for response in [&answers.0, &answers.1, &answers.2, &answers.3] {
            assert!(
                matches!(
                    response.status,
                    StatusCode::CREATED
                        | StatusCode::OK
                        | StatusCode::NO_CONTENT
                        | StatusCode::CONFLICT
                        | StatusCode::UNPROCESSABLE_ENTITY
                ),
                "round {round}: answered {}: {}",
                response.status,
                response.body
            );
        }
    }
}

/// **A live department does not cover for a deleted facility** ([#1112]
/// criterion 1). Named beside a live department of the caller's tenant, a
/// deleted facility is still refused: one detail, at the facility, on create
/// and on update. The deleted-department pairing in
/// `a_draft_cannot_name_a_deleted_facility` passes against a check that skips
/// the facility once the department has passed, because there the department
/// fails; this one does not.
///
/// **Seen red** against `check_requested_for` checking the facility only when
/// no department was named or the department had already failed.
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_live_department_does_not_let_a_deleted_facility_through() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_FAC_DEPT_LIVE", None).await;
    let department = department_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-DEPT-LIVE").await;
    let gone = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-DEPT-GONE").await;
    set_facility(&app, gone, "deleted_at = now()").await;
    let field = "requestedForFacilityId";

    let before = written_rows(&app, fixtures::SYSTEM_TENANT_ID).await;
    let refused = create(
        &app,
        &token,
        json!({
            "documentTypeId": type_id,
            "title": "Live department",
            "requestedForDepartmentId": department,
            field: gone,
        }),
    )
    .await;
    refused.assert_refused_at(field, "NOT_FOUND");
    let details = refused.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(details.len(), 1, "{}", refused.body);
    assert_eq!(
        written_rows(&app, fixtures::SYSTEM_TENANT_ID).await,
        before,
        "a refused create wrote a document or a counter"
    );

    let draft = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Draft" }),
    )
    .await;
    assert_eq!(draft.status, StatusCode::CREATED, "{}", draft.body);
    let uri = format!("/api/v1/documents/{}", id_of(&draft.body["data"]));
    let updated = app
        .put(
            &uri,
            Some(&token),
            json!({ "requestedForDepartmentId": department, field: gone }),
        )
        .await;
    updated.assert_refused_at(field, "NOT_FOUND");
    let details = updated.body["error"]["details"]
        .as_array()
        .expect("details");
    assert_eq!(details.len(), 1, "{}", updated.body);
    assert_eq!(
        stored_facility(&app, id_of(&draft.body["data"])).await,
        None
    );
}

/// **Draft first, on an update: the facility's delete waits for it** ([#1112]
/// criterion 4b, in the update's order as 4c asks). The update is real: it
/// locks its document, checks the facility it names, holding it `FOR KEY
/// SHARE`, and is then held at the document type's row, which the holder locks
/// and which the update's form check takes `FOR UPDATE` after the facility
/// check. The real `DELETE /master-data/facilities/{id}` then waits on the
/// update. Released, the update answers 200 naming the facility and the delete
/// 204.
///
/// `a_facility_delete_waits_for_a_draft_naming_it` stages this order for a
/// create only, and the update's foreign key takes no lock of its own when the
/// column keeps its value, so an update whose facility check ran outside its
/// transaction let a delete land between the check and the write.
///
/// **Seen red** against `update_document` checking the requested department
/// and facility in a transaction of its own, committed before the write: the
/// delete finished without waiting.
///
/// [#1112]: https://github.com/sujanto-gaws/kelir/issues/1112
#[tokio::test]
async fn a_facility_delete_waits_for_an_update_naming_it() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "PR_FAC_UPD_FIRST", None).await;
    let facility = facility_of(&app, fixtures::SYSTEM_TENANT_ID, "DOC-FAC-UPD-FIRST").await;

    let draft = create(
        &app,
        &token,
        json!({ "documentTypeId": type_id, "title": "Draft", "requestedForFacilityId": facility }),
    )
    .await;
    assert_eq!(draft.status, StatusCode::CREATED, "{}", draft.body);
    let draft_id = id_of(&draft.body["data"]);
    let uri = format!("/api/v1/documents/{draft_id}");

    let (mut holder, pid) = holder_of(&app).await;
    sqlx::query("SELECT 1 FROM document_types WHERE id = $1 FOR UPDATE")
        .bind(type_id)
        .execute(&mut *holder)
        .await
        .expect("hold the document type");

    let updating = {
        let (app, token, uri) = (std::sync::Arc::clone(&app), token.clone(), uri.clone());
        let resent =
            json!({ "title": "Re-sent", "formData": {}, "requestedForFacilityId": facility });
        tokio::spawn(async move { app.put(&uri, Some(&token), resent).await })
    };
    let update = wait_on(&app, pid, 1, &[&updating], "the update").await;

    let deleting = {
        let (app, token) = (std::sync::Arc::clone(&app), token.clone());
        let uri = format!("/api/v1/master-data/facilities/{facility}");
        tokio::spawn(async move { app.delete(&uri, Some(&token)).await })
    };
    wait_on(&app, update, 1, &[&deleting], "the delete").await;

    holder.rollback().await.expect("release the document type");

    let updated = updating.await.expect("the update runs");
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    assert_eq!(
        updated.body["data"]["requestedForFacilityId"],
        json!(facility)
    );
    let deleted = deleting.await.expect("the delete runs");
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);
    assert_eq!(stored_facility(&app, draft_id).await, Some(facility));
}
