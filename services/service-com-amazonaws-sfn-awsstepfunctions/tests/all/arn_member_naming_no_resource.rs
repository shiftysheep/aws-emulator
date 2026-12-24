// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a request whose ARN member carries NO ARN of this service is
//! answered with, driven over each service's own wire protocol through the production
//! `MultiServiceRouter` with Step Functions, IAM and STS mounted on ONE engine — the shape
//! `core/router/src/lib.rs` mounts them in — so the policies in force are the documents
//! IAM's own handlers wrote.
//!
//! The rule under test: an authorization decision is taken OVER the resource a request
//! NAMES, and a value this service cannot read as one of its own ARNs names no resource at
//! all — so nothing is decided over it and the request is answered by the modelled
//! `InvalidArn` (client, HTTP 400) the operation declares for an ARN it cannot read,
//! whatever the policies in force say. A value that IS an ARN of this service is decided
//! exactly as before, which is the control in every table: the screen is about what the
//! request names, not about whether the caller is judged.
//!
//! It holds at BOTH places this service decides such a request: the identity decision its
//! front door takes in front of every operation, and the access request a `Task` state's
//! EXECUTION ROLE is judged by before its integration call is made — where the value is a
//! member of the state's own `Parameters`, and the refusal a least-privilege parent would
//! otherwise get names a "resource" the account holds no such thing as.
//!
//! The rows differ along what the rule generalises over: the OPERATION and the member it
//! names its resource by — every kind of ARN member this service names a resource by, from
//! an execution and a state machine to the tagging calls' `resourceArn`, an activity, a Map
//! Run, an alias and a version — the WAY the value fails to name a resource (no `arn:`
//! prefix at all, the ARN of another service, an ARN whose resource path names no resource
//! of the type it writes), what the policies in force say (a grant over another resource,
//! and one over this very resource), and the integration pattern a task asks for.
//!
//! The harnesses are `tests/all/identity_policy_authorization.rs`'s (Step Functions, IAM
//! and STS over one engine, with a least-privileged caller) and
//! `tests/all/task_execution_role.rs`'s `Chain`; `tests/all/main.rs` picks this file up, so
//! each is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::identity_policy_authorization::{
    allowing, Emulator, Principal, ACCESS_DENIED, ACCESS_DENIED_STATUS,
};
use crate::state_machine_lifecycle::{error_code, string, HELLO_DEFINITION, REGION, ROLE_ARN};
use crate::task_execution_role::Chain;

/// The code and status this service answers a value it cannot read as one of its ARNs with:
/// the modelled `com.amazonaws.sfn#InvalidArn`, "The provided Amazon Resource Name (ARN) is
/// not valid", `@error("client")` with `@httpError(400)`
/// (`smithy_query(query="operation",operation="StartExecution,DescribeExecution,StopExecution,ListExecutions,DescribeStateMachine")`).
const INVALID_ARN: &str = "InvalidArn";
/// See [`INVALID_ARN`].
const INVALID_ARN_STATUS: u16 = 400;

/// One row of the front-door table: the operation, the request it is made with, and whether
/// the value its ARN member carries names a resource of this service at all.
type Row = (&'static str, &'static str, Value, bool);

/// A caller's request whose ARN member names no resource is answered by the modelled
/// `InvalidArn`, however little the caller is granted; one that names a resource the
/// documents do not cover is refused as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_naming_no_resource_is_answered_by_the_arn_error() {
    let emulator = Emulator::new();
    // The ONE state machine this caller is granted every action of this service over.
    let granted = string(
        &emulator
            .call_as(
                crate::identity_policy_authorization::ACCOUNT_KEY,
                "CreateStateMachine",
                &json!({ "name": "arn-screen", "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
            )
            .await
            .1,
        "stateMachineArn",
    );
    let elsewhere = format!("arn:aws:states:{REGION}:000000000000:stateMachine:not-granted");
    let execution_elsewhere =
        format!("arn:aws:states:{REGION}:000000000000:execution:not-granted:run");
    let caller: Principal = emulator
        .user(
            "arn-screen-caller",
            &allowing(&["states:*"], &[granted.as_str()]),
        )
        .await;

    let rows: [Row; 17] = [
        (
            "a start whose state machine carries no ARN prefix",
            "StartExecution",
            json!({ "stateMachineArn": "not-an-arn", "name": "run" }),
            false,
        ),
        (
            "a start whose state machine is an ARN of another service",
            "StartExecution",
            json!({ "stateMachineArn": format!("arn:aws:lambda:{REGION}:000000000000:function:f") }),
            false,
        ),
        (
            // An ARN of this service whose resource path names no state machine: the type
            // is written with no name after it.
            "a start whose ARN names no state machine",
            "StartExecution",
            json!({ "stateMachineArn": format!("arn:aws:states:{REGION}:000000000000:stateMachine:") }),
            false,
        ),
        (
            "a read of an execution named by no ARN",
            "DescribeExecution",
            json!({ "executionArn": "yesterdays-run" }),
            false,
        ),
        (
            "a stop of an execution whose ARN names no execution",
            "StopExecution",
            json!({ "executionArn": format!("arn:aws:states:{REGION}:000000000000:execution:only") }),
            false,
        ),
        (
            "a listing whose state machine carries no ARN prefix",
            "ListExecutions",
            json!({ "stateMachineArn": "not-an-arn" }),
            false,
        ),
        (
            "a read of a state machine named by no ARN",
            "DescribeStateMachine",
            json!({ "stateMachineArn": "not-an-arn" }),
            false,
        ),
        // One row per OTHER kind of ARN member this service names a resource by
        // (`identity_authorization::ADDRESSED_BY`), since the screen holds for every one of
        // them and each operation then answers the value itself: the tagging calls'
        // `resourceArn`, an activity's own ARN, a Map Run's, and the ARN of a state
        // machine's alias.
        (
            "a read of the tags of a resource named by no ARN",
            "ListTagsForResource",
            json!({ "resourceArn": "not-an-arn" }),
            false,
        ),
        (
            "a tagging of a resource named by no ARN",
            "TagResource",
            json!({ "resourceArn": "not-an-arn", "tags": [{ "key": "env", "value": "prod" }] }),
            false,
        ),
        (
            "an untagging of a resource named by no ARN",
            "UntagResource",
            json!({ "resourceArn": "not-an-arn", "tagKeys": ["env"] }),
            false,
        ),
        (
            "a read of an activity named by no ARN",
            "DescribeActivity",
            json!({ "activityArn": "not-an-arn" }),
            false,
        ),
        (
            "a read of a Map Run named by no ARN",
            "DescribeMapRun",
            json!({ "mapRunArn": "not-an-arn" }),
            false,
        ),
        (
            "a read of a state machine alias named by no ARN",
            "DescribeStateMachineAlias",
            json!({ "stateMachineAliasArn": "not-an-arn" }),
            false,
        ),
        (
            "a delete of a state machine version named by no ARN",
            "DeleteStateMachineVersion",
            json!({ "stateMachineVersionArn": "not-an-arn" }),
            false,
        ),
        (
            // The control: a well-formed ARN the grant does not cover is still the
            // authorization refusal it was.
            "a read of a state machine the grant does not cover",
            "DescribeStateMachine",
            json!({ "stateMachineArn": elsewhere.clone() }),
            true,
        ),
        (
            "a read of an execution of that same uncovered state machine",
            "DescribeExecution",
            json!({ "executionArn": execution_elsewhere.clone() }),
            true,
        ),
        (
            "a read of the state machine the grant does cover",
            "DescribeStateMachine",
            json!({ "stateMachineArn": granted.clone() }),
            true,
        ),
    ];

    for (case, operation, body, names_a_resource) in rows {
        let (status, answered) = emulator.call_as(&caller.access_key_id, operation, &body).await;
        if !names_a_resource {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (INVALID_ARN_STATUS, INVALID_ARN),
                "case {case:?}: expected the ARN error, got {status} with {answered:?}"
            );
            continue;
        }
        // A request that names a resource is decided as before: refused where the
        // documents do not cover it, and served where they do.
        let expected = match body
            .get("stateMachineArn")
            .or_else(|| body.get("executionArn"))
            .and_then(Value::as_str)
            == Some(granted.as_str())
        {
            true => (200, "<no __type>"),
            false => (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        };
        assert_eq!(
            (status, error_code(&answered).as_str()),
            expected,
            "case {case:?}: expected {expected:?}, got {status} with {answered:?}"
        );
    }
}

/// The same rule where a `Task` state's own `Parameters` carry the value: the execution
/// role is asked nothing about a child the request does not name, so the task fails with
/// the modelled ARN error the invoked operation answered — not with an access denial over
/// the value itself.
///
/// The rows differ along the pattern the `Resource` asks for and what the role's documents
/// cover, with a well-formed ARN of a child the account does not hold as the control that
/// the role is still judged over a child the request DOES name.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_whose_parameters_name_no_child_fails_with_the_arn_error() {
    let chain = Chain::new();
    let unused = "arn:aws:iam::000000000000:role/unused";
    let held = chain.machine("task-arn-held", HELLO_DEFINITION, unused).await;
    // A role granted the pattern's actions over ONE state machine and nothing else, which
    // is the least-privilege deployment the rule is about.
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": "states:StartExecution", "Resource": held.clone() },
            {
                "Effect": "Allow",
                "Action": ["states:DescribeExecution", "states:StopExecution"],
                "Resource": "*",
            },
        ]
    });
    let role = chain.role("TaskArnScreenRole", &policy).await;
    let absent = format!("arn:aws:states:{REGION}:000000000000:stateMachine:no-such-child");

    // (case, the Resource, the child the Parameters name, the error the task must report)
    let rows: [(&str, &str, String, &str); 4] = [
        (
            "a child that carries no ARN prefix, through the run-a-job pattern",
            "arn:aws:states:::states:startExecution.sync",
            "not-an-arn".to_string(),
            "StepFunctions.InvalidArnException",
        ),
        (
            "the same through the pattern's second revision",
            "arn:aws:states:::states:startExecution.sync:2",
            "not-an-arn".to_string(),
            "StepFunctions.InvalidArnException",
        ),
        (
            "the same through the fire-and-forget integration",
            "arn:aws:states:::states:startExecution",
            "not-an-arn".to_string(),
            "StepFunctions.InvalidArnException",
        ),
        (
            // The control: an ARN that NAMES a state machine is decided over it, and this
            // role holds nothing over that one.
            "a well-formed ARN of a child the grant does not cover",
            "arn:aws:states:::states:startExecution.sync",
            absent.clone(),
            "StepFunctions.AWSStepFunctionsException",
        ),
    ];

    for (index, (case, resource, child, expected)) in rows.into_iter().enumerate() {
        let definition = json!({
            "StartAt": "RunChild",
            "States": {
                "RunChild": {
                    "Type": "Task",
                    "Resource": resource,
                    "Parameters": { "StateMachineArn": child, "Input": {} },
                    "End": true,
                }
            }
        })
        .to_string();
        let parent = chain
            .machine(&format!("task-arn-parent-{index}"), &definition, &role)
            .await;
        let (_execution, described) = chain.ran(&parent, "only", case).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(expected)),
            "case {case:?}: expected {expected}, got {described:?}"
        );
        let cause = string(&described, "cause");
        assert_eq!(
            cause.contains("is not authorized to perform"),
            expected == "StepFunctions.AWSStepFunctionsException",
            "case {case:?}: expected an access denial only where the request names a \
             resource to decide one over, got {cause:?}"
        );
    }
}
