// SPDX-License-Identifier: CC0-1.0

//! WHICH MAPPING a deployed stage serves once the api's own has CHANGED: "a Deployment
//! resource is a snapshot of your REST API configuration", so a stage keeps serving the
//! mapping the deployment it points at captured, and a stage a NEW deployment was released to
//! serves the changed one.
//!
//! The method here is the one the rule is read on: an `AWS` integration whose request template
//! names the document the function is handed, with an integration response that declares the
//! empty template — the entry that transforms nothing, so what each stage serves is the
//! function's own answer to the request ITS release captured. Changing a mapping and releasing
//! it to another stage changes WHICH value a stage serves, never whether it serves the body at
//! all.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::{
    apigw, dispatch, lambda, member, package, wait_until_active, Answer, FUNCTION_TIMEOUT,
    HANDLER, REGION, ROLE,
};

/// The editions the two releases map onto the integration request.
const FIRST_EDITION: &str = "basic";
const CHANGED_EDITION: &str = "premium";

/// The two stages: the one released before the mapping changed, and the one released after.
const FIRST_STAGE: &str = "alpha";
const CHANGED_STAGE: &str = "beta";

/// The path part the method sits on.
const PART: &str = "edition";

/// The handler: it answers the document the integration request named.
const HANDLER_SOURCE: &str = r#"
def lambda_handler(event, context):
    return {"edition": event.get("edition", "none")}
"#;

/// The `requestTemplates` map that names `edition` as the document handed to the function.
fn request_template(edition: &str) -> Value {
    json!({ "application/json": format!("{{\"edition\": \"{edition}\"}}") })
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

/// One request to the api's own invoke endpoint at `stage`.
async fn invoke(router: &MultiServiceRouter, api: &str, stage: &str) -> Answer {
    dispatch(
        router,
        "POST",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{stage}/{PART}"),
        &[("content-type", "application/json")],
        Bytes::from_static(b"{}"),
    )
    .await
}

/// Release the api to `stage`.
async fn release(router: &MultiServiceRouter, api: &str, stage: &str) {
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

/// RULE: a stage serves the mapping the deployment it points at captured — the stage released
/// before a mapping changed keeps serving the mapping it was released with, and a stage
/// released afterwards serves the changed one — and both answer the integration's own JSON
/// document.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stage_serves_the_mapping_the_deployment_it_points_at_captured() {
    let router = crate::proxy_binary_media_types::emulator();
    let function = "mapping-change-release";
    let function_arn = given_function(&router, function).await;

    let created = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "mapping-change-release" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");
    let resource = apigw(
        &router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": PART })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    apigw(
        &router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    apigw(
        &router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST/integration"),
        Some(json!({
            "type": "AWS",
            // `integrationHttpMethod` travels under its `jsonName`, which is what
            // `smithy_query(query="operation",operation="PutIntegration")` reports.
            "httpMethod": "POST",
            "uri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {function_arn}/invocations"
            ),
            "requestTemplates": request_template(FIRST_EDITION),
        })),
        201,
    )
    .await;
    apigw(
        &router,
        "PutMethodResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        &router,
        "PutIntegrationResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST/integration/responses/200"),
        // The empty template: the entry that maps the content type and transforms nothing, so
        // the stage serves the function's own document.
        Some(json!({ "responseTemplates": { "application/json": "" } })),
        201,
    )
    .await;
    wait_until_active(&router, function).await;
    release(&router, &api, FIRST_STAGE).await;

    apigw(
        &router,
        "UpdateIntegration",
        "PATCH",
        &format!("/restapis/{api}/resources/{resource}/methods/POST/integration"),
        Some(json!({
            "patchOperations": [{
                "op": "replace",
                "path": "/requestTemplates/application~1json",
                "value": format!("{{\"edition\": \"{CHANGED_EDITION}\"}}"),
            }],
        })),
        200,
    )
    .await;
    release(&router, &api, CHANGED_STAGE).await;

    for (case, stage, expected) in [
        ("the stage released before the change", FIRST_STAGE, FIRST_EDITION),
        ("the stage released after it", CHANGED_STAGE, CHANGED_EDITION),
    ] {
        let served = invoke(&router, &api, stage).await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: expected HTTP 200 from {stage:?}, got {} with {:?}",
            served.status,
            served.text()
        );
        assert_eq!(
            served.header("content-type").as_deref(),
            Some("application/json"),
            "case {case:?}: expected the integration's JSON media type, got {:?}",
            served.header("content-type")
        );
        assert_eq!(
            served.json(),
            json!({ "edition": expected }),
            "case {case:?}: expected the edition {expected:?}, got {:?}",
            served.text()
        );
    }
}
