//! `deploy.sh`'s `check_deployment_route` passes only a 2xx JSON answer with
//! a boolean `multiTenant`, and names the status and type of anything else
//! ([#883](https://github.com/sujanto-gaws/kelir/issues/883), FR-IDM-009).
//!
//! **Catches:** a check that accepts `text/html` or any type at all, that
//! takes a string `"true"` or a missing field for a boolean, that lets a
//! non-2xx through, that reads another path, or that fetches with `curl -f`,
//! which turns a 404 into "could not be fetched" and hides the status the
//! message must name. Each was a surviving mutant of the check in
//! `test-engineer`'s campaign on 2026-12-11: CI runs the check only through
//! `deploy-local.sh`, against a stack that answers JSON, so nothing there
//! sees it refuse.
//! **Does not catch:** what a real Caddy answers; `deploy-local.sh` reads
//! that in CI, and `caddy_proxies_every_root_route.rs` holds the matcher.
//!
//! **How.** The function is cut from `deploy.sh` from its `() {` line to the
//! first `}` at the start of a line, and run in bash with `curl` and `die`
//! replaced by shell functions. The fake `curl` answers the canned status,
//! type and body for `<base>/deployment`, answers the single-page document
//! for any other URL, as the pre-#883 edge did, and honours `-f` as curl does:
//! a status of 400 or more exits 22 with no output.

#![cfg(unix)]

use std::{path::PathBuf, process::Stdio};

const BASE: &str = "http://edge.test";

fn check_deployment_route() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../deploy/staging/deploy.sh");
    let script = std::fs::read_to_string(&path).expect("deploy.sh reads");
    let start = script
        .find("\ncheck_deployment_route() {\n")
        .expect("deploy.sh defines check_deployment_route: the check moved or went")
        + 1;
    let end = script[start..]
        .find("\n}\n")
        .expect("check_deployment_route's body closes")
        + start
        + 3;
    script[start..end].to_string()
}

/// Runs the check against a fake edge answering `status`, `content_type` and
/// `body` at `/deployment`. Returns whether it passed, and what it printed.
fn run(status: u16, content_type: &str, body: &str) -> (bool, String) {
    let harness = format!(
        r#"
die() {{ printf 'DIE: %s\n' "$*" >&2; exit 1; }}
curl() {{
    local fail=0 arg url status="$FAKE_STATUS" type="$FAKE_TYPE" body="$FAKE_BODY"
    for arg in "$@"; do
        [[ ( "$arg" == -[!-]* && "$arg" == *f* ) || "$arg" == --fail* ]] && fail=1
        url="$arg"
    done
    if [[ "$url" != "{BASE}/deployment" ]]; then
        status=200 type='text/html; charset=utf-8' body='<!doctype html><html></html>'
    fi
    if (( fail && status >= 400 )); then
        printf 'curl: (22) The requested URL returned error: %s\n' "$status" >&2
        return 22
    fi
    printf '%s\n%s %s' "$body" "$status" "$type"
}}
KELIR_APP_DIR=/opt/kelir
{function}
check_deployment_route {BASE}
"#,
        function = check_deployment_route()
    );
    let output = std::process::Command::new("bash")
        .arg("-c")
        .arg(harness)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("LC_ALL", "C.UTF-8")
        .env("FAKE_STATUS", status.to_string())
        .env("FAKE_TYPE", content_type)
        .env("FAKE_BODY", body)
        .stdin(Stdio::null())
        .output()
        .expect("bash runs");
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), printed)
}

#[test]
fn a_json_answer_with_a_boolean_multi_tenant_passes() {
    for (content_type, body) in [
        ("application/json", r#"{"multiTenant":true}"#),
        (
            "application/json; charset=utf-8",
            r#"{"multiTenant": false}"#,
        ),
        ("application/json", r#"{"multiTenant":false,"other":1}"#),
    ] {
        let (passed, printed) = run(200, content_type, body);
        assert!(passed, "{content_type} {body} was refused:\n{printed}");
    }
}

#[test]
fn anything_else_is_refused_naming_its_status_and_type() {
    for (status, content_type, body, named) in [
        // The pre-#883 edge: the single-page document.
        (
            200,
            "text/html; charset=utf-8",
            "<!doctype html><html></html>",
            "200 text/html",
        ),
        // The right body under the wrong type: the type is read, not assumed.
        (200, "text/html", r#"{"multiTenant":true}"#, "200 text/html"),
        (
            200,
            "text/plain",
            r#"{"multiTenant":true}"#,
            "200 text/plain",
        ),
        // JSON, but no boolean.
        (
            200,
            "application/json",
            r#"{"multiTenant":"true"}"#,
            "200 application/json",
        ),
        (
            200,
            "application/json",
            r#"{"multiTenant":null}"#,
            "200 application/json",
        ),
        (
            200,
            "application/json",
            r#"{"tenant":true}"#,
            "200 application/json",
        ),
        // Not a 2xx, whatever the body: named, which `curl -f` would hide.
        (
            404,
            "application/json",
            r#"{"multiTenant":true}"#,
            "404 application/json",
        ),
        (502, "text/plain", "bad gateway", "502 text/plain"),
    ] {
        let (passed, printed) = run(status, content_type, body);
        assert!(
            !passed,
            "{status} {content_type} {body} passed the check:\n{printed}"
        );
        let expected = format!("DIE: /deployment answered {named}");
        assert!(
            printed.contains(&expected) && printed.contains("predates #883"),
            "{status} {content_type} {body}: the failure does not say `{expected}` and that \
             the Caddyfile predates #883:\n{printed}"
        );
    }
}
