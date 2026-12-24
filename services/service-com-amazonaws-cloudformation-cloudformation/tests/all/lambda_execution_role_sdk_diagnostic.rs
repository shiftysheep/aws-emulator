// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::Lambda::Function` whose declared execution role AWS Lambda cannot be handed
//! reports on its own `*_FAILED` stack event, end to end over the awsQuery wire.
//!
//! RULE under test: **a CloudFormation resource provider reports a refusal of the owning
//! service as the EXCEPTION that service's own SDK raises — the service's sentence followed by
//! that SDK's diagnostic of the refused call (the SDK's name for the service, the HTTP status
//! of the refusal, the id of the call and the attempts the SDK made at it) — and the whole of
//! that exception is what the resource's `ResourceStatusReason` quotes, ahead of the
//! `RequestToken` and `HandlerErrorCode` suffix CloudFormation adds. It holds whichever call of
//! that service was refused, whichever of its statuses the refusal carries, and whether the
//! provider learnt the refusal by making the call or refused ahead of making it.**
//!
//! Why it matters: tooling that attributes a failed deployment reads the stack event's reason —
//! splitting on ` (Service: ` to recover the handler's own sentence, or reading the service and
//! the status to decide whether the failure was a client error from the owning service. A
//! reason whose quote closes straight after the sentence carries neither, so the failure is
//! attributable to no service at all and the reason cannot be parsed by a client that expects
//! the SDK's exception there.
//!
//! The rows differ along what the rule generalises over: WHAT makes the declared role one
//! Lambda cannot be handed (a trust policy admitting another service, one admitting Lambda for
//! another action, one that denies the assume outright, and one that grants nothing at all),
//! and — in the tests beside the table — whether the refusal arises on the CREATE or on an
//! UPDATE of a function that already exists, and whether the provider MADE the refused call (the
//! control, a Lambda refusal answered over the wire at a different status and in a different
//! class).
//!
//! AWS Lambda and IAM are mounted beside CloudFormation by this crate's own harness, on the one
//! engine every suite here shares, so the suite lives in this crate's target rather than in the
//! router's: that target links every service crate of the workspace and every router suite and
//! is at the limit the x86-64 release can link, and a suite this crate's own target can carry
//! adds nothing to it.
//!
//! Every expected value is computed here from what the row declares and from the owning
//! service's own refusal constant — never read back out of the answer being checked.

use serde_json::{json, Value};

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, call, create_stack, failed_resource_reason, member,
    quoted_and_class, settled_stack_status, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_status;

/// The SDK's own name for AWS Lambda, as the exception its SDK raises states it.
const LAMBDA_SERVICE: &str = "Lambda";

/// The HTTP status AWS Lambda refuses a `CreateFunction` naming a role it cannot assume with:
/// `InvalidParameterValueException`'s own `httpError`
/// (`smithy_query(query="operation",operation="CreateFunction")`).
const REFUSED_PARAMETER_STATUS: u16 = 400;

/// The status it answers for a function version it does not hold: `ResourceNotFoundException`'s
/// own `httpError` in the same model
/// (`smithy_query(query="operation",operation="CreateAlias")`).
const NOT_FOUND_STATUS: u16 = 404;

/// The `HandlerErrorCode` classes the refusals below fall in, both values of the
/// CloudFormation model's own `HandlerErrorCode` enum.
const INVALID_REQUEST: &str = "InvalidRequest";
const NOT_FOUND: &str = "NotFound";

/// The logical id every row's function is declared under.
const FUNCTION_ID: &str = "Fn";

/// The sentence AWS Lambda words for a role it cannot be handed, taken from that service's own
/// refusal rather than restated here, so this suite cannot drift from the service it is about.
fn not_assumable() -> String {
    service_com_amazonaws_lambda_awsgirapiservice::state::ROLE_NOT_ASSUMABLE_MESSAGE.to_string()
}

/// The service's own sentence inside a quoted exception: everything ahead of the diagnostic its
/// SDK appends.
fn sdk_sentence(case: &str, quoted: &str) -> String {
    quoted
        .rsplit_once(" (Service: ")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the SDK diagnostic inside the quoted exception, after \
                 the service's own sentence, got {quoted:?}"
            )
        })
        .0
        .to_string()
}

/// An `AWS::IAM::Role` declaration carrying `document` as its trust policy.
fn role(document: Value) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": { "AssumeRolePolicyDocument": document }
    })
}

/// A trust policy with ONE statement, as the three parts a row varies.
fn trust(effect: &str, principal: &str, action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "Service": principal },
            "Action": action
        }]
    })
}

/// The trust policy a function's execution role has to carry: Lambda allowed to assume it.
fn assumable_by_lambda() -> Value {
    trust(
        "Allow",
        service_com_amazonaws_lambda_awsgirapiservice::state::EXECUTION_ROLE_PRINCIPAL,
        "sts:AssumeRole",
    )
}

/// An `AWS::Lambda::Function` declaration whose `Role` is `role_reference`.
fn function(name: &str, role_reference: Value) -> Value {
    json!({
        "Type": "AWS::Lambda::Function",
        "Properties": {
            "FunctionName": name,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Role": role_reference,
            "Code": { "ZipFile": "def handler(event, context):\n    return 1\n" }
        }
    })
}

/// One row of the table: what makes the declared execution role one Lambda cannot be handed.
struct Row {
    case: &'static str,
    stack: &'static str,
    function: &'static str,
    /// The role the row declares beside the function, and the `Role` the function names.
    resources: fn() -> (Value, Value),
}

/// A role whose trust policy admits ANOTHER service, which is the recorded shape of the
/// failure: the declared role exists and names a principal other than Lambda's.
fn another_service() -> (Value, Value) {
    (
        role(trust("Allow", "ec2.amazonaws.com", "sts:AssumeRole")),
        json!({ "Fn::GetAtt": ["ExecRole", "Arn"] }),
    )
}

/// A role whose trust policy names Lambda for an action that is not the assume.
fn another_action() -> (Value, Value) {
    (
        role(trust(
            "Allow",
            service_com_amazonaws_lambda_awsgirapiservice::state::EXECUTION_ROLE_PRINCIPAL,
            "sts:TagSession",
        )),
        json!({ "Fn::GetAtt": ["ExecRole", "Arn"] }),
    )
}

/// A role whose trust policy DENIES Lambda the assume it names.
fn denied_assume() -> (Value, Value) {
    (
        role(trust(
            "Deny",
            service_com_amazonaws_lambda_awsgirapiservice::state::EXECUTION_ROLE_PRINCIPAL,
            "sts:AssumeRole",
        )),
        json!({ "Fn::GetAtt": ["ExecRole", "Arn"] }),
    )
}

/// A role whose trust document grants nothing at all: it is held, and it admits no principal.
fn grants_nothing() -> (Value, Value) {
    (
        role(json!({ "Version": "2012-10-17", "Statement": [] })),
        json!({ "Fn::GetAtt": ["ExecRole", "Arn"] }),
    )
}

const ROWS: &[Row] = &[
    Row {
        case: "a role whose trust policy admits another service",
        stack: "lambda-role-diag-other-service",
        function: "role-diag-other-service",
        resources: another_service,
    },
    Row {
        case: "a role whose trust policy names Lambda for another action",
        stack: "lambda-role-diag-other-action",
        function: "role-diag-other-action",
        resources: another_action,
    },
    Row {
        case: "a role whose trust policy denies Lambda the assume",
        stack: "lambda-role-diag-denied",
        function: "role-diag-denied",
        resources: denied_assume,
    },
    Row {
        case: "a role whose trust document grants nothing at all",
        stack: "lambda-role-diag-grants-nothing",
        function: "role-diag-grants-nothing",
        resources: grants_nothing,
    },
];

/// Submit `template` as `stack`, asserting the submission itself was accepted. The IAM resource
/// every template here declares is acknowledged.
async fn submitted(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) {
    let (status, body) = create_stack(router, stack, template, &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
}

/// Every row: the function fails, and its reason quotes AWS Lambda's own sentence followed by
/// that SDK's diagnostic of the refused call, with CloudFormation's own token and class after
/// the closing quote.
#[tokio::test]
async fn a_function_whose_role_lambda_cannot_be_handed_reports_the_lambda_sdk_exception() {
    let router = crate::harness::router();

    for row in ROWS {
        let case = row.case;
        let (declared_role, role_reference) = (row.resources)();
        let template = json!({
            "Resources": {
                "ExecRole": declared_role,
                FUNCTION_ID: function(row.function, role_reference),
            }
        })
        .to_string();

        submitted(&router, case, row.stack, &template).await;
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert!(
            settled.contains("ROLLBACK") || settled.ends_with("_FAILED"),
            "case {case:?}: expected the deployment to fail on the function's role, got \
             {settled:?}"
        );

        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            FUNCTION_ID,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_sdk_diagnostic_with_attempts(case, &quoted, LAMBDA_SERVICE, REFUSED_PARAMETER_STATUS);
        let sentence = sdk_sentence(case, &quoted);
        assert_eq!(
            sentence,
            not_assumable(),
            "case {case:?}: expected the sentence AWS Lambda words for a role it cannot be \
             handed, got {sentence:?} in {reason:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the class a refusal of the request falls in, got {class:?} \
             in {reason:?}"
        );
        // The regression this suite exists for: a quote that closes straight after the
        // sentence carries no service attribution and no status at all.
        assert!(
            !reason.contains(&format!("{}\" (RequestToken: ", not_assumable())),
            "case {case:?}: expected the SDK diagnostic inside the quoted exception, got \
             {reason:?}"
        );
    }
}

/// The same rule on an UPDATE: a stack whose function is re-pointed at a role Lambda cannot be
/// handed fails that resource with the same exception, so the reason does not depend on which
/// call of the provider made it.
#[tokio::test]
async fn an_update_that_repoints_the_role_reports_the_same_lambda_sdk_exception() {
    let case = "an update re-pointing the role at one that admits another service";
    let stack = "lambda-role-diag-update";
    let router = crate::harness::router();

    let resources = |role_reference: Value| {
        json!({
            "Good": role(assumable_by_lambda()),
            "Bad": role(trust("Allow", "ec2.amazonaws.com", "sts:AssumeRole")),
            FUNCTION_ID: function("role-diag-update", role_reference),
        })
    };
    let deployed =
        json!({ "Resources": resources(json!({ "Fn::GetAtt": ["Good", "Arn"] })) }).to_string();
    submitted(&router, case, stack, &deployed).await;
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled, "CREATE_COMPLETE",
        "case {case:?}: expected the function to be created with a role Lambda can assume, got \
         {settled:?}"
    );

    let updated =
        json!({ "Resources": resources(json!({ "Fn::GetAtt": ["Bad", "Arn"] })) }).to_string();
    let (status, body) = call(
        &router,
        "UpdateStack",
        &acknowledging_iam(&[
            member("StackName", stack),
            member("TemplateBody", &updated),
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
    );

    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert!(
        settled.contains("ROLLBACK") || settled.ends_with("_FAILED"),
        "case {case:?}: expected the update to fail on the function's new role, got {settled:?}"
    );
    let reason = failed_resource_reason(
        case,
        &router,
        REGION,
        stack,
        FUNCTION_ID,
        resource_status::UPDATE_FAILED,
    )
    .await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert_sdk_diagnostic_with_attempts(case, &quoted, LAMBDA_SERVICE, REFUSED_PARAMETER_STATUS);
    let sentence = sdk_sentence(case, &quoted);
    assert_eq!(
        sentence,
        not_assumable(),
        "case {case:?}: expected the sentence AWS Lambda words for a role it cannot be handed, \
         got {sentence:?} in {reason:?}"
    );
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the class a refusal of the request falls in, got {class:?} in \
         {reason:?}"
    );
}

/// The CONTROL: a refusal the provider learnt by MAKING the call — an alias naming a version
/// the function does not have, which AWS Lambda answers at another status and in another class
/// — reports the exception in exactly the same shape, so the form is the SDK's and not one
/// written for the role check.
#[tokio::test]
async fn a_refusal_lambda_answered_over_the_wire_carries_the_same_diagnostic() {
    let case = "an alias naming a version the function does not have";
    let stack = "lambda-role-diag-control";
    let router = crate::harness::router();

    // A version number no function of this stack ever published.
    const MISSING_VERSION: &str = "593";
    let template = json!({
        "Resources": {
            "ExecRole": role(assumable_by_lambda()),
            FUNCTION_ID: function(
                "role-diag-control",
                json!({ "Fn::GetAtt": ["ExecRole", "Arn"] }),
            ),
            "FnAlias": {
                "Type": "AWS::Lambda::Alias",
                "Properties": {
                    "FunctionName": { "Ref": FUNCTION_ID },
                    "Name": "live",
                    "FunctionVersion": MISSING_VERSION
                }
            }
        }
    })
    .to_string();

    submitted(&router, case, stack, &template).await;
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert!(
        settled.contains("ROLLBACK") || settled.ends_with("_FAILED"),
        "case {case:?}: expected the deployment to fail on the alias, got {settled:?}"
    );

    let reason = failed_resource_reason(
        case,
        &router,
        REGION,
        stack,
        "FnAlias",
        resource_status::CREATE_FAILED,
    )
    .await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert_sdk_diagnostic_with_attempts(case, &quoted, LAMBDA_SERVICE, NOT_FOUND_STATUS);
    let sentence = sdk_sentence(case, &quoted);
    assert!(
        sentence.contains(MISSING_VERSION),
        "case {case:?}: expected the service's own sentence to name the version it does not \
         hold, got {sentence:?} in {reason:?}"
    );
    assert_eq!(
        class, NOT_FOUND,
        "case {case:?}: expected the class a refusal about an absent resource falls in, got \
         {class:?} in {reason:?}"
    );
}
