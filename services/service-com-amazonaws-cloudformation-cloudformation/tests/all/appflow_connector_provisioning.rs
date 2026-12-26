// SPDX-License-Identifier: CC0-1.0

//! The Amazon AppFlow custom CONNECTOR a stack declares, end to end — beside the AWS Lambda
//! function it is deployed as and the execution role that function runs under.
//!
//! RULE: a resource type Amazon Web Services publishes is one a template may DECLARE, and a
//! declaration of it is deployed by calling the service that OWNS the type — so the handle the
//! stack publishes (`Ref`) resolves in that service, the value the type publishes
//! (`Fn::GetAtt ConnectorArn`) is the one that service reported, an in-place update re-points the
//! resource there rather than replacing it, and deleting the stack takes the resource away in
//! that service. `Template format error: Unrecognized resource types: [<types>]` is reserved for
//! a type CloudFormation does not know, so no assertion about `AWS::AppFlow::Connector` may ever
//! see it — while a type that really is unknown still earns exactly that refusal.
//!
//! The rows of the deploy table differ along what the rule generalises over: whether the
//! template NAMES the connector or leaves CloudFormation to generate its label, the description
//! the declaration carries, and the Lambda the connector is deployed as.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds —
//! the CloudFormation calls over its awsQuery wire and the AppFlow calls over its `restJson1`
//! wire — so what is asserted is what a client that deploys the template and then calls AppFlow
//! observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack, settled_stack_status, stack_event_reasons,
    xml_text, REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};

/// The resource type under test.
const CONNECTOR: &str = "AWS::AppFlow::Connector";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with: the
/// refusal this type may never earn, and the one an unknown type must.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The account this emulator serves, which every ARN it mints carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The terminal `StackStatus` values this suite waits for.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The one provisioning type Amazon AppFlow's own model declares for a custom connector
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// The `ConnectorType` that stands for a connector an account REGISTERED, which
/// `DescribeConnector` takes beside the label (`smithy_query(query="shape",
/// shape="ConnectorType")`), and the upper-case token that service EMITS for that family when it
/// reports a connector's own type.
const CUSTOM_CONNECTOR: &str = "CustomConnector";
const CUSTOM_CONNECTOR_TOKEN: &str = "CUSTOMCONNECTOR";

/// The logical ids the template declares and the keys it publishes the connector's two handles
/// under.
const ROLE_ID: &str = "ConnectorFnRole";
const FUNCTION_ID: &str = "ConnectorFn";
const CONNECTOR_ID: &str = "Connector";
const REF_OUTPUT: &str = "ConnectorRef";
const ARN_OUTPUT: &str = "ConnectorArn";
const FUNCTION_ARN_OUTPUT: &str = "ConnectorFnArn";

/// Call one Amazon AppFlow operation over the `restJson1` wire its model declares: a POST to its
/// endpoint in [`REGION`], signed (in the routing sense) with this crate's harness credential.
async fn appflow(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://appflow.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("appflow.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/appflow/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// What Amazon AppFlow's own read of the connector `label` answers: the status and the
/// `connectorConfiguration` it reports, which is what says whether the deployment really
/// registered anything.
async fn held_connector(router: &MultiServiceRouter, label: &str) -> (u16, Value) {
    let (status, body) = appflow(
        router,
        "/describe-connector",
        &json!({ "connectorType": CUSTOM_CONNECTOR, "connectorLabel": label }),
    )
    .await;
    let configuration = body
        .get("connectorConfiguration")
        .cloned()
        .unwrap_or(Value::Null);
    (status, configuration)
}

/// One row of [`a_declared_connector_is_registered_in_appflow`]: the stack it deploys, whether it
/// names the connector itself, and what it says about it.
struct DeployRow {
    case: &'static str,
    stack: &'static str,
    /// The label the template declares, or `None` for a declaration that leaves CloudFormation to
    /// generate it — which is what makes the generated name a case of its own.
    label: Option<&'static str>,
    description: &'static str,
    /// The description the UPDATE leg restates, which is applied in place.
    updated_description: &'static str,
}

/// The template a row deploys: the execution role, the function the connector is deployed as, and
/// the connector itself, with the connector's two published handles and the function's ARN as
/// outputs.
fn template(row: &DeployRow, description: &str) -> String {
    let mut connector = json!({
        "ConnectorProvisioningType": LAMBDA,
        "ConnectorProvisioningConfig": {
            "Lambda": { "LambdaArn": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] } },
        },
        "Description": description,
    });
    if let Some(label) = row.label {
        connector["ConnectorLabel"] = json!(label);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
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
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "nodejs20.x",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "Code": { "ZipFile": "exports.handler = async () => ({});" },
                },
            },
            CONNECTOR_ID: {
                "Type": CONNECTOR,
                "DependsOn": [FUNCTION_ID],
                "Properties": connector,
            },
        },
        "Outputs": {
            REF_OUTPUT: { "Value": { "Ref": CONNECTOR_ID } },
            ARN_OUTPUT: { "Value": { "Fn::GetAtt": [CONNECTOR_ID, "ConnectorArn"] } },
            FUNCTION_ARN_OUTPUT: { "Value": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] } },
        },
    })
    .to_string()
}

/// A declared `AWS::AppFlow::Connector` is REGISTERED in Amazon AppFlow itself, under the label
/// the stack published and against the function the stack deployed beside it; an in-place update
/// re-points the registration without changing either handle, and deleting the stack unregisters
/// it there.
#[tokio::test]
async fn a_declared_connector_is_registered_in_appflow() {
    let rows = [
        DeployRow {
            case: "a connector the template names",
            stack: "appflow-connector-named",
            label: Some("AcmeCrm"),
            description: "The Acme CRM application",
            updated_description: "The Acme CRM application release two",
        },
        DeployRow {
            case: "a connector CloudFormation names",
            stack: "appflow-connector-generated",
            label: None,
            description: "A connector whose label the stack generates",
            updated_description: "A connector whose label the stack keeps",
        },
    ];

    // ONE emulator for every row: assembling the service set is the costly part of a deployment
    // test, and the rows are kept apart by naming every stack they deploy distinctly.
    let router = router();
    for row in &rows {
        // BOXED: the per-row deployment's own future is large (a whole stack lifecycle over the
        // assembled emulator), so it is built on the heap rather than inside this test's future.
        Box::pin(deployed_and_torn_down(&router, row)).await;
    }
}

/// Deploy `row`'s stack on `router`, assert everything the rule says about it, and tear it down
/// again — one row of [`a_declared_connector_is_registered_in_appflow`]'s table.
async fn deployed_and_torn_down(router: &MultiServiceRouter, row: &DeployRow) {
    let case = row.case;
    let (status, created) = create_stack(
        router,
        row.stack,
        &template(row, row.description),
        &acknowledging_iam(&[]),
    )
    .await;
    assert!(
        !created.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: {CONNECTOR} is a type CloudFormation publishes, so the template-format \
         refusal is never the answer; got {created}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
    );
    // The id the create published, which is what still addresses the stack once a completed
    // DELETE has taken its NAME out of the account's live stacks.
    let stack_id = xml_text(&created, "StackId").unwrap_or_default();

    let described = settled_stack(case, router, REGION, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        CREATE_COMPLETE,
        "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {described}; the \
         events: {:?}",
        stack_event_reasons(router, REGION, row.stack).await
    );

    // `Ref` publishes the connector's LABEL — the declared one, or the one CloudFormation
    // generated for a declaration that named none.
    let label = output_value(&described, REF_OUTPUT).unwrap_or_default();
    match row.label {
        Some(declared) => assert_eq!(
            label, declared,
            "case {case:?}: expected Ref to publish the declared label, got {described}"
        ),
        None => assert!(
            label.starts_with(row.stack) && label.contains(CONNECTOR_ID),
            "case {case:?}: expected a generated label naming the stack and the logical id, got \
             {label:?}"
        ),
    }
    // And `Fn::GetAtt ConnectorArn` publishes the ARN that service minted for the registration.
    assert_eq!(
        output_value(&described, ARN_OUTPUT),
        Some(format!("arn:aws:appflow:{REGION}:{ACCOUNT}:connector/{label}")),
        "case {case:?}: expected the ARN AppFlow minted for the connector, got {described}"
    );

    // The registration EXISTS in the service that owns it, carrying what the declaration said —
    // the function the stack deployed beside it included.
    let function_arn = output_value(&described, FUNCTION_ARN_OUTPUT).unwrap_or_default();
    let (read, reported) = held_connector(router, &label).await;
    assert_eq!(
        read, 200,
        "case {case:?}: expected AppFlow to hold the connector {label:?}, got {reported}"
    );
    assert_eq!(
        (
            reported.get("connectorLabel").and_then(Value::as_str),
            reported.get("connectorType").and_then(Value::as_str),
            reported.get("connectorDescription").and_then(Value::as_str),
            reported
                .get("connectorProvisioningType")
                .and_then(Value::as_str),
            reported.get("connectorProvisioningConfig").cloned(),
        ),
        (
            Some(label.as_str()),
            Some(CUSTOM_CONNECTOR_TOKEN),
            Some(row.description),
            Some(LAMBDA),
            Some(json!({ "lambda": { "lambdaArn": function_arn } })),
        ),
        "case {case:?}: expected the declared registration in AppFlow, got {reported}"
    );
    let registered_at = reported.get("registeredAt").cloned();

    // An UPDATE of a property the owning API applies in place re-points the registration there,
    // keeping both published handles and the instant the register recorded.
    let (status, updated) = call(
        router,
        "UpdateStack",
        &acknowledging_iam(&[
            member("StackName", row.stack),
            member("TemplateBody", &template(row, row.updated_description)),
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {updated}"
    );
    let described = settled_stack(case, router, REGION, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        UPDATE_COMPLETE,
        "case {case:?}: expected the stack to reach {UPDATE_COMPLETE}, got {described}; the \
         events: {:?}",
        stack_event_reasons(router, REGION, row.stack).await
    );
    assert_eq!(
        (
            output_value(&described, REF_OUTPUT),
            output_value(&described, ARN_OUTPUT),
        ),
        (
            Some(label.clone()),
            Some(format!("arn:aws:appflow:{REGION}:{ACCOUNT}:connector/{label}")),
        ),
        "case {case:?}: expected the update to keep both published handles, got {described}"
    );
    let (read, reported) = held_connector(router, &label).await;
    assert_eq!(
        (
            read,
            reported.get("connectorDescription").and_then(Value::as_str),
            reported.get("registeredAt").cloned(),
        ),
        (200, Some(row.updated_description), registered_at),
        "case {case:?}: expected the re-pointed registration in AppFlow, got {reported}"
    );

    // Deleting the stack unregisters the connector in the service that holds it.
    let (deleted, body) = call(router, "DeleteStack", &[member("StackName", row.stack)]).await;
    assert_eq!(
        deleted, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {deleted} with {body}"
    );
    assert_eq!(
        settled_stack_status(case, router, REGION, &stack_id).await,
        DELETE_COMPLETE,
        "case {case:?}: expected the stack to reach {DELETE_COMPLETE}"
    );
    let (gone, answered) = held_connector(router, &label).await;
    assert_eq!(
        gone, 404,
        "case {case:?}: expected AppFlow to hold no connector {label:?} once the stack is gone, \
         got {answered}"
    );
}

/// The template-format refusal stays reserved: a type CloudFormation really does not publish is
/// refused with it and creates nothing, whichever namespace the name imitates.
#[tokio::test]
async fn an_unpublished_type_still_earns_the_template_format_refusal() {
    let router = router();
    // The rows differ in HOW the name misses: a connector type of the same namespace that does
    // not exist, a plural of the real one, and a namespace of no service at all.
    let unknown = [
        "AWS::AppFlow::ConnectorRegistration",
        "AWS::AppFlow::Connectors",
        "AWS::NotAService::Connector",
    ];
    for (index, resource_type) in unknown.into_iter().enumerate() {
        let body = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                CONNECTOR_ID: {
                    "Type": resource_type,
                    "Properties": { "ConnectorLabel": "AcmeCrm" },
                },
            },
        })
        .to_string();
        let stack = format!("appflow-connector-unknown-{index}");
        let (status, refused) = create_stack(&router, &stack, &body, &[]).await;
        assert_eq!(
            status, 400,
            "case {resource_type:?}: expected HTTP 400, got {status} with {refused}"
        );
        assert!(
            refused.contains(&format!("{UNRECOGNIZED_PREFIX}{resource_type}]")),
            "case {resource_type:?}: expected the template-format refusal naming the type, got \
             {refused}"
        );
    }
}
