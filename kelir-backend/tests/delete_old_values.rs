//! A delete records the row it deleted ([#1006]).
//!
//! Five deletes wrote their audit row with no `old_value`, so the trail said a
//! user, a tenant, a party, a facility or a numbering rule went and not what
//! it was. Each now records the stored row as it stood before the delete's own
//! write, read inside the delete's transaction: the fields an edit of it
//! audits, and those its `.Created` row names it by. `new_value` stays null.
//!
//! Each test reads the row through its `GET` immediately before the delete,
//! deletes it, and reads the audit row back through `GET /api/v1/audit`. It
//! asserts named keys rather than the whole object, so that a field added to an
//! entity's audit vocabulary does not break it, and it asserts the
//! pre-delete `status`: the user, tenant and party deletes set it, and a value
//! read after the write would say `INACTIVE` or `PARTY_DISABLED`.
//!
//! **A rule's clear is raced too.** The clear reads the type on the pool and
//! then locks, reads and deactivates the rule in one transaction. A `set_rule`
//! that commits after the type read is the rule cleared, and its template is
//! the one recorded (`a_rule_set_after_the_type_read_is_the_rule_cleared`).
//! One that reaches the rule before the clear's lock would make a read without
//! it describe a rule its `UPDATE` then does not change
//! (`a_rule_clear_reads_the_rule_under_its_lock`).
//!
//! [#1006]: https://github.com/sujanto-gaws/kelir/issues/1006

mod common;

use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::{json, Value};
use uuid::Uuid;

use common::gate::{a_delete_follows, ReadGate};
use common::{fixtures, TestApp, TestResponse, ADMIN_PASSWORD, ADMIN_USERNAME};

fn id_of(response: &TestResponse) -> Uuid {
    response.body["data"]["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("no id in {}", response.body))
}

async fn created(app: &TestApp, token: &str, uri: &str, body: Value) -> Uuid {
    let response = app.post(uri, Some(token), body).await;
    assert!(
        response.status == StatusCode::CREATED || response.status == StatusCode::OK,
        "creating at {uri}: {} {}",
        response.status,
        response.body
    );
    id_of(&response)
}

/// The row's `GET`, which must answer.
async fn fetched(app: &TestApp, token: &str, uri: &str) -> Value {
    let response = app.get(uri, Some(token)).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
    response.body["data"].clone()
}

async fn deleted(app: &TestApp, token: &str, uri: &str) {
    let response = app.delete(uri, Some(token)).await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{}", response.body);
}

/// The one `event` row on the object, as `GET /api/v1/audit` serves it.
async fn audit_row(
    app: &TestApp,
    token: &str,
    object_type: &str,
    object_id: Uuid,
    event: &str,
) -> Value {
    let response = app
        .get(
            &format!(
                "/api/v1/audit?objectType={object_type}&objectId={object_id}&eventType={event}"
            ),
            Some(token),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.body);
    let rows = response.body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no rows: {}", response.body));
    assert_eq!(rows.len(), 1, "{event} rows: {}", response.body);
    assert_eq!(rows[0]["valuesWithheld"], json!(false), "{}", rows[0]);
    rows[0].clone()
}

/// Asserts that `row`'s `old_value` holds `expected`, key by key, and that its
/// `new_value` is null. Returns the `old_value`.
fn holds(row: &Value, expected: &[(&str, Value)]) -> Value {
    let old_value = &row["oldValue"];
    assert!(old_value.is_object(), "no old_value: {row}");
    for (key, value) in expected {
        assert_eq!(&old_value[*key], value, "{key} in {old_value}");
    }
    assert_eq!(row["newValue"], Value::Null, "{row}");
    for secret in [
        "passwordHash",
        "password",
        "password_hash",
        "secretReference",
    ] {
        assert!(old_value.get(secret).is_none(), "{secret} in {old_value}");
    }
    old_value.clone()
}

/// Asserts that `old_value` agrees with the row's `GET` before the delete on
/// each key in `keys`, named `(audit, get)`.
fn agrees(old_value: &Value, got: &Value, keys: &[(&str, &str)]) {
    for (audit, get) in keys {
        assert_eq!(
            old_value[*audit], got[*get],
            "{audit}: the audit row says {} and the GET said {}",
            old_value[*audit], got[*get]
        );
    }
}

#[tokio::test]
async fn a_user_deactivation_records_the_user_as_it_stood() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let department = created(
        &app,
        &token,
        "/api/v1/organization/departments",
        json!({ "departmentId": "DEPT-GONE", "name": "Procurement" }),
    )
    .await;
    let role = fixtures::create_role_with_permissions(
        &app.pool,
        fixtures::SYSTEM_TENANT_ID,
        "ROLE-GONE",
        &["document:read"],
    )
    .await;
    let id = created(
        &app,
        &token,
        "/api/v1/identity/users",
        json!({
            "username": "soon.gone",
            "email": "soon.gone@example.test",
            "displayName": "Soon Gone",
            "password": ADMIN_PASSWORD,
            "departmentId": department,
            "roleIds": [role],
        }),
    )
    .await;
    let uri = format!("/api/v1/identity/users/{id}");

    let got = fetched(&app, &token, &uri).await;
    deleted(&app, &token, &uri).await;

    let row = audit_row(&app, &token, "USER", id, "User.Deactivated").await;
    let old_value = holds(
        &row,
        &[
            ("username", json!("soon.gone")),
            ("email", json!("soon.gone@example.test")),
            ("displayName", json!("Soon Gone")),
            ("status", json!("ACTIVE")),
            ("departmentId", json!(department)),
            ("roleIds", json!([role])),
        ],
    );
    agrees(
        &old_value,
        &got,
        &[
            ("username", "username"),
            ("email", "email"),
            ("displayName", "displayName"),
            ("status", "status"),
            ("departmentId", "departmentId"),
        ],
    );
    assert_eq!(got["roles"][0]["id"], json!(role), "{got}");
}

#[tokio::test]
async fn a_tenant_delete_records_the_tenant_as_it_stood() {
    let app = TestApp::spawn_with(|config| config.multi_tenant = true).await;
    let token = app
        .sign_in_to("SYSTEM", ADMIN_USERNAME, ADMIN_PASSWORD)
        .await;
    let id = created(
        &app,
        &token,
        "/api/v1/organization/tenants",
        json!({
            "tenantCode": "GONE",
            "name": "Gone Limited",
            "administrator": {
                "username": "gone.admin",
                "email": "gone.admin@example.test",
                "displayName": "Tenant Administrator",
                "password": "a-sufficiently-long-password",
            },
        }),
    )
    .await;
    let uri = format!("/api/v1/organization/tenants/{id}");

    let got = fetched(&app, &token, &uri).await;
    deleted(&app, &token, &uri).await;

    let row = audit_row(&app, &token, "TENANT", id, "Tenant.Deleted").await;
    let old_value = holds(
        &row,
        &[
            ("tenantCode", json!("GONE")),
            ("name", json!("Gone Limited")),
            ("status", json!("ACTIVE")),
        ],
    );
    agrees(
        &old_value,
        &got,
        &[
            ("tenantCode", "tenantCode"),
            ("name", "name"),
            ("status", "status"),
        ],
    );
}

#[tokio::test]
async fn a_party_delete_records_the_party_as_it_stood() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let id = created(
        &app,
        &token,
        "/api/v1/master-data/parties",
        json!({
            "partyId": "PARTY-GONE",
            "partyTypeId": "PARTY_GROUP",
            "externalId": "SAP-000777",
            "description": "Supplier of desks",
            "partyGroup": { "groupName": "Gone Supplies" },
            "additionalAttributes": { "preferredLanguage": "id" },
        }),
    )
    .await;
    let uri = format!("/api/v1/master-data/parties/{id}");

    let got = fetched(&app, &token, &uri).await;
    deleted(&app, &token, &uri).await;

    let row = audit_row(&app, &token, "PARTY", id, "Party.Deleted").await;
    let old_value = holds(
        &row,
        &[
            ("partyId", json!("PARTY-GONE")),
            ("partyTypeId", json!("PARTY_GROUP")),
            ("statusId", got["statusId"].clone()),
            ("externalId", json!("SAP-000777")),
            ("description", json!("Supplier of desks")),
            ("additionalAttributes", json!({ "preferredLanguage": "id" })),
        ],
    );
    assert_ne!(
        old_value["statusId"],
        json!("PARTY_DISABLED"),
        "read after the delete: {old_value}"
    );
    agrees(
        &old_value,
        &got,
        &[
            ("partyId", "partyId"),
            ("partyTypeId", "partyTypeId"),
            ("statusId", "statusId"),
            ("externalId", "externalId"),
            ("description", "description"),
            ("additionalAttributes", "additionalAttributes"),
        ],
    );
}

#[tokio::test]
async fn a_facility_delete_records_the_facility_as_it_stood() {
    const FACILITIES: &str = "/api/v1/master-data/facilities";

    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let owner = created(
        &app,
        &token,
        "/api/v1/master-data/parties",
        json!({
            "partyId": "OWNER-1",
            "partyTypeId": "PARTY_GROUP",
            "partyGroup": { "groupName": "Owner Holdings" },
        }),
    )
    .await;
    created(
        &app,
        &token,
        FACILITIES,
        json!({ "facilityId": "FAC-PARENT", "name": "Campus", "facilityTypeId": "BUILDING" }),
    )
    .await;
    let id = created(
        &app,
        &token,
        FACILITIES,
        json!({
            "facilityId": "FAC-GONE",
            "name": "North warehouse",
            "facilityTypeId": "WAREHOUSE",
            "parentFacilityId": "FAC-PARENT",
            "ownerPartyId": "OWNER-1",
            "address": {
                "address1": "1 Jalan Merdeka",
                "city": "Jakarta",
                "postalCode": "10110",
                "countryGeoId": "IDN",
            },
            "additionalAttributes": { "floors": 2 },
        }),
    )
    .await;
    let uri = format!("{FACILITIES}/{id}");

    let got = fetched(&app, &token, &uri).await;
    assert_eq!(got["ownerPartyId"], json!("OWNER-1"), "{got} {owner}");
    deleted(&app, &token, &uri).await;

    let row = audit_row(&app, &token, "FACILITY", id, "Facility.Deleted").await;
    let old_value = holds(
        &row,
        &[
            ("facilityId", json!("FAC-GONE")),
            ("name", json!("North warehouse")),
            ("facilityTypeId", json!("WAREHOUSE")),
            ("parentFacilityId", json!("FAC-PARENT")),
            ("ownerPartyId", json!("OWNER-1")),
            ("additionalAttributes", json!({ "floors": 2 })),
        ],
    );
    assert_eq!(
        old_value["address"]["city"],
        json!("Jakarta"),
        "{old_value}"
    );
    agrees(
        &old_value,
        &got,
        &[
            ("facilityId", "facilityId"),
            ("name", "name"),
            ("facilityTypeId", "facilityTypeId"),
            ("parentFacilityId", "parentFacilityId"),
            ("ownerPartyId", "ownerPartyId"),
            ("address", "address"),
            ("additionalAttributes", "additionalAttributes"),
        ],
    );
}

async fn document_type(app: &TestApp, token: &str, code: &str) -> Uuid {
    created(
        app,
        token,
        "/api/v1/document-types",
        json!({ "typeCode": code, "name": code }),
    )
    .await
}

const SET: &[(&str, &str)] = &[
    ("ruleTemplate", "ruleTemplate"),
    ("sequenceScope", "sequenceScope"),
    ("sequencePadding", "sequencePadding"),
    ("gapPolicy", "gapPolicy"),
    ("nextSequence", "nextSequence"),
];

#[tokio::test]
async fn a_rule_clear_records_the_rule_as_it_stood() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let type_id = document_type(&app, &token, "RULE_GONE").await;
    let uri = format!("/api/v1/document-types/{type_id}/numbering-rule");

    let set = app
        .put(
            &uri,
            Some(&token),
            json!({
                "ruleTemplate": "GONE-{year}-{sequence}",
                "sequenceScope": "YEAR",
                "sequencePadding": 4,
                "gapPolicy": "GAPLESS",
                "nextSequence": 12,
            }),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);

    let got = fetched(&app, &token, &uri).await;
    deleted(&app, &token, &uri).await;

    let row = audit_row(
        &app,
        &token,
        "DOCUMENT_TYPE_NUMBERING_RULE",
        type_id,
        "DocumentTypeNumberingRule.Cleared",
    )
    .await;
    let old_value = holds(
        &row,
        &[
            ("ruleTemplate", json!("GONE-{year}-{sequence}")),
            ("sequenceScope", json!("YEAR")),
            ("sequencePadding", json!(4)),
            ("gapPolicy", json!("GAPLESS")),
            ("nextSequence", json!(12)),
        ],
    );
    agrees(&old_value, &got, SET);
}

/// A type with a rule set from `template`, and the rule's route.
async fn ruled_type(app: &TestApp, token: &str, code: &str, template: &str) -> (Uuid, String) {
    let type_id = document_type(app, token, code).await;
    let uri = format!("/api/v1/document-types/{type_id}/numbering-rule");
    let set = app
        .put(
            &uri,
            Some(token),
            json!({ "ruleTemplate": template, "sequenceScope": "YEAR" }),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    (type_id, uri)
}

/// `(rule_template, is_active)` of every rule row the type has had, oldest
/// first, read from `table`.
async fn rules(app: &TestApp, table: &str, type_id: Uuid) -> Vec<(String, bool)> {
    sqlx::query_as(&format!(
        "SELECT rule_template, is_active FROM {table}
         WHERE document_type_id = $1 ORDER BY created_at, id"
    ))
    .bind(type_id)
    .fetch_all(&app.pool)
    .await
    .expect("the rule rows")
}

/// **A rule set after the clear has read the type is the rule cleared**, and
/// the one its row records. The clear is stopped at its read of the type, a
/// set commits a new rule, and the clear goes on.
#[tokio::test]
async fn a_rule_set_after_the_type_read_is_the_rule_cleared() {
    const FIRST: &str = "FIRST-{year}-{sequence}";
    const SECOND: &str = "SECOND-{year}-{sequence}";

    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let (type_id, uri) = ruled_type(&app, &token, "RULE_RACE_TYPE", FIRST).await;

    let reads = ReadGate::close(
        &app,
        "document_types",
        &format!("r.id = '{type_id}'"),
        "r.deleted_at IS NOT NULL",
    )
    .await;

    let raced = a_delete_follows(
        &app,
        reads,
        {
            let (app, token, uri) = (Arc::clone(&app), token.clone(), uri.clone());
            async move { app.delete(&uri, Some(&token)).await }
        },
        {
            let (app, token, uri) = (Arc::clone(&app), token.clone(), uri.clone());
            async move {
                app.put(
                    &uri,
                    Some(&token),
                    json!({ "ruleTemplate": SECOND, "sequenceScope": "YEAR" }),
                )
                .await
            }
        },
    )
    .await;

    assert_eq!(
        (raced.updated.status, raced.deleted.status),
        (StatusCode::NO_CONTENT, StatusCode::OK),
        "(clear, set): {} {}",
        raced.updated.body,
        raced.deleted.body
    );
    assert_eq!(
        rules(&app, "document_type_numbering_rules", type_id).await,
        vec![(FIRST.to_owned(), false), (SECOND.to_owned(), false)],
        "the set's rule is the one the clear deactivated"
    );

    let row = audit_row(
        &app,
        &token,
        "DOCUMENT_TYPE_NUMBERING_RULE",
        type_id,
        "DocumentTypeNumberingRule.Cleared",
    )
    .await;
    holds(&row, &[("ruleTemplate", json!(SECOND))]);
}

/// **The clear reads the rule under its lock.** A read of the rule that took
/// no lock is stopped at the gate, and a set commits a new rule while it waits:
/// the read then finds the rule it was reading gone, and the clear answers 404
/// for a type that has a rule. Under the lock nothing is stopped, and a set
/// sent after the clear waits for it, so the rule recorded is the rule the
/// clear deactivated.
#[tokio::test]
async fn a_rule_clear_reads_the_rule_under_its_lock() {
    const FIRST: &str = "FIRST-{year}-{sequence}";
    const SECOND: &str = "SECOND-{year}-{sequence}";

    let app = Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let (type_id, uri) = ruled_type(&app, &token, "RULE_RACE_LOCK", FIRST).await;

    let reads = ReadGate::close(
        &app,
        "document_type_numbering_rules",
        &format!("r.rule_template = '{FIRST}'"),
        "NOT r.is_active OR r.deleted_at IS NOT NULL",
    )
    .await;

    let raced = a_delete_follows(
        &app,
        reads,
        {
            let (app, token, uri) = (Arc::clone(&app), token.clone(), uri.clone());
            async move { app.delete(&uri, Some(&token)).await }
        },
        {
            let (app, token, uri) = (Arc::clone(&app), token.clone(), uri.clone());
            async move {
                app.put(
                    &uri,
                    Some(&token),
                    json!({ "ruleTemplate": SECOND, "sequenceScope": "YEAR" }),
                )
                .await
            }
        },
    )
    .await;

    assert_eq!(
        (raced.updated.status, raced.deleted.status),
        (StatusCode::NO_CONTENT, StatusCode::OK),
        "(clear, set): {} {}",
        raced.updated.body,
        raced.deleted.body
    );
    assert_eq!(
        rules(&app, "document_type_numbering_rules_stored", type_id).await,
        vec![(FIRST.to_owned(), false), (SECOND.to_owned(), true)],
        "the clear deactivated the first rule, and the set wrote the second"
    );

    let row = audit_row(
        &app,
        &token,
        "DOCUMENT_TYPE_NUMBERING_RULE",
        type_id,
        "DocumentTypeNumberingRule.Cleared",
    )
    .await;
    holds(&row, &[("ruleTemplate", json!(FIRST))]);
}
