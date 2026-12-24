// SPDX-License-Identifier: CC0-1.0

//! WHICH GATEWAY RESPONSE a deployed REST stage names in its access log for a request it
//! refused.
//!
//! RULE under test, one level above any one refusal:
//!
//! > The `$context.error.responseType` a stage renders into its access-log record is the
//! > `GatewayResponseType` the request was answered THROUGH — whichever step of serving took the
//! > refusal (the route, the api key, the authorizer, the request validator, the stage's own
//! > throttle) — and a request no gateway response of the api answered names none, so the
//! > variable renders the one-character placeholder a field with no value is written as.
//!
//! Why it matters: the gateway response type is the unit `PutGatewayResponse` customizes and the
//! only name that tells two refusals answered with ONE status apart — the `403` of a route that
//! cannot be placed from the `403` of a missing api key — so an operator reading the stage's
//! access log can tell from the record which response type to customize, which a status alone
//! never says. Nothing a reader of the ANSWER holds names it either: one status is shared by
//! several response types and one exception class by more.
//!
//! The rows differ along what the rule generalises over: WHICH STEP of serving refused the
//! request, and so which response type the record has to name — five distinct types across the
//! routing, api-key, authorization, validation and throttling steps, two of which answer the SAME
//! status (`403`) and therefore cannot stand in for each other — beside the method that IS
//! served, which names no type at all.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the gateway
//! response SURFACE is modelled (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists every type a row names), while
//! `$context.error.responseType` is the stage's own access-log variable, named in the format
//! `AccessLogSettings$format` carries.
//!
//! Only a cross-service suite can pin this: the api, its authorizer, its validator and the stage
//! are API Gateway's, and the group the records land in is CloudWatch Logs'. The harness is the
//! `stage_access_logging` suite's, reused rather than stood up a second way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::member;
use crate::stage_access_logging::{
    apigw, configure_access_logging, create_log_group, delivered, emulator, install_account_role,
    invoke_presenting,
};
use crate::stage_internal_error_class::not_a_function_uri;

/// The stage the api is deployed to.
const STAGE: &str = "typed";

/// The destination the stage's access logging names.
const GROUP: &str = "/apigw/access/typed";

/// The format each record is rendered by: the request's own id — which ties a record to the
/// request that earned it, and which `AccessLogSettings$format` requires — the status the stage
/// answered with, and the gateway response that answer was rendered through.
const FORMAT: &str = "$context.requestId $context.status $context.error.responseType";

/// The one character an access-log field with no value is written as, which is what a request no
/// gateway response answered renders for the response type.
const UNRESOLVED: &str = "-";

/// The media type the methods declare a template for.
const JSON: &str = "application/json";

/// The routes the rows address: the served method, the one requiring an api key, the one behind a
/// `TOKEN` authorizer, the one behind a parameters validator and the one the stage's own throttle
/// closes.
const SERVED_ROUTE: &str = "open";
const KEYED_ROUTE: &str = "keyed";
const GATED_ROUTE: &str = "gated";
const VALIDATED_ROUTE: &str = "validated";
const SHED_ROUTE: &str = "shed";

/// The document the `MOCK` integration behind every route answers when the gate lets the call
/// through, so a refused row is refused by the gate rather than by a method that answers nothing.
const SERVED_DOCUMENT: &str = r#"{"served":"open"}"#;

/// The query-string parameter the validated route declares REQUIRED, which no row carries.
const REQUIRED_PARAMETER: &str = "tenant";

/// One request this suite sends to the deployed stage, and what the stage's record of it has to
/// name.
struct Row {
    case: &'static str,
    /// The path within the stage, with its leading separator.
    path: &'static str,
    status: u16,
    /// The `GatewayResponseType` the record names, or [`UNRESOLVED`] for a request no gateway
    /// response of the api answered.
    response_type: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a route the deployment holds no method for",
        path: "/nowhere",
        status: 403,
        response_type: "MISSING_AUTHENTICATION_TOKEN",
    },
    Row {
        // The SAME status as the row above, through a different response type: the record is
        // what tells the two apart.
        case: "a key-required method reached with no key",
        path: "/keyed",
        status: 403,
        response_type: "INVALID_API_KEY",
    },
    Row {
        case: "a CUSTOM-authorized method carrying nothing at its identity source",
        path: "/gated",
        status: 401,
        response_type: "UNAUTHORIZED",
    },
    Row {
        case: "a method whose validator requires a parameter the request does not carry",
        path: "/validated",
        status: 400,
        response_type: "BAD_REQUEST_PARAMETERS",
    },
    Row {
        case: "a method the stage's own throttle admits nothing for",
        path: "/shed",
        status: 429,
        response_type: "THROTTLED",
    },
    Row {
        case: "the open method of the same deployment",
        path: "/open",
        status: 200,
        response_type: UNRESOLVED,
    },
];

/// RULE: the access-log record of a refused request names the gateway response type the refusal
/// was answered through, and the record of a request no gateway response answered names none.
#[tokio::test]
async fn the_access_log_names_the_gateway_response_a_refusal_was_answered_through() {
    let router = emulator();
    let api = deployed(&router).await;
    install_account_role(&router).await;
    create_log_group(&router, GROUP).await;
    configure_access_logging(&router, &api, STAGE, GROUP, FORMAT).await;

    for row in ROWS {
        let case = row.case;
        let answered = invoke_presenting(&router, &api, STAGE, "GET", row.path, &[]).await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        let request_id = answered
            .request_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the answer named no request id"));

        let records = delivered(&router, GROUP)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: no group {GROUP:?} at all"));
        let record = records
            .iter()
            .find(|record| record.starts_with(&request_id))
            .unwrap_or_else(|| {
                panic!("case {case:?}: no record for the request {request_id:?} in {records:?}")
            });
        let expected = format!(
            "{request_id} {status} {response_type}",
            status = row.status,
            response_type = row.response_type
        );
        assert_eq!(
            record, &expected,
            "case {case:?}: expected the record {expected:?} naming the response type {:?}, got \
             {record:?}",
            row.response_type
        );
    }
}

/// The api every row addresses: the five routes above, deployed to [`STAGE`], with the throttle
/// that closes [`SHED_ROUTE`] patched onto the stage afterwards — a `methodSettings` entry is read
/// per request, so it is in force for the stage the deployment released. Answers the api id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let created = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "access-log-error-response-type" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");

    // "It will invoke the authorizer's Lambda function when there is a match. Otherwise, it will
    // return a 401 Unauthorized response without calling the Lambda function"
    // (`smithy_query(query="doc", shape="Authorizer", member="identityValidationExpression")`): no
    // row carries the identity source at all, so the authorizer names no function to invoke.
    let gate = apigw(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "typed-gate",
            "type": "TOKEN",
            "identitySource": "method.request.header.Authorization",
            "authorizerUri": not_a_function_uri(),
        })),
        201,
    )
    .await;
    let gate = member("CreateAuthorizer", &gate, "id");

    // `RequestValidator$validateRequestParameters`: the half that checks the parameters the
    // method declares required, which is what the validated route's refusal comes from.
    let validator = apigw(
        router,
        "CreateRequestValidator",
        "POST",
        &format!("/restapis/{api}/requestvalidators"),
        Some(json!({
            "name": "parameters",
            "validateRequestBody": false,
            "validateRequestParameters": true,
        })),
        201,
    )
    .await;
    let validator = member("CreateRequestValidator", &validator, "id");

    for (route, request) in [
        (SERVED_ROUTE, json!({ "authorizationType": "NONE" })),
        (SHED_ROUTE, json!({ "authorizationType": "NONE" })),
        (
            KEYED_ROUTE,
            json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
        ),
        (
            GATED_ROUTE,
            json!({ "authorizationType": "CUSTOM", "authorizerId": gate }),
        ),
        (
            VALIDATED_ROUTE,
            json!({
                "authorizationType": "NONE",
                "requestParameters": {
                    format!("method.request.querystring.{REQUIRED_PARAMETER}"): true,
                },
                "requestValidatorId": validator,
            }),
        ),
    ] {
        mock_route(router, &api, &root, route, request).await;
    }

    apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // A burst of no requests admits nothing, which closes that one method of the stage while
    // leaving every other row's route served.
    apigw(
        router,
        "UpdateStage throttling",
        "PATCH",
        &format!("/restapis/{api}/stages/{STAGE}"),
        Some(json!({
            "patchOperations": [
                {
                    "op": "replace",
                    "path": format!("/~1{SHED_ROUTE}/GET/throttling/rateLimit"),
                    "value": "0",
                },
                {
                    "op": "replace",
                    "path": format!("/~1{SHED_ROUTE}/GET/throttling/burstLimit"),
                    "value": "0",
                },
            ],
        })),
        200,
    )
    .await;
    api
}

/// A `GET` on a child of the root carrying `request` — the gate the row's refusal comes from —
/// behind a `MOCK` integration answering [`SERVED_DOCUMENT`].
async fn mock_route(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    route: &str,
    request: Value,
) {
    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": route })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(request),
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
