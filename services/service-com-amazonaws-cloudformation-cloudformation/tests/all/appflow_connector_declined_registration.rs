// SPDX-License-Identifier: CC0-1.0

//! What a stack reports when the provisioning Lambda of the Amazon AppFlow CONNECTOR one of its
//! templates declares DECLINES the registration — end to end over each service's own wire.
//!
//! **The rule under test.** A refusal the connector ENDPOINT answered is the downstream service
//! failing rather than the declaration being wrong: the `AWS::AppFlow::Connector` provider maps
//! none of that service's connector-endpoint exceptions, so CloudFormation files the failed
//! resource under the resource-provider plugin's class for a service that failed
//! (`HandlerErrorCode: GeneralServiceException`) — which is what tells a client to inspect the
//! connector rather than to repair the template. The reason quotes that service's own sentence
//! followed by its SDK's diagnostic of the call, and this provider's SDK words the bare
//! envelope: `(Service: <the SDK's name for it>, Status Code: <the status it answered>, Request
//! ID: <the call's id>)` and nothing after it.
//!
//! The fixed text is AppFlow's connector-communication opening, its `returned the following
//! error: Details: ` clause, the `, ErrorCode: ` that joins the code the connector classified
//! its failure under, the period that closes the clause, and the SDK's envelope; the variable
//! parts are the connector's label, the message the connector worded, the code it stated and
//! the per-run request id and token — read for their FORM and never compared literally.
//!
//! The rows differ along what the rule generalises over: WHAT the connector's answer states
//! about its failure — a message and a code, and a message alone, which has no code clause to
//! carry.
//!
//! The positive control is `appflow_connector_provisioning`, where the same template shape with
//! a connector that does not decline reaches `CREATE_COMPLETE` and Amazon AppFlow itself holds
//! the registration — so these rows are refusals of what is otherwise served.
//!
//! Everything goes through the one router `harness.rs` builds: CloudFormation over its awsQuery
//! wire, AWS Lambda and Amazon AppFlow over their own.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic, create_stack, failed_resource_reason, quoted_and_class, router,
    settled_stack_status, stack_event_reasons, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;

/// The types the template declares.
const CONNECTOR: &str = "AWS::AppFlow::Connector";
const FUNCTION: &str = "AWS::Lambda::Function";
const ROLE: &str = "AWS::IAM::Role";

/// The logical ids it declares them under.
const ROLE_ID: &str = "ConnectorFnRole";
const FUNCTION_ID: &str = "ConnectorFn";
const CONNECTOR_ID: &str = "Connector";

/// The resource status a resource whose create failed is recorded in, and the status such a
/// stack settles in.
const CREATE_FAILED: &str = "CREATE_FAILED";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The one provisioning type Amazon AppFlow's own model declares for a custom connector
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// The runtime the connector's function runs on and the handler inside the inline package
/// CloudFormation builds for it.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.lambda_handler";

/// The SDK's own name for Amazon AppFlow, which its diagnostic names the called service by
/// (`smithy_query(query="service_info")` on that service's model: `sdkId: "Appflow"`).
const APPFLOW_SDK_NAME: &str = "Appflow";

/// The status Amazon AppFlow answers a failure the connector endpoint reported with
/// (`ConnectorServerException`, client, `httpError` 400 — `smithy_query(query="operation",
/// operation="RegisterConnector")`).
const CONNECTOR_FAILURE_STATUS: u16 = 400;

/// The `HandlerErrorCode` a refusal the downstream service answered is filed under, and the one
/// a refusal of the REQUEST itself would be filed under — the class these rows must NOT carry.
const HANDLER_ERROR_SERVICE_FAILED: &str = "GeneralServiceException";
const HANDLER_ERROR_INVALID_REQUEST: &str = "InvalidRequest";

/// The clause an SDK that counts attempts appends past the envelope — which this provider's
/// does not word at all.
const SDK_ATTEMPT_CLAUSE: &str = "SDK Attempt Count";

/// One declining connector: what its function answers AppFlow's configuration ask with, and what
/// the reason must then quote.
struct Row {
    case: &'static str,
    stack: &'static str,
    label: &'static str,
    /// The document the connector's own function answers with.
    answered: fn() -> Value,
    /// The message the connector worded, which the quoted detail carries.
    detail: &'static str,
    /// The code the connector classified its failure under, or `None` for an answer that states
    /// none — which carries no code clause at all.
    error_code: Option<&'static str>,
}

/// The template a row deploys: the execution role, the connector's own function with the
/// declining answer inline, and the connector registered against it.
fn template(row: &Row) -> String {
    let source = format!(
        "import json\n\ndef lambda_handler(event, context):\n    return json.loads({})\n",
        json!((row.answered)().to_string()),
    );
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: {
                "Type": ROLE,
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            FUNCTION_ID: {
                "Type": FUNCTION,
                "Properties": {
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "Code": { "ZipFile": source },
                },
            },
            CONNECTOR_ID: {
                "Type": CONNECTOR,
                "DependsOn": [FUNCTION_ID],
                "Properties": {
                    "ConnectorLabel": row.label,
                    "ConnectorProvisioningType": LAMBDA,
                    "ConnectorProvisioningConfig": {
                        "Lambda": { "LambdaArn": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] } },
                    },
                    "Description": "a connector that declines its own registration",
                },
            },
        },
    })
    .to_string()
}

/// A connector that declines the registration fails the resource under the class for a service
/// that FAILED, with the connector's own sentence and the bare SDK envelope.
#[tokio::test]
async fn a_declined_appflow_connector_is_reported_as_a_downstream_service_failure() {
    let rows = [
        Row {
            case: "a decline stating a message and a code",
            stack: "appflow-connector-declined-coded",
            label: "DecliningCodedConnector",
            answered: || {
                json!({
                    "isSuccess": false,
                    "errorDetails": {
                        "errorCode": "InvalidArgument",
                        "errorMessage": "this connector declines registration in its \
                                         configuration answer",
                    },
                })
            },
            detail: "this connector declines registration in its configuration answer",
            error_code: Some("InvalidArgument"),
        },
        Row {
            case: "a decline stating a message alone",
            stack: "appflow-connector-declined-plain",
            label: "DecliningPlainConnector",
            answered: || {
                json!({
                    "isSuccess": false,
                    "errorDetails": { "errorMessage": "no configuration was deployed" },
                })
            },
            detail: "no configuration was deployed",
            error_code: None,
        },
    ];

    // ONE emulator for every row: assembling the service set is the costly part of a deployment
    // test, and the rows are kept apart by naming every stack and connector they declare.
    let router = router();
    for row in &rows {
        // BOXED: the per-row deployment's own future is large (a whole stack lifecycle over the
        // assembled emulator), so it is built on the heap rather than inside this test's future.
        Box::pin(declined(&router, row)).await;
    }
}

/// Deploy `row`'s stack and assert everything the rule says about the failed connector.
async fn declined(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let (status, created) =
        create_stack(router, row.stack, &template(row), &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
    );
    let settled = settled_stack_status(case, router, REGION, row.stack).await;
    assert_eq!(
        settled, ROLLBACK_COMPLETE,
        "case {case:?}: a declined registration must roll the stack back, got {settled:?}; the \
         events: {:?}",
        stack_event_reasons(router, REGION, row.stack).await
    );

    let reason =
        failed_resource_reason(case, router, REGION, row.stack, CONNECTOR_ID, CREATE_FAILED).await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert_eq!(
        class, HANDLER_ERROR_SERVICE_FAILED,
        "case {case:?}: a refusal the connector endpoint answered is the downstream service \
         failing, not a request to repair, got {reason:?}"
    );
    assert_ne!(
        class, HANDLER_ERROR_INVALID_REQUEST,
        "case {case:?}: got {reason:?}"
    );

    // The connector's own sentence: AppFlow's opening, the connector the ask was put to, and the
    // detail that connector answered — with the code it classified the failure under joined to
    // the detail and closed by a period.
    let opens = format!(
        "Error while communicating to connector: The request failed because the service  {} \
         returned the following error: Details: ",
        row.label,
    );
    let sentence = quoted.strip_prefix(&opens).unwrap_or_else(|| {
        panic!("case {case:?}: expected the reason to open with {opens:?}, got {quoted:?}")
    });
    let detail = match row.error_code {
        Some(code) => format!("{}, ErrorCode: {code}.", row.detail),
        None => row.detail.to_string(),
    };
    assert!(
        sentence.starts_with(&detail),
        "case {case:?}: expected the quoted detail {detail:?}, got {sentence:?}"
    );

    // Then the diagnostic this provider's SDK appends: the bare envelope, with no attempt count
    // after it and no error-code clause inside it.
    assert_sdk_diagnostic(case, &quoted, APPFLOW_SDK_NAME, CONNECTOR_FAILURE_STATUS);
    assert!(
        !quoted.contains(SDK_ATTEMPT_CLAUSE),
        "case {case:?}: this provider's SDK words no attempt count, got {quoted:?}"
    );
    assert!(
        !quoted.contains("(Error Code: "),
        "case {case:?}: the connector's code is carried by the detail's own clause, not a \
         parenthesised one, got {quoted:?}"
    );
}
