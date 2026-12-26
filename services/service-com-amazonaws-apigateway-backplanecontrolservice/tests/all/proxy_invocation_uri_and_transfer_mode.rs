// SPDX-License-Identifier: CC0-1.0

//! Which integrations `PutIntegration` stores and which it refuses when the record names the
//! ACTION a proxy integration passes the client request through to, and the TRANSFER MODE its
//! response is delivered under.
//!
//! The two rules under test, each one level above its recorded case:
//!
//! > 1. `IntegrationType` gives `AWS_PROXY` "for integrating with the Lambda proxy
//! >    integration", and a proxy integration passes the client request through to that
//! >    backend's INVOKING ACTION as-is: AWS Lambda's function-invoking resource, which
//! >    `Integration$uri` names as the data-plane path
//! >    `path/{version}/functions/{function}/invocations` (and the response-streaming resource
//! >    beside it), or an Amazon Data Firehose stream invocation. A `uri` naming any other
//! >    action — another action of the same function included — or any other service is refused
//! >    `BadRequestException` (400) and nothing is stored.
//! > 2. `Integration$responseTransferMode` is "the response transfer mode of the integration",
//! >    and the `STREAM` value of the modelled `ResponseTransferMode` enum
//! >    (`smithy_query(query="shape", shape="ResponseTransferMode")`: BUFFERED | STREAM) asks
//! >    for the backend's answer to be RELAYED, which only a proxy integration does — every
//! >    other type MAPS that answer through the integration's own responses and templates. So
//! >    `STREAM` on a non-proxy type is refused `BadRequestException` (400), with the refused
//! >    TYPE the one value the sentence carries, and nothing is stored.
//!
//! Both refusals are API Gateway's own sentences, and a refused `PutIntegration` leaves the
//! method with NO integration at all — a following `GetIntegration` is refused
//! `NotFoundException` with this service's sentence for an identifier that resolves to nothing.
//!
//! The rows span what each rule generalises over: for the action, the SERVICE the `uri`'s own
//! service field names (the function-invoking one, the stream-invoking one, and three the type
//! is published for no invocation of), WHICH action of the function-invoking service the path
//! addresses (both invoking resources, another action of the same function, a path naming no
//! function at all), and the control that the rule is the PROXY type's — the same non-invoking
//! `uri` under the `AWS` type, which this service stores; for the transfer mode, every value of
//! the modelled `IntegrationType` enum crossed with both values of `ResponseTransferMode`.
//!
//! Only this service is needed: what is under test is which record `PutIntegration` stores,
//! read back through `GetIntegration`.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{create_api, create_resource, string_member, Gateway};

/// The Region every integration `uri` of this suite names.
const REGION: &str = "us-east-1";

/// The error type a refused `PutIntegration` carries, and the one a read of a record that does
/// not exist carries.
const BAD_REQUEST: &str = "BadRequestException";

/// See [`BAD_REQUEST`].
const NOT_FOUND: &str = "NotFoundException";

/// The sentence a read of an integration the method does not carry is refused with.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The sentence API Gateway refuses an `AWS_PROXY` integration whose `uri` names no invoking
/// action with.
const NO_INVOCATION: &str = "Integrations of type 'AWS_PROXY' currently only supports Lambda \
                             function and Firehose stream invocations.";

/// A role of this account, which every row that names a backend with no resource-based grant
/// of its own carries — the member this suite is not about.
const ROLE: &str = "arn:aws:iam::000000000000:role/apigateway-proxy-rules";

/// The function every Lambda `uri` below addresses.
const FUNCTION: &str = "arn:aws:lambda:us-east-1:000000000000:function:orders";

/// The AWS integration ARN whose resource field is `resource`, the form `Integration$uri`
/// documents for the `AWS`/`AWS_PROXY` types.
fn aws_uri(resource: &str) -> String {
    format!("arn:aws:apigateway:{REGION}:{resource}")
}

/// The `uri` of the function-invoking action, which is the one `AWS_PROXY` is defined by.
fn invocation_uri() -> String {
    aws_uri(&format!(
        "lambda:path/2015-03-31/functions/{FUNCTION}/invocations"
    ))
}

/// One row: the integration a `PutIntegration` asks for, and the refusal it earns (or `None`
/// for one the service stores).
struct Row {
    case: String,
    path_part: String,
    request: Value,
    refusal: Option<String>,
}

/// The rows of rule 1: which action an `AWS_PROXY` integration may pass a request through to.
fn invocation_rows() -> Vec<Row> {
    let streaming = aws_uri(&format!(
        "lambda:path/2021-11-15/functions/{FUNCTION}/response-streaming-invocations"
    ));
    let configuration = aws_uri(&format!(
        "lambda:path/2015-03-31/functions/{FUNCTION}/configuration"
    ));
    let functions = aws_uri("lambda:path/2015-03-31/functions");
    let firehose = aws_uri("firehose:action/PutRecord");
    let kinesis = aws_uri("kinesis:action/PutRecord");
    let object = aws_uri("s3:path/reports/latest.json");
    let named: Vec<(&str, &str, String, Option<String>)> = vec![
        (
            "the function-invoking action",
            "invoke",
            invocation_uri(),
            None,
        ),
        (
            "the action that delivers the function's answer as a stream",
            "invoke-streamed",
            streaming,
            None,
        ),
        (
            "another action of the same function",
            "configuration",
            configuration.clone(),
            Some(NO_INVOCATION.to_string()),
        ),
        (
            "the function-invoking path naming no function at all",
            "functions",
            functions,
            Some(NO_INVOCATION.to_string()),
        ),
        (
            "a stream invocation of Amazon Data Firehose",
            "firehose",
            firehose,
            None,
        ),
        (
            "a stream action of Amazon Kinesis, which publishes no proxied invocation",
            "kinesis",
            kinesis,
            Some(NO_INVOCATION.to_string()),
        ),
        (
            "an object path of Amazon S3",
            "object",
            object,
            Some(NO_INVOCATION.to_string()),
        ),
    ];
    let mut rows: Vec<Row> = named
        .into_iter()
        .map(|(case, path_part, uri, refusal)| Row {
            case: format!("an AWS_PROXY integration naming {case}"),
            path_part: format!("proxy-{path_part}"),
            request: json!({
                "type": "AWS_PROXY",
                "httpMethod": "POST",
                "uri": uri,
                "credentials": ROLE,
            }),
            refusal,
        })
        .collect();
    // The control: the rule is the PROXY type's, so the same non-invoking `uri` is stored
    // under the type whose answer this service MAPS.
    rows.push(Row {
        case: "an AWS integration naming another action of the same function".to_string(),
        path_part: "custom-configuration".to_string(),
        request: json!({
            "type": "AWS",
            "httpMethod": "POST",
            "uri": configuration,
            "credentials": ROLE,
        }),
        refusal: None,
    });
    rows
}

/// The rows of rule 2: every integration type crossed with both transfer modes.
///
/// The type set is the modelled `IntegrationType` enum's own (`HTTP | AWS | MOCK | HTTP_PROXY |
/// AWS_PROXY`) and the mode set is `ResponseTransferMode`'s, so no value of either reaches this
/// emulator without a row for it.
fn transfer_mode_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for integration_type in ["HTTP", "AWS", "MOCK", "HTTP_PROXY", "AWS_PROXY"] {
        for mode in ["BUFFERED", "STREAM"] {
            let proxied = integration_type.ends_with("_PROXY");
            let mut request = match integration_type {
                "MOCK" => json!({ "type": "MOCK" }),
                "AWS" | "AWS_PROXY" => json!({
                    "type": integration_type,
                    "httpMethod": "POST",
                    "uri": invocation_uri(),
                }),
                _ => json!({
                    "type": integration_type,
                    "httpMethod": "GET",
                    "uri": "https://backend.example.com/orders",
                }),
            };
            request["responseTransferMode"] = json!(mode);
            rows.push(Row {
                case: format!("a {integration_type} integration asking for {mode}"),
                path_part: format!("{}-{}", integration_type.to_ascii_lowercase(), mode)
                    .to_ascii_lowercase(),
                request,
                refusal: (mode == "STREAM" && !proxied).then(|| {
                    format!(
                        "ResponseTransferMode STREAM is not supported for {integration_type} \
                         IntegrationType"
                    )
                }),
            });
        }
    }
    rows
}

/// Put `row`'s integration on a method of its own and assert what the service made of it: the
/// refusal and its sentence, or the stored record — and, for a refused row, that the method
/// carries no integration at all afterwards.
async fn assert_row(gateway: &Gateway, api: &str, root: &str, row: &Row) {
    let case = &row.case;
    let resource = string_member(
        &create_resource(gateway, api, root, &row.path_part).await,
        "id",
        case,
    );
    let method = format!("/restapis/{api}/resources/{resource}/methods/POST");
    let put_method = gateway
        .call("PUT", &method, Some(json!({ "authorizationType": "NONE" })))
        .await;
    assert_eq!(
        put_method.status, 201,
        "case {case:?}: setup PutMethod must succeed, got {} with {:?}",
        put_method.status, put_method.body
    );
    let path = format!("{method}/integration");
    let put = gateway.call("PUT", &path, Some(row.request.clone())).await;
    let read = gateway.call("GET", &path, None).await;
    match row.refusal.as_deref() {
        Some(sentence) => {
            assert_eq!(
                (put.status, put.error.as_deref()),
                (400, Some(BAD_REQUEST)),
                "case {case:?}: expected HTTP 400 {BAD_REQUEST}, got {} {:?} with {:?}",
                put.status,
                put.error,
                put.body
            );
            assert_eq!(
                put.body.get("message").and_then(Value::as_str),
                Some(sentence),
                "case {case:?}: expected the sentence {sentence:?}, got {:?}",
                put.body
            );
            assert_eq!(
                (read.status, read.error.as_deref()),
                (404, Some(NOT_FOUND)),
                "case {case:?}: a refused PutIntegration must store nothing, got {} {:?} with \
                 {:?}",
                read.status,
                read.error,
                read.body
            );
            assert_eq!(
                read.body.get("message").and_then(Value::as_str),
                Some(NO_SUCH_INTEGRATION),
                "case {case:?}: expected the sentence for an integration that does not exist, \
                 got {:?}",
                read.body
            );
        }
        None => {
            assert_eq!(
                put.status, 201,
                "case {case:?}: expected the integration to be stored, got {} {:?} with {:?}",
                put.status, put.error, put.body
            );
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetIntegration must report the stored record, got {} with {:?}",
                read.status, read.body
            );
            for member in ["type", "uri", "responseTransferMode"] {
                let Some(asked) = row.request.get(member) else {
                    continue;
                };
                assert_eq!(
                    read.body.get(member),
                    Some(asked),
                    "case {case:?}: expected the stored {member} to be {asked:?}, got {:?}",
                    read.body
                );
            }
        }
    }
}

/// RULE 1: see the module docs.
#[tokio::test]
async fn a_proxy_integration_is_stored_only_when_its_uri_names_an_invoking_action() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "proxy-invocation-uri").await;
    for row in &invocation_rows() {
        assert_row(&gateway, &api, &root, row).await;
    }
}

/// RULE 2: see the module docs.
#[tokio::test]
async fn a_streamed_response_transfer_is_stored_only_on_a_proxy_integration() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "proxy-transfer-mode").await;
    for row in &transfer_mode_rows() {
        assert_row(&gateway, &api, &root, row).await;
    }
}
