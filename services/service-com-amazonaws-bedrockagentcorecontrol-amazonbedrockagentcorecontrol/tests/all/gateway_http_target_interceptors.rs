// SPDX-License-Identifier: CC0-1.0

//! The INTERCEPTORS a gateway runs around a call it FORWARDS to an HTTP target, and what each
//! of them is handed and may change.
//!
//! THE RULE UNDER TEST, one level above the recorded calls:
//!
//! > A gateway runs its configured interceptors around every call it serves, including the
//! > HTTP request it forwards on a target's own path — under the HTTP flavour of the
//! > interceptor contract: the event declares the contract revision and carries the call under
//! > its `http` member, whose request and answer hold their body as base64, because an HTTP
//! > body is bytes and a JSON document holds none. A transformed request's body is what the
//! > TARGET receives and the headers it states are set on the request the target observes,
//! > while the METHOD stays the caller's own — an output stating another one, like every other
//! > output this contract has no reading of, is an INVALID interceptor response: the call is
//! > refused as a client error, with the gateway's own `{"success": false, "error": …}`
//! > document, and the target is never reached. An answer returned at the REQUEST point
//! > short-circuits the forward, so the target is never reached; and every answer the gateway
//! > has in hand passes the RESPONSE point, where the status and body an interceptor states
//! > replace what the caller reads, and a member it leaves out — or states as null — leaves
//! > that half as it stands.
//!
//! The rows differ along what the rule generalises over: which point the interception happens
//! at, which half of the answer the output states (status alone, body alone, both, neither, a
//! null body), what the output asks of the request (a body, a header, a method), and whether
//! the output can be applied at all.
//!
//! Lambda is mounted beside this service, because an interceptor only has an effect if its
//! function really runs and a forward only reaches a target if something answers there: the
//! target below is a real function URL of a real function, and every interceptor is a real
//! function invoked through the gateway's in-process callback into this same router.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request here is signed for.
pub(crate) const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern, for both services.
pub(crate) const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/gateway-exec";

/// How long a poll loop keeps looking for a clock-owed transition, and how long it pauses
/// between two looks. Generous on purpose: the loop waits for the CONDITION, so it finishes as
/// soon as the transition is due, whatever the host's speed.
pub(crate) const READY_DEADLINE: Duration = Duration::from_secs(60);
/// See [`READY_DEADLINE`].
pub(crate) const READY_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The header every row states its case in, which the interceptor branches on: a REQUEST
/// interceptor is handed the caller's headers where the configuration passes them, so one
/// function can serve every row.
const CASE_HEADER: &str = "x-case";

/// The TARGET of the forward: a function behind a function URL, answering the method, the
/// headers and the body of the request it was reached with — so one call shows exactly what
/// the gateway forwarded.
const TARGET_HANDLER: &str = r#"
import json


def handler(event, context):
    request = (event.get("requestContext") or {}).get("http") or {}
    return {
        "reached": True,
        "seenMethod": request.get("method"),
        "seenHeaders": event.get("headers") or {},
        "seenBody": event.get("body"),
    }
"#;

/// The INTERCEPTOR every row runs: it branches on the case the caller stated and reports the
/// input it was handed, so an assertion on its report could not pass unless the gateway really
/// handed it that.
const INTERCEPTOR_HANDLER: &str = r#"
import base64
import json


def _text(body):
    if not isinstance(body, str):
        return None
    return base64.b64decode(body).decode()


def _seen(event, custom):
    http = event.get("http") or {}
    request = http.get("gatewayRequest") or {}
    answered = http.get("gatewayResponse")
    return {
        "version": event.get("interceptorInputVersion"),
        "sections": sorted(key for key in event if key != "interceptorInputVersion"),
        "requestKeys": sorted(request.keys()),
        "method": request.get("httpMethod"),
        "path": request.get("path"),
        "bodyText": _text(request.get("body")),
        "hasAnswer": answered is not None,
        "answeredStatus": (answered or {}).get("statusCode"),
        "answeredBodyIsNull": (answered or {}).get("body") is None,
        "answeredBodyText": _text((answered or {}).get("body")),
        "isStreaming": (answered or {}).get("isStreamingResponse"),
        "contextKeys": sorted(custom.keys()),
        "gatewayArn": custom.get("GATEWAY_ARN"),
    }


def _answer(status, document):
    return {"interceptorOutputVersion": "1.0", "http": {"transformedHttpResponse": {
        "statusCode": status,
        "body": base64.b64encode(json.dumps(document, sort_keys=True).encode()).decode(),
    }}}


def handler(event, context):
    client = getattr(context, "client_context", None)
    custom = (getattr(client, "custom", None) or {}) if client is not None else {}
    http = event.get("http") or {}
    request = http.get("gatewayRequest") or {}
    case = (request.get("headers") or {}).get("x-case", "")
    seen = _seen(event, custom)
    if case == "bad-version":
        return {"interceptorOutputVersion": "2.0", "http": {}}
    if seen["hasAnswer"]:
        if case == "status-only":
            return {"interceptorOutputVersion": "1.0",
                    "http": {"transformedHttpResponse": {"statusCode": 203}}}
        if case == "null-body":
            return {"interceptorOutputVersion": "1.0",
                    "http": {"transformedHttpResponse": {"statusCode": 203, "body": None}}}
        if case in ("held", "reported", "filtered"):
            return _answer(205, {"saw": seen})
        return {"interceptorOutputVersion": "1.0"}
    if case == "held":
        return _answer(403, {"held": "by the interceptor"})
    if case == "method":
        return {"interceptorOutputVersion": "1.0",
                "http": {"transformedHttpRequest": {"httpMethod": "PUT"}}}
    if case == "bad-status":
        return {"interceptorOutputVersion": "1.0",
                "http": {"transformedHttpResponse": {"statusCode": 9000}}}
    if case == "bad-body":
        return {"interceptorOutputVersion": "1.0",
                "http": {"transformedHttpRequest": {"body": {"not": "base64"}}}}
    if case == "header":
        return {"interceptorOutputVersion": "1.0", "http": {"transformedHttpRequest": {
            "headers": {"x-minted": "handed-over"},
        }}}
    if case == "body":
        sent = json.loads(seen["bodyText"] or "{}")
        sent["seen"] = seen
        return {"interceptorOutputVersion": "1.0", "http": {"transformedHttpRequest": {
            "body": base64.b64encode(json.dumps(sent, sort_keys=True).encode()).decode(),
        }}}
    return {"interceptorOutputVersion": "1.0"}
"#;

type Lambda =
    service_com_amazonaws_lambda_awsgirapiservice::EmulatedService<engine::InMemoryEngine>;

/// This service and Lambda over ONE shared engine, as the router mounts them, so the gateway's
/// forward reaches this very Lambda.
pub(crate) fn router() -> MultiServiceRouter {
    router_with_engine().0
}

/// The same pair, with the engine they SHARE — for a suite that also has to read or seed a
/// store of that engine (the IAM record of a gateway's role, say). The one construction of
/// this pair, so no suite holds a second copy of it.
pub(crate) fn router_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(Lambda::new(Arc::clone(&engine)));
    (router, engine)
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One answer off the wire.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) body: Value,
    pub(crate) text: String,
}

/// One call to the service whose signing name is `signing_name`, at the host that names it.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    dispatch(router, signing_name, method, &host, uri, body, &[]).await
}

/// One request through the router, carrying `headers` beside the ones every call states.
pub(crate) async fn dispatch(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    host: &str,
    uri: &str,
    body: Value,
    headers: &[(&str, &str)],
) -> Answer {
    let payload = if body.is_null() {
        Bytes::new()
    } else {
        Bytes::from(body.to_string())
    };
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", host)
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    Answer {
        status,
        body: serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
    }
}

/// A required string member of a response body.
pub(crate) fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A .zip deployment package holding `source` as the handler module, written in memory the way
/// a caller uploads one and base64-encoded as `FunctionCode$ZipFile` carries it.
fn package(source: &str) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("index.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    ::aws_smithy_types::base64::encode(buffer.into_inner())
}

/// Create a function running `source`, and answer its ARN once Lambda reports it in the state
/// an invocation needs.
pub(crate) async fn create_function(router: &MultiServiceRouter, name: &str, source: &str) -> String {
    let created = call(
        router,
        "lambda",
        "POST",
        "/2015-03-31/functions",
        json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": package(source)},
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup {name:?}: expected HTTP 201 from Lambda CreateFunction, got {} with {}",
        created.status, created.text
    );
    // A created function is `Pending` until the transition the clock owes it is due, so an
    // invocation before then would reach nothing. This waits for the CONDITION.
    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let read = call(
            router,
            "lambda",
            "GET",
            &format!("/2015-03-31/functions/{name}"),
            Value::Null,
        )
        .await;
        if read.body["Configuration"]["State"].as_str() == Some("Active") {
            return text(&created.body, "FunctionArn");
        }
        assert!(
            Instant::now() < deadline,
            "setup {name:?}: Lambda must report the function Active, last read {}",
            read.text
        );
        tokio::time::sleep(READY_POLL_INTERVAL).await;
    }
}

/// The public function URL of `function`, which is the endpoint the gateway's target forwards
/// to.
///
/// A function URL reaches the function only where the function's own resource policy admits
/// the call, so the grant that makes this one public is part of standing it up.
pub(crate) async fn create_function_url(router: &MultiServiceRouter, function: &str) -> String {
    let created = call(
        router,
        "lambda",
        "POST",
        &format!("/2021-10-31/functions/{function}/url"),
        json!({"AuthType": "NONE"}),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup {function:?}: expected HTTP 201 from CreateFunctionUrlConfig, got {} with {}",
        created.status, created.text
    );
    for (sid, action) in [
        ("public-url-invoke", "lambda:InvokeFunctionUrl"),
        ("public-invoke", "lambda:InvokeFunction"),
    ] {
        let granted = call(
            router,
            "lambda",
            "POST",
            &format!("/2015-03-31/functions/{function}/policy"),
            json!({
                "StatementId": sid,
                "Action": action,
                "Principal": "*",
                "FunctionUrlAuthType": "NONE",
            }),
        )
        .await;
        assert_eq!(
            granted.status, 201,
            "setup {function:?}: expected HTTP 201 from AddPermission({action}), got {} with {}",
            granted.status, granted.text
        );
    }
    text(&created.body, "FunctionUrl")
}

/// Create a gateway carrying one interceptor configuration, and answer `(gatewayId,
/// gatewayUrl)` once it is READY to take a target.
pub(crate) async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    interceptor_arn: &str,
    points: Value,
    exclude_response_body: bool,
) -> (String, String) {
    let mut input = json!({"passRequestHeaders": true});
    if exclude_response_body {
        input["payloadFilter"] = json!({"exclude": [{"field": "RESPONSE_BODY"}]});
    }
    create_gateway_configured(router, name, interceptor_arn, points, input).await
}

/// Create a gateway carrying one interceptor configuration whose `inputConfiguration` is
/// `input_configuration`, and answer `(gatewayId, gatewayUrl)` once it is READY to take a
/// target.
///
/// The whole input configuration is the caller's, because what it states — whether the request
/// headers are passed, and which payload field the filter excludes — is a dimension the rules
/// about the interceptor's input generalise over.
pub(crate) async fn create_gateway_configured(
    router: &MultiServiceRouter,
    name: &str,
    interceptor_arn: &str,
    points: Value,
    input_configuration: Value,
) -> (String, String) {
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
            "interceptorConfigurations": [{
                "interceptor": {"lambda": {"arn": interceptor_arn}},
                "interceptionPoints": points,
                "inputConfiguration": input_configuration,
            }],
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup CreateGateway({name:?}): expected HTTP 202, got {} with {}",
        created.status, created.text
    );
    let gateway_id = text(&created.body, "gatewayId");
    settled(router, &format!("/gateways/{gateway_id}/")).await;
    (gateway_id, text(&created.body, "gatewayUrl"))
}

/// Add the passthrough target the rows address, forwarding to `endpoint`.
pub(crate) async fn create_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    endpoint: &str,
) {
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": name,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "targetConfiguration": {"http": {"passthrough": {
                "endpoint": endpoint,
                "protocolType": "CUSTOM",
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
}

/// Read a resource again until it reports `READY`: the transition is the clock's, so the loop
/// looks for the CONDITION rather than waiting a fixed time.
pub(crate) async fn settled(router: &MultiServiceRouter, uri: &str) {
    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let read = call(router, "bedrock-agentcore", "GET", uri, Value::Null).await;
        if text(&read.body, "status") == "READY" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup {uri:?}: expected the clock-owed transition to READY, last read {}",
            read.text
        );
        tokio::time::sleep(READY_POLL_INTERVAL).await;
    }
}

/// One POST on the target's own path of the gateway publishing `url`, stating `case`.
async fn forward(
    router: &MultiServiceRouter,
    url: &str,
    target: &str,
    case: &str,
    body: &Value,
) -> Answer {
    let rest = url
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
        body.clone(),
        &[(CASE_HEADER, case)],
    )
    .await
}

/// RULE (the suite's own ground): the target below really answers at its function URL, so an
/// assertion about what the gateway forwarded is an assertion about a call that was served.
#[tokio::test]
async fn the_target_answers_at_its_own_function_url() {
    let router = router();
    create_function(&router, "hdtarget", TARGET_HANDLER).await;
    let endpoint = create_function_url(&router, "hdtarget").await;
    let rest = endpoint
        .strip_prefix("https://")
        .expect("the function URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    let answer = dispatch(
        &router,
        "lambda",
        "POST",
        &host,
        &format!("{}/orders", path.trim_end_matches('/')),
        json!({"order": "direct"}),
        &[],
    )
    .await;
    assert_eq!(
        (answer.status, answer.body["reached"].as_bool()),
        (200, Some(true)),
        "the target must answer at {endpoint:?}, got {} with {:?}",
        answer.status,
        answer.text
    );
}

/// RULE: a gateway's interceptors run around the HTTP request it forwards, under the HTTP
/// flavour of their contract — the body base64 under the event's `http` member — and what each
/// one answers decides what the target receives and what the caller reads.
#[tokio::test]
async fn interceptors_run_around_a_forwarded_http_call() {
    let router = router();
    let target_fn = create_function(&router, "httarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "htint", INTERCEPTOR_HANDLER).await;
    let endpoint = create_function_url(&router, "httarget").await;
    assert!(
        endpoint.starts_with("https://") && target_fn.contains("httarget"),
        "setup: the target must publish a function URL, got {endpoint:?} for {target_fn:?}"
    );
    let (gateway_id, url) = create_gateway(
        &router,
        "htgw",
        &interceptor_fn,
        json!(["REQUEST", "RESPONSE"]),
        false,
    )
    .await;
    create_target(&router, &gateway_id, "orders", &endpoint).await;

    // (case, the status the caller reads, whether the target was reached)
    //
    // The rows differ along the point the interception happens at, which half of the answer
    // the output states, and what it asks of the request.
    let rows: [(&str, u16, bool); 7] = [
        // Nothing to apply: the target's own answer, relayed.
        ("plain", 200, true),
        // A transformed body is what the target receives.
        ("body", 200, true),
        // A header the interceptor set is on the request the target observes.
        ("header", 200, true),
        // An answer at the REQUEST point short-circuits the forward, and still passes the
        // RESPONSE point, which here rewrites it.
        ("held", 205, false),
        // The RESPONSE point sees the target's answer and rewrites both halves of it.
        ("reported", 205, true),
        // A status alone, and a status beside a NULL body: the body the gateway had buffered
        // from the target is what the caller reads either way.
        ("status-only", 203, true),
        ("null-body", 203, true),
    ];
    for (case, expected_status, reaches_target) in rows {
        let sent = json!({"order": format!("order-{case}"), "lines": [1, 2, 3]});
        let answer = forward(&router, &url, "orders", case, &sent).await;
        assert_eq!(
            answer.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {} with {:?}",
            answer.status, answer.text
        );
        // What the TARGET saw, for a row that reached it: the answer the caller reads is the
        // target's own unless an interceptor rewrote it, and the rewrite reports it.
        let target_saw = match answer.body.get("saw") {
            Some(saw) => saw
                .get("answeredBodyText")
                .and_then(Value::as_str)
                .map(|text| serde_json::from_str::<Value>(text).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
            None => answer.body.clone(),
        };
        assert_eq!(
            target_saw.get("reached").and_then(Value::as_bool),
            reaches_target.then_some(true),
            "case {case:?}: expected the target to be reached: {reaches_target}, it answered \
             {target_saw}"
        );
        if !reaches_target {
            // The short-circuit answer the RESPONSE point was handed is the interceptor's own,
            // at the status it stated, with no body of any target behind it.
            let saw = &answer.body["saw"];
            assert_eq!(
                (
                    saw["answeredStatus"].as_u64(),
                    saw["answeredBodyText"].as_str()
                ),
                (Some(403), Some(r#"{"held": "by the interceptor"}"#)),
                "case {case:?}: the RESPONSE point must be handed the short-circuit answer, it \
                 reported {saw}"
            );
            continue;
        }
        let delivered = target_saw["seenBody"].as_str().unwrap_or_default();
        let delivered: Value = serde_json::from_str(delivered).unwrap_or(Value::Null);
        assert_eq!(
            delivered.get("order"),
            sent.get("order"),
            "case {case:?}: the caller's own body must reach the target, it saw {delivered}"
        );
        // The method is the caller's own, whatever an interceptor states.
        assert_eq!(
            target_saw["seenMethod"].as_str(),
            Some("POST"),
            "case {case:?}: the target must be reached with the caller's own method, it saw \
             {target_saw}"
        );
        match case {
            // The transformed body REPLACES the body: the target receives the interceptor's
            // own document, and the report inside it says what the interceptor was handed.
            "body" => {
                let seen = delivered["seen"].clone();
                assert_eq!(
                    (
                        seen["version"].as_str(),
                        seen["sections"].clone(),
                        seen["method"].as_str(),
                        seen["hasAnswer"].as_bool(),
                        seen["bodyText"].as_str(),
                    ),
                    (
                        Some("1.0"),
                        json!(["http"]),
                        Some("POST"),
                        Some(false),
                        Some(sent.to_string().as_str()),
                    ),
                    "case {case:?}: the REQUEST point must be handed the call under its HTTP \
                     flavour, it reported {seen}"
                );
                assert!(
                    seen["path"].as_str().unwrap_or_default().contains("/orders"),
                    "case {case:?}: the input must carry the path the caller addressed, it \
                     reported {seen}"
                );
                // The gateway tells the interceptor which gateway it is running for.
                assert_eq!(
                    seen["gatewayArn"].as_str().map(|arn| arn.contains(&gateway_id)),
                    Some(true),
                    "case {case:?}: the client context must name the gateway, it reported {seen}"
                );
            }
            // A header the interceptor set travels to the target beside the caller's own.
            "header" => assert_eq!(
                target_saw["seenHeaders"]["x-minted"].as_str(),
                Some("handed-over"),
                "case {case:?}: a header the interceptor set must reach the target, it saw {}",
                target_saw["seenHeaders"]
            ),
            // The RESPONSE point is handed the answer the target gave, status and body.
            "reported" => {
                let saw = &answer.body["saw"];
                assert_eq!(
                    (
                        saw["hasAnswer"].as_bool(),
                        saw["answeredStatus"].as_u64(),
                        saw["isStreaming"].as_bool(),
                        saw["answeredBodyIsNull"].as_bool(),
                    ),
                    (Some(true), Some(200), Some(false), Some(false)),
                    "case {case:?}: the RESPONSE point must be handed the target's own answer, \
                     it reported {saw}"
                );
            }
            // Neither row states a body, so the body the target answered is still the one the
            // caller reads — only the status changed.
            "status-only" | "null-body" => assert_eq!(
                target_saw.get("reached").and_then(Value::as_bool),
                Some(true),
                "case {case:?}: an answer stating no body must keep the target's own, the \
                 caller read {:?}",
                answer.text
            ),
            _ => {}
        }
    }
}

/// RULE: an interceptor OUTPUT a gateway cannot apply to a forwarded call is an invalid
/// interceptor response and refuses the call as a CLIENT error: the target is never reached
/// and the gateway answers HTTP 400 with its own `{"success": false, "error": …}` document,
/// never a server fault the caller would retry.
///
/// The rows differ along WHICH part of the contract the output broke: the method of a
/// forwarded request, which is the caller's own; a status that is no HTTP status; a body
/// stated outside the encoding this flavour carries; and an output declaring another contract
/// revision.
#[tokio::test]
async fn an_output_a_forward_cannot_apply_fails_the_call() {
    let router = router();
    create_function(&router, "hrtarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "hrint", INTERCEPTOR_HANDLER).await;
    let endpoint = create_function_url(&router, "hrtarget").await;
    let (gateway_id, url) = create_gateway(
        &router,
        "hrgw",
        &interceptor_fn,
        json!(["REQUEST"]),
        false,
    )
    .await;
    create_target(&router, &gateway_id, "orders", &endpoint).await;

    // (case, what the output asks for)
    for (case, asked) in [
        ("method", "another method for the request it was given"),
        ("bad-status", "a status that is no HTTP status"),
        ("bad-body", "a body outside the encoding this flavour carries"),
        ("bad-version", "another contract revision"),
    ] {
        let answer = forward(&router, &url, "orders", case, &json!({"order": case})).await;
        assert_eq!(
            (
                answer.status,
                answer.body["success"].as_bool(),
                answer.body["error"].as_str().unwrap_or_default().to_string(),
            ),
            (
                400,
                Some(false),
                "Received invalid response from interceptor".to_string(),
            ),
            "case {case:?}: an output asking for {asked} must refuse the call as an invalid \
             interceptor response, got {} with {:?}",
            answer.status,
            answer.text
        );
    }
}

/// RULE: the payload filter of an interceptor's input configuration withholds the ANSWER's
/// body from what the RESPONSE point is handed, and nothing else: the answer's shape, the
/// request and the call itself are still carried.
#[tokio::test]
async fn a_payload_filter_withholds_the_answers_body_from_the_input() {
    let router = router();
    create_function(&router, "hftarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "hfint", INTERCEPTOR_HANDLER).await;
    let endpoint = create_function_url(&router, "hftarget").await;
    let (gateway_id, url) = create_gateway(
        &router,
        "hfgw",
        &interceptor_fn,
        json!(["RESPONSE"]),
        true,
    )
    .await;
    create_target(&router, &gateway_id, "orders", &endpoint).await;

    let answer = forward(
        &router,
        &url,
        "orders",
        "filtered",
        &json!({"order": "filtered"}),
    )
    .await;
    let saw = &answer.body["saw"];
    assert_eq!(
        (
            answer.status,
            saw["hasAnswer"].as_bool(),
            saw["answeredStatus"].as_u64(),
            saw["answeredBodyIsNull"].as_bool(),
            saw["bodyText"].as_str(),
        ),
        (
            205,
            Some(true),
            Some(200),
            Some(true),
            Some(r#"{"order":"filtered"}"#),
        ),
        "case \"a filtered answer\": the RESPONSE point must be handed the answer without its \
         body, it reported {saw} ({:?})",
        answer.text
    );
}
