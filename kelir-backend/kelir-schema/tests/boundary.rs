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

use std::process::Command;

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

    let reached: Vec<&str> = FORBIDDEN
        .into_iter()
        .filter(|forbidden| packages.iter().any(|name| name == forbidden))
        .collect();

    assert!(
        reached.is_empty(),
        "kelir-schema's dependency graph reaches {reached:?}; ADR-0053 §2 keeps the \
         server's runtime out of it"
    );
}
