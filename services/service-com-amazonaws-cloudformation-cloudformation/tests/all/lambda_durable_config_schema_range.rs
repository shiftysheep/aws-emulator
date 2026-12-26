// SPDX-License-Identifier: CC0-1.0

//! The durable-execution configuration an `AWS::Lambda::Function` declares, end to end over the
//! awsQuery wire: the closed RANGES its type's schema states for the numbers nested inside that
//! property, and the fact that AWS Lambda cannot take the configuration back off a function.
//!
//! RULE (the first test): a number a declaration states for a property whose resource type's
//! schema bounds it — a member nested inside a structured property included — is held to that
//! bound BEFORE anything is provisioned. A number outside it fails the pre-deployment
//! validation, which records ONE `VALIDATION_ERROR` operation event per bound broken, each
//! carrying `PROPERTY_VALIDATION`, the schema validator's own sentence (the member as a JSON
//! pointer into the resource's property document, the number the declaration carried and the
//! bound it broke) and the path of that member in the submitted template, while the stack's own
//! failure event carries only the stage's summary over those errors; nothing of the stack is
//! provisioned. A number the range admits — each published bound included — is deployed and
//! reads back in AWS Lambda itself.
//!
//! RULE (the second test): a property the owning service publishes no call to CLEAR cannot be
//! dropped from a resource in place, so a declaration that drops it asks for a resource the one
//! in force cannot become and CloudFormation REPLACES the resource, while a declaration that
//! states other values for the same property is applied to the resource the stack already has.
//!
//! Why it matters: a client reading a deployment's events to learn why it failed has to be able
//! to tell a template CloudFormation refused at the property — which names WHICH property of
//! WHICH resource and what the schema admits there — from a resource that tried and was refused
//! where it was created; and a deployment that drops a configuration the service cannot unset
//! must not report success for a resource that still carries it.
//!
//! The rows of the first table differ along what the rule generalises over: WHICH member of the
//! structure is bounded (both of them, including the one the report leading here did not cite),
//! which END of the range is broken (floor, ceiling) and by how much (one past it, far past it),
//! the FORM the number takes (a number, the TEXT of one, which is how a value that travelled
//! through a template parameter arrives), how many bounds one declaration breaks (one, both),
//! what the request asks for a failed create (a rollback, `DO_NOTHING`), the numbers the ranges
//! admit (each published bound, and values well inside), and a value that is NO number at all —
//! which this stage decides nothing about.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::ranged_properties::{
    LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS, LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS,
    LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS, LAMBDA_FUNCTION_MIN_RETENTION_PERIOD_IN_DAYS,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack_status, xml_blocks,
    xml_text, xml_texts, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The logical ids every template below declares its function and its execution role under.
const FUNCTION_ID: &str = "DurableFunction";
const ROLE_ID: &str = "FunctionRole";

/// The resource type under test, as a template declares it.
const LAMBDA_FUNCTION: &str = "AWS::Lambda::Function";

/// The structured property the bounded members sit inside, and the two members themselves.
const DURABLE_CONFIG: &str = "DurableConfig";
const EXECUTION_TIMEOUT: &str = "ExecutionTimeout";
const RETENTION_PERIOD: &str = "RetentionPeriodInDays";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The inline source every function here is declared with: a handler that returns, since what is
/// under test is the configuration the function was created with.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// What a stack reports for a failure of a pre-deployment validation: the count of errors the
/// stage found and where their detail is read. The sentence AWS words it in; the crate's own
/// spelling of it is `state::early_validation::validation_failure_summary`.
fn summary(errors: usize) -> String {
    format!(
        "Validation failed with {errors} error(s). Call DescribeEvents to retrieve the full \
         list of issues with resource and property details, resolve each error, then retry \
         the operation."
    )
}

/// How the schema validator words a number ABOVE the `maximum` the member's schema states: the
/// member as a pointer into the resource's property document, the number the declaration carried
/// and the ceiling it is held to — the bound read off the catalogue the stage judges against
/// rather than restated here.
fn above_the_ceiling(member: &str, value: &str, maximum: i64) -> String {
    format!("#/{DURABLE_CONFIG}/{member}: {value} is not less or equal to {maximum}")
}

/// The same sentence for the other end of the range.
fn below_the_floor(member: &str, value: &str, minimum: i64) -> String {
    format!("#/{DURABLE_CONFIG}/{member}: {value} is not greater or equal to {minimum}")
}

/// What the row expects of the deployment.
enum Expected {
    /// The pre-deployment validation refuses the declaration with these sentences, one per bound
    /// broken, each reported at the named member.
    Refused(Vec<(&'static str, String)>),
    /// The ranges admit the numbers, so the function is created carrying them.
    Deployed,
    /// This stage decides nothing about the value: no validation result is recorded and the
    /// stack's failure carries no verdict of this stage.
    LeftToLambda,
}

/// One row: the `DurableConfig` the template states, what the create asks for a failure, and what
/// must come of it.
struct Row {
    case: &'static str,
    stack: String,
    /// The `OnFailure` the create states, for the row that pins the recorded request shape.
    on_failure: Option<&'static str>,
    declared: Value,
    expected: Expected,
}

/// Every row, in the order the test drives them.
fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut row = |case: &'static str,
                   on_failure: Option<&'static str>,
                   declared: Value,
                   expected: Expected| {
        let stack = format!("lambda-durable-range-{:02}", rows.len() + 1);
        rows.push(Row {
            case,
            stack,
            on_failure,
            declared,
            expected,
        });
    };

    row(
        // The recorded case's own class: one second past the span a durable execution may run
        // for, with the create asking for the failed stack to be LEFT rather than rolled back.
        "an execution timeout one second past the ceiling the schema states",
        Some("DO_NOTHING"),
        json!({
            EXECUTION_TIMEOUT: LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS + 1,
            RETENTION_PERIOD: 1,
        }),
        Expected::Refused(vec![(
            EXECUTION_TIMEOUT,
            above_the_ceiling(
                EXECUTION_TIMEOUT,
                &(LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS + 1).to_string(),
                LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS,
            ),
        )]),
    );
    row(
        "an execution timeout far past that ceiling, as the TEXT a template parameter delivers",
        None,
        json!({ EXECUTION_TIMEOUT: "99999999" }),
        Expected::Refused(vec![(
            EXECUTION_TIMEOUT,
            above_the_ceiling(
                EXECUTION_TIMEOUT,
                "99999999",
                LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS,
            ),
        )]),
    );
    row(
        "an execution timeout one below the floor the schema states",
        None,
        json!({ EXECUTION_TIMEOUT: LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS - 1 }),
        Expected::Refused(vec![(
            EXECUTION_TIMEOUT,
            below_the_floor(
                EXECUTION_TIMEOUT,
                &(LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS - 1).to_string(),
                LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS,
            ),
        )]),
    );
    row(
        // The OTHER bounded member of the same structure, which the report that led here did not
        // cite: one day past the history a completed execution is kept for.
        "a retention period one day past the ceiling the schema states",
        None,
        json!({
            EXECUTION_TIMEOUT: 600,
            RETENTION_PERIOD: LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS + 1,
        }),
        Expected::Refused(vec![(
            RETENTION_PERIOD,
            above_the_ceiling(
                RETENTION_PERIOD,
                &(LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS + 1).to_string(),
                LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS,
            ),
        )]),
    );
    row(
        "a retention period below the floor the schema states",
        None,
        json!({ RETENTION_PERIOD: LAMBDA_FUNCTION_MIN_RETENTION_PERIOD_IN_DAYS - 1 }),
        Expected::Refused(vec![(
            RETENTION_PERIOD,
            below_the_floor(
                RETENTION_PERIOD,
                &(LAMBDA_FUNCTION_MIN_RETENTION_PERIOD_IN_DAYS - 1).to_string(),
                LAMBDA_FUNCTION_MIN_RETENTION_PERIOD_IN_DAYS,
            ),
        )]),
    );
    row(
        // Each bound is a condition of the schema in its own right, so a declaration breaking two
        // of them is refused with the two errors they are, in the order the catalogue states them.
        "a configuration breaking both bounds of the structure",
        None,
        json!({
            EXECUTION_TIMEOUT: 0,
            RETENTION_PERIOD: LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS + 10,
        }),
        Expected::Refused(vec![
            (
                EXECUTION_TIMEOUT,
                below_the_floor(
                    EXECUTION_TIMEOUT,
                    "0",
                    LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS,
                ),
            ),
            (
                RETENTION_PERIOD,
                above_the_ceiling(
                    RETENTION_PERIOD,
                    &(LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS + 10).to_string(),
                    LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS,
                ),
            ),
        ]),
    );
    row(
        "a configuration at the published FLOOR of both members",
        None,
        json!({
            EXECUTION_TIMEOUT: LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS,
            RETENTION_PERIOD: LAMBDA_FUNCTION_MIN_RETENTION_PERIOD_IN_DAYS,
        }),
        Expected::Deployed,
    );
    row(
        "a configuration at the published CEILING of both members",
        None,
        json!({
            EXECUTION_TIMEOUT: LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS,
            RETENTION_PERIOD: LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS,
        }),
        Expected::Deployed,
    );
    row(
        "a configuration well inside both ranges",
        None,
        json!({ EXECUTION_TIMEOUT: 3_600, RETENTION_PERIOD: 7 }),
        Expected::Deployed,
    );
    row(
        // Nothing this stage can hold to a bound either way, so it judges nothing of it and the
        // declaration is left to the service that owns the function.
        "an execution timeout that is no number at all",
        None,
        json!({ EXECUTION_TIMEOUT: "forever" }),
        Expected::LeftToLambda,
    );
    rows
}

/// The template one row deploys: an execution role AWS Lambda can assume, and a function
/// carrying the row's `DurableConfig`. The function states no name of its own, so the identity
/// it is read back by is the one CloudFormation generated for it.
fn template(durable: &Value) -> String {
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
                    "Code": { "ZipFile": HANDLER_SOURCE },
                    DURABLE_CONFIG: durable.clone(),
                },
            },
        },
    })
    .to_string()
}

/// Call one AWS Lambda operation over its restJson1 wire, signed for this suite's Region.
async fn lambda(router: &MultiServiceRouter, method: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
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

/// The `DurableConfig` AWS Lambda itself holds for one function, or `None` where that service
/// holds no such function at all.
async fn held_durable_config(router: &MultiServiceRouter, name: &str) -> Option<Value> {
    let (code, body) = lambda(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}/configuration"),
    )
    .await;
    if code != 200 {
        return None;
    }
    body.get(DURABLE_CONFIG)
        .filter(|held| !held.is_null())
        .cloned()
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

/// Every row: a number outside the range its type's schema states for a member nested inside a
/// structured property is refused before anything is provisioned, reported as one validation
/// result per bound broken beside the stage's own summary on the stack — while a configuration
/// both ranges admit reaches AWS Lambda and reads back there.
#[tokio::test]
async fn a_durable_config_number_outside_its_schemas_range_is_refused_before_provisioning() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let stack = row.stack.as_str();
        let extra = match row.on_failure {
            Some(on_failure) => acknowledging_iam(&[member("OnFailure", on_failure)]),
            None => acknowledging_iam(&[]),
        };

        let (code, created) = create_stack(&router, stack, &template(&row.declared), &extra).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the body declares a type AWS \
             publishes — got {code} {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        let expected_status = match (&row.expected, row.on_failure) {
            (Expected::Deployed, _) => status::CREATE_COMPLETE,
            // "DO_NOTHING" leaves the failed stack standing; every other failed create here
            // rolls back.
            (_, Some("DO_NOTHING")) => status::CREATE_FAILED,
            _ => status::ROLLBACK_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?}"
        );

        let reasons = stack_failure_reasons(&router, case, stack).await;
        let results = validation_results(&router, case, stack).await;

        match &row.expected {
            Expected::Refused(broken) => {
                // The SUMMARY, on the stack's own failure event: how many errors the stage
                // collected, and where their detail is read.
                assert_eq!(
                    reasons,
                    vec![summary(broken.len())],
                    "case {case:?}: expected the stack to report the {} error(s) the stage \
                     collected, got {reasons:?}",
                    broken.len()
                );
                // ...and the DETAIL, one validation result per bound broken, on the resource
                // nothing was done to.
                let expected: Vec<Vec<String>> = broken
                    .iter()
                    .map(|(member, reason)| {
                        vec![
                            FUNCTION_ID.to_string(),
                            LAMBDA_FUNCTION.to_string(),
                            VALIDATION_ERROR.to_string(),
                            PROPERTY_VALIDATION.to_string(),
                            "FAILED".to_string(),
                            "FAIL".to_string(),
                            reason.clone(),
                            format!(
                                "/Resources/{FUNCTION_ID}/Properties/{DURABLE_CONFIG}/{member}"
                            ),
                        ]
                    })
                    .collect();
                assert_eq!(
                    results, expected,
                    "case {case:?}: expected the validation results {expected:?}, got {results:?}"
                );
                // Nothing was provisioned: not the function, and not the role declared beside it.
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
                // The ROUND TRIP: the configuration the template declared is the one AWS Lambda
                // holds for the function the stack published.
                let name = physical_resource_id(&router, case, stack, FUNCTION_ID).await;
                let held = held_durable_config(&router, &name).await;
                for member in [EXECUTION_TIMEOUT, RETENTION_PERIOD] {
                    let declared = row.declared.get(member).and_then(Value::as_i64);
                    let reported = held
                        .as_ref()
                        .and_then(|held| held.get(member))
                        .and_then(Value::as_i64);
                    assert_eq!(
                        reported, declared,
                        "case {case:?}: expected AWS Lambda to hold {member} {declared:?} for \
                         {name}, got {reported:?} in {held:?}"
                    );
                }
            }
            Expected::LeftToLambda => {
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected the stage to judge nothing of a value that is no \
                     number, got {results:?}"
                );
                assert!(
                    !reasons
                        .iter()
                        .any(|reason| reason.contains("Validation failed with")),
                    "case {case:?}: expected no pre-deployment verdict on the stack, got \
                     {reasons:?}"
                );
            }
        }
    }
}

/// Update `stack` to the template `durable` configures the function with — or, for `None`, to the
/// one that declares no `DurableConfig` at all — and answer the status it settled on.
async fn update_to(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    durable: Option<Value>,
) -> String {
    let body = match durable {
        Some(durable) => template(&durable),
        None => template_without_durable_config(),
    };
    let (code, answered) = call(
        router,
        "UpdateStack",
        &acknowledging_iam(&[
            member("StackName", stack),
            member("TemplateBody", &body),
        ]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {answered}"
    );
    settled_stack_status(case, router, REGION, stack).await
}

/// The same template with the `DurableConfig` property DROPPED, which is what asks for a function
/// that is not configured for durable execution at all.
fn template_without_durable_config() -> String {
    let mut document: Value = serde_json::from_str(&template(&json!({}))).expect("a JSON template");
    document["Resources"][FUNCTION_ID]["Properties"]
        .as_object_mut()
        .expect("the function declares properties")
        .remove(DURABLE_CONFIG);
    document.to_string()
}

/// RULE: a configuration AWS Lambda publishes no call to CLEAR is not one a declaration can drop
/// in place — so an update that states other values for `DurableConfig` keeps the function the
/// stack has, and an update that DROPS it replaces the function.
#[tokio::test]
async fn dropping_a_durable_config_replaces_the_function_while_changing_it_does_not() {
    let case = "a durable function updated and then un-configured for durability";
    let stack = "lambda-durable-config-lifecycle";
    let router = router();

    let created = json!({ EXECUTION_TIMEOUT: 600, RETENTION_PERIOD: 7 });
    let (code, answered) = create_stack(&router, stack, &template(&created), &acknowledging_iam(&[]))
        .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {answered}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?}"
    );
    let first = physical_resource_id(&router, case, stack, FUNCTION_ID).await;

    // A CHANGED configuration: `UpdateFunctionConfiguration` carries it, so the function the
    // stack already has is what changes — the identity it is known by does not.
    let settled = update_to(
        &router,
        case,
        stack,
        Some(json!({ EXECUTION_TIMEOUT: 1_200, RETENTION_PERIOD: 7 })),
    )
    .await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the changed configuration to deploy, got {settled:?}"
    );
    let changed = physical_resource_id(&router, case, stack, FUNCTION_ID).await;
    assert_eq!(
        changed, first,
        "case {case:?}: expected the changed configuration to be applied to the function the \
         stack has, got {first:?} -> {changed:?}"
    );
    let held = held_durable_config(&router, &changed).await;
    assert_eq!(
        held.as_ref()
            .and_then(|held| held.get(EXECUTION_TIMEOUT))
            .and_then(Value::as_i64),
        Some(1_200),
        "case {case:?}: expected AWS Lambda to hold the changed {EXECUTION_TIMEOUT}, got {held:?}"
    );

    // ...and the configuration DROPPED: no call of that service takes it off the function, so
    // the one declared now is a function the one in force cannot become.
    let settled = update_to(&router, case, stack, None).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the update that drops the configuration to deploy, got \
         {settled:?}"
    );
    let replaced = physical_resource_id(&router, case, stack, FUNCTION_ID).await;
    assert_ne!(
        replaced, changed,
        "case {case:?}: expected dropping {DURABLE_CONFIG} to replace the function, got \
         {changed:?} kept"
    );
    let held = held_durable_config(&router, &replaced).await;
    assert_eq!(
        held, None,
        "case {case:?}: expected the function that replaced it to carry no {DURABLE_CONFIG}, got \
         {held:?}"
    );
}
