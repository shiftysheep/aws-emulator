// SPDX-License-Identifier: CC0-1.0

//! What a reader answers for a NAME-OR-ARN member carrying a value written in ARN form, over
//! the wire.
//!
//! RULE: a member whose own `@pattern` admits an ARN of ANY resource type while the member
//! itself addresses ONE resource kind (`ArnOrName` and `VersionedArnOrName`, whose ARN
//! alternative is `…:[a-z\-]*\/`) holds a value in ARN form to that KIND's own ARN shape BEFORE
//! anything is looked up: a value outside it is refused HTTP 400 `ValidationException` with the
//! service's single-validation-error sentence, quoting the value AS THE REQUEST SENT IT, naming
//! the kind's ARN member and stating the expression the model declares for that ARN shape. A
//! bare name, and an ARN of the kind the member addresses, reach the lookup instead and are
//! answered by what the account holds.
//!
//! The rows span what the rule generalises over: which kind the member addresses (an algorithm,
//! a model package group, a model package), which operation reads it (a describe and a delete),
//! which resource type the submitted ARN names instead, and the form of the value that is NOT in
//! ARN form (a bare name, and a model package's `<group>/<version>` pair).
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`], so what these tests exercise is what a real SDK
//! client gets.

use serde_json::json;

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// The Region every request below is signed for, and so the Region of every ARN it carries.
const REGION: &str = "us-east-1";

/// The expressions the model declares for the three ARN shapes a name-or-ARN member of this
/// service resolves against, written out here rather than read from the implementation so the
/// sentence is pinned to the MODEL.
///
/// Source, character for character:
/// `smithy_query(query="shape",shape="AlgorithmArn,ModelPackageGroupArn,ModelPackageArn")`.
const ALGORITHM_ARN_PATTERN: &str =
    r"^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:algorithm/[\S]{1,2048}$";
/// See [`ALGORITHM_ARN_PATTERN`].
const MODEL_PACKAGE_GROUP_ARN_PATTERN: &str =
    r"^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package-group/[\S]{1,2048}$";
/// See [`ALGORITHM_ARN_PATTERN`].
const MODEL_PACKAGE_ARN_PATTERN: &str =
    r"^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package/[\S]{1,2048}$";

/// An ARN of `kind` naming `name` in the Region every row signs for.
fn arn(kind: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:{kind}/{name}")
}

/// The sentence a value in ARN form outside its kind's grammar is refused with.
fn clause(value: &str, member: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {pattern}"
    )
}

/// RULE: a value in ARN form that is no ARN of the kind the member addresses is refused by the
/// ARN rule, before any lookup, whichever operation reads the member and whichever kind it
/// addresses.
#[tokio::test]
async fn an_arn_form_value_of_another_kind_is_refused_by_the_arn_rule() {
    let emulator = Emulator::new();
    // (case, operation, member, the value sent, the ARN member it is read as, the expression)
    let rows: Vec<(&str, &str, &str, String, &str, &str)> = vec![
        (
            "a model-package ARN at an algorithm member",
            "DescribeAlgorithm",
            "AlgorithmName",
            arn("model-package", "scorer"),
            "algorithmArn",
            ALGORITHM_ARN_PATTERN,
        ),
        (
            "an ARN of no SageMaker resource kind at an algorithm member",
            "DescribeAlgorithm",
            "AlgorithmName",
            arn("endpoint", "scorer"),
            "algorithmArn",
            ALGORITHM_ARN_PATTERN,
        ),
        (
            "an algorithm ARN at a model-package-group member",
            "DescribeModelPackageGroup",
            "ModelPackageGroupName",
            arn("algorithm", "catalog"),
            "modelPackageGroupArn",
            MODEL_PACKAGE_GROUP_ARN_PATTERN,
        ),
        (
            "an algorithm ARN at a model-package-group member of a delete",
            "DeleteModelPackageGroup",
            "ModelPackageGroupName",
            arn("algorithm", "catalog"),
            "modelPackageGroupArn",
            MODEL_PACKAGE_GROUP_ARN_PATTERN,
        ),
        (
            "a model-package-group ARN at a model-package member",
            "DescribeModelPackage",
            "ModelPackageName",
            arn("model-package-group", "catalog"),
            "modelPackageArn",
            MODEL_PACKAGE_ARN_PATTERN,
        ),
        (
            "a model-package-group ARN at a model-package member of a delete",
            "DeleteModelPackage",
            "ModelPackageName",
            arn("model-package-group", "catalog"),
            "modelPackageArn",
            MODEL_PACKAGE_ARN_PATTERN,
        ),
    ];

    for (case, operation, member, value, arn_member, pattern) in rows {
        let (status, body) = emulator
            .call_in(REGION, operation, &json!({ member: value }))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            clause(&value, arn_member, pattern),
            "case {case:?}: the refusal must quote the value as sent, at the kind's ARN member, \
             with the expression the model declares"
        );
    }
}

/// RULE (the other arm): a value the member admits that is NOT in ARN form, and an ARN of the
/// kind the member addresses, reach the LOOKUP instead — so a well-formed reference is answered
/// by what the account holds rather than by the ARN rule.
#[tokio::test]
async fn a_bare_name_and_an_arn_of_the_right_kind_reach_the_lookup() {
    let emulator = Emulator::new();
    // (case, operation, member, the value sent)
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a bare algorithm name",
            "DescribeAlgorithm",
            "AlgorithmName",
            "scorer".to_string(),
        ),
        (
            "an algorithm ARN",
            "DescribeAlgorithm",
            "AlgorithmName",
            arn("algorithm", "scorer"),
        ),
        (
            "a bare model package group name",
            "DescribeModelPackageGroup",
            "ModelPackageGroupName",
            "catalog".to_string(),
        ),
        (
            "a model-package-group ARN",
            "DescribeModelPackageGroup",
            "ModelPackageGroupName",
            arn("model-package-group", "catalog"),
        ),
        (
            "a versioned model package name",
            "DescribeModelPackage",
            "ModelPackageName",
            "catalog/3".to_string(),
        ),
        (
            "a model-package ARN",
            "DescribeModelPackage",
            "ModelPackageName",
            arn("model-package", "catalog"),
        ),
    ];

    for (case, operation, member, value) in rows {
        let (status, body) = emulator
            .call_in(REGION, operation, &json!({ member: value }))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the lookup's own 400 ValidationException, got {status} with \
             {body}"
        );
        // The lookup's refusal states that the resource does not exist; the ARN rule's states a
        // constraint. A value that reaches the lookup must never carry the latter.
        assert!(
            !message(&body).starts_with("1 validation error detected: Value "),
            "case {case:?}: a value the member admits must reach the lookup, not the ARN rule, \
             got {:?}",
            message(&body)
        );
        assert!(
            message(&body).contains("does not exist"),
            "case {case:?}: the lookup must report the resource as absent, got {:?}",
            message(&body)
        );
    }
}
