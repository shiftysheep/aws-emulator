// SPDX-License-Identifier: CC0-1.0

//! The tools a gateway advertises for a target that carries an OPENAPI SCHEMA.
//!
//! THE RULE: a `READY` MCP target whose configuration CARRIES the schema its api is
//! described by advertises one tool per operation that schema declares — named
//! `<targetName>___<operationId>`, the one name a gateway reports a target's tool under —
//! each advertising exactly that operation's own schema properties. A gateway whose targets
//! all carry such a schema therefore advertises their operations rather than an empty list,
//! and a client building a tool configuration from `tools/list` is handed every operation
//! behind the gateway.
//!
//! Every assertion goes through [`MultiServiceRouter::dispatch`], the same path the emulator
//! serves production traffic on, and the URL driven is the one `GetGateway` published — so an
//! answer that is not computed from the persisted target records cannot pass.
//!
//! Sources: `smithy_query(query="doc", shape="McpTargetConfiguration",
//! member="openApiSchema")` for what the member carries ("the OpenAPI schema for the Model
//! Context Protocol target. This schema defines the API structure of the target"), and
//! `smithy_query(query="shape", shape="ApiSchemaConfiguration,TargetName")` for the inline
//! payload and for the target name's grammar (`^([0-9a-zA-Z][-]?){1,100}$`, which is why a
//! target name — unlike an `operationId` — carries no underscore).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::{
    state, EmulatedService,
};

use crate::gateway_mcp_endpoint::{mcp_message, split_url};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The MCP protocol revision the recorded client declares in `MCP-Protocol-Version`.
const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// The separator a gateway qualifies an aggregated tool name with.
const SEPARATOR: &str = "___";

fn router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One control-plane call.
async fn control(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header(
            "host",
            format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, mcp_message(response.body()))
}

/// One signed JSON-RPC call to the gateway's published MCP endpoint, driven the way a client
/// holding that URL drives it.
async fn jsonrpc(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    message: &Value,
) -> (u16, Value) {
    let (host, path) = split_url(case, url);
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", host)
        .header("authorization", authorization())
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", MCP_PROTOCOL_VERSION)
        .body(Bytes::from(message.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, mcp_message(response.body()))
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Make every clock-owed `CREATING` -> `READY` transition fall due, so the next request
/// materialises `READY` without this test waiting out [`state::GATEWAY_SETTLE_DELAY`] on the
/// wall clock.
///
/// Writes only the due instant the emulator itself stores: the transition is still applied by
/// the next request that reads the store, exactly as in production.
fn settle_now(engine: &Arc<engine::InMemoryEngine>) {
    let store = engine
        .state::<state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState>();
    let mut store = store.lock();
    let past = SystemTime::now() - Duration::from_millis(1);
    for gateway in store.gateways.values_mut() {
        gateway.settles_at = past;
        for target in gateway.targets.values_mut() {
            target.settles_at = past;
        }
    }
}

/// Create an MCP gateway authorized by IAM and return its `gatewayId`.
async fn create_gateway(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let body = json!({
        "name": name,
        "roleArn": ROLE_ARN,
        "authorizerType": "AWS_IAM",
        "protocolType": "MCP",
    });
    let (status, created) = control(router, "POST", "/gateways/", Some(&body)).await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from CreateGateway, got {status} ({created})"
    );
    text(&created, "gatewayId")
}

/// Create a target carrying `document` as its OpenAPI schema, reached as the gateway's own
/// role, and assert it was accepted.
async fn create_target(
    router: &MultiServiceRouter,
    case: &str,
    gateway_id: &str,
    name: &str,
    document: &Value,
) {
    let body = json!({
        "name": name,
        "targetConfiguration": {
            "mcp": {"openApiSchema": {"inlinePayload": document.to_string()}}
        },
        "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
    });
    let (status, created) = control(
        router,
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        Some(&body),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from CreateGatewayTarget, got {status} ({created})"
    );
}

/// The `gatewayUrl` `GetGateway` reports, and the `status` it reports beside it.
async fn published_url(router: &MultiServiceRouter, case: &str, gateway_id: &str) -> String {
    let (status, fetched) = control(
        router,
        "GET",
        &format!("/gateways/{gateway_id}/"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetGateway, got {status} ({fetched})"
    );
    assert_eq!(
        text(&fetched, "status"),
        "READY",
        "case {case:?}: expected a READY gateway, got {fetched}"
    );
    text(&fetched, "gatewayUrl")
}

/// The status every target of `gateway_id` reports through `GetGatewayTarget`, read back
/// through the control plane so the listing below is asserted over targets AWS reports as
/// serving.
async fn target_statuses(
    router: &MultiServiceRouter,
    case: &str,
    gateway_id: &str,
) -> Vec<(String, String)> {
    let (status, listed) = control(
        router,
        "GET",
        &format!("/gateways/{gateway_id}/targets/"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListGatewayTargets, got {status} ({listed})"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| (text(item, "name"), text(item, "status")))
                .collect()
        })
        .unwrap_or_default()
}

/// The tool entries the gateway at `url` advertises, keyed by the name each is advertised
/// under.
async fn advertised_tools(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> Vec<(String, Value)> {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    let (status, answer) = jsonrpc(router, case, url, &message).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the published endpoint to serve tools/list, got {status} \
         ({answer})"
    );
    answer
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .map(|tools| {
            tools
                .iter()
                .map(|tool| (text(tool, "name"), tool.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The property names one advertised tool's `inputSchema` declares, sorted.
fn properties(tool: &Value) -> Vec<String> {
    let mut names: Vec<String> = tool
        .pointer("/inputSchema/properties")
        .and_then(Value::as_object)
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// An OpenAPI document declaring one `POST` operation whose JSON request body carries the
/// properties `properties`, of which `required` are required.
fn one_operation_document(
    operation_id: &str,
    properties: &[&str],
    required: &[&str],
) -> Value {
    let mut declared = serde_json::Map::new();
    for property in properties {
        declared.insert((*property).to_string(), json!({"type": "string"}));
    }
    json!({
        "openapi": "3.0.0",
        "info": {"title": "visit ledger", "version": "1.0.0"},
        "paths": {"/visits": {"post": {
            "operationId": operation_id,
            "requestBody": {"required": true, "content": {"application/json": {"schema": {
                "type": "object",
                "properties": Value::Object(declared),
                "required": required,
            }}}}
        }}}
    })
}

/// One row of the advertisement table: the case, the target's name, the document it carries,
/// and, per tool, the `operationId` it must be advertised under and the properties that tool
/// must advertise.
type AdvertisedRow = (
    &'static str,
    String,
    Value,
    Vec<(&'static str, Vec<&'static str>)>,
);

/// The targets one gateway is given, each carrying its own OpenAPI document.
///
/// The rows differ along what the rule generalises over: the number of operations one
/// document declares, the HTTP methods they stand under, where an operation's properties come
/// from (a JSON request body, declared parameters, both at once, a body schema factored out
/// behind a local `$ref`), an operation declaring no property at all, an operation the
/// document names no `operationId` for, and a target name long enough that the qualified tool
/// name passes any downstream bound on a tool name's length (the recorded case's own shape).
fn advertisement_table() -> Vec<AdvertisedRow> {
    vec![
        (
            "a body-carrying operation",
            "visits".to_string(),
            one_operation_document("logVisit", &["visitor_note"], &["visitor_note"]),
            vec![("logVisit", vec!["visitor_note"])],
        ),
        (
            "a target name long enough to pass a 64-character tool-name bound",
            format!("visit-ledger-{}", "r".repeat(47)),
            one_operation_document("logVisit", &["visitor_note"], &["visitor_note"]),
            vec![("logVisit", vec!["visitor_note"])],
        ),
        (
            "two operations under two methods",
            "catalogue".to_string(),
            json!({
                "openapi": "3.0.0",
                "paths": {
                    "/items": {
                        "get": {"operationId": "listItems", "parameters": [
                            {"name": "limit", "in": "query", "schema": {"type": "integer"}}
                        ]},
                        "post": {
                            "operationId": "addItem",
                            "requestBody": {"content": {"application/json": {"schema": {
                                "type": "object",
                                "properties": {"label": {"type": "string"}}
                            }}}}
                        }
                    }
                }
            }),
            vec![
                ("listItems", vec!["limit"]),
                ("addItem", vec!["label"]),
            ],
        ),
        (
            "an operation declaring both parameters and a body",
            "ledger".to_string(),
            json!({
                "openapi": "3.0.0",
                "paths": {"/visits/{visitId}": {"put": {
                    "operationId": "amendVisit",
                    "parameters": [{"name": "visitId", "in": "path"}],
                    "requestBody": {"content": {"application/json": {"schema": {
                        "$ref": "#/components/schemas/Amendment"
                    }}}}
                }}},
                "components": {"schemas": {"Amendment": {
                    "type": "object",
                    "properties": {"visitor_note": {"type": "string"}},
                    "required": ["visitor_note"]
                }}}
            }),
            vec![("amendVisit", vec!["visitId", "visitor_note"])],
        ),
        (
            "an operation carrying no property, beside one the document names nothing for",
            "pings".to_string(),
            json!({
                "openapi": "3.0.0",
                "paths": {
                    "/ping": {"get": {"operationId": "ping"}},
                    "/anonymous": {"get": {"summary": "an operation with no operationId"}}
                }
            }),
            vec![("ping", vec![])],
        ),
    ]
}

/// RULE: every operation the schema a `READY` target carries declares is advertised over
/// `tools/list` as `<targetName>___<operationId>`, carrying exactly that operation's own
/// schema properties.
#[tokio::test]
async fn a_ready_openapi_target_advertises_each_of_its_operations() {
    let (router, engine) = router();
    let case = "openapi targets advertise their operations";
    let gateway_id = create_gateway(&router, case, "visit-ledger-gw").await;
    settle_now(&engine);
    let table = advertisement_table();
    for (row, name, document, _) in &table {
        create_target(&router, row, &gateway_id, name, document).await;
    }
    settle_now(&engine);

    // Every target the listing is asserted over is one the control plane reports as serving,
    // so an empty tool list cannot be excused as a target still coming up.
    for (name, status) in target_statuses(&router, case, &gateway_id).await {
        assert_eq!(
            status, "READY",
            "case {case:?}: expected target {name:?} to be READY, got {status:?}"
        );
    }
    let url = published_url(&router, case, &gateway_id).await;
    let advertised = advertised_tools(&router, case, &url).await;
    let names: Vec<String> = advertised
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    let expected_count: usize = table.iter().map(|(_, _, _, tools)| tools.len()).sum();
    assert_eq!(
        names.len(),
        expected_count,
        "case {case:?}: expected {expected_count} advertised tools, got {names:?}"
    );
    for (row, target_name, _, tools) in &table {
        for (operation_id, expected) in tools {
            let qualified = format!("{target_name}{SEPARATOR}{operation_id}");
            let found = advertised
                .iter()
                .find(|(name, _)| name == &qualified)
                .map(|(_, tool)| tool.clone());
            let Some(tool) = found else {
                panic!("case {row:?}: expected {qualified:?} to be advertised, got {names:?}");
            };
            let actual = properties(&tool);
            let mut expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
            expected.sort();
            assert_eq!(
                actual, expected,
                "case {row:?}: expected {qualified:?} to advertise {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE: a target that is not serving advertises nothing, and the operations it carries
/// appear only once it is `READY` — so the listing reports the gateway's state and not the
/// bare existence of a target record.
#[tokio::test]
async fn an_openapi_targets_operations_appear_when_it_is_ready() {
    let (router, engine) = router();
    let case = "an openapi target still coming up";
    let gateway_id = create_gateway(&router, case, "visit-ledger-gw2").await;
    settle_now(&engine);
    let document = one_operation_document("logVisit", &["visitor_note"], &["visitor_note"]);
    create_target(&router, case, &gateway_id, "visits", &document).await;
    // The gateway itself has settled; the target it was just given has not.
    {
        let store = engine
            .state::<state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState>(
            );
        let mut store = store.lock();
        let held = SystemTime::now() + Duration::from_secs(3600);
        for gateway in store.gateways.values_mut() {
            for target in gateway.targets.values_mut() {
                target.settles_at = held;
            }
        }
    }
    let url = published_url(&router, case, &gateway_id).await;
    let while_creating = advertised_tools(&router, case, &url).await;
    assert!(
        while_creating.is_empty(),
        "case {case:?}: expected a target that is not serving to advertise nothing, got {:?}",
        while_creating
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>()
    );

    settle_now(&engine);
    let names: Vec<String> = advertised_tools(&router, case, &url)
        .await
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(
        names,
        vec!["visits___logVisit".to_string()],
        "case {case:?}: expected the settled target's operation, got {names:?}"
    );
}

/// RULE: a tool the gateway advertises is a tool it RESOLVES — a `tools/call` naming an
/// advertised OpenAPI operation is never answered as a tool the gateway does not serve.
#[tokio::test]
async fn a_call_of_an_advertised_openapi_tool_names_a_tool_the_gateway_serves() {
    let (router, engine) = router();
    let case = "a call of an advertised openapi tool";
    let gateway_id = create_gateway(&router, case, "visit-ledger-gw3").await;
    settle_now(&engine);
    let document = one_operation_document("logVisit", &["visitor_note"], &["visitor_note"]);
    create_target(&router, case, &gateway_id, "visits", &document).await;
    settle_now(&engine);
    let url = published_url(&router, case, &gateway_id).await;

    // The tool's own schema decides a call's arguments: the member the document requires and
    // the call left out is reported as a TOOL failure, inside the result, rather than as a
    // tool nobody serves.
    let missing = json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {"name": "visits___logVisit", "arguments": {}}
    });
    let (status, answer) = jsonrpc(&router, case, &url, &missing).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the call to be answered, got {status} ({answer})"
    );
    assert!(
        answer.pointer("/result/isError").and_then(Value::as_bool) == Some(true),
        "case {case:?}: expected the tool's own schema to refuse the call, got {answer}"
    );
    let reported = answer
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        reported.contains("visitor_note"),
        "case {case:?}: expected the missing member to be named, got {reported:?}"
    );

    // And a call the schema admits reaches the api the document describes rather than being
    // refused as an unknown tool. No endpoint of this emulator serves that api here, so what
    // the caller reads is the failure of an invocation nothing answered — never a result
    // nothing produced.
    let called = json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": {
            "name": "visits___logVisit",
            "arguments": {"visitor_note": "arrived"}
        }
    });
    let (status, answer) = jsonrpc(&router, case, &url, &called).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the call to be answered, got {status} ({answer})"
    );
    let error = answer
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !error.contains("Unknown tool"),
        "case {case:?}: expected an advertised tool to be resolved, got {answer}"
    );
    assert!(
        answer.pointer("/result/isError").and_then(Value::as_bool) == Some(true),
        "case {case:?}: expected an invocation nothing answered to be a tool error, got {answer}"
    );
}
