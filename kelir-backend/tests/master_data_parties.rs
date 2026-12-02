//! Party master data through the API (FR-MDM-001, FR-MDM-003; issue #80).
//!
//! The aggregate is the contract, so these tests drive it as a client would:
//! a party is created with its identifications, classifications, contact
//! mechanisms and relationships in one payload, and every one of them has to
//! come back off `GET`. A create path that silently dropped a collection would
//! pass a test that only checked the status code.
//!
//! # What the scoping tests here reach (#106)
//!
//! Stated because two of them used to reach almost nothing. Both filters of
//! every query the aggregate reads through were mutated, and each mutation
//! turned a named test red: `find_party`, `list_parties`, `find_person`,
//! `find_party_group`, `list_identifications`, `list_classifications`,
//! `list_contact_mechs` and `list_relationships` on `tenant_id` and on
//! `deleted_at`; `list_statuses` on `tenant_id` alone, because
//! `mdm_party_statuses` is append-only and has no `deleted_at` to filter.
//! `count_parties` was probed on both filters too. It was the *only* thing the
//! two list tests reached before this, which is what #106 is about.
//!
//! Not reached, and left so knowingly: the write-path queries — `insert_*`,
//! `update_*`, `replace_*`, `soft_delete_party` — and `find_party_id_by_code`.
//! The relationship half of `a_party_in_another_tenant_is_not_visible` asserts
//! that a foreign party code does not resolve, but that assertion was not
//! mutation-probed here. Isolating any of them from the `find_party` gate that
//! refuses ahead of them needs a party whose own tenant stamp disagrees with
//! the caller's, which is a different fixture from the ones below.

mod common;

use axum::http::StatusCode;
use common::audit_chain::{chain_breaks, stored_rows};
use common::{fixtures, TestApp};
use serde_json::{json, Value};
use uuid::Uuid;

const PARTIES: &str = "/api/v1/master-data/parties";

/// A person party with one of everything the aggregate carries, so a dropped
/// collection shows up as a missing element rather than as nothing at all.
fn full_person(party_code: &str) -> Value {
    json!({
        "partyId": party_code,
        "partyTypeId": "PERSON",
        "description": "Procurement contact",
        "externalId": "SAP-000123",
        "person": {
            "firstName": "Jane",
            "middleName": "Quill",
            "lastName": "Doe",
            "personalTitle": "Ms",
            "gender": "F",
            "birthDate": "1988-04-17",
        },
        "identifications": [{
            "partyIdentificationTypeId": "PASSPORT_NUMBER",
            "idValue": "X1234567",
            "issuedBy": "Direktorat Jenderal Imigrasi",
            "issueDate": "2021-01-05",
            "expireDate": "2031-01-04",
        }],
        "classifications": [{
            "partyClassTypeId": "CONTACT_TIER",
            "partyClassificationId": "TIER_1",
            "fromDate": "2026-01-01T00:00:00Z",
        }],
        "contactMechanisms": [
            {
                "contactMechTypeId": "EMAIL_ADDRESS",
                "purposeTypeId": "PRIMARY_OFFICE",
                "fromDate": "2026-01-01T00:00:00Z",
                "isPrimary": true,
                "detail": { "emailAddress": "jane@acme.example" },
            },
            {
                "contactMechTypeId": "POSTAL_ADDRESS",
                "fromDate": "2026-01-01T00:00:00Z",
                "detail": {
                    "postalAddress": {
                        "address1": "1 Jalan Merdeka",
                        "city": "Jakarta",
                        "postalCode": "10110",
                        "countryGeoId": "IDN",
                    }
                },
            },
        ],
        "additionalAttributes": { "preferredLanguage": "id" },
    })
}

fn party_group(party_code: &str, name: &str) -> Value {
    json!({
        "partyId": party_code,
        "partyTypeId": "PARTY_GROUP",
        "partyGroup": { "groupName": name, "annualRevenue": "1234567.89", "numEmployees": 42 },
    })
}

/// The `partyId` of every row a list response actually returned.
///
/// The rows, not `meta.total` — they come from different statements, and a test
/// that only reads the total is reporting on `count_parties` while claiming to
/// cover `list_parties` (#106 F6).
fn party_codes(body: &Value) -> Vec<String> {
    body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("data is not a list: {body}"))
        .iter()
        .map(|row| {
            row["partyId"]
                .as_str()
                .unwrap_or_else(|| panic!("a list row carries no partyId: {body}"))
                .to_owned()
        })
        .collect()
}

async fn create(app: &TestApp, token: &str, body: Value) -> (StatusCode, Value) {
    let response = app.post(PARTIES, Some(token), body).await;

    (response.status, response.body)
}

/// Creates a party and returns its surrogate id, failing the test rather than
/// the next assertion if the create itself was refused.
async fn create_ok(app: &TestApp, token: &str, body: Value) -> Uuid {
    let (status, body) = create(app, token, body).await;

    assert_eq!(status, StatusCode::CREATED, "create refused: {body}");

    body["data"]["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .unwrap_or_else(|| panic!("the created party carries no id: {body}"))
}

// ---------------------------------------------------------------------------
// Create and read
// ---------------------------------------------------------------------------

/// **[#797]: blank is `is_blank_text`.** A party code or group name of U+200B
/// alone shows nothing and is `REQUIRED` at its path; a group name with a
/// visible character keeps an invisible edge, as `str::trim` leaves it, and
/// reads back so.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_party_code_or_name_that_shows_nothing_is_required() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    app.post(PARTIES, Some(&token), party_group("\u{200B}", "Acme"))
        .await
        .assert_refused_at("partyId", "REQUIRED");
    app.post(
        PARTIES,
        Some(&token),
        party_group("ORG-ZW", "\u{200B}\u{FEFF}"),
    )
    .await
    .assert_refused_at("partyGroup.groupName", "REQUIRED");

    let id = create_ok(&app, &token, party_group("ORG-ZW", " Acme\u{200B} ")).await;
    let read = app.get(&format!("{PARTIES}/{id}"), Some(&token)).await;
    assert_eq!(read.data()["partyGroup"]["groupName"], "Acme\u{200B}");
}

/// **[#797] through the route: a child's required code.** An identification
/// type or value, a classification type, or a relationship type (on either
/// side) of U+200B alone is `REQUIRED` at its own path, through
/// `require_code`; before, the party was stored with it (201). Nothing is
/// stored.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_child_code_that_shows_nothing_is_required_at_its_own_path() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    create_ok(&app, &token, party_group("PARTY-ACME", "Acme Supplies")).await;
    let blank = json!("\u{200B}");

    let mut identification_type = full_person("PARTY-ZW");
    identification_type["identifications"][0]["partyIdentificationTypeId"] = blank.clone();
    let mut identification_value = full_person("PARTY-ZW");
    identification_value["identifications"][0]["idValue"] = blank.clone();
    let mut class_type = full_person("PARTY-ZW");
    class_type["classifications"][0]["partyClassTypeId"] = blank.clone();
    let mut from_type = full_person("PARTY-ZW");
    from_type["relationshipsFrom"] = json!([{
        "partyIdFrom": "PARTY-ZW",
        "partyIdTo": "PARTY-ACME",
        "partyRelationshipTypeId": blank,
        "fromDate": "2026-01-01T00:00:00Z",
    }]);
    let mut to_type = full_person("PARTY-ZW");
    to_type["relationshipsTo"] = json!([{
        "partyIdFrom": "PARTY-ACME",
        "partyIdTo": "PARTY-ZW",
        "partyRelationshipTypeId": blank,
        "fromDate": "2026-01-01T00:00:00Z",
    }]);

    for (body, path) in [
        (
            identification_type,
            "identifications[0].partyIdentificationTypeId",
        ),
        (identification_value, "identifications[0].idValue"),
        (class_type, "classifications[0].partyClassTypeId"),
        (from_type, "relationshipsFrom[0].partyRelationshipTypeId"),
        (to_type, "relationshipsTo[0].partyRelationshipTypeId"),
    ] {
        app.post(PARTIES, Some(&token), body)
            .await
            .assert_refused_at(path, "REQUIRED");
    }

    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mdm_parties WHERE party_code = 'PARTY-ZW'")
            .fetch_one(&app.pool)
            .await
            .expect("a count");
    assert_eq!(stored, 0, "a party with a blank child code was stored");
}

/// **[#797]: a contact mechanism whose detail shows nothing is refused.** An
/// email address of U+200B alone, or a telecom number of U+FEFF alone, has no
/// display value, as a whitespace-only one has none, so the mechanism is
/// `REQUIRED` at `detail` and the party is not stored.
///
/// Seen red against e695d3b: both answered 201.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn a_contact_detail_that_shows_nothing_is_required() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (mech_type, detail) in [
        ("EMAIL_ADDRESS", json!({ "emailAddress": "\u{200B}" })),
        (
            "PHONE_NUMBER",
            json!({ "telecomNumber": { "contactNumber": "\u{FEFF}" } }),
        ),
        ("EMAIL_ADDRESS", json!({ "emailAddress": "  \t" })),
    ] {
        let mut body = party_group("ORG-ZW", "Acme");
        body["contactMechanisms"] = json!([{
            "contactMechTypeId": mech_type,
            "fromDate": "2026-01-01T00:00:00Z",
            "detail": detail,
        }]);

        app.post(PARTIES, Some(&token), body)
            .await
            .assert_refused_at("contactMechanisms[0].detail", "REQUIRED");
    }

    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mdm_parties WHERE party_code = 'ORG-ZW'")
            .fetch_one(&app.pool)
            .await
            .expect("a count");
    assert_eq!(stored, 0, "a party with a blank contact detail was stored");
}

/// **[#797]: an optional party text that shows nothing is stored as absent.**
/// An `externalId`, a person's `middleName` and a contact mechanism's
/// `purposeTypeId` of U+200B or U+FEFF alone read back as null, as a
/// whitespace-only one does.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn an_optional_party_text_that_shows_nothing_is_stored_as_absent() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (code, blank) in [
        ("PARTY-ZW", "\u{200B}"),
        ("PARTY-BOM", "\u{FEFF} "),
        ("PARTY-WS", "   "),
    ] {
        let mut body = full_person(code);
        body["externalId"] = json!(blank);
        body["person"]["middleName"] = json!(blank);
        body["contactMechanisms"][0]["purposeTypeId"] = json!(blank);
        let id = create_ok(&app, &token, body).await;

        let read = app.get(&format!("{PARTIES}/{id}"), Some(&token)).await;
        let party = read.data();
        assert_eq!(party["externalId"], Value::Null, "{blank:?}: {party}");
        assert_eq!(party["person"]["middleName"], Value::Null, "{blank:?}");

        let purposes: Vec<Option<String>> = sqlx::query_scalar(
            "SELECT m.purpose_type FROM mdm_party_contact_mechs m \
             JOIN mdm_parties p ON p.id = m.party_id WHERE p.party_code = $1",
        )
        .bind(code)
        .fetch_all(&app.pool)
        .await
        .expect("the purposes");
        // The second mechanism of `full_person` sends no purpose at all.
        assert_eq!(purposes, [None, None], "{blank:?}");
    }
}

/// **[#797]: an optional relationship role type or revenue that shows nothing
/// is absent.** A relationship's `roleTypeIdFrom` and `roleTypeIdTo` that
/// show nothing name no role type: `resolve_role_type` does not look them up
/// (which would refuse `NOT_FOUND`) and stores NULL, as whitespace-only ones
/// do. A party group's `annualRevenue` that shows nothing is not checked as a
/// decimal and is stored NULL. Exercised with the rarer invisible code points
/// too (U+00AD, U+180E, U+202E, U+2066), mixed with whitespace.
///
/// [#797]: https://github.com/sujanto-gaws/kelir/issues/797
#[tokio::test]
async fn an_optional_role_type_or_revenue_that_shows_nothing_is_stored_as_absent() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, blank) in [
        "\u{200B}",
        "\u{00AD} \u{2066}\t\u{180E}\u{202E}\u{FEFF}",
        "   ",
    ]
    .into_iter()
    .enumerate()
    {
        let employer_code = format!("ORG-RT-{index}");
        let mut employer = party_group(&employer_code, "Acme");
        employer["partyGroup"]["annualRevenue"] = json!(blank);
        let employer = create_ok(&app, &token, employer).await;

        let revenue: Option<String> = sqlx::query_scalar(
            "SELECT annual_revenue::text FROM mdm_party_groups WHERE party_id = $1",
        )
        .bind(employer)
        .fetch_one(&app.pool)
        .await
        .expect("the group");
        assert_eq!(revenue, None, "{blank:?}");

        let code = format!("PARTY-RT-{index}");
        let mut person = full_person(&code);
        person["relationshipsFrom"] = json!([{
            "partyIdFrom": code,
            "partyIdTo": employer_code,
            "partyRelationshipTypeId": "EMPLOYMENT",
            "roleTypeIdFrom": blank,
            "roleTypeIdTo": blank,
            "fromDate": "2026-01-01T00:00:00Z",
        }]);
        create_ok(&app, &token, person).await;

        let roles: (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
            "SELECT r.from_role_type_id, r.to_role_type_id FROM mdm_party_relationships r \
             JOIN mdm_parties p ON p.id = r.from_party_id WHERE p.party_code = $1",
        )
        .bind(&code)
        .fetch_one(&app.pool)
        .await
        .expect("the relationship");
        assert_eq!(roles, (None, None), "{blank:?}");
    }
}

/// The party's `description` and the four `comments` the aggregate carries
/// (person, party group, relationship, classification), as `GET` reads them.
async fn party_texts(
    app: &TestApp,
    token: &str,
    person: Uuid,
    group: Uuid,
) -> [(&'static str, Value); 5] {
    let person = app.get(&format!("{PARTIES}/{person}"), Some(token)).await;
    let group = app.get(&format!("{PARTIES}/{group}"), Some(token)).await;
    let (person, group) = (person.data(), group.data());

    [
        ("description", person["description"].clone()),
        ("person.comments", person["person"]["comments"].clone()),
        (
            "partyGroup.comments",
            group["partyGroup"]["comments"].clone(),
        ),
        (
            "relationshipsFrom[0].comments",
            person["relationshipsFrom"][0]["comments"].clone(),
        ),
        (
            "classifications[0].comments",
            person["classifications"][0]["comments"].clone(),
        ),
    ]
}

/// A person with a `description`, and a person, relationship and
/// classification comment, each `text`, related to the group `group_code`.
fn person_with_texts(code: &str, group_code: &str, text: &str) -> Value {
    let mut person = full_person(code);
    person["description"] = json!(text);
    person["person"]["comments"] = json!(text);
    person["classifications"][0]["comments"] = json!(text);
    person["relationshipsFrom"] = json!([{
        "partyIdFrom": code,
        "partyIdTo": group_code,
        "partyRelationshipTypeId": "EMPLOYMENT",
        "fromDate": "2026-01-01T00:00:00Z",
        "comments": text,
    }]);
    person
}

/// **[#971], [#925]: a blank optional party text is stored as null.** A
/// `description` or a person, party group, relationship or classification
/// `comments` that is empty, spaces or U+200B alone reads back null; a visible
/// one reads back trimmed, its invisible edge kept.
///
/// [#971]: https://github.com/sujanto-gaws/kelir/issues/971
/// [#925]: https://github.com/sujanto-gaws/kelir/issues/925
#[tokio::test]
async fn a_blank_optional_party_text_is_stored_as_null() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, (sent, stored)) in fixtures::OPTIONAL_TEXTS.into_iter().enumerate() {
        let group_code = format!("ORG-TEXT-{index}");
        let mut group = party_group(&group_code, "Acme");
        group["partyGroup"]["comments"] = json!(sent);
        let group = create_ok(&app, &token, group).await;
        let code = format!("PARTY-TEXT-{index}");
        let person = create_ok(&app, &token, person_with_texts(&code, &group_code, sent)).await;

        for (field, text) in party_texts(&app, &token, person, group).await {
            assert_eq!(text.as_str(), stored, "{field} sent as {sent:?}: {text}");
        }
    }
}

/// **[#971]: a blank on an edit leaves the stored text.** The update merges,
/// so a blank `description`, person or party group `comments` is no value
/// and the one stored stays. Relationships and classifications have no edit:
/// an update replaces them, as a create does.
///
/// [#971]: https://github.com/sujanto-gaws/kelir/issues/971
#[tokio::test]
async fn a_blank_optional_party_text_on_an_edit_leaves_the_stored_one() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut group = party_group("ORG-KEPT", "Acme");
    group["partyGroup"]["comments"] = json!("kept");
    let group = create_ok(&app, &token, group).await;
    let person = create_ok(
        &app,
        &token,
        person_with_texts("PARTY-KEPT", "ORG-KEPT", "kept"),
    )
    .await;

    for blank in fixtures::BLANK_TEXTS {
        let edits = [
            (
                person,
                json!({ "description": blank, "person": { "comments": blank } }),
            ),
            (
                group,
                json!({ "description": blank, "partyGroup": { "comments": blank } }),
            ),
        ];
        for (id, edit) in edits {
            let edited = app
                .put(&format!("{PARTIES}/{id}"), Some(&token), edit)
                .await;
            assert_eq!(edited.status, StatusCode::OK, "{blank:?}: {}", edited.body);
        }

        for (field, text) in party_texts(&app, &token, person, group).await {
            assert_eq!(text, "kept", "{field} edited with {blank:?}");
        }
    }
}

/// **[#971]: a blank stored before the change is not repaired.** A party
/// `description` and a person and party group `comments` written blank
/// straight into their columns read back as written, before and after an
/// edit that does not send them.
///
/// [#971]: https://github.com/sujanto-gaws/kelir/issues/971
#[tokio::test]
async fn a_blank_stored_before_971_reads_back_unchanged() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;
    let group = create_ok(&app, &token, party_group("ORG-OLD", "Acme")).await;
    let person = create_ok(&app, &token, full_person("PARTY-OLD")).await;

    for statement in [
        "UPDATE mdm_parties SET description = '   ' WHERE id = $1",
        "UPDATE mdm_persons SET comments = E'\\u200B' WHERE party_id = $1",
    ] {
        sqlx::query(statement)
            .bind(person)
            .execute(&app.pool)
            .await
            .expect(statement);
    }
    sqlx::query("UPDATE mdm_party_groups SET comments = '' WHERE party_id = $1")
        .bind(group)
        .execute(&app.pool)
        .await
        .expect("the group's blank");

    for pass in ["before an edit", "after an edit"] {
        let read = app.get(&format!("{PARTIES}/{person}"), Some(&token)).await;
        assert_eq!(read.status, StatusCode::OK, "{pass}: {}", read.body);
        assert_eq!(read.data()["description"], "   ", "{pass}");
        assert_eq!(read.data()["person"]["comments"], "\u{200B}", "{pass}");
        let read = app.get(&format!("{PARTIES}/{group}"), Some(&token)).await;
        assert_eq!(read.status, StatusCode::OK, "{pass}: {}", read.body);
        assert_eq!(read.data()["partyGroup"]["comments"], "", "{pass}");

        for id in [person, group] {
            let edit = json!({ "externalId": "SAP-EDITED" });
            let edited = app
                .put(&format!("{PARTIES}/{id}"), Some(&token), edit)
                .await;
            assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
        }
    }
}

/// **[#971], [#925]: a blank `statusComments` reaches both rows as null.** A
/// status change whose comment is empty, spaces or U+200B alone writes a null
/// to the history row and to the audit row's `reason`; a visible one writes
/// it trimmed to both. The audit chain still verifies.
///
/// [#971]: https://github.com/sujanto-gaws/kelir/issues/971
/// [#925]: https://github.com/sujanto-gaws/kelir/issues/925
#[tokio::test]
async fn a_blank_status_comment_reaches_the_history_and_the_audit_as_null() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    for (index, (sent, stored)) in fixtures::OPTIONAL_TEXTS.into_iter().enumerate() {
        let id = create_ok(
            &app,
            &token,
            party_group(&format!("ORG-STATUS-{index}"), "Acme"),
        )
        .await;
        let change = json!({ "statusId": "PARTY_DISABLED", "statusComments": sent });
        let changed = app
            .put(&format!("{PARTIES}/{id}"), Some(&token), change)
            .await;
        assert_eq!(changed.status, StatusCode::OK, "{sent:?}: {}", changed.body);

        let history: Option<String> = sqlx::query_scalar(
            "SELECT comments FROM mdm_party_statuses WHERE party_id = $1 AND status = 'PARTY_DISABLED'",
        )
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the history row");
        let reason: Option<String> = sqlx::query_scalar(
            "SELECT reason FROM audit_events WHERE object_id = $1 AND action = 'STATUS_CHANGE'",
        )
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .expect("the audit row");
        assert_eq!(history.as_deref(), stored, "the history, sent {sent:?}");
        assert_eq!(reason.as_deref(), stored, "the audit, sent {sent:?}");
    }

    let breaks = chain_breaks(&stored_rows(&app).await);
    assert!(breaks.is_empty(), "the chain broke:\n{}", breaks.join("\n"));
}

#[tokio::test]
async fn creates_a_person_party_and_reads_the_whole_aggregate_back() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;

    let response = app.get(&format!("{PARTIES}/{id}"), Some(&token)).await;
    assert_eq!(response.status, StatusCode::OK, "body {}", response.body);

    let party = response.data();

    assert_eq!(party["partyId"], "PARTY-0001");
    assert_eq!(party["partyTypeId"], "PERSON");
    assert_eq!(party["statusId"], "PARTY_ENABLED");
    assert_eq!(party["externalId"], "SAP-000123");
    assert_eq!(party["person"]["firstName"], "Jane");
    assert_eq!(party["person"]["lastName"], "Doe");
    assert_eq!(party["person"]["gender"], "F");
    assert_eq!(party["person"]["birthDate"], "1988-04-17");
    // The aggregate repeats the party's code inside `person`; a client
    // round-tripping the document needs it to be the party's own.
    assert_eq!(party["person"]["partyId"], "PARTY-0001");
    assert!(
        party["partyGroup"].is_null(),
        "a PERSON party must not carry group detail: {party}"
    );

    assert_eq!(party["identifications"][0]["idValue"], "X1234567");
    assert_eq!(
        party["identifications"][0]["partyIdentificationTypeId"],
        "PASSPORT_NUMBER"
    );
    assert_eq!(
        party["classifications"][0]["partyClassificationId"],
        "TIER_1"
    );
    assert_eq!(party["additionalAttributes"]["preferredLanguage"], "id");

    let mechanisms = party["contactMechanisms"]
        .as_array()
        .expect("contactMechanisms is a list");
    assert_eq!(mechanisms.len(), 2, "{party}");
    // Primary first, which is the order the list ordering promises.
    assert_eq!(mechanisms[0]["contactMechTypeId"], "EMAIL_ADDRESS");
    assert_eq!(mechanisms[0]["isPrimary"], true);
    assert_eq!(mechanisms[0]["detail"]["emailAddress"], "jane@acme.example");
    assert_eq!(mechanisms[0]["purposeTypeId"], "PRIMARY_OFFICE");
    assert_eq!(
        mechanisms[1]["detail"]["postalAddress"]["city"], "Jakarta",
        "the postal detail did not survive the round trip: {party}"
    );

    // The creation status is history from the first moment, not from the first
    // change: FR-MDM-003 asks for statuses, and an empty list until someone
    // edits the party would not be one.
    assert_eq!(party["statuses"][0]["statusId"], "PARTY_ENABLED");
    assert_eq!(
        party["statuses"][0]["changedByUserLogin"],
        common::ADMIN_USERNAME
    );
}

#[tokio::test]
async fn the_display_value_is_derived_from_the_detail_rather_than_taken_from_the_client() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;

    let values: Vec<String> = sqlx::query_scalar(
        "SELECT m.display_value
           FROM mdm_party_contact_mechs l
           JOIN mdm_contact_mechs m ON m.id = l.contact_mech_id
          WHERE l.party_id = $1
          ORDER BY m.contact_mech_type",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .expect("query runs");

    assert_eq!(
        values,
        vec![
            "jane@acme.example".to_owned(),
            "1 Jalan Merdeka, Jakarta, 10110, IDN".to_owned(),
        ],
        "display_value is the one-line projection lists read (§4.10)"
    );
}

#[tokio::test]
async fn creates_a_party_group() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, party_group("PARTY-ACME", "Acme Supplies")).await;

    let party = app.get(&format!("{PARTIES}/{id}"), Some(&token)).await.body["data"].clone();

    assert_eq!(party["partyTypeId"], "PARTY_GROUP");
    assert_eq!(party["partyGroup"]["groupName"], "Acme Supplies");
    assert_eq!(party["partyGroup"]["numEmployees"], 42);
    // NUMERIC(18,2) travels as a string: a JSON double cannot hold every value
    // the column can.
    assert_eq!(party["partyGroup"]["annualRevenue"], "1234567.89");
    assert!(party["person"].is_null(), "{party}");
}

#[tokio::test]
async fn the_lifecycle_columns_arrive_at_their_documented_defaults() {
    // Acceptance criterion 5 of #80: `record_status` defaults to DRAFT and the
    // document references stay null until Phase 4. Nothing on the API can move
    // them, so this is asserted where they live.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;

    let (record_status, created_by_document, last_updated_by_document): (
        String,
        Option<Uuid>,
        Option<Uuid>,
    ) = sqlx::query_as(
        "SELECT record_status, created_by_document_id, last_updated_by_document_id
           FROM mdm_parties WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("query runs");

    assert_eq!(record_status, "DRAFT");
    assert_eq!(created_by_document, None);
    assert_eq!(last_updated_by_document, None);
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

#[tokio::test]
async fn refuses_a_person_party_with_no_person_detail() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let (status, body) = create(
        &app,
        &token,
        json!({ "partyId": "PARTY-0001", "partyTypeId": "PERSON" }),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["details"][0]["path"], "person");
}

#[tokio::test]
async fn refuses_a_second_party_with_the_same_party_id() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    create_ok(&app, &token, full_person("PARTY-0001")).await;
    let (status, body) = create(&app, &token, full_person("PARTY-0001")).await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "CONFLICT");
}

#[tokio::test]
async fn a_deleted_party_keeps_its_party_id_and_a_stored_reference_still_means_it() {
    // #107, the four steps it records, driven end to end.
    //
    // `uq_mdm_parties_tenant_id_party_code` was partial on `deleted_at IS NULL`,
    // so deleting a party released its code — while every read path stores a
    // UUID and renders it as whatever code that UUID's row currently carries.
    // The pair re-targeted stored references without touching them: a customer
    // whose `billingPartyId` read `PARTY-BILL` went on reading `PARTY-BILL`
    // after a different legal entity took the freed code.
    //
    // Of the three ways out, `0018_party_code_is_not_released.sql` takes the
    // first: the code is never released, so step 3 cannot happen and step 4 is
    // true rather than merely unchanged.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    // 1. A customer whose billing party is another party, by code.
    let billing = create_ok(&app, &token, full_person("PARTY-BILL")).await;
    let customer = create_ok(&app, &token, full_person("PARTY-CUST")).await;

    let assigned = app
        .put(
            &format!("{PARTIES}/{customer}/roles/CUSTOMER"),
            Some(&token),
            json!({
                "fromDate": "2026-01-01T00:00:00Z",
                "profile": {
                    "customer": { "customerNumber": "CUS-0001", "billingPartyId": "PARTY-BILL" }
                },
            }),
        )
        .await;
    assert_eq!(assigned.status, StatusCode::CREATED, "{}", assigned.body);

    // 2. The billing party is deleted.
    let deleted = app
        .delete(&format!("{PARTIES}/{billing}"), Some(&token))
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    // 3. Another party cannot take the freed code, because it is not freed.
    let (status, body) = create(&app, &token, full_person("PARTY-BILL")).await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a deleted party released its partyId: {body}"
    );
    assert_eq!(body["error"]["code"], "CONFLICT");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("deleted")),
        "the refusal does not say why the code is taken, which is the part a          caller cannot guess: {body}"
    );

    // 4. And the stored reference still names the party it was written against.
    let roles = app
        .get(&format!("{PARTIES}/{customer}/roles"), Some(&token))
        .await;
    assert_eq!(roles.status, StatusCode::OK, "{}", roles.body);
    assert_eq!(
        roles.data()["profiles"]["customer"]["billingPartyId"],
        "PARTY-BILL",
        "the stored reference no longer names the party it was written against: {}",
        roles.body
    );
}

/// `0018_party_code_is_not_released.sql`, verbatim, so this test cannot drift
/// from the file it is about.
const NOT_RELEASED_MIGRATION: &str =
    include_str!("../migrations/0018_party_code_is_not_released.sql");

#[tokio::test]
async fn the_migration_names_the_rows_that_would_block_it() {
    // The guard in `0018` is the half a fresh database never executes, and the
    // half an operator meets at the worst moment. Without it, a deployment that
    // had already exercised #107 gets `could not create unique index` and a
    // duplicate key — accurate and unactionable.
    //
    // Reproducing that state means undoing the migration in this test's own
    // database first: the total index is exactly what makes the offending pair
    // unwritable, which is the point of the migration and the reason this
    // fixture has to start by dropping it.
    let app = TestApp::spawn().await;

    sqlx::query("DROP INDEX uq_mdm_parties_tenant_id_party_code")
        .execute(&app.pool)
        .await
        .expect("the index is there to drop");

    let tenant = sqlx::query_scalar::<_, Uuid>("SELECT id FROM tenants LIMIT 1")
        .fetch_one(&app.pool)
        .await
        .expect("the bootstrap tenant exists");

    for deleted in [false, true] {
        sqlx::query(
            "INSERT INTO mdm_parties (id, tenant_id, party_code, party_type, deleted_at)
             VALUES ($1, $2, 'PARTY-CLASH', 'PARTY_GROUP', CASE WHEN $3 THEN now() END)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant)
        .bind(deleted)
        .execute(&app.pool)
        .await
        .expect("seed the pair the migration refuses to migrate over");
    }

    let error = sqlx::raw_sql(NOT_RELEASED_MIGRATION)
        .execute(&app.pool)
        .await
        .expect_err("the migration should refuse rather than fail on the index");

    let message = error.to_string();
    assert!(
        message.contains("PARTY-CLASH"),
        "the refusal does not name the offending code: {message}"
    );
    assert!(
        message.contains("#107"),
        "the refusal does not say where to read about it: {message}"
    );
}

#[tokio::test]
async fn refuses_a_purpose_type_longer_than_its_column() {
    // #109, reproduced through the router. `mdm_party_contact_mechs.purpose_type`
    // is `VARCHAR(64)` and nothing bounded the field that fills it, so the value
    // reached the INSERT and the caller got
    // `{"code":"INTERNAL_ERROR","message":"An unexpected error occurred"}` —
    // a 500 with nothing to act on, where the contract promises a 422 naming the
    // field. Every other code field on this surface already went through
    // `require_code`; this one was missed.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let (status, body) = create(
        &app,
        &token,
        json!({
            "partyId": "PARTY-0001",
            "partyTypeId": "PERSON",
            "person": { "firstName": "Jane", "lastName": "Doe" },
            "contactMechanisms": [{
                "contactMechTypeId": "EMAIL_ADDRESS",
                "purposeTypeId": "P".repeat(200),
                "fromDate": "2026-01-01T00:00:00Z",
                "detail": { "emailAddress": "jane@acme.example" },
            }],
        }),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "VALIDATION_ERROR");
    assert_eq!(
        body["error"]["details"][0]["path"],
        "contactMechanisms[0].purposeTypeId"
    );
    assert_eq!(body["error"]["details"][0]["code"], "TOO_LONG");
}

#[tokio::test]
async fn refuses_an_external_id_longer_than_its_column() {
    // Found by the sweep #109 asked for, not by the report. `external_id` is
    // `VARCHAR(255)` and had the same hole; it is on the party root rather than
    // on a child, so it is the shorter path to the same 500.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let (status, body) = create(
        &app,
        &token,
        json!({
            "partyId": "PARTY-0001",
            "partyTypeId": "PERSON",
            "externalId": "E".repeat(300),
            "person": { "firstName": "Jane", "lastName": "Doe" },
        }),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["details"][0]["path"], "externalId");
}

#[tokio::test]
async fn refuses_a_field_the_contract_does_not_have() {
    // #62: a misspelled field must be named, not discarded. `partyID` for
    // `partyId` would otherwise create a party with an empty code.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let (status, body) = create(
        &app,
        &token,
        json!({
            "partyId": "PARTY-0001",
            "partyTypeId": "PERSON",
            "person": { "firstName": "Jane", "lastName": "Doe" },
            "partyRoles": [],
        }),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(
        body.to_string().contains("partyRoles"),
        "the response does not name the field that was rejected: {body}"
    );
}

// ---------------------------------------------------------------------------
// Relationships
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_relationship_is_readable_from_both_of_its_ends() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let employer = create_ok(&app, &token, party_group("PARTY-ACME", "Acme Supplies")).await;

    let mut employee = full_person("PARTY-0001");
    employee["relationshipsFrom"] = json!([{
        "partyIdFrom": "PARTY-0001",
        "partyIdTo": "PARTY-ACME",
        "partyRelationshipTypeId": "EMPLOYMENT",
        "roleTypeIdFrom": "EMPLOYEE",
        "fromDate": "2026-01-01T00:00:00Z",
    }]);
    let employee = create_ok(&app, &token, employee).await;

    let from_side = app
        .get(&format!("{PARTIES}/{employee}"), Some(&token))
        .await
        .body["data"]["relationshipsFrom"]
        .clone();
    assert_eq!(from_side[0]["partyIdTo"], "PARTY-ACME");
    assert_eq!(from_side[0]["partyRelationshipTypeId"], "EMPLOYMENT");
    assert_eq!(
        from_side[0]["roleTypeIdFrom"], "EMPLOYEE",
        "the role type came back as something other than the code that was sent: {from_side}"
    );

    // The same row, projected from the other party. One table, two directions
    // (§4.8) — so the employer sees the relationship without anyone writing it
    // twice.
    let to_side = app
        .get(&format!("{PARTIES}/{employer}"), Some(&token))
        .await
        .body["data"]["relationshipsTo"]
        .clone();
    assert_eq!(to_side[0]["partyIdFrom"], "PARTY-0001");
    assert_eq!(
        from_side[0]["partyRelationshipId"], to_side[0]["partyRelationshipId"],
        "both ends must be the same row, not two"
    );
}

#[tokio::test]
async fn a_relationship_to_a_party_that_does_not_exist_is_refused_by_name() {
    // A foreign-key violation would be a 500 saying nothing a client can act
    // on. The counterparty is resolved before anything is written.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let mut party = full_person("PARTY-0001");
    party["relationshipsFrom"] = json!([{
        "partyIdFrom": "PARTY-0001",
        "partyIdTo": "PARTY-NOBODY",
        "partyRelationshipTypeId": "EMPLOYMENT",
        "fromDate": "2026-01-01T00:00:00Z",
    }]);

    let (status, body) = create(&app, &token, party).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["error"]["details"][0]["path"],
        "relationshipsFrom[0].partyIdTo"
    );

    // And nothing was stored: the party the payload described must not exist.
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM mdm_parties WHERE party_code = $1")
        .bind("PARTY-0001")
        .fetch_one(&app.pool)
        .await
        .expect("query runs");
    assert_eq!(count, 0, "a refused create left a party behind");
}

// ---------------------------------------------------------------------------
// Update
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_update_replaces_the_collections_it_sends_and_leaves_the_rest() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;

    let response = app
        .put(
            &format!("{PARTIES}/{id}"),
            Some(&token),
            json!({
                "person": { "lastName": "Roe" },
                "identifications": [{
                    "partyIdentificationTypeId": "TAX_ID",
                    "idValue": "99.888.777.6-000",
                }],
            }),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "body {}", response.body);
    let party = response.data();

    // Sent: replaced wholesale.
    assert_eq!(party["identifications"].as_array().map(Vec::len), Some(1));
    assert_eq!(party["identifications"][0]["idValue"], "99.888.777.6-000");

    // Sent, but only one field of it: the rest of the person is untouched.
    assert_eq!(party["person"]["lastName"], "Roe");
    assert_eq!(party["person"]["firstName"], "Jane");

    // Not sent: left alone, rather than emptied.
    assert_eq!(
        party["contactMechanisms"].as_array().map(Vec::len),
        Some(2),
        "an update that did not mention contact mechanisms deleted them: {party}"
    );
    assert_eq!(party["classifications"].as_array().map(Vec::len), Some(1));
    assert_eq!(party["description"], "Procurement contact");
}

#[tokio::test]
async fn replacing_contact_mechanisms_does_not_leave_orphan_rows_behind() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;

    app.put(
        &format!("{PARTIES}/{id}"),
        Some(&token),
        json!({
            "contactMechanisms": [{
                "contactMechTypeId": "MOBILE_NUMBER",
                "fromDate": "2026-02-01T00:00:00Z",
                "detail": { "telecomNumber": { "countryCode": "+62", "contactNumber": "811 2233" } },
            }],
        }),
    )
    .await;

    let mechanisms: i64 = sqlx::query_scalar("SELECT count(*) FROM mdm_contact_mechs")
        .fetch_one(&app.pool)
        .await
        .expect("query runs");

    assert_eq!(
        mechanisms, 1,
        "the two replaced mechanisms are still in the table with nothing linking to them"
    );
}

#[tokio::test]
async fn a_status_change_appends_to_the_history() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;

    let party = app
        .put(
            &format!("{PARTIES}/{id}"),
            Some(&token),
            json!({ "statusId": "PARTY_DISABLED", "statusComments": "left the company" }),
        )
        .await
        .data()
        .clone();

    assert_eq!(party["statusId"], "PARTY_DISABLED");

    let history = party["statuses"].as_array().expect("statuses is a list");
    assert_eq!(history.len(), 2, "{party}");
    assert_eq!(history[0]["statusId"], "PARTY_ENABLED");
    assert_eq!(history[1]["statusId"], "PARTY_DISABLED");
    assert_eq!(history[1]["comments"], "left the company");

    // Setting the same status again is not a change and must not add a row —
    // otherwise a client that PUTs the whole document repeatedly grows the
    // history without anything having happened.
    let again = app
        .put(
            &format!("{PARTIES}/{id}"),
            Some(&token),
            json!({ "statusId": "PARTY_DISABLED" }),
        )
        .await;
    assert_eq!(
        again.data()["statuses"].as_array().map(Vec::len),
        Some(2),
        "re-sending the current status appended to the history"
    );
}

#[tokio::test]
async fn updating_a_party_that_does_not_exist_is_a_404() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let response = app
        .put(
            &format!("{PARTIES}/{}", Uuid::now_v7()),
            Some(&token),
            json!({ "description": "nothing" }),
        )
        .await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------------------
// List and delete
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_list_projects_the_name_each_kind_of_party_is_known_by() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    create_ok(&app, &token, full_person("PARTY-0001")).await;
    create_ok(&app, &token, party_group("PARTY-ACME", "Acme Supplies")).await;

    let response = app.get(PARTIES, Some(&token)).await;
    assert_eq!(response.status, StatusCode::OK, "body {}", response.body);

    let rows = response.body["data"].as_array().expect("data is a list");
    assert_eq!(rows.len(), 2);
    assert_eq!(response.body["meta"]["total"], 2);

    // Ordered by partyId, so PARTY-0001 comes first.
    assert_eq!(rows[0]["name"], "Jane Quill Doe");
    assert_eq!(rows[1]["name"], "Acme Supplies");
}

#[tokio::test]
async fn a_deleted_party_leaves_the_list_and_the_detail_route() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;
    // A survivor, so "the deleted party is gone" is distinguishable from "the
    // list returns nothing at all" (#106 F6).
    create_ok(&app, &token, party_group("PARTY-ACME", "Acme Supplies")).await;

    let deleted = app.delete(&format!("{PARTIES}/{id}"), Some(&token)).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let fetched = app.get(&format!("{PARTIES}/{id}"), Some(&token)).await;
    assert_eq!(fetched.status, StatusCode::NOT_FOUND);

    // Both the rows and the count, because they are separate statements:
    // `meta.total` comes from `count_parties` and the rows from `list_parties`,
    // and asserting only the total left the list query with no soft-delete
    // coverage at all (#106 F6).
    let listed = app.get(PARTIES, Some(&token)).await;
    assert_eq!(
        party_codes(&listed.body),
        vec!["PARTY-ACME".to_owned()],
        "the deleted party is still listed: {}",
        listed.body
    );
    assert_eq!(listed.body["meta"]["total"], 1, "{}", listed.body);

    // Soft delete, not a hard one: the row is still there for a restore and for
    // the audit trail to point at (§1.2).
    let (deleted_at, status): (Option<chrono::DateTime<chrono::Utc>>, String) =
        sqlx::query_as("SELECT deleted_at, status FROM mdm_parties WHERE id = $1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .expect("the row was hard-deleted");

    assert!(deleted_at.is_some());
    assert_eq!(status, "PARTY_DISABLED");
}

#[tokio::test]
async fn deleting_a_party_twice_is_a_404_the_second_time() {
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;

    assert_eq!(
        app.delete(&format!("{PARTIES}/{id}"), Some(&token))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.delete(&format!("{PARTIES}/{id}"), Some(&token))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

// ---------------------------------------------------------------------------
// Tenancy and audit
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_party_in_another_tenant_is_not_visible() {
    // Master data is the first module where a second tenant has rows of its
    // own (decision D-7), so the scoping every query carries is checked with
    // the other tenant's data actually present rather than assumed absent.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;
    let foreign_party = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mdm_parties (id, tenant_id, party_code, party_type)
         VALUES ($1, $2, 'PARTY-FOREIGN', 'PARTY_GROUP')",
    )
    .bind(foreign_party)
    .bind(other_tenant)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's party");

    // Rows as well as the count: `list_parties` is the read every user hits,
    // and `meta.total` alone could not tell whether it was scoped (#106 F6).
    let listed = app.get(PARTIES, Some(&token)).await;
    assert!(
        party_codes(&listed.body).is_empty(),
        "the other tenant's party is in the list: {}",
        listed.body
    );
    assert_eq!(listed.body["meta"]["total"], 0, "{}", listed.body);

    let fetched = app
        .get(&format!("{PARTIES}/{foreign_party}"), Some(&token))
        .await;
    assert_eq!(fetched.status, StatusCode::NOT_FOUND);

    // And its code must not resolve as a relationship counterparty either,
    // which is the one place a party is addressed by code rather than by id.
    let mut party = full_person("PARTY-0001");
    party["relationshipsFrom"] = json!([{
        "partyIdFrom": "PARTY-0001",
        "partyIdTo": "PARTY-FOREIGN",
        "partyRelationshipTypeId": "ORGANIZATION_ROLLUP",
        "fromDate": "2026-01-01T00:00:00Z",
    }]);

    let (status, body) = create(&app, &token, party).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "another tenant's party resolved as a counterparty: {body}"
    );
}

#[tokio::test]
async fn another_tenants_party_cannot_be_deleted() {
    // #121. `delete_party` does not go through `find_party` — it calls
    // `soft_delete_party` and turns `rows_affected == 0` into the 404. That
    // makes the tenant predicate inside the UPDATE the only thing standing
    // between a caller and another tenant's row, and the test above cannot
    // reach it: it covers the reads and the relationship counterparty, and
    // there is no cross-tenant write anywhere in the suite.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;
    let foreign_party = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mdm_parties (id, tenant_id, party_code, party_type)
         VALUES ($1, $2, 'PARTY-FOREIGN', 'PARTY_GROUP')",
    )
    .bind(foreign_party)
    .bind(other_tenant)
    .execute(&app.pool)
    .await
    .expect("insert the other tenant's party");

    let deleted = app
        .delete(&format!("{PARTIES}/{foreign_party}"), Some(&token))
        .await;
    assert_eq!(
        deleted.status,
        StatusCode::NOT_FOUND,
        "another tenant's party answered the delete: {}",
        deleted.body
    );

    // The status, not only the answer: a 404 produced *after* the row was
    // closed would still be a 404.
    let still_live: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mdm_parties WHERE id = $1 AND deleted_at IS NULL")
            .bind(foreign_party)
            .fetch_one(&app.pool)
            .await
            .expect("query runs");
    assert_eq!(still_live, 1, "another tenant's party row was closed");
}

/// The child tables the aggregate reads back, and the column each is keyed on.
///
/// `mdm_party_statuses` is here for the tenant sweep only: it is append-only
/// (§4.7) and has no `deleted_at` column, so `list_statuses` has no soft-delete
/// filter to probe. `mdm_contact_mechs` is absent because it is reached through
/// its link row rather than by `party_id`; `list_contact_mechs` joins it on
/// `m.deleted_at IS NULL`, and the link row covers the same reach.
const CHILD_TABLES: [(&str, &str); 7] = [
    ("mdm_persons", "party_id"),
    ("mdm_party_groups", "party_id"),
    ("mdm_party_identifications", "party_id"),
    ("mdm_party_statuses", "party_id"),
    ("mdm_party_classifications", "party_id"),
    ("mdm_party_contact_mechs", "party_id"),
    ("mdm_party_relationships", "from_party_id"),
];

/// The subject of the two child-row probes: a person and a group which between
/// them carry a row in every table [`CHILD_TABLES`] names, related to each
/// other so the relationship is read from both directions.
async fn a_person_and_a_group_with_one_of_every_child(app: &TestApp, token: &str) -> [Uuid; 2] {
    let group = create_ok(app, token, party_group("PARTY-ACME", "Acme Supplies")).await;

    let mut person = full_person("PARTY-0001");
    person["relationshipsFrom"] = json!([{
        "partyIdFrom": "PARTY-0001",
        "partyIdTo": "PARTY-ACME",
        "partyRelationshipTypeId": "ORGANIZATION_ROLLUP",
        "fromDate": "2026-01-01T00:00:00Z",
    }]);

    [create_ok(app, token, person).await, group]
}

/// Restamps every child row of `parties` with `tenant`, and fails unless each
/// table had a row to restamp.
///
/// That last part is what stops the assertions downstream from being vacuous: a
/// collection that comes back empty because nothing was ever written proves
/// nothing about the query that would have read it.
async fn move_child_rows_to(app: &TestApp, parties: &[Uuid], tenant: Uuid) {
    for (table, key) in CHILD_TABLES {
        // The table and column names are interpolated because neither can be a
        // bind parameter. They come from the constant above, never from data,
        // and the values are still bound (coding standard §2.5).
        let moved = sqlx::query(&format!(
            "UPDATE {table} SET tenant_id = $1 WHERE {key} = ANY($2)"
        ))
        .bind(tenant)
        .bind(parties)
        .execute(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("restamp {table}: {error}"))
        .rows_affected();

        assert!(moved > 0, "{table} had no row to restamp");
    }
}

/// Soft-deletes every child row of `parties`, on the same terms.
///
/// `mdm_party_statuses` is skipped rather than failing the `rewritten > 0`
/// check: the table is append-only and has no `deleted_at` at all.
async fn close_child_rows(app: &TestApp, parties: &[Uuid]) {
    for (table, key) in CHILD_TABLES {
        if table == "mdm_party_statuses" {
            continue;
        }

        let closed = sqlx::query(&format!(
            "UPDATE {table} SET deleted_at = now() WHERE {key} = ANY($1)"
        ))
        .bind(parties)
        .execute(&app.pool)
        .await
        .unwrap_or_else(|error| panic!("soft-delete {table}: {error}"))
        .rows_affected();

        assert!(closed > 0, "{table} had no row to soft-delete");
    }
}

/// Fails unless the aggregate came back with every child collection empty.
///
/// Applied to both parties, and the two carry different subsets — the person
/// has the identifications and contact mechanisms, the group has the group row
/// and the incoming relationship. [`move_child_rows_to`] is what proves the
/// union covers every table.
fn assert_no_children(party: &Value) {
    assert!(
        party["person"].is_null(),
        "the person row was read: {party}"
    );
    assert!(
        party["partyGroup"].is_null(),
        "the group row was read: {party}"
    );

    for collection in [
        "identifications",
        "statuses",
        "classifications",
        "contactMechanisms",
        "relationshipsFrom",
        "relationshipsTo",
    ] {
        assert_eq!(
            party[collection].as_array().map(Vec::len),
            Some(0),
            "{collection} was read: {party}"
        );
    }
}

#[tokio::test]
async fn a_child_row_stamped_with_another_tenant_is_not_read_back() {
    // The party is the caller's own, which is the whole point (#106 F7). A
    // party in *another* tenant is refused at the `find_party` gate and nothing
    // below it ever runs, so a test written that way absorbs every mutation
    // beneath the gate and covers exactly one query no matter how many it
    // appears to. Here the gate lets the request through and the child query's
    // own `tenant_id` filter is the only thing left standing.
    //
    // That filter is defence in depth — parties are themselves tenant-scoped,
    // so a child row whose stamp disagrees with its party's is a row no route
    // can currently write. This is the probe that says whether the filter is
    // load-bearing or decorative, and the answer has to be the first one.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let parties = a_person_and_a_group_with_one_of_every_child(&app, &token).await;
    let other_tenant = fixtures::create_tenant(&app.pool, "TNT-002", "Other").await;

    move_child_rows_to(&app, &parties, other_tenant).await;

    for party in parties {
        let fetched = app.get(&format!("{PARTIES}/{party}"), Some(&token)).await;
        assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.body);
        assert_no_children(fetched.data());
    }
}

#[tokio::test]
async fn a_soft_deleted_child_row_is_not_read_back() {
    // The mirror of the test above, for the other filter every child query
    // carries. `mdm_party_statuses` keeps its rows: the table is append-only
    // and has no `deleted_at`, so `statuses` is the one collection that stays
    // populated here.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let parties = a_person_and_a_group_with_one_of_every_child(&app, &token).await;

    close_child_rows(&app, &parties).await;

    for party in parties {
        let fetched = app.get(&format!("{PARTIES}/{party}"), Some(&token)).await;
        assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.body);

        let data = fetched.data();
        assert!(data["person"].is_null(), "the person row was read: {data}");
        assert!(
            data["partyGroup"].is_null(),
            "the group row was read: {data}"
        );

        for collection in [
            "identifications",
            "classifications",
            "contactMechanisms",
            "relationshipsFrom",
            "relationshipsTo",
        ] {
            assert_eq!(
                data[collection].as_array().map(Vec::len),
                Some(0),
                "{collection} was read: {data}"
            );
        }
    }
}

#[tokio::test]
async fn creating_updating_and_deleting_a_party_are_audited() {
    // Acceptance criterion 4 of #80. The change-record surface of FR-MDM-009 is
    // Sprint 6; the write path is here from the first endpoint.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;
    app.put(
        &format!("{PARTIES}/{id}"),
        Some(&token),
        json!({ "description": "Renamed" }),
    )
    .await;
    app.delete(&format!("{PARTIES}/{id}"), Some(&token)).await;

    let events: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT event_type, action, object_type
           FROM audit_events
          WHERE object_id = $1
          ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .expect("query runs");

    assert_eq!(
        events,
        vec![
            (
                "Party.Created".to_owned(),
                "CREATE".to_owned(),
                "PARTY".to_owned()
            ),
            (
                "Party.Updated".to_owned(),
                "UPDATE".to_owned(),
                "PARTY".to_owned()
            ),
            (
                "Party.Deleted".to_owned(),
                "DELETE".to_owned(),
                "PARTY".to_owned()
            ),
        ]
    );
}

#[tokio::test]
async fn a_status_change_is_audited_as_one() {
    // A status transition is a different fact from a field edit (SRS
    // FR-AUD-002 names status transitions specifically), and the trail has to
    // be able to tell them apart.
    let app = TestApp::spawn().await;
    let token = app.administrator_token().await;

    let id = create_ok(&app, &token, full_person("PARTY-0001")).await;
    app.put(
        &format!("{PARTIES}/{id}"),
        Some(&token),
        json!({ "statusId": "PARTY_DISABLED", "statusComments": "supplier blacklisted" }),
    )
    .await;

    let (action, reason, old_status): (String, Option<String>, Value) = sqlx::query_as(
        "SELECT action, reason, old_value_json -> 'statusId'
           FROM audit_events
          WHERE object_id = $1 AND event_type = 'Party.Updated'
          ORDER BY created_at DESC, id DESC
          LIMIT 1",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .expect("the status change was not audited");

    assert_eq!(action, "STATUS_CHANGE");
    assert_eq!(reason.as_deref(), Some("supplier blacklisted"));
    assert_eq!(old_status, json!("PARTY_ENABLED"));
}
