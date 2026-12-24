// SPDX-License-Identifier: CC0-1.0

//! `RegisterConnector` and `DescribeConnector` for a CUSTOM connector: the Lambda the
//! registration names, driven over HTTP against the Lambda service this emulator holds.
//!
//! **The rule under test.** A custom connector IS the Lambda function the caller deployed it as
//! — "before you can register the connector, you must deploy the associated AWS lambda function
//! in your account" — so a registration is accepted only when the value it names is a Lambda
//! FUNCTION ARN and that function EXISTS. The two failures are different classes, because the
//! remediation differs: a value the service cannot read as a function ARN is a bad request
//! parameter, refused with `ValidationException` (HTTP 400) and AppFlow's fixed ARN-format
//! sentence, while a well-formed ARN naming a function Lambda does not hold is what the
//! connector answered, reported with `ConnectorServerException` (HTTP 400) carrying the
//! connector error code and the sentence AppFlow words around Lambda's own answer. A label is
//! therefore resolvable only while a registration AppFlow ACCEPTED is held under it: a
//! `DescribeConnector` of any other label misses, and reports that absence.
//!
//! The rows differ along what the rule generalises over: which part of the ARN is not a
//! function's (the vendor, the resource type, the Region, the account, the name), and which way
//! a well-formed ARN names a function this account does not hold (a name nothing created, a name
//! one character off, the same name in another Region).
//!
//! Both services are mounted on the ONE shared engine the router mounts them on, so the
//! registration resolves the function against the very Lambda a client creates it in: the AppFlow
//! calls go in as the `restJson1` requests a client sends, and the function is created with the
//! `CreateFunction` request a client sends.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{
    appflow_with_engine, call, Answer, ACCOUNT, FIXTURE_ACCESS_KEY_ID, REGION,
};

/// The HTTP bindings of the two operations under test
/// (`smithy_query(query="operation", operation="RegisterConnector,DescribeConnector")`).
const REGISTER_CONNECTOR: &str = "/register-connector";
const DESCRIBE_CONNECTOR: &str = "/describe-connector";

/// The `connectorType` a connector the account registered itself is of
/// (`smithy_query(query="shape", shape="ConnectorType")`: `CustomConnector`).
const CUSTOM_CONNECTOR: &str = "CustomConnector";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// The class a request naming no Lambda function is refused under, and the status that shape
/// carries (`smithy_query(query="shape", shape="ValidationException")`: @httpError 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The class a connector that could not be reached is reported under, and its status
/// (`smithy_query(query="shape", shape="ConnectorServerException")`: @httpError 400).
const CONNECTOR_SERVER_EXCEPTION: &str = "ConnectorServerException";
const CONNECTOR_FAILURE_STATUS: u16 = 400;

/// The class and status an absent resource is reported under
/// (`smithy_query(query="shape", shape="ResourceNotFoundException")`: @httpError 404).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

/// A deployment package as `Code.ZipFile` carries it: base64 in a `restJson1` JSON body. The
/// content is irrelevant here — only that Lambda accepts it and stores a function — so it is a
/// fixed, valid base64 constant rather than a built archive.
const ZIP_FILE: &str = "UEsDBAoAAAAAAAAAAAA=";

/// An execution role ARN inside Lambda's own `RoleArn` pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/connector-exec";

/// AppFlow and Lambda on ONE engine.
pub(crate) fn emulator() -> MultiServiceRouter {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// One request addressed to Lambda.
pub(crate) async fn lambda_request(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://lambda.{REGION}.amazonaws.com{path}"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{REGION}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Create a Lambda function and answer the ARN Lambda minted for it.
async fn create_function(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = lambda_request(
        router,
        "POST",
        "/2015-03-31/functions",
        &json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": ZIP_FILE },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected Lambda to create {name}, got {status} {created:?}"
    );
    let arn = created
        .get("FunctionArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        arn,
        format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}"),
        "case {case:?}: expected the function ARN Lambda mints, got {arn:?}"
    );
    arn
}

/// One `RegisterConnector` naming `lambda_arn` under `label`.
async fn register(router: &MultiServiceRouter, label: &str, lambda_arn: &str) -> Answer {
    call(
        router,
        REGISTER_CONNECTOR,
        &json!({
            "connectorLabel": label,
            "connectorProvisioningType": LAMBDA,
            "connectorProvisioningConfig": { "lambda": { "lambdaArn": lambda_arn } },
        }),
    )
    .await
}

/// One `DescribeConnector` of the custom connector registered under `label`.
async fn describe(router: &MultiServiceRouter, label: &str) -> Answer {
    call(
        router,
        DESCRIBE_CONNECTOR,
        &json!({ "connectorType": CUSTOM_CONNECTOR, "connectorLabel": label }),
    )
    .await
}

/// The sentence AppFlow refuses a value that names no Lambda function with: fixed from end to
/// end, quoting neither the value nor the member it was stated under.
const LAMBDA_ARN_FORMAT_INVALID: &str = "The format of the Lambda ARN is not valid.";

/// What AppFlow's sentence for an absent function reads up to the id Lambda gave that one call —
/// the per-call part, which no assertion here pins to a value.
fn absent_function_prefix(label: &str, lambda_arn: &str) -> String {
    format!(
        "Error while communicating to connector: The request failed because the service  {label} \
         returned the following error: Details: Function not found: {lambda_arn}:$LATEST \
         (Service: AWSLambdaInternal; Status Code: 404; Error Code: ResourceNotFoundException; \
         Request ID: "
    )
}

/// How that sentence closes, after the per-call id.
const ABSENT_FUNCTION_SUFFIX: &str = "; Proxy: null).";

/// A value a registration may name, and whether it denotes a Lambda function at all.
///
/// Every value here satisfies the modelled `@pattern` on `ARN`
/// (`smithy_query(query="shape", shape="ARN")`: `^arn:aws:.*:.*:[0-9]+:`), so the pattern cannot
/// be what decides any of these rows — only the semantic check beyond it can.
const ARN_ROWS: [(&str, &str, bool); 9] = [
    (
        "an ARN of another service",
        "arn:aws:appflow:us-east-1:000000000000:connector/Acme",
        false,
    ),
    (
        "an ARN of another Lambda resource",
        "arn:aws:lambda:us-east-1:000000000000:layer:acme",
        false,
    ),
    (
        "a resource type the function type is a prefix of",
        "arn:aws:lambda:us-east-1:000000000000:functions:acme",
        false,
    ),
    (
        "the function resource type with no name after it",
        "arn:aws:lambda:us-east-1:000000000000:function:",
        false,
    ),
    (
        "the function resource type alone",
        "arn:aws:lambda:us-east-1:000000000000:function",
        false,
    ),
    (
        "an ARN carrying no Region",
        "arn:aws:lambda::000000000000:function:acme",
        false,
    ),
    (
        "a Region field that is no Region label",
        "arn:aws:lambda:us east 1:000000000000:function:acme",
        false,
    ),
    (
        "an account field shorter than an account id",
        "arn:aws:lambda:us-east-1:12345:function:acme",
        false,
    ),
    (
        "an ARN that does name a function",
        "arn:aws:lambda:us-east-1:000000000000:function:acme-crm-connector",
        true,
    ),
];

/// A value that fails the MODELLED pattern never reaches the semantic check: it is refused by
/// the boundary in AWS's constraint sentence, which quotes the expression the whole value must
/// match — a different sentence from the fixed one a value that satisfies the pattern but names
/// no function is refused with.
#[tokio::test]
async fn a_value_outside_the_modelled_pattern_is_refused_in_the_constraint_sentence() {
    let router = emulator();
    // The member's shape and its pattern (`smithy_query(query="shape", shape="ARN")`: @length
    // 0..512, @pattern ^arn:aws:.*:.*:[0-9]+:) — anchored at its open and left open at its
    // close, so the expression the whole value must match closes with the run it admits.
    let quoted = r"arn:aws:.*:.*:[0-9]+:.*";
    for (case, value) in [
        ("a plain name rather than an ARN", "acme-crm-handler"),
        ("an ARN of another partition", "arn:aws-cn:lambda:cn-north-1:000000000000:function:acme"),
        ("an ARN whose account field is no number", "arn:aws:lambda:us-east-1:account:function:acme"),
    ] {
        let answer = register(&router, "AcmeCrm", value).await;
        assert_eq!(
            (answer.status, answer.error.as_str()),
            (VALIDATION_STATUS, VALIDATION_EXCEPTION),
            "case {case:?}: expected the boundary to refuse it, got {answer:?}"
        );
        assert_eq!(
            answer.string("message"),
            format!(
                "1 validation error detected: Value '{value}' at \
                 'connectorProvisioningConfig.lambda.lambdaArn' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {quoted}"
            ),
            "case {case:?}: expected AWS's constraint sentence, got {:?}",
            answer.string("message")
        );
    }
}

/// A value that names no Lambda function is refused as the bad parameter it is, in AppFlow's
/// fixed ARN-format sentence — and nothing is registered under the label it named.
#[tokio::test]
async fn a_value_that_names_no_lambda_function_is_refused() {
    let router = emulator();
    // The one row that DOES name a function needs that function to exist, so the ARN form is
    // the only thing deciding these rows.
    create_function(
        "an ARN that does name a function",
        &router,
        "acme-crm-connector",
    )
    .await;

    for (case, lambda_arn, names_a_function) in ARN_ROWS {
        // A row that names a function registers under a label of its own, so the order of the
        // rows cannot decide what any of them answers.
        let label = match names_a_function {
            true => "AcmeCrmDeployed",
            false => "AcmeCrm",
        };
        let answer = register(&router, label, lambda_arn).await;
        if names_a_function {
            assert!(
                answer.is_ok(),
                "case {case:?}: expected the registration to be accepted, got {answer:?}"
            );
            continue;
        }
        assert_eq!(
            (answer.status, answer.error.as_str()),
            (VALIDATION_STATUS, VALIDATION_EXCEPTION),
            "case {case:?}: expected the value to be refused, got {answer:?}"
        );
        assert_eq!(
            answer.string("message"),
            LAMBDA_ARN_FORMAT_INVALID,
            "case {case:?}: expected AppFlow's ARN-format sentence, got {:?}",
            answer.string("message")
        );
        // A refused registration is no registration: the label resolves to nothing.
        let read = describe(&router, label).await;
        assert_eq!(
            (read.status, read.error.as_str()),
            (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
            "case {case:?}: expected the label to resolve to nothing, got {read:?}"
        );
    }
}

/// A well-formed function ARN naming a function this account does not hold is reported as the
/// connector failure it is: the error code that classifies the class, and AppFlow's sentence
/// around the answer Lambda gave.
#[tokio::test]
async fn a_registration_whose_function_is_absent_is_a_connector_failure() {
    let router = emulator();
    let present = create_function("a function that exists", &router, "present-connector").await;

    // (case, the ARN the registration names) — every row is well formed, so only the function's
    // existence can decide the answer.
    let absent: [(&str, String); 3] = [
        (
            "a name nothing created",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:never-created"),
        ),
        (
            "a name that differs from a created one by one character",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:present-connecto"),
        ),
        (
            "the same name through another Region's endpoint",
            format!("arn:aws:lambda:eu-west-1:{ACCOUNT}:function:present-connector"),
        ),
    ];

    for (case, lambda_arn) in &absent {
        let label = "AcmeCrm";
        let answer = register(&router, label, lambda_arn).await;
        assert_eq!(
            (answer.status, answer.error.as_str()),
            (CONNECTOR_FAILURE_STATUS, CONNECTOR_SERVER_EXCEPTION),
            "case {case:?}: expected the connector failure, got {answer:?}"
        );
        assert_eq!(
            answer.string("errorCode"),
            "ConnectorError",
            "case {case:?}: expected the connector error code, got {answer:?}"
        );
        let message = answer.string("message");
        let prefix = absent_function_prefix(label, lambda_arn);
        assert!(
            message.starts_with(&prefix),
            "case {case:?}: expected the sentence to open {prefix:?}, got {message:?}"
        );
        assert!(
            message.ends_with(ABSENT_FUNCTION_SUFFIX),
            "case {case:?}: expected the sentence to close {ABSENT_FUNCTION_SUFFIX:?}, got \
             {message:?}"
        );
        // The id between them is the one Lambda gave that one call: it is there, and it is not
        // the same one twice.
        let request_id = |answered: &str| {
            answered
                .trim_start_matches(&prefix)
                .trim_end_matches(ABSENT_FUNCTION_SUFFIX)
                .to_string()
        };
        let first = request_id(message);
        assert!(
            !first.is_empty(),
            "case {case:?}: expected the call's own request id, got {message:?}"
        );
        let again = register(&router, label, lambda_arn).await;
        assert_ne!(
            request_id(again.string("message")),
            first,
            "case {case:?}: expected each call to carry its own request id, got {:?}",
            again.string("message")
        );
        // And the registration AppFlow refused was never made.
        let read = describe(&router, label).await;
        assert_eq!(
            (read.status, read.error.as_str()),
            (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
            "case {case:?}: expected the label to resolve to nothing, got {read:?}"
        );
    }

    // The same registration, naming the function that IS there, is accepted.
    let accepted = register(&router, "AcmeCrm", &present).await;
    assert!(
        accepted.is_ok(),
        "case {:?}: expected the registration to be accepted, got {accepted:?}",
        "the function that exists"
    );
}

/// A label resolves only while a registration AppFlow accepted is held under it: the refused
/// registration is reported absent, and the accepted one reads back with the Lambda it named.
#[tokio::test]
async fn a_label_resolves_only_after_a_registration_was_accepted() {
    let router = emulator();
    let label = "AcmeCrm";
    let lambda_arn = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:acme-crm-connector");

    // Before anything is registered, and after a registration AppFlow refused, the label names
    // nothing — in the one sentence AppFlow states that absence with.
    let expected_absence = format!("Connector with label {label} not found.");
    for case in [
        "a label nothing was ever registered under",
        "a label whose registration was refused",
    ] {
        let read = describe(&router, label).await;
        assert_eq!(
            (read.status, read.error.as_str()),
            (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
            "case {case:?}: expected the label to resolve to nothing, got {read:?}"
        );
        assert_eq!(
            read.string("message"),
            expected_absence,
            "case {case:?}: expected AppFlow's absence sentence, got {:?}",
            read.string("message")
        );
        let refused = register(&router, label, &lambda_arn).await;
        assert_eq!(
            refused.status, CONNECTOR_FAILURE_STATUS,
            "case {case:?}: expected the registration to be refused while the function is \
             absent, got {refused:?}"
        );
    }

    // Deploy the function the registration names, and the same request is served.
    create_function(
        "the function the registration names",
        &router,
        "acme-crm-connector",
    )
    .await;
    let registered = register(&router, label, &lambda_arn).await;
    assert!(
        registered.is_ok(),
        "expected the registration to be accepted once the function exists, got {registered:?}"
    );
    assert_eq!(
        registered.string("connectorArn"),
        format!("arn:aws:appflow:{REGION}:{ACCOUNT}:connector/{label}"),
        "expected the ARN the label makes, got {:?}",
        registered.string("connectorArn")
    );

    // And the label now resolves, to the registration that was accepted.
    let read = describe(&router, label).await;
    assert!(
        read.is_ok(),
        "expected the accepted registration to be described, got {read:?}"
    );
    assert_eq!(
        read.get("connectorConfiguration")
            .get("connectorProvisioningConfig"),
        Some(&json!({ "lambda": { "lambdaArn": lambda_arn } })),
        "expected the Lambda the registration named, got {:?}",
        read.body
    );
}
