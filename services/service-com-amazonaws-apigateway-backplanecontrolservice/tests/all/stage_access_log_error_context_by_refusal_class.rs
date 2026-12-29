// SPDX-License-Identifier: CC0-1.0

//! What a deployed REST stage SERVES and what it then REPORTS about a refusal it rendered
//! itself, over the refusal CLASSES one uncustomized stage answers.
//!
//! THE RULE UNDER TEST, one level above any one refusal:
//!
//! > A request a deployed REST stage refuses through a built-in gateway response the api has
//! > not customized is answered with exactly the document that response type's own default
//! > template renders and NOTHING past it — no trailing whitespace and no line terminator, for
//! > every response type alike — and every field the stage's own access log reports about that
//! > answer follows the bytes it served: `$context.responseLength` is that body's own byte
//! > count, `$context.error.responseType` names the gateway response type the refusal was
//! > answered through, and `$context.error.message` is the message that body carries, rendered
//! > as the placeholder a field with no value takes for a class the gateway sets no message for
//! > and for a request no gateway response refused at all.
//!
//! Why it matters: a client that byte-compares a refusal document, hashes it or checks it
//! against the announced length reads one byte more than the service sent for every byte
//! appended past the document — and because the stage derives `$context.responseLength` from
//! the body it served, an operator's size assertion over the access log diverges in the same
//! place, so one appended terminator is wrong twice.
//!
//! The rows span what the rule generalises over: the refusal CLASS and its status (a `403` for
//! a path the deployment holds no method for, a `429` the stage's own method throttle sheds, two
//! distinct `500`s), BOTH serializations of a default body (the response type's own compact
//! template and the envelope the service serializes itself, whose member separator carries a
//! space), a class the gateway sets a sentence for and one it sets NONE for (whose body is the
//! JSON literal `null` the default template renders, and whose logged message is therefore the
//! placeholder), and — as the control — a request the method SERVED, which is the integration's
//! own document and names no gateway response at all. No two rows share a byte count, so no
//! row's expected length can stand in for another's.
//!
//! The sibling suites pin neighbouring halves, and this one is deliberately the join of them:
//! [`crate::stage_access_log_refusal_context`] and [`crate::stage_access_log_error_response_type`]
//! report `$context.error.responseType` over the steps that author an answer, with no reading of
//! the bytes served; [`crate::stage_access_log_refusal_response_length`] reports the length over
//! the authorizer-validation and api-key classes;
//! [`crate::served_refusal_body_terminator_by_class`] reads the served bytes with no log read; and
//! [`crate::stage_integration_fault_bodies`] the bodies a BACKEND's own failure earns. What is
//! only here is `$context.error.message` — which nothing else asserts — and the PAIRING of the
//! logged length with the bytes the caller received, measured on the answer rather than on the
//! document the renderer meant to send, over the throttled and unplaceable-route classes too.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the model
//! carries the gateway-response SURFACE only (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists `MISSING_AUTHENTICATION_TOKEN`,
//! `THROTTLED`, `AUTHORIZER_CONFIGURATION_ERROR` and `API_CONFIGURATION_ERROR` among its
//! values) and nothing of any body. `$context.error.responseType`, `$context.error.message` and
//! `$context.responseLength` are access-log variables, named in the format
//! `AccessLogSettings$format` carries.
//!
//! Only a cross-service suite can pin this: the api and its stage are API Gateway's and the
//! group the records land in is CloudWatch Logs'. The harness is the `stage_access_logging`
//! suite's, reused rather than stood up a second way; nothing is written into a store by hand.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::member;
use crate::stage_access_logging::{
    apigw, configure_access_logging, create_log_group, delivered, emulator, install_account_role,
    invoke_presenting,
};
use crate::stage_internal_error_class::{not_a_function_uri, IDENTITY_HEADER, IDENTITY_VALUE};

/// The stage the api is deployed to, and the destination its access logging names.
const STAGE: &str = "logged";
const GROUP: &str = "/apigw/access/error-context";

/// The format the stage renders each record by: a JSON document carrying the request's own id
/// — `AccessLogSettings$format` requires `$context.requestId`, which is what ties a record to
/// the request that earned it — beside the status, the size reported for the answer and the two
/// error-context fields a refusal is described by.
const FORMAT: &str = concat!(
    r#"{"requestId":"$context.requestId","status":"$context.status","#,
    r#""responseLength":"$context.responseLength","#,
    r#""responseType":"$context.error.responseType","#,
    r#""message":"$context.error.message"}"#
);

/// What a field the stage resolved no value for renders as, which is what a class the gateway
/// sets no message for and a request no gateway response refused are reported with: the single
/// hyphen the Common Log Format writes an absent field as, spelled here rather than read off the
/// renderer so the expectation is independent of it.
const UNRESOLVED: &str = "-";

/// The media type the served method declares its response template for.
const JSON: &str = "application/json";

/// The routes the rows address.
const SERVED_ROUTE: &str = "open";
const SHED_ROUTE: &str = "shed";
const GATED_ROUTE: &str = "gated";
const UNMAPPED_ROUTE: &str = "unmapped";

/// The `methodSettings` key of the shed route, as a patch path spells one: the method's own
/// resource path with its separator escaped, then its verb.
const ESCAPED_SHED_ROUTE: &str = "~1shed";

/// The document the served `MOCK` method answers from its own response template.
const SERVED_DOCUMENT: &str = r#"{"served":true}"#;

/// The whole body of each refusal: the document that response type's own default rendering
/// produced, with nothing standing past it. The two the service serializes ITSELF carry a space
/// after the member separator; the ones the response type's own default template renders carry
/// none, and the class the gateway sets no message for renders the JSON literal.
const NO_ROUTE_DOCUMENT: &str = "{\"message\":\"Missing Authentication Token\"}";
const THROTTLED_DOCUMENT: &str = "{\"message\":\"Too Many Requests\"}";
const NO_AUTHORIZER_DECISION_DOCUMENT: &str = "{\"message\":null}";
const CONFIGURATION_ERROR_DOCUMENT: &str = "{\"message\": \"Internal server error\"}";

/// One request this suite sends to the deployed stage, and the whole answer plus the whole
/// record the rule owes it.
struct Row {
    case: &'static str,
    /// The path within the stage, with its leading separator.
    path: &'static str,
    /// The headers the request presents beside the media type.
    headers: &'static [(&'static str, &'static str)],
    status: u16,
    /// The body VERBATIM: the document the answer's rendering produced, which is the whole of
    /// it, and whose byte count the stage has to report.
    document: &'static str,
    /// The gateway response type the refusal was answered through, as
    /// `$context.error.responseType` names it, or the placeholder for a request no gateway
    /// response refused.
    response_type: &'static str,
    /// The message that body carries, as `$context.error.message` reports it, or the
    /// placeholder for a class that carries none.
    message: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a path the deployment holds no method for",
        path: "/nowhere",
        headers: &[],
        status: 403,
        document: NO_ROUTE_DOCUMENT,
        response_type: "MISSING_AUTHENTICATION_TOKEN",
        message: "Missing Authentication Token",
    },
    Row {
        case: "a request the stage's own method throttle sheds",
        path: "/shed",
        headers: &[],
        status: 429,
        document: THROTTLED_DOCUMENT,
        response_type: "THROTTLED",
        message: "Too Many Requests",
    },
    Row {
        case: "a method whose authorizer produced no decision",
        path: "/gated",
        headers: &[(IDENTITY_HEADER, IDENTITY_VALUE)],
        status: 500,
        document: NO_AUTHORIZER_DECISION_DOCUMENT,
        response_type: "AUTHORIZER_CONFIGURATION_ERROR",
        // The gateway sets no error message for this class, so the body carries the JSON
        // literal rather than a sentence and the field resolves to nothing.
        message: UNRESOLVED,
    },
    Row {
        case: "a method whose integration the stage cannot perform",
        path: "/unmapped",
        headers: &[],
        status: 500,
        document: CONFIGURATION_ERROR_DOCUMENT,
        response_type: "API_CONFIGURATION_ERROR",
        message: "Internal server error",
    },
    Row {
        case: "the method the stage serves",
        path: "/open",
        headers: &[],
        status: 200,
        document: SERVED_DOCUMENT,
        // No gateway response refused this request and it is no error, so both error-context
        // fields resolve to nothing.
        response_type: UNRESOLVED,
        message: UNRESOLVED,
    },
];

/// RULE: every refusal an uncustomized stage renders is served as the document its response
/// type's own default template produced and nothing past it, and the stage's own access log
/// reports that body's byte count, the response type that fired and the message the body
/// carries.
#[tokio::test]
async fn every_refusal_class_is_logged_with_the_context_of_the_body_it_served() {
    let router = emulator();
    let api = deployed(&router).await;
    install_account_role(&router).await;
    create_log_group(&router, GROUP).await;
    configure_access_logging(&router, &api, STAGE, GROUP, FORMAT).await;
    shed_the_throttled_route(&router, &api).await;

    for row in ROWS {
        let case = row.case;
        let answered = invoke_presenting(&router, &api, STAGE, "GET", row.path, row.headers).await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        let served = answered.text();
        assert_eq!(
            served, row.document,
            "case {case:?}: expected the body {:?} byte for byte, got {served:?}",
            row.document
        );
        // Nothing past the document: a line feed, a carriage return or a space would be
        // whitespace the JSON parser ignores but the caller still received.
        assert_eq!(
            served.trim_end(),
            served,
            "case {case:?}: expected nothing past the document, got {served:?}"
        );
        let document: Value = serde_json::from_str(&served).unwrap_or_else(|error| {
            panic!("case {case:?}: expected one JSON document, got {served:?}: {error}")
        });
        assert!(
            document.is_object(),
            "case {case:?}: expected a JSON object, got {document}"
        );

        let request_id = answered
            .request_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the answer named no request id"));
        let record = record_for(&router, case, &request_id).await;
        // The size the stage reports is the body's own byte count — the count the caller
        // measured on the bytes it received, not on the document the renderer meant to send.
        for (field, want) in [
            ("status", row.status.to_string()),
            ("responseLength", served.len().to_string()),
            ("responseType", row.response_type.to_string()),
            ("message", row.message.to_string()),
        ] {
            let reported = record
                .get(field)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no {field:?} in the record {record}"));
            assert_eq!(
                reported, want,
                "case {case:?}: expected {field} {want:?} for the {} byte body {served:?}, got \
                 {reported:?}",
                served.len()
            );
        }
    }
}

/// The one access-log record the stage wrote for the request `request_id`, parsed as the JSON
/// document [`FORMAT`] renders.
async fn record_for(router: &MultiServiceRouter, case: &str, request_id: &str) -> Value {
    let records = delivered(router, GROUP)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no group {GROUP:?} at all"));
    let mut written = records.iter().filter_map(|record| {
        let document: Value = serde_json::from_str(record).ok()?;
        (document.get("requestId").and_then(Value::as_str) == Some(request_id)).then_some(document)
    });
    let record = written
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: no record for {request_id:?} in {records:?}"));
    assert!(
        written.next().is_none(),
        "case {case:?}: expected one record for {request_id:?}, got several in {records:?}"
    );
    record
}

/// Close the shed route outright: the pair AWS publishes as the way to admit nothing through
/// one method of a stage, so the `429` row is refused however fast the host runs.
async fn shed_the_throttled_route(router: &MultiServiceRouter, api: &str) {
    apigw(
        router,
        "UpdateStage throttling",
        "PATCH",
        &format!("/restapis/{api}/stages/{STAGE}"),
        Some(json!({
            "patchOperations": [
                {
                    "op": "replace",
                    "path": format!("/{ESCAPED_SHED_ROUTE}/GET/throttling/rateLimit"),
                    "value": "0",
                },
                {
                    "op": "replace",
                    "path": format!("/{ESCAPED_SHED_ROUTE}/GET/throttling/burstLimit"),
                    "value": "0",
                },
            ],
        })),
        200,
    )
    .await;
}

/// The api every row addresses, deployed to [`STAGE`]: the method the stage serves, the one its
/// own throttle then closes, the one gated by an authorizer that can produce no decision, and
/// the one whose `MOCK` integration has no integration response for the call. Answers the api
/// id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let created = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "access-log-error-context" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");

    // An authorizer whose `authorizerUri` names no function to invoke: the call it gates earns
    // no decision at all, which is the class the gateway sets no error message for.
    let authorizer = apigw(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "undecided",
            "type": "TOKEN",
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
            "authorizerUri": not_a_function_uri(),
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");

    for (route, authorized) in [
        (SERVED_ROUTE, None),
        (SHED_ROUTE, None),
        (GATED_ROUTE, Some(authorizer.as_str())),
    ] {
        let method = match authorized {
            Some(authorizer) => {
                json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })
            }
            None => json!({ "authorizationType": "NONE" }),
        };
        serving_route(router, &api, &root, route, method).await;
    }
    // The route whose integration the stage cannot perform: a `MOCK` with no integration
    // response for the call, so nothing selects what to answer with.
    let unmapped = resource(router, &api, &root, UNMAPPED_ROUTE).await;
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{unmapped}/methods/GET"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{unmapped}/methods/GET/integration"),
        Some(json!({ "type": "MOCK" })),
        201,
    )
    .await;

    apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    api
}

/// A `GET` under the root at `route` carrying `method` — the authorization the row's refusal
/// comes from — behind a `MOCK` integration answering [`SERVED_DOCUMENT`], so a row that is
/// refused is refused by the gate rather than by a method that answers nothing.
async fn serving_route(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    route: &str,
    method: Value,
) {
    let resource = resource(router, api, root, route).await;
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(method),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        })),
        201,
    )
    .await;
    apigw(
        router,
        "PutMethodResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegrationResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"),
        Some(json!({ "responseTemplates": { JSON: SERVED_DOCUMENT } })),
        201,
    )
    .await;
}

/// One child of the root at `path_part`, answering its resource id.
async fn resource(router: &MultiServiceRouter, api: &str, root: &str, path_part: &str) -> String {
    let created = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": path_part })),
        201,
    )
    .await;
    member("CreateResource", &created, "id")
}
