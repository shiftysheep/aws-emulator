// SPDX-License-Identifier: CC0-1.0

//! The `SnapStartResponse` an `AWS::Lambda::Function` publishes as a return value.
//!
//! RULE under test: **a COMPOSITE return value is published as one attribute per member, under
//! the member names the owning service's own shape declares, and each carries the value that
//! service reports for the resource.** For this type the value is
//! `FunctionConfiguration$SnapStart`, whose members are `ApplyOn` (`SnapStartApplyOn`:
//! `PublishedVersions | None`) and `OptimizationStatus` (`SnapStartOptimizationStatus`:
//! `On | Off`) (`smithy_query(query="shape", shape="SnapStartResponse")` against AWS Lambda's
//! model) — so `Fn::GetAtt` reads `SnapStartResponse.ApplyOn` and
//! `SnapStartResponse.OptimizationStatus`, and both read what `GetFunctionConfiguration`
//! reports for the very function the stack created.
//!
//! Why it matters: a template that wires a function's SnapStart state into an `Output` or into
//! another resource hands its consumer the value — a consumer that reads a null, or a member
//! name no SDK models, cannot act on it at all.
//!
//! The rows differ along what the rule generalises over: what the declaration states for the
//! setting (no `SnapStart` property at all, one stating the value that takes no snapshot, and
//! one asking for a snapshot of every published version) and the runtime the function runs on.
//! Every value is read twice — out of the stack's own outputs and off AWS LAMBDA's own wire —
//! and the two must agree.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack, settled_stack_status, stack_event_reasons,
    xml_text, REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};

/// The logical id every template here declares its function under, and the two outputs it
/// publishes the composite's members through.
const FUNCTION: &str = "Handler";
const APPLY_ON_OUTPUT: &str = "ApplyOn";
const OPTIMIZATION_STATUS_OUTPUT: &str = "OptimizationStatus";

/// The two attributes the type publishes the setting under, which is what the outputs read.
const APPLY_ON_ATTRIBUTE: &str = "SnapStartResponse.ApplyOn";
const OPTIMIZATION_STATUS_ATTRIBUTE: &str = "SnapStartResponse.OptimizationStatus";

/// The inline source every function here is declared with: a handler that returns, since what
/// is under test is the setting the function reports rather than anything it computes.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// One row: what the declaration states for the function's SnapStart setting, and what both
/// members must then read.
struct Row {
    case: &'static str,
    stack: &'static str,
    function: &'static str,
    /// The runtime the function declares.
    runtime: &'static str,
    /// The `SnapStart` property the declaration carries, or `None` where it states none.
    snap_start: Option<Value>,
    /// What `SnapStartResponse.ApplyOn` must read.
    apply_on: &'static str,
    /// What `SnapStartResponse.OptimizationStatus` must read.
    optimization_status: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        // A function created WITHOUT SnapStart: the documented default for `ApplyOn` is the
        // value that snapshots nothing, and no snapshot of the function is in force.
        Row {
            case: "a function whose declaration states no SnapStart at all",
            stack: "snap-start-absent",
            function: "snap-start-absent-fn",
            runtime: "python3.12",
            snap_start: None,
            apply_on: "None",
            optimization_status: "Off",
        },
        // The same setting stated explicitly, on another runtime.
        Row {
            case: "a function stating the ApplyOn that takes no snapshot",
            stack: "snap-start-none",
            function: "snap-start-none-fn",
            runtime: "java21",
            snap_start: Some(json!({ "ApplyOn": "None" })),
            apply_on: "None",
            optimization_status: "Off",
        },
        // A function that DOES ask for a snapshot: `ApplyOn` reports what it asked for, while
        // `OptimizationStatus` "indicates whether SnapStart is activated for the specified
        // function version" only when a qualified ARN is provided — this resource is the
        // unqualified function, so no snapshot of it is in force either.
        Row {
            case: "a function asking for a snapshot of every published version",
            stack: "snap-start-published-versions",
            function: "snap-start-published-versions-fn",
            runtime: "java21",
            snap_start: Some(json!({ "ApplyOn": "PublishedVersions" })),
            apply_on: "PublishedVersions",
            optimization_status: "Off",
        },
    ]
}

/// The template one row deploys: an execution role, the function, and one output per member of
/// the composite return value.
fn template(row: &Row) -> String {
    let mut properties = json!({
        "FunctionName": row.function,
        "Runtime": row.runtime,
        "Handler": "index.handler",
        "Role": { "Fn::GetAtt": ["HandlerRole", "Arn"] },
        "Code": { "ZipFile": HANDLER_SOURCE },
    });
    if let Some(snap_start) = &row.snap_start {
        properties["SnapStart"] = snap_start.clone();
    }
    json!({
        "Resources": {
            "HandlerRole": {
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
            FUNCTION: { "Type": "AWS::Lambda::Function", "Properties": properties },
        },
        "Outputs": {
            APPLY_ON_OUTPUT: {
                "Value": { "Fn::GetAtt": [FUNCTION, APPLY_ON_ATTRIBUTE] },
            },
            OPTIMIZATION_STATUS_OUTPUT: {
                "Value": { "Fn::GetAtt": [FUNCTION, OPTIMIZATION_STATUS_ATTRIBUTE] },
            },
        },
    })
    .to_string()
}

/// What `GetFunctionConfiguration` reports for one function, over AWS Lambda's own restJson1
/// wire: `GET /2015-03-31/functions/<name>/configuration`.
async fn function_configuration(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    let uri = format!("https://lambda.{REGION}.amazonaws.com/2015-03-31/functions/{name}/configuration");
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/lambda/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed Lambda request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

#[tokio::test]
async fn a_functions_snap_start_return_value_reads_what_lambda_reports_for_it() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (status, created) = create_stack(
            &router,
            row.stack,
            &template(&row),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        let reasons = stack_event_reasons(&router, REGION, row.stack).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with {reasons:?}"
        );

        // The stack publishes BOTH members of the composite, each with a value: an output
        // reported with no value is the null a consumer cannot act on.
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let published = (
            output_value(&described, APPLY_ON_OUTPUT),
            output_value(&described, OPTIMIZATION_STATUS_OUTPUT),
        );
        let expected = (
            Some(row.apply_on.to_string()),
            Some(row.optimization_status.to_string()),
        );
        assert_eq!(
            published, expected,
            "case {case:?}: expected ({APPLY_ON_ATTRIBUTE}, {OPTIMIZATION_STATUS_ATTRIBUTE}) \
             {expected:?}, got {published:?} in {described}"
        );

        // ...and what they read is what AWS Lambda itself reports for the function, which is
        // where the values come from rather than from anything CloudFormation computed.
        let (status, reported) = function_configuration(&router, row.function).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Lambda to report the function the stack created, got \
             {status} with {reported}"
        );
        let setting = (
            reported
                .pointer("/SnapStart/ApplyOn")
                .and_then(Value::as_str)
                .map(str::to_string),
            reported
                .pointer("/SnapStart/OptimizationStatus")
                .and_then(Value::as_str)
                .map(str::to_string),
        );
        assert_eq!(
            setting, published,
            "case {case:?}: expected the published return value to be what \
             GetFunctionConfiguration reports {setting:?}, got {published:?}"
        );
    }
}

/// The complement, read off the type's own published roster rather than off one stack: the
/// attributes `AWS::Lambda::Function` publishes are the ARN and the two members of the
/// composite — and NOT a member under any other name, which is what says the roster is the
/// owning service's shape rather than a spelling of this emulator's own.
#[tokio::test]
async fn the_types_published_attributes_name_both_members_of_the_composite() {
    let case = "the registry's record of AWS::Lambda::Function";
    let (status, body) = call(
        &router(),
        "DescribeType",
        &[
            member("Type", "RESOURCE"),
            member("TypeName", "AWS::Lambda::Function"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeType, got {status} with {body}"
    );
    let schema = xml_text(&body, "Schema")
        .unwrap_or_else(|| panic!("case {case:?}: expected a Schema, got {body}"));
    let document: Value = serde_json::from_str(&schema)
        .unwrap_or_else(|error| panic!("case {case:?}: expected JSON, got {schema:?} ({error})"));
    for composite_member in ["ApplyOn", "OptimizationStatus"] {
        let pointer = format!("/properties/SnapStartResponse/properties/{composite_member}");
        assert!(
            document.pointer(&pointer).is_some(),
            "case {case:?}: expected {pointer:?} to be defined, got {document}"
        );
    }
    assert!(
        document
            .pointer("/properties/SnapStartResponse/properties/Status")
            .is_none(),
        "case {case:?}: the composite's members are ApplyOn and OptimizationStatus, got \
         {document}"
    );
}
