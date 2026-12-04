//! The upgrade note's staging-host `cp` copies every shipped file the staging
//! compose bind-mounts (#1059, plan 22 row 39).
//!
//! **Catches:** a file in `deploy/staging/` that `docker-compose.staging.yml`
//! mounts by a short-form `./` path and the note's `cp` line does not name as
//! a whole word (`Caddyfile.bak` is not `Caddyfile`), or a `cp` line whose
//! files differ, as a set, from the provisioner's `Copy deploy/staging/{…}`.
//! A `./` source that is not a file here, such as `db-tls`, is not shipped.
//! **Does not catch:** the "any other host" prose, the #854 entry, or any
//! other class of file or variable the upgrade needs.
//!
//! **The line read** starts `cp `, names `docker-compose.staging.yml` and is
//! under `### Upgrade notes`: `[Unreleased]`'s if it has one, else the newest
//! released section's, so the commit that cuts `## [1.0.0]` stays green. The
//! cost: a later release whose note has no `cp` line is judged against the
//! newest older one. It fails closed when no section has the line, when
//! `[Unreleased]` runs `./deploy.sh` in a fence without one, and when the
//! provisioner's list cannot be parsed.

use std::{collections::BTreeSet, fs, path::PathBuf};

fn staging() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../deploy/staging")
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// The chosen `cp` line: its 1-based line in CHANGELOG.md, its section, its files.
fn note_cp_line() -> (usize, String, BTreeSet<String>) {
    let changelog = read(staging().join("../../CHANGELOG.md"));
    let (mut heading, mut in_notes, mut fenced, mut deploys) = (String::new(), false, false, false);
    for (index, line) in changelog.lines().enumerate() {
        let trimmed = line.trim_start();
        if line.starts_with("## ") {
            assert!(!deploys, "CHANGELOG.md: [Unreleased] runs ./deploy.sh in a fenced block, but its upgrade notes have no staging-host `cp` line naming docker-compose.staging.yml");
            (heading, in_notes, fenced) = (line.to_string(), false, false);
        } else if line.starts_with("### ") {
            in_notes = line.trim_end() == "### Upgrade notes";
        }
        fenced ^= trimmed.starts_with("```");
        deploys |=
            fenced && heading.starts_with("## [Unreleased]") && trimmed.contains("./deploy.sh");
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        if in_notes && words.first() == Some(&"cp") && words.contains(&"docker-compose.staging.yml")
        {
            let files = words[1..words.len() - 1].iter().map(|w| w.to_string());
            return (index + 1, heading, files.collect());
        }
    }
    panic!("CHANGELOG.md: no section's upgrade notes have a staging-host `cp` line naming docker-compose.staging.yml");
}

#[test]
fn the_upgrade_note_copies_every_shipped_file_the_staging_compose_mounts() {
    let compose = read(staging().join("docker-compose.staging.yml"));
    let sources: Vec<(usize, &str)> = compose
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let entry = line.trim_start().strip_prefix("- ./")?;
            Some((index + 1, entry.split(':').next().unwrap_or(entry).trim()))
        })
        .collect();
    assert!(
        !sources.is_empty(),
        "docker-compose.staging.yml: no `./` bind mount found; the extraction is wrong"
    );

    let (at, heading, copied) = note_cp_line();
    eprintln!("reading CHANGELOG.md:{at}, under {heading}: {copied:?}");
    let missing: Vec<String> = sources
        .iter()
        .filter(|(_, name)| staging().join(name).is_file() && !copied.contains(*name))
        .map(|(line, name)| format!("{name} (docker-compose.staging.yml:{line})"))
        .collect();
    assert!(
        missing.is_empty(),
        "CHANGELOG.md:{at} ({heading}): the staging-host `cp` does not copy {}, which the compose file bind-mounts from its own directory",
        missing.join(", ")
    );
}

#[test]
fn the_upgrade_note_copies_what_the_provisioner_says_to_copy() {
    let provisioner = read(staging().join("provision-ubuntu-24.sh"));
    let (line, listed) = provisioner
        .lines()
        .enumerate()
        .find_map(|(index, text)| {
            let list = text
                .split_once("Copy deploy/staging/{")?
                .1
                .split_once('}')?
                .0;
            let files: BTreeSet<String> = list.split(',').map(|f| f.trim().to_string()).collect();
            (!files.contains("")).then_some((index + 1, files))
        })
        .expect("provision-ubuntu-24.sh: no parseable `Copy deploy/staging/{…}` line");

    let (at, heading, copied) = note_cp_line();
    assert_eq!(
        copied, listed,
        "CHANGELOG.md:{at} ({heading}) copies a different set of files from provision-ubuntu-24.sh:{line}"
    );
}
