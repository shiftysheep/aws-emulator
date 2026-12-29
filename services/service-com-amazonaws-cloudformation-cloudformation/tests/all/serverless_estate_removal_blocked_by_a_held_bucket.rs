// SPDX-License-Identifier: CC0-1.0

//! The removal of a whole deployment-tool estate — a deployment bucket, an execution role, a
//! log group, a function and a data bucket in ONE stack — when a bucket of that estate still
//! holds an object, and the retry once it is emptied. End to end over five services' own
//! wires.
//!
//! RULE under test: **a `DeleteStack` asks the service that OWNS each of the stack's resources
//! to delete it and then SETTLES on a terminal status either way — `DELETE_FAILED` when a
//! service refused, with ONE `DELETE_FAILED` resource event per refused resource carrying that
//! service's own status, code and message in the resource-handler envelope, and
//! `DELETE_COMPLETE` when none did — and every resource no service refused is really gone from
//! the service that owned it, so each of those services answers its OWN absence refusal for it
//! and the identical `DeleteStack`, repeated once the refusal's cause is cleared, completes.**
//!
//! Sources: "deleting a stack deletes the resources in it" (`DeleteStack`); "All objects
//! (including all object versions and delete markers) in the bucket must be deleted before the
//! bucket itself can be deleted" (`DeleteBucket`, Amazon S3), which is the refusal driven here;
//! and "retaining resources is useful when you can't delete a resource, such as a non-empty S3
//! bucket" (`DeleteStack$RetainResources`), which documents the remediate-and-retry loop a
//! terminal `DELETE_FAILED` is what makes drivable.
//!
//! Why it matters: a deployment tool removes its stack and then reports to its user from what
//! the stack and the owning services answer. A delete that never reaches a terminal status is
//! read as a hang: the tool neither reports the blocker nor runs the documented recovery, and
//! the positive control — the retry after the bucket is emptied removes the whole estate — is
//! never observable. The per-service absence refusals are how such a tool checks the estate
//! really went away rather than only leaving CloudFormation's records behind.
//!
//! The rows differ along what the rule generalises over: WHICH of the estate's resources the
//! owning service refuses to delete, and HOW MANY of them — the data bucket alone, the
//! deployment bucket alone, and both at once, which is where "one event per refused resource"
//! has something to say. The control row is the same estate with nothing held back: no service
//! refuses, so the FIRST `DeleteStack` settles `DELETE_COMPLETE`.
//!
//! What this suite adds beside [`crate::blocked_bucket_delete_retried_after_remediation`] —
//! which pins the same rule for a stack of BUCKETS, with a sibling and a dependent beside the
//! refused one — is the half that suite does not reach: an estate spanning FIVE services, so
//! the removal is held to each owning service's OWN absence refusal for what it held (AWS
//! Lambda's, IAM's, Amazon CloudWatch Logs's and Amazon S3's, beside CloudFormation's own for
//! the stack); a row where TWO resources are refused at once, which is what makes "one event
//! per refused resource" a claim rather than a count of one; and Amazon S3 answering the same
//! `DeleteBucket` DIRECTLY, with the object that blocked it still reading back.
//!
//! Nothing here waits out a span: a stack's terminal status is due at an INSTANT this service
//! records, so every wait pulls the due instants into the past
//! (`crate::change_set_lifecycle::settle_the_store`) and then LOOKS AGAIN until the stack
//! reports a status no operation is in flight in, under a generous deadline. No case asserts
//! how long anything took.

use std::sync::Arc;
use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{
    quoted_and_class, refusal, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::hotswapped_function_code::lambda;
use crate::implicit_log_group_collision::refusal as json_refusal;
use crate::logs_group_children_resources::logs;
use crate::refused_resource_sdk_exception::assert_s3_diagnostic;
use crate::stack_declared_function_identity::trust_policy;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, describe_stack, iam, member, router_with_engine,
    xml_blocks, xml_text, ACCOUNT_ID, REGION,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids the estate is declared under — the names a Serverless-Framework-shaped
/// template uses for the bucket it deploys through, the execution role, the function's log
/// group, the function itself and a plain bucket of the service's own data.
const DEPLOYMENT_BUCKET: &str = "ServerlessDeploymentBucket";
const ROLE: &str = "IamRoleLambdaExecution";
const LOG_GROUP: &str = "HelloLogGroup";
const FUNCTION: &str = "HelloLambdaFunction";
const DATA_BUCKET: &str = "DataBucket";

/// The object one row writes into a bucket to block that bucket's deletion, and the marker it
/// carries — which must still read back after the refusal.
const BLOCKER_KEY: &str = "blocker.txt";
const BLOCKER_BODY: &str = "the object the removal cannot take away";

/// The runtime, handler and inline source the declared function carries.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";
const SOURCE: &str = "def handler(event, context):\n    return {'ok': True}\n";

/// Amazon S3's own refusal of a `DeleteBucket` for a bucket that still holds something: the
/// code, the HTTP status and the fixed sentence (`crate::state::refusals` in that service).
const BUCKET_NOT_EMPTY_CODE: &str = "BucketNotEmpty";
const BUCKET_NOT_EMPTY_STATUS: u16 = 409;
const BUCKET_NOT_EMPTY: &str = "The bucket you tried to delete is not empty";

/// The class a refusal the owning service answered because of the STATE of the resource it
/// manages is filed under — one of the model's `HandlerErrorCode` values.
const GENERAL_SERVICE_EXCEPTION: &str = "GeneralServiceException";

/// Amazon S3's own refusal for a bucket it holds no record of.
const NO_SUCH_BUCKET_CODE: &str = "NoSuchBucket";
const NO_SUCH_BUCKET: &str = "The specified bucket does not exist";

/// AWS Lambda's own refusal for a function it holds no record of: the modelled
/// `ResourceNotFoundException` and the fixed prefix of its message, whose one variable part is
/// the ARN the call named.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const FUNCTION_NOT_FOUND_PREFIX: &str = "Function not found: ";

/// IAM's own refusal for a role it holds no record of: the code, and the sentence whose one
/// variable part is the role's name.
const NO_SUCH_ENTITY: &str = "NoSuchEntity";

/// Amazon CloudWatch Logs's own refusal for a log group it holds no record of: the fixed
/// sentence that service words.
const LOG_GROUP_ABSENT: &str = "The specified log group does not exist.";

/// CloudFormation's own refusal for a stack it no longer reports in the live set.
const VALIDATION_ERROR: &str = "ValidationError";

/// One row: the estate, and which of its buckets still hold an object when the removal is asked
/// for.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The stack name, which every physical name below is derived from so the rows cannot
    /// collide.
    stack: &'static str,
    /// The logical ids of the buckets seeded with [`BLOCKER_KEY`] before `DeleteStack`, which
    /// are exactly the resources the owning service must then refuse.
    blocked: &'static [&'static str],
}

/// The rows: the data bucket alone, the deployment bucket alone, and both at once.
const ROWS: &[Row] = &[
    Row {
        case: "the stack's data bucket still holds an object",
        stack: "sls-estate-data-held",
        blocked: &[DATA_BUCKET],
    },
    Row {
        case: "the stack's deployment bucket still holds an object",
        stack: "sls-estate-deployment-held",
        blocked: &[DEPLOYMENT_BUCKET],
    },
    Row {
        case: "both of the stack's buckets still hold an object",
        stack: "sls-estate-both-held",
        blocked: &[DEPLOYMENT_BUCKET, DATA_BUCKET],
    },
];

/// The physical name the template declares for one of the estate's buckets.
fn bucket_name(stack: &str, logical_id: &str) -> String {
    match logical_id {
        DEPLOYMENT_BUCKET => format!("{stack}-deployment"),
        _ => format!("{stack}-data"),
    }
}

/// The physical name the template declares for the execution role.
fn role_name(stack: &str) -> String {
    format!("{stack}-lambda-role")
}

/// The physical name the template declares for the function, and the log group of it.
fn function_name(stack: &str) -> String {
    format!("{stack}-hello")
}

fn log_group_name(stack: &str) -> String {
    format!("/aws/lambda/{}", function_name(stack))
}

/// The unqualified ARN of the declared function, as every ARN this emulator emits spells one.
fn function_arn(stack: &str) -> String {
    format!(
        "arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:{}",
        function_name(stack)
    )
}

/// The template one row deploys: the five resources of the estate, the function declared after
/// the role it assumes and the group it logs to, exactly as a deployment tool orders them.
fn template(stack: &str) -> String {
    json!({
        "Resources": {
            DEPLOYMENT_BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": bucket_name(stack, DEPLOYMENT_BUCKET)},
            },
            ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": role_name(stack),
                    "AssumeRolePolicyDocument": trust_policy(),
                },
            },
            LOG_GROUP: {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": log_group_name(stack)},
            },
            FUNCTION: {
                "Type": "AWS::Lambda::Function",
                "DependsOn": [LOG_GROUP, ROLE],
                "Properties": {
                    "FunctionName": function_name(stack),
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Role": {"Fn::GetAtt": [ROLE, "Arn"]},
                    "Code": {"ZipFile": SOURCE},
                },
            },
            DATA_BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": bucket_name(stack, DATA_BUCKET)},
            },
        },
    })
    .to_string()
}

/// Read the stack until the operation in flight on it is no longer in progress, pulling the
/// instant each transition is owed at into the past first: what is waited for is the CONDITION,
/// and the emulator's own settling is what produces it.
///
/// The target's shared waiter ([`crate::harness::settled_stack`]) waits out each span on the
/// wall clock, which this suite's five-resource estate would pay for three times per row; the
/// deadline and the poll interval are that waiter's, so there is one definition of how long a
/// wait for a settled stack looks.
async fn settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        settle_the_store(router, engine).await;
        let (code, body) = describe_stack(router, stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, last saw {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The type a stack's OWN event carries, which is the entry reporting the operation's verdict
/// for the stack rather than for one of the resources in it.
const STACK_TYPE: &str = "AWS::CloudFormation::Stack";

/// Every `DescribeStackEvents` entry of `stack` whose `ResourceStatus` is `DELETE_FAILED` and
/// which is about a RESOURCE of the stack, as `(logical id, ResourceStatusReason)` — the
/// stack's own entry, which carries the operation's verdict and not a provider's refusal, is
/// left out.
async fn delete_failures(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    // The whole stream in one page, as `crate::harness::stack_own_events` reads it: "one event
    // per refused resource" is a claim about every event the stack recorded, not about the head
    // of a longer log.
    assert_eq!(
        xml_text(&body, "NextToken"),
        None,
        "case {case:?}: expected the whole event stream in one page, got {body}"
    );
    xml_blocks(&body, "member")
        .into_iter()
        .filter(|entry| {
            xml_text(entry, "ResourceStatus").as_deref() == Some(resource_status::DELETE_FAILED)
                && xml_text(entry, "ResourceType").as_deref() != Some(STACK_TYPE)
        })
        .map(|entry| {
            (
                xml_text(&entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(&entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// `DeleteStack` for one stack, asserted ACCEPTED: the stack reports the outcome, so the call
/// itself answers 200 whether the deletion goes through or is refused.
async fn delete_stack(router: &MultiServiceRouter, case: &str, stack: &str) {
    let (code, body) = call(router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteStack({stack}) must be accepted, got {code} {body}"
    );
}

/// Write [`BLOCKER_KEY`] into `bucket` through Amazon S3's own wire.
async fn write_the_blocker(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let written = s3(
        router,
        "PUT",
        &format!("/{bucket}/{BLOCKER_KEY}"),
        BLOCKER_BODY.as_bytes(),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: the write into {bucket} must be accepted, got {} {}",
        written.status, written.body
    );
}

/// Clear what Amazon S3 refused on, as the documented remediation does.
async fn empty_the_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let removed = s3(router, "DELETE", &format!("/{bucket}/{BLOCKER_KEY}"), b"").await;
    assert_eq!(
        removed.status, 204,
        "case {case:?}: the purge of {bucket} must be accepted, got {} {}",
        removed.status, removed.body
    );
}

/// What `GetBucketVersioning` answers for `bucket`: the HTTP status with the code and message
/// its envelope carried (both empty on an answer that is no refusal).
async fn bucket_versioning(
    router: &MultiServiceRouter,
    bucket: &str,
) -> (u16, String, String) {
    let answer = s3(router, "GET", &format!("/{bucket}?versioning"), b"").await;
    let (code, message) = refusal(&answer.body);
    (answer.status, code, message)
}

/// What `GetFunction` answers for `name`.
async fn get_function(router: &MultiServiceRouter, name: &str) -> (u16, String, String) {
    let answer = lambda(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}"),
        b"",
        &[],
    )
    .await;
    let (code, message) = json_refusal(&answer.body);
    (answer.status, code, message)
}

/// What `GetRole` answers for `name`.
async fn get_role(router: &MultiServiceRouter, name: &str) -> (u16, String, String) {
    let (status, body) = iam(router, "GetRole", &[("RoleName", name)]).await;
    let (code, message) = refusal(&body);
    (status, code, message)
}

/// What `DescribeLogStreams` answers for `group`.
async fn describe_log_streams(
    router: &MultiServiceRouter,
    group: &str,
) -> (u16, String, String) {
    let (status, document) = logs(router, "DescribeLogStreams", &json!({"logGroupName": group})).await;
    let (code, message) = json_refusal(&document);
    (status, code, message)
}

/// Deploy one row's estate and answer the stack id: a completed deletion leaves the live set, so
/// every later read of the stack is by id.
async fn deployed(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
) -> String {
    let (code, body) = create_stack(router, stack, &template(stack), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack}) must answer 200, got {code} {body}"
    );
    let stack_id = xml_text(&body, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: the create published no StackId, got {body}"));
    let deployed = settled(router, engine, case, &stack_id).await;
    assert_eq!(
        xml_text(&deployed, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the estate must deploy, got {deployed}"
    );

    // The estate really is there in the services that own it, so every absence asserted after
    // the removal is the removal's own doing.
    for logical_id in [DEPLOYMENT_BUCKET, DATA_BUCKET] {
        let bucket = bucket_name(stack, logical_id);
        let (http_status, code, message) = bucket_versioning(router, &bucket).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: Amazon S3 must hold {bucket} after the deploy, got {http_status} \
             {code} {message:?}"
        );
    }
    let (http_status, code, message) = get_function(router, &function_name(stack)).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: AWS Lambda must hold the function after the deploy, got {http_status} \
         {code} {message:?}"
    );
    let (http_status, code, message) = get_role(router, &role_name(stack)).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: IAM must hold the role after the deploy, got {http_status} {code} \
         {message:?}"
    );
    let (http_status, code, message) = describe_log_streams(router, &log_group_name(stack)).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: CloudWatch Logs must hold the group after the deploy, got {http_status} \
         {code} {message:?}"
    );
    stack_id
}

/// Hold every service that owned a resource of the estate to its OWN absence refusal, and
/// CloudFormation to its own for the stack read by name.
async fn assert_the_estate_is_gone(router: &MultiServiceRouter, case: &str, stack: &str) {
    for logical_id in [DEPLOYMENT_BUCKET, DATA_BUCKET] {
        let bucket = bucket_name(stack, logical_id);
        let (http_status, code, message) = bucket_versioning(router, &bucket).await;
        assert_eq!(
            (http_status, code.as_str(), message.as_str()),
            (404, NO_SUCH_BUCKET_CODE, NO_SUCH_BUCKET),
            "case {case:?}: expected Amazon S3's own absence refusal for {bucket}, got \
             {http_status} {code} {message:?}"
        );
    }

    let name = function_name(stack);
    let (http_status, code, message) = get_function(router, &name).await;
    assert_eq!(
        (http_status, code.as_str()),
        (404, RESOURCE_NOT_FOUND),
        "case {case:?}: expected AWS Lambda's own absence refusal for {name}, got {http_status} \
         {code} {message:?}"
    );
    assert_eq!(
        message,
        format!("{FUNCTION_NOT_FOUND_PREFIX}{}", function_arn(stack)),
        "case {case:?}: expected the refusal to name the function's own ARN, got {message:?}"
    );

    let role = role_name(stack);
    let (http_status, code, message) = get_role(router, &role).await;
    assert_eq!(
        (http_status, code.as_str()),
        (404, NO_SUCH_ENTITY),
        "case {case:?}: expected IAM's own absence refusal for {role}, got {http_status} {code} \
         {message:?}"
    );
    assert_eq!(
        message,
        format!("The role with name {role} cannot be found."),
        "case {case:?}: expected IAM's own absence wording, got {message:?}"
    );

    let group = log_group_name(stack);
    let (http_status, code, message) = describe_log_streams(router, &group).await;
    assert_eq!(
        (http_status, code.as_str(), message.as_str()),
        (400, RESOURCE_NOT_FOUND, LOG_GROUP_ABSENT),
        "case {case:?}: expected CloudWatch Logs's own absence refusal for {group}, got \
         {http_status} {code} {message:?}"
    );

    let (http_status, body) = describe_stack(router, stack).await;
    let (code, message) = refusal(&body);
    assert_eq!(
        (http_status, code.as_str()),
        (400, VALIDATION_ERROR),
        "case {case:?}: expected CloudFormation to refuse the removed stack by name, got \
         {http_status} {code} {message:?}"
    );
    assert_eq!(
        message,
        format!("Stack with id {stack} does not exist"),
        "case {case:?}: expected CloudFormation's own absence wording, got {message:?}"
    );
}

#[tokio::test]
async fn a_held_bucket_settles_the_estates_removal_and_the_emptied_retry_completes_it() {
    let (router, engine) = router_with_engine();
    for row in ROWS {
        let case = row.case;
        let stack_id = deployed(&router, &engine, case, row.stack).await;
        for logical_id in row.blocked {
            write_the_blocker(&router, case, &bucket_name(row.stack, logical_id)).await;
        }

        // The removal REACHES A VERDICT: a terminal status, so a tool polling it can tell a
        // blocked removal from one still running.
        delete_stack(&router, case, row.stack).await;
        let refused = settled(&router, &engine, case, &stack_id).await;
        assert_eq!(
            xml_text(&refused, "StackStatus").as_deref(),
            Some(status::DELETE_FAILED),
            "case {case:?}: a resource the owning service would not delete must settle the \
             stack in {}, got {refused}",
            status::DELETE_FAILED
        );
        let reason = xml_text(&refused, "StackStatusReason").unwrap_or_default();
        for logical_id in row.blocked {
            assert!(
                reason.contains(logical_id),
                "case {case:?}: expected the stack's own reason to name {logical_id}, got \
                 {reason:?}"
            );
        }

        // EXACTLY ONE refused-resource event per refused resource, and none for anything else.
        let failures = delete_failures(&router, case, row.stack).await;
        let mut named: Vec<&str> = failures.iter().map(|(id, _)| id.as_str()).collect();
        named.sort_unstable();
        let mut expected: Vec<&str> = row.blocked.to_vec();
        expected.sort_unstable();
        assert_eq!(
            named, expected,
            "case {case:?}: expected one {} event per refused resource and no other, got \
             {failures:?}",
            resource_status::DELETE_FAILED
        );

        // Each of those events carries the OWNING SERVICE's own refusal, in the envelope a
        // client classifies a failed resource by.
        for (logical_id, reason) in &failures {
            let (quoted, class) = quoted_and_class(case, reason);
            assert!(
                quoted.starts_with(BUCKET_NOT_EMPTY),
                "case {case:?}: expected {logical_id}'s reason to open with the sentence Amazon \
                 S3 words for a bucket that is not empty, got {quoted:?}"
            );
            assert_s3_diagnostic(case, &quoted);
            assert_eq!(
                class, GENERAL_SERVICE_EXCEPTION,
                "case {case:?}: expected {logical_id} to be classified \
                 {GENERAL_SERVICE_EXCEPTION}, got {class:?} in {reason:?}"
            );
        }

        // The refusal was REAL and it is Amazon S3's own: that service refuses the same delete
        // directly, with the same code and status, and the blocking object still reads.
        for logical_id in row.blocked {
            let bucket = bucket_name(row.stack, logical_id);
            let direct = s3(&router, "DELETE", &format!("/{bucket}"), b"").await;
            let (code, message) = refusal(&direct.body);
            assert_eq!(
                (direct.status, code.as_str(), message.as_str()),
                (
                    BUCKET_NOT_EMPTY_STATUS,
                    BUCKET_NOT_EMPTY_CODE,
                    BUCKET_NOT_EMPTY
                ),
                "case {case:?}: expected Amazon S3 to refuse DeleteBucket({bucket}) itself, got \
                 {} {code} {message:?}",
                direct.status
            );
            let read = s3(&router, "GET", &format!("/{bucket}/{BLOCKER_KEY}"), b"").await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the blocking object must survive the refusal, got {} {}",
                read.status, read.body
            );
            assert_eq!(
                read.body, BLOCKER_BODY,
                "case {case:?}: the blocking object must still read back its marker, got {:?}",
                read.body
            );
        }

        // Everything NO service refused is already gone, which is why the retry can complete.
        for logical_id in [DEPLOYMENT_BUCKET, DATA_BUCKET] {
            if row.blocked.contains(&logical_id) {
                continue;
            }
            let bucket = bucket_name(row.stack, logical_id);
            let (http_status, code, message) = bucket_versioning(&router, &bucket).await;
            assert_eq!(
                (http_status, code.as_str(), message.as_str()),
                (404, NO_SUCH_BUCKET_CODE, NO_SUCH_BUCKET),
                "case {case:?}: the bucket nothing refused must already be gone, got \
                 {http_status} {code} {message:?}"
            );
        }

        // REMEDIATE and ask again: the identical call now removes the whole estate.
        for logical_id in row.blocked {
            empty_the_bucket(&router, case, &bucket_name(row.stack, logical_id)).await;
        }
        delete_stack(&router, case, row.stack).await;
        let removed = settled(&router, &engine, case, &stack_id).await;
        assert_eq!(
            xml_text(&removed, "StackStatus").as_deref(),
            Some(status::DELETE_COMPLETE),
            "case {case:?}: the retried removal must reach {}, got {removed}",
            status::DELETE_COMPLETE
        );
        assert_the_estate_is_gone(&router, case, row.stack).await;
    }
}

/// The control row: the same estate with nothing held back. No service refuses, so the FIRST
/// `DeleteStack` settles `DELETE_COMPLETE`, no resource reports a refusal at all, and every
/// owning service answers its own absence refusal.
#[tokio::test]
async fn an_estate_nothing_holds_back_is_removed_by_the_first_call() {
    let case = "nothing is left in either of the stack's buckets";
    let stack = "sls-estate-nothing-held";
    let (router, engine) = router_with_engine();
    let stack_id = deployed(&router, &engine, case, stack).await;

    delete_stack(&router, case, stack).await;
    let removed = settled(&router, &engine, case, &stack_id).await;
    assert_eq!(
        xml_text(&removed, "StackStatus").as_deref(),
        Some(status::DELETE_COMPLETE),
        "case {case:?}: nothing refused the removal, so it must complete, got {removed}"
    );
    let failures = delete_failures(&router, case, &stack_id).await;
    assert!(
        failures.is_empty(),
        "case {case:?}: nothing refused the removal, so no resource may report one, got \
         {failures:?}"
    );
    assert_the_estate_is_gone(&router, case, stack).await;
}
