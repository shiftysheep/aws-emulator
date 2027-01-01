// SPDX-License-Identifier: CC0-1.0

//! WHAT AN EMPTY MAPPING TEMPLATE DECLARES about the response a non-proxy method serves.
//!
//! `IntegrationResponse$responseTemplates` is "the collection of response templates for the
//! integration response as a string-to-string map of key-value pairs … the value is a
//! template", and a template is applied to the payload the backend answered. A template with
//! no text in it renders nothing and reads nothing, so it declares NO TRANSFORMATION — exactly
//! what an integration response that declares no template at all declares — and the method
//! response therefore carries the integration response's own payload and media type, passed
//! through. An empty entry is how an api says "map this content type, transform nothing", and
//! it is the entry a CORS preflight's `MOCK` carries, where there is no backend answer to pass
//! through and the method response has no body.
//!
//! The rows span what the rule generalises over: WHICH form the integration response takes (no
//! template map at all, an empty template under the content type the call selects, an empty one
//! under the only key it carries, an empty one beside a non-empty template of another content
//! type, and a non-empty template, which still transforms), crossed with the INTEGRATION TYPE
//! behind it (`AWS`, whose answer is a function's own document, and `MOCK`, which has no backend
//! answer to pass through).
//!
//! Every case drives the real wire path: a request to the api's own invoke host through the
//! multi-service router, with the control plane driven through the same emulator.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::{
    apigw, dispatch, lambda, member, package, wait_until_active, Answer, FUNCTION_TIMEOUT,
    HANDLER, REGION, ROLE,
};

/// The stage every case below is served from.
const STAGE: &str = "live";

/// The function behind every `AWS` row: it answers the document the integration request named,
/// which is what an integration response transforming nothing passes through.
const HANDLER_SOURCE: &str = r#"
def lambda_handler(event, context):
    return {"edition": event.get("edition", "none")}
"#;

/// The edition the one request template renders, which is therefore the one the function
/// answers.
const EDITION: &str = "basic";

/// The document the function's run produces for that request.
fn function_document() -> Value {
    json!({ "edition": EDITION })
}

/// One method of the api: the path part it sits on, its integration type and the
/// `responseTemplates` its 200 integration response declares.
struct Case {
    case: &'static str,
    part: &'static str,
    /// `Integration$type`: `AWS` or `MOCK`.
    kind: &'static str,
    /// The `responseTemplates` map, or `None` for an integration response that declares none.
    response_templates: Option<Value>,
    /// The body the stage must serve.
    body: Value,
}

/// The body a `MOCK` row's non-empty template renders.
fn mock_document() -> Value {
    json!({ "mock": true })
}

/// Every row of the table, each on its own path so one deployment serves them all.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "an AWS integration response declaring no response template at all",
            part: "aws-none",
            kind: "AWS",
            response_templates: None,
            body: function_document(),
        },
        Case {
            case: "an AWS integration response whose template for the selected content type is \
                   empty, which transforms nothing",
            part: "aws-empty",
            kind: "AWS",
            response_templates: Some(json!({ "application/json": "" })),
            body: function_document(),
        },
        Case {
            case: "an AWS integration response whose only template is an empty one of another \
                   content type",
            part: "aws-empty-other",
            kind: "AWS",
            response_templates: Some(json!({ "text/plain": "" })),
            body: function_document(),
        },
        Case {
            case: "an AWS integration response whose selected template is empty beside a \
                   non-empty one of another content type",
            part: "aws-empty-beside",
            kind: "AWS",
            response_templates: Some(json!({
                "application/json": "",
                "text/plain": "transformed",
            })),
            body: function_document(),
        },
        Case {
            case: "an AWS integration response whose selected template has text in it, which \
                   still transforms the answer",
            part: "aws-templated",
            kind: "AWS",
            response_templates: Some(json!({
                "application/json": "{\"wrapped\": $input.json('$.edition')}",
            })),
            body: json!({ "wrapped": EDITION }),
        },
        Case {
            case: "a MOCK integration response with an empty template, which has no backend \
                   answer to pass through",
            part: "mock-empty",
            kind: "MOCK",
            response_templates: Some(json!({ "application/json": "" })),
            body: Value::Null,
        },
        Case {
            case: "a MOCK integration response declaring no template at all",
            part: "mock-none",
            kind: "MOCK",
            response_templates: None,
            body: Value::Null,
        },
        Case {
            case: "a MOCK integration response whose template has text in it",
            part: "mock-templated",
            kind: "MOCK",
            response_templates: Some(json!({
                "application/json": "{\"mock\": true}",
            })),
            body: mock_document(),
        },
    ]
}

/// Create the function and grant API Gateway the invocation of it. Answers its `FunctionArn`.
async fn given_function(router: &MultiServiceRouter, name: &str) -> String {
    use base64::Engine as _;

    let function = lambda(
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
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        function.status,
        201,
        "setup CreateFunction: expected HTTP 201, got {} with {:?}",
        function.status,
        function.text()
    );
    let arn = member("CreateFunction", &function.json(), "FunctionArn");
    let granted = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/policy"),
        Some(json!({
            "StatementId": name,
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup AddPermission: expected HTTP 201, got {} with {:?}",
        granted.status,
        granted.text()
    );
    arn
}

/// The `Integration$uri` of the function-invoking action of `function_arn`.
fn invocation_uri(function_arn: &str) -> String {
    format!(
        "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/invocations"
    )
}

/// Put the method, the integration, the method response and the 200 integration response one
/// row asks for on its own resource of `api`.
async fn given_method(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    case: &Case,
    function_arn: &str,
) {
    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": case.part })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    let integration = match case.kind {
        "MOCK" => json!({
            "type": "MOCK",
            // A `MOCK` answers its own integration request, and the `statusCode` that document
            // names is the integration response the call maps to.
            "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
        }),
        _ => json!({
            "type": "AWS",
            // `integrationHttpMethod` travels under its `jsonName`, which is what
            // `smithy_query(query="operation",operation="PutIntegration")` reports.
            "httpMethod": "POST",
            "uri": invocation_uri(function_arn),
            "requestTemplates": {
                "application/json": format!("{{\"edition\": \"{EDITION}\"}}"),
            },
        }),
    };
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST/integration"),
        Some(integration),
        201,
    )
    .await;
    apigw(
        router,
        "PutMethodResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    let mut response = json!({});
    if let Some(templates) = &case.response_templates {
        response["responseTemplates"] = templates.clone();
    }
    apigw(
        router,
        "PutIntegrationResponse",
        "PUT",
        &format!(
            "/restapis/{api}/resources/{resource}/methods/POST/integration/responses/200"
        ),
        Some(response),
        201,
    )
    .await;
}

/// One request to the api's own invoke endpoint, carrying no credential at all, as a client of
/// a public method sends none.
async fn invoke(router: &MultiServiceRouter, api: &str, part: &str) -> Answer {
    dispatch(
        router,
        "POST",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}/{part}"),
        &[("content-type", "application/json")],
        Bytes::from_static(b"{}"),
    )
    .await
}

/// RULE: a response template with no text in it declares no transformation, so the method
/// response carries what the integration answered — the function's own document for an `AWS`
/// integration, and no body for a `MOCK`, which answers no payload to pass through — exactly as
/// an integration response declaring no template does, while a template that HAS text still
/// transforms.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_response_template_transforms_nothing_and_passes_the_answer_through() {
    let router = crate::proxy_binary_media_types::emulator();
    let function = "empty-response-template";
    let function_arn = given_function(&router, function).await;

    let created = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "empty-response-template" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");
    let cases = cases();
    for case in &cases {
        given_method(&router, &api, &root, case, &function_arn).await;
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    wait_until_active(&router, function).await;

    for case in &cases {
        let served = invoke(&router, &api, case.part).await;
        assert_eq!(
            served.status,
            200,
            "case {:?}: expected HTTP 200 from the stage, got {} with {:?}",
            case.case,
            served.status,
            served.text()
        );
        match &case.body {
            // A row whose method response carries no body at all.
            Value::Null => assert_eq!(
                served.text(),
                "",
                "case {:?}: expected no body at all, got {:?}",
                case.case,
                served.text()
            ),
            expected => assert_eq!(
                &served.json(),
                expected,
                "case {:?}: expected the body {expected}, got {:?}",
                case.case,
                served.text()
            ),
        }
    }
}
