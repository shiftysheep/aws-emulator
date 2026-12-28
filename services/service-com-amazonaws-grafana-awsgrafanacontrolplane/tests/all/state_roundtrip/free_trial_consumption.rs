// SPDX-License-Identifier: CC0-1.0

//! What a workspace reports about a Grafana Enterprise free trial, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! THE RULE UNDER TEST: Amazon Managed Grafana workspaces no longer support Grafana
//! Enterprise free trials, so no call puts one on a workspace: every projection of every
//! workspace reports `freeTrialConsumed` as `false` ("whether this workspace has already
//! fully used its free trial for Grafana Enterprise" — nothing has used one) and reports no
//! `freeTrialExpiration` at all ("if this workspace is currently in the free trial period
//! for Grafana Enterprise, this value specifies when that free trial ends" — no workspace is
//! in one), whatever licence it holds and however it got there. Reading a workspace does not
//! change that pair, and no licence call ever does.
//! Source: `smithy_query(query="doc",shape="WorkspaceDescription",member="freeTrialConsumed")`
//! and the same for `freeTrialExpiration` and `licenseType`.
//!
//! The table spans what the rule generalises over: every licence state a workspace can
//! reach through the API — created and holding none, holding the full enterprise licence,
//! holding it under a second token, and holding none again after the licence was removed —
//! and each row is read back through more than one projection of the workspace, so the pair
//! is asserted wherever a workspace is published rather than on one operation.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::LIFECYCLE_TRANSITION;
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The `LicenseType` value this service still supports.
/// Source: `smithy_query(query="shape",shape="LicenseType")`.
const ENTERPRISE: &str = "ENTERPRISE";

/// Grafana Labs tokens well within `GrafanaToken`'s published length bounds
/// (`@length(min: 1, max: 36)`), so a licence call that must WRITE can name one the
/// workspace does not already hold. Source:
/// `smithy_query(query="operation",operation="AssociateLicense")`.
const FIRST_GRAFANA_TOKEN: &str = "glc-workspace-token-0011";
const SECOND_GRAFANA_TOKEN: &str = "glc-workspace-token-0012";

/// How long a case waits for a status the clock owes a workspace before giving up, and how
/// often it looks again. Nothing asserts on how long it actually took.
const CLOCK_DEADLINE: Duration = LIFECYCLE_TRANSITION.saturating_mul(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator under test: the router a client talks to, beside the one shared engine its
/// handlers write through.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The `workspace` member a workspace operation answers with.
    fn workspace(&self) -> &Value {
        &self.body["workspace"]
    }

    /// That workspace's reported `freeTrialConsumed`.
    fn free_trial_consumed(&self) -> Option<bool> {
        self.workspace()["freeTrialConsumed"].as_bool()
    }

    /// That workspace's reported `freeTrialExpiration`, in epoch seconds.
    fn free_trial_expiration(&self) -> Option<f64> {
        self.workspace()["freeTrialExpiration"].as_f64()
    }

    /// That workspace's reported `licenseType`, or `None` when it holds no licence.
    fn license_type(&self) -> Option<String> {
        self.workspace()["licenseType"].as_str().map(str::to_string)
    }

    /// That workspace's reported `status`.
    fn workspace_status(&self) -> &str {
        self.workspace()["status"].as_str().unwrap_or_default()
    }
}

async fn control(emulator: &Emulator, method: &str, uri: &str, body: Option<Value>) -> Answer {
    control_with_headers(emulator, method, uri, body, &[]).await
}

/// Like [`control`], carrying the extra `headers` an operation's `@httpHeader` members
/// travel in.
async fn control_with_headers(
    emulator: &Emulator,
    method: &str,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "grafana.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A workspace created through the API, which each case puts into the licence state it is
/// about. It reports no trial of its own: a workspace is created having used none.
async fn new_workspace(emulator: &Emulator) -> String {
    let created = control(
        emulator,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "CUSTOMER_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
            "workspaceRoleArn": "arn:aws:iam::000000000000:role/GrafanaFixture",
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the workspace this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
    assert_eq!(
        (created.free_trial_consumed(), created.free_trial_expiration()),
        (Some(false), None),
        "a workspace that has never been given a free trial cannot report one as used up \
         or report when one ends, got {:?}",
        created.body
    );
    created.workspace()["id"]
        .as_str()
        .expect("CreateWorkspace answers an id")
        .to_string()
}

async fn describe(emulator: &Emulator, id: &str) -> Answer {
    control(emulator, "GET", &format!("/workspaces/{id}"), None).await
}

/// `AssociateLicense` on `id` for the licence `license_type`, carrying `grafana_token` in the
/// modelled `Grafana-Token` header when the case names one.
async fn associate(
    emulator: &Emulator,
    id: &str,
    license_type: &str,
    grafana_token: Option<&str>,
) -> Answer {
    let headers: Vec<(&str, &str)> = grafana_token
        .map(|token| vec![("grafana-token", token)])
        .unwrap_or_default();
    control_with_headers(
        emulator,
        "POST",
        &format!("/workspaces/{id}/licenses/{license_type}"),
        None,
        &headers,
    )
    .await
}

/// `DisassociateLicense` on `id` for the licence `license_type`.
async fn disassociate(emulator: &Emulator, id: &str, license_type: &str) -> Answer {
    control(
        emulator,
        "DELETE",
        &format!("/workspaces/{id}/licenses/{license_type}"),
        None,
    )
    .await
}

/// `UpdateWorkspace` on `id`, which answers a `WorkspaceDescription` of its own: a SECOND
/// projection of the same workspace, so a case can read the trial pair off an operation that
/// is not the describe.
async fn update_description(emulator: &Emulator, id: &str, description: &str) -> Answer {
    control(
        emulator,
        "PUT",
        &format!("/workspaces/{id}"),
        Some(json!({"workspaceDescription": description})),
    )
    .await
}

/// Look again at the workspace `id` until it reports `status`, or the deadline passes.
async fn await_status(emulator: &Emulator, id: &str, status: &str) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = describe(emulator, id).await;
        if described.workspace_status() == status {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "workspace {id} never reached {status}, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The licence state the workspace a row starts from is in, and how it got there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LicenseState {
    /// Created and never given a licence.
    None,
    /// Holding the full enterprise licence.
    FullLicense,
    /// Holding the full enterprise licence, re-associated under a second token.
    FullLicenseRetokened,
    /// Holding none again, the full licence having been removed.
    FullLicenseRemoved,
}

/// One row of the table: a licence state the workspace can reach, and the licence it holds
/// there. What it reports about a free trial is the same in every row, which is the rule.
struct TrialRow {
    case: &'static str,
    state: LicenseState,
    /// The licence the workspace holds in this state.
    license: Option<&'static str>,
}

fn trial_rows() -> Vec<TrialRow> {
    vec![
        TrialRow {
            case: "a workspace that was never given a licence",
            state: LicenseState::None,
            license: None,
        },
        TrialRow {
            case: "a workspace holding the full enterprise licence",
            state: LicenseState::FullLicense,
            license: Some(ENTERPRISE),
        },
        TrialRow {
            case: "a workspace whose licence was re-associated under another token",
            state: LicenseState::FullLicenseRetokened,
            license: Some(ENTERPRISE),
        },
        TrialRow {
            case: "a workspace whose full licence was removed again",
            state: LicenseState::FullLicenseRemoved,
            license: None,
        },
    ]
}

/// Put the workspace `id` into the licence state `state` names, through the operations that
/// reach it.
///
/// A licence call leaves the lifecycle the create started exactly where it was, so these
/// calls need no settled workspace between them and nothing here waits on the clock.
async fn reach_license_state(emulator: &Emulator, id: &str, case: &str, state: LicenseState) {
    let accepted = |answer: &Answer, what: &str| {
        assert_eq!(
            answer.status, 202,
            "case {case:?}: the {what} this case needs must be accepted, got {} with {:?}",
            answer.status, answer.body
        );
    };
    match state {
        LicenseState::None => {}
        LicenseState::FullLicense => {
            let answer = associate(emulator, id, ENTERPRISE, Some(FIRST_GRAFANA_TOKEN)).await;
            accepted(&answer, "full licence");
        }
        LicenseState::FullLicenseRetokened => {
            let answer = associate(emulator, id, ENTERPRISE, Some(FIRST_GRAFANA_TOKEN)).await;
            accepted(&answer, "full licence");
            let again = associate(emulator, id, ENTERPRISE, Some(SECOND_GRAFANA_TOKEN)).await;
            accepted(&again, "re-associated full licence");
        }
        LicenseState::FullLicenseRemoved => {
            let answer = associate(emulator, id, ENTERPRISE, Some(FIRST_GRAFANA_TOKEN)).await;
            accepted(&answer, "full licence");
            let removed = disassociate(emulator, id, ENTERPRISE).await;
            accepted(&removed, "removal of the full licence");
        }
    }
}

/// THE RULE: no workspace is ever in a Grafana Enterprise free trial or has ever used one,
/// so every projection of every workspace reports `freeTrialConsumed` `false` and no
/// `freeTrialExpiration`, in every licence state the workspace can reach — and reading the
/// workspace does not move that pair.
#[tokio::test]
async fn no_workspace_reports_a_free_trial_in_any_license_state() {
    for row in trial_rows() {
        // A fresh store per row: no row can pass on another's write.
        let emulator = emulator();
        let id = new_workspace(&emulator).await;
        reach_license_state(&emulator, &id, row.case, row.state).await;
        // The one wait of the row: `UpdateWorkspace` below refuses a workspace whose
        // lifecycle is still in flight, and the create started one.
        await_status(&emulator, &id, "ACTIVE").await;

        let described = describe(&emulator, &id).await;
        assert_eq!(
            described.license_type().as_deref(),
            row.license,
            "case {:?}: the workspace must hold licenseType {:?}, got {:?}",
            row.case,
            row.license,
            described.body
        );
        assert_eq!(
            described.free_trial_consumed(),
            Some(false),
            "case {:?}: no workspace has used a free trial, so none reports one as fully \
             used, got {:?}",
            row.case,
            described.body
        );
        assert_eq!(
            described.free_trial_expiration(),
            None,
            "case {:?}: no workspace is in a free trial, so none reports when one ends, \
             got {:?}",
            row.case,
            described.body
        );

        // A SECOND projection of the same workspace reports the same pair: the rule belongs
        // to the workspace record, not to one operation.
        let updated = update_description(&emulator, &id, "the trial pair under test").await;
        assert_eq!(
            (
                updated.status,
                updated.free_trial_consumed(),
                updated.free_trial_expiration(),
            ),
            (202, Some(false), None),
            "case {:?}: expected UpdateWorkspace to report the same trial pair as the \
             describe, got {} with {:?}",
            row.case,
            updated.status,
            updated.body
        );

        // A THIRD projection: the summary `ListWorkspaces` pages reports the licence the
        // workspace holds and nothing of a trial.
        let listed = control(&emulator, "GET", "/workspaces", None).await;
        let summary = listed.body["workspaces"]
            .as_array()
            .unwrap_or_else(|| panic!("case {:?}: ListWorkspaces answers a list", row.case))
            .iter()
            .find(|summary| summary["id"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: ListWorkspaces must report the workspace {id}",
                    row.case
                )
            })
            .clone();
        assert_eq!(
            (
                summary["licenseType"].as_str(),
                summary["freeTrialExpiration"].as_f64(),
            ),
            (row.license, None),
            "case {:?}: expected the summary to report the licence and no free trial, \
             got {summary:?}",
            row.case
        );

        // Reading the workspace does not move the pair on: a later read reports it again.
        let read_again = describe(&emulator, &id).await;
        assert_eq!(
            (
                read_again.free_trial_consumed(),
                read_again.free_trial_expiration(),
            ),
            (Some(false), None),
            "case {:?}: expected a later read to report the same trial pair, got {:?}",
            row.case,
            read_again.body
        );
    }
}
