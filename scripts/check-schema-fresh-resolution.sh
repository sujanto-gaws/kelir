#!/usr/bin/env bash
#
# Builds `kelir-schema` as a consumer outside Kelir's workspace would, with no
# lock and every dependency at its newest compatible release, at the crate's
# `rust-version` (#1157, ADR-0053 §5).
#
# **Why Kelir's own job does not cover this.** `cargo test --locked -p
# kelir-schema` builds against `kelir-backend/Cargo.lock`. Kelir Studio takes the
# crate as a git dependency and resolves it through its own lock (ADR-0053 §4),
# so a new `jsonschema`, `regex` or `chrono` release, or one of theirs, that
# needs a newer compiler breaks the studio at 1.89 while Kelir's job stays green.
#
# **The worst case, on purpose.** The scratch consumer is edition 2021 with no
# `rust-version`, and the MSRV-aware resolver is told to allow incompatible
# versions, so Cargo picks the newest release of each dependency whatever
# compiler it needs. A consumer on resolver 3 with `rust-version = "1.89"`
# would fall back to older releases and be safe where this fails; a failure
# here says such a fallback is now needed, or the crate's dependencies need a
# ceiling.
#
# A path dependency resolves the crate's dependencies as a git one does: the
# consumer's fresh lock decides, and Kelir's `[patch]` and lock do not apply.
#
# **It reads crates.io at the time it runs**, so it can go red on a commit that
# changed nothing, when a dependency publishes a release. That is the event it
# exists to catch.
#
# Usage: scripts/check-schema-fresh-resolution.sh [toolchain]   (default 1.89.0)

set -euo pipefail

toolchain="${1:-1.89.0}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crate="$root/kelir-backend/kelir-schema"

declared="$(sed -n 's/^rust-version = "\(.*\)"/\1/p' "$crate/Cargo.toml")"
case "$toolchain" in
  "$declared" | "$declared".*) ;;
  *)
    echo "kelir-schema declares rust-version = \"$declared\"; toolchain $toolchain is not it" >&2
    exit 1
    ;;
esac

consumer="$(mktemp -d)"
trap 'rm -rf "$consumer"' EXIT

mkdir "$consumer/src"
cat >"$consumer/Cargo.toml" <<EOF
[package]
name = "kelir-schema-consumer"
version = "0.0.0"
edition = "2021"
publish = false

[dependencies]
kelir-schema = { path = "$crate" }

[workspace]
EOF
cat >"$consumer/src/main.rs" <<'EOF'
fn main() {
    let _ = kelir_schema::document_type::validator();
    println!("kelir-schema {}", kelir_schema::VERSION);
}
EOF

export CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=allow
export CARGO_TARGET_DIR="$consumer/target"

cd "$consumer"
cargo "+$toolchain" generate-lockfile
echo "Resolved, newest compatible releases:"
cargo "+$toolchain" tree --depth 2 --prefix none --edges normal | sed 's/^/  /'
cargo "+$toolchain" run --quiet
