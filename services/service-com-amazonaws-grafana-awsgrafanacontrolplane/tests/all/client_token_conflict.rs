// SPDX-License-Identifier: CC0-1.0

//! WHAT A `CreateWorkspace` `clientToken` NAMES, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! THE RULE UNDER TEST: `CreateWorkspace` is `@idempotent` and its `clientToken` is
//! `@idempotencyToken` (`smithy_query(query="operation",operation="CreateWorkspace")`), so a
//! token is the caller's name for ONE create:
//!
//! * presented again with the SAME parameters it is a retry of that create, answered with
//!   the workspace it already made rather than with a second one;
//! * presented with DIFFERENT parameters it asks for a different create under a name already
//!   spoken for, which is refused HTTP 409 `ConflictException` with the fixed sentence
//!   `Duplicate request for workspace`, mints nothing and leaves the workspace the token
//!   already names exactly as it was;
//! * a create carrying NO token names nothing, so two such creates mint two workspaces.
//!
//! The tables span what the rule generalises over: WHICH parameter the replay changed (the
//! name, the description, the account access type with the units it needs, the permission
//! type with the role it needs, the authentication providers, a tag's value, a tag key, the
//! Grafana version, the address type, one member added and one taken away), and the forms a
//! token itself takes (both published bounds of `ClientToken`'s own `@pattern`).

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The modelled refusal of a token already bound to another request, and the status its
/// shape declares (`smithy_query(query="shape",shape="ConflictException")` -> `@httpError`
/// 409).
const CONFLICT_EXCEPTION: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The sentence that refusal states: FIXED text, with no variable part — spelled out here
/// rather than imported, so a wrong wording in the implementation fails.
const DUPLICATE_REQUEST: &str = "Duplicate request for workspace";

/// The status an accepted create answers (`CreateWorkspace` is `@http(code: 202)`).
const ACCEPTED_STATUS: u16 = 202;

/// The published bounds of `ClientToken`'s own `@pattern("^[!-~]{1,64}$")`: the shortest and
/// the longest token the member admits, each built from printable ASCII.
const SHORTEST_TOKEN: &str = "!";
const LONGEST_TOKEN_LENGTH: usize = 64;

/// The IAM role a `CUSTOMER_MANAGED` create names: `IamRoleArn` is modelled only
/// `@length(min: 1, max: 2048)`, so any role ARN serves.
const ROLE: &str = "arn:aws:iam::000000000000:role/GrafanaFixture";

/// An organizational unit id, for the creates whose `accountAccessType` is `ORGANIZATION`.
const ORGANIZATIONAL_UNIT: &str = "ou-1234-abcdefgh";

/// How long a case waits for the clock to settle a workspace, and how often it looks again.
/// Nothing asserts on how long it actually took.
const CLOCK_DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn longest_token() -> String {
    "~".repeat(LONGEST_TOKEN_LENGTH)
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The workspace id the answer carries, if it carries one.
    fn workspace_id(&self) -> Option<String> {
        self.body["workspace"]["id"].as_str().map(str::to_string)
    }
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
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
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answer { status, body }
}

async fn create(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "POST", "/workspaces", Some(request)).await
}

/// How many workspaces the account holds, read through `ListWorkspaces` — the store itself,
/// so a refused replay is shown to have minted nothing.
async fn workspace_count(router: &MultiServiceRouter) -> usize {
    let listed = call(router, "GET", "/workspaces", None).await;
    assert_eq!(
        listed.status, 200,
        "the listing must answer HTTP 200, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["workspaces"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// The create every row replays, carrying `token`.
fn first_create(token: &str) -> Value {
    json!({
        "accountAccessType": "CURRENT_ACCOUNT",
        "permissionType": "CUSTOMER_MANAGED",
        "authenticationProviders": ["SAML"],
        "workspaceRoleArn": ROLE,
        "workspaceName": "observability",
        "tags": {"team": "observability"},
        "clientToken": token,
    })
}

/// The replays whose parameters DIFFER from [`first_create`]'s, each as the patch it applies
/// to that request: the member it sets, or `Value::Null` for one it takes away.
fn differing_replays() -> Vec<(&'static str, Vec<(&'static str, Value)>)> {
    vec![
        (
            "a different workspace name",
            vec![("workspaceName", json!("observability-renamed"))],
        ),
        (
            "the workspace name taken away",
            vec![("workspaceName", Value::Null)],
        ),
        (
            "a description the first create did not carry",
            vec![("workspaceDescription", json!("the renamed workspace"))],
        ),
        (
            "another account access type, with the units it needs",
            vec![
                ("accountAccessType", json!("ORGANIZATION")),
                ("workspaceOrganizationalUnits", json!([ORGANIZATIONAL_UNIT])),
            ],
        ),
        (
            "another permission type, where the role is then not required",
            vec![("permissionType", json!("SERVICE_MANAGED"))],
        ),
        (
            "another authentication provider",
            vec![("authenticationProviders", json!(["AWS_SSO"]))],
        ),
        (
            "one more authentication provider",
            vec![("authenticationProviders", json!(["SAML", "AWS_SSO"]))],
        ),
        (
            "another value under the same tag key",
            vec![("tags", json!({"team": "reporting"}))],
        ),
        (
            "another tag key",
            vec![("tags", json!({"squad": "observability"}))],
        ),
        ("the tags taken away", vec![("tags", Value::Null)]),
        (
            "a pinned Grafana version the first create did not carry",
            vec![("grafanaVersion", json!("9.4"))],
        ),
        (
            "an address type the first create did not carry",
            vec![("ipAddressType", json!("DualStack"))],
        ),
        (
            "another workspace role",
            vec![("workspaceRoleArn", json!("arn:aws:iam::000000000000:role/Other"))],
        ),
    ]
}

/// `first_create(token)` with `patch` applied: a member set, or taken away for a `Null`.
fn replayed_with(token: &str, patch: &[(&'static str, Value)]) -> Value {
    let mut request = first_create(token);
    let members = request
        .as_object_mut()
        .expect("a create request is a JSON object");
    for (member, value) in patch {
        if value.is_null() {
            members.remove(*member);
        } else {
            members.insert((*member).to_string(), value.clone());
        }
    }
    request
}

/// THE RULE on a replay that changed something: refused 409 with the fixed sentence, minting
/// nothing and leaving the workspace the token already names as it was.
#[tokio::test]
async fn a_client_token_replayed_with_other_parameters_is_a_conflict() {
    for token in [SHORTEST_TOKEN.to_string(), longest_token()] {
        for (case, patch) in differing_replays() {
            let case = format!("{case} under a {}-character token", token.chars().count());
            let router = emulator();

            let created = create(&router, first_create(&token)).await;
            assert_eq!(
                created.status, ACCEPTED_STATUS,
                "case {case:?}: the first create must be accepted, got {} with {:?}",
                created.status, created.body
            );
            let id = created
                .workspace_id()
                .unwrap_or_else(|| panic!("case {case:?}: the create must answer an id"));
            let before = call(&router, "GET", &format!("/workspaces/{id}"), None).await;

            // The replay the token is NOT a name for: it is refused, and the refusal states
            // the one sentence this service words it in.
            let refused = create(&router, replayed_with(&token, &patch)).await;
            assert_eq!(
                refused.status, CONFLICT_STATUS,
                "case {case:?}: expected HTTP {CONFLICT_STATUS}, got {} with {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                CONFLICT_EXCEPTION,
                "case {case:?}: expected {CONFLICT_EXCEPTION}, got {:?}",
                refused.body
            );
            assert_eq!(
                refused.message(),
                DUPLICATE_REQUEST,
                "case {case:?}: expected the service's own fixed sentence, got {:?}",
                refused.message()
            );

            // Nothing was minted, and the workspace the token names is untouched.
            let held = workspace_count(&router).await;
            assert_eq!(
                held, 1,
                "case {case:?}: a refused replay must mint nothing, the account holds {held} \
                 workspaces"
            );
            let after = call(&router, "GET", &format!("/workspaces/{id}"), None).await;
            assert_eq!(
                after.body["workspace"]["name"], before.body["workspace"]["name"],
                "case {case:?}: a refused replay must leave the stored record untouched, got \
                 {:?}",
                after.body
            );

            // And the token still names the first workspace: an IDENTICAL replay is served
            // with it.
            let retried = create(&router, first_create(&token)).await;
            assert_eq!(
                retried.status, ACCEPTED_STATUS,
                "case {case:?}: an identical retry must still be served, got {} with {:?}",
                retried.status, retried.body
            );
            assert_eq!(
                retried.workspace_id(),
                Some(id.clone()),
                "case {case:?}: the token must still name the first workspace, got {:?}",
                retried.body
            );
        }
    }
}

/// THE OTHER SIDE: an identical retry answers with the workspace the token already made
/// rather than minting a second one, whatever the workspace's lifecycle status by then — and
/// a create carrying no token names nothing, so two such creates mint two workspaces.
#[tokio::test]
async fn an_identical_retry_answers_with_the_workspace_the_token_already_made() {
    let router = emulator();
    let token = "retry-after-a-timeout";

    let created = create(&router, first_create(token)).await;
    assert_eq!(
        created.status, ACCEPTED_STATUS,
        "the first create must be accepted, got {} with {:?}",
        created.status, created.body
    );
    let id = created.workspace_id().expect("the create answers an id");

    // A retry while the create is still in flight, and one after the clock has settled the
    // workspace: both name the same workspace.
    let early = create(&router, first_create(token)).await;
    assert_eq!(
        early.workspace_id(),
        Some(id.clone()),
        "a retry must answer with the workspace the token already made, got {:?}",
        early.body
    );

    // Look again until the workspace reports ACTIVE — the status the clock owes it — rather
    // than waiting a span of time.
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = call(&router, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"].as_str() == Some("ACTIVE") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the workspace never reached ACTIVE, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let settled = create(&router, first_create(token)).await;
    assert_eq!(
        settled.workspace_id(),
        Some(id.clone()),
        "a retry after the workspace settled must still name it, got {:?}",
        settled.body
    );
    assert_eq!(
        settled.body["workspace"]["status"].as_str(),
        Some("ACTIVE"),
        "the retry must report the workspace as it stands, got {:?}",
        settled.body
    );
    assert_eq!(
        workspace_count(&router).await,
        1,
        "a retried create must mint no second workspace"
    );

    // A create carrying NO token names nothing, so two of them are two workspaces.
    let mut untokened = first_create(token);
    untokened
        .as_object_mut()
        .expect("a create request is a JSON object")
        .remove("clientToken");
    let first = create(&router, untokened.clone()).await;
    let second = create(&router, untokened).await;
    assert_ne!(
        first.workspace_id(),
        second.workspace_id(),
        "a create carrying no token names nothing, so two of them mint two workspaces, got \
         {:?} and {:?}",
        first.body,
        second.body
    );
    assert_eq!(
        workspace_count(&router).await,
        3,
        "the account must hold the workspace the token named and the two untokened ones"
    );
}
