//! List definition storage, through the API (#156, FR-RAD-003).
//!
//! The behaviour worth testing here is the wholesale replacement of the two
//! child collections: a caller sends the whole array, so an edit that keeps
//! stale rows or drops the wrong ones is invisible to a test that only checks
//! the list's own columns.

mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::{json, Value};
use uuid::Uuid;

async fn create_list(app: &TestApp, token: &str, body: Value) -> Value {
    let response = app
        .send(Method::POST, "/api/v1/rad/lists", Some(token), Some(body))
        .await;

    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "creating the list failed: {}",
        response.body
    );

    response.body["data"].clone()
}

fn id_of(list: &Value) -> Uuid {
    list["id"]
        .as_str()
        .expect("the response carries an id")
        .parse()
        .expect("the id is a uuid")
}

fn full_list(key: &str) -> Value {
    json!({
        "listKey": key,
        "title": "Purchase requisitions",
        "defaultSort": [{"key": "created_at", "dir": "desc"}],
        "pageSize": 25,
        "columns": [
            {"columnKey": "document_number", "label": "Number", "dataType": "STRING"},
            {"columnKey": "amount", "label": "Amount", "dataType": "NUMBER", "format": "currency"}
        ],
        "filters": [
            {"filterKey": "status", "label": "Status", "filterType": "ENUM", "isDefault": true}
        ]
    })
}

#[tokio::test]
async fn a_list_is_created_with_its_columns_and_filters_and_read_back_in_order() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_list(&app, &token, full_list("pr-list")).await;

    assert_eq!(created["pageSize"], 25);
    assert_eq!(created["status"], "ACTIVE", "the default when none is sent");

    let id = id_of(&created);
    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/lists/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::OK);

    let columns = read.body["data"]["columns"].as_array().expect("columns");
    assert_eq!(columns.len(), 2);
    assert_eq!(
        columns[0]["columnKey"], "document_number",
        "the caller sent an ordered array and gets one back; sort order is \
         storage's business, not the caller's"
    );
    assert_eq!(columns[1]["columnKey"], "amount");
    assert_eq!(
        columns[0]["isSortable"], true,
        "a column omitting isSortable takes the stored default, not false"
    );

    let filters = read.body["data"]["filters"].as_array().expect("filters");
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0]["filterType"], "ENUM");
}

#[tokio::test]
async fn a_page_of_lists_omits_the_children() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    create_list(&app, &token, full_list("pr-page")).await;

    let listed = app
        .send(Method::GET, "/api/v1/rad/lists", Some(&token), None)
        .await;

    assert_eq!(listed.status, StatusCode::OK);
    assert!(
        listed.body["data"][0]["columns"].is_null(),
        "a page of twenty lists would otherwise carry every column of every one"
    );
}

/// Sending a collection replaces the stored set wholesale.
#[tokio::test]
async fn sending_columns_replaces_the_stored_set() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_list(&app, &token, full_list("pr-replace")).await;
    let id = id_of(&created);

    let updated = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/lists/{id}"),
            Some(&token),
            Some(json!({
                "columns": [{"columnKey": "requester", "label": "Requester"}]
            })),
        )
        .await;

    assert_eq!(updated.status, StatusCode::OK, "body {}", updated.body);

    let columns = updated.body["data"]["columns"].as_array().expect("columns");
    assert_eq!(columns.len(), 1, "the two original columns are gone");
    assert_eq!(columns[0]["columnKey"], "requester");

    // The filters were not sent, so they are untouched — the other half of
    // "a collection that *is* sent replaces the stored set".
    assert_eq!(
        updated.body["data"]["filters"]
            .as_array()
            .expect("filters")
            .len(),
        1,
        "a collection the caller did not send must be left alone"
    );

    // And no dead rows are left behind. Soft-deleting the replaced columns
    // would accumulate one per edit per column under a unique index that is
    // partial on `deleted_at IS NULL`.
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM rad_list_columns WHERE list_id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("count is queryable");

    assert_eq!(rows, 1, "replaced columns are removed, not accumulated");
}

#[tokio::test]
async fn a_duplicate_column_key_is_refused_by_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/lists",
            Some(&token),
            Some(json!({
                "listKey": "pr-dupe-column",
                "title": "Duplicated",
                "columns": [
                    {"columnKey": "code", "label": "One"},
                    {"columnKey": "code", "label": "Two"}
                ]
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);

    let paths: Vec<&str> = response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .map(|detail| detail["path"].as_str().unwrap_or_default())
        .collect();

    assert!(
        paths.contains(&"columns.1.columnKey"),
        "the refusal names which one, so a caller can fix it; got {paths:?}"
    );
}

#[tokio::test]
async fn a_page_size_outside_the_stored_bounds_is_refused_by_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = app
        .send(
            Method::POST,
            "/api/v1/rad/lists",
            Some(&token),
            Some(json!({
                "listKey": "pr-bad-page",
                "title": "Bad page size",
                "pageSize": 0
            })),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the constraint would refuse it as a 500; the API refuses it as a 422"
    );
    assert_eq!(response.body["error"]["details"][0]["path"], "pageSize");
}

#[tokio::test]
async fn a_duplicate_list_key_is_a_conflict() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    create_list(&app, &token, full_list("pr-dupe-key")).await;

    let again = app
        .send(
            Method::POST,
            "/api/v1/rad/lists",
            Some(&token),
            Some(full_list("pr-dupe-key")),
        )
        .await;

    assert_eq!(again.status, StatusCode::CONFLICT, "body {}", again.body);
}

#[tokio::test]
async fn an_update_records_the_collections_that_moved() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_list(&app, &token, full_list("pr-audit-list")).await;
    let id = id_of(&created);

    // The title moves; the filters are re-sent identically.
    let response = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/lists/{id}"),
            Some(&token),
            Some(json!({
                "title": "Renamed",
                "filters": [
                    {"filterKey": "status", "label": "Status", "filterType": "ENUM", "isDefault": true}
                ]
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

    assert_eq!(old_value["title"], "Purchase requisitions");
    assert_eq!(new_value["title"], "Renamed");
    assert!(
        new_value.get("filters").is_none(),
        "re-sending an identical collection changed nothing, so it is not in the \
         record: a caller that always sends the whole list would otherwise write \
         a change record on every save; got {new_value}"
    );
}

#[tokio::test]
async fn a_deleted_list_is_gone_from_reads() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let created = create_list(&app, &token, full_list("pr-delete-list")).await;
    let id = id_of(&created);

    let deleted = app
        .send(
            Method::DELETE,
            &format!("/api/v1/rad/lists/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/lists/{id}"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(read.status, StatusCode::NOT_FOUND);
}

// -- A column's dataType, format and width (#972) ---------------------------

/// The three optional column fields, each `VARCHAR(40)` (§5.7).
const OPTIONAL_FIELDS: [&str; 3] = ["dataType", "format", "width"];

/// A list whose second column holds `value` in `field`.
fn with_second(key: &str, field: &str, value: &str) -> Value {
    json!({
        "listKey": key,
        "title": "Bounded",
        "columns": [
            {"columnKey": "code", "label": "Code"},
            {"columnKey": "amount", "label": "Amount", field: value}
        ]
    })
}

/// The `(path, rule, code, message)` of every detail of a refusal.
fn refusal(response: &common::TestResponse) -> Vec<(String, String, String, String)> {
    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body {}",
        response.body
    );
    assert_eq!(response.body["error"]["code"], "VALIDATION_ERROR");

    response.body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .map(|detail| {
            let text = |name: &str| detail[name].as_str().unwrap_or_default().to_owned();
            (text("path"), text("rule"), text("code"), text("message"))
        })
        .collect()
}

fn too_long(path: &str) -> (String, String, String, String) {
    (
        path.to_owned(),
        "maxLength".to_owned(),
        "TOO_LONG".to_owned(),
        format!("{path} must be at most 40 characters"),
    )
}

/// The stored `data_type`, `format` and `width` of a list's column.
async fn stored(app: &TestApp, list: Uuid, key: &str) -> [Option<String>; 3] {
    let (data_type, format, width): (Option<String>, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT data_type, format, width FROM rad_list_columns
             WHERE list_id = $1 AND column_key = $2",
        )
        .bind(list)
        .bind(key)
        .fetch_one(&app.pool)
        .await
        .expect("the column is stored");

    [data_type, format, width]
}

/// **#972 criterion 1.** 41 characters is a 422 at the field's path, never the
/// 500 `VARCHAR(40)` answered.
#[tokio::test]
async fn a_create_with_an_over_long_column_field_is_refused_by_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for field in OPTIONAL_FIELDS {
        let response = app
            .send(
                Method::POST,
                "/api/v1/rad/lists",
                Some(&token),
                Some(with_second(
                    &format!("long-{field}"),
                    field,
                    &"x".repeat(41),
                )),
            )
            .await;

        assert_eq!(
            refusal(&response),
            [too_long(&format!("columns.1.{field}"))]
        );
    }
}

/// **#972 criterion 2.** The same on update, and the stored columns stay.
#[tokio::test]
async fn an_update_with_an_over_long_column_field_is_refused_and_changes_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let created = create_list(&app, &token, full_list("long-update")).await;
    let id = id_of(&created);

    for field in OPTIONAL_FIELDS {
        let columns = with_second("unused", field, &"x".repeat(41))["columns"].clone();
        let response = app
            .send(
                Method::PUT,
                &format!("/api/v1/rad/lists/{id}"),
                Some(&token),
                Some(json!({ "columns": columns })),
            )
            .await;

        assert_eq!(
            refusal(&response),
            [too_long(&format!("columns.1.{field}"))]
        );
    }

    let read = app
        .send(
            Method::GET,
            &format!("/api/v1/rad/lists/{id}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(read.body["data"]["columns"], created["columns"]);
}

/// **#972 criteria 3 and 4.** 40 characters, multi-byte ones included, store
/// and read back as sent; the count is on the trimmed value, which is stored.
#[tokio::test]
async fn forty_characters_store_and_are_counted_after_the_trim() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let wide = "字".repeat(40);
    let padded = format!(" {}\t", "x".repeat(40));

    for field in OPTIONAL_FIELDS {
        for (key, sent, kept) in [
            (format!("wide-{field}"), wide.clone(), wide.clone()),
            (format!("padded-{field}"), padded.clone(), "x".repeat(40)),
        ] {
            let created = create_list(&app, &token, with_second(&key, field, &sent)).await;

            assert_eq!(created["columns"][1][field], kept.as_str(), "{key}");

            let read = app
                .send(
                    Method::GET,
                    &format!("/api/v1/rad/lists/{}", id_of(&created)),
                    Some(&token),
                    None,
                )
                .await;
            assert_eq!(read.body["data"]["columns"][1][field], kept.as_str());
        }

        let over = format!(" {}", "x".repeat(41));
        let response = app
            .send(
                Method::POST,
                "/api/v1/rad/lists",
                Some(&token),
                Some(with_second(&format!("over-{field}"), field, &over)),
            )
            .await;
        assert_eq!(
            refusal(&response),
            [too_long(&format!("columns.1.{field}"))]
        );
    }
}

/// **#972 criterion 5.** A blank value is absent: stored NULL, read back
/// `null`, never counted. A visible value keeps an invisible edge.
#[tokio::test]
async fn a_blank_column_field_is_stored_null_and_an_invisible_edge_is_kept() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let blanks = [
        String::new(),
        "   ".to_owned(),
        "\u{200B}".to_owned(),
        "\u{200B}".repeat(41),
    ];

    for (index, field) in OPTIONAL_FIELDS.into_iter().enumerate() {
        for (round, blank) in blanks.iter().enumerate() {
            let key = format!("blank-{field}-{round}");
            let created = create_list(&app, &token, with_second(&key, field, blank)).await;
            let id = id_of(&created);

            assert!(created["columns"][1][field].is_null(), "{field} {blank:?}");
            assert_eq!(stored(&app, id, "amount").await[index], None);

            let read = app
                .send(
                    Method::GET,
                    &format!("/api/v1/rad/lists/{id}"),
                    Some(&token),
                    None,
                )
                .await;
            assert!(read.body["data"]["columns"][1][field].is_null());
        }

        let key = format!("edge-{field}");
        let created = create_list(&app, &token, with_second(&key, field, " x\u{200B} ")).await;
        assert_eq!(
            stored(&app, id_of(&created), "amount").await[index].as_deref(),
            Some("x\u{200B}")
        );
    }
}

/// **#972 criterion 6.** Every offender in one 422, in column order, beside a
/// duplicate key, on create and on update alike.
#[tokio::test]
async fn every_over_long_column_field_is_in_one_refusal() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let created = create_list(&app, &token, full_list("long-many")).await;
    let long = "x".repeat(41);
    let columns = json!([
        {"columnKey": "code", "label": "One", "dataType": long, "format": long, "width": long},
        {"columnKey": "code", "label": "Two", "format": long}
    ]);

    let on_create = app
        .send(
            Method::POST,
            "/api/v1/rad/lists",
            Some(&token),
            Some(json!({"listKey": "long-many-2", "title": "Many", "columns": columns})),
        )
        .await;
    let on_update = app
        .send(
            Method::PUT,
            &format!("/api/v1/rad/lists/{}", id_of(&created)),
            Some(&token),
            Some(json!({ "columns": columns })),
        )
        .await;

    for response in [on_create, on_update] {
        let told: Vec<(String, String)> = refusal(&response)
            .into_iter()
            .map(|(path, _, code, _)| (path, code))
            .collect();

        assert_eq!(
            told,
            [
                ("columns.0.dataType", "TOO_LONG"),
                ("columns.0.format", "TOO_LONG"),
                ("columns.0.width", "TOO_LONG"),
                ("columns.1.format", "TOO_LONG"),
                ("columns.1.columnKey", "DUPLICATE"),
            ]
            .map(|(path, code)| (path.to_owned(), code.to_owned()))
        );
    }
}

/// **#972 criterion 4, at the shared bound.** `bounded` counts the trimmed
/// value for every field it guards, not only the three #972 added: a column's
/// `columnKey` and `label`, padded past their bounds of 64 and 200, are stored
/// trimmed and so are accepted. The three new fields reach `bounded` already
/// trimmed by `non_blank`, so they cannot show a count taken before the trim;
/// these two can.
#[tokio::test]
async fn a_padded_column_key_and_label_at_their_bounds_are_accepted_trimmed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let key = "k".repeat(64);
    let label = "x".repeat(200);

    let created = create_list(
        &app,
        &token,
        json!({
            "listKey": "padded-bounds",
            "title": "Padded",
            "columns": [{"columnKey": format!(" {key}\t"), "label": format!("  {label} ")}]
        }),
    )
    .await;

    assert_eq!(created["columns"][0]["columnKey"], key.as_str());
    assert_eq!(created["columns"][0]["label"], label.as_str());
}
