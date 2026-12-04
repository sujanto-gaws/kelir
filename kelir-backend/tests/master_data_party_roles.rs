//! One party, many roles (FR-MDM-002; issue #81).
//!
//! The claim under test is the Party model's whole point: a party that is both
//! a supplier and a customer is one party with two roles, not two records. A
//! test that only assigned one role would pass against a design that stored a
//! second party behind the scenes, so the two-role case is the first one here.
//!
//! # What the scoping tests here reach (#106)
//!
//! `list_party_roles`, `find_live_party_role`, `soft_delete_party_role` and all
//! four `find_*_profile` queries were mutated on both `tenant_id` and
//! `deleted_at`, and every mutation turned a named test red;
//! `find_role_type_id` likewise on `tenant_id`.
//!
//! **One of those mutations stopped being observable with #115, and saying so
//! is the point of this paragraph.** `find_live_party_role`'s `tenant_id`
//! predicate was probed by putting another tenant's row on this party for a
//! role this party also held, and asserting that assigning was a create rather
//! than an update of their row. `uq_mdm_party_roles_party_id_role_type_id` is
//! not tenant-scoped, so that state can no longer be built: the mutant now
//! passes, because there is nothing for the unscoped query to find. The
//! predicate stays as defence in depth — the same standing #108 left the
//! `tenant_id`/`party_id` pair in `update_party_role` on — and the protection
//! it provided is now structural rather than asserted.
//! `a_role_row_stamped_with_another_tenant_is_not_mine_to_read_or_remove`
//! carries the replacement: the database refuses the row outright.
//!
//! `find_live_party_role`'s `deleted_at` half is still probed, by
//! `a_role_ended_and_assigned_again_is_two_rows_and_one_live_one` — a query
//! that ignored it would update the closed period instead of opening a new
//! one, answering 200 where the test demands 201.
//!
//! `a_party_in_another_tenant_has_no_roles_to_reach` is kept, and now claims
//! only what it covers: mutating `find_party` is the one thing that turns it
//! red, because the gate refuses ahead of every query it appears to exercise.
//!
//! `soft_delete_party_roles` is reached as of #121:
//! `deleting_a_party_closes_this_tenants_roles_and_leaves_anothers_alone` puts
//! another tenant's role row on the party being deleted, so the sweep's tenant
//! predicate is the only thing keeping that row live.
//!
//! `find_party_role` is not probed and cannot be, and as of #119 no longer
//! exists. #121 had already reduced it to a primary-key read-back, leaving no
//! scoping in it to drop; #119 removed the read-back itself, because the assign
//! route now answers with the request it was given rather than with the stored
//! row. `the_assignment_answered_with_is_the_row_this_call_wrote` is kept as the
//! guard against a read-back coming back — see its own note.
//!
//! Still not reached: `soft_delete_role_profile`, the other half of the
//! party-delete cascade. The delete tests below exercise it, but its scoping
//! sits behind the same gate and is not isolated from it.

mod common;

use axum::http::StatusCode;
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

const PARTIES: &str = "/api/v1/master-data/parties";

fn party_group(party_code: &str, name: &str) -> Value {
    json!({
        "partyId": party_code,
        "partyTypeId": "PARTY_GROUP",
        "partyGroup": { "groupName": name },
    })
}

fn person(party_code: &str, first: &str, last: &str) -> Value {
    json!({
        "partyId": party_code,
        "partyTypeId": "PERSON",
        "person": { "firstName": first, "lastName": last },
    })
}

fn supplier_profile(number: &str) -> Value {
    json!({
        "fromDate": "2026-01-01T00:00:00Z",
        "profile": {
            "supplier": {
                "supplierNumber": number,
                "supplierCategory": "IT",
                "paymentTermDays": 30,
                "defaultCurrencyUom": "IDR",
                "bankName": "Bank Mandiri",
                "bankAccount": "1234567890",
                "bankAccountName": "Acme Supplies",
                "approvalStatus": "APPROVED",
            }
        },
    })
}

/// [`supplier_profile`] with a chosen `fromDate`.
///
/// Two assignments that differ only in their date are the shape a concurrency
/// test needs. The reason changed with #115 and the helper outlived it: while
/// the role's unique index included `starts_at`, identical dates collided in
/// the database and hid whatever the service did. The index no longer includes
/// it, so identical dates would now be caught either way — but they would be
/// caught *by the index*, and what these tests are about is the lock. Distinct
/// dates keep the two requests legitimate, so the only thing that can make one
/// of them fail is the service getting the ordering wrong.
fn supplier_profile_from(number: &str, from_date: &str) -> Value {
    let mut body = supplier_profile(number);
    body["fromDate"] = json!(from_date);
    body
}

fn customer_profile(number: &str) -> Value {
    json!({
        "fromDate": "2026-01-01T00:00:00Z",
        "profile": {
            "customer": {
                "customerNumber": number,
                "customerCategory": "CORPORATE",
                "customerSince": "2024-06-01",
                "creditLimit": "50000000.00",
                "paymentTermDays": 14,
            }
        },
    })
}

async fn create_party(app: &TestApp, token: &str, body: Value) -> Uuid {
    let response = app.post(PARTIES, Some(token), body).await;

    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "create refused: {}",
        response.body
    );

    response.body["data"]["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .expect("the created party carries an id")
}

fn role_path(party: Uuid, role_type: &str) -> String {
    format!("{PARTIES}/{party}/roles/{role_type}")
}

/// **[#797]: an optional profile text that shows nothing is absent.** A
/// customer's `creditLimit`, `taxNumber` and `billingPartyId` of U+200B or
/// U+FEFF alone are stored NULL, as whitespace-only ones are: the credit
/// limit is not checked as a decimal and the billing party is not looked up.
/// A credit limit that is visible and not a number is still
/// `INVALID_FORMAT`.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn an_optional_profile_text_that_shows_nothing_is_stored_as_none() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, blank) in ["\u{200B}", " \u{FEFF} ", "   "].into_iter().enumerate() {
        let code = format!("PARTY-OPT-{index}");
        let party = create_party(&app, &token, party_group(&code, "Acme")).await;
        let mut body = customer_profile(&format!("CUS-OPT-{index}"));
        body["profile"]["customer"]["creditLimit"] = json!(blank);
        body["profile"]["customer"]["taxNumber"] = json!(blank);
        body["profile"]["customer"]["billingPartyId"] = json!(blank);

        let assigned = app
            .put(&role_path(party, "CUSTOMER"), Some(&token), body)
            .await;
        assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

        let stored: (Option<String>, Option<String>, Option<Uuid>) = sqlx::query_as(
            "SELECT credit_limit::text, tax_number, billing_party_id \
             FROM mdm_customer_profiles WHERE party_id = $1 AND deleted_at IS NULL",
        )
        .bind(party)
        .fetch_one(&app.pool)
        .await
        .expect("the profile");
        assert_eq!(stored, (None, None, None), "{blank:?}");
    }

    let party = create_party(&app, &token, party_group("PARTY-NAN", "Acme")).await;
    let mut body = customer_profile("CUS-0002");
    body["profile"]["customer"]["creditLimit"] = json!("\u{200B}lots");
    app.put(&role_path(party, "CUSTOMER"), Some(&token), body)
        .await
        .assert_refused_at("profile.customer.creditLimit", "INVALID_FORMAT");
}

/// The `comments` of the party's SUPPLIER role, as `GET .../roles` reads it.
async fn supplier_comments(app: &TestApp, token: &str, party: Uuid) -> Value {
    let roles = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(token))
        .await;
    roles.data()["roles"]
        .as_array()
        .and_then(|roles| roles.iter().find(|role| role["roleTypeId"] == "SUPPLIER"))
        .unwrap_or_else(|| panic!("the party holds no SUPPLIER role: {}", roles.body))["comments"]
        .clone()
}

/// **[#971], [#925]: a blank role `comments` is stored as null.** Empty,
/// spaces or U+200B alone reads back null, and the answer omits it as one the
/// call did not send; a visible one is stored trimmed, its invisible edge
/// kept. On an edit, a blank leaves the stored comment, as an absent one does.
///
/// [#971]: https://github.com/sujanto-gaws/kelir/issues/971
/// [#925]: https://github.com/sujanto-gaws/kelir/issues/925
#[tokio::test]
async fn a_blank_role_comment_is_stored_as_null_and_an_edit_keeps_the_stored_one() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, (sent, stored)) in fixtures::OPTIONAL_TEXTS.into_iter().enumerate() {
        let party = create_party(
            &app,
            &token,
            party_group(&format!("PARTY-TX-{index}"), "Acme"),
        )
        .await;
        let mut body = supplier_profile(&format!("SUP-TX-{index}"));
        body["comments"] = json!(sent);
        let assigned = app
            .put(&role_path(party, "SUPPLIER"), Some(&token), body)
            .await;
        assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

        assert_eq!(
            assigned.data()["comments"].as_str(),
            stored,
            "answered, sent {sent:?}"
        );
        let comments = supplier_comments(&app, &token, party).await;
        assert_eq!(comments.as_str(), stored, "stored, sent {sent:?}");
    }

    let party = create_party(&app, &token, party_group("PARTY-KEPT", "Acme")).await;
    let mut body = supplier_profile("SUP-KEPT");
    body["comments"] = json!("kept");
    let assigned = app
        .put(&role_path(party, "SUPPLIER"), Some(&token), body)
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    for blank in fixtures::BLANK_TEXTS {
        let edit = json!({ "fromDate": "2026-01-01T00:00:00Z", "comments": blank });
        let edited = app
            .put(&role_path(party, "SUPPLIER"), Some(&token), edit)
            .await;
        assert_eq!(edited.status, StatusCode::OK, "{blank:?}: {}", edited.body);
        assert_eq!(
            supplier_comments(&app, &token, party).await,
            "kept",
            "{blank:?}"
        );
    }
}

/// **[#797] through the route: a business number.** A supplier number of
/// U+200B alone is `REQUIRED` at its path, on the first assignment and on a
/// change to it, and the stored number is left as it was.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_business_number_that_shows_nothing_is_required() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ZW", "Acme Supplies")).await;
    let uri = role_path(party, "SUPPLIER");

    app.put(&uri, Some(&token), supplier_profile("\u{200B}"))
        .await
        .assert_refused_at("profile.supplier.supplierNumber", "REQUIRED");

    let assigned = app
        .put(&uri, Some(&token), supplier_profile("SUP-0001"))
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    app.put(&uri, Some(&token), supplier_profile("\u{FEFF}"))
        .await
        .assert_refused_at("profile.supplier.supplierNumber", "REQUIRED");

    let roles = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await;
    assert!(
        roles.body.to_string().contains("SUP-0001"),
        "the stored number changed: {}",
        roles.body
    );
}

/// **[#797]: a role type path segment that shows nothing.** `assign_role`
/// looks the role type up before `validate_assign_role` runs, so a segment
/// of U+200B alone, like one of spaces, is answered by the lookup: 422
/// `NOT_FOUND` at `roleTypeId`, and no role is assigned. `require_code` on
/// the role type is not reached from this route, so this code does not move.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_role_type_segment_that_shows_nothing_is_refused_at_role_type_id() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ZW", "Acme Supplies")).await;

    for segment in ["%E2%80%8B", "%20%20"] {
        app.put(
            &format!("{PARTIES}/{party}/roles/{segment}"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await
        .assert_refused_at("roleTypeId", "NOT_FOUND");
    }

    let roles = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await;
    assert!(
        !roles.body.to_string().contains("SUP-0001"),
        "a role was assigned: {}",
        roles.body
    );
}

// ---------------------------------------------------------------------------
// One party, many roles
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_same_party_is_a_supplier_and_a_customer_without_being_stored_twice() {
    // Acceptance criterion 1, and the reason the Party model exists.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme Supplies")).await;

    let assigned = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    let second = app
        .put(
            &role_path(party, "CUSTOMER"),
            Some(&token),
            customer_profile("CUS-0001"),
        )
        .await;
    assert_eq!(second.status, StatusCode::CREATED, "{}", second.body);

    let aggregate = app.get(&format!("{PARTIES}/{party}"), Some(&token)).await;
    let data = aggregate.data();

    let roles: Vec<&str> = data["roles"]
        .as_array()
        .expect("roles is a list")
        .iter()
        .filter_map(|role| role["roleTypeId"].as_str())
        .collect();
    assert_eq!(roles, vec!["CUSTOMER", "SUPPLIER"], "{data}");

    assert_eq!(data["profiles"]["supplier"]["supplierNumber"], "SUP-0001");
    assert_eq!(data["profiles"]["customer"]["customerNumber"], "CUS-0001");
    // The profile's partyId is the party's own, on both.
    assert_eq!(data["profiles"]["supplier"]["partyId"], "PARTY-ACME");
    assert_eq!(data["profiles"]["customer"]["partyId"], "PARTY-ACME");

    // And there is exactly one party behind all of it.
    let parties: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mdm_parties WHERE deleted_at IS NULL")
            .fetch_one(&app.pool)
            .await
            .expect("query runs");
    assert_eq!(parties, 1, "a second party was created behind the roles");
}

#[tokio::test]
async fn a_supplier_profile_survives_the_round_trip_whole() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme Supplies")).await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;

    let supplier = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await
        .data()["profiles"]["supplier"]
        .clone();

    assert_eq!(supplier["supplierNumber"], "SUP-0001");
    assert_eq!(supplier["supplierCategory"], "IT");
    assert_eq!(supplier["paymentTermDays"], 30);
    assert_eq!(supplier["defaultCurrencyUom"], "IDR");
    assert_eq!(supplier["bankName"], "Bank Mandiri");
    assert_eq!(supplier["bankAccount"], "1234567890");
    assert_eq!(supplier["bankAccountName"], "Acme Supplies");
    assert_eq!(supplier["approvalStatus"], "APPROVED");
}

#[tokio::test]
async fn a_credit_limit_keeps_its_precision() {
    // NUMERIC(18,2) through a JSON double would round; the string is why it
    // does not.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    app.put(
        &role_path(party, "CUSTOMER"),
        Some(&token),
        customer_profile("CUS-0001"),
    )
    .await;

    let customer = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await
        .data()["profiles"]["customer"]
        .clone();

    assert_eq!(customer["creditLimit"], "50000000.00");
    assert_eq!(customer["customerSince"], "2024-06-01");
}

#[tokio::test]
async fn an_employee_profile_links_a_department_and_a_manager() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let manager = create_party(&app, &token, person("PARTY-MGR", "Budi", "Santoso")).await;
    let employee = create_party(&app, &token, person("PARTY-EMP", "Jane", "Doe")).await;

    let department = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name)
         VALUES ($1, $2, 'DEPT-PROC', 'Procurement')",
    )
    .bind(department)
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&app.pool)
    .await
    .expect("insert a department");

    let assigned = app
        .put(
            &role_path(employee, "EMPLOYEE"),
            Some(&token),
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": {
                    "employee": {
                        "employeeNumber": "EMP-0001",
                        "departmentId": department,
                        "managerPartyId": "PARTY-MGR",
                        "position": "Buyer",
                        "employmentType": "FULL_TIME",
                        "joinDate": "2026-01-05",
                    }
                },
            }),
        )
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    // The assignment answers with the assignment; the profile is read back
    // under the permission that gates it (#104).
    assert_eq!(assigned.data()["roleTypeId"], "EMPLOYEE");

    let profile = app
        .get(&format!("{PARTIES}/{employee}/roles"), Some(&token))
        .await
        .data()["profiles"]["employee"]
        .clone();
    assert_eq!(profile["employeeNumber"], "EMP-0001");
    assert_eq!(profile["departmentId"], department.to_string());
    // The manager comes back as a partyId, not a UUID: the aggregate speaks in
    // business codes.
    assert_eq!(profile["managerPartyId"], "PARTY-MGR");
    assert_eq!(profile["employmentType"], "FULL_TIME");

    // And the manager party itself is untouched by being referenced.
    let manager_roles = app
        .get(&format!("{PARTIES}/{manager}/roles"), Some(&token))
        .await;
    assert_eq!(
        manager_roles.data()["roles"].as_array().map(Vec::len),
        Some(0)
    );
}

// ---------------------------------------------------------------------------
// Assignment is idempotent
// ---------------------------------------------------------------------------

#[tokio::test]
async fn assigning_a_role_the_party_already_holds_updates_it_rather_than_doubling_it() {
    // A party holding SUPPLIER twice is something nothing downstream could
    // make sense of. Until #115 the database would have allowed it — the unique
    // index covered `starts_at`, so a second assignment with a different
    // fromDate was a legal second row — and this test was the only thing
    // asserting that `assign_role` does not write one. It is now the assertion
    // that the service *updates* rather than the assertion that it must:
    // `the_database_refuses_a_second_live_role_of_the_same_type` covers the
    // must. The difference matters, because an `assign_role` that inserted
    // blindly would now fail loudly instead of quietly doubling the row, and a
    // reader should not have to infer which of the two this test caught.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let first = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;
    assert_eq!(first.status, StatusCode::CREATED);

    let again = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            json!({
                "fromDate": "2026-03-01T00:00:00Z",
                "comments": "renegotiated",
                "profile": { "supplier": { "approvalStatus": "BLACKLISTED" } },
            }),
        )
        .await;
    assert_eq!(
        again.status,
        StatusCode::OK,
        "a repeat assignment must be an update, not a create: {}",
        again.body
    );

    // The response is the assignment that was written, and the collection is
    // read back to prove there is still only one of it.
    assert_eq!(again.data()["roleTypeId"], "SUPPLIER");
    assert_eq!(again.data()["fromDate"], "2026-03-01T00:00:00Z");
    assert_eq!(again.data()["comments"], "renegotiated");

    let held = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await;
    let roles = held.data()["roles"].as_array().expect("roles is a list");
    assert_eq!(
        roles.len(),
        1,
        "the party holds SUPPLIER twice: {}",
        held.body
    );

    // The profile was updated in place: the number it was not asked to change
    // is still there, and the field it was asked to change moved.
    let supplier = &held.data()["profiles"]["supplier"];
    assert_eq!(supplier["approvalStatus"], "BLACKLISTED");
    assert_eq!(
        supplier["supplierNumber"], "SUP-0001",
        "an update that did not mention the number replaced it: {supplier}"
    );
}

#[tokio::test]
async fn two_parties_cannot_share_a_supplier_number() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let first = create_party(&app, &token, party_group("PARTY-A", "First")).await;
    let second = create_party(&app, &token, party_group("PARTY-B", "Second")).await;

    app.put(
        &role_path(first, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;

    let clash = app
        .put(
            &role_path(second, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;

    assert_eq!(clash.status, StatusCode::CONFLICT, "{}", clash.body);
    assert_eq!(clash.error_code(), Some("CONFLICT"));
}

// ---------------------------------------------------------------------------
// Removal
// ---------------------------------------------------------------------------

#[tokio::test]
async fn removing_a_role_leaves_the_party_and_its_other_roles_alone() {
    // Acceptance criterion 3.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;
    app.put(
        &role_path(party, "CUSTOMER"),
        Some(&token),
        customer_profile("CUS-0001"),
    )
    .await;

    let removed = app
        .delete(&role_path(party, "SUPPLIER"), Some(&token))
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);

    let aggregate = app.get(&format!("{PARTIES}/{party}"), Some(&token)).await;
    let data = aggregate.data();

    assert_eq!(
        aggregate.status,
        StatusCode::OK,
        "the party went with the role"
    );
    assert_eq!(data["partyId"], "PARTY-ACME");

    let roles: Vec<&str> = data["roles"]
        .as_array()
        .expect("roles is a list")
        .iter()
        .filter_map(|role| role["roleTypeId"].as_str())
        .collect();
    assert_eq!(roles, vec!["CUSTOMER"]);

    assert!(
        data["profiles"]["supplier"].is_null(),
        "the supplier profile outlived its role: {data}"
    );
    assert_eq!(data["profiles"]["customer"]["customerNumber"], "CUS-0001");
}

#[tokio::test]
async fn a_removed_role_is_kept_as_history_rather_than_erased() {
    // "Was a supplier until March" is a fact the business needs; a hard delete
    // would lose it, and so would clearing thru_date.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;
    app.delete(&role_path(party, "SUPPLIER"), Some(&token))
        .await;

    let (deleted_at, ends_at, status): (
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
        String,
    ) = sqlx::query_as(
        "SELECT r.deleted_at, r.ends_at, r.status
           FROM mdm_party_roles r
           JOIN mdm_role_types t ON t.id = r.role_type_id
          WHERE r.party_id = $1 AND t.role_type_code = 'SUPPLIER'",
    )
    .bind(party)
    .fetch_one(&app.pool)
    .await
    .expect("the role row was hard-deleted");

    assert!(deleted_at.is_some(), "the role row is still live");
    assert!(ends_at.is_some(), "the assignment was not closed off");
    assert_eq!(status, "INACTIVE");

    // The profile is soft-deleted with it, not orphaned.
    let profile_deleted: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM mdm_supplier_profiles WHERE party_id = $1")
            .bind(party)
            .fetch_one(&app.pool)
            .await
            .expect("the profile row was hard-deleted");
    assert!(profile_deleted.is_some(), "the profile outlived its role");
}

#[tokio::test]
async fn a_role_can_be_assigned_again_after_it_was_removed() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;
    app.delete(&role_path(party, "SUPPLIER"), Some(&token))
        .await;

    // The same supplier number, too: the partial unique index excludes
    // soft-deleted rows, so removing a role has to release it.
    let again = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;

    assert_eq!(again.status, StatusCode::CREATED, "{}", again.body);
    assert_eq!(
        app.get(&format!("{PARTIES}/{party}/roles"), Some(&token))
            .await
            .data()["profiles"]["supplier"]["supplierNumber"],
        "SUP-0001"
    );
}

#[tokio::test]
async fn removing_a_role_the_party_does_not_hold_is_a_404() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let missing = app
        .delete(&role_path(party, "SUPPLIER"), Some(&token))
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    let unknown_type = app
        .delete(&role_path(party, "NOT-A-ROLE"), Some(&token))
        .await;
    assert_eq!(unknown_type.status, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------------------
// Role types
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_tenant_role_type_can_be_added_without_a_migration_and_assigned() {
    // Acceptance criterion 4. `mdm_role_types` is an ordinary table; there is
    // no endpoint managing it yet, and none is needed for the claim to hold.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, person("PARTY-AUD", "Sri", "Wahyuni")).await;

    sqlx::query(
        "INSERT INTO mdm_role_types (id, tenant_id, role_type_code, name, is_system)
         VALUES ($1, $2, 'AUDITOR', 'Auditor', false)",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&app.pool)
    .await
    .expect("insert a tenant role type");

    let assigned = app
        .put(
            &role_path(party, "AUDITOR"),
            Some(&token),
            json!({ "fromDate": "2026-01-01T00:00:00Z" }),
        )
        .await;

    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);
    assert_eq!(assigned.data()["roleTypeId"], "AUDITOR");

    // A role type with no profile table carries no profile.
    let held = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await;
    assert_eq!(held.data()["roles"][0]["roleTypeId"], "AUDITOR");
    assert!(held.data()["profiles"]
        .as_object()
        .is_some_and(|profiles| profiles.is_empty()));
}

#[tokio::test]
async fn the_four_seeded_role_types_with_profiles_are_all_assignable() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, person("PARTY-ALL", "Multi", "Role")).await;

    let bodies = [
        ("SUPPLIER", supplier_profile("SUP-0001")),
        ("CUSTOMER", customer_profile("CUS-0001")),
        (
            "EMPLOYEE",
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": { "employee": { "employeeNumber": "EMP-0001" } },
            }),
        ),
        (
            "CONTACT",
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": { "contact": { "contactType": "PRIMARY", "doNotContact": true } },
            }),
        ),
    ];

    for (role_type, body) in bodies {
        let response = app
            .put(&role_path(party, role_type), Some(&token), body)
            .await;
        assert_eq!(
            response.status,
            StatusCode::CREATED,
            "{role_type} was refused: {}",
            response.body
        );
    }

    let profiles = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await
        .data()["profiles"]
        .clone();

    assert_eq!(profiles["supplier"]["supplierNumber"], "SUP-0001");
    assert_eq!(profiles["customer"]["customerNumber"], "CUS-0001");
    assert_eq!(profiles["employee"]["employeeNumber"], "EMP-0001");
    assert_eq!(profiles["contact"]["doNotContact"], true);
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_unknown_role_type_is_refused_by_name() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let response = app
        .put(
            &role_path(party, "NOT-A-ROLE"),
            Some(&token),
            json!({ "fromDate": "2026-01-01T00:00:00Z" }),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        response.body
    );
    assert_eq!(response.body["error"]["details"][0]["path"], "roleTypeId");
}

#[tokio::test]
async fn a_profile_belonging_to_a_different_role_is_refused() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let response = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            customer_profile("CUS-0001"),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        response.body
    );
    assert_eq!(
        response.body["error"]["details"][0]["path"],
        "profile.customer"
    );
}

#[tokio::test]
async fn a_manager_who_does_not_exist_is_refused_before_anything_is_written() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, person("PARTY-EMP", "Jane", "Doe")).await;

    let response = app
        .put(
            &role_path(party, "EMPLOYEE"),
            Some(&token),
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": {
                    "employee": { "employeeNumber": "EMP-0001", "managerPartyId": "PARTY-NOBODY" }
                },
            }),
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        response.body
    );
    assert_eq!(
        response.body["error"]["details"][0]["path"],
        "profile.employee.managerPartyId"
    );

    let roles: i64 = sqlx::query_scalar("SELECT count(*) FROM mdm_party_roles")
        .fetch_one(&app.pool)
        .await
        .expect("query runs");
    assert_eq!(roles, 0, "a refused assignment left a role behind");
}

#[tokio::test]
async fn assigning_a_role_to_a_party_that_does_not_exist_is_a_404() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = app
        .put(
            &role_path(Uuid::now_v7(), "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_party_in_another_tenant_has_no_roles_to_reach() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;
    let foreign = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mdm_parties (id, tenant_id, party_code, party_type)
         VALUES ($1, $2, 'PARTY-FOREIGN', 'PARTY_GROUP')",
    )
    .bind(foreign)
    .bind(other_tenant)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's party");

    assert_eq!(
        app.get(&format!("{PARTIES}/{foreign}/roles"), Some(&token))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.put(
            &role_path(foreign, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-1")
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.delete(&role_path(foreign, "SUPPLIER"), Some(&token))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

// ---------------------------------------------------------------------------
// Scoping probed past the party gate (#106 F7)
// ---------------------------------------------------------------------------
//
// `a_party_in_another_tenant_has_no_roles_to_reach` above states something
// true, and covers one query while appearing to cover six: every route it
// drives refuses at `find_party`, so nothing below the gate ever runs and every
// mutation beneath it is absorbed. The tests here put the party in the caller's
// own tenant, so the request gets past the gate and the child query's own
// filters are the only thing left standing.

/// The four profile tables, and the aggregate member each is read back into.
const PROFILE_TABLES: [(&str, &str); 4] = [
    ("mdm_supplier_profiles", "supplier"),
    ("mdm_customer_profiles", "customer"),
    ("mdm_employee_profiles", "employee"),
    ("mdm_contact_profiles", "contact"),
];

/// A party of the caller's own holding all four profiled roles, with the
/// business numbers suffixed so two of these can coexist in one tenant.
async fn party_holding_every_profiled_role(app: &TestApp, token: &str, suffix: &str) -> Uuid {
    let party = create_party(
        app,
        token,
        person(&format!("PARTY-{suffix}"), "Multi", "Role"),
    )
    .await;

    let bodies = [
        ("SUPPLIER", supplier_profile(&format!("SUP-{suffix}"))),
        ("CUSTOMER", customer_profile(&format!("CUS-{suffix}"))),
        (
            "EMPLOYEE",
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": { "employee": { "employeeNumber": format!("EMP-{suffix}") } },
            }),
        ),
        (
            "CONTACT",
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": { "contact": { "contactType": "PRIMARY", "doNotContact": true } },
            }),
        ),
    ];

    for (role_type, body) in bodies {
        let response = app
            .put(&role_path(party, role_type), Some(token), body)
            .await;
        assert_eq!(
            response.status,
            StatusCode::CREATED,
            "{role_type} was refused: {}",
            response.body
        );
    }

    party
}

/// The role type this tenant knows by `code`.
async fn role_type_id(app: &TestApp, code: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM mdm_role_types WHERE tenant_id = $1 AND role_type_code = $2")
        .bind(fixtures::SYSTEM_TENANT_ID)
        .bind(code)
        .fetch_one(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("the tenant has no {code} role type: {error}"))
}

/// Whether a role row has been soft-deleted.
async fn is_closed(app: &TestApp, role: Uuid) -> bool {
    sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
        "SELECT deleted_at FROM mdm_party_roles WHERE id = $1",
    )
    .bind(role)
    .fetch_one(&app.pool)
    .await
    .expect("query runs")
    .is_some()
}

/// The role codes a party's roles route lists.
async fn listed_roles(app: &TestApp, token: &str, party: Uuid) -> Vec<String> {
    let response = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(token))
        .await;

    assert_eq!(response.status, StatusCode::OK, "{}", response.body);

    response.data()["roles"]
        .as_array()
        .unwrap_or_else(|| panic!("roles is not a list: {}", response.body))
        .iter()
        .map(|role| {
            role["roleTypeId"]
                .as_str()
                .unwrap_or_else(|| panic!("a role carries no roleTypeId: {}", response.body))
                .to_owned()
        })
        .collect()
}

#[tokio::test]
async fn a_role_row_stamped_with_another_tenant_is_not_mine_to_read_or_remove() {
    // The row differs from one this tenant could hold only by its `tenant_id`:
    // same party, same role type. Nothing can write that row today - role types
    // and parties are both tenant-scoped - which is exactly why the filters
    // that would exclude it need a probe. Defence in depth that nothing tests
    // is indistinguishable from defence in depth that does not work.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;
    let supplier = role_type_id(&app, "SUPPLIER").await;
    let foreign_role = Uuid::now_v7();

    // A `starts_at` of its own, which until #115 was what kept this row from
    // colliding with an assignment of ours. The key no longer includes the
    // date, so the two can only coexist while this party holds no live
    // SUPPLIER of its own — which is the state the three probes below run in,
    // and the fourth probe is rebuilt around that.
    sqlx::query(
        "INSERT INTO mdm_party_roles (id, tenant_id, party_id, role_type_id, starts_at)
         VALUES ($1, $2, $3, $4, TIMESTAMPTZ '2025-01-01T00:00:00Z')",
    )
    .bind(foreign_role)
    .bind(other_tenant)
    .bind(party)
    .bind(supplier)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's role row");

    // `list_party_roles`: the party holds nothing, and that row is not a role
    // of its.
    assert!(
        listed_roles(&app, &token, party).await.is_empty(),
        "another tenant's role row was listed as this party's"
    );

    // `soft_delete_party_role`: there is nothing here to remove, and the other
    // tenant's row is not what the close may reach for instead.
    assert_eq!(
        app.delete(&role_path(party, "SUPPLIER"), Some(&token))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert!(
        !is_closed(&app, foreign_role).await,
        "removing a role this party does not hold closed another tenant's row"
    );

    // `find_live_party_role`: this used to assign over the top of their row and
    // assert a 201 rather than a 200 — the service treating their row as
    // absent. **That probe is unconstructible since #115** and is not quietly
    // dropped: `uq_mdm_party_roles_party_id_role_type_id` is not tenant-scoped,
    // so their row and ours cannot both be live on one party and role type. The
    // database refuses the state the probe needed.
    //
    // What replaces it is stronger than what it proved. The old assertion said
    // the service's tenant filter ignores their row; this says the row cannot
    // sit beside ours at all, which is the same protection without depending on
    // a predicate anyone can forget to write.
    let refused = sqlx::query(
        "INSERT INTO mdm_party_roles (id, tenant_id, party_id, role_type_id, starts_at)
         VALUES ($1, (SELECT tenant_id FROM mdm_parties WHERE id = $2), $2, $3, now())",
    )
    .bind(Uuid::now_v7())
    .bind(party)
    .bind(supplier)
    .execute(&app.pool)
    .await
    .expect_err("our own live SUPPLIER row was accepted beside another tenant's");

    assert!(
        refused
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation()),
        "the second live row was refused, but not by the unique index: {refused}"
    );

    // Their row is untouched by the refusal, and this party still holds nothing.
    assert!(
        !is_closed(&app, foreign_role).await,
        "the refused insert closed another tenant's role row"
    );
    assert!(
        listed_roles(&app, &token, party).await.is_empty(),
        "the refused insert left this party holding a role"
    );
}

#[tokio::test]
async fn removing_a_role_twice_is_a_404_the_second_time() {
    // `soft_delete_party_role` counts the rows it closed and the service turns
    // zero into the 404. Without its `deleted_at` filter the second call would
    // close an already-closed row, report one, and answer 204.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;

    assert_eq!(
        app.delete(&role_path(party, "SUPPLIER"), Some(&token))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.delete(&role_path(party, "SUPPLIER"), Some(&token))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_profile_row_stamped_with_another_tenant_is_not_read_back() {
    // The role stays this tenant's, so `load_roles` asks for all four profiles
    // and each profile query answers for itself. Restamping the role instead
    // would take `holds()` to false and the profile would be absent because it
    // was never asked for - which is the shape this issue is about.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = party_holding_every_profiled_role(&app, &token, "0001").await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;

    for (table, _) in PROFILE_TABLES {
        // Table names interpolated from the constant above, never from data;
        // the values are still bound (coding standard §2.5).
        let moved = sqlx::query(&format!(
            "UPDATE {table} SET tenant_id = $1 WHERE party_id = $2"
        ))
        .bind(other_tenant)
        .bind(party)
        .execute(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("restamp {table}: {error}"))
        .rows_affected();

        assert_eq!(moved, 1, "{table} had no profile row to restamp");
    }

    let response = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await;
    let data = response.data();

    assert_eq!(
        listed_roles(&app, &token, party).await,
        vec!["CONTACT", "CUSTOMER", "EMPLOYEE", "SUPPLIER"],
        "the roles went with the profiles: {data}"
    );

    for (table, member) in PROFILE_TABLES {
        assert!(
            data["profiles"][member].is_null(),
            "{table} was read across a tenant boundary: {data}"
        );
    }
}

#[tokio::test]
async fn a_soft_deleted_profile_row_is_not_read_back() {
    // The mirror of the test above, for the other filter each profile query
    // carries. Removing the role closes both rows together, so this closes the
    // profile alone: it is the profile query's own filter under test.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = party_holding_every_profiled_role(&app, &token, "0001").await;

    for (table, _) in PROFILE_TABLES {
        let closed = sqlx::query(&format!(
            "UPDATE {table} SET deleted_at = now() WHERE party_id = $1"
        ))
        .bind(party)
        .execute(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("soft-delete {table}: {error}"))
        .rows_affected();

        assert_eq!(closed, 1, "{table} had no profile row to soft-delete");
    }

    let response = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await;
    let data = response.data();

    assert_eq!(
        listed_roles(&app, &token, party).await,
        vec!["CONTACT", "CUSTOMER", "EMPLOYEE", "SUPPLIER"],
        "the roles went with the profiles: {data}"
    );

    for (table, member) in PROFILE_TABLES {
        assert!(
            data["profiles"][member].is_null(),
            "a soft-deleted {table} row was read: {data}"
        );
    }
}

// ---------------------------------------------------------------------------
// Audit
// ---------------------------------------------------------------------------

#[tokio::test]
async fn assigning_and_removing_a_role_are_audited_under_the_business_name() {
    // Acceptance criterion 6. Naming convention §7: a master-data event uses
    // the role's domain name — `Supplier.Created` — even though the storage is
    // party-based, because "a supplier was created" is what happened.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;
    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        json!({ "fromDate": "2026-02-01T00:00:00Z" }),
    )
    .await;
    app.delete(&role_path(party, "SUPPLIER"), Some(&token))
        .await;

    let events: Vec<(String, String)> = sqlx::query_as(
        "SELECT event_type, action
           FROM audit_events
          WHERE object_id = $1 AND action LIKE 'ROLE_%'
          ORDER BY created_at, id",
    )
    .bind(party)
    .fetch_all(&app.pool)
    .await
    .expect("query runs");

    assert_eq!(
        events,
        vec![
            ("Supplier.Created".to_owned(), "ROLE_ASSIGNED".to_owned()),
            ("Supplier.Updated".to_owned(), "ROLE_UPDATED".to_owned()),
            ("Supplier.Removed".to_owned(), "ROLE_REMOVED".to_owned()),
        ]
    );
}

#[tokio::test]
async fn a_tenant_role_type_is_audited_under_the_name_the_tenant_gave_it() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, person("PARTY-AUD", "Sri", "Wahyuni")).await;

    sqlx::query(
        "INSERT INTO mdm_role_types (id, tenant_id, role_type_code, name, is_system)
         VALUES ($1, $2, 'ORGANIZATION_UNIT_LEAD', 'Unit Lead', false)",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .execute(&app.pool)
    .await
    .expect("insert a tenant role type");

    app.put(
        &role_path(party, "ORGANIZATION_UNIT_LEAD"),
        Some(&token),
        json!({ "fromDate": "2026-01-01T00:00:00Z" }),
    )
    .await;

    let event_type: String = sqlx::query_scalar(
        "SELECT event_type FROM audit_events WHERE object_id = $1 AND action = 'ROLE_ASSIGNED'",
    )
    .bind(party)
    .fetch_one(&app.pool)
    .await
    .expect("the assignment was not audited");

    // Dotted PascalCase, per naming convention §7 — not the SCREAMING_SNAKE the
    // code column holds.
    assert_eq!(event_type, "OrganizationUnitLead.Created");
}

#[tokio::test]
async fn a_role_type_from_another_tenant_does_not_resolve() {
    // Separate from the party-scoping case above, which this does not cover:
    // there, all three routes refuse at the party lookup and never reach the
    // role type. Here the party is the caller's own, so the only thing standing
    // between it and another tenant's vocabulary is the scoping on
    // `find_role_type_id` — and a role type that crossed the boundary would be
    // a foreign key from this tenant's data into that one's.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;
    sqlx::query(
        "INSERT INTO mdm_role_types (id, tenant_id, role_type_code, name, is_system)
         VALUES ($1, $2, 'FOREIGN_ROLE', 'Foreign Role', false)",
    )
    .bind(Uuid::now_v7())
    .bind(other_tenant)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's role type");

    let assigned = app
        .put(
            &role_path(party, "FOREIGN_ROLE"),
            Some(&token),
            json!({ "fromDate": "2026-01-01T00:00:00Z" }),
        )
        .await;

    assert_eq!(
        assigned.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "another tenant's role type resolved: {}",
        assigned.body
    );
    assert_eq!(assigned.body["error"]["details"][0]["path"], "roleTypeId");

    let roles: i64 = sqlx::query_scalar("SELECT count(*) FROM mdm_party_roles")
        .fetch_one(&app.pool)
        .await
        .expect("query runs");
    assert_eq!(roles, 0, "the role was assigned across a tenant boundary");
}

// ---------------------------------------------------------------------------
// Deleting the party (#103)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn deleting_a_party_releases_the_business_numbers_it_held() {
    // The five steps from #103, which succeeded through step 4 and failed at
    // step 5 before this was fixed. `uq_mdm_supplier_profiles_tenant_id_supplier_number`
    // is partial on `deleted_at IS NULL`, so a profile left live behind a
    // deleted party kept the number — and no route could reach it to release
    // it, because `remove_role` 404s at the party lookup.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let first = create_party(&app, &token, party_group("PARTY-A", "Acme Supplies")).await;
    let assigned = app
        .put(
            &role_path(first, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    let deleted = app
        .delete(&format!("{PARTIES}/{first}"), Some(&token))
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    // **The second party takes a different code, and that is the change #107
    // made.** This used to reuse `PARTY-A`, on the grounds that the party code
    // was released by the same kind of partial index as the supplier number.
    // It no longer is: `0018_party_code_is_not_released.sql` made
    // `uq_mdm_parties_tenant_id_party_code` total, so a deleted party keeps its
    // `partyId` forever and re-creating it is a 409.
    //
    // The two now differ deliberately, and #107 says so in as many words: a
    // party code is a business identifier that must name one thing over time,
    // while a supplier number is a slot in a sequence that a deleted supplier
    // has no claim on. #107 also records that the pair should be decided
    // together and leaves the numbers to #103 — so the asymmetry is a known
    // open question, not an oversight, and this comment is where the next
    // reader meets it.
    let second = create_party(&app, &token, party_group("PARTY-B", "Acme Supplies Again")).await;

    let reassigned = app
        .put(
            &role_path(second, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;
    assert_eq!(
        reassigned.status,
        StatusCode::CREATED,
        "the supplier number is still held by the deleted party: {}",
        reassigned.body
    );

    let live_for_first: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mdm_supplier_profiles WHERE party_id = $1 AND deleted_at IS NULL",
    )
    .bind(first)
    .fetch_one(&app.pool)
    .await
    .expect("query runs");
    assert_eq!(live_for_first, 0, "the deleted party kept a live profile");
}

#[tokio::test]
async fn deleting_a_party_leaves_no_live_role_or_profile_behind_it() {
    // #103 acceptance criterion 1, across every role the party held rather
    // than only the first — the close is one statement over all of them, and a
    // version that closed one would pass a single-role test.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme Trading")).await;
    for (role, body) in [
        ("SUPPLIER", supplier_profile("SUP-0001")),
        ("CUSTOMER", customer_profile("CUS-0001")),
    ] {
        let assigned = app.put(&role_path(party, role), Some(&token), body).await;
        assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);
    }

    let deleted = app
        .delete(&format!("{PARTIES}/{party}"), Some(&token))
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    for table in [
        "mdm_party_roles",
        "mdm_supplier_profiles",
        "mdm_customer_profiles",
    ] {
        let live: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM {table} WHERE party_id = $1 AND deleted_at IS NULL"
        ))
        .bind(party)
        .fetch_one(&app.pool)
        .await
        .expect("query runs");

        assert_eq!(live, 0, "{table} kept a live row behind a deleted party");
    }

    // Closed, not erased: the history the removal path is careful to keep is
    // kept here too, and `ends_at` says when it stopped.
    let closed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mdm_party_roles
          WHERE party_id = $1 AND deleted_at IS NOT NULL AND ends_at IS NOT NULL",
    )
    .bind(party)
    .fetch_one(&app.pool)
    .await
    .expect("query runs");
    assert_eq!(
        closed, 2,
        "the delete erased the role history it should keep"
    );
}

#[tokio::test]
async fn deleting_one_party_does_not_close_another_partys_roles() {
    // The close is aimed at one party. A version scoped to the tenant rather
    // than to the party would take every supplier in the tenant out with the
    // one being deleted, and the request would still answer 204.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // The survivor exists *before* the delete, which is what makes this test
    // able to fail: created afterwards, it could not be affected by it.
    let survivor = create_party(&app, &token, party_group("PARTY-LIVE", "Still Trading")).await;
    let kept = app
        .put(
            &role_path(survivor, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0002"),
        )
        .await;
    assert_eq!(kept.status, StatusCode::CREATED, "{}", kept.body);

    let doomed = create_party(&app, &token, party_group("PARTY-ACME", "Acme Trading")).await;
    let assigned = app
        .put(
            &role_path(doomed, "CUSTOMER"),
            Some(&token),
            customer_profile("CUS-0001"),
        )
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    let deleted = app
        .delete(&format!("{PARTIES}/{doomed}"), Some(&token))
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    for (table, party, label) in [
        ("mdm_party_roles", survivor, "role"),
        ("mdm_supplier_profiles", survivor, "supplier profile"),
    ] {
        let live: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM {table} WHERE party_id = $1 AND deleted_at IS NULL"
        ))
        .bind(party)
        .fetch_one(&app.pool)
        .await
        .expect("query runs");

        assert_eq!(live, 1, "deleting one party closed another party's {label}");
    }

    // And the survivor is still reachable as the supplier it is.
    let aggregate = app
        .get(&format!("{PARTIES}/{survivor}"), Some(&token))
        .await;
    assert_eq!(aggregate.status, StatusCode::OK, "{}", aggregate.body);
    assert_eq!(
        aggregate.data()["profiles"]["supplier"]["supplierNumber"],
        "SUP-0002"
    );
}

#[tokio::test]
async fn a_delete_that_finds_nothing_writes_nothing() {
    // The party lookup refuses before the close runs, so a 404 leaves the
    // tenant exactly as it was — including the second delete of a party that
    // was already deleted.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme Trading")).await;
    let assigned = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    let first = app
        .delete(&format!("{PARTIES}/{party}"), Some(&token))
        .await;
    assert_eq!(first.status, StatusCode::NO_CONTENT, "{}", first.body);

    let closed_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM mdm_party_roles WHERE party_id = $1")
            .bind(party)
            .fetch_one(&app.pool)
            .await
            .expect("query runs");

    let again = app
        .delete(&format!("{PARTIES}/{party}"), Some(&token))
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND, "{}", again.body);

    let unchanged: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM mdm_party_roles WHERE party_id = $1")
            .bind(party)
            .fetch_one(&app.pool)
            .await
            .expect("query runs");
    assert_eq!(
        closed_at, unchanged,
        "a refused delete rewrote the history of an already-closed role"
    );

    let missing = app
        .delete(&format!("{PARTIES}/{}", Uuid::now_v7()), Some(&token))
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND, "{}", missing.body);
}

// ---------------------------------------------------------------------------
// Concurrency (#105)
// ---------------------------------------------------------------------------

/// A role type this tenant defines, with **no profile table behind it**.
///
/// That is deliberate and is #105 acceptance criterion 2. For the four profiled
/// roles the duplicate is masked into a different symptom: the profile's
/// `uq_…_party_id` index rejects the second insert, so the race surfaces as a
/// spurious 409 rather than as two live roles. A concurrency test written
/// against SUPPLIER would be watching the mask, not the defect.
async fn given_role_type_without_a_profile(app: &TestApp, code: &str) {
    sqlx::query(
        "INSERT INTO mdm_role_types (id, tenant_id, role_type_code, name, is_system)
         VALUES ($1, $2, $3, $4, false)",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(code)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("insert the tenant role type");
}

async fn live_roles(app: &TestApp, party: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM mdm_party_roles WHERE party_id = $1 AND deleted_at IS NULL",
    )
    .bind(party)
    .fetch_one(&app.pool)
    .await
    .expect("query runs")
}

// ---------------------------------------------------------------------------
// One live role per party per role type (#115)
// ---------------------------------------------------------------------------

/// The guard from `0024_one_live_role_per_party.sql`, lifted out of the file
/// rather than copied into this one.
///
/// A copy would go on passing while the migration's own SQL drifted away from
/// it, which is the failure a test of a migration is most likely to have.
/// `include_str!` makes the two the same text by construction.
fn migration_guard() -> &'static str {
    const MIGRATION: &str = include_str!("../migrations/0024_one_live_role_per_party.sql");

    let start = MIGRATION
        .find("DO $$")
        .expect("0024 no longer opens its guard with `DO $$`");
    let end = MIGRATION[start..]
        .find("$$;")
        .expect("0024's guard no longer closes with `$$;`")
        + "$$;".len();

    &MIGRATION[start..start + end]
}

#[tokio::test]
async fn the_database_refuses_a_second_live_role_of_the_same_type() {
    // #115 acceptance criterion 2, and it is written against the database
    // rather than the route on purpose. `assign_role` holds the party row under
    // `FOR UPDATE` and updates in place, so no request it accepts can produce a
    // second live row — which means a test that went through the service would
    // pass against an index that had never changed. This inserts the row the
    // service will not.
    //
    // The date is deliberately different from the assignment's. Under the old
    // key that made the row legal; under `uq_mdm_party_roles_party_id_role_type_id`
    // it makes no difference, which is the whole change.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;
    let supplier = role_type_id(&app, "SUPPLIER").await;

    let assigned = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    let refused = sqlx::query(
        "INSERT INTO mdm_party_roles (id, tenant_id, party_id, role_type_id, starts_at)
         VALUES ($1, (SELECT tenant_id FROM mdm_parties WHERE id = $2), $2, $3,
                 TIMESTAMPTZ '2025-01-01T00:00:00Z')",
    )
    .bind(Uuid::now_v7())
    .bind(party)
    .bind(supplier)
    .execute(&app.pool)
    .await
    .expect_err("the database accepted a second live SUPPLIER row for one party");

    assert!(
        refused
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation()),
        "the second live row was refused, but not by the unique index: {refused}"
    );

    assert_eq!(
        live_roles(&app, party).await,
        1,
        "the refused insert left the party holding SUPPLIER more than once"
    );
}

#[tokio::test]
async fn a_role_ended_and_assigned_again_is_two_rows_and_one_live_one() {
    // The case that made `starts_at` look load-bearing, and the reason it was
    // not: a party that was a supplier, stopped, and started again keeps both
    // periods. The earlier one carries `deleted_at`, so the partial index does
    // not see it and the second assignment is not a collision.
    //
    // Without this the migration would rest on a doc comment. `remove_role`
    // setting `deleted_at` alongside `ends_at` is the entire reason the tighter
    // key is safe, and nothing else here would fail if it stopped doing so.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let first = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0001"),
        )
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);

    assert_eq!(
        app.delete(&role_path(party, "SUPPLIER"), Some(&token))
            .await
            .status,
        StatusCode::NO_CONTENT
    );

    let again = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            supplier_profile("SUP-0002"),
        )
        .await;
    assert_eq!(
        again.status,
        StatusCode::CREATED,
        "re-assigning an ended role was refused — the closed period collided with the new one: {}",
        again.body
    );

    assert_eq!(
        live_roles(&app, party).await,
        1,
        "the party holds SUPPLIER more than once after being re-assigned it"
    );

    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM mdm_party_roles WHERE party_id = $1")
        .bind(party)
        .fetch_one(&app.pool)
        .await
        .expect("query runs");
    assert_eq!(
        all, 2,
        "the ended period was overwritten rather than kept beside the new one"
    );
}

#[tokio::test]
async fn the_migration_guard_names_a_duplicate_rather_than_repairing_it() {
    // #115 acceptance criterion 4. The migration refuses to choose which of two
    // live assignments is the real one — they differ in `starts_at`, `comments`
    // and `attributes_json`, and one profile sits behind both — so it names
    // them and stops, exactly as `0018` does for a duplicated party code.
    //
    // Building the state it looks for means taking the index off first, which
    // is what the migration itself does after the guard runs. The whole thing
    // is a transaction that rolls back, and each test owns its database, so no
    // other test sees the schema move.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;
    let supplier = role_type_id(&app, "SUPPLIER").await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;

    let mut transaction = app.pool.begin().await.expect("open a transaction");

    sqlx::query("DROP INDEX uq_mdm_party_roles_party_id_role_type_id")
        .execute(&mut *transaction)
        .await
        .expect("drop the index the migration creates");

    sqlx::query(
        "INSERT INTO mdm_party_roles (id, tenant_id, party_id, role_type_id, starts_at)
         VALUES ($1, (SELECT tenant_id FROM mdm_parties WHERE id = $2), $2, $3,
                 TIMESTAMPTZ '2025-01-01T00:00:00Z')",
    )
    .bind(Uuid::now_v7())
    .bind(party)
    .bind(supplier)
    .execute(&mut *transaction)
    .await
    .expect("seed the duplicate the guard exists to find");

    let raised = sqlx::query(migration_guard())
        .execute(&mut *transaction)
        .await
        .expect_err("the guard passed a database holding one role twice");

    let message = raised
        .as_database_error()
        .map(|error| error.message().to_owned())
        .unwrap_or_default();

    assert!(
        message.contains("issue #115"),
        "the guard raised something other than its own exception: {message}"
    );
    assert!(
        message.contains(&party.to_string()),
        "the guard refused without naming the offending party, which is what makes it actionable: {message}"
    );

    transaction
        .rollback()
        .await
        .expect("roll back the dropped index");

    // The rollback took the seeded duplicate with it, and the index is back.
    assert_eq!(
        live_roles(&app, party).await,
        1,
        "the transaction leaked its duplicate into the database"
    );
}

#[tokio::test]
async fn two_concurrent_assignments_leave_the_party_holding_the_role_once() {
    // #105, and the reason it is written as a loop rather than as one attempt:
    // the verifier's first single-shot probe passed. The defect surfaced on the
    // thirtieth run. **A concurrency test that runs once and goes green is not
    // evidence**, so this runs the race twenty times and every round has to
    // hold.
    //
    // The two requests carry different `fromDate` values on purpose, and since
    // #115 that is about the lock rather than about the index. The index is now
    // `(party_id, role_type_id)`, so a lost race is refused whatever dates the
    // two requests carry — which means the count below can no longer tell a
    // working lock from a missing one on its own. **The status assertion is
    // what carries the test now**: without the lock the loser takes a unique
    // violation and answers 500, so a round that ends in two live rows and a
    // round that ends in a 500 are both failures, and both are checked.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    given_role_type_without_a_profile(&app, "DISTRIBUTOR").await;

    const ROUNDS: usize = 20;

    for round in 0..ROUNDS {
        let party = create_party(
            &app,
            &token,
            party_group(&format!("PARTY-{round:04}"), "Acme Distribution"),
        )
        .await;
        let path = role_path(party, "DISTRIBUTOR");

        let (first, second) = tokio::join!(
            app.put(
                &path,
                Some(&token),
                json!({ "fromDate": "2026-01-01T00:00:00Z" }),
            ),
            app.put(
                &path,
                Some(&token),
                json!({ "fromDate": "2026-02-01T00:00:00Z" }),
            ),
        );

        assert_eq!(
            live_roles(&app, party).await,
            1,
            "round {round}: the party holds DISTRIBUTOR twice — {} and {}",
            first.body,
            second.body
        );

        // Both requests succeeded: one created the assignment and the other
        // updated it. Serialising the two must not turn a legitimate request
        // into an error.
        for (label, response) in [("first", &first), ("second", &second)] {
            assert!(
                response.status == StatusCode::CREATED || response.status == StatusCode::OK,
                "round {round}: the {label} request failed with {} — {}",
                response.status,
                response.body
            );
        }

        // Exactly one of them created it. Two 201s would mean two inserts even
        // if one was later cleaned up, and two 200s would mean neither reported
        // the create that must have happened.
        let created = [&first, &second]
            .iter()
            .filter(|response| response.status == StatusCode::CREATED)
            .count();
        assert_eq!(
            created, 1,
            "round {round}: {created} of the two requests reported a create — {} and {}",
            first.body, second.body
        );
    }
}

#[tokio::test]
async fn concurrent_assignment_of_a_profiled_role_is_not_a_conflict() {
    // #105 acceptance criterion 3. Before the fix the profile's unique index
    // caught what the service missed, and the loser got
    // `409 That profile number is already in use` — a misleading answer to a
    // request that did nothing wrong, about a number it was entitled to send.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    const ROUNDS: usize = 10;

    for round in 0..ROUNDS {
        let party = create_party(
            &app,
            &token,
            party_group(&format!("PARTY-{round:04}"), "Acme Supplies"),
        )
        .await;
        let path = role_path(party, "SUPPLIER");
        let number = format!("SUP-{round:04}");

        // Different `fromDate`s, for the same reason as the test above. The
        // original reason was that identical ones made the *role* index collide
        // so the profile index never got the chance to produce the spurious 409
        // this is about — the first version of this test sent the same date
        // twice and could not fail, and the mutation that restores the defect
        // left it green. Since #115 the role index collides on any date, so the
        // dates no longer decide which index speaks first; the lock does, by
        // making sure only one insert is ever attempted.
        let (first, second) = tokio::join!(
            app.put(
                &path,
                Some(&token),
                supplier_profile_from(&number, "2026-01-01T00:00:00Z"),
            ),
            app.put(
                &path,
                Some(&token),
                supplier_profile_from(&number, "2026-02-01T00:00:00Z"),
            ),
        );

        for (label, response) in [("first", &first), ("second", &second)] {
            assert!(
                response.status == StatusCode::CREATED || response.status == StatusCode::OK,
                "round {round}: the {label} request answered {} — {}",
                response.status,
                response.body
            );
        }

        let created = [&first, &second]
            .iter()
            .filter(|response| response.status == StatusCode::CREATED)
            .count();
        assert_eq!(
            created, 1,
            "round {round}: {created} of the two requests reported a create — {} and {}",
            first.body, second.body
        );

        assert_eq!(
            live_roles(&app, party).await,
            1,
            "round {round}: the party holds SUPPLIER twice"
        );

        let profiles: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM mdm_supplier_profiles
              WHERE party_id = $1 AND deleted_at IS NULL",
        )
        .bind(party)
        .fetch_one(&app.pool)
        .await
        .expect("query runs");
        assert_eq!(
            profiles, 1,
            "round {round}: the party has two live profiles"
        );
    }
}

#[tokio::test]
async fn a_party_deleted_mid_assignment_does_not_get_the_role() {
    // The second race the lock closes. The party is read inside the
    // transaction that writes, so a delete that commits first is seen: the
    // assignment answers 404 rather than writing a live role onto a party that
    // no longer exists — which #103 has just finished cleaning up after.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    given_role_type_without_a_profile(&app, "DISTRIBUTOR").await;

    for round in 0..10 {
        let party = create_party(
            &app,
            &token,
            party_group(&format!("PARTY-{round:04}"), "Acme Distribution"),
        )
        .await;

        let delete_path = format!("{PARTIES}/{party}");
        let assign_path = role_path(party, "DISTRIBUTOR");

        let (deleted, assigned) = tokio::join!(
            app.delete(&delete_path, Some(&token)),
            app.put(
                &assign_path,
                Some(&token),
                json!({ "fromDate": "2026-01-01T00:00:00Z" }),
            ),
        );

        assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

        // Either order is legal — the assignment may win the race and be
        // closed by the delete, or lose it and be refused. What must not
        // happen is a live role on a deleted party.
        assert!(
            assigned.status == StatusCode::CREATED || assigned.status == StatusCode::NOT_FOUND,
            "round {round}: unexpected {} — {}",
            assigned.status,
            assigned.body
        );
        assert_eq!(
            live_roles(&app, party).await,
            0,
            "round {round}: a deleted party kept a live role, assigned answered {}",
            assigned.status
        );
    }
}

// ---------------------------------------------------------------------------
// One connection at a time (#118)
// ---------------------------------------------------------------------------

/// A department for a profile to name, so that resolving the profile has a
/// query to run. Without one, `resolve_profile_references` returns before it
/// touches the database and the test below cannot fail.
async fn given_department(app: &TestApp, code: &str) -> Uuid {
    let id = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO departments (id, tenant_id, department_code, name)
         VALUES ($1, $2, $3, 'Procurement')",
    )
    .bind(id)
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("insert a department");

    id
}

#[tokio::test]
async fn assigning_a_role_takes_one_connection_at_a_time() {
    // #118. `assign_role` opened its transaction — one connection, held until
    // commit — and then called `resolve_profile_references`, which runs on the
    // pool and takes a second. Ten concurrent profiled assignments against the
    // production ceiling of ten therefore waited on connections held by each
    // other, stalled for the acquire timeout and answered 500. A self-deadlock,
    // not contention: the requests were not waiting on the database.
    //
    // Written by holding connections rather than by racing requests, because
    // racing cannot express it here. Two concurrent requests need four
    // connections and `TEST_POOL_MAX_CONNECTIONS` is five, which is why the two
    // races #116 added stayed green through the whole of #118's lifetime.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let department = given_department(&app, "DEPT-ONECONN").await;
    let employee = create_party(&app, &token, person("PARTY-ONECONN", "Ada", "Byron")).await;

    // Every connection but one. What is left is enough for a request that needs
    // one at a time and not enough for one that holds a transaction open while
    // acquiring a second.
    let mut held = Vec::new();
    for _ in 1..common::TEST_POOL_MAX_CONNECTIONS {
        held.push(
            app.serving_pool
                .acquire()
                .await
                .expect("the harness pool has a connection to hold"),
        );
    }

    let assigned = app
        .put(
            &role_path(employee, "EMPLOYEE"),
            Some(&token),
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": {
                    "employee": {
                        "employeeNumber": "EMP-ONECONN",
                        "departmentId": department,
                    }
                },
            }),
        )
        .await;

    drop(held);

    assert_eq!(
        assigned.status,
        StatusCode::CREATED,
        "an assignment answered {} with one connection free — it took two: {}",
        assigned.status,
        assigned.body
    );
}

#[tokio::test]
async fn a_request_aimed_at_no_party_is_a_404_before_its_profile_is_resolved() {
    // The ordering #118's fix had to keep. Hoisting `resolve_profile_references`
    // out of the transaction moves it ahead of the locked party lookup, so
    // without the read that precedes it a request aimed at nothing would be
    // answered `422 no such department` instead of `404 no such party` — a
    // silent contract change inside an availability fix.
    //
    // It is also the ordering `list_role_view` argues for: refuse on the
    // resource before reading the request.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let refused = app
        .put(
            &role_path(Uuid::now_v7(), "EMPLOYEE"),
            Some(&token),
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": {
                    "employee": {
                        "employeeNumber": "EMP-NOWHERE",
                        "departmentId": Uuid::now_v7(),
                    }
                },
            }),
        )
        .await;

    assert_eq!(
        refused.status,
        StatusCode::NOT_FOUND,
        "a request aimed at no party was answered about its profile: {}",
        refused.body
    );
}

// ---------------------------------------------------------------------------
// The predicates the fixes' own queries carry (#121)
// ---------------------------------------------------------------------------

/// A role type with this code in `tenant`, so that a role row stamped with that
/// tenant is reachable by a query that has stopped scoping.
///
/// `a_role_row_stamped_with_another_tenant_is_not_mine_to_read_or_remove` points
/// its foreign row at *this* tenant's role type, which is enough for the three
/// queries it probes because none of them joins `mdm_role_types` on the tenant.
/// The read-back below needs a role type of the other tenant's own, so that the
/// foreign row is a genuine second candidate rather than one the join drops.
async fn given_foreign_role_type(app: &TestApp, tenant: Uuid, code: &str) -> Uuid {
    let id = Uuid::now_v7();

    sqlx::query(
        "INSERT INTO mdm_role_types (id, tenant_id, role_type_code, name, is_system)
         VALUES ($1, $2, $3, $4, false)",
    )
    .bind(id)
    .bind(tenant)
    .bind(code)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's role type");

    id
}

#[tokio::test]
async fn the_assignment_answered_with_is_the_row_this_call_wrote() {
    // #121, and then #119 — the same property reached twice, by two different
    // routes, and worth keeping for the second.
    //
    // `find_party_role` looked the row up again by
    // `(tenant_id, party_id, role_type_code)`, which matches one row only
    // because of the tenant predicate — so the predicate could not be pinned by
    // a test: dropping it made the query match two rows and `fetch_optional`
    // return an unspecified one, and asserting which would have been asserting
    // on undefined behaviour. Under the mutation this test passed, which is
    // exactly the shape #106 was about. #121 made the read-back a primary-key
    // lookup so a second candidate could not exist.
    //
    // **#119 removed the read-back altogether.** The route answers with the
    // request it was given, so the property this test names now holds by
    // construction rather than by a predicate: there is no query left that could
    // return the wrong row. That makes it a *guard* rather than a probe — it
    // fails if an answer built from storage is ever reintroduced here, which is
    // the change that would put both #119 and #121 back at once. The fixture is
    // kept exactly as it was: another tenant holding the same role code on the
    // same party, present and still not the answer.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;
    let their_supplier = given_foreign_role_type(&app, other_tenant, "SUPPLIER").await;

    // Their SUPPLIER assignment on our party: the same party, the same role
    // code, and a `starts_at` of its own so it cannot collide with ours.
    sqlx::query(
        "INSERT INTO mdm_party_roles (id, tenant_id, party_id, role_type_id, starts_at, comments)
         VALUES ($1, $2, $3, $4, TIMESTAMPTZ '2025-01-01T00:00:00Z', 'the other tenant''s row')",
    )
    .bind(Uuid::now_v7())
    .bind(other_tenant)
    .bind(party)
    .bind(their_supplier)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's role row");

    let mut assignment = supplier_profile("SUP-0001");
    assignment["comments"] = json!("ours");

    let assigned = app
        .put(&role_path(party, "SUPPLIER"), Some(&token), assignment)
        .await;

    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);
    assert_eq!(
        assigned.data()["comments"],
        "ours",
        "the assign route answered with another tenant's role row: {}",
        assigned.body
    );
    assert_eq!(
        assigned.data()["fromDate"],
        "2026-01-01T00:00:00Z",
        "the assign route answered with another tenant's dates: {}",
        assigned.body
    );

    // And the update path, which reads back the row it updated rather than the
    // one it inserted.
    let restated = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            json!({ "fromDate": "2026-03-01T00:00:00Z" }),
        )
        .await;

    assert_eq!(restated.status, StatusCode::OK, "{}", restated.body);
    assert_eq!(
        restated.data()["fromDate"],
        "2026-03-01T00:00:00Z",
        "the restatement answered with a row it did not write: {}",
        restated.body
    );
}

#[tokio::test]
async fn deleting_a_party_closes_this_tenants_roles_and_leaves_anothers_alone() {
    // #121. `soft_delete_party_roles` was added by the fix for #103 to stop a
    // delete from leaving a live role behind. It closes by party rather than by
    // role type, so its tenant predicate is the only thing keeping the sweep
    // inside the caller's tenant — and nothing exercised it, for the same
    // reason as above.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-0001"),
    )
    .await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;
    let foreign_role = Uuid::now_v7();

    // **Their own SUPPLIER role type, not ours.** This used to reuse our role
    // type id, on the reasoning that a row differing from one of ours only by
    // `tenant_id` is the strongest probe available. Since #115 that row cannot
    // exist beside the assignment above, and the substitute costs this test
    // nothing: `soft_delete_party_roles` closes by `(tenant_id, party_id)` and
    // never looks at the role type at all, so its tenant predicate is still the
    // only thing standing between the sweep and this row. The probe is intact;
    // only the fixture moved.
    let their_supplier = given_foreign_role_type(&app, other_tenant, "SUPPLIER").await;

    sqlx::query(
        "INSERT INTO mdm_party_roles (id, tenant_id, party_id, role_type_id, starts_at)
         VALUES ($1, $2, $3, $4, TIMESTAMPTZ '2025-01-01T00:00:00Z')",
    )
    .bind(foreign_role)
    .bind(other_tenant)
    .bind(party)
    .bind(their_supplier)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's role row");

    let deleted = app
        .delete(&format!("{PARTIES}/{party}"), Some(&token))
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    // Ours closed — that is #103's fix, and it still holds.
    assert_eq!(
        live_roles(&app, party).await,
        1,
        "the delete left one of this party's roles live, or closed the wrong count"
    );

    // Theirs did not.
    assert!(
        !is_closed(&app, foreign_role).await,
        "deleting a party closed another tenant's role row"
    );
}

#[tokio::test]
async fn a_restatement_that_omits_everything_optional_clears_the_end_date_and_keeps_the_rest() {
    // #120. `update_party_role` treats five columns two ways in one statement:
    //
    //     SET starts_at       = $2,                           -- replaced
    //         ends_at         = $3,                           -- replaced
    //         status          = COALESCE($4, status),         -- merged
    //         comments        = COALESCE($5, comments),       -- merged
    //         attributes_json = COALESCE($6, attributes_json) -- merged
    //
    // The asymmetry is deliberate and the reason is good — the period is what a
    // PUT to an assignment is *for*, and a `thruDate` that could be set but
    // never cleared would make an ended role impossible to reopen. What #120 is
    // about is that no caller could learn it: the reason lived in a doc comment
    // on the repository function, and the behaviour was discoverable only by
    // losing a `thruDate`.
    //
    // The published contract now states it, asserted by
    // `assigning_a_role_publishes_which_fields_it_replaces_and_which_it_merges`
    // in `router.rs`. This is the other half: what the code actually does, so
    // the two cannot drift apart.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-ACME", "Acme")).await;

    let mut first = supplier_profile("SUP-0001");
    first["thruDate"] = json!("2026-12-31T00:00:00Z");
    first["comments"] = json!("seasonal");
    first["additionalAttributes"] = json!({ "tier": "gold" });
    first["statusId"] = json!("INACTIVE");

    let created = app
        .put(&role_path(party, "SUPPLIER"), Some(&token), first)
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    // A restatement carrying nothing but the period's start.
    let restated = app
        .put(
            &role_path(party, "SUPPLIER"),
            Some(&token),
            json!({ "fromDate": "2026-02-01T00:00:00Z" }),
        )
        .await;
    assert_eq!(restated.status, StatusCode::OK, "{}", restated.body);

    let stored = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(&token))
        .await;
    let role = stored.data()["roles"]
        .as_array()
        .expect("roles is a list")
        .iter()
        .find(|role| role["roleTypeId"] == "SUPPLIER")
        .expect("the party still holds SUPPLIER")
        .clone();

    // Replaced.
    assert_eq!(
        role["fromDate"], "2026-02-01T00:00:00Z",
        "fromDate is documented as replaced: {role}"
    );
    assert_eq!(
        role["thruDate"],
        Value::Null,
        "thruDate is documented as replaced, so omitting it clears it: {role}"
    );

    // Merged.
    assert_eq!(
        role["comments"], "seasonal",
        "comments is documented as merged: {role}"
    );
    assert_eq!(
        role["additionalAttributes"]["tier"], "gold",
        "additionalAttributes is documented as merged: {role}"
    );
    assert_eq!(
        role["statusId"], "INACTIVE",
        "statusId is documented as merged: {role}"
    );

    // And the response reports what *this call* stated, which is the #119 half:
    // `thruDate` null because the call cleared it, and no `comments` member at
    // all because the call did not send one.
    assert_eq!(
        restated.data()["thruDate"],
        Value::Null,
        "{}",
        restated.body
    );
    assert!(
        restated.data().get("comments").is_none(),
        "the response reports a value this call did not send: {}",
        restated.body
    );
}

// ---------------------------------------------------------------------------
// The audit rows hold the stored role (#1058)
// ---------------------------------------------------------------------------

/// The role `role_type` as `GET .../roles` reads it, with its profile under
/// `profile` when it has one. This is what `.Created` audits whole.
async fn stored_role(app: &TestApp, token: &str, party: Uuid, role_type: &str) -> Value {
    let read = app
        .get(&format!("{PARTIES}/{party}/roles"), Some(token))
        .await;
    let data = read.data();
    let mut role = data["roles"]
        .as_array()
        .and_then(|roles| roles.iter().find(|role| role["roleTypeId"] == role_type))
        .unwrap_or_else(|| panic!("the party does not hold {role_type}: {data}"))
        .clone();
    let profile = &data["profiles"][role_type.to_lowercase()];
    if !profile.is_null() {
        role["profile"] = profile.clone();
    }
    role
}

/// What moved between two [`stored_role`] reads, as `.Updated`'s two halves
/// name it: a role field by its own name, a profile field as `profile.<name>`.
fn moved(before: &Value, after: &Value) -> (Value, Value) {
    let flat = |role: &Value| {
        let mut fields = serde_json::Map::new();
        for (name, value) in role.as_object().expect("a role") {
            match (name.as_str(), value.as_object()) {
                ("profile", Some(profile)) => fields.extend(
                    profile
                        .iter()
                        .map(|(name, value)| (format!("profile.{name}"), value.clone())),
                ),
                _ => drop(fields.insert(name.clone(), value.clone())),
            }
        }
        fields
    };
    let (before, after) = (flat(before), flat(after));
    let (mut old, mut new) = (serde_json::Map::new(), serde_json::Map::new());
    for name in before.keys().chain(after.keys()) {
        let (was, is) = (&before[name], &after[name]);
        if was != is {
            old.insert(name.clone(), was.clone());
            new.insert(name.clone(), is.clone());
        }
    }
    (Value::Object(old), Value::Object(new))
}

/// The party's role audit rows, oldest first: action, old half, new half.
async fn role_audit(app: &TestApp, party: Uuid) -> Vec<(String, Value, Value)> {
    sqlx::query_as(
        "SELECT action, COALESCE(old_value_json, 'null'), COALESCE(new_value_json, 'null')
           FROM audit_events WHERE object_id = $1 AND action LIKE 'ROLE_%'
          ORDER BY created_at, id",
    )
    .bind(party)
    .fetch_all(&app.pool)
    .await
    .expect("read the role audit rows")
}

/// **R26-2 ([#1058]): an update audits what moved, read off the stored role.**
/// Record 26's probe: the update to `999999` and `BLACKLISTED` wrote `old` null
/// and `new` `{"hasProfile": true}`; the `fromDate`-only update wrote
/// `{"hasProfile": false}` while the profile was still stored.
///
/// [#1058]: https://github.com/sujanto-gaws/kelir/issues/1058
#[tokio::test]
async fn a_role_update_audits_the_stored_fields_it_moved() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-R262", "Acme")).await;
    let path = role_path(party, "SUPPLIER");

    app.put(&path, Some(&token), supplier_profile("SUP-R262"))
        .await;
    let assigned = stored_role(&app, &token, party, "SUPPLIER").await;
    let update = json!({
        "fromDate": "2026-03-01T00:00:00Z",
        "profile": { "supplier": { "bankAccount": "999999", "approvalStatus": "BLACKLISTED" } },
    });
    let answered = app.put(&path, Some(&token), update).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    let updated = stored_role(&app, &token, party, "SUPPLIER").await;
    app.put(
        &path,
        Some(&token),
        json!({ "fromDate": "2026-04-01T00:00:00Z" }),
    )
    .await;
    let dated = stored_role(&app, &token, party, "SUPPLIER").await;

    let rows = role_audit(&app, party).await;
    assert_eq!(rows.len(), 3, "{rows:?}");
    let (old, new) = moved(&assigned, &updated);
    assert_eq!(rows[1].1, old, "the update's before is the stored role");
    assert_eq!(rows[1].2, new, "the update's after is the stored role");
    assert_eq!(old["profile.bankAccount"], "1234567890");
    assert_eq!(new["profile.bankAccount"], "999999");
    assert_eq!(new["profile.approvalStatus"], "BLACKLISTED");
    assert_eq!(new["fromDate"], "2026-03-01T00:00:00Z");
    assert!(new.get("profile.supplierNumber").is_none(), "{new}");

    // A merge is not an absence: nothing about the profile moved.
    let (old, new) = moved(&updated, &dated);
    assert_eq!((&rows[2].1, &rows[2].2), (&old, &new));
    assert_eq!(new, json!({ "fromDate": "2026-04-01T00:00:00Z" }));

    // The create is the stored role, whole.
    assert_eq!(rows[0], ("ROLE_ASSIGNED".to_owned(), Value::Null, assigned));
}

/// A tenant role type with no profile, as `ORGANIZATION_UNIT_LEAD` above.
async fn tenant_role_type(app: &TestApp, code: &str) {
    sqlx::query(
        "INSERT INTO mdm_role_types (id, tenant_id, role_type_code, name, is_system)
         VALUES ($1, $2, $3, 'Tenant role', false)",
    )
    .bind(Uuid::now_v7())
    .bind(fixtures::SYSTEM_TENANT_ID)
    .bind(code)
    .execute(&app.pool)
    .await
    .expect("insert a tenant role type");
}

/// **[#1058] AC5 and AC6: every profile shape, and a role with none.** The
/// create audits the stored role whole, a comment trimmed; the update, of the
/// role and its profile, what moved.
#[tokio::test]
async fn every_profile_shape_audits_the_stored_role() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    tenant_role_type(&app, "UNIT_LEAD").await;
    let from = "2026-01-01T00:00:00Z";
    let cases = [
        (
            "CUSTOMER",
            customer_profile("CUS-1058"),
            json!({ "fromDate": from, "profile": { "customer": { "creditLimit": "75000000.00" } } }),
            "profile.creditLimit",
        ),
        (
            "EMPLOYEE",
            json!({ "fromDate": from, "profile": { "employee": { "employeeNumber": "EMP-1058" } } }),
            json!({ "fromDate": from, "profile": { "employee": { "position": "Clerk" } } }),
            "profile.position",
        ),
        (
            "CONTACT",
            json!({ "fromDate": from, "profile": { "contact": { "contactType": "PRIMARY", "doNotContact": true } } }),
            json!({ "fromDate": from, "profile": { "contact": { "doNotContact": false } } }),
            "profile.doNotContact",
        ),
        (
            "UNIT_LEAD",
            json!({ "fromDate": from, "comments": "  x  " }),
            json!({ "fromDate": from, "statusId": "INACTIVE" }),
            "statusId",
        ),
    ];

    for (index, (role_type, create, update, key)) in cases.into_iter().enumerate() {
        let code = format!("PARTY-1058-{index}");
        let party = create_party(&app, &token, person(&code, "Shape", role_type)).await;
        let path = role_path(party, role_type);
        let created = app.put(&path, Some(&token), create).await;
        assert_eq!(
            created.status,
            StatusCode::CREATED,
            "{role_type}: {}",
            created.body
        );
        let assigned = stored_role(&app, &token, party, role_type).await;
        let updated = app.put(&path, Some(&token), update).await;
        assert_eq!(
            updated.status,
            StatusCode::OK,
            "{role_type}: {}",
            updated.body
        );
        let after = stored_role(&app, &token, party, role_type).await;

        let rows = role_audit(&app, party).await;
        assert_eq!(
            rows[0],
            ("ROLE_ASSIGNED".to_owned(), Value::Null, assigned.clone()),
            "{role_type}"
        );
        let (old, new) = moved(&assigned, &after);
        assert_eq!((&rows[1].1, &rows[1].2), (&old, &new), "{role_type}");
        assert_eq!(
            new.as_object().map(|half| half.len()),
            Some(1),
            "{role_type}: {new}"
        );
        assert!(
            new.get(key).is_some(),
            "{role_type} did not audit {key}: {new}"
        );
        if role_type == "UNIT_LEAD" {
            assert_eq!(assigned["comments"], "x", "audited as stored, trimmed");
            assert!(assigned.get("profile").is_none(), "{assigned}");
        }
    }
}

/// **[#1058]: a tenant role type spelt as a system one in lower case borrows
/// no profile.** `supplier` is not `SUPPLIER`, so its row carries none.
#[tokio::test]
async fn a_lower_case_tenant_role_borrows_no_system_profile() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    tenant_role_type(&app, "supplier").await;
    let party = create_party(&app, &token, person("PARTY-1058-LOW", "Low", "Case")).await;
    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-LOW"),
    )
    .await;

    let lower = json!({ "fromDate": "2026-01-01T00:00:00Z", "comments": "lower" });
    let created = app
        .put(&role_path(party, "supplier"), Some(&token), lower)
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    let rows = role_audit(&app, party).await;
    let row = rows.last().expect("the tenant role's row");
    assert_eq!(row.2["roleTypeId"], "supplier", "{rows:?}");
    assert!(
        row.2.get("profile").is_none(),
        "borrowed a profile: {rows:?}"
    );
}

/// **[#1058] AC8: a call that moves nothing still writes its row**, with two
/// empty halves, and a blank comment is audited as the `null` it is stored as.
#[tokio::test]
async fn a_role_update_that_moves_nothing_writes_empty_halves() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    tenant_role_type(&app, "IDLE_ROLE").await;
    let party = create_party(&app, &token, person("PARTY-1058-IDLE", "Idle", "Role")).await;
    let body = json!({ "fromDate": "2026-01-01T00:00:00Z", "comments": "   " });

    app.put(&role_path(party, "IDLE_ROLE"), Some(&token), body.clone())
        .await;
    app.put(&role_path(party, "IDLE_ROLE"), Some(&token), body)
        .await;

    let rows = role_audit(&app, party).await;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0].2["comments"], Value::Null, "{rows:?}");
    assert_eq!(rows[1], ("ROLE_UPDATED".to_owned(), json!({}), json!({})));
}

/// How many requests wait on a row lock of `mdm_parties` now.
async fn waiting_on_parties(app: &TestApp) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity
         WHERE datname = current_database() AND wait_event_type = 'Lock'
           AND query ~* '\\mmdm_parties\\M'",
    )
    .fetch_one(&app.pool)
    .await
    .expect("read pg_stat_activity")
}

/// **[#1058] AC7: two updates of one role at once audit one history.** Staged
/// as `two_edits_of_one_role_at_once_audit_one_history` is: the party's row is
/// held `FOR SHARE` until both updates wait on it. A "before" read ahead of
/// the party's lock gives both updates the original role.
#[tokio::test]
async fn two_updates_of_one_role_at_once_audit_one_history() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let token = app.administrator_token().await;
    let party = create_party(&app, &token, party_group("PARTY-1058-RACE", "Race")).await;
    app.put(
        &role_path(party, "SUPPLIER"),
        Some(&token),
        supplier_profile("SUP-RACE"),
    )
    .await;

    let mut holder = app.pool.begin().await.expect("begin the holder");
    sqlx::query("SELECT 1 FROM mdm_parties WHERE id = $1 FOR SHARE")
        .bind(party)
        .execute(&mut *holder)
        .await
        .expect("hold the party's row");
    let updates = ["Raced X", "Raced Y"].map(|comments| {
        let (app, token) = (std::sync::Arc::clone(&app), token.clone());
        tokio::spawn(async move {
            let body = json!({ "fromDate": "2026-01-01T00:00:00Z", "comments": comments });
            app.put(&role_path(party, "SUPPLIER"), Some(&token), body)
                .await
        })
    });
    let deadline = tokio::time::Instant::now() + common::gate::PATIENCE;
    while waiting_on_parties(&app).await < 2 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "both updates should wait on the party's row"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    holder.rollback().await.expect("release the party's row");
    for update in updates {
        let answered = tokio::time::timeout(common::gate::PATIENCE, update)
            .await
            .expect("an update never answered")
            .expect("an update panicked");
        assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    }

    let rows: Vec<_> = role_audit(&app, party)
        .await
        .into_iter()
        .filter(|row| row.0 == "ROLE_UPDATED")
        .collect();
    assert_eq!(rows.len(), 2, "each update writes one row: {rows:?}");
    let earlier = rows
        .iter()
        .position(|row| row.1 == json!({ "comments": null }))
        .expect("one update's before is the original role");
    let later = &rows[1 - earlier];
    assert_eq!(
        later.1, rows[earlier].2,
        "the later before is the earlier after"
    );
    let stored = stored_role(&app, &token, party, "SUPPLIER").await;
    assert_eq!(later.2, json!({ "comments": stored["comments"] }));
}
