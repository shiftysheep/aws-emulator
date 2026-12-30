// SPDX-License-Identifier: CC0-1.0

//! The two `AWS::Lambda::*` properties whose resource type's schema states what a declaration
//! may put there — the retry count of an `AWS::Lambda::EventInvokeConfig` and the
//! recursive-loop detection of an `AWS::Lambda::Function` — end to end over the awsQuery wire,
//! with AWS Lambda mounted beside CloudFormation on one engine.
//!
//! RULE: a value a declaration states for a property whose resource type's schema constrains it
//! is held to that constraint BEFORE anything is provisioned — a number to the closed range the
//! schema bounds it in, and a string to the value set the schema states as an `enum`. A value
//! outside it fails the pre-deployment validation, which records one `VALIDATION_ERROR`
//! operation event per condition broken (the schema validator's own sentence and the path of the
//! property in the submitted template) while the stack's own failure event carries the stage's
//! summary over them, and the stack rolls back having provisioned nothing. A value the
//! constraint admits is deployed and reads back in AWS Lambda itself.
//!
//! Why it matters: a negative deployment that "succeeds" promotes a template AWS would have
//! refused, and nothing in the stack's events then names the property the author has to change.
//!
//! The rows differ along what the rule generalises over: WHICH kind of constraint is broken (a
//! numeric range, a value set), WHICH end of the range (floor, ceiling) and by how much (one
//! past it, far past it), the FORM the number takes (a number, and the TEXT of one, which is how
//! a value that travelled through a template parameter arrives), the CASING of a value outside a
//! case-sensitive set, and — as the controls — each published bound of the range, each value the
//! set states, and a declaration stating neither property at all.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::enum_properties::LAMBDA_RECURSIVE_LOOP_VALUES;
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::ranged_properties::{
    LAMBDA_MAX_MAXIMUM_RETRY_ATTEMPTS, LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack_status, xml_blocks,
    xml_text, xml_texts, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The logical ids every template below declares its resources under.
const ROLE_ID: &str = "HandlerRole";
const FUNCTION_ID: &str = "Handler";
const CONFIG_ID: &str = "Eic";

/// The two resource types the rows are about, as a template declares them.
const LAMBDA_FUNCTION: &str = "AWS::Lambda::Function";
const LAMBDA_EVENT_INVOKE_CONFIG: &str = "AWS::Lambda::EventInvokeConfig";

/// The two constrained properties.
const MAXIMUM_RETRY_ATTEMPTS: &str = "MaximumRetryAttempts";
const RECURSIVE_LOOP: &str = "RecursiveLoop";

/// The qualifier every declared configuration is held against: the function's unpublished
/// version, as AWS Lambda spells it.
const QUALIFIER: &str = "$LATEST";

/// The validation CloudFormation names for the check that holds a declaration's properties to its
/// type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The inline source every function here is declared with: a handler that returns, since what is
/// under test is what the declaration was held to.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// What a stack reports for a failure of a pre-deployment validation: the count of errors the
/// stage found and where their detail is read.
fn summary(errors: usize) -> String {
    format!(
        "Validation failed with {errors} error(s). Call DescribeEvents to retrieve the full \
         list of issues with resource and property details, resolve each error, then retry \
         the operation."
    )
}

/// How the schema validator words a number ABOVE the `maximum` its member's schema states, and
/// its counterpart for the other end of the range: the member as a pointer into the resource's
/// property document, the number the declaration carried and the bound it broke.
fn above_the_ceiling(value: &str) -> String {
    format!(
        "#/{MAXIMUM_RETRY_ATTEMPTS}: {value} is not less or equal to \
         {LAMBDA_MAX_MAXIMUM_RETRY_ATTEMPTS}"
    )
}
fn below_the_floor(value: &str) -> String {
    format!(
        "#/{MAXIMUM_RETRY_ATTEMPTS}: {value} is not greater or equal to \
         {LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS}"
    )
}

/// How it words a value outside the set a property's schema states as an `enum`: the value that
/// was judged and the values the property admits, as the schema publishes them.
fn outside_the_enum(value: &str) -> String {
    format!(
        "{value} is not a valid enum value. Supported values: [{}]",
        LAMBDA_RECURSIVE_LOOP_VALUES.join(", ")
    )
}

/// What one row expects of the deployment.
enum Expected {
    /// The pre-deployment validation refuses the declaration, reporting this sentence at the
    /// named resource's named property.
    Refused {
        logical_id: &'static str,
        resource_type: &'static str,
        property: &'static str,
        reason: String,
    },
    /// The constraints admit the declaration, so both resources are created carrying it.
    Deployed,
}

/// One row: the two constrained values the template states, and what must come of them.
struct Row {
    case: &'static str,
    stack: String,
    /// The `MaximumRetryAttempts` the configuration declares, or `None` for a declaration that
    /// states none.
    retries: Option<Value>,
    /// The `RecursiveLoop` the function declares, or `None` for a declaration that states none.
    recursive_loop: Option<Value>,
    expected: Expected,
}

/// Every row, in the order the test drives them.
fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut row = |case: &'static str,
                   retries: Option<Value>,
                   recursive_loop: Option<Value>,
                   expected: Expected| {
        let stack = format!("lambda-schema-validated-{:02}", rows.len() + 1);
        rows.push(Row {
            case,
            stack,
            retries,
            recursive_loop,
            expected,
        });
    };
    let refused_retries = |reason: String| Expected::Refused {
        logical_id: CONFIG_ID,
        resource_type: LAMBDA_EVENT_INVOKE_CONFIG,
        property: MAXIMUM_RETRY_ATTEMPTS,
        reason,
    };
    let refused_loop = |reason: String| Expected::Refused {
        logical_id: FUNCTION_ID,
        resource_type: LAMBDA_FUNCTION,
        property: RECURSIVE_LOOP,
        reason,
    };

    row(
        // The recorded case's own class: one retry past the ceiling the schema states.
        "a retry count one past the ceiling the schema states",
        Some(json!(LAMBDA_MAX_MAXIMUM_RETRY_ATTEMPTS + 1)),
        None,
        refused_retries(above_the_ceiling(
            &(LAMBDA_MAX_MAXIMUM_RETRY_ATTEMPTS + 1).to_string(),
        )),
    );
    row(
        "a retry count far past that ceiling, as the TEXT a template parameter delivers",
        Some(json!("99")),
        None,
        refused_retries(above_the_ceiling("99")),
    );
    row(
        "a retry count one below the floor the schema states",
        Some(json!(LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS - 1)),
        None,
        refused_retries(below_the_floor(
            &(LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS - 1).to_string(),
        )),
    );
    row(
        // The other constraint, on the other resource of the same template.
        "a recursive-loop setting the schema's value set does not state",
        None,
        Some(json!("Loop")),
        refused_loop(outside_the_enum("Loop")),
    );
    row(
        "a value of that set spelled in another casing, which names no value of it",
        None,
        Some(json!("allow")),
        refused_loop(outside_the_enum("allow")),
    );
    row(
        "the published FLOOR of the range and the first value of the set",
        Some(json!(LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS)),
        Some(json!(LAMBDA_RECURSIVE_LOOP_VALUES[0])),
        Expected::Deployed,
    );
    row(
        "the published CEILING of the range and the other value of the set",
        Some(json!(LAMBDA_MAX_MAXIMUM_RETRY_ATTEMPTS)),
        Some(json!(LAMBDA_RECURSIVE_LOOP_VALUES[1])),
        Expected::Deployed,
    );
    row(
        "neither property declared at all, which breaks no condition of either schema",
        None,
        None,
        Expected::Deployed,
    );
    rows
}

/// The template one row deploys: an execution role AWS Lambda can assume, a function carrying the
/// row's `RecursiveLoop`, and the asynchronous-invocation configuration of that function's
/// unpublished version carrying the row's `MaximumRetryAttempts`.
fn template(row: &Row) -> String {
    let mut function = json!({
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
        "Code": { "ZipFile": HANDLER_SOURCE },
    });
    if let Some(declared) = &row.recursive_loop {
        function[RECURSIVE_LOOP] = declared.clone();
    }
    let mut config = json!({ "FunctionName": { "Ref": FUNCTION_ID }, "Qualifier": QUALIFIER });
    if let Some(declared) = &row.retries {
        config[MAXIMUM_RETRY_ATTEMPTS] = declared.clone();
    }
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
            FUNCTION_ID: { "Type": LAMBDA_FUNCTION, "Properties": function },
            CONFIG_ID: { "Type": LAMBDA_EVENT_INVOKE_CONFIG, "Properties": config },
        },
    })
    .to_string()
}

/// Call one AWS Lambda operation over its restJson1 wire, signed for this suite's Region.
async fn lambda(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://lambda.{REGION}.amazonaws.com{uri}"))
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

/// The `ResourceStatusReason` of every stack-level failure event of `stack` — the surface a
/// client reads a refused deployment's own verdict off.
async fn stack_failure_reasons(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(stack)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .map(|event| xml_text(event, "ResourceStatusReason").unwrap_or_default())
        .collect()
}

/// The logical ids `ListStackResources` reports for `stack`, sorted.
async fn managed_resources(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "ListStackResources", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListStackResources must answer 200, got {code} {body}"
    );
    let mut managed = xml_texts(&body, "LogicalResourceId");
    managed.sort();
    managed
}

#[tokio::test]
async fn a_lambda_property_outside_its_schemas_constraint_is_refused_before_provisioning() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let stack = row.stack.as_str();

        let (code, created) =
            create_stack(&router, stack, &template(&row), &acknowledging_iam(&[])).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the body declares types AWS publishes \
             — got {code} {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        let expected_status = match row.expected {
            Expected::Deployed => status::CREATE_COMPLETE,
            Expected::Refused { .. } => status::ROLLBACK_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?}"
        );

        let reasons = stack_failure_reasons(&router, case, stack).await;
        let results = validation_results(&router, case, stack).await;

        match &row.expected {
            Expected::Refused {
                logical_id,
                resource_type,
                property,
                reason,
            } => {
                // The SUMMARY, on the stack's own failure event: how many errors the stage
                // collected, and where their detail is read.
                assert_eq!(
                    reasons,
                    vec![summary(1)],
                    "case {case:?}: expected the stack to report the one error the stage \
                     collected, got {reasons:?}"
                );
                // ...and the DETAIL, naming the resource and the property the author has to
                // change.
                let expected = vec![vec![
                    (*logical_id).to_string(),
                    (*resource_type).to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    "FAILED".to_string(),
                    "FAIL".to_string(),
                    reason.clone(),
                    format!("/Resources/{logical_id}/Properties/{property}"),
                ]];
                assert_eq!(
                    results, expected,
                    "case {case:?}: expected the validation results {expected:?}, got {results:?}"
                );
                // Nothing was provisioned: not the resource the value belongs to, and not the
                // ones declared beside it.
                let managed = managed_resources(&router, case, stack).await;
                assert!(
                    managed.is_empty(),
                    "case {case:?}: a declaration refused before provisioning must leave the \
                     stack managing nothing, got {managed:?}"
                );
            }
            Expected::Deployed => {
                assert!(
                    reasons.is_empty(),
                    "case {case:?}: expected no failure event on the stack, got {reasons:?}"
                );
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected no validation result, got {results:?}"
                );
                // The ROUND TRIP: both admitted values are the ones AWS Lambda itself holds for
                // the resources the stack published.
                let name = physical_resource_id(&router, case, stack, FUNCTION_ID).await;
                let (code, held) = lambda(
                    &router,
                    &format!(
                        "/2019-09-25/functions/{name}/event-invoke-config?Qualifier=%24LATEST"
                    ),
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected AWS Lambda to report the configuration the stack \
                     declared, got {code} {held}"
                );
                let declared = row.retries.as_ref().and_then(Value::as_i64);
                let reported = held.get(MAXIMUM_RETRY_ATTEMPTS).and_then(Value::as_i64);
                assert_eq!(
                    reported, declared,
                    "case {case:?}: expected AWS Lambda to hold {MAXIMUM_RETRY_ATTEMPTS} \
                     {declared:?}, got {reported:?} in {held}"
                );
                let (code, recursion) = lambda(
                    &router,
                    &format!("/2024-08-31/functions/{name}/recursion-config"),
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected AWS Lambda to report the recursion configuration, \
                     got {code} {recursion}"
                );
                if let Some(declared) = &row.recursive_loop {
                    assert_eq!(
                        recursion.get(RECURSIVE_LOOP),
                        Some(declared),
                        "case {case:?}: expected AWS Lambda to hold {RECURSIVE_LOOP} \
                         {declared:?}, got {recursion}"
                    );
                }
            }
        }
    }
}
