// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a gateway target reports for its backend, and the terminal status a target
//! pointed at one settles into — over an endpoint THIS EMULATOR itself publishes for a client
//! to dial.
//!
//! THE RULE UNDER TEST, one level above any one recorded call:
//!
//! > A gateway target reports the endpoint its configuration names verbatim, from every call
//! > that reports its configuration, and an endpoint this emulator published for a resource of its
//! > own names an authority this emulator ANSWERS on — so the gateway reaches it: a target
//! > whose tool definitions are DISCOVERED at such an endpoint completes that fetch and
//! > settles `READY` with no `statusReasons`, on the create and again after a
//! > synchronization, and a passthrough target forwards a request there and relays the
//! > answer. An endpoint naming a host nothing here serves reaches nothing, which is what the
//! > failed outcomes report.
//!
//! The rows differ along what the rule generalises over: whether the endpoint is one this
//! emulator publishes and serves (a Lambda function URL of a real function) or a host on
//! somebody else's network; which of the two target shapes names it (an MCP server target,
//! whose tools are discovered at its endpoint, and an HTTP passthrough target, whose requests
//! are forwarded there); and which call reports the target (the create, the read, the listing
//! that projects it, and the synchronization that fetches again).
//!
//! Lambda is mounted beside this service, so the endpoint under test is an address this
//! emulator really published for a real function and really answers on, rather than a string
//! written here.
//!
//! Model grounding: `smithy_query(query="operation",operation="CreateGatewayTarget,\
//! GetGatewayTarget,ListGatewayTargets,SynchronizeGatewayTargets")`,
//! `smithy_query(query="shape",shape="McpServerTargetConfiguration,\
//! PassthroughTargetConfiguration,TargetStatus,StatusReasons")`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_http_target_interceptors::{
    call, create_function, create_function_url, dispatch, router, text, Answer, ROLE_ARN,
};
use crate::gateway_target_settling::settled_target;

/// The function behind the endpoint under test. It answers the MCP `initialize` handshake —
/// which is what a tool-definition fetch of an MCP server target opens a session with — and
/// reports every other request as the request it was reached with, so one function serves
/// both target shapes and an assertion about either is an assertion about a call that was
/// served.
const BACKEND_HANDLER: &str = r#"
import json


def handler(event, context):
    try:
        message = json.loads(event.get("body") or "")
    except ValueError:
        message = {}
    if not isinstance(message, dict):
        message = {}
    if message.get("method") == "initialize":
        asked = (message.get("params") or {}).get("protocolVersion") or "2025-03-26"
        return {
            "jsonrpc": "2.0",
            "id": message.get("id"),
            "result": {
                "protocolVersion": asked,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "backend-mcp-server", "version": "1.0.0"},
            },
        }
    request = (event.get("requestContext") or {}).get("http") or {}
    return {"reached": True, "seenPath": request.get("path")}
"#;

/// An endpoint on a host this emulator serves nothing at: inside
/// `McpServerTargetConfiguration$endpoint`'s `^https://.*` pattern, and reachable from
/// nowhere in this process. The contrast row of every table below.
const UNSERVED_ENDPOINT: &str = "https://tools.example.com/mcp";

/// The status a target reaches when the gateway could do what its configuration asks, and the
/// one it reaches when the fetch of its tool definitions reached nothing
/// (`smithy_query(query="shape",shape="TargetStatus")`).
const READY: &str = "READY";
/// See [`READY`].
const FAILED: &str = "FAILED";

/// The envelope a gateway answers a caller with when the endpoint one of its passthrough
/// targets names answered nothing at all — a failure inside the gateway rather than a refusal
/// of the request.
const UNREACHED_STATUS: u16 = 500;
/// See [`UNREACHED_STATUS`].
const UNREACHED_TYPE: &str = "InternalServerException";

/// Create a gateway and answer `(gatewayId, gatewayUrl)` once the clock has made it `READY`,
/// which is the status at which it takes targets and serves their paths.
async fn ready_gateway(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/gateways/",
        json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "protocolType": "MCP",
            "authorizerType": "AWS_IAM",
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup CreateGateway({name:?}): expected HTTP 202, got {} with {}",
        created.status, created.text
    );
    let gateway_id = text(&created.body, "gatewayId");
    crate::gateway_http_target_interceptors::settled(router, &format!("/gateways/{gateway_id}/"))
        .await;
    (gateway_id, text(&created.body, "gatewayUrl"))
}

/// An MCP server target pointed at `endpoint` with no static tool schema, so its tools are
/// DISCOVERED at that endpoint
/// (`smithy_query(query="doc",shape="McpServerTargetConfiguration",member="mcpToolSchema")`).
fn mcp_server(endpoint: &str) -> Value {
    json!({"mcp": {"mcpServer": {"endpoint": endpoint}}})
}

/// An HTTP passthrough target that "forwards requests directly to an external HTTP endpoint"
/// — `endpoint` (`smithy_query(query="shape",shape="HttpTargetConfiguration")`).
fn passthrough(endpoint: &str) -> Value {
    json!({"http": {"passthrough": {"endpoint": endpoint, "protocolType": "CUSTOM"}}})
}

/// `CreateGatewayTarget` for `configuration`, answered as it came off the wire.
async fn create_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    configuration: Value,
) -> Answer {
    call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": name,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "targetConfiguration": configuration,
        }),
    )
    .await
}

/// The endpoint a body reports for the target it describes, read at `pointer` — the member of
/// whichever target shape the row created.
fn reported_endpoint(body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `statusReasons` a body reports, as the strings they are.
fn status_reasons(body: &Value) -> Vec<String> {
    body.get("statusReasons")
        .and_then(Value::as_array)
        .map(|reasons| {
            reasons
                .iter()
                .map(|reason| reason.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// One entry of `ListGatewayTargets` for `target_id`, so a listing cannot drift from a read.
async fn listed_target(router: &MultiServiceRouter, gateway_id: &str, target_id: &str) -> Value {
    let listing = call(
        router,
        "bedrock-agentcore",
        "GET",
        &format!("/gateways/{gateway_id}/targets/"),
        Value::Null,
    )
    .await;
    assert_eq!(
        listing.status, 200,
        "ListGatewayTargets must answer HTTP 200, got {} with {}",
        listing.status, listing.text
    );
    listing
        .body
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| text(item, "targetId") == target_id)
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// One POST on the path a gateway publishes for its target `target`, driven the way a client
/// holding the published `gatewayUrl` drives it.
async fn forward_to_target(
    router: &MultiServiceRouter,
    gateway_url: &str,
    target: &str,
    body: Value,
) -> Answer {
    let rest = gateway_url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    let at_target = format!("{}/{target}/orders", path.trim_end_matches("/mcp"));
    dispatch(
        router,
        "bedrock-agentcore",
        "POST",
        &host,
        &at_target,
        body,
        &[],
    )
    .await
}

/// RULE, for the target shape whose tools are DISCOVERED at its endpoint: a target pointed at
/// an endpoint this emulator published completes that fetch and settles `READY` with no
/// reason to report — and reports `READY` again after a synchronization, which fetches once
/// more — while one pointed at a host nothing here serves settles `FAILED` reporting the
/// endpoint that answered nothing. Either way the endpoint the target reports is the one its
/// configuration named.
#[tokio::test]
async fn an_mcp_server_target_settles_by_whether_its_endpoint_is_served() {
    let router = router();
    create_function(&router, "mcpbackendfn", BACKEND_HANDLER).await;
    let published = create_function_url(&router, "mcpbackendfn").await;
    assert!(
        published.starts_with("https://"),
        "setup: the function URL this emulator publishes is an https endpoint, got \
         {published:?}"
    );
    let (gateway_id, _) = ready_gateway(&router, "mcpbackendgw").await;

    // (case, the target's name, the endpoint it names, the status it settles into)
    let rows: [(&str, &str, &str, &str); 2] = [
        (
            "an endpoint this emulator published and answers on",
            "servedmcpbackend",
            published.as_str(),
            READY,
        ),
        (
            "a host nothing in this emulator serves",
            "unservedmcpbackend",
            UNSERVED_ENDPOINT,
            FAILED,
        ),
    ];

    for (case, name, endpoint, settles) in rows {
        let created = create_target(&router, &gateway_id, name, mcp_server(endpoint)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateGatewayTarget, got {} with {}",
            created.status, created.text
        );
        let target_id = text(&created.body, "targetId");
        let pointer = "/targetConfiguration/mcp/mcpServer/endpoint";
        let echoed = reported_endpoint(&created.body, pointer);
        assert_eq!(
            echoed, endpoint,
            "case {case:?}: the create reports the endpoint its configuration named, got \
             {echoed:?}"
        );

        // The fetch's outcome is owed by the clock, so the status is read again until the
        // transition out of the transient status is due — the CONDITION, never a span slept.
        let (status, settled) = settled_target(&router, &gateway_id, &target_id).await;
        let reported = text(&settled, "status");
        assert_eq!(
            (status, reported.as_str()),
            (200, settles),
            "case {case:?}: expected the target to settle {settles}, got {status} {reported} \
             ({settled})"
        );
        let reasons = status_reasons(&settled);
        if settles == READY {
            assert!(
                reasons.is_empty(),
                "case {case:?}: a target whose tools were read reports no reason, got \
                 {reasons:?}"
            );
        } else {
            assert!(
                reasons.iter().any(|reason| reason.contains(endpoint)),
                "case {case:?}: a failed fetch reports the endpoint that answered nothing, got \
                 {reasons:?}"
            );
        }
        assert_eq!(
            reported_endpoint(&settled, pointer),
            endpoint,
            "case {case:?}: the read reports the endpoint its configuration named, got {settled}"
        );

        // The same fetch, made again by the call whose whole purpose is to make it: the target
        // settles into what THAT fetch achieved, which for a served endpoint is `READY` again.
        let synchronized = call(
            &router,
            "bedrock-agentcore",
            "PUT",
            &format!("/gateways/{gateway_id}/synchronizeTargets"),
            json!({"targetIdList": [target_id]}),
        )
        .await;
        assert_eq!(
            synchronized.status, 202,
            "case {case:?}: expected HTTP 202 from SynchronizeGatewayTargets, got {} with {}",
            synchronized.status, synchronized.text
        );
        let (status, resettled) = settled_target(&router, &gateway_id, &target_id).await;
        let reported = text(&resettled, "status");
        assert_eq!(
            (status, reported.as_str()),
            (200, settles),
            "case {case:?}: after a synchronization the target settles {settles} again, got \
             {status} {reported} ({resettled})"
        );
    }
}

/// RULE, for the target shape whose requests are FORWARDED to its endpoint: the endpoint the
/// target reports is the one its configuration named — verbatim, from the create and from the
/// read — and an endpoint this emulator published is one it ANSWERS on, so the gateway
/// forwards there and relays the backend's own answer; an endpoint on a host nothing here
/// serves is reached by nothing, which the gateway reports as its own failure to serve the
/// call.
#[tokio::test]
async fn a_passthrough_target_publishes_its_configured_endpoint_and_the_gateway_reaches_it() {
    let router = router();
    create_function(&router, "ptbackendfn", BACKEND_HANDLER).await;
    let published = create_function_url(&router, "ptbackendfn").await;
    let (gateway_id, gateway_url) = ready_gateway(&router, "ptbackendgw").await;

    // (case, the target's name, the endpoint it names, whether the gateway reaches it)
    let rows: [(&str, &str, &str, bool); 2] = [
        (
            "an endpoint this emulator published and answers on",
            "servedbackend",
            published.as_str(),
            true,
        ),
        (
            "a host nothing in this emulator serves",
            "unservedbackend",
            UNSERVED_ENDPOINT,
            false,
        ),
    ];

    for (case, name, endpoint, reachable) in rows {
        let created = create_target(&router, &gateway_id, name, passthrough(endpoint)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateGatewayTarget, got {} with {}",
            created.status, created.text
        );
        let target_id = text(&created.body, "targetId");
        let pointer = "/targetConfiguration/http/passthrough/endpoint";
        let read = settled_target(&router, &gateway_id, &target_id).await.1;
        for (reported_by, body) in [("the create", &created.body), ("the read", &read)] {
            let echoed = reported_endpoint(body, pointer);
            assert_eq!(
                echoed, endpoint,
                "case {case:?}: {reported_by} reports the endpoint its configuration named, got \
                 {echoed:?} in {body}"
            );
        }
        // The listing projects the same target — `TargetSummary` carries its status and its
        // type rather than its configuration
        // (`smithy_query(query="shape",shape="TargetSummary")`) — so what it reports about the
        // target the read reported cannot drift from it.
        let listed = listed_target(&router, &gateway_id, &target_id).await;
        assert_eq!(
            (
                text(&listed, "name"),
                text(&listed, "status"),
                text(&listed, "targetType")
            ),
            (name.to_string(), text(&read, "status"), "PASSTHROUGH".to_string()),
            "case {case:?}: the listing reports the target the read reports, got {listed}"
        );

        let answer = forward_to_target(
            &router,
            &gateway_url,
            name,
            json!({"order": format!("order-{name}")}),
        )
        .await;
        if reachable {
            assert_eq!(
                (answer.status, answer.body["reached"].as_bool()),
                (200, Some(true)),
                "case {case:?}: the gateway must reach the endpoint this emulator published at \
                 {endpoint}, got {} with {}",
                answer.status,
                answer.text
            );
        } else {
            assert_eq!(
                (answer.status, text(&answer.body, "__type").as_str()),
                (UNREACHED_STATUS, UNREACHED_TYPE),
                "case {case:?}: an endpoint nothing here serves answers nothing, got {} with {}",
                answer.status,
                answer.text
            );
        }
    }
}
