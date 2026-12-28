// SPDX-License-Identifier: CC0-1.0

//! A Client VPN CLIENT CONNECT HANDLER names a Lambda function, and Amazon EC2 resolves it
//! against the service that owns functions before it stores the configuration.
//!
//! RULE: `ClientConnectOptions$LambdaFunctionArn` is "the Amazon Resource Name (ARN) of the
//! Lambda function used for connection authorization"
//! (`smithy_query(query="shape", shape="ClientConnectOptions",
//! model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")`),
//! so the endpoint AUTHORIZES every new client connection by invoking that function. A handler
//! naming a function the account does not hold is an authorization path that can never run, so
//! the call configuring it — `CreateClientVpnEndpoint` or `ModifyClientVpnEndpoint` — is refused
//! `InvalidParameterValue` (HTTP 400) and nothing is stored, rather than answering `Return=true`
//! for an endpoint whose data path could never work.
//!
//! The question is put to Lambda, the service that owns functions, over the emulator's
//! in-process callback: a function the account HOLDS is accepted, and one it has deleted is
//! refused. That needs both services on one router, which is why this suite is here rather than
//! in either crate.
//!
//! Every function below is created and deleted through Lambda's OWN `CreateFunction` and
//! `DeleteFunction`, so no ARN here is one this suite made up.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lambda_signing_name_routing::{ACCOUNT, REGION, ROLE, ZIP_FILE};
use crate::query_wire::{element, opt_element, query};

/// The EC2 API version an ec2Query body names.
const EC2_API_VERSION: &str = "2016-11-15";

/// EC2's error code for a request member carrying a value the service cannot accept.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// An ACM certificate ARN of the printed form. No Certificate Manager is mounted here, so
/// nothing is known about the certificate and the create is not refused for it — the reading
/// `state::acm_certificates` states.
const SERVER_CERTIFICATE: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// Amazon EC2 and the Lambda control plane on ONE shared engine, mounted the way
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    router
}

/// One `restJson1` Lambda call, answered as `(status, body)`.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &Value,
) -> (u16, String) {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", crate::query_wire::authorization("lambda", REGION))
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The ARN of a function of `name` this account holds, created through Lambda's own
/// `CreateFunction` and read out of that call's OWN answer, so the ARN under test is the one
/// Lambda minted rather than one this suite built.
async fn create_function(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": "index.handler",
            "Code": { "ZipFile": ZIP_FILE },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {case:?}: CreateFunction must succeed, got {status} with {body}"
    );
    let created: Value = serde_json::from_str(&body)
        .unwrap_or_else(|error| panic!("setup {case:?}: a JSON answer, got {error}: {body}"));
    created
        .get("FunctionArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: CreateFunction reports the ARN it minted: {body}"))
        .to_string()
}

/// Delete the function `name` names through Lambda's own `DeleteFunction`.
async fn delete_function(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, body) = lambda(
        router,
        "DELETE",
        &format!("/2015-03-31/functions/{name}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 204,
        "setup {case:?}: DeleteFunction must succeed, got {status} with {body}"
    );
}

/// One ec2Query action, answered as `(status, body)`.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "ec2", REGION, EC2_API_VERSION, action, members).await
}

/// One Client VPN endpoint of the account, created with no client connect handler at all.
async fn client_vpn_endpoint(router: &MultiServiceRouter, case: &str, cidr: &str) -> String {
    let (status, body) = ec2(
        router,
        "CreateClientVpnEndpoint",
        &[
            ("ClientCidrBlock", cidr),
            ("ServerCertificateArn", SERVER_CERTIFICATE),
            ("Authentication.1.Type", "certificate-authentication"),
            (
                "Authentication.1.MutualAuthentication.ClientRootCertificateChainArn",
                SERVER_CERTIFICATE,
            ),
            ("ConnectionLogOptions.Enabled", "false"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup {case:?}: CreateClientVpnEndpoint must succeed, got {status} with {body}"
    );
    element(&body, "clientVpnEndpointId")
}

/// The sentence EC2 refuses a handler naming a function the account holds none of with
/// (`state::lambda_functions::client_connect_handler_not_found_message`).
fn not_found_message(function_arn: &str) -> String {
    format!("Lambda function {function_arn} not found")
}

/// One row of the modification table: its name, the client connect options the modification
/// states as form parameters, and whether the call must be served.
type ModificationRow = (&'static str, Vec<(&'static str, String)>, bool);

/// RULE: a modification that configures a client connect handler is served for a function the
/// account HOLDS and refused for one it does not, with nothing written either way but what it
/// accepted.
#[tokio::test]
async fn a_client_connect_handler_is_resolved_against_lambda_before_it_is_stored() {
    let router = emulator();
    let held = create_function(&router, "the held function", "AWSClientVPN-held").await;
    let gone = create_function(&router, "the deleted function", "AWSClientVPN-gone").await;
    delete_function(&router, "the deleted function", "AWSClientVPN-gone").await;
    let endpoint = client_vpn_endpoint(&router, "the endpoint under test", "10.80.0.0/22").await;

    // (case, the options the modification states, whether it must be served). The one served
    // HANDLER row is last, so the read back below reports what it wrote.
    let rows: Vec<ModificationRow> = vec![
        (
            "options naming no function at all, which configure no handler",
            vec![("ClientConnectOptions.Enabled", "false".to_string())],
            true,
        ),
        (
            "a handler naming a function the account deleted",
            vec![
                ("ClientConnectOptions.Enabled", "true".to_string()),
                ("ClientConnectOptions.LambdaFunctionArn", gone.clone()),
            ],
            false,
        ),
        (
            "a handler naming a function that never existed",
            vec![
                ("ClientConnectOptions.Enabled", "true".to_string()),
                (
                    "ClientConnectOptions.LambdaFunctionArn",
                    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:AWSClientVPN-never"),
                ),
            ],
            false,
        ),
        (
            "a deleted function named with the handler DISABLED, which still configures it",
            vec![
                ("ClientConnectOptions.Enabled", "false".to_string()),
                ("ClientConnectOptions.LambdaFunctionArn", gone.clone()),
            ],
            false,
        ),
        (
            "a bare function name, which is no function ARN at all",
            vec![
                ("ClientConnectOptions.Enabled", "true".to_string()),
                (
                    "ClientConnectOptions.LambdaFunctionArn",
                    "AWSClientVPN-held".to_string(),
                ),
            ],
            false,
        ),
        (
            "a handler naming a function the account holds",
            vec![
                ("ClientConnectOptions.Enabled", "true".to_string()),
                ("ClientConnectOptions.LambdaFunctionArn", held.clone()),
            ],
            true,
        ),
    ];
    for (case, options, served) in rows {
        let mut members: Vec<(&str, &str)> =
            vec![("ClientVpnEndpointId", endpoint.as_str())];
        members.extend(options.iter().map(|(name, value)| (*name, value.as_str())));
        let (status, body) = ec2(&router, "ModifyClientVpnEndpoint", &members).await;
        if served {
            assert_eq!(
                (status, opt_element(&body, "return")),
                (200, Some("true".to_string())),
                "case {case:?}: expected HTTP 200 Return=true, got {status} with {body}"
            );
            continue;
        }
        let function_arn = options
            .iter()
            .find(|(name, _)| *name == "ClientConnectOptions.LambdaFunctionArn")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        assert_eq!(
            (
                status,
                opt_element(&body, "Code"),
                opt_element(&body, "Message")
            ),
            (
                400,
                Some(INVALID_PARAMETER_VALUE.to_string()),
                Some(not_found_message(&function_arn))
            ),
            "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_VALUE} naming {function_arn}, \
             got {status} with {body}"
        );
    }

    // What the endpoint HOLDS afterwards is what the one served modification wrote: the refused
    // ones left nothing behind.
    let (status, described) = ec2(
        &router,
        "DescribeClientVpnEndpoints",
        &[("ClientVpnEndpointId.1", endpoint.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the read back\": DescribeClientVpnEndpoints must answer, got {status} with \
         {described}"
    );
    assert_eq!(
        opt_element(&described, "lambdaFunctionArn"),
        Some(held.clone()),
        "case \"the read back\": expected the handler the served modification wrote, got \
         {described}"
    );
}

/// RULE: the same gate stands on the CREATE, so an endpoint is never created with a handler the
/// account holds no function for.
#[tokio::test]
async fn a_create_naming_a_handler_the_account_holds_no_function_for_is_refused() {
    let router = emulator();
    let gone = create_function(&router, "the deleted function", "AWSClientVPN-create").await;
    delete_function(&router, "the deleted function", "AWSClientVPN-create").await;

    let case = "a create whose client connect handler names a deleted function";
    let (status, body) = ec2(
        &router,
        "CreateClientVpnEndpoint",
        &[
            ("ClientCidrBlock", "10.81.0.0/22"),
            ("ServerCertificateArn", SERVER_CERTIFICATE),
            ("Authentication.1.Type", "certificate-authentication"),
            (
                "Authentication.1.MutualAuthentication.ClientRootCertificateChainArn",
                SERVER_CERTIFICATE,
            ),
            ("ConnectionLogOptions.Enabled", "false"),
            ("ClientConnectOptions.Enabled", "true"),
            ("ClientConnectOptions.LambdaFunctionArn", gone.as_str()),
        ],
    )
    .await;
    assert_eq!(
        (
            status,
            opt_element(&body, "Code"),
            opt_element(&body, "Message")
        ),
        (
            400,
            Some(INVALID_PARAMETER_VALUE.to_string()),
            Some(not_found_message(&gone))
        ),
        "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_VALUE} naming {gone}, got {status} \
         with {body}"
    );

    // Nothing was created: the account holds no Client VPN endpoint at all.
    let (status, described) = ec2(&router, "DescribeClientVpnEndpoints", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeClientVpnEndpoints must answer, got {status} with {described}"
    );
    assert_eq!(
        opt_element(&described, "clientVpnEndpointId"),
        None,
        "case {case:?}: expected a refused create to leave no endpoint, got {described}"
    );

    // The control: the same create naming a function the account HOLDS is served, and the
    // endpoint it created reports the handler it stated.
    let held = create_function(&router, "the held function", "AWSClientVPN-served").await;
    let (status, body) = ec2(
        &router,
        "CreateClientVpnEndpoint",
        &[
            ("ClientCidrBlock", "10.82.0.0/22"),
            ("ServerCertificateArn", SERVER_CERTIFICATE),
            ("Authentication.1.Type", "certificate-authentication"),
            (
                "Authentication.1.MutualAuthentication.ClientRootCertificateChainArn",
                SERVER_CERTIFICATE,
            ),
            ("ConnectionLogOptions.Enabled", "false"),
            ("ClientConnectOptions.Enabled", "true"),
            ("ClientConnectOptions.LambdaFunctionArn", held.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a create naming a function the account holds\": expected HTTP 200, got {status} \
         with {body}"
    );
    let created = element(&body, "clientVpnEndpointId");
    let (status, described) = ec2(
        &router,
        "DescribeClientVpnEndpoints",
        &[("ClientVpnEndpointId.1", created.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a create naming a function the account holds\": the read back must answer, got \
         {status} with {described}"
    );
    assert_eq!(
        opt_element(&described, "lambdaFunctionArn"),
        Some(held.clone()),
        "case \"a create naming a function the account holds\": expected the handler it stated, \
         got {described}"
    );
}
