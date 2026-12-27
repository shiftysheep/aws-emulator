// SPDX-License-Identifier: CC0-1.0

//! What the stage's OWN access-log record says about a request its custom authorizer refused —
//! which gateway response answered it, and that nothing of the method's integration ran for it.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > Whichever way a request to a `CUSTOM`-authorized method of a deployed stage was answered,
//! > the stage writes exactly ONE access-log record for it into the destination its
//! > `accessLogSettings` name, carrying the id the answer reported, the status the client was
//! > answered with and the stage-qualified path it addressed. A request API Gateway itself
//! > answered — because the policy the authorizer's function returned denies the invoked method,
//! > because it allows it nowhere, because nothing was presented at the identity source, or
//! > because the function produced no decision at all — names in that record the GATEWAY
//! > RESPONSE it was answered through, and reports NO integration latency, because such a
//! > request never reaches the method's integration. A request the policy admitted names no
//! > gateway response and reports the latency of the dispatch that served it.
//!
//! That last pair is what makes "the backend never ran" readable from the stage's own record
//! rather than only from the backend's log group: an operator reading the access log tells a
//! gateway-side refusal from a backend that answered — and tells one refusal class from another,
//! which no status does on its own, since one status is shared by several response types.
//!
//! The rows differ along what the rule generalises over: the DECISION the gate reached for the
//! value presented at the identity source — an `Allow` naming the invoked method, an explicit
//! `Deny`, an `Allow` naming another method of the same api, nothing presented at all, a
//! function that refuses the call with the `Unauthorized` error API Gateway documents, and a
//! function that fails some other way — and so along the status (200, 403, 401, 500) and the
//! response type each earns. The admitted row is the control: it is what makes the placeholder
//! the five refused rows assert a fact about the refusal rather than a field the stage never
//! binds.
//!
//! Only a cross-service suite can pin this: the api, its authorizer, the method and the stage's
//! logging configuration are API Gateway's, the role the account logs as is AWS IAM's, both
//! functions are AWS Lambda's, and the group the records land in is CloudWatch Logs' — all of
//! them on ONE engine, as `core/router/src/lib.rs` mounts them. Every record is read back
//! through CloudWatch Logs' own `FilterLogEvents`, so a record that never reached that store
//! cannot pass.

use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};

use crate::account_logging_role::install_cloudwatch_role;
use crate::execute_api_data_plane::deploy;
use crate::proxy_binary_media_types::{
    lambda, member, package, wait_until_active, HANDLER, REGION, ROLE,
};
use crate::rest_api_lifecycle::{
    create_api, gateway_with_iam_logs_and_lambda, resource_under, Gateway,
};
use crate::stage_access_log_absent_destination::destination_arn;
use crate::stage_access_logging::{create_log_group, delivered, invoke_presenting};

/// The stage the api is deployed to, and the path of its one protected method.
const STAGE: &str = "guarded";
const RESOURCE_PATH: &str = "secure";

/// The header the authorizer declares as its identity source.
const IDENTITY_HEADER: &str = "authorization";

/// The two functions: the one the authorizer names, and the one behind the method.
const AUTHORIZER_FUNCTION: &str = "refusal-record-authorizer";
const BACKEND_FUNCTION: &str = "refusal-record-backend";

/// The destination the stage is pointed at.
const ACCESS_GROUP: &str = "/apigw/access/authorizer-refusals";

/// The format the stage renders its records by: the request's own id (which
/// `AccessLogSettings$format` requires a format to carry at all — "the format must include at
/// least `$context.requestId`"), the path the client addressed, the status it was answered
/// with, the gateway response the answer was authored through, and the latency of the method's
/// integration.
const ACCESS_FORMAT: &str = concat!(
    r#"{"requestId":"$context.requestId","path":"$context.path","#,
    r#""status":"$context.status","responseType":"$context.error.responseType","#,
    r#""integrationLatency":"$context.integrationLatency"}"#
);

/// How long this suite waits for another service's own work to become observable (a delivered
/// record), and how often it looks. Generous: the wait is on the CONDITION, and nothing here is
/// graded on how fast the host runs.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// The authorizer's function: it decides from the value it was handed, so one function covers
/// every decision the rows span. The resource it names is built from the event's own
/// `methodArn`, which is the ARN of the method the request addressed.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    token = event.get("authorizationToken") or ""
    if token == "refuse-me":
        raise Exception("Unauthorized")
    if token == "break-me":
        raise Exception("the authorizer could not decide")
    resource = event["methodArn"]
    effect = "Deny" if token.startswith("deny") else "Allow"
    if token.startswith("other"):
        resource = resource.rsplit("/", 1)[0] + "/elsewhere"
    return {
        "principalId": "principal-" + token,
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {"Action": "execute-api:Invoke", "Effect": effect, "Resource": resource}
            ],
        },
    }
"#;

/// The function behind the method: it answers the proxy envelope, so an admitted request is one
/// an integration measurably served.
const BACKEND_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"admitted": True}),
    }
"#;

/// One row: the value presented at the identity source, and what the stage owes the request.
struct Row {
    case: &'static str,
    /// The value at the authorizer's identity source, or `None` for a request carrying none.
    presented: Option<&'static str>,
    /// The status the stage answers with, which `$context.status` reports in decimal.
    status: u16,
    /// The `GatewayResponseType` the answer was authored through, or `None` for a request API
    /// Gateway authored no answer for — the one the integration served.
    response_type: Option<&'static str>,
    /// Whether the method's integration was dispatched to, which is what decides whether the
    /// record states a measured latency or the placeholder.
    dispatched: bool,
}

/// The table the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "a value whose policy allows the invoked method",
        presented: Some("allow-me"),
        status: 200,
        response_type: None,
        dispatched: true,
    },
    Row {
        case: "a value whose policy explicitly denies the invoked method",
        presented: Some("deny-me"),
        status: 403,
        response_type: Some("ACCESS_DENIED"),
        dispatched: false,
    },
    Row {
        case: "a value whose policy allows another method of the same api",
        presented: Some("other-method"),
        status: 403,
        response_type: Some("ACCESS_DENIED"),
        dispatched: false,
    },
    Row {
        case: "a request carrying nothing at the identity source",
        presented: None,
        status: 401,
        response_type: Some("UNAUTHORIZED"),
        dispatched: false,
    },
    Row {
        case: "a function refusing the call with the documented Unauthorized error",
        presented: Some("refuse-me"),
        status: 401,
        response_type: Some("UNAUTHORIZED"),
        dispatched: false,
    },
    Row {
        case: "a function that produced no decision at all",
        presented: Some("break-me"),
        status: 500,
        response_type: Some("AUTHORIZER_FAILURE"),
        dispatched: false,
    },
];

/// Create one function from `source` and answer its ARN, once Lambda reports it `Active`.
async fn function(gateway: &Gateway, name: &str, source: &str) -> String {
    let created = lambda(
        &gateway.router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(source)),
            },
        })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup CreateFunction({name}): expected 201, got {} with {:?}",
        created.status,
        created.text()
    );
    let arn = member("CreateFunction", &created.json(), "FunctionArn");
    wait_until_active(&gateway.router, name).await;
    arn
}

/// Grant `apigateway.amazonaws.com` the invocation of `name`, scoped to the methods of `api`.
async fn grant(gateway: &Gateway, name: &str, statement: &str, api: &str) {
    let granted = lambda(
        &gateway.router,
        "POST",
        &format!("/2015-03-31/functions/{name}/policy"),
        Some(json!({
            "StatementId": statement,
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": format!(
                "arn:aws:execute-api:{REGION}:{account}:{api}/*/*",
                account = engine::emulator_account_id(),
            ),
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup AddPermission({name}): expected 201, got {} with {:?}",
        granted.status,
        granted.text()
    );
}

/// One control-plane call of the api under test that has to be accepted with `expected`.
async fn accepted(
    gateway: &Gateway,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let answer = gateway.call(method, path, body).await;
    assert_eq!(
        answer.status, expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// The whole wiring: both functions, the api with one `CUSTOM`-authorized `GET` behind an
/// `AWS_PROXY` integration, the grants, the deployment, the account's CloudWatch role and the
/// stage's access logging. Answers the api id.
///
/// The authorizer is created with its result caching DISABLED — "if it equals 0, authorization
/// caching is disabled" — so each row's own presented value reaches the function and no row is
/// decided by the result another row left behind.
async fn deployed(gateway: &Gateway) -> String {
    let authorizer_arn = function(gateway, AUTHORIZER_FUNCTION, AUTHORIZER_SOURCE).await;
    let backend_arn = function(gateway, BACKEND_FUNCTION, BACKEND_SOURCE).await;

    let (api, root) = create_api(gateway, "authorizer-refusal-access-log-record").await;
    let authorizer = accepted(
        gateway,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "token-authorizer",
            "type": "TOKEN",
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {authorizer_arn}/invocations"
            ),
            "identitySource": "method.request.header.Authorization",
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");

    let resource = resource_under(gateway, &api, &root, RESOURCE_PATH).await;
    let method = format!("/restapis/{api}/resources/{resource}/methods/GET");
    accepted(
        gateway,
        "PutMethod",
        "PUT",
        &method,
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    )
    .await;
    accepted(
        gateway,
        "PutIntegration",
        "PUT",
        &format!("{method}/integration"),
        Some(json!({
            "type": "AWS_PROXY",
            // `integrationHttpMethod` travels under its `jsonName`, which is what
            // `smithy_query(query="operation",operation="PutIntegration")` reports.
            "httpMethod": "POST",
            "uri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {backend_arn}/invocations"
            ),
        })),
        201,
    )
    .await;
    grant(gateway, AUTHORIZER_FUNCTION, "apigateway-authorizer", &api).await;
    grant(gateway, BACKEND_FUNCTION, "apigateway-backend", &api).await;

    deploy(gateway, &api, STAGE).await;
    // The destination is a log group of the ACCOUNT's, created by the client before the stage is
    // pointed at it.
    create_log_group(&gateway.router, ACCESS_GROUP).await;
    accepted(
        gateway,
        "UpdateStage accessLogSettings",
        "PATCH",
        &format!("/restapis/{api}/stages/{STAGE}"),
        Some(json!({
            "patchOperations": [
                {
                    "op": "replace",
                    "path": "/accessLogSettings/destinationArn",
                    "value": destination_arn(ACCESS_GROUP, false),
                },
                { "op": "replace", "path": "/accessLogSettings/format", "value": ACCESS_FORMAT },
            ],
        })),
        200,
    )
    .await;
    api
}

/// The one record [`ACCESS_GROUP`] holds for the request `request_id`, parsed.
///
/// Looked for until it is there rather than after a span: the delivery is another service's own
/// work, so the wait is on the CONDITION. One request a stage answers leaves exactly one record,
/// which is asserted here beside finding it.
async fn record_of(gateway: &Gateway, request_id: &str, case: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let records = delivered(&gateway.router, ACCESS_GROUP)
            .await
            .unwrap_or_default();
        let mine: Vec<Value> = records
            .iter()
            .filter_map(|record| serde_json::from_str::<Value>(record).ok())
            .filter(|rendered| {
                rendered.get("requestId").and_then(Value::as_str) == Some(request_id)
            })
            .collect();
        if mine.len() == 1 {
            return mine
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("case {case:?}: the record that was just found"));
        }
        assert!(
            mine.len() < 2,
            "case {case:?}: expected exactly one record for the request {request_id:?} in \
             {ACCESS_GROUP:?}, got {mine:?}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no record for the request {request_id:?} reached {ACCESS_GROUP:?}, \
             the group holds {records:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The text member `name` of a rendered record.
fn stated(record: &Value, name: &str, case: &str) -> String {
    record
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {name:?} member in the record {record}"))
        .to_string()
}

/// RULE: every answer a `CUSTOM`-authorized method gives leaves one record naming the status,
/// the stage-qualified path and the id the answer reported; a refused request names the gateway
/// response it was answered through and reports no integration latency, and the admitted one
/// names no gateway response and reports a measured latency.
///
/// Driven on a MULTI-THREADED runtime, as the assembled emulator serves a request: the stage's
/// request awaits invocations this same process answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_requests_record_names_its_gateway_response_and_no_integration() {
    let placeholder = ::service_common::api_gateway_access_logs::UNRESOLVED_VALUE;
    let gateway = gateway_with_iam_logs_and_lambda();
    install_cloudwatch_role(&gateway, "apigw-authorizer-refusal-record").await;
    let api = deployed(&gateway).await;

    for row in ROWS {
        let case = row.case;
        let presented: Vec<(&str, &str)> = row
            .presented
            .map(|value| vec![(IDENTITY_HEADER, value)])
            .unwrap_or_default();
        let answered = invoke_presenting(
            &gateway.router,
            &api,
            STAGE,
            "GET",
            &format!("/{RESOURCE_PATH}"),
            &presented,
        )
        .await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {} from the stage, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        let request_id = answered
            .request_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the answer named no request id"));

        let record = record_of(&gateway, &request_id, case).await;
        assert_eq!(
            stated(&record, "status", case),
            row.status.to_string(),
            "case {case:?}: expected the record to state the status the stage answered, got \
             {record}"
        );
        assert_eq!(
            stated(&record, "path", case),
            format!("/{STAGE}/{RESOURCE_PATH}"),
            "case {case:?}: expected the record to state the stage-qualified path the client \
             addressed, got {record}"
        );
        assert_eq!(
            stated(&record, "responseType", case),
            row.response_type.unwrap_or(placeholder),
            "case {case:?}: expected the record to name the gateway response the answer was \
             authored through, got {record}"
        );
        let latency = stated(&record, "integrationLatency", case);
        if row.dispatched {
            assert!(
                !latency.is_empty() && latency.bytes().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: expected the record to state the integration's own latency as a \
                 decimal count of milliseconds, got {latency:?}"
            );
        } else {
            assert_eq!(
                latency, placeholder,
                "case {case:?}: expected the record to state the placeholder {placeholder:?} for \
                 a request no integration was dispatched for, got {latency:?}"
            );
        }
    }
}
