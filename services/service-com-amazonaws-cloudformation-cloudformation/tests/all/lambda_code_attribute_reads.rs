// SPDX-License-Identifier: CC0-1.0

//! An `Fn::GetAtt` reading the deployment package of an `AWS::Lambda::Function`, end to end over
//! the awsQuery wire with AWS Lambda mounted beside CloudFormation on one engine.
//!
//! RULE: `Fn::GetAtt` "returns the value of an attribute from a resource in the template", and
//! the attributes a resource answers are the READ-ONLY properties of its type's schema. A
//! property that schema lists under `writeOnlyProperties` — an input a create or an update
//! carries and no read of the resource answers — is therefore no attribute of the type, and
//! neither is any member inside it, which `Fn::GetAtt` would name by the dotted path to it. So a
//! deployment reading one cannot be carried through: CloudFormation fails the read with
//! `Requested attribute <name> must be a readonly property in schema for <type>` and rolls the
//! stack back, publishing no output at all.
//!
//! Why it matters: a template whose Outputs export the code location of a function would
//! otherwise be promoted as a stack that "succeeded" while exporting nothing, and a client
//! debugging it has nothing naming the property that can never be read.
//!
//! The rows span what the rule generalises over: the write-only property itself, two members
//! inside it (the object location and the inline source a declaration may state), the SPELLING of
//! the read (`Fn::GetAtt` in both its forms and the `${Logical.Attribute}` of an `Fn::Sub`, "which
//! is an `Fn::GetAtt` by another spelling"), and — as the controls — the attribute the type DOES
//! publish, read back from AWS Lambda itself, and a name the schema does not carry at all, which
//! is reported in the other sentence.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    create_stack, physical_resource_id, router, settled_stack, stack_event_reasons, xml_text,
    REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};

/// The logical ids every template below declares its function and its execution role under.
const FUNCTION_ID: &str = "Handler";
const ROLE_ID: &str = "HandlerRole";

/// The type whose deployment package the rows are about.
const LAMBDA_FUNCTION: &str = "AWS::Lambda::Function";

/// The inline source every function here is declared with.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// How CloudFormation reports a read of a property the schema HAS but does not mark read-only,
/// and how it reports one of a name the schema does not carry at all. Written out here rather
/// than read off the emulator's own formatters, so the assertions pin both wordings.
fn not_readable_attribute(attribute: &str) -> String {
    format!(
        "Requested attribute {attribute} must be a readonly property in schema for \
         {LAMBDA_FUNCTION}"
    )
}
fn unsupported_attribute(attribute: &str) -> String {
    format!("Requested attribute {attribute} does not exist in schema for {LAMBDA_FUNCTION}")
}

/// What one row expects of the deployment.
enum Expect {
    /// The read names a property the schema has and does not mark read-only, so the deployment
    /// fails with that sentence about this attribute.
    NotReadable(&'static str),
    /// The read names no property of the schema at all, so the deployment fails with the other
    /// sentence about it.
    NotInTheSchema(&'static str),
    /// The read resolves, and the output carries the value AWS Lambda reports under this member
    /// of `GetFunctionConfiguration`.
    Resolves(&'static str),
}

/// One row: how the function's code is declared, the output's own value, and what the deployment
/// owes it.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `Code` document the function declares.
    code: fn() -> Value,
    /// The value the single output declares.
    output: fn() -> Value,
    expect: Expect,
}

/// The form of deployment package every row declares: the source text a template states inline,
/// so what each row is about is the SCHEMA's classification of the property rather than which
/// form the declaration happens to have stated.
fn inline_code() -> Value {
    json!({ "ZipFile": HANDLER_SOURCE })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect: the package itself, read in the two-argument
            // form.
            case: "the deployment package itself, read in the two-argument form",
            stack: "lambda-getatt-code",
            code: inline_code,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [FUNCTION_ID, "Code"]}}}),
            expect: Expect::NotReadable("Code"),
        },
        Row {
            case: "the same package read in the dotted form",
            stack: "lambda-getatt-code-dotted",
            code: inline_code,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": format!("{FUNCTION_ID}.Code")}}}),
            expect: Expect::NotReadable("Code"),
        },
        Row {
            case: "the bucket a package may be fetched from, a member inside it that this \
                   declaration does not state",
            stack: "lambda-getatt-code-bucket",
            code: inline_code,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [FUNCTION_ID, "Code.S3Bucket"]}}}),
            expect: Expect::NotReadable("Code.S3Bucket"),
        },
        Row {
            case: "the inline source a declaration states, read through an Fn::Sub",
            stack: "lambda-getatt-code-zipfile",
            code: inline_code,
            output: || {
                json!({"Read": {"Value": {
                    "Fn::Sub": format!("package ${{{FUNCTION_ID}.Code.ZipFile}}"),
                }}})
            },
            expect: Expect::NotReadable("Code.ZipFile"),
        },
        Row {
            case: "a name the schema does not carry at all",
            stack: "lambda-getatt-unknown-name",
            code: inline_code,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [FUNCTION_ID, "NoSuchAttr"]}}}),
            expect: Expect::NotInTheSchema("NoSuchAttr"),
        },
        Row {
            case: "the ARN AWS Lambda minted, which the type publishes",
            stack: "lambda-getatt-arn",
            code: inline_code,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [FUNCTION_ID, "Arn"]}}}),
            expect: Expect::Resolves("FunctionArn"),
        },
    ]
}

/// The template one row deploys: an execution role AWS Lambda can assume, a function carrying the
/// row's code, and the row's single output.
fn template(row: &Row) -> String {
    json!({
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
                "Type": LAMBDA_FUNCTION,
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "Code": (row.code)(),
                },
            },
        },
        "Outputs": (row.output)(),
    })
    .to_string()
}

/// What `GetFunctionConfiguration` answers for the function `name` names, or `None` where AWS
/// Lambda holds no such function.
async fn held_configuration(router: &MultiServiceRouter, name: &str) -> Option<Value> {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!(
            "https://lambda.{REGION}.amazonaws.com/2015-03-31/functions/{name}/configuration"
        ))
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
    (status == 200).then_some(answered)
}

#[tokio::test]
async fn a_read_of_a_functions_deployment_package_can_never_resolve() {
    for row in rows() {
        let case = row.case;
        // One router per row, so what a row leaves in AWS Lambda cannot reach the next.
        let router = router();
        let (code, created) = create_stack(
            &router,
            row.stack,
            &template(&row),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the template is one CloudFormation \
             deploys — got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let reason = xml_text(&described, "StackStatusReason").unwrap_or_default();
        match row.expect {
            Expect::NotReadable(attribute) | Expect::NotInTheSchema(attribute) => {
                assert_eq!(
                    settled,
                    status::ROLLBACK_COMPLETE,
                    "case {case:?}: expected the stack to roll back on the unresolvable read, \
                     got {settled:?} ({reason:?})"
                );
                let expected = match row.expect {
                    Expect::NotReadable(_) => not_readable_attribute(attribute),
                    _ => unsupported_attribute(attribute),
                };
                let reported = stack_event_reasons(&router, REGION, row.stack).await;
                assert!(
                    reported.iter().any(|carried| carried.contains(&expected)),
                    "case {case:?}: expected an event carrying {expected:?}, got {reported:?}"
                );
                // The deployment published no output at all: the read it could not resolve is
                // the one the stack would have reported.
                assert_eq!(
                    output_value(&described, "Read"),
                    None,
                    "case {case:?}: expected no published output, got {described}"
                );
            }
            Expect::Resolves(member) => {
                assert_eq!(
                    settled,
                    status::CREATE_COMPLETE,
                    "case {case:?}: expected the stack to complete, got {settled:?} ({reason:?})"
                );
                let published = output_value(&described, "Read").unwrap_or_default();
                assert!(
                    !published.is_empty(),
                    "case {case:?}: expected the read to publish a value, got {described}"
                );
                // The published value is the one the OWNING service reports for the function the
                // stack created, read back through that service's own API.
                let name = physical_resource_id(&router, case, row.stack, FUNCTION_ID).await;
                let held = held_configuration(&router, &name)
                    .await
                    .unwrap_or_else(|| panic!("case {case:?}: expected AWS Lambda to hold {name}"));
                assert_eq!(
                    held.get(member).and_then(Value::as_str),
                    Some(published.as_str()),
                    "case {case:?}: expected the published {member:?} to be the one AWS Lambda \
                     reports, got {held}"
                );
            }
        }
    }
}
