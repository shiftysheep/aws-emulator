// SPDX-License-Identifier: CC0-1.0

//! What a deployed REST stage's access-log record says about a request API Gateway itself
//! answered: WHICH gateway response the answer was authored through, what the call's own
//! AUTHORIZER failed with, and WHICH resource path a request that matched none reports.
//!
//! Three rules under test, each one level above any single refusal:
//!
//! > 1. `$context.error.responseType` is the `GatewayResponseType` the answer was authored
//! >    THROUGH — whichever step took it — and that holds for a server-side fault of the call's
//! >    own performance too: an answer API Gateway WORDED ITSELF because the integration
//! >    produced none it could use is authored through a gateway response like every refusal,
//! >    and for a fault the service places in no specific type that is the fallback for the
//! >    whole 5xx class. Only the BACKEND's own answer, passed through or mapped, is authored
//! >    through none, so the variable then renders the one character a field with no value is
//! >    written as.
//! > 2. `$context.authorizer.error` carries API Gateway's one fixed sentence for a call whose
//! >    AUTHORIZER produced no decision — the authorizer that ran and returned no usable policy,
//! >    and the authorizer the gateway could not call at all. Every other answer of the stage,
//! >    including the `401` of a request whose identity source carried nothing, is no failure OF
//! >    an authorizer and carries nothing.
//! > 3. `$context.resourcePath` is the deployed TEMPLATE the request matched, and — for a
//! >    request that matched no resource of the deployment, which has no resource path at all —
//! >    the stage-qualified request path: the stage addressed, then the path asked for within
//! >    it.
//!
//! Why each matters: the response type is the field operators classify refusals by, so a
//! throttle, an unplaceable route, an authorizer failure and a backend fault that all differ on
//! the wire must not collapse into one unclassified record; the authorizer error is the only
//! place the gateway surfaces WHY an authorizer-backed request failed; and the stage prefix is
//! the only cue a record gives that a request matched nothing, so dropping it makes the line
//! indistinguishable from one for a resource of that very name.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers. The
//! response-type VOCABULARY is modelled —
//! `smithy_query(query="shape", shape="com.amazonaws.apigateway#GatewayResponseType")` lists
//! every type a row names — and `AccessLogSettings$format` is "a single line format of the
//! access logs of data, as specified by selected $context variables".
//!
//! The rows differ along what each rule generalises over: WHICH step of serving authored the
//! answer (the route, the authorizer's own failure, the authorizer the gateway cannot call, the
//! integration whose answer the gateway could not use, and the method that is served), whether
//! the answer is API Gateway's or the backend's, and — for the path — the shape of the resource
//! a request matched or failed to match (one segment, nested, parameterised, absent at one
//! depth and at two) across both stages of the api.
//!
//! Only a cross-service suite can pin this: the api, its authorizer and its stages are API
//! Gateway's, the runs that fail are AWS Lambda's, and the group every record lands in is
//! CloudWatch Logs'. The harness is the `stage_access_logging` suite's, reused rather than stood
//! up a second way.

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::{
    apigw, lambda, member, package, wait_until_active, FUNCTION_TIMEOUT, HANDLER, REGION, ROLE,
};
use crate::stage_access_logging::{
    configure_access_logging, create_log_group, delivered, emulator, install_account_role,
    invoke_presenting,
};
use crate::stage_internal_error_class::not_a_function_uri;

/// The two stages the api is deployed to, so WHICH stage an unplaced request was addressed to
/// is a row rather than a constant of the suite.
const LIVE: &str = "live";
const EDGE: &str = "edge";

/// The destination each stage's access logging names.
const LIVE_GROUP: &str = "/apigw/refusal-context/live";
const EDGE_GROUP: &str = "/apigw/refusal-context/edge";

/// The format both stages render their records by: the request's own id — which ties a record to
/// the request that earned it, and which `AccessLogSettings$format` requires of a format at all —
/// the status answered, the gateway response the answer was authored through, the resource path
/// reported and what the call's authorizer failed with.
const FORMAT: &str = concat!(
    r#"{"requestId":"$context.requestId","status":"$context.status","#,
    r#""type":"$context.error.responseType","#,
    r#""resourcePath":"$context.resourcePath","#,
    r#""authorizerError":"$context.authorizer.error"}"#
);

/// The one character an access-log field with no value is written as, which is what a request no
/// gateway response authored the answer to renders for the response type, and what every request
/// whose authorizer did not fail renders for the authorizer error.
const UNRESOLVED: &str = "-";

/// API Gateway's one fixed sentence for a call whose authorizer produced no decision.
const AUTHORIZER_ERROR: &str = "Execution failed due to an authorizer error";

/// The function the `/guarded` route's `TOKEN` authorizer names: it RAISES, so the authorizer
/// ran and returned no policy at all.
const AUTHORIZER_FUNCTION: &str = "apigw-refusal-context-authorizer";

/// The function the `/broken` route proxies to: it returns a document whose `body` is not a
/// string, which is no proxy response API Gateway can read.
const BROKEN_FUNCTION: &str = "apigw-refusal-context-broken";

/// The handler of [`AUTHORIZER_FUNCTION`]: a run that errors, which is an authorizer that
/// returned no policy.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    raise RuntimeError("this authorizer cannot decide")
"#;

/// The handler of [`BROKEN_FUNCTION`]: "if the response is not in this format, API Gateway
/// returns a 502 Bad Gateway error response" — a `body` that is no string is such an answer.
const BROKEN_SOURCE: &str = r#"
def lambda_handler(event, context):
    return {"statusCode": 200, "body": {"not": "a string"}}
"#;

/// The media type the served method declares a template for.
const JSON: &str = "application/json";

/// The document the served `MOCK` method answers, so the served row is served by a method rather
/// than by a gate that answers nothing.
const SERVED_DOCUMENT: &str = r#"{"served":true}"#;

/// The header a `TOKEN` authorizer's identity source names, and the token a row presents at it.
const IDENTITY_HEADER: &str = "authorization";
const IDENTITY_TOKEN: &str = "a-token";

/// One request this suite sends, and what the record of it has to name.
struct Row {
    case: &'static str,
    /// The path within the stage, with its leading separator.
    path: &'static str,
    /// The headers the request presents, which is what decides whether the `/guarded` route's
    /// authorizer is called at all.
    presented: &'static [(&'static str, &'static str)],
    status: u16,
    /// The `GatewayResponseType` the record names, or [`UNRESOLVED`] for an answer no gateway
    /// response of the api authored.
    response_type: &'static str,
    /// The `$context.authorizer.error` the record names, or [`UNRESOLVED`] where the call's
    /// authorizer did not fail.
    authorizer_error: &'static str,
}

/// The rows of the first two rules: the steps that author an answer, and the one row each rule's
/// negative half needs.
const ROWS: &[Row] = &[
    Row {
        case: "the served method of the same deployment",
        path: "/open",
        presented: &[],
        status: 200,
        response_type: UNRESOLVED,
        authorizer_error: UNRESOLVED,
    },
    Row {
        case: "a route the deployment holds no method for",
        path: "/nowhere",
        presented: &[],
        status: 403,
        response_type: "MISSING_AUTHENTICATION_TOKEN",
        authorizer_error: UNRESOLVED,
    },
    Row {
        // The authorizer is not CALLED at all, so this is no failure of one: the boundary of
        // the authorizer-error rule, on the very route whose authorizer fails below.
        case: "a CUSTOM-authorized method carrying nothing at its identity source",
        path: "/guarded",
        presented: &[],
        status: 401,
        response_type: "UNAUTHORIZED",
        authorizer_error: UNRESOLVED,
    },
    Row {
        case: "a CUSTOM-authorized method whose authorizer function errors",
        path: "/guarded",
        presented: &[(IDENTITY_HEADER, IDENTITY_TOKEN)],
        status: 500,
        response_type: "AUTHORIZER_FAILURE",
        authorizer_error: AUTHORIZER_ERROR,
    },
    Row {
        // The SAME status as the row above, through a different response type, and the second
        // class of authorizer that produced no decision.
        case: "a CUSTOM-authorized method whose authorizer names no function to call",
        path: "/unreachable",
        presented: &[(IDENTITY_HEADER, IDENTITY_TOKEN)],
        status: 500,
        response_type: "AUTHORIZER_CONFIGURATION_ERROR",
        authorizer_error: AUTHORIZER_ERROR,
    },
    Row {
        // API Gateway's OWN answer to a run whose return value is no proxy response: a fault of
        // the call's performance, which the service places in no specific response type.
        case: "a proxy method whose function returns no proxy response",
        path: "/broken",
        presented: &[],
        status: 502,
        response_type: "DEFAULT_5XX",
        authorizer_error: UNRESOLVED,
    },
];

/// RULES 1 and 2: the record of an answer API Gateway authored names the gateway response it was
/// authored through — a fault of the call's own performance included — and the record of a call
/// whose authorizer produced no decision names what that authorizer failed with.
#[tokio::test]
async fn the_access_log_names_the_gateway_response_and_the_authorizer_failure() {
    let router = emulator();
    let api = deployed(&router).await;
    install_account_role(&router).await;
    create_log_group(&router, LIVE_GROUP).await;
    configure_access_logging(&router, &api, LIVE, LIVE_GROUP, FORMAT).await;

    for row in ROWS {
        let case = row.case;
        let answered = invoke_presenting(&router, &api, LIVE, "GET", row.path, row.presented).await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        let record = record_of(&router, case, LIVE_GROUP, &answered).await;
        assert_eq!(
            field(case, &record, "type"),
            row.response_type,
            "case {case:?}: expected the record to name the response type {:?}, got {record}",
            row.response_type
        );
        assert_eq!(
            field(case, &record, "authorizerError"),
            row.authorizer_error,
            "case {case:?}: expected the record to name the authorizer error {:?}, got {record}",
            row.authorizer_error
        );
    }
}

/// One request of the path rule, and the resource path its record has to name.
struct PathRow {
    case: &'static str,
    /// The stage the request is addressed to.
    stage: &'static str,
    /// The destination THAT stage names.
    group: &'static str,
    /// The path asked for within the stage.
    asked_for: &'static str,
    /// The `$context.resourcePath` the record has to carry.
    resource_path: &'static str,
}

/// The rows of the path rule: the shapes of a matched resource beside the shapes of one the
/// deployment holds nothing for, across both stages.
const PATH_ROWS: &[PathRow] = &[
    PathRow {
        case: "a one-segment resource the deployment holds",
        stage: LIVE,
        group: LIVE_GROUP,
        asked_for: "/open",
        resource_path: "/open",
    },
    PathRow {
        case: "a nested resource the deployment holds",
        stage: LIVE,
        group: LIVE_GROUP,
        asked_for: "/deep/open",
        resource_path: "/deep/open",
    },
    PathRow {
        case: "a parameterised resource the deployment holds",
        stage: LIVE,
        group: LIVE_GROUP,
        asked_for: "/items/42",
        resource_path: "/items/{id}",
    },
    PathRow {
        case: "a one-segment route the deployment holds nothing for",
        stage: LIVE,
        group: LIVE_GROUP,
        asked_for: "/nowhere",
        resource_path: "/live/nowhere",
    },
    PathRow {
        case: "a nested route the deployment holds nothing for",
        stage: LIVE,
        group: LIVE_GROUP,
        asked_for: "/deep/nowhere",
        resource_path: "/live/deep/nowhere",
    },
    PathRow {
        case: "an unplaced route on the api's other stage",
        stage: EDGE,
        group: EDGE_GROUP,
        asked_for: "/nowhere",
        resource_path: "/edge/nowhere",
    },
    PathRow {
        case: "a resource the deployment holds, on the api's other stage",
        stage: EDGE,
        group: EDGE_GROUP,
        asked_for: "/items/7",
        resource_path: "/items/{id}",
    },
];

/// RULE 3: the record names the deployed template a request matched, and the stage-qualified
/// request path for one that matched no resource at all.
#[tokio::test]
async fn the_access_log_names_the_matched_template_or_the_stage_qualified_path() {
    let router = emulator();
    let api = deployed(&router).await;
    install_account_role(&router).await;
    create_log_group(&router, LIVE_GROUP).await;
    create_log_group(&router, EDGE_GROUP).await;
    configure_access_logging(&router, &api, LIVE, LIVE_GROUP, FORMAT).await;
    configure_access_logging(&router, &api, EDGE, EDGE_GROUP, FORMAT).await;

    for row in PATH_ROWS {
        let case = row.case;
        let answered =
            invoke_presenting(&router, &api, row.stage, "GET", row.asked_for, &[]).await;
        let record = record_of(&router, case, row.group, &answered).await;
        assert_eq!(
            field(case, &record, "resourcePath"),
            row.resource_path,
            "case {case:?}: expected the record to name the resource path {:?}, got {record}",
            row.resource_path
        );
    }
}

/// The record `group` holds for the request `answered` was the answer to, as the JSON
/// [`FORMAT`] renders.
async fn record_of(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    answered: &crate::stage_access_logging::Answered,
) -> Value {
    let request_id = answered
        .request_id
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the answer named no request id"));
    let records = delivered(router, group)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no group {group:?} at all"));
    let record = records
        .iter()
        .find(|record| record.contains(&request_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: no record for the request {request_id:?} in {records:?}")
        });
    serde_json::from_str(record).unwrap_or_else(|error| {
        panic!("case {case:?}: the record {record:?} is not the JSON the format is: {error}")
    })
}

/// The member `name` of one rendered record, as text.
fn field(case: &str, record: &Value, name: &str) -> String {
    record
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {name:?} in the record {record}"))
        .to_string()
}

/// The whole setup: the two functions, the api with the routes every row addresses, and a
/// deployment released to both stages. Answers the api id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let authorizer_arn = function(router, AUTHORIZER_FUNCTION, AUTHORIZER_SOURCE).await;
    let broken_arn = function(router, BROKEN_FUNCTION, BROKEN_SOURCE).await;
    let account = engine::emulator_account_id();

    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "access-log-refusal-context" })),
        201,
    )
    .await;
    let root = member("CreateRestApi", &api, "rootResourceId");
    let api = member("CreateRestApi", &api, "id");

    // The authorizer that RUNS and errors, and the one that names no function to call at all:
    // the two classes of authorizer that produce no decision.
    let failing = authorizer(
        router,
        &api,
        "failing-gate",
        &format!(
            "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
             {authorizer_arn}/invocations"
        ),
    )
    .await;
    let uncallable = authorizer(router, &api, "uncallable-gate", &not_a_function_uri()).await;
    // "Grants a principal permission to use a function" (`AddPermission`), scoped by `SourceArn`
    // to the AUTHORIZER whose function is invoked: the authorizer's function RUNS and errors
    // rather than being one the gateway may not call.
    grant(
        router,
        AUTHORIZER_FUNCTION,
        "apigateway-invoke-authorizer",
        &format!("arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{failing}"),
    )
    .await;
    grant(
        router,
        BROKEN_FUNCTION,
        "apigateway-invoke-broken",
        &format!("arn:aws:execute-api:{REGION}:{account}:{api}/*/*"),
    )
    .await;

    // The served method, which authors no gateway response at all.
    let open = child(router, &api, &root, "open").await;
    mock_method(router, &api, &open, json!({ "authorizationType": "NONE" })).await;
    // A nested and a parameterised resource, for the path rule's matched rows.
    let deep = child(router, &api, &root, "deep").await;
    let deep_open = child(router, &api, &deep, "open").await;
    mock_method(router, &api, &deep_open, json!({ "authorizationType": "NONE" })).await;
    let items = child(router, &api, &root, "items").await;
    let item = child(router, &api, &items, "{id}").await;
    mock_method(router, &api, &item, json!({ "authorizationType": "NONE" })).await;
    // The two CUSTOM-authorized routes.
    let guarded = child(router, &api, &root, "guarded").await;
    mock_method(
        router,
        &api,
        &guarded,
        json!({ "authorizationType": "CUSTOM", "authorizerId": failing }),
    )
    .await;
    let unreachable = child(router, &api, &root, "unreachable").await;
    mock_method(
        router,
        &api,
        &unreachable,
        json!({ "authorizationType": "CUSTOM", "authorizerId": uncallable }),
    )
    .await;
    // And the proxy route whose function answers no proxy response.
    let broken = child(router, &api, &root, "broken").await;
    apigw(
        router,
        "PutMethod broken",
        "PUT",
        &format!("/restapis/{api}/resources/{broken}/methods/GET"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration broken",
        "PUT",
        &format!("/restapis/{api}/resources/{broken}/methods/GET/integration"),
        Some(json!({
            "type": "AWS_PROXY",
            "httpMethod": "POST",
            "uri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {broken_arn}/invocations"
            ),
        })),
        201,
    )
    .await;

    for stage in [LIVE, EDGE] {
        apigw(
            router,
            "CreateDeployment",
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({ "stageName": stage })),
            201,
        )
        .await;
    }
    api
}

/// Create the function `name` from `source` and wait for Lambda to report it `Active`. Answers
/// the function's ARN.
async fn function(router: &MultiServiceRouter, name: &str, source: &str) -> String {
    let created = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(source)),
            },
        })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup CreateFunction({name}): expected HTTP 201 from Lambda, got {} with {:?}",
        created.status,
        created.text()
    );
    let arn = member("CreateFunction", &created.json(), "FunctionArn");
    wait_until_active(router, name).await;
    arn
}

/// Grant `apigateway.amazonaws.com` the invocation of the function `name`, scoped by
/// `source_arn` to the record of the api whose serving makes it.
async fn grant(
    router: &MultiServiceRouter,
    name: &str,
    statement_id: &str,
    source_arn: &str,
) {
    let granted = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/policy"),
        Some(json!({
            "StatementId": statement_id,
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": source_arn,
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup AddPermission({name}): expected HTTP 201 from Lambda, got {} with {:?}",
        granted.status,
        granted.text()
    );
}

/// A `TOKEN` authorizer over `uri`, whose identity source is the header every row presents its
/// token at. Answers the authorizer's id.
async fn authorizer(router: &MultiServiceRouter, api: &str, name: &str, uri: &str) -> String {
    let created = apigw(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": name,
            "type": "TOKEN",
            "identitySource": "method.request.header.Authorization",
            "authorizerUri": uri,
            // Nothing is held between rows: each request this suite sends reaches the
            // authorizer's own function rather than a decision kept from an earlier one.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    member("CreateAuthorizer", &created, "id")
}

/// `CreateResource` of `path_part` under `parent`, answering the created resource's id.
async fn child(router: &MultiServiceRouter, api: &str, parent: &str, path_part: &str) -> String {
    let created = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{parent}"),
        Some(json!({ "pathPart": path_part })),
        201,
    )
    .await;
    member("CreateResource", &created, "id")
}

/// A `GET` on `resource` carrying `request` — the gate a row's refusal comes from — behind a
/// `MOCK` integration answering [`SERVED_DOCUMENT`], so a refused row is refused by the gate
/// rather than by a method that answers nothing.
async fn mock_method(router: &MultiServiceRouter, api: &str, resource: &str, request: Value) {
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
