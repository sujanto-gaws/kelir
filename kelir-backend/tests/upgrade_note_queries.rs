//! The two SQL queries `CHANGELOG.md`'s upgrade notes print list what the
//! server refuses, and nothing it takes (#1197, the `v1.1.0` run's scope
//! trace).
//!
//! An operator runs each query against a `v1.0.0` database before upgrading,
//! to find the stored values the new release would refuse at their next
//! write. A query that lists too little leaves a refusal to be met in
//! production; one that lists too much sends the operator to change values
//! that need no change. Nothing ran either query until now.
//!
//! **How each is held.** The query is read out of `CHANGELOG.md`, so the text
//! an operator copies is the text that runs. Each candidate value is put to
//! the server through the API, which says whether it is refused, and is
//! written into a row directly, as a `v1.0.0` database could hold it. The
//! query must list the row exactly when the server refused the value.
//!
//! **Catches:** a query that no longer parses, that misses a class of value
//! the server refuses, or that lists a class the server takes; and a server
//! that starts or stops refusing a class without the note following. The
//! second test holds the note's four sentences on when the refusal is met.
//! **Does not catch:** a class of value no candidate here stands for, or a
//! refusal the note does not print a query for.
//!
//! **The note read** is `[Unreleased]`'s if it prints the query, else the
//! newest released section's that does, so the commit that cuts a release
//! stays green.

mod common;

use axum::http::StatusCode;
use common::{definition_fixtures::approval_workflow, fixtures::SYSTEM_TENANT_ID, TestApp};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

const DEFINITIONS: &str = "/api/v1/workflow/definitions";
const TYPES: &str = "/api/v1/document-types";

/// The first fenced `sql` block under an `### Upgrade notes` heading that
/// names `table`, with the list item's indentation taken off.
fn note_query(table: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../CHANGELOG.md");
    let changelog = std::fs::read_to_string(&path).expect("read CHANGELOG.md");

    let (mut in_notes, mut block): (bool, Option<Vec<&str>>) = (false, None);
    for line in changelog.lines() {
        let trimmed = line.trim_start();
        if let Some(lines) = block.as_mut() {
            if trimmed.starts_with("```") {
                let query = lines.join("\n");
                if query.contains(table) {
                    return query.trim().trim_end_matches(';').to_string();
                }
                block = None;
            } else {
                lines.push(trimmed);
            }
        } else if line.starts_with("## ") {
            in_notes = false;
        } else if line.starts_with("### ") {
            in_notes = line.trim_end() == "### Upgrade notes";
        } else if in_notes && trimmed.starts_with("```sql") {
            block = Some(Vec::new());
        }
    }
    panic!("CHANGELOG.md: no upgrade note prints a sql block naming {table}");
}

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid")
}

// ---------------------------------------------------------------------------
// The hook priority (#1167, JWSS R-30)
// ---------------------------------------------------------------------------

/// [`approval_workflow`] with one hook entry on its first transition, under
/// `list`: `guards` or `actions`. `priority` absent leaves the member out.
fn with_hook(key: &str, list: &str, priority: Option<Value>) -> Value {
    let mut entry = json!({ "handler": "core:continue_always" });
    if let Some(priority) = priority {
        entry["priority"] = priority;
    }
    let mut definition = approval_workflow(key);
    definition["transitions"][0][list] = json!([entry]);
    definition
}

/// Writes `definition` as a row, past the API: what a `v1.0.0` database holds.
async fn stored(app: &TestApp, key: &str, status: &str, definition: &Value) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workflow_definitions
             (id, tenant_id, workflow_key, name, version, jwss_version, definition_json,
              initial_state, status, published_at)
         VALUES ($1, $2, $3, 'Stored', 1, '1.0.0', $4, 'MANAGER_APPROVAL', $5,
                 CASE WHEN $5 = 'DRAFT' THEN NULL ELSE now() END)",
    )
    .bind(id)
    .bind(SYSTEM_TENANT_ID)
    .bind(key)
    .bind(definition)
    .bind(status)
    .execute(&app.pool)
    .await
    .expect("write the stored definition");
    id
}

/// The `(workflow_key, status)` pairs the note's query lists.
async fn listed_workflows(app: &TestApp) -> Vec<(String, String)> {
    sqlx::query(&note_query("workflow_definitions"))
        .fetch_all(&app.pool)
        .await
        .expect("the upgrade note's hook-priority query runs")
        .iter()
        .map(|row| (row.get("workflow_key"), row.get("status")))
        .collect()
}

async fn create(app: &TestApp, token: &str, key: &str, definition: &Value) -> common::TestResponse {
    app.post(
        DEFINITIONS,
        Some(token),
        json!({ "workflowKey": key, "name": "Standard approval", "definition": definition }),
    )
    .await
}

/// Every priority the note names, each side of both bounds, and the shapes
/// that are not a number, on a guard and on an action.
fn priorities() -> Vec<(&'static str, Option<Value>)> {
    vec![
        ("absent", None),
        ("zero", Some(json!(0))),
        ("three_hundred", Some(json!(300))),
        ("the_top", Some(json!(32767))),
        ("a_whole_float", Some(json!(7.0))),
        ("below_zero", Some(json!(-1))),
        ("past_the_top", Some(json!(32768))),
        ("past_an_i32", Some(json!(5_000_000_000_i64))),
        ("a_fraction", Some(json!(1.5))),
        ("a_small_fraction", Some(json!(0.5))),
        ("a_string", Some(json!("5"))),
        ("a_null", Some(Value::Null)),
        ("a_boolean", Some(json!(true))),
        ("an_array", Some(json!([1]))),
    ]
}

/// **Seen red**, each by one change to the query as it ran here: without the
/// `trunc` line `a_fraction` is taken for clean; with `BETWEEN 0 AND 32768`
/// `past_the_top` is; with `'guards'` alone every action case is.
#[tokio::test]
async fn the_hook_priority_query_lists_what_a_save_refuses() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut refused_keys = Vec::new();
    for list in ["guards", "actions"] {
        for (name, priority) in priorities() {
            let sent = format!("sent_{list}_{name}");
            let answer = create(
                &app,
                &token,
                &sent,
                &with_hook(&sent, list, priority.clone()),
            )
            .await;
            let refused = match answer.status {
                StatusCode::CREATED => false,
                StatusCode::UNPROCESSABLE_ENTITY => true,
                other => panic!("{list} {name}: a save answered {other}: {}", answer.body),
            };
            // A refusal for any other reason would make the comparison empty.
            assert!(
                !refused || answer.body.to_string().contains("priority"),
                "{list} {name}: refused, and not for its priority: {}",
                answer.body
            );

            let key = format!("kept_{list}_{name}");
            stored(&app, &key, "DRAFT", &with_hook(&key, list, priority)).await;
            if refused {
                refused_keys.push(key);
            }
        }
    }

    // The bounds are the note's own: the server must refuse both sides of them.
    for expected in ["below_zero", "past_the_top", "a_fraction", "a_string"] {
        assert!(
            refused_keys
                .iter()
                .any(|key| key == &format!("kept_guards_{expected}")),
            "the server took a guard priority the note says it refuses: {expected}"
        );
    }
    assert!(
        !refused_keys
            .iter()
            .any(|key| key == "kept_guards_the_top" || key == "kept_guards_zero"),
        "the server refused a priority inside 0 to 32767: {refused_keys:?}"
    );

    let mut listed: Vec<String> = listed_workflows(&app)
        .await
        .into_iter()
        .map(|(key, _)| key)
        .filter(|key| key.starts_with("kept_"))
        .collect();
    listed.sort();
    refused_keys.sort();
    assert_eq!(
        listed, refused_keys,
        "the note's query (left) and the server's refusals (right) differ"
    );

    // Nothing the API stored is listed: the server keeps out what the query finds.
    assert!(
        !listed_workflows(&app)
            .await
            .iter()
            .any(|(key, _)| key.starts_with("sent_")),
        "the query lists a definition the API stored"
    );
}

/// The query's other clauses: it names the status, so an operator can tell a
/// running revision from a draft; it skips a deleted row; and it lists a row
/// once however many of its entries are out of range.
#[tokio::test]
async fn the_hook_priority_query_names_the_status_and_skips_deleted_rows() {
    let app = TestApp::spawn().await;

    let bad = |key: &str| {
        let mut definition = with_hook(key, "guards", Some(json!(40_000)));
        definition["transitions"][1]["actions"] =
            json!([{ "handler": "core:continue_always", "priority": -5 }]);
        definition
    };
    for status in ["DRAFT", "ACTIVE", "DEPRECATED"] {
        let key = format!("held_{}", status.to_lowercase());
        stored(&app, &key, status, &bad(&key)).await;
    }
    let gone = stored(&app, "held_gone", "DRAFT", &bad("held_gone")).await;
    sqlx::query("UPDATE workflow_definitions SET deleted_at = now() WHERE id = $1")
        .bind(gone)
        .execute(&app.pool)
        .await
        .expect("delete one");
    // A definition with no transitions member at all, and one with no hooks.
    stored(&app, "held_empty", "DRAFT", &json!({})).await;
    stored(
        &app,
        "held_plain",
        "DRAFT",
        &approval_workflow("held_plain"),
    )
    .await;

    let mut listed = listed_workflows(&app).await;
    listed.sort();
    assert_eq!(
        listed,
        vec![
            ("held_active".to_string(), "ACTIVE".to_string()),
            ("held_deprecated".to_string(), "DEPRECATED".to_string()),
            ("held_draft".to_string(), "DRAFT".to_string()),
        ]
    );
}

/// The note's four sentences on when the refusal is met, on a draft that
/// holds a priority out of range: a save that sends the definition is
/// refused; a name-only edit and an empty-body revision are not; and the
/// publish is, so nothing out of range becomes active.
#[tokio::test]
async fn a_stored_priority_out_of_range_is_refused_only_where_the_note_says() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let definition = with_hook("wf_legacy", "guards", Some(json!(40_000)));
    let id = stored(&app, "wf_legacy", "DRAFT", &definition).await;
    common::fixtures::create_role_with_permissions(&app.pool, SYSTEM_TENANT_ID, "WF-APPROVER", &[])
        .await;
    let uri = format!("{DEFINITIONS}/{id}");

    let renamed = app
        .put(&uri, Some(&token), json!({ "name": "Renamed" }))
        .await;
    assert_eq!(
        renamed.status,
        StatusCode::OK,
        "a name-only edit: {}",
        renamed.body
    );

    let resent = app
        .put(&uri, Some(&token), json!({ "definition": definition }))
        .await;
    assert_eq!(
        resent.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a save that sends the definition: {}",
        resent.body
    );
    assert!(
        resent.body.to_string().contains("priority"),
        "{}",
        resent.body
    );

    let published = app
        .post(&format!("{uri}/publication"), Some(&token), json!({}))
        .await;
    assert_eq!(
        published.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a priority out of range reached ACTIVE: {}",
        published.body
    );
    let status: String =
        sqlx::query_scalar("SELECT status FROM workflow_definitions WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the status");
    assert_eq!(status, "DRAFT");

    // An empty-body revision copies a published revision's definition as it
    // is. A `v1.0.0` database can hold one that is ACTIVE and out of range.
    let active = stored(
        &app,
        "wf_running",
        "ACTIVE",
        &with_hook("wf_running", "guards", Some(json!(40_000))),
    )
    .await;
    let revision = app
        .post(
            &format!("{DEFINITIONS}/{active}/revisions"),
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(
        revision.status,
        StatusCode::CREATED,
        "an empty-body revision: {}",
        revision.body
    );
    let copy = id_of(&revision.body["data"]);
    let republished = app
        .post(
            &format!("{DEFINITIONS}/{copy}/publication"),
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(
        republished.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the copied draft reached ACTIVE: {}",
        republished.body
    );
}

// ---------------------------------------------------------------------------
// The document-type code and category (#1153, DTDS R-5)
// ---------------------------------------------------------------------------

/// The `(type_code, category)` pairs the note's query lists.
async fn listed_types(app: &TestApp) -> Vec<(String, Option<String>)> {
    sqlx::query(&note_query("document_types"))
        .fetch_all(&app.pool)
        .await
        .expect("the upgrade note's document-type query runs")
        .iter()
        .map(|row| (row.get("type_code"), row.get("category")))
        .collect()
}

/// **Seen red**, each by one change to the query as it ran here: without the
/// `length` line the 61-character code is taken for clean; without `btrim`
/// the padded category is listed; without `translate` the lower-case code is.
#[tokio::test]
async fn the_document_type_query_lists_what_a_create_refuses() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let sixty = format!("S{}", "X".repeat(59));
    let sixty_one = format!("T{}", "X".repeat(60));
    // (typeCode, category) as a client would send them.
    let candidates: Vec<(String, Option<&str>)> = vec![
        ("PLAIN".into(), None),
        ("WITH_DIGITS_9".into(), Some("FINANCE")),
        ("lower_case".into(), None),
        ("Mixed_Case".into(), Some("HR_2")),
        (sixty, None),
        ("PADDED_CAT".into(), Some("\tPROC ")),
        ("EMPTY_CAT".into(), Some("")),
        ("BLANK_CAT".into(), Some("   ")),
        ("with-hyphen".into(), None),
        ("with space".into(), None),
        ("9_LEADS".into(), None),
        ("_LEADS".into(), None),
        ("ÉCOLE".into(), None),
        ("école".into(), None),
        (sixty_one, None),
        ("WORD_CAT".into(), Some("Procurement")),
        ("SPACED_CAT".into(), Some("HUMAN RESOURCES")),
        ("DIGIT_CAT".into(), Some("9LIVES")),
        ("ACCENT_CAT".into(), Some("CAFÉ")),
    ];

    let mut expected = Vec::new();
    for (index, (code, category)) in candidates.iter().enumerate() {
        let mut body = json!({ "typeCode": code, "name": "A type" });
        if let Some(category) = category {
            body["category"] = json!(category);
        }
        let answer = app.post(TYPES, Some(&token), body).await;
        let refused = match answer.status {
            StatusCode::CREATED => false,
            StatusCode::UNPROCESSABLE_ENTITY => true,
            other => panic!(
                "{code:?} {category:?}: a create answered {other}: {}",
                answer.body
            ),
        };

        // The same pair as a stored row, exactly as sent: `v1.0.0` stored a
        // code and a category as they came.
        let id = if refused {
            let placeholder = app
                .post(
                    TYPES,
                    Some(&token),
                    json!({ "typeCode": format!("HOLDER_{index}"), "name": "A type" }),
                )
                .await;
            assert_eq!(
                placeholder.status,
                StatusCode::CREATED,
                "{}",
                placeholder.body
            );
            id_of(&placeholder.body["data"])
        } else {
            id_of(&answer.body["data"])
        };
        sqlx::query("UPDATE document_types SET type_code = $2, category = $3 WHERE id = $1")
            .bind(id)
            .bind(code)
            .bind(category)
            .execute(&app.pool)
            .await
            .expect("store the pair as sent");
        if refused {
            expected.push(code.clone());
        }
    }

    for code in ["with-hyphen", "with space", "WORD_CAT"] {
        assert!(
            expected.iter().any(|refused| refused == code),
            "the server took a value the note says it refuses: {code}"
        );
    }
    assert!(
        !expected
            .iter()
            .any(|refused| refused == "PLAIN" || refused == "lower_case"),
        "the server refused a code the note says it takes: {expected:?}"
    );

    let sent: Vec<&String> = candidates.iter().map(|(code, _)| code).collect();
    let mut listed: Vec<String> = listed_types(&app)
        .await
        .into_iter()
        .map(|(code, _)| code)
        .filter(|code| sent.contains(&code))
        .collect();
    listed.sort();
    expected.sort();
    assert_eq!(
        listed, expected,
        "the note's query (left) and the server's refusals (right) differ"
    );
}

/// A deleted type is not listed, and a listed row carries its category.
#[tokio::test]
async fn the_document_type_query_skips_deleted_types() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut ids = Vec::new();
    for code in ["KEPT_ONE", "GONE_ONE"] {
        let created = app
            .post(
                TYPES,
                Some(&token),
                json!({ "typeCode": code, "name": "A type" }),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        ids.push(id_of(&created.body["data"]));
    }
    sqlx::query("UPDATE document_types SET type_code = 'kept-one', category = 'Human resources' WHERE id = $1")
        .bind(ids[0])
        .execute(&app.pool)
        .await
        .expect("the kept row");
    sqlx::query(
        "UPDATE document_types SET type_code = 'gone-one', deleted_at = now() WHERE id = $1",
    )
    .bind(ids[1])
    .execute(&app.pool)
    .await
    .expect("the deleted row");

    let listed: Vec<_> = listed_types(&app)
        .await
        .into_iter()
        .filter(|(code, _)| code.ends_with("-one"))
        .collect();
    assert_eq!(
        listed,
        vec![("kept-one".to_string(), Some("Human resources".to_string()))]
    );
}
