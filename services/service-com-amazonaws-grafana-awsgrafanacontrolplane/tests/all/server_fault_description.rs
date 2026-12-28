// SPDX-License-Identifier: CC0-1.0

//! How this service DESCRIBES a server fault, end to end over HTTP.
//!
//! The rule under test: `InternalServerException$message` is "A description of the error",
//! so the sentence a 500 carries describes the cause that actually stopped the request —
//! each cause this service can hit has its own sentence, and a request the emulator CAN
//! serve describes no fault at all. The two operations that mint a key for their caller
//! are the ones that can fail for either cause (the store, or the credential that could
//! not be minted), so both are driven here through the router: routing,
//! deserialization, the handler, the persisted state and serialization, the same path a
//! client takes.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{ServerFault, WORKSPACE_ACTIVE};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// How long a case waits for a status the clock owes a workspace before giving up, and how
/// often it looks again. Nothing asserts on how long it actually took.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "grafana.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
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

/// Look again at the workspace `id` until it reports `status`, or the deadline passes: the
/// wait for a state the clock owes it, with nothing asserted about how long it took. A
/// workspace whose create is still in flight refuses a change to it, and minting a key on
/// one is such a change.
async fn await_status(router: &MultiServiceRouter, id: &str, status: &str) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = call(router, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"].as_str() == Some(status) {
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

/// A workspace ready to hold keys and service accounts.
async fn workspace(router: &MultiServiceRouter) -> String {
    let created = call(
        router,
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
        "the workspace these cases need must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["workspace"]["id"]
        .as_str()
        .expect("CreateWorkspace answers an id")
        .to_string();
    await_status(router, &id, WORKSPACE_ACTIVE).await;
    id
}

/// The key a minting answer reports: `CreateWorkspaceApiKey` reports it flat, and
/// `CreateWorkspaceServiceAccountToken` under the token it minted.
fn reported_key(answer: &Answer) -> String {
    answer.body["key"]
        .as_str()
        .or_else(|| answer.body["serviceAccountToken"]["key"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// RULE: a request this emulator serves from its own state hands back the minted key and
/// describes no fault, so none of the sentences the modelled server fault is reported with
/// reaches a caller whose request did not hit that fault.
///
/// The rows are the two operations that mint a key, each driven with inputs differing
/// along what the rule generalises over — the name, the role and the lifetime — so the
/// served path is covered rather than one recorded request.
#[tokio::test]
async fn a_served_create_hands_back_its_key_and_describes_no_fault() {
    let router = emulator();
    let workspace_id = workspace(&router).await;

    let account = call(
        &router,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts"),
        Some(json!({"name": "automation", "grafanaRole": "ADMIN"})),
    )
    .await;
    assert_eq!(
        account.status, 200,
        "the service account these cases need must be created, got {} with {:?}",
        account.status, account.body
    );
    let account_id = account.body["id"]
        .as_str()
        .expect("CreateWorkspaceServiceAccount answers an id")
        .to_string();

    // (case, path, request body)
    let cases: Vec<(&str, String, Value)> = vec![
        (
            "an admin API key for an hour",
            format!("/workspaces/{workspace_id}/apikeys"),
            json!({"keyName": "dashboards", "keyRole": "ADMIN", "secondsToLive": 3_600}),
        ),
        (
            "a viewer API key for a second",
            format!("/workspaces/{workspace_id}/apikeys"),
            json!({"keyName": "a", "keyRole": "VIEWER", "secondsToLive": 1}),
        ),
        (
            "a service-account token for a day",
            format!("/workspaces/{workspace_id}/serviceaccounts/{account_id}/tokens"),
            json!({"name": "nightly", "secondsToLive": 86_400}),
        ),
        (
            "a service-account token for thirty days",
            format!("/workspaces/{workspace_id}/serviceaccounts/{account_id}/tokens"),
            json!({"name": "обзор-токен", "secondsToLive": 2_592_000}),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, path, request) in cases {
        let answer = call(&router, "POST", &path, Some(request)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200 from a create the emulator can serve, got {} \
             with {:?}",
            answer.status, answer.body
        );

        let key = reported_key(&answer);
        assert!(
            !key.is_empty(),
            "case {case:?}: a served create must hand back a minted key, got {:?}",
            answer.body
        );
        assert!(
            !minted.contains(&key),
            "case {case:?}: every create must mint its own key, but one was minted twice"
        );
        minted.push(key);

        // No fault stopped this request, so no fault's description may reach the caller.
        let rendered = answer.body.to_string();
        for cause in ServerFault::ALL {
            assert!(
                !rendered.contains(cause.message()),
                "case {case:?}: a served create must describe no fault, but the answer \
                 carries {:?}: {rendered}",
                cause.message()
            );
        }
    }
}
