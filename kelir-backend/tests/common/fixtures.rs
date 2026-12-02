//! Test data.
//!
//! Seeded through the application's own repository functions wherever one
//! exists, so a fixture cannot construct a row the application could not — a
//! hand-written `INSERT` that quietly disagrees with `insert_user` would make
//! the tests above it prove nothing. Only rows with no repository behind them
//! yet (tenants) are inserted directly.
//!
//! Business identifiers follow naming convention §8: `TNT-001`, `DEPT-PROC`.

use sqlx::postgres::{PgArguments, PgQueryResult};
use sqlx::query::Query;
use sqlx::{PgPool, Postgres};
use uuid::Uuid;

use kelir_backend::modules::auth::password::hash_password;
use kelir_backend::modules::identity::repository as identity_repo;

use super::harness_failure;

/// The trigger that makes `audit_events` append-only, from
/// `0052_audit_events_append_only.sql`.
pub const AUDIT_APPEND_ONLY_TRIGGER: &str = "trg_audit_events_append_only";

/// An optional body text where blank means absent ([#971], [#925]): each
/// value sent, and what is stored for it. The three blanks, empty, spaces and
/// U+200B alone, are null; a visible value is stored trimmed and keeps its
/// invisible edge.
///
/// [#971]: https://github.com/sujanto-gaws/kelir/issues/971
/// [#925]: https://github.com/sujanto-gaws/kelir/issues/925
pub const OPTIONAL_TEXTS: [(&str, Option<&str>); 5] = [
    ("", None),
    ("   ", None),
    ("\u{200B}", None),
    (" note ", Some("note")),
    ("\u{200B}a", Some("\u{200B}a")),
];

/// The three blanks of [`OPTIONAL_TEXTS`], which an edit sends to a field
/// that already holds a value and which leave that value as it is.
pub const BLANK_TEXTS: [&str; 3] = ["", "   ", "\u{200B}"];

/// Runs one write against `audit_events` past its append-only trigger.
///
/// **For a test that needs a tampered row, and for nothing else.** Every such
/// test goes through here, so the one place a test suite rewrites the audit
/// trail is one function ([#833]).
///
/// The disable, the write and the enable are one transaction. DDL is
/// transactional, so the trigger is back whether the write commits or rolls
/// back, and no other connection ever sees it off: `ALTER TABLE` holds a lock
/// that keeps a concurrent writer waiting until the transaction ends.
///
/// **`pool` is the owner's**, [`super::TestApp::pool`]: only the table's owner
/// may disable its trigger, and since [#842] the role the application serves
/// as is not the owner and is refused (ADR-0051). `session_replication_role`
/// is no alternative: it needs a superuser, and a setting the application
/// could flip would be no control at all.
///
/// A failing write comes back as the `Err`, after an explicit rollback, so the
/// transaction has ended before this returns.
///
/// [#833]: https://github.com/sujanto-gaws/kelir/issues/833
/// [#842]: https://github.com/sujanto-gaws/kelir/issues/842
pub async fn write_past_the_audit_trigger(
    pool: &PgPool,
    write: Query<'_, Postgres, PgArguments>,
) -> Result<PgQueryResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;

    sqlx::query(&format!(
        "ALTER TABLE audit_events DISABLE TRIGGER {AUDIT_APPEND_ONLY_TRIGGER}"
    ))
    .execute(&mut *transaction)
    .await?;

    let written = match write.execute(&mut *transaction).await {
        Ok(written) => written,
        Err(error) => {
            transaction.rollback().await?;
            return Err(error);
        }
    };

    sqlx::query(&format!(
        "ALTER TABLE audit_events ENABLE TRIGGER {AUDIT_APPEND_ONLY_TRIGGER}"
    ))
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    Ok(written)
}

/// The **system tenant's** `ROLE-ADMIN`, seeded by `0002_identity.sql` with
/// every permission.
///
/// It is no longer the id the bootstrap grants: under decision **D-18** roles
/// are tenant-scoped, so the bootstrap looks its role up by code inside the
/// tenant it is creating the account in (#65). Every tenant has a `ROLE-ADMIN`
/// and this id names one of them — the seeded one.
pub const ADMIN_ROLE_ID: Uuid = uuid::uuid!("00000000-0000-0000-0002-000000000001");

/// The reserved system tenant, seeded by `0001_core.sql`.
///
/// The tenant a sign-in resolves to when the harness leaves
/// `default_tenant_code` at `SYSTEM`, which every test but the tenancy ones
/// does — so a fixture user who must be able to authenticate lives here.
pub const SYSTEM_TENANT_ID: Uuid = uuid::uuid!("00000000-0000-0000-0000-000000000001");

/// Creates an active user with exactly the roles given — `&[]` for a user who
/// holds none.
///
/// Returns the new user's id.
pub async fn create_user(
    pool: &PgPool,
    tenant_id: Uuid,
    username: &str,
    email: &str,
    password: &str,
    role_ids: &[Uuid],
) -> Uuid {
    let hash = hash_password(password).unwrap_or_else(|error| {
        harness_failure("hash a fixture password", &error.to_string(), username)
    });

    let id = Uuid::now_v7();
    let mut transaction = pool.begin().await.unwrap_or_else(|error| {
        harness_failure("open a fixture transaction", &error.to_string(), username)
    });

    identity_repo::insert_user(
        &mut *transaction,
        id,
        tenant_id,
        username,
        email,
        &hash,
        username,
        None,
        // A fixture user signs in and exercises endpoints; a pending password
        // change is a state a test asks for deliberately, never a default.
        false,
        None,
    )
    .await
    .unwrap_or_else(|error| {
        harness_failure(
            &format!("insert the fixture user '{username}'"),
            &error.to_string(),
            username,
        )
    });

    identity_repo::replace_user_roles(&mut transaction, tenant_id, id, role_ids)
        .await
        .unwrap_or_else(|error| {
            harness_failure(
                &format!("grant roles to the fixture user '{username}'"),
                &error.to_string(),
                username,
            )
        });

    transaction.commit().await.unwrap_or_else(|error| {
        harness_failure("commit a fixture transaction", &error.to_string(), username)
    });

    id
}

/// Creates a role holding exactly the permissions named, and returns its id.
///
/// Takes permission *codes* rather than ids for two reasons. A test that says
/// `identity:user:create` says what it means; and a code that is not in the
/// catalogue fails here, loudly, instead of quietly granting nothing — which is
/// precisely the failure that would make an authorization test pass for the
/// wrong reason. The lookup goes through `list_permissions`, the same catalogue
/// read the API serves, so a test cannot grant a permission the product does
/// not have.
pub async fn create_role_with_permissions(
    pool: &PgPool,
    tenant_id: Uuid,
    role_code: &str,
    permission_codes: &[&str],
) -> Uuid {
    let catalogue = identity_repo::list_permissions(pool)
        .await
        .unwrap_or_else(|error| {
            harness_failure(
                "read the permission catalogue",
                &error.to_string(),
                role_code,
            )
        });

    let permission_ids: Vec<Uuid> = permission_codes
        .iter()
        .map(|code| {
            catalogue
                .iter()
                .find(|permission| permission.permission_code == *code)
                .unwrap_or_else(|| {
                    harness_failure(
                        "find a permission in the catalogue",
                        &format!("'{code}' is not a seeded permission"),
                        role_code,
                    )
                })
                .id
        })
        .collect();

    let id = Uuid::now_v7();
    let mut transaction = pool.begin().await.unwrap_or_else(|error| {
        harness_failure("open a fixture transaction", &error.to_string(), role_code)
    });

    identity_repo::insert_role(
        &mut *transaction,
        id,
        tenant_id,
        role_code,
        role_code,
        None,
        // A fixture role is an ordinary role: `is_system` would make it
        // undeletable, and a test that needed to delete one would then be
        // asserting against the wrong refusal.
        false,
        None,
    )
    .await
    .unwrap_or_else(|error| {
        harness_failure(
            &format!("insert the fixture role '{role_code}'"),
            &error.to_string(),
            role_code,
        )
    });

    identity_repo::replace_role_permissions(&mut transaction, tenant_id, id, &permission_ids)
        .await
        .unwrap_or_else(|error| {
            harness_failure(
                &format!("grant permissions to the fixture role '{role_code}'"),
                &error.to_string(),
                role_code,
            )
        });

    transaction.commit().await.unwrap_or_else(|error| {
        harness_failure(
            "commit a fixture transaction",
            &error.to_string(),
            role_code,
        )
    });

    id
}

/// The live role with this code in the tenant, if there is one.
pub async fn live_role(pool: &PgPool, tenant_id: Uuid, role_code: &str) -> Option<Uuid> {
    sqlx::query_scalar(
        "SELECT id FROM roles WHERE tenant_id = $1 AND role_code = $2 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(role_code)
    .fetch_optional(pool)
    .await
    .unwrap_or_else(|error| harness_failure("look a role up", &error.to_string(), role_code))
}

/// Creates, holding `permission_codes`, each role `definition` names that is
/// not live in the tenant, and leaves the live ones alone.
///
/// A publish refuses a workflow definition naming a role that is not live
/// (**D-111**, [#572](https://github.com/sujanto-gaws/kelir/issues/572)). A
/// test that publishes a definition before it creates the people holding its
/// roles calls this first; the roles it creates are ordinary ones, which
/// nobody holds until the test grants them.
pub async fn roles_named_by(
    pool: &PgPool,
    tenant_id: Uuid,
    definition: &serde_json::Value,
    permission_codes: &[&str],
) {
    let references = kelir_backend::modules::workflow::domain::role_references(definition);

    for reference in references {
        if live_role(pool, tenant_id, &reference.role_code)
            .await
            .is_none()
        {
            create_role_with_permissions(pool, tenant_id, &reference.role_code, permission_codes)
                .await;
        }
    }
}

/// Creates a second tenant, so tenant-scoped queries can be probed with another
/// tenant's data actually present rather than assumed absent.
pub async fn create_tenant(pool: &PgPool, tenant_code: &str, name: &str) -> Uuid {
    let id = Uuid::now_v7();

    // Direct on purpose, now that `organization::repository` does own `tenants`.
    // A fixture tenant is a *bare* tenant — no roles, no users — which is
    // precisely what `create_tenant` refuses to produce (D-18), so a test that
    // needs one cannot get it from the surface under test. Tests asserting what
    // the API creates go through the API.
    sqlx::query(
        "INSERT INTO tenants (id, tenant_code, name, status) VALUES ($1, $2, $3, 'ACTIVE')",
    )
    .bind(id)
    .bind(tenant_code)
    .bind(name)
    .execute(pool)
    .await
    .unwrap_or_else(|error| {
        harness_failure(
            &format!("insert the fixture tenant '{tenant_code}'"),
            &error.to_string(),
            tenant_code,
        )
    });

    id
}

/// Fails loudly if the migration no longer seeds `ROLE-ADMIN` in the system
/// tenant under the id above.
///
/// The bootstrap no longer depends on that id (**D-18**), but plenty else
/// assumes the seeded row exists and is a *system* role — `delete_role`'s
/// refusal, and every fixture that grants it. Drift here would not fail a unit
/// test; it would fail at startup on a fresh deployment.
pub async fn assert_admin_role_exists(pool: &PgPool) {
    let found: Option<(String, bool)> = sqlx::query_as(
        "SELECT role_code, is_system FROM roles WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(ADMIN_ROLE_ID)
    .fetch_optional(pool)
    .await
    .unwrap_or_else(|error| {
        harness_failure("read the seeded admin role", &error.to_string(), "roles")
    });

    let (role_code, is_system) =
        found.expect("0002_identity.sql must seed ROLE-ADMIN under the id the bootstrap grants");

    assert_eq!(role_code, "ROLE-ADMIN");
    assert!(is_system, "ROLE-ADMIN must be a system role");
}
