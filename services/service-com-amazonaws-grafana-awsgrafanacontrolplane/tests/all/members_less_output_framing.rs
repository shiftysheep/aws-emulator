// SPDX-License-Identifier: CC0-1.0

//! What a success whose modelled output structure declares NO MEMBER answers, over HTTP.
//!
//! The rule under test: a success is framed by the STATUS its model gives the operation,
//! not by whether its output structure declares members — an operation whose `@http`
//! success code is defaulted answers `204 No Content` with no body at all, one whose model
//! STATES a success code answers that code, and either way an output structure with no
//! member brings back no member for the caller to read.
//!
//! This model has THREE members-less output structures, which is the whole set this rule
//! covers (`smithy_query(query="digest")` names every operation's output shape and
//! `smithy_query(query="shape",shape="<Shape>")` shows which of them declare no member):
//! `TagResourceResponse` and `UntagResourceResponse`, whose operations leave the success
//! code defaulted, and `UpdateWorkspaceConfigurationResponse`, whose operation states
//! `202`. The successes that DO carry members are the contrast: a stated `202` with a body
//! keeps every byte of it, so the no-content framing is keyed on the status alone.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::LIFECYCLE_TRANSITION;
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service; its region is the region the workspace
/// ARNs below are built for.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The region [`SIGNED_FOR_EU_WEST_1`] signs for.
const REGION: &str = "eu-west-1";

/// The canonical account id every emulated ARN carries, spelled out here rather than
/// imported so a wrong account in the implementation cannot make this test pass.
const ACCOUNT: &str = "000000000000";

/// The status a success answers when its operation's `@http` code is DEFAULTED and its
/// output structure declares no member: there is nothing to parse, so the answer carries no
/// content. `TagResource` and `UntagResource` are this model's two such operations
/// (`smithy_query(query="operation",operation="TagResource,UntagResource")` reports
/// `codeDefaulted`).
const NO_CONTENT_STATUS: u16 = 204;

/// The length such an answer states for the body it does not carry.
const NO_CONTENT_LENGTH: &str = "0";

/// The status `UpdateWorkspaceConfiguration` answers: the code its model STATES
/// (`smithy_query(query="operation",operation="UpdateWorkspaceConfiguration")` reports
/// `"code": 202`), a members-less output notwithstanding.
const ACCEPTED_STATUS: u16 = 202;

/// Two versions this service offers, the later one a workspace running the earlier can be
/// MOVED to, so a case can drive a configuration update that starts version work as well as
/// one that does not. They are the catalogue `ListVersions` publishes; `list_versions` owns
/// that set, and this suite only needs two entries of it.
const EARLIER_GRAFANA_VERSION: &str = "12.4";
const LATER_GRAFANA_VERSION: &str = "13.2";

/// The status a workspace RESTS in: a `WorkspaceStatus` value, spelled out here rather than
/// imported so a wrong status in the implementation cannot make this test pass.
const WORKSPACE_ACTIVE: &str = "ACTIVE";

/// How long a case waits for something the clock owes the store before giving up, and how
/// often it looks again. Nothing asserts on how long it actually took.
const CLOCK_DEADLINE: Duration = LIFECYCLE_TRANSITION.saturating_mul(40);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What one call answered on the wire, unparsed: the status, the length it states for its
/// body and the body bytes themselves — so whatever a renderer wrote is visible.
struct Answer {
    status: u16,
    length: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    /// The body as text, for an assertion message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The body as JSON, or `Value::Null` when the answer carries no body at all.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("the answer is not JSON ({error}): {:?}", self.text()))
    }

    /// Whether the answer brings back NO member: either no body at all, or the empty JSON
    /// object the protocol's serializer renders for a members-less output structure.
    fn carries_no_member(&self) -> bool {
        match self.json() {
            Value::Null => true,
            Value::Object(members) => members.is_empty(),
            _ => false,
        }
    }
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
    let length = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    Answer {
        status,
        length,
        body: response.into_body().to_vec(),
    }
}

/// The URI a tagging call goes to. `resourceArn` is bound to a single, NON-greedy
/// `{resourceArn}` path segment, so a client percent-encodes the ARN's `:` and `/` before
/// putting it in the path — exactly as an AWS SDK does.
fn tags_uri(arn: &str) -> String {
    let encoded: String = arn
        .chars()
        .map(|c| match c {
            ':' => "%3A".to_string(),
            '/' => "%2F".to_string(),
            other => other.to_string(),
        })
        .collect();
    format!("/tags/{encoded}")
}

/// The ARN this emulator gives the workspace `id`.
fn workspace_arn(id: &str) -> String {
    format!("arn:aws:grafana:{REGION}:{ACCOUNT}:/workspaces/{id}")
}

/// Create a workspace running `version`, wait until it rests, and answer its id.
async fn settled_workspace(router: &MultiServiceRouter, version: &str) -> String {
    let created = call(
        router,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "CUSTOMER_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
            "workspaceRoleArn": "arn:aws:iam::000000000000:role/GrafanaFixture",
            "grafanaVersion": version,
        })),
    )
    .await;
    assert_eq!(
        created.status,
        ACCEPTED_STATUS,
        "the fixture create must be accepted, got {} with {:?}",
        created.status,
        created.text()
    );
    let id = created.json()["workspace"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWorkspace must answer an id: {:?}", created.text()))
        .to_string();
    await_active(router, &id).await;
    id
}

/// Look again at the workspace `id` until it reports it rests, or the deadline passes: the
/// wait for a state the clock owes it, with nothing asserted about how long it took.
///
/// A change to a workspace whose previous accepted change is still in flight is refused
/// with `ConflictException`, so a case driving one change after another waits for the
/// record to settle first — exactly as a client has to.
async fn await_active(router: &MultiServiceRouter, id: &str) {
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = call(router, "GET", &format!("/workspaces/{id}"), None).await;
        if described.json()["workspace"]["status"].as_str() == Some(WORKSPACE_ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "workspace {id} never reached {WORKSPACE_ACTIVE}, last read {} with {:?}",
            described.status,
            described.text()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every operation of this model whose output structure declares no member answers the
/// status its model gives it and brings back no member, and the two whose code is defaulted
/// carry no body at all.
///
/// The rows span the whole census rather than one call: both defaulted-code tag mutations
/// (the POST and the DELETE, on a resource that does and does not carry the keys named),
/// and the stated-code configuration update, both when it only replaces the document and
/// when it also moves the workspace's Grafana version — the answer is the same for all of
/// them, which is the point.
#[tokio::test]
async fn a_members_less_success_is_framed_by_its_status() {
    let router = emulator();
    let id = settled_workspace(&router, EARLIER_GRAFANA_VERSION).await;
    let arn = workspace_arn(&id);
    let tags = tags_uri(&arn);

    // (case, method, uri, request body, the status the model gives this success)
    let cases: Vec<(&str, &str, String, Option<Value>, u16)> = vec![
        (
            "TagResource writing a new key",
            "POST",
            tags.clone(),
            Some(json!({"tags": {"env": "dev"}})),
            NO_CONTENT_STATUS,
        ),
        (
            "TagResource overwriting a carried key",
            "POST",
            tags.clone(),
            Some(json!({"tags": {"env": "prod", "team": "observability"}})),
            NO_CONTENT_STATUS,
        ),
        (
            "UntagResource removing a carried key",
            "DELETE",
            format!("{tags}?tagKeys=team"),
            None,
            NO_CONTENT_STATUS,
        ),
        (
            "UntagResource naming a key the resource does not carry",
            "DELETE",
            format!("{tags}?tagKeys=never-set"),
            None,
            NO_CONTENT_STATUS,
        ),
        (
            "UpdateWorkspaceConfiguration replacing the document only",
            "PUT",
            format!("/workspaces/{id}/configuration"),
            Some(json!({"configuration": "{\"plugins\":{\"pluginAdminEnabled\":true}}"})),
            ACCEPTED_STATUS,
        ),
        (
            "UpdateWorkspaceConfiguration naming the version the workspace already runs",
            "PUT",
            format!("/workspaces/{id}/configuration"),
            Some(json!({
                "configuration": "{}",
                "grafanaVersion": EARLIER_GRAFANA_VERSION,
            })),
            ACCEPTED_STATUS,
        ),
        (
            "UpdateWorkspaceConfiguration moving the workspace to a later version",
            "PUT",
            format!("/workspaces/{id}/configuration"),
            Some(json!({
                "configuration": "[1,2,3]",
                "grafanaVersion": LATER_GRAFANA_VERSION,
            })),
            ACCEPTED_STATUS,
        ),
    ];

    for (case, method, uri, body, expected_status) in cases {
        // A configuration update leaves the workspace changing, and the next change is
        // refused until the clock settles it, so each case starts from a resting record.
        await_active(&router, &id).await;
        let answer = call(&router, method, &uri, body).await;
        assert_eq!(
            answer.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {} with {:?}",
            answer.status,
            answer.text()
        );
        assert!(
            answer.carries_no_member(),
            "case {case:?}: a members-less output brings back no member, got {:?}",
            answer.text()
        );
        if expected_status == NO_CONTENT_STATUS {
            assert!(
                answer.body.is_empty(),
                "case {case:?}: an answer at {NO_CONTENT_STATUS} carries no body at all, got {:?}",
                answer.text()
            );
            assert_eq!(
                answer.length.as_deref(),
                Some(NO_CONTENT_LENGTH),
                "case {case:?}: it states the length it has, got {:?}",
                answer.length
            );
        }
    }
}

/// The configuration update is ACCEPTED, not finished: its members-less `202` is the
/// receipt for work the record then carries, so the document it was given is readable
/// through `DescribeWorkspaceConfiguration` even though the answer brought back nothing.
#[tokio::test]
async fn the_accepted_configuration_update_is_read_back_through_the_describe() {
    let router = emulator();
    let id = settled_workspace(&router, EARLIER_GRAFANA_VERSION).await;
    let document = "{\"unified_alerting\":{\"enabled\":true}}";

    let updated = call(
        &router,
        "PUT",
        &format!("/workspaces/{id}/configuration"),
        Some(json!({
            "configuration": document,
            "grafanaVersion": LATER_GRAFANA_VERSION,
        })),
    )
    .await;
    assert_eq!(
        updated.status,
        ACCEPTED_STATUS,
        "expected HTTP {ACCEPTED_STATUS}, got {} with {:?}",
        updated.status,
        updated.text()
    );
    assert!(
        updated.carries_no_member(),
        "a members-less output brings back no member, got {:?}",
        updated.text()
    );

    let described = call(
        &router,
        "GET",
        &format!("/workspaces/{id}/configuration"),
        None,
    )
    .await;
    assert_eq!(
        described.status,
        200,
        "expected DescribeWorkspaceConfiguration 200, got {} with {:?}",
        described.status,
        described.text()
    );
    assert_eq!(
        described.json()["configuration"].as_str(),
        Some(document),
        "the accepted document is the one reported, got {:?}",
        described.text()
    );
}

/// One call whose success DOES carry members: what to send, the status the model gives that
/// success and the member its answer must carry.
struct ContentCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    status: u16,
    member: &'static str,
}

/// The framing is keyed on the STATUS, not on the output shape: a success whose output
/// carries members keeps every byte the renderer wrote, including the ones answered at the
/// same stated `202` the configuration update uses.
#[tokio::test]
async fn a_success_that_carries_members_keeps_its_body() {
    let router = emulator();
    let id = settled_workspace(&router, LATER_GRAFANA_VERSION).await;

    let cases = vec![
        ContentCase {
            case: "DescribeWorkspace, a reader",
            method: "GET",
            uri: format!("/workspaces/{id}"),
            body: None,
            status: 200,
            member: "workspace",
        },
        ContentCase {
            case: "ListTagsForResource, a reader",
            method: "GET",
            uri: tags_uri(&workspace_arn(&id)),
            body: None,
            status: 200,
            member: "tags",
        },
        ContentCase {
            case: "UpdateWorkspace, accepted at the stated 202",
            method: "PUT",
            uri: format!("/workspaces/{id}"),
            body: Some(json!({"workspaceDescription": "framing"})),
            status: ACCEPTED_STATUS,
            member: "workspace",
        },
        ContentCase {
            case: "DeleteWorkspace, accepted at the stated 202",
            method: "DELETE",
            uri: format!("/workspaces/{id}"),
            body: None,
            status: ACCEPTED_STATUS,
            member: "workspace",
        },
    ];

    for case in cases {
        await_active(&router, &id).await;
        let answer = call(&router, case.method, &case.uri, case.body).await;
        let (name, expected_status, member) = (case.case, case.status, case.member);
        assert_eq!(
            answer.status, expected_status,
            "case {name:?}: expected HTTP {expected_status}, got {} with {:?}",
            answer.status,
            answer.text()
        );
        assert!(
            !answer.body.is_empty(),
            "case {name:?}: an answer that carries members keeps its body, got none"
        );
        assert!(
            !answer.json()[member].is_null(),
            "case {name:?}: expected the {member:?} member, got {:?}",
            answer.text()
        );
    }
}
