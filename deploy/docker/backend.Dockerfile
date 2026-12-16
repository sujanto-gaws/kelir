# Backend release image.
#
# Two stages so the shipped image carries the binary and nothing that built it.
# Migrations are embedded into the binary by `sqlx::migrate!` at compile time,
# so the runtime stage needs no migrations directory.
#
# Build with the commit so `/version` can report it (release process §4 step 7):
#   docker build -f deploy/docker/backend.Dockerfile \
#     --build-arg KELIR_BUILD_SHA=$(git rev-parse --short HEAD) \
#     -t kelir-backend:0.1.0 kelir-backend

# **Both bases are pinned to a release, not a line** (#590, D-62). The pin
# test reads every `FROM` here. Each pin is the release its line resolved to on
# 2026-09-30, checked by index digest, so pinning froze the image rather than
# moving it: `rust:1.89-slim-bookworm` was `1.89.0`, and `debian:bookworm-slim`
# was the `20260918` build. A bump is a deliberate edit to a newer release.
FROM rust:1.89.0-slim-bookworm AS builder

WORKDIR /build

RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config \
    && rm -rf /var/lib/apt/lists/*

# Dependencies first, against a stub main, so a source-only change does not
# rebuild the whole dependency graph. `Cargo.toml` is a workspace (ADR-0053),
# so its member's manifest and a stub of its source come too.
COPY Cargo.toml Cargo.lock ./
COPY kelir-schema/Cargo.toml ./kelir-schema/
RUN mkdir src kelir-schema/src \
    && echo 'fn main() {}' > src/main.rs \
    && touch kelir-schema/src/lib.rs \
    && cargo build --release \
    && rm -rf src kelir-schema/src

COPY build.rs ./
COPY migrations ./migrations
COPY src ./src
COPY kelir-schema/src ./kelir-schema/src
# The compile-time query cache. `sqlx::query!` verifies every statement against a
# real schema while compiling, and there is no database here — so without this
# directory and the flag below, the release image cannot be built at all. It was
# not: the image last built during Phase 1, before the identity module brought
# the first `query!` macros, and nothing noticed for two releases because the
# step that consumes the image was never performed. Regenerate with
# `cargo sqlx prepare -- --all-targets` whenever a query changes; CI checks it.
COPY .sqlx ./.sqlx
ENV SQLX_OFFLINE=true

ARG KELIR_BUILD_SHA=unknown
ENV KELIR_BUILD_SHA=${KELIR_BUILD_SHA}

# Touch both entry points so cargo rebuilds them over the stubs from the
# dependency layer.
RUN touch src/main.rs kelir-schema/src/lib.rs && cargo build --release

FROM debian:bookworm-20260918-slim AS runtime

# ca-certificates is needed for outbound TLS (SMTP, object storage, Phase 9
# integrations); curl gives the container a working HEALTHCHECK.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 kelir

COPY --from=builder /build/target/release/kelir-backend /usr/local/bin/kelir-backend

USER kelir
WORKDIR /home/kelir

EXPOSE 8080

# Liveness only: readiness depends on PostgreSQL, and a database outage must
# not make the orchestrator kill an otherwise healthy container.
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/health/live || exit 1

ENTRYPOINT ["/usr/local/bin/kelir-backend"]
