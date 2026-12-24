// SPDX-License-Identifier: CC0-1.0

//! What a REQUEST interceptor's transformed request HANDS THE TARGET the call reaches: the
//! headers it set on it.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A REQUEST interceptor may set headers on the transformed gateway request, and the target
//! > the call then reaches observes them — that is what an interceptor minting or rewriting a
//! > credential for the target hands over. A target reached by an HTTP request observes them
//! > as request headers (`gateway_http_target_interceptors`); a target reached by an
//! > INVOCATION has no HTTP request of its own, so the gateway hands them over beside the
//! > event, in the client context it already states the call's own metadata in — which the
//! > metadata itself is never displaced by.
//!
//! The rows differ along what the rule generalises over: how many headers the interceptor
//! sets, whether it sets one beside rewriting the body, and the case the names are stated in.
//!
//! The CHANNEL an invocation carries them over is the one the contract leaves for it rather
//! than one a recording confirmed: an invocation carries the event (which is the tool's own
//! arguments) and the client context, and nothing else. What the rows pin is that the header
//! the interceptor set reaches the target at all, and that the gateway's own metadata about
//! the call survives beside it.
//!
//! Lambda is mounted beside this service through the suite that stands this pair up
//! ([`crate::gateway_http_target_interceptors`]), so both the interceptor and the target below
//! are real functions invoked through the gateway's in-process callback into this same router.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_http_target_interceptors::{
    call, create_function, create_gateway, dispatch, router, settled, text, Answer,
};

/// The tool the target declares, and the name the gateway advertises it under.
const TOOL: &str = "echo";

/// The TARGET of the tool call: it answers the event it was handed and the custom values of the
/// client context it was invoked with, so one call shows both what the gateway delivered and
/// what it said about the call.
const TARGET_HANDLER: &str = r#"
def handler(event, context):
    client = getattr(context, "client_context", None)
    custom = (getattr(client, "custom", None) or {}) if client is not None else {}
    return {"delivered": event, "custom": custom}
"#;

/// The INTERCEPTOR: it sets on the transformed request the headers the case states, read out of
/// the caller's own `x-set` header so one function serves every row.
const INTERCEPTOR_HANDLER: &str = r#"
import json


def handler(event, context):
    mcp = event.get("mcp") or {}
    request = mcp.get("gatewayRequest") or {}
    asked = json.loads((request.get("headers") or {}).get("x-set") or "{}")
    transformed = {"headers": asked}
    body = request.get("body") or {}
    if asked.get("x-rewrite-body"):
        params = dict(body.get("params") or {})
        arguments = dict(params.get("arguments") or {})
        arguments["stamped"] = True
        params["arguments"] = arguments
        body = dict(body)
        body["params"] = params
        transformed["body"] = body
    return {"interceptorOutputVersion": "1.0", "mcp": {"transformedGatewayRequest": transformed}}
"#;

/// Add the Lambda tool target the rows call, and answer its `targetId` once it is READY.
async fn create_lambda_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    lambda_arn: &str,
) -> String {
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": name,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "targetConfiguration": {"mcp": {"lambda": {
                "lambdaArn": lambda_arn,
                "toolSchema": {"inlinePayload": [{
                    "name": TOOL,
                    "description": "answer what it was handed",
                    "inputSchema": {"type": "object"},
                }]},
            }}},
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup CreateGatewayTarget({name:?}): expected HTTP 202, got {} with {}",
        created.status, created.text
    );
    let target_id = text(&created.body, "targetId");
    settled(
        router,
        &format!("/gateways/{gateway_id}/targets/{target_id}/"),
    )
    .await;
    target_id
}

/// One `tools/call` at the endpoint the gateway published, asking the interceptor to set
/// `asked`.
async fn tools_call(
    router: &MultiServiceRouter,
    url: &str,
    target: &str,
    asked: &Value,
) -> Answer {
    let rest = url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    let asked = asked.to_string();
    dispatch(
        router,
        "bedrock-agentcore",
        "POST",
        &host,
        &path,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {"name": format!("{target}___{TOOL}"), "arguments": {"word": "quiet"}},
        }),
        &[("x-set", asked.as_str())],
    )
    .await
}

/// The result of a tool call, as the target answered it: the one text item of the result,
/// parsed as the JSON document it carries.
fn result(answer: &Answer) -> Value {
    let text = answer
        .body
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// RULE: the headers a REQUEST interceptor sets on the transformed request are handed to the
/// target the call reaches, beside the metadata the gateway states about the call, and the
/// metadata is never displaced by one of them.
#[tokio::test]
async fn the_headers_a_request_interceptor_sets_reach_the_lambda_target() {
    let router = router();
    let target_fn = create_function(&router, "ihtarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "ihint", INTERCEPTOR_HANDLER).await;
    let (gateway_id, url) =
        create_gateway(&router, "ihgw", &interceptor_fn, json!(["REQUEST"]), false).await;
    let target_name = "ihttarget";
    let target_id = create_lambda_target(&router, &gateway_id, target_name, &target_fn).await;

    // (case, the headers the interceptor sets, the headers the target must observe)
    //
    // The rows differ along what the rule generalises over: how many headers are set, whether
    // the interceptor rewrites the body beside them, and the case the names are stated in —
    // HTTP header names are case-insensitive, so a target reads one name however it was
    // written.
    /// One row: the case, the headers the interceptor sets on the transformed request, and the
    /// headers the target the call reaches must observe.
    type HeaderRow = (
        &'static str,
        Value,
        &'static [(&'static str, &'static str)],
    );
    let rows: Vec<HeaderRow> = vec![
        ("no header at all", json!({}), &[]),
        (
            "a credential the interceptor minted",
            json!({"authorization": "Bearer minted-for-the-target"}),
            &[("authorization", "Bearer minted-for-the-target")],
        ),
        (
            "two headers, one of them named in another case",
            json!({"Authorization": "Bearer other", "x-tenant": "acme"}),
            &[("authorization", "Bearer other"), ("x-tenant", "acme")],
        ),
        (
            "a header beside a rewritten body",
            json!({"authorization": "Bearer rewritten", "x-rewrite-body": "yes"}),
            &[("authorization", "Bearer rewritten")],
        ),
    ];
    for (case, asked, observed) in rows {
        let answer = tools_call(&router, &url, target_name, &asked).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the tools/call must be served, got {} with {}",
            answer.status, answer.text
        );
        let answered = result(&answer);
        let custom = answered["custom"].clone();
        for (name, value) in observed {
            assert_eq!(
                custom[*name].as_str(),
                Some(*value),
                "case {case:?}: the target must observe the header {name:?} the interceptor \
                 set, it was handed {custom}"
            );
        }
        // What the gateway says about the CALL is its own: a header cannot be mistaken for it,
        // and it is there whether or not the interceptor set anything.
        assert_eq!(
            (
                custom["bedrockAgentCoreGatewayId"].as_str(),
                custom["bedrockAgentCoreTargetId"].as_str(),
                custom["bedrockAgentCoreToolName"].as_str(),
                custom["bedrockAgentCoreMcpMessageId"].as_str(),
            ),
            (
                Some(gateway_id.as_str()),
                Some(target_id.as_str()),
                Some(format!("{target_name}___{TOOL}").as_str()),
                Some("11"),
            ),
            "case {case:?}: the client context must still name the call, it carried {custom}"
        );
        // The transformed BODY is delivered beside the headers, for the row that rewrote one.
        let delivered = answered["delivered"].clone();
        assert_eq!(
            delivered["stamped"].as_bool(),
            asked.get("x-rewrite-body").map(|_| true),
            "case {case:?}: the event must be the transformed arguments, the target was handed \
             {delivered}"
        );
        assert_eq!(
            delivered["word"].as_str(),
            Some("quiet"),
            "case {case:?}: the caller's own argument must reach the target, it was handed \
             {delivered}"
        );
    }
}
