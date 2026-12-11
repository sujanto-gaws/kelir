#!/usr/bin/env bash
#
# Deploy a released version to kelir-staging-01.
#
#   ./deploy.sh 0.1.0
#
# Runs on the staging host, from ${KELIR_APP_DIR} (default /opt/kelir), after
# provision-ubuntu-24.sh has set the host up.
#
# Images: pulled from ${KELIR_IMAGE_REGISTRY} when that is set, otherwise built
# on this host from a checkout of the tag. Building on the host is the fallback
# for a project with no registry yet; once images are published, set the
# registry and this becomes a pull, which is what the release process means by
# deploying the same artifacts rather than rebuilding them (§4 step 8).

set -euo pipefail

VERSION="${1:-}"
KELIR_APP_DIR="${KELIR_APP_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}"
KELIR_REPO_URL="${KELIR_REPO_URL:-https://github.com/sujanto-gaws/kelir.git}"
KELIR_BUILD_DIR="${KELIR_BUILD_DIR:-/opt/kelir-build}"
# Where the stack is reachable once deployed. Overridden by deploy-local.sh to
# an http://<ip>:<port> address; the smoke test below uses it verbatim.
KELIR_PUBLIC_URL="${KELIR_PUBLIC_URL:-https://staging.kelir.gawshub.com}"
COMPOSE_FILE="${KELIR_APP_DIR}/docker-compose.staging.yml"

log() { printf '\n\033[1;34m==>\033[0m %s\n' "$*"; }
die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

[[ -n "${VERSION}" ]] || die "usage: $0 <version>   e.g. $0 0.1.0"

for required_command in docker curl; do
    command -v "${required_command}" >/dev/null 2>&1 \
        || die "${required_command} is required but not installed"
done

# Reads one top-level string field out of a JSON object. jq when it is present,
# otherwise a plain-text fallback: this script also runs on developer machines
# that never had jq installed, and a missing tool should not stop a deploy the
# rest of which works.
json_field() {
    local json="$1" field="$2"

    if command -v jq >/dev/null 2>&1; then
        # `|| true`, and stderr discarded, because **the body is not always
        # JSON and that is a case this script has to survive rather than abort
        # on** (#440): `/version.json` answers with Caddy's single-page
        # fallback on every frontend image that predates #362, and a `jq` parse
        # error arriving as a non-zero exit under `set -euo pipefail` would end
        # the script here — before the branch below that tells *this image does
        # not carry the file* apart from *the wrong image is serving*. Absent
        # is what an unparseable body has, which is what empty already means to
        # every caller: each one compares the value rather than trusting it.
        #
        # The `sed` arm below has always behaved this way, so on a host with jq
        # the script used to fail differently from a host without it, reading
        # the same response. Only the hosts without jq reached the message
        # record 07 recorded.
        printf '%s' "${json}" | jq -r ".${field} // empty" 2>/dev/null || true
    else
        printf '%s' "${json}" \
            | sed -n "s/.*\"${field}\"[[:space:]]*:[[:space:]]*\"\([^\"]*\)\".*/\1/p"
    fi
}

# True when the first version is an earlier release than the second — the three
# numeric components compared in order, any pre-release suffix ignored, so
# `0.7.0-rc` counts as `0.7.0` and is built from the same source.
#
# **A version this cannot read is never earlier.** Returning false for an
# unrecognised string sends it to the strict branch of the caller below, which
# is the safe direction: an unparseable version is not *known* to predate
# anything, and the cost of being wrong is a deploy that refuses rather than a
# deploy that passes something through unchecked.
version_precedes() {
    local left="${1%%-*}" right="${2%%-*}"

    [[ "${left}"  =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || return 1
    [[ "${right}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || return 1

    local IFS='.'
    # Word splitting on the IFS above is the intent, so the expansions are
    # deliberately unquoted.
    # shellcheck disable=SC2206
    local left_parts=(${left}) right_parts=(${right})

    local index
    for index in 0 1 2; do
        # `10#` so a zero-padded component is read as decimal rather than as
        # an octal literal that would make `08` a syntax error.
        if (( 10#${left_parts[index]} < 10#${right_parts[index]} )); then
            return 0
        fi
        if (( 10#${left_parts[index]} > 10#${right_parts[index]} )); then
            return 1
        fi
    done

    # Equal is not earlier: the floor version itself carries the file.
    return 1
}

# The `Cache-Control` a GET answers with, or nothing when it sends none. Fails
# when the URL does not answer 2xx. The header name is matched in any case,
# because HTTP/2 sends it in lower case.
#
# The body is fetched and cut off here rather than sent to `-o /dev/null`:
# Git Bash rewrites that path for `curl.exe` only while path conversion is on,
# and `MSYS_NO_PATHCONV=1`, often exported for Docker's sake, turns it off.
cache_control_of() {
    local response headers

    response="$(curl -fsS --max-time 5 -i "$1")" || return 1
    headers="${response%%$'\r\n\r\n'*}"
    printf '%s\n' "${headers}" | tr -d '\r' \
        | sed -n 's/^[Cc][Aa][Cc][Hh][Ee]-[Cc][Oo][Nn][Tt][Rr][Oo][Ll]:[[:space:]]*//p'
}

# **The bundle's caching** (#771), read from the address the stack answers on.
# A function so that it can be run on its own against any address, which is
# how it was seen to fail against a Caddyfile without the rules.
#
# Three answers, each the one the Caddyfile's comments explain:
#
#   /                    `no-cache`: the document, asked about on every use so
#                        a deploy reaches the browser at once
#   a hashed file        `immutable` for a year: the first `/assets/` file the
#                        document names, so the check needs no file list
#   a missing file       `no-cache`: try_files answers it with the document,
#                        which must not be kept a year under a chunk's name
#
# The third is the one a simpler rule gets wrong. `path /assets/*` alone marks
# the fallback immutable too, and a browser that asks for a chunk an earlier
# deploy removed then keeps the old page under that URL for a year.
check_bundle_caching() {
    local base="$1" index_body index_cache asset asset_cache absent absent_cache
    local asset_pattern='(/assets/[A-Za-z0-9._-]+)'

    printf '  %-16s ' "/"
    index_body="$(curl -fsS --max-time 5 "${base}/")" \
        || die "/ could not be fetched from ${base} — the frontend is not answering"
    index_cache="$(cache_control_of "${base}/")" \
        || die "/ could not be fetched from ${base} — the frontend is not answering"
    printf 'Cache-Control: %s\n' "${index_cache:-(none)}"
    [[ "${index_cache}" == "no-cache" ]] \
        || die "/ answered Cache-Control: ${index_cache:-(none)}, expected no-cache — the Caddyfile does not carry #771's rules, and a browser may keep a stale index.html after a deploy"

    [[ "${index_body}" =~ ${asset_pattern} ]] \
        || die "/ names no file under /assets/, so there is no hashed file to read the header from — this is not a Vite bundle"
    asset="${BASH_REMATCH[1]}"

    printf '  %-16s ' "${asset}"
    asset_cache="$(cache_control_of "${base}${asset}")" \
        || die "${asset}, named by /, could not be fetched from ${base}"
    printf 'Cache-Control: %s\n' "${asset_cache:-(none)}"
    [[ "${asset_cache}" == *immutable* && "${asset_cache}" == *max-age=31536000* ]] \
        || die "${asset} answered Cache-Control: ${asset_cache:-(none)}, expected public, max-age=31536000, immutable — the Caddyfile does not carry #771's rules, or the file is missing and the single-page fallback answered"

    absent="/assets/kelir-smoke-absent-${RANDOM}.js"
    printf '  %-16s ' "${absent}"
    absent_cache="$(cache_control_of "${base}${absent}")" \
        || die "${absent} could not be fetched from ${base}; the single-page fallback should have answered it"
    printf 'Cache-Control: %s\n' "${absent_cache:-(none)}"
    [[ "${absent_cache}" == "no-cache" ]] \
        || die "${absent}, which does not exist, answered Cache-Control: ${absent_cache:-(none)}, expected no-cache — the single-page fallback would be kept under a missing chunk's URL; the immutable rule must match only a file that exists"
}

# **`/deployment` reaches the backend** (#883), read from the address the
# stack answers on, and a function so that it can be run on its own, as
# `check_bundle_caching` is.
#
# The login form reads `multiTenant` from it before anyone signs in (D-18).
# A Caddyfile whose `@backend` matcher does not name it sends it to the
# single-page fallback, which answers `200 text/html` with the document:
# nothing fails, and the form shows no tenant field. So a 2xx is not enough.
# The answer must be JSON and carry a boolean `multiTenant`.
#
# `-f` is absent, as for `/version.json` below: the status and the type are
# read from `-w`, so a 404 and an HTML 200 are each named rather than one
# exit code.
check_deployment_route() {
    local base="$1" response meta status type body
    local boolean='"multiTenant"[[:space:]]*:[[:space:]]*(true|false)[[:space:]]*[,}]'

    printf '  %-16s ' "/deployment"
    response="$(curl -sS --max-time 5 -w '\n%{http_code} %{content_type}' "${base}/deployment")" \
        || die "/deployment could not be fetched from ${base}"
    meta="$(printf '%s' "${response}" | tail -1)"
    status="${meta%% *}"
    type="${meta#* }"
    body="$(printf '%s' "${response}" | sed '$d')"

    if [[ "${status}" == 2[0-9][0-9] && "${type}" == application/json* ]]; then
        printf '%s\n' "${body}"
    else
        printf '%s %s\n' "${status}" "${type}"
    fi
    [[ "${status}" == 2[0-9][0-9] && "${type}" == application/json* && "${body}" =~ ${boolean} ]] \
        || die "/deployment answered ${status} ${type:-(no type)}, expected 2xx application/json with a boolean multiTenant — the host's Caddyfile predates #883 and does not proxy /deployment, so the login form cannot tell whether to ask for a tenant; copy the shipped Caddyfile to ${KELIR_APP_DIR} and recreate Caddy"
}

[[ -f "${COMPOSE_FILE}" ]] || die "compose file not found: ${COMPOSE_FILE}"
[[ -f "${KELIR_APP_DIR}/.env" ]] || die "${KELIR_APP_DIR}/.env not found — copy .env.staging.example and fill it in"

# ---------------------------------------------------------------------------
# 1. Refuse to deploy on unset or placeholder secrets
# ---------------------------------------------------------------------------
#
# The backend refuses placeholder secrets at startup, but failing here is
# cheaper: it happens before the running version is replaced.

log "Checking ${KELIR_APP_DIR}/.env"

# shellcheck disable=SC1091
set -a; . "${KELIR_APP_DIR}/.env"; set +a

# ---------------------------------------------------------------------------
# 1a. An overlay, when one is named
# ---------------------------------------------------------------------------
#
# `KELIR_COMPOSE_OVERLAY` names a second compose file layered over the release
# one, from the environment or from `.env` (which is why this comes after the
# line above). **Unset is the release stack and nothing else**, which is what
# every deployment runs.
#
# It exists for one file, `docker-compose.e2e.yml` (#593): the browser flows
# need a system an integration test call can reach, and that system has no
# business in the file a release is deployed from. Layering it here, rather
# than starting it beside the stack by hand, keeps it inside everything below:
# it comes up with `up`, the service check in 3b reads it, and a failed deploy
# prints its logs.
#
# A name that is not a file stops the deploy. Carrying on without it would
# bring up a stack that looks right and is missing what the caller asked for.
compose_files=(-f "${COMPOSE_FILE}")

if [[ -n "${KELIR_COMPOSE_OVERLAY:-}" ]]; then
    case "${KELIR_COMPOSE_OVERLAY}" in
        # Absolute, in either spelling: Git Bash on Windows writes `D:/…`.
        /*|[A-Za-z]:[/\\]*) overlay_file="${KELIR_COMPOSE_OVERLAY}" ;;
        *)  overlay_file="${KELIR_APP_DIR}/${KELIR_COMPOSE_OVERLAY}" ;;
    esac

    [[ -f "${overlay_file}" ]] \
        || die "KELIR_COMPOSE_OVERLAY names ${KELIR_COMPOSE_OVERLAY}, and ${overlay_file} is not a file"

    compose_files+=(-f "${overlay_file}")
    log "Layering ${overlay_file} over the release stack"
fi

# `.env.staging.example` is the list, and this loop is what keeps the script and
# the backend in step.
#
# The `v0.4.0` rehearsal found the script asserting four variables while the
# backend read seven, so a missing bootstrap credential surfaced as a container
# restarting with the reason buried in `docker compose logs` — on a script whose
# whole design is to fail fast and name the value. Hard-coding the longer list
# would have fixed that deploy and drifted again at the next variable, because
# **a duplicated list is only ever correct on the day it is written**.
#
# The example file is not a third list: it is the file an operator copies to
# make `.env`, so it is already the thing both sides agree on. A variable added
# to the backend reaches a deployment by being documented here, and this check
# turns that document into an assertion.
example_env="${KELIR_APP_DIR}/.env.staging.example"

if [[ -f "${example_env}" ]]; then
    while read -r declared; do
        # `KELIR_VERSION` is declared in the example because an operator who
        # drives compose by hand has nowhere else to put it. This script is the
        # other caller and it takes the version as its argument — section 3
        # exports it over whatever `.env` holds. Requiring it here would refuse
        # a deployment for omitting the one value the command line supplied,
        # which is how CI found it: the browser job writes a `.env` for the
        # length of one run and passes the version on the command line.
        if [[ "${declared}" == "KELIR_VERSION" ]]; then
            continue
        fi

        # Declared-but-empty is fine and is the point of the distinction: the
        # bootstrap trio below is legitimately empty on a deployment that
        # already has users. What this catches is a `.env` copied from an older
        # release, which does not mention the variable at all.
        grep -Eq "^[[:space:]]*(export[[:space:]]+)?${declared}=" "${KELIR_APP_DIR}/.env" \
            || die "${declared} is not set in .env — it is new since this file was copied; see .env.staging.example"
    done < <(grep -Eo '^[[:space:]]*KELIR_[A-Z0-9_]+=' "${example_env}" | tr -d ' =' )
fi

for required in KELIR_DB_PASSWORD KELIR_DB_APP_PASSWORD KELIR_JWT_SECRET KELIR_MINIO_USER KELIR_MINIO_PASSWORD; do
    value="${!required:-}"
    [[ -n "${value}" ]] || die "${required} is empty in .env"

    case "${value}" in
        change-me|changeme|secret|test-secret|password)
            # The signing secret's command gives 64 characters, clear of its
            # 32-byte floor (#837); the passwords keep -base64 36, as §6.3 and
            # the provisioner use.
            bytes=36
            [[ "${required}" == KELIR_JWT_SECRET ]] && bytes=48
            die "${required} is a placeholder; generate one with: openssl rand -base64 ${bytes}"
            ;;
    esac
done

# The backend refuses a signing secret under 32 bytes (#837, NFR-SEC-007);
# refuse it here first. Bytes, as the backend counts them: LC_ALL=C makes
# ${#var} count bytes rather than characters.
jwt_secret_bytes="$(LC_ALL=C; printf '%s' "${#KELIR_JWT_SECRET}")"
# Nor one that begins or ends with whitespace. [[:space:]] follows the locale
# and may miss U+00A0; the backend refuses that too.
if [[ "${KELIR_JWT_SECRET}" =~ ^[[:space:]]|[[:space:]]$ ]]; then
    die "KELIR_JWT_SECRET must not begin or end with whitespace"
fi
(( jwt_secret_bytes >= 32 )) \
    || die "KELIR_JWT_SECRET must be at least 32 bytes; generate one with: openssl rand -base64 48"

# **The store key** (NFR-SEC-009, ADR-0049 §2). MinIO encrypts every object
# under it, and its shape is `<name>:<32 bytes in base64>`, so anything else is
# a placeholder. The development key is refused by value: it is published in
# `deploy/docker/docker-compose.yml`, so it protects nothing.
store_key="${KELIR_MINIO_KMS_SECRET_KEY:-}"
generate_store_key="printf 'kelir-store:%s\\n' \"\$(openssl rand -base64 32)\""

[[ -n "${store_key}" ]] \
    || die "KELIR_MINIO_KMS_SECRET_KEY is empty in .env; generate one with: ${generate_store_key}"
[[ "${store_key}" != 'kelir-development:w7GPk50m0UH2qkpB+MZbHBZD4Tcd0+nwJx3VzoopMkk=' ]] \
    || die "KELIR_MINIO_KMS_SECRET_KEY is the published development key; generate one with: ${generate_store_key}"
[[ "${store_key}" =~ ^[A-Za-z0-9_-]+:[A-Za-z0-9+/]{43}=$ ]] \
    || die "KELIR_MINIO_KMS_SECRET_KEY is not a generated key (<name>:<32 bytes in base64>); generate one with: ${generate_store_key}"

# **An installed backup unit must be this release's** (#778, AC10). Checked
# here, before any image is pulled or built, because the pre-deploy backup in
# section 3 runs whatever is installed: a unit from before #778 writes a
# plaintext dump and leaves the attachments out, and would pass. Its script
# carries a format stamp; provision-ubuntu-24.sh installs the current one.
KELIR_BACKUP_COMMAND="${KELIR_BACKUP_COMMAND:-/usr/local/bin/kelir-backup}"
backup_unit=''

if systemctl list-unit-files kelir-backup.service >/dev/null 2>&1; then
    backup_unit=1
    grep -qxF '# kelir-backup-format: 2' "${KELIR_BACKUP_COMMAND}" 2>/dev/null \
        || die "the installed ${KELIR_BACKUP_COMMAND} predates #778: it does not encrypt its archives or take the object store. Re-run provision-ubuntu-24.sh to replace it, then deploy again"
fi

# The bootstrap administrator is all-or-nothing, which is the backend's own rule
# (`config::bootstrap_admin`): username without password is a startup error, and
# both unset is a deployment that intends to create its first user another way.
# Stating it here costs one comparison and saves a container restart loop.
bootstrap_username="${KELIR_BOOTSTRAP_ADMIN_USERNAME:-}"
bootstrap_password="${KELIR_BOOTSTRAP_ADMIN_PASSWORD:-}"

if [[ -n "${bootstrap_username}" && -z "${bootstrap_password}" ]]; then
    die "KELIR_BOOTSTRAP_ADMIN_USERNAME is set and KELIR_BOOTSTRAP_ADMIN_PASSWORD is empty; the backend refuses to start on that pair"
fi

if [[ -z "${bootstrap_username}" && -n "${bootstrap_password}" ]]; then
    die "KELIR_BOOTSTRAP_ADMIN_PASSWORD is set and KELIR_BOOTSTRAP_ADMIN_USERNAME is empty; the backend refuses to start on that pair"
fi

if [[ -z "${bootstrap_username}" ]]; then
    # A warning rather than a refusal, because the backend treats it that way:
    # the bootstrap is a no-op once any user exists, so an established
    # deployment leaves these empty on purpose. On an empty database it is an
    # application nobody can enter, which is worth saying out loud here rather
    # than leaving to be discovered at the login page.
    printf '\033[1;33mwarning:\033[0m no KELIR_BOOTSTRAP_ADMIN_* in .env — a deployment with no users will have no way in\n' >&2
fi

# ---------------------------------------------------------------------------
# 2. Obtain the images
# ---------------------------------------------------------------------------

if [[ -n "${KELIR_IMAGE_REGISTRY:-}" ]]; then
    log "Pulling images for ${VERSION} from ${KELIR_IMAGE_REGISTRY}"

    docker pull "${KELIR_IMAGE_REGISTRY}/kelir-backend:${VERSION}"
    docker pull "${KELIR_IMAGE_REGISTRY}/kelir-frontend:${VERSION}"
    docker tag "${KELIR_IMAGE_REGISTRY}/kelir-backend:${VERSION}" "kelir-backend:${VERSION}"
    docker tag "${KELIR_IMAGE_REGISTRY}/kelir-frontend:${VERSION}" "kelir-frontend:${VERSION}"

elif [[ -z "${KELIR_FORCE_BUILD:-}" ]]     && docker image inspect "kelir-backend:${VERSION}" >/dev/null 2>&1     && docker image inspect "kelir-frontend:${VERSION}" >/dev/null 2>&1; then

    # Both images are already present at this tag. Rebuilding them would produce
    # a different artifact from the one that may already have been tested, which
    # is the opposite of what a release deploy should do. KELIR_FORCE_BUILD=1
    # overrides when the tag is being reused deliberately, as during local
    # iteration.
    log "Using the ${VERSION} images already on this host"

else
    # Build from a source tree. KELIR_SOURCE_DIR points at an existing checkout —
    # how local testing builds the working tree before any tag exists. Without
    # it, the tag is fetched, which is the release path.
    if [[ -n "${KELIR_SOURCE_DIR:-}" ]]; then
        [[ -d "${KELIR_SOURCE_DIR}" ]] || die "KELIR_SOURCE_DIR does not exist: ${KELIR_SOURCE_DIR}"
        SOURCE_DIR="${KELIR_SOURCE_DIR}"
        BUILD_SHA="$(git -C "${SOURCE_DIR}" rev-parse --short HEAD 2>/dev/null || echo 'unknown')"
        log "Building ${VERSION} from the checkout at ${SOURCE_DIR} (${BUILD_SHA})"
    else
        log "No registry configured — building ${VERSION} from tag v${VERSION}"

        if [[ -d "${KELIR_BUILD_DIR}/.git" ]]; then
            git -C "${KELIR_BUILD_DIR}" fetch --tags --quiet origin
        else
            git clone --quiet "${KELIR_REPO_URL}" "${KELIR_BUILD_DIR}"
        fi

        git -C "${KELIR_BUILD_DIR}" checkout --quiet "v${VERSION}"             || die "tag v${VERSION} not found in ${KELIR_REPO_URL}"

        SOURCE_DIR="${KELIR_BUILD_DIR}"
        BUILD_SHA="$(git -C "${SOURCE_DIR}" rev-parse --short HEAD)"
        log "Building from v${VERSION} (${BUILD_SHA})"
    fi

    docker build         -f "${SOURCE_DIR}/deploy/docker/backend.Dockerfile"         --build-arg "KELIR_BUILD_SHA=${BUILD_SHA}"         -t "kelir-backend:${VERSION}"         "${SOURCE_DIR}/kelir-backend"

    docker build         -f "${SOURCE_DIR}/deploy/docker/frontend.Dockerfile"         --build-arg "KELIR_BUILD_SHA=${BUILD_SHA}"         -t "kelir-frontend:${VERSION}"         "${SOURCE_DIR}/kelir-frontend"
fi

# ---------------------------------------------------------------------------
# 3. Deploy
# ---------------------------------------------------------------------------
#
# Migrations run inside the backend on start, against the host's PostgreSQL.
# Back up first: a migration that fails halfway is exactly when yesterday's dump
# is not good enough.

#
# **No unit, no backup, said out loud** (#778). The local deployment has no
# timer, and a host provisioned without one has nothing to run; both go on,
# and neither is silent about it.

if [[ -n "${backup_unit}" ]]; then
    log "Taking a pre-deploy backup"
    sudo systemctl start kelir-backup || die "pre-deploy backup failed — not deploying"
else
    printf '\033[1;33mwarning:\033[0m no kelir-backup unit is installed, so no pre-deploy backup is taken\n' >&2
fi

log "Starting ${VERSION}"
cd "${KELIR_APP_DIR}"

# Exported, not scoped to the up command: every later compose invocation
# interpolates it too, including the log dump on the failure path below. A
# diagnostic that fails when it is needed is worse than no diagnostic.
export KELIR_VERSION="${VERSION}"

docker compose "${compose_files[@]}" up -d --remove-orphans

# ---------------------------------------------------------------------------
# 3b. Every service the compose file declares is in the state it should be in
# ---------------------------------------------------------------------------
#
# **A deployment that cannot be reached must not exit 0** (#361). `v0.6.0`'s
# release ran this script on a host where another container held the published
# port; Caddy could not bind, the rest of the stack came up, and the run was
# reported as a success.
#
# `set -e` and the smoke test below both look like they cover that, and
# measured on 2026-09-07 they nearly do: `docker compose up -d` exits **1** when
# a published port is already allocated, so the line above aborts. What neither
# covers is the case that makes the smoke test lie — **something else answering
# on the address**. `KELIR_PUBLIC_URL` is an address, not a container, so a
# previous deployment of the same version still listening on that port satisfies
# every assertion below it: `/health/ready`, the version, the environment.
#
# So this asks the compose project about its own containers instead. A service
# that is not running — or a one-shot that exited non-zero — fails the deploy
# here, naming itself, rather than being inferred from a curl that reached
# somebody else.
#
# One-shot services are expected to exit: `minio-init` creates the bucket and
# ends by checking it. `exited (0)` is a pass for those and a failure for
# anything else, which is the same distinction `service_completed_successfully`
# makes one layer down (#359).

log "Checking every service came up"

unhealthy=""
while read -r service state exit_code; do
    [[ -n "${service}" ]] || continue

    case "${state}" in
        running)
            ;;
        exited)
            [[ "${exit_code}" == "0" ]] \
                || unhealthy="${unhealthy}
  ${service}: exited (${exit_code})"
            ;;
        *)
            unhealthy="${unhealthy}
  ${service}: ${state}"
            ;;
    esac
done < <(docker compose "${compose_files[@]}" ps -a --format '{{.Service}} {{.State}} {{.ExitCode}}')

if [[ -n "${unhealthy}" ]]; then
    printf '\033[1;31merror:\033[0m the stack is not up. Services not in a good state:%s\n' \
        "${unhealthy}" >&2
    printf '\nRecent logs:\n' >&2
    docker compose "${compose_files[@]}" logs --tail 20 >&2
    exit 1
fi


# ---------------------------------------------------------------------------
# 4. Smoke test (release process §4 step 7)
# ---------------------------------------------------------------------------

log "Waiting for the backend to report ready"

ready=""
for _ in $(seq 1 30); do
    if curl -fsS --max-time 5 "${KELIR_PUBLIC_URL}/health/ready" >/dev/null 2>&1; then
        ready=1
        break
    fi
    sleep 5
done

[[ -n "${ready}" ]] || {
    printf '\033[1;31merror:\033[0m readiness never came up. Recent backend logs:\n' >&2
    docker compose "${compose_files[@]}" logs --tail 40 backend >&2
    exit 1
}

log "Smoke test"

for path in /health /health/live /health/ready; do
    printf '  %-16s ' "${path}"
    curl -fsS --max-time 5 "${KELIR_PUBLIC_URL}${path}" || die "${path} failed"
    printf '\n'
done

printf '  %-16s ' "/version"
version_body="$(curl -fsS --max-time 5 "${KELIR_PUBLIC_URL}/version")"
printf '%s\n' "${version_body}"

reported="$(json_field "${version_body}" version)"
[[ "${reported}" == "${VERSION}" ]] \
    || die "/version reports ${reported}, expected ${VERSION} — the wrong image is running"

expected_env="${KELIR_EXPECTED_ENV:-staging}"
environment="$(json_field "${version_body}" environment)"
[[ "${environment}" == "${expected_env}" ]] \
    || die "/version reports environment ${environment}, expected ${expected_env}"

# **The other artefact** (#362). `/version` identifies the backend; until this
# existed nothing identified the frontend, so a step whose whole content is
# *the expected version and SHA* was run against one image of the two — and
# `kelir-frontend:0.6.0` shipped byte-identical to `0.6.0-rc` with nobody able
# to tell. `/version.json` is a static asset of the bundle, which Caddy serves
# ahead of the SPA fallback.
#
# **An image older than the assertion is *unknown*, not *wrong*** (#440). The
# path the Caddyfile gives an unmatched request is `/index.html`, so a frontend
# built before #362 answers `/version.json` with `200 text/html` and the whole
# single-page document. Read as JSON that carries no version, and compared as a
# version, it reported the right image as the wrong one — so the first operator
# to follow the rollback command this script prints at the bottom got
#
#     error: the frontend reports , expected 0.6.0 — the wrong image is serving
#
# on a rollback whose stack was up and answering ([record 07](../../projects/releases/07.%20Release%20v0.7.0.md),
# *The failure this row asks to be recorded*). A rollback is run when something
# is already wrong, and being told a working one failed is the worst possible
# moment to be told it.
#
# **The fix is a third outcome rather than a weaker assertion.** The check now
# separates *this bundle says it is a different release* from *this bundle
# cannot say which release it is*, and only the second is excused — for images
# below the floor named below, where it is the expected answer rather than a
# symptom. A version that is present and different still fails at any version,
# which is the whole of what #362 bought.
#
# The floor is the first release whose frontend emits the file. #367 added it
# on 2026-09-07 and `v0.7.0` is the first release tagged after that, so every
# frontend image before `0.7.0` serves the fallback and none of them can be
# told apart by this check — which is stated here rather than discovered again.
frontend_version_json_since='0.7.0'

printf '  %-16s ' "/version.json"

# `-f` is deliberately absent and the status code read instead: the three
# answers this has to tell apart are not distinguishable from a body alone, and
# `curl -f` collapses two of them into one exit code. The trailing `-w` line is
# stripped back off below.
frontend_response="$(curl -sS --max-time 5 -w '\n%{http_code} %{content_type}' \
    "${KELIR_PUBLIC_URL}/version.json")" \
    || die "/version.json could not be fetched from ${KELIR_PUBLIC_URL} — the frontend is not answering"

frontend_meta="$(printf '%s' "${frontend_response}" | tail -1)"
frontend_status="${frontend_meta%% *}"
frontend_type="${frontend_meta#* }"
frontend_body="$(printf '%s' "${frontend_response}" | sed '$d')"

printf '%s\n' "${frontend_body}"

frontend_version="$(json_field "${frontend_body}" version)"

if [[ "${frontend_status}" != 2[0-9][0-9] ]]; then
    # Not even the fallback answered. The Caddyfile sends every unmatched path
    # to `/index.html`, so there is no frontend image at all for which this is
    # the normal reply.
    die "/version.json answered ${frontend_status} — the frontend is not serving its bundle"

elif [[ -n "${frontend_version}" ]]; then
    # The bundle named itself. **This branch is not gated by the floor**: an
    # answer that is present and different is a wrong image whatever version
    # was asked for, and excusing it below the floor would drop the assertion
    # instead of narrowing it.
    [[ "${frontend_version}" == "${VERSION}" ]] \
        || die "the frontend reports ${frontend_version}, expected ${VERSION} — the wrong image is serving"

elif version_precedes "${VERSION}" "${frontend_version_json_since}"; then
    # Unknown, and expected to be: this release predates the file. Said out
    # loud rather than passed over, because what the deploy is proceeding
    # without is a real check — the backend's identity is confirmed above and
    # the frontend's is not.
    printf '\033[1;33mwarning:\033[0m the frontend does not identify itself and %s predates %s, so this is expected:\n' \
        "${VERSION}" "${frontend_version_json_since}" >&2
    printf '  /version.json answered %s %s — Caddy'"'"'s single-page fallback, not the asset (#362, #440).\n' \
        "${frontend_status}" "${frontend_type}" >&2
    printf '  The frontend image is unverified on this deploy. The backend is not: /version reports %s above.\n' \
        "${VERSION}" >&2

else
    # Unknown, and not expected to be: this release should emit the file. The
    # most likely cause is the one #362 was filed for — an older frontend image
    # serving under a newer version's name.
    die "/version.json carries no version, and ${VERSION} is not older than ${frontend_version_json_since}, whose bundle emits one — answered ${frontend_status} ${frontend_type}, which is the single-page fallback; an older frontend image is serving"
fi

# **The bundle's caching** (#771; `check_bundle_caching` above says what is
# read and why).
#
# **No version floor, unlike `/version.json` above.** That check reads a file
# the image carries, so an image from before the file cannot pass it. These
# rules are not in the image: the frontend image adds only the built site to
# Caddy's, and the compose file mounts `./Caddyfile` from this directory over
# the base image's default one. So the rules arrive with this script, and an
# image from before #771 — a rollback target included — is served with them.
# What the check needs from the image is a document naming a file under
# `/assets/`, and every Kelir bundle has been Vite's, which names them there
# by hash.
check_bundle_caching "${KELIR_PUBLIC_URL}"

# **The login form's one unauthenticated read** (#883; `check_deployment_route`
# above). Like the caching rules, the matcher arrives with the Caddyfile and
# not with an image, so no version floor applies.
check_deployment_route "${KELIR_PUBLIC_URL}"

# The harness command, as this stack needs it (#593). With an overlay layered,
# one flow needs the upstream's token; without one, that flow has nothing to
# call, and saying so here is cheaper than a flow somebody wonders about later.
if [[ "${#compose_files[@]}" -gt 2 ]]; then
    harness_command="KELIR_E2E_BASE_URL=${KELIR_PUBLIC_URL} KELIR_E2E_PASSWORD=... \\
    KELIR_E2E_UPSTREAM_TOKEN=... npm test"
    harness_note="KELIR_E2E_UPSTREAM_TOKEN is the token this stack was brought up with."
else
    harness_command="KELIR_E2E_BASE_URL=${KELIR_PUBLIC_URL} KELIR_E2E_PASSWORD=... npm test"
    harness_note="One flow, an integration test call that is answered, needs the stack
brought up with KELIR_COMPOSE_OVERLAY=docker-compose.e2e.yml. Without it that
flow is skipped, and the report says so (e2e/README.md)."
fi

cat <<EOF

$(printf '\033[1;32m==> %s is live at %s\033[0m' "${VERSION}" "${KELIR_PUBLIC_URL}")

Sign-in is covered by the browser harness — run it against this address rather
than repeating the flow yourself (release process §4 step 7):

  cd e2e && npm ci
  ${harness_command}

${harness_note}

Still to verify by hand, as each phase delivers it:
  document submission · one workflow approval

Rollback:
  ./deploy.sh <previous-version>

EOF
