//! `?dryRun=true` on the three workflow definition writes: create, update and
//! new revision (FR-API-009, [#1140], Kelir Studio's K5).
//!
//! `rad_form_dry_run.rs` says what a dry run is. A workflow's publish asks the
//! tenant two things a save does not, whether its roles and its departments
//! are live, and the dry run asks both in the save's transaction before it
//! rolls back, so `publishDetails` is what the publication route would refuse.
//!
//! [#1140]: https://github.com/sujanto-gaws/kelir/issues/1140

mod common;

use axum::http::{Method, StatusCode};
use common::definition_fixtures::{
    approval_workflow, assert_documented, assert_same_refusal, caller_holding, dry, ledger, post,
    put, reported, row_text, three_writes, workflow_save_refusals,
};
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

const DEFINITIONS: &str = "/api/v1/workflow/definitions";

/// A definition, built under a key.
type Build<'a> = &'a dyn Fn(&str) -> Value;

fn body(key: &str, definition: Value) -> Value {
    json!({ "workflowKey": key, "name": "Standard approval", "definition": definition })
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
    id_of(
        &app.post(DEFINITIONS, Some(token), body(key, definition))
            .await,
    )
}

async fn publish(app: &TestApp, token: &str, id: Uuid) -> common::TestResponse {
    app.post(
        &format!("{DEFINITIONS}/{id}/publication"),
        Some(token),
        json!({}),
    )
    .await
}

async fn approver_role(app: &TestApp) {
    fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "WF-APPROVER",
        &[],
    )
    .await;
}

/// **Criterion 2: every refusal answers the same with and without the flag.**
/// Each definition `workflow_definitions.rs` and `workflow_conditions.rs`
/// refuse at save (`definition_fixtures::workflow_save_refusals`), sent to all
/// three writes, then the refusals that are not about the definition: a key
/// that exists (409), a published revision edited (422 `NOT_A_DRAFT`), an id
/// that names nothing (404) and a blank name (422 `REQUIRED`).
///
/// **Seen red** with `validate_create` skipped under a dry run.
#[tokio::test]
async fn every_refusal_answers_the_same_with_and_without_dry_run() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    approver_role(&app).await;

    let draft_id = draft(&app, &token, "wf_draft", approval_workflow("wf_draft")).await;
    let live_id = draft(&app, &token, "wf_live", approval_workflow("wf_live")).await;
    assert_eq!(publish(&app, &token, live_id).await.status, StatusCode::OK);
    let nothing = Uuid::now_v7();

    let fixtures = workflow_save_refusals();
    assert_eq!(fixtures.len(), 9, "a refusal fixture went missing");
    for (name, definition) in fixtures {
        let edit = json!({ "definition": definition });
        let create = body("wf_new", definition);
        for (method, uri, request) in three_writes(DEFINITIONS, create, draft_id, edit) {
            let case = format!("{name}: {method} {uri}");
            let refused = assert_same_refusal(&app, &token, method, &uri, request, &case).await;
            assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY, "{case}");
        }
    }

    let blank =
        json!({ "workflowKey": "b", "name": "\u{200B}", "definition": approval_workflow("b") });
    let others = [
        post(DEFINITIONS, body("wf_draft", approval_workflow("wf_draft"))),
        put(
            format!("{DEFINITIONS}/{live_id}"),
            json!({ "name": "Renamed" }),
        ),
        put(format!("{DEFINITIONS}/{nothing}"), json!({ "name": "N" })),
        post(format!("{DEFINITIONS}/{nothing}/revisions"), json!({})),
        post(DEFINITIONS, blank),
    ];
    let mut statuses = Vec::new();
    for (method, uri, request) in others {
        let case = format!("{method} {uri}");
        let refused = assert_same_refusal(&app, &token, method, &uri, request, &case).await;
        statuses.push(refused.status.as_u16());
    }
    assert_eq!(statuses, [409, 422, 404, 404, 422]);
}

/// **Criterion 3 and the update and revision halves: nothing is stored,
/// projected, audited or numbered, and the revision read is byte-identical.**
///
/// **Seen red** with `checked`'s rollback made a commit.
#[tokio::test]
async fn a_dry_run_of_each_write_stores_nothing_and_changes_nothing() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    approver_role(&app).await;

    let draft_id = draft(&app, &token, "wf_kept", approval_workflow("wf_kept")).await;
    let live_id = draft(
        &app,
        &token,
        "wf_kept_live",
        approval_workflow("wf_kept_live"),
    )
    .await;
    assert_eq!(publish(&app, &token, live_id).await.status, StatusCode::OK);

    let draft_row = row_text(&app, "workflow_definitions", draft_id).await;
    let live_row = row_text(&app, "workflow_definitions", live_id).await;
    let before = ledger(&app).await;

    let checks = [
        app.post(
            &dry(DEFINITIONS),
            Some(&token),
            body("wf_unborn", approval_workflow("wf_unborn")),
        )
        .await,
        app.put(
            &dry(&format!("{DEFINITIONS}/{draft_id}")),
            Some(&token),
            json!({ "name": "Renamed", "description": "Changed" }),
        )
        .await,
        app.post(
            &dry(&format!("{DEFINITIONS}/{live_id}/revisions")),
            Some(&token),
            json!({ "name": "Next" }),
        )
        .await,
    ];
    for (index, check) in checks.iter().enumerate() {
        assert!(reported(check, &format!("write {index}")).is_empty());
    }

    assert_eq!(ledger(&app).await, before, "a dry run wrote");
    assert_eq!(
        row_text(&app, "workflow_definitions", draft_id).await,
        draft_row
    );
    assert_eq!(
        row_text(&app, "workflow_definitions", live_id).await,
        live_row
    );

    let next = app
        .post(
            &format!("{DEFINITIONS}/{live_id}/revisions"),
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(next.status, StatusCode::CREATED, "{}", next.body);
    assert_eq!(next.body["data"]["version"], 2, "{}", next.body);
}

/// **Criterion 4: the write's own permission.** A reader gets 403 on each
/// write's dry run, as on the write, and can still read.
///
/// **Seen red** with `update_definition`'s permission skipped under a dry run.
#[tokio::test]
async fn a_dry_run_needs_the_writes_own_permission() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let id = draft(&app, &token, "wf_guarded", approval_workflow("wf_guarded")).await;

    let reader = caller_holding(&app, false, &["workflow:definition:read"]).await;

    let create = body("wf_reader", approval_workflow("wf_reader"));
    for (method, uri, request) in three_writes(DEFINITIONS, create, id, json!({ "name": "R" })) {
        let refused = assert_same_refusal(&app, &reader, method, &uri, request, &uri).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{uri}");
    }

    let read = app.get(&format!("{DEFINITIONS}/{id}"), Some(&reader)).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
}

/// **Another tenant's definition is 404 to a dry run, as to the write.**
#[tokio::test]
async fn another_tenants_definition_is_not_found_by_a_dry_run() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", common::ADMIN_USERNAME, common::ADMIN_PASSWORD)
        .await;
    let id = draft(&app, &token, "wf_theirs", approval_workflow("wf_theirs")).await;

    let outsider = caller_holding(
        &app,
        true,
        &[
            "workflow:definition:create",
            "workflow:definition:update",
            "workflow:definition:read",
        ],
    )
    .await;

    for (method, uri) in [
        (Method::PUT, format!("{DEFINITIONS}/{id}")),
        (Method::POST, format!("{DEFINITIONS}/{id}/revisions")),
    ] {
        let refused =
            assert_same_refusal(&app, &outsider, method, &uri, json!({ "name": "X" }), &uri).await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{uri}");
    }
}

/// **Each publish-only check, reported as the publication route refuses it.**
/// A draft holding the definition is stored and published, and its 422's
/// details are what a dry run of each of the three writes reports for the same
/// definition: a dead role (D-111), a dead department (D-142), an unbuilt
/// condition path (D-115) and a scope on a `ROLE` rule (D-114). The clean
/// definition is publishable, and publishes.
///
/// **Seen red** twice: with `checked` running only the pure checks (the role
/// and department cases reported nothing), and with an update's dry run
/// checking the revision as it was before the edit, not as saved.
#[tokio::test]
async fn each_publish_only_check_is_reported_as_the_publication_refuses_it() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let conditioned = |key: &str| {
        let mut definition = approval_workflow(key);
        definition["transitions"][0]["condition"] = json!({ "==": [{ "var": "document.foo" }, 1] });
        definition
    };
    let in_department = |key: &str| {
        let rule = json!({ "assigneeType": "DEPARTMENT_ROLE", "roleCode": "WF-APPROVER",
                           "departmentScope": "NO-SUCH-DEPT" });
        let mut definition = approval_workflow(key);
        definition["states"][0]["task"]["assignment"] = rule.clone();
        definition["transitions"][0]["allowedBy"] = rule;
        definition
    };
    let scoped = |key: &str| {
        let mut definition = approval_workflow(key);
        definition["states"][0]["task"]["assignment"] = json!({ "assigneeType": "ROLE", "roleCode": "WF-APPROVER", "departmentScope": "SALES" });
        definition
    };

    // The dead role first, before the role exists.
    let cases: [(&str, Build, &str); 5] = [
        ("dead role", &approval_workflow, "ROLE_NOT_LIVE"),
        ("dead department", &in_department, "DEPARTMENT_NOT_LIVE"),
        ("unbuilt path", &conditioned, "CONDITION_PATH_NOT_BUILT"),
        ("scope on a role rule", &scoped, "ROLE_TAKES_NO_SCOPE"),
        ("nothing", &approval_workflow, ""),
    ];

    for (index, (case, build, code)) in cases.into_iter().enumerate() {
        if index == 1 {
            approver_role(&app).await;
        }
        let plain = draft(
            &app,
            &token,
            &format!("wf_plain_{index}"),
            approval_workflow("p"),
        )
        .await;

        let mut reports = Vec::new();
        let create = body(&format!("wf_dry_{index}"), build("d"));
        let edit = json!({ "definition": build("d") });
        for (method, uri, request) in three_writes(DEFINITIONS, create, plain, edit) {
            let before = ledger(&app).await;
            let checked = app
                .send(method, &dry(&uri), Some(&token), Some(request))
                .await;
            reports.push(json!(reported(&checked, &format!("{case}: {uri}"))));
            assert_eq!(
                ledger(&app).await,
                before,
                "{case}: {uri}: the dry run wrote"
            );
        }

        let stored = draft(&app, &token, &format!("wf_stored_{index}"), build("d")).await;
        let published = publish(&app, &token, stored).await;
        let expected = if code.is_empty() {
            assert_eq!(
                published.status,
                StatusCode::OK,
                "{case}: {}",
                published.body
            );
            json!([])
        } else {
            assert_eq!(
                published.status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{case}: {}",
                published.body
            );
            let details = published.body["error"]["details"].clone();
            assert!(
                details
                    .as_array()
                    .is_some_and(|all| all.iter().all(|d| d["code"] == code)),
                "{case}: {details}"
            );
            details
        };
        for report in reports {
            assert_eq!(report, expected, "{case}");
        }
    }
}

/// **Criterion 5: the flag and its answer are in the document**, on all three.
#[test]
fn the_dry_run_is_documented_on_each_workflow_definition_write() {
    assert_documented(&[
        ("post", "/api/v1/workflow/definitions"),
        ("put", "/api/v1/workflow/definitions/{id}"),
        ("post", "/api/v1/workflow/definitions/{id}/revisions"),
    ]);
}
