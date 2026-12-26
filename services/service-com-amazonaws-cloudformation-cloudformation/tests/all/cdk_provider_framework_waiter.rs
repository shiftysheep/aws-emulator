// SPDX-License-Identifier: CC0-1.0

//! A custom resource whose provider completes ASYNCHRONOUSLY through a Step Functions
//! WAITER: the handler CloudFormation invokes starts a state machine and answers nothing,
//! and that machine invokes a completion handler again and again — on the `Retry` interval
//! its own definition declares — until that handler answers the request's `ResponseURL`.
//!
//! RULE under test: **a retrier's interval is a span the execution WAITS, so each attempt of
//! the polled handler runs at the END of one interval and sees the world as that interval
//! left it** — which is what lets a waiter hold a custom resource open until the work it
//! polls for is really done: CloudFormation then reports the resource complete at the
//! instant that answer arrived, so the resource's own event log shows it held for the whole
//! of the span the handler waited on. A completion handler that answers `FAILED` fails the
//! resource with the reason IT stated, and a waiter whose retrier spends its `MaxAttempts`
//! reaches its `Catch`, whose own handler answers instead.
//!
//! Three crates have to agree for that to hold — CloudFormation sends the provider request
//! and holds the resource until its `ResponseURL` is written to, AWS Lambda runs the handler
//! the state machine invokes for each attempt, and Step Functions decides WHEN each attempt
//! is made — and this target mounts all three on one engine, so the suite lives here.
//!
//! The rows differ along what the rule generalises over: how long the work the completion
//! handler polls for takes (a span of seconds, none at all), what that handler finally
//! answers (`SUCCESS` with `Data` of its own, `FAILED` with its own reason), and whether the
//! waiter's own attempts run out before the work is done.

use std::time::Duration;

use serde_json::{json, Value};

use crate::stack_event_timeline::{events_of, instant};
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, member, output_value, resource_event_reason, router,
    settled_stack, xml_text,
};

/// The logical id of the custom resource every stack below declares, and of the resources
/// around it.
const CUSTOM: &str = "Waited";
const DEPENDENT: &str = "WaitedAfter";
const WAITER: &str = "Providerwaiterstatemachine";

/// The terminal statuses the rows wait for.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// The physical id the first handler mints and the completion handler repeats, which is what
/// `Ref` must resolve to.
const PHYSICAL_ID: &str = "waited-by-the-state-machine";
/// The same, for the resource declared BEHIND it.
const DEPENDENT_PHYSICAL_ID: &str = "waited-after-the-first";

/// What the completion handler answers `FAILED` with when the work it polled for failed: the
/// provider's own wording, which this emulator words nothing of.
const REFUSED_REASON: &str = "the work this resource waits on could not be completed";

/// What the waiter's own timeout handler answers with once the retrier has spent its
/// attempts. The CDK provider framework's wording, reproduced here because the handler in
/// this suite stands in for it; nothing of this emulator words it.
const TIMED_OUT_REASON: &str = "Operation timed out";

/// The timeout every function here is created with: nothing in this suite tests a function's
/// own timeout, so it is given generous room.
const FUNCTION_TIMEOUT: u64 = 120;

/// The interval the waiter's retrier declares between two attempts, and how many attempts it
/// allows for a row whose work really finishes.
const QUERY_INTERVAL_SECONDS: u64 = 1;
const AMPLE_ATTEMPTS: u64 = 60;

/// The answer both handlers send, written once and shipped in both packages: the response
/// document a provider PUTs to the request's own `ResponseURL`.
const ANSWERING: &str = r#"
import json
import urllib.request


def answer(event, status, data, reason):
    body = json.dumps(
        {
            "Status": status,
            "Reason": reason,
            "PhysicalResourceId": event["PhysicalResourceId"],
            "StackId": event["StackId"],
            "RequestId": event["RequestId"],
            "LogicalResourceId": event["LogicalResourceId"],
            "Data": data,
        }
    ).encode("utf-8")
    request = urllib.request.Request(
        event["ResponseURL"], data=body, headers={"content-type": ""}, method="PUT"
    )
    with urllib.request.urlopen(request) as answered:
        return answered.status
"#;

/// The FIRST handler — the one the custom resource's `ServiceToken` names. It answers
/// nothing itself: it decides the physical id, records the instant the work it waits on will
/// be done, and hands the request to the waiter state machine. A `Delete` has nothing to
/// wait for, so it answers that one itself.
fn on_event_source() -> String {
    format!(
        r#"
import json
import time

import boto3
{ANSWERING}

STATES = boto3.client("stepfunctions")


def handler(event, context):
    properties = event["ResourceProperties"]
    event["PhysicalResourceId"] = event.get("PhysicalResourceId") or properties["PhysicalId"]
    if event["RequestType"] == "Delete":
        return {{"answered": answer(event, "SUCCESS", {{}}, "")}}
    # When the work this resource waits on is done, as the completion handler reads it.
    event["ReadyAt"] = time.time() + float(properties["HoldSeconds"])
    STATES.start_execution(
        stateMachineArn=properties["WaiterArn"], input=json.dumps(event)
    )
    return {{"waiting": True}}
"#
    )
}

/// The COMPLETION handler, invoked once per attempt of the waiter's one `Task` state. While
/// the work it polls for is not done it FAILS, which is how the state machine's own `Retry`
/// is asked for another attempt; once it is done it answers the request's `ResponseURL` —
/// with `SUCCESS` and `Data` it computed, or with `FAILED` and its own reason.
fn is_complete_source() -> String {
    format!(
        r#"
import json
import time
{ANSWERING}


class NotCompleteYet(Exception):
    pass


def handler(event, context):
    if time.time() < float(event["ReadyAt"]):
        raise NotCompleteYet(json.dumps(event))
    properties = event["ResourceProperties"]
    if properties["Mode"] == "fail":
        return {{"answered": answer(event, "FAILED", {{}}, "{REFUSED_REASON}")}}
    data = {{
        "Value": "computed-" + properties["Seed"],
        "AnsweredAt": repr(time.time()),
    }}
    return {{"answered": answer(event, "SUCCESS", data, "")}}
"#
    )
}

/// The handler the waiter's `Catch` routes to once the retrier has spent its attempts: it
/// answers the request with the framework's own timeout reason, read out of the error the
/// last attempt failed with.
fn on_timeout_source() -> String {
    format!(
        r#"
import json
{ANSWERING}


def handler(event, context):
    request = json.loads(json.loads(event["Cause"])["errorMessage"])
    return {{"answered": answer(request, "FAILED", {{}}, "{TIMED_OUT_REASON}")}}
"#
    )
}

/// The waiter's definition, in the shape a provider framework builds it: one `Task` state
/// invoking the completion handler, a `Retry` that makes the next attempt after its own
/// interval, and a `Catch` onto the handler that answers when those attempts run out.
fn waiter_definition(max_attempts: u64) -> String {
    json!({
        "StartAt": "framework-isComplete-task",
        "States": {
            "framework-isComplete-task": {
                "End": true,
                "Retry": [{
                    "ErrorEquals": ["States.ALL"],
                    "IntervalSeconds": QUERY_INTERVAL_SECONDS,
                    "MaxAttempts": max_attempts,
                    "BackoffRate": 1,
                }],
                "Catch": [{
                    "ErrorEquals": ["States.ALL"],
                    "Next": "framework-onTimeout-task",
                }],
                "Type": "Task",
                "Resource": "${IsCompleteArn}",
            },
            "framework-onTimeout-task": {
                "End": true,
                "Type": "Task",
                "Resource": "${OnTimeoutArn}",
            },
        },
    })
    .to_string()
}

/// The template one row deploys: the roles, the three handlers, the waiter state machine and
/// the custom resource the first handler backs — all in ONE stack, which is the shape a
/// provider built for one stack has.
fn template(row: &Row) -> String {
    let mut template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "FunctionRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "start-the-waiter",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["states:StartExecution", "logs:PutLogEvents"],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "MachineRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "states.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "poll-the-completion-handler",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": "lambda:InvokeFunction",
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "IsComplete": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Code": {"ZipFile": is_complete_source()},
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": ["FunctionRole", "Arn"]},
                    "Runtime": "python3.12",
                    "Timeout": FUNCTION_TIMEOUT,
                },
            },
            "OnTimeout": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Code": {"ZipFile": on_timeout_source()},
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": ["FunctionRole", "Arn"]},
                    "Runtime": "python3.12",
                    "Timeout": FUNCTION_TIMEOUT,
                },
            },
            WAITER: {
                "Type": "AWS::StepFunctions::StateMachine",
                "Properties": {
                    "RoleArn": {"Fn::GetAtt": ["MachineRole", "Arn"]},
                    "DefinitionString": {
                        "Fn::Sub": [
                            waiter_definition(row.max_attempts),
                            {
                                "IsCompleteArn": {"Fn::GetAtt": ["IsComplete", "Arn"]},
                                "OnTimeoutArn": {"Fn::GetAtt": ["OnTimeout", "Arn"]},
                            },
                        ],
                    },
                },
            },
            "OnEvent": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Code": {"ZipFile": on_event_source()},
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": ["FunctionRole", "Arn"]},
                    "Runtime": "python3.12",
                    "Timeout": FUNCTION_TIMEOUT,
                },
            },
            CUSTOM: {
                "Type": "Custom::Waited",
                "Properties": {
                    "ServiceToken": {"Fn::GetAtt": ["OnEvent", "Arn"]},
                    "WaiterArn": {"Ref": WAITER},
                    "PhysicalId": PHYSICAL_ID,
                    "HoldSeconds": row.hold_seconds.to_string(),
                    "Mode": row.mode,
                    "Seed": row.seed,
                },
            },
        },
        "Outputs": {
            "ResourceRef": {"Value": {"Ref": CUSTOM}},
            "Value": {"Value": {"Fn::GetAtt": [CUSTOM, "Value"]}},
        },
    });
    // The row that deploys a CHAIN declares a second waited resource behind the first, which
    // CloudFormation acts on only once that one has finished.
    if row.chained {
        template["Resources"][DEPENDENT] = json!({
            "Type": "Custom::Waited",
            "DependsOn": [CUSTOM],
            "Properties": {
                "ServiceToken": {"Fn::GetAtt": ["OnEvent", "Arn"]},
                "WaiterArn": {"Ref": WAITER},
                "PhysicalId": DEPENDENT_PHYSICAL_ID,
                "HoldSeconds": row.hold_seconds.to_string(),
                "Mode": row.dependent_mode.unwrap_or(row.mode),
                "Seed": "behind-the-first",
            },
        });
        template["Outputs"]["DependentValue"] =
            json!({ "Value": {"Fn::GetAtt": [DEPENDENT, "Value"]} });
    }
    template.to_string()
}

/// What a row's deployment must come to.
enum Ends {
    /// The waiter held the create open for the span the completion handler polled for, and
    /// the resource is that handler's `SUCCESS` answer.
    Completed,
    /// The resource failed with the reason the answer stated, and the stack rolled back.
    Failed(&'static str),
}

/// One row: what the work the completion handler polls for does, how many attempts the
/// waiter's retrier is given, and what the deployment must come to.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// How long after the first handler ran the work it waits on is done.
    hold_seconds: u64,
    /// What the completion handler answers once it is: `"ok"` or `"fail"`.
    mode: &'static str,
    seed: &'static str,
    max_attempts: u64,
    /// Whether the stack declares a SECOND waited resource behind the first.
    chained: bool,
    /// What the completion handler of THAT resource answers once the work is done; the
    /// first resource's own `mode` where a row declares none for it.
    dependent_mode: Option<&'static str>,
    ends: Ends,
}

/// The rows. `hold_seconds` is seconds rather than minutes because what each row needs is a
/// span the waiter's attempts are really spread over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a waiter that holds the create until the work is done",
            stack: "cdk-waiter-completes",
            hold_seconds: 3,
            mode: "ok",
            seed: "alpha",
            max_attempts: AMPLE_ATTEMPTS,
            chained: false,
            dependent_mode: None,
            ends: Ends::Completed,
        },
        Row {
            case: "a completion handler that answers FAILED with its own reason",
            stack: "cdk-waiter-refuses",
            hold_seconds: 2,
            mode: "fail",
            seed: "beta",
            max_attempts: AMPLE_ATTEMPTS,
            chained: false,
            dependent_mode: None,
            ends: Ends::Failed(REFUSED_REASON),
        },
        Row {
            case: "a waiter whose attempts run out before the work is done",
            stack: "cdk-waiter-times-out",
            // Far beyond anything the attempts below can reach, whatever this host's pace.
            hold_seconds: 3_600,
            mode: "ok",
            seed: "gamma",
            max_attempts: 2,
            chained: false,
            dependent_mode: None,
            ends: Ends::Failed(TIMED_OUT_REASON),
        },
    ]
}

/// The reason CloudFormation words for a resource whose provider answered `FAILED`, up to
/// the `RequestId` it names: the service's own sentence, with the provider's message in it.
fn answered_failure_prefix(message: &str) -> String {
    format!(
        "Received response status [FAILED] from custom resource. Message returned: {message} \
         (RequestId: "
    )
}

/// The stack's own status, read off a `DescribeStacks` body.
fn status_of(body: &str) -> String {
    xml_text(body, "StackStatus").unwrap_or_default()
}

/// Every row's waiter holds its custom resource open for exactly as long as the work it
/// polls for takes, and the resource is then whatever that handler's answer said.
#[tokio::test]
async fn a_waiter_state_machine_holds_the_custom_resource_until_its_handler_answers() {
    let router = router();
    for row in rows() {
        let case = row.case;
        let (code, body) =
            create_stack(&router, row.stack, &template(&row), &acknowledging_iam(&[])).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} with {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        let events = events_of(&router, row.stack).await;

        match row.ends {
            Ends::Completed => {
                assert_eq!(
                    status_of(&settled),
                    CREATE_COMPLETE,
                    "case {case:?}: expected the stack to settle at {CREATE_COMPLETE}, got \
                     {settled}; its events were {events:?}"
                );
                // 1. The resource IS the completion handler's answer: the id that answer
                // repeated, and the `Data` it computed.
                assert_eq!(
                    output_value(&settled, "ResourceRef").as_deref(),
                    Some(PHYSICAL_ID),
                    "case {case:?}: expected Ref to resolve to the id the answer carried, got \
                     {settled}"
                );
                assert_eq!(
                    output_value(&settled, "Value").as_deref(),
                    Some(format!("computed-{}", row.seed).as_str()),
                    "case {case:?}: expected the value the completion handler computed, got \
                     {settled}"
                );
                // 2. And the create was HELD for the whole of the span that handler polled
                // for: the resource's own event log shows its completion at least that long
                // after the operation scheduled it, which only attempts spread over the
                // waiter's own intervals can produce.
                let scheduled = instant(case, &events, CUSTOM, CREATE_IN_PROGRESS)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a {CREATE_IN_PROGRESS} event for {CUSTOM}, got {events:?}")
                    });
                let completed = instant(case, &events, CUSTOM, CREATE_COMPLETE)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a {CREATE_COMPLETE} event for {CUSTOM}, got {events:?}")
                    });
                let held = completed.saturating_sub(scheduled);
                let owed = i128::from(Duration::from_secs(row.hold_seconds).as_micros() as i64);
                assert!(
                    held >= owed,
                    "case {case:?}: expected the create to be held at least {owed}µs — the span \
                     the completion handler polled for — got {held}µs between the \
                     {CREATE_IN_PROGRESS} and {CREATE_COMPLETE} events of {CUSTOM}"
                );
            }
            Ends::Failed(message) => {
                assert_eq!(
                    status_of(&settled),
                    ROLLBACK_COMPLETE,
                    "case {case:?}: expected the stack to settle at {ROLLBACK_COMPLETE}, got \
                     {settled}; its events were {events:?}"
                );
                // The resource's own failure carries the reason THAT answer stated, inside
                // the sentence CloudFormation words for a provider's `FAILED`.
                let reason = resource_event_reason(&router, row.stack, CUSTOM, CREATE_FAILED).await;
                let expected = answered_failure_prefix(message);
                assert!(
                    reason.starts_with(&expected) && reason.ends_with(')'),
                    "case {case:?}: expected the failure reason to start {expected:?} and name \
                     the request it answered, got {reason:?}"
                );
                // And the stack it rolled back took the waiter's state machine with it.
                let statuses =
                    crate::stack_lifecycle::resource_event_statuses(&router, case, row.stack, WAITER)
                        .await;
                assert!(
                    statuses.iter().any(|status| status == "DELETE_COMPLETE"),
                    "case {case:?}: expected the rollback to delete the waiter state machine, got \
                     {statuses:?}"
                );
            }
        }
    }
}

/// The state machine a stack deployed for the waiter is really there while the stack is: the
/// run that polled the completion handler is Step Functions' own record of that machine.
#[tokio::test]
async fn the_waiters_state_machine_is_the_one_step_functions_holds() {
    let case = "the machine the completed stack deployed";
    let router = router();
    let row = Row {
        case,
        stack: "cdk-waiter-machine-record",
        hold_seconds: 2,
        mode: "ok",
        seed: "delta",
        max_attempts: AMPLE_ATTEMPTS,
        chained: false,
        dependent_mode: None,
        ends: Ends::Completed,
    };
    let (code, body) =
        create_stack(&router, row.stack, &template(&row), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must be accepted, got {code} with {body}"
    );
    let settled = settled_stack(&router, case, row.stack).await;
    assert_eq!(
        status_of(&settled),
        CREATE_COMPLETE,
        "case {case:?}: expected the stack to settle at {CREATE_COMPLETE}, got {settled}"
    );
    let (code, described) = call(
        &router,
        "DescribeStackResource",
        &[
            member("StackName", row.stack),
            member("LogicalResourceId", WAITER),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource must answer for the waiter, got {code} with \
         {described}"
    );
    let machine_arn = xml_text(&described, "PhysicalResourceId").unwrap_or_default();
    assert!(
        machine_arn.contains(":states:"),
        "case {case:?}: expected the waiter's physical id to be its state machine ARN, got \
         {machine_arn:?}"
    );
    // The machine that polled is Step Functions' OWN record: it answers for that ARN, with the
    // definition the stack deployed — the one whose `Task` state names the completion handler.
    // Read through the sibling suite's own caller onto that service's wire
    // ([`crate::step_functions_state_machine_replacement::sfn_json`]), rather than a second
    // copy of it.
    let (code, machine) = crate::step_functions_state_machine_replacement::sfn_json(
        &router,
        "DescribeStateMachine",
        &json!({ "stateMachineArn": machine_arn }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStateMachine must answer 200, got {code} with {machine}"
    );
    let definition = machine
        .get("definition")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        definition.contains("framework-isComplete-task")
            && definition.contains("IsComplete")
            && definition.contains("framework-onTimeout-task"),
        "case {case:?}: expected Step Functions to hold the waiter the stack deployed, got \
         {machine}"
    );
}

/// A resource declared BEHIND a waited one is acted on only once that one's waiter has
/// answered, and is then held for its own waiter in turn: the stack's event log carries both
/// spans, one after the other.
#[tokio::test]
async fn a_resource_behind_a_waited_one_is_held_until_both_waiters_have_answered() {
    let case = "a chain of two waited resources";
    let router = router();
    let row = Row {
        case,
        stack: "cdk-waiter-chain",
        hold_seconds: 2,
        mode: "ok",
        seed: "first-of-the-chain",
        max_attempts: AMPLE_ATTEMPTS,
        chained: true,
        dependent_mode: None,
        ends: Ends::Completed,
    };
    let (code, body) =
        create_stack(&router, row.stack, &template(&row), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must be accepted, got {code} with {body}"
    );
    let settled = settled_stack(&router, case, row.stack).await;
    let events = events_of(&router, row.stack).await;
    assert_eq!(
        status_of(&settled),
        CREATE_COMPLETE,
        "case {case:?}: expected the stack to settle at {CREATE_COMPLETE}, got {settled}; its \
         events were {events:?}"
    );
    // Both resources are their own handler's answer.
    assert_eq!(
        (
            output_value(&settled, "Value").as_deref(),
            output_value(&settled, "DependentValue").as_deref(),
        ),
        (
            Some(format!("computed-{}", row.seed).as_str()),
            Some("computed-behind-the-first"),
        ),
        "case {case:?}: expected each resource to publish what its own handler computed, got \
         {settled}"
    );

    let owed = i128::from(Duration::from_secs(row.hold_seconds).as_micros() as i64);
    let at = |logical_id: &str, status: &str| {
        instant(case, &events, logical_id, status).unwrap_or_else(|| {
            panic!("case {case:?}: expected a {status} event for {logical_id}, got {events:?}")
        })
    };
    // Each resource was held for the span its own completion handler polled for...
    for logical_id in [CUSTOM, DEPENDENT] {
        let held = at(logical_id, CREATE_COMPLETE).saturating_sub(at(logical_id, CREATE_IN_PROGRESS));
        assert!(
            held >= owed,
            "case {case:?}: expected {logical_id} to be held at least {owed}µs, got {held}µs; the \
             log was {:?}",
            events
                .iter()
                .map(|event| (
                    event.logical_id.clone(),
                    event.status.clone(),
                    event.timestamp.clone()
                ))
                .collect::<Vec<_>>()
        );
    }
    // ...and the one declared behind the other was not even SCHEDULED before that one had
    // finished: "a resource that depends on another is scheduled only once that one has
    // finished", whatever the first resource's own waiter spent getting there.
    assert!(
        at(DEPENDENT, CREATE_IN_PROGRESS) >= at(CUSTOM, CREATE_COMPLETE),
        "case {case:?}: expected {DEPENDENT} to be scheduled only once {CUSTOM} had finished, \
         got {events:?}"
    );
}

/// A resource created by a LATER pass of the operation — one behind a waited resource —
/// whose own provider answers `FAILED` fails with the reason THAT answer stated, and the
/// resource the operation had already completed keeps its own completion in the log.
#[tokio::test]
async fn a_dependent_resource_whose_provider_refuses_fails_with_its_own_reason() {
    let case = "a chain whose second resource's handler refuses";
    let router = router();
    let row = Row {
        case,
        stack: "cdk-waiter-chain-refuses",
        hold_seconds: 2,
        mode: "ok",
        seed: "first-of-the-chain",
        max_attempts: AMPLE_ATTEMPTS,
        chained: true,
        dependent_mode: Some("fail"),
        ends: Ends::Failed(REFUSED_REASON),
    };
    let (code, body) =
        create_stack(&router, row.stack, &template(&row), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must be accepted, got {code} with {body}"
    );
    let settled = settled_stack(&router, case, row.stack).await;
    let events = events_of(&router, row.stack).await;
    assert_eq!(
        status_of(&settled),
        ROLLBACK_COMPLETE,
        "case {case:?}: expected the stack to settle at {ROLLBACK_COMPLETE}, got {settled}; its \
         events were {events:?}"
    );
    // 1. The failing resource's own event carries the reason its provider stated, inside the
    // sentence CloudFormation words for a `FAILED` answer.
    let reason = resource_event_reason(&router, row.stack, DEPENDENT, CREATE_FAILED).await;
    let expected = answered_failure_prefix(REFUSED_REASON);
    assert!(
        reason.starts_with(&expected) && reason.ends_with(')'),
        "case {case:?}: expected the failure reason to start {expected:?} and name the request it \
         answered, got {reason:?}"
    );
    // 2. And the resource the operation had already completed keeps the completion it
    // reached: a rollback that removes it adds its removal to the log rather than replacing
    // what it had reported.
    let statuses =
        crate::stack_lifecycle::resource_event_statuses(&router, case, row.stack, CUSTOM).await;
    assert!(
        statuses.iter().any(|status| status == CREATE_COMPLETE)
            && statuses.iter().any(|status| status == "DELETE_COMPLETE"),
        "case {case:?}: expected {CUSTOM} to be reported created and then deleted by the \
         rollback, got {statuses:?}"
    );
}
