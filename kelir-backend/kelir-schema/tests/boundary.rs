//! The crate never depends on the server's runtime (ADR-0053 §2, §5; #1138
//! criterion 1).
//!
//! Kelir Studio builds this crate to validate a definition on an author's
//! machine. `axum`, `sqlx`, `tokio`, `tower` or `tower-http` anywhere in its
//! graph would mean a validator that can reach a request, a database or a
//! runtime, and a studio that compiles the server to run one rule.
//!
//! **Read from the resolved graph, not from the manifest**, because the
//! manifest names only direct dependencies and the failure that matters is a
//! transitive one. `cargo tree` resolves features as a build of this crate
//! alone would, and every feature is on, so the `openapi` graph the backend
//! builds is checked as well as the default one.
//!
//! **Seen red** with `tokio = "1"` added to `[dependencies]`: the test named it.
//!
//! **A family, not five names.** Each runtime ships in parts, and the parts
//! carry the capability: `sqlx-postgres` is the PostgreSQL driver without the
//! `sqlx` facade, and `axum-core`, `tower-service` and `tower-layer` are the
//! request types without `axum` or `tower`. An exact-name check let each of
//! those into the graph green, so a package is refused when its name is a
//! forbidden one or begins with one and a hyphen. Seen red with `sqlx-core`,
//! `sqlx-postgres` and `axum-core` added in turn, each green before.

use std::process::Command;

/// Each name and, by [`is_of`], every `name-*` part of it.
const FORBIDDEN: [&str; 5] = ["axum", "sqlx", "tokio", "tower", "tower-http"];

/// Every package in this crate's normal and build dependency graph, by name.
fn resolved_packages() -> Vec<String> {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--manifest-path",
            manifest,
            "--package",
            "kelir-schema",
            "--all-features",
            "--edges",
            "normal,build",
            "--target",
            "all",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--locked",
        ])
        .output()
        .expect("cargo runs");

    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout)
        .expect("cargo tree prints UTF-8")
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// Whether package `name` is `family` or one of its parts (`family-*`).
fn is_of(name: &str, family: &str) -> bool {
    name.strip_prefix(family)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

#[test]
fn a_family_holds_its_parts_and_only_them() {
    for (name, family) in [
        ("sqlx", "sqlx"),
        ("sqlx-core", "sqlx"),
        ("sqlx-postgres", "sqlx"),
        ("axum-core", "axum"),
        ("tower-service", "tower"),
        ("tower-layer", "tower"),
        ("tokio-util", "tokio"),
    ] {
        assert!(is_of(name, family), "{name} is part of {family}");
    }
    for (name, family) in [("towerx", "tower"), ("sqlxx", "sqlx"), ("serde", "sqlx")] {
        assert!(!is_of(name, family), "{name} is not part of {family}");
    }
}

#[test]
fn the_graph_holds_none_of_the_server_runtime() {
    let packages = resolved_packages();

    assert!(
        packages.iter().any(|name| name == "kelir-schema"),
        "the tree did not list the crate itself, so it read nothing: {packages:?}"
    );
    assert!(
        packages.iter().any(|name| name == "datalogic-rs"),
        "the tree did not list a known dependency, so the walk is broken: {packages:?}"
    );

    let mut reached: Vec<&str> = packages
        .iter()
        .map(String::as_str)
        .filter(|name| {
            FORBIDDEN
                .into_iter()
                .any(|forbidden| is_of(name, forbidden))
        })
        .collect();
    reached.sort_unstable();
    reached.dedup();

    assert!(
        reached.is_empty(),
        "kelir-schema's dependency graph reaches {reached:?}; ADR-0053 §2 keeps the \
         server's runtime out of it"
    );
}
