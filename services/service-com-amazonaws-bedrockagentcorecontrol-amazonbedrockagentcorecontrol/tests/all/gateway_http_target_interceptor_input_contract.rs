// SPDX-License-Identifier: CC0-1.0

//! The CONTRACT FIELDS of the input a gateway hands an interceptor around a call it forwards to
//! an HTTP target: the revision the event declares, and the status of the answer the RESPONSE
//! point is interceding on.
//!
//! THE RULE UNDER TEST, one level above the recorded calls:
//!
//! > Every event a gateway hands an interceptor declares the revision of the interceptor
//! > contract it was built under, at the TOP level as `interceptorInputVersion`, beside exactly
//! > one section member naming the call being served — `http` for a request forwarded to an HTTP
//! > target — whose `gatewayRequest` carries the request's `path`, its `httpMethod` and its
//! > base64 `body`, and carries `headers` only where the configuration passes the caller's
//! > headers. At the RESPONSE point the `gatewayResponse` beside it carries the `statusCode` of
//! > the answer the gateway has buffered, whatever that status is. Both are fields of the
//! > CONTRACT rather than of the payload, so the input configuration does not narrow either one:
//! > `passRequestHeaders` governs the request's headers and the payload filter's one selector
//! > withholds the payload field it names (`InterceptorPayloadExclusion`: the response body) and
//! > nothing else.
//!
//! The rows differ along what the rule generalises over: whether the configuration passes the
//! caller's headers, whether its payload filter withholds the answer's body, the method and the
//! body of the call being forwarded, and the status the target answered with.
//!
//! Lambda is mounted beside this service through the suite that stands this pair up
//! ([`crate::gateway_http_target_interceptors`]), so both the interceptor and the target below
//! are real functions: the target answers at a real function URL and every interceptor is
//! invoked through the gateway's in-process callback into this same router.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_http_target_interceptors::{
    create_function, create_function_url, create_gateway_configured, create_target, dispatch,
    router, Answer,
};
use crate::gateway_mcp_endpoint::split_url;

/// The name of the passthrough target every row addresses, and the path it is addressed at.
const TARGET: &str = "catalog";
/// See [`TARGET`].
const AT_TARGET: &str = "echo";

/// The member of the forwarded body that tells the TARGET which status to answer with, so one
/// function serves every status row.
const ANSWER_STATUS: &str = "answerStatus";

/// The member of the forwarded body that asks the RESPONSE interceptor to state a STATUS alone,
/// leaving the body the gateway buffered from the target as it stands.
const STATUS_ONLY: &str = "statusOnly";

/// The TARGET of the forward: a function behind a function URL, answering the status the call
/// asked it for and echoing what it received, so one call shows both what the gateway forwarded
/// and what the gateway then had in hand.
const TARGET_HANDLER: &str = r#"
import json


def handler(event, context):
    try:
        asked = json.loads(event.get("body") or "{}")
    except ValueError:
        asked = {}
    return {
        "statusCode": asked.get("answerStatus") or 200,
        "body": json.dumps({"reached": True, "echoed": asked}, sort_keys=True),
    }
"#;

/// The INTERCEPTOR every row runs: it reports the input it was handed, as the answer the caller
/// reads, so an assertion about the report could not pass unless the gateway really handed it
/// that. Asked for a status alone, it states one and nothing else.
const INTERCEPTOR_HANDLER: &str = r#"
import base64
import json


def _text(body):
    if not isinstance(body, str):
        return None
    return base64.b64decode(body).decode()


def _asked(request):
    try:
        return json.loads(_text(request.get("body")) or "{}")
    except ValueError:
        return {}


def handler(event, context):
    http = event.get("http") or {}
    request = http.get("gatewayRequest") or {}
    answered = http.get("gatewayResponse")
    report = {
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
    }
    if answered is not None and _asked(request).get("statusOnly"):
        return {
            "interceptorOutputVersion": "1.0",
            "http": {"transformedHttpResponse": {"statusCode": 202, "body": None}},
        }
    return {
        "interceptorOutputVersion": "1.0",
        "http": {"transformedHttpResponse": {
            "statusCode": 200,
            "body": base64.b64encode(
                json.dumps({"saw": report}, sort_keys=True).encode()
            ).decode(),
        }},
    }
"#;

/// The input configuration of one row: `passRequestHeaders` as the model requires it, with the
/// payload filter's one selector where the row excludes the answer's body.
fn input_configuration(pass_request_headers: bool, exclude_response_body: bool) -> Value {
    let mut input = json!({"passRequestHeaders": pass_request_headers});
    if exclude_response_body {
        // `InterceptorPayloadFilter$exclude` is `@length(1..1)` and its one selector names a
        // field of `InterceptorPayloadExclusion`, whose only value is this one.
        input["payloadFilter"] = json!({"exclude": [{"field": "RESPONSE_BODY"}]});
    }
    input
}

/// One call on the target's own path of the gateway publishing `url`, by `method`, carrying
/// `body`.
async fn forward(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    method: &str,
    body: Value,
) -> Answer {
    let (host, path) = split_url(case, url);
    let at_target = format!("{}/{TARGET}/{AT_TARGET}", path.trim_end_matches("/mcp"));
    dispatch(
        router,
        "bedrock-agentcore",
        method,
        &host,
        &at_target,
        body,
        &[],
    )
    .await
}

/// What the interceptor reported about the input it was handed, read out of the answer it
/// returned in place of the call.
fn reported(case: &str, answer: &Answer) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the interceptor's own answer must reach the caller, got {} with {:?}",
        answer.status, answer.text
    );
    answer
        .body
        .get("saw")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the interceptor's report, got {:?}", answer.text))
}

/// RULE: the event a REQUEST interceptor of a forwarded HTTP call is handed declares the
/// contract revision at its top level, beside the one `http` section the call is carried under,
/// whatever the call is and whatever the interceptor's input configuration states — which
/// governs the request's `headers` member and nothing else about the event's shape.
#[tokio::test]
async fn the_http_input_declares_the_contract_revision_whatever_the_configuration() {
    let router = router();
    create_function(&router, "hvtarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "hvint", INTERCEPTOR_HANDLER).await;
    let endpoint = create_function_url(&router, "hvtarget").await;

    // Two gateways, differing in the one member of the input configuration that governs what
    // the request section carries: a configuration that passes the caller's headers and one
    // that does not. A filter is on the one that passes them, to show it narrows neither the
    // version nor the request.
    let mut gateways = Vec::new();
    for (case, pass_request_headers, exclude_response_body) in [
        ("headers withheld", false, false),
        ("headers passed, the answer's body filtered", true, true),
    ] {
        let name = format!("hvgw{}", gateways.len());
        let (gateway_id, url) = create_gateway_configured(
            &router,
            &name,
            &interceptor_fn,
            json!(["REQUEST"]),
            input_configuration(pass_request_headers, exclude_response_body),
        )
        .await;
        create_target(&router, &gateway_id, TARGET, &endpoint).await;
        gateways.push((case, pass_request_headers, url));
    }

    // (case, the method the caller reaches the target's path by, the body it sends)
    //
    // The rows differ along what the rule generalises over: the method of the call, and whether
    // it carries a body at all — an empty body is no body, so it is carried as none.
    let calls: [(&str, &str, Value); 3] = [
        ("a POST carrying a document", "POST", json!({"order": "a-9001"})),
        ("a PUT carrying a document", "PUT", json!({"order": "b-9002", "lines": [1, 2]})),
        ("a POST carrying no body at all", "POST", Value::Null),
    ];
    for (configuration, pass_request_headers, url) in &gateways {
        for (call_case, method, sent) in &calls {
            let case = format!("{configuration}, {call_case}");
            let answer = forward(&router, &case, url, method, sent.clone()).await;
            let saw = reported(&case, &answer);
            // The request's members are the contract's: the headers one is carried only where
            // the configuration passes them, and every other one always.
            let request_keys = match pass_request_headers {
                true => json!(["body", "headers", "httpMethod", "path"]),
                false => json!(["body", "httpMethod", "path"]),
            };
            assert_eq!(
                (
                    saw["version"].as_str(),
                    saw["sections"].clone(),
                    saw["requestKeys"].clone(),
                    saw["method"].as_str(),
                    saw["hasAnswer"].as_bool(),
                ),
                (
                    Some("1.0"),
                    json!(["http"]),
                    request_keys.clone(),
                    Some(*method),
                    Some(false),
                ),
                "case {case:?}: the REQUEST point must be handed a version-stamped HTTP event \
                 whose request carries {request_keys}, it reported {saw}"
            );
            assert!(
                saw["path"]
                    .as_str()
                    .unwrap_or_default()
                    .ends_with(&format!("/{TARGET}/{AT_TARGET}")),
                "case {case:?}: the input must carry the path the caller addressed, it reported \
                 {saw}"
            );
            // The body travels as base64 under this flavour, and an empty one as no body.
            assert_eq!(
                saw["bodyText"].as_str(),
                (!sent.is_null()).then(|| sent.to_string()).as_deref(),
                "case {case:?}: the input must carry the body the caller sent, it reported {saw}"
            );
        }
    }
}

/// RULE: the `gatewayResponse` a RESPONSE interceptor of a forwarded HTTP call is handed carries
/// the status of the answer the gateway has buffered, whatever that status is and whether or not
/// the payload filter withholds that answer's body — the filter excludes the payload, not the
/// status — and the interceptor may then state a status alone, which leaves the buffered body as
/// the one the caller reads.
#[tokio::test]
async fn the_buffered_answers_status_reaches_the_response_point_under_every_filter() {
    let router = router();
    create_function(&router, "hstarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "hsint", INTERCEPTOR_HANDLER).await;
    let endpoint = create_function_url(&router, "hstarget").await;

    // Two gateways, differing in the one control that narrows the input: the payload filter that
    // withholds the answer's body, and no filter at all.
    let mut gateways = Vec::new();
    for (case, exclude_response_body) in [
        ("the answer's body filtered", true),
        ("no filter at all", false),
    ] {
        let name = format!("hsgw{}", gateways.len());
        let (gateway_id, url) = create_gateway_configured(
            &router,
            &name,
            &interceptor_fn,
            json!(["RESPONSE"]),
            input_configuration(false, exclude_response_body),
        )
        .await;
        create_target(&router, &gateway_id, TARGET, &endpoint).await;
        gateways.push((case, exclude_response_body, url));
    }

    // The statuses the target answers with: a success, another success, a client refusal and a
    // server failure — a response interceptor exists to tell them apart, so the rows span the
    // classes rather than the one the recording happened to carry.
    let statuses: [u16; 4] = [200, 201, 404, 500];
    for (configuration, filtered, url) in &gateways {
        for status in statuses {
            let case = format!("{configuration}, a target answering {status}");
            let sent = json!({ANSWER_STATUS: status});
            let answer = forward(&router, &case, url, "POST", sent.clone()).await;
            let saw = reported(&case, &answer);
            assert_eq!(
                (
                    saw["version"].as_str(),
                    saw["hasAnswer"].as_bool(),
                    saw["answeredStatus"].as_u64(),
                    saw["answeredBodyIsNull"].as_bool(),
                ),
                (
                    Some("1.0"),
                    Some(true),
                    Some(u64::from(status)),
                    Some(*filtered),
                ),
                "case {case:?}: the RESPONSE point must be handed the target's own status, and \
                 its body only where no filter withholds it, it reported {saw}"
            );
            // Where nothing withholds it, the body is the target's own, which says the answer the
            // status belongs to is the one the target really gave.
            let delivered = saw["answeredBodyText"]
                .as_str()
                .map(|text| serde_json::from_str::<Value>(text).unwrap_or(Value::Null));
            assert_eq!(
                delivered.as_ref().map(|body| body["echoed"].clone()),
                (!*filtered).then(|| sent.clone()),
                "case {case:?}: the answer's body must be the target's own unless the filter \
                 withholds it, it reported {saw}"
            );
        }
        // A status ALONE leaves the buffered body in place: the caller reads the status the
        // interceptor stated and the body the target answered with.
        let case = format!("{configuration}, an interceptor stating a status alone");
        let answer = forward(
            &router,
            &case,
            url,
            "POST",
            json!({STATUS_ONLY: true, ANSWER_STATUS: 201}),
        )
        .await;
        assert_eq!(
            (answer.status, answer.body["reached"].as_bool()),
            (202, Some(true)),
            "case {case:?}: the caller must read the stated status over the target's own body, \
             got {} with {:?}",
            answer.status,
            answer.text
        );
    }
}
