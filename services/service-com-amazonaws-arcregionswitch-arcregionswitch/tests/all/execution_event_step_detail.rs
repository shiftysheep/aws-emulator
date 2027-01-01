// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: an event on an execution's timeline that is ABOUT one step reports
//! that step as the execution pinned it — its name, the type of execution block it
//! configures (`ExecutionEvent$executionBlockType`) and the resources that block names
//! (`ExecutionEvent$resources`) — and an event about no step of its own reports none of
//! them.
//!
//! The rule is about the STEP an event is about, not about one kind of event and not about
//! one kind of block: whichever event accounts for a step (it was reached, it succeeded, it
//! failed, it was canceled, it is waiting for a decision) and whatever block the step
//! configures, the timeline says the same about that step as `GetPlanExecution` and the
//! plan do — so a caller reading the timeline can tell what kind of work each event is
//! about and which resources it concerned.
//!
//! The members come from `smithy_query(query="shape", shape="ExecutionEvent",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
//! `executionBlockType` targets the `ExecutionBlockType` enum — the same enum
//! `Step$executionBlockType` carries, `@required` there — and `resources` is a list of
//! strings.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::route53_health_checks::{health_check_step, parallel_step};
use crate::switch_support::{
    approval_step_with_window, events_of, plan_with_steps, poll_until_state, start_execution,
    unperformable_step, Emulator, ACCOUNT, PAST_THE_WINDOW,
};

/// The Region an `activate` execution of every plan here targets.
const ACTIVATING: &str = "us-west-2";

/// The window every manual-approval gate below gives its decision, in minutes: wide enough
/// that the instant a case settles ahead to is nowhere near its close, so the gate is still
/// waiting when the case reads the timeline.
const GATE_MINUTES: u32 = 60;

/// The ARN of the ARC routing control [`unperformable_step`] configures — the one resource
/// that block names.
fn routing_control_arn() -> String {
    format!("arn:aws:route53-recovery-control::{ACCOUNT}:controlpanel/abc/routingcontrol/def")
}

/// The ARN of one EC2 Auto Scaling group in `region`.
///
/// Shaped to `Asg$arn`'s published pattern
/// (`smithy_query(query="shape", shape="Asg")`): the group's own UUID, then its name.
fn asg_arn(region: &str, name: &str) -> String {
    format!(
        "arn:aws:autoscaling:{region}:{ACCOUNT}:autoScalingGroup:\
         11111111-2222-3333-4444-555555555555:autoScalingGroupName/{name}"
    )
}

/// A step carrying an `EC2AutoScaling` execution block: `Ec2AsgCapacityIncreaseConfiguration`
/// requires EXACTLY two Auto Scaling groups (`asgs` is `@length(min: 2, max: 2)`), so the
/// step names two resources — one in each of the plan's Regions.
fn ec2_scaling_step(name: &str) -> Value {
    json!({
        "name": name,
        "executionBlockType": "EC2AutoScaling",
        "executionBlockConfiguration": {
            "ec2AsgCapacityIncreaseConfig": {
                "timeoutMinutes": 60,
                "asgs": [
                    {"arn": asg_arn("us-east-1", "east-fleet")},
                    {"arn": asg_arn("us-west-2", "west-fleet")},
                ],
            }
        }
    })
}

/// The ARN of another Region switch plan — a resource named by an ARN that carries no
/// Region, which a nested plan's ARN never does (`PlanArn`'s published pattern has an empty
/// Region segment).
fn nested_plan_arn() -> String {
    format!("arn:aws:arc-region-switch::{ACCOUNT}:plan/nested-switch:a1b2c3")
}

/// A step carrying an `ARCRegionSwitchPlan` execution block: it triggers the plan its
/// configuration names, which is the one resource it drives.
fn nested_plan_step(name: &str) -> Value {
    json!({
        "name": name,
        "executionBlockType": "ARCRegionSwitchPlan",
        "executionBlockConfiguration": {
            "regionSwitchPlanConfig": {"arn": nested_plan_arn()}
        }
    })
}

/// One row of the table: a workflow of ONE step, and what the event accounting for that
/// step says about it.
struct Row {
    case: &'static str,
    /// The `activate` workflow's steps.
    steps: fn() -> Vec<Value>,
    /// The step the asserted event is about, and its position in the flattened step list.
    step: &'static str,
    /// The `ExecutionEventType` of the event that accounts for it.
    event: &'static str,
    /// The `ExecutionState` the execution reports once that event is on the timeline.
    state: &'static str,
    /// The `executionBlockType` the event is expected to carry — the step's own.
    block_type: &'static str,
    /// The `resources` it is expected to carry, in the order they are reported; empty when
    /// the block names no resource, which is reported as the member being absent.
    resources: fn() -> Vec<String>,
}

/// The rows differ along what the rule generalises over: the kind of execution block the
/// step configures, how many resources that block names (none, one, two), whether the
/// resource ARNs carry a Region, where the step sits (alone, nested in a parallel block),
/// and which kind of event is the one accounting for the step.
const ROWS: &[Row] = &[
    Row {
        case: "a manual approval waiting for a decision",
        steps: || vec![approval_step_with_window("Gate", GATE_MINUTES)],
        step: "Gate",
        event: "stepPendingApproval",
        state: "pendingManualApproval",
        block_type: "ManualApproval",
        resources: Vec::new,
    },
    Row {
        case: "an ARC routing control block naming one control",
        steps: || vec![unperformable_step("Flip")],
        step: "Flip",
        event: "stepFailed",
        state: "failed",
        block_type: "ARCRoutingControl",
        resources: || vec![routing_control_arn()],
    },
    Row {
        case: "an EC2 Auto Scaling block naming a group in each Region",
        steps: || vec![ec2_scaling_step("Scale")],
        step: "Scale",
        event: "stepFailed",
        state: "failed",
        block_type: "EC2AutoScaling",
        resources: || vec![asg_arn("us-east-1", "east-fleet"), asg_arn("us-west-2", "west-fleet")],
    },
    Row {
        case: "a nested Region switch plan, named by a Region-less ARN",
        steps: || vec![nested_plan_step("Cascade")],
        step: "Cascade",
        event: "stepFailed",
        state: "failed",
        block_type: "ARCRegionSwitchPlan",
        resources: || vec![nested_plan_arn()],
    },
    Row {
        case: "a Route 53 health check block, which names a record rather than an ARN",
        steps: || {
            vec![health_check_step(
                "Shift",
                "Z0123456789ABCDEFGHIJ",
                "www.example.com",
                json!([{"recordSetIdentifier": "west", "region": "us-west-2"}]),
            )]
        },
        step: "Shift",
        event: "stepFailed",
        state: "failed",
        block_type: "Route53HealthCheck",
        resources: Vec::new,
    },
    Row {
        case: "a parallel block, which holds only the steps it nests",
        steps: || {
            vec![parallel_step(
                "Both",
                vec![approval_step_with_window("Inner", GATE_MINUTES)],
            )]
        },
        step: "Both",
        event: "stepSucceeded",
        state: "pendingManualApproval",
        block_type: "Parallel",
        resources: Vec::new,
    },
    Row {
        case: "a step nested inside a parallel block, reported by its own block",
        steps: || {
            vec![parallel_step(
                "Both",
                vec![approval_step_with_window("Inner", GATE_MINUTES)],
            )]
        },
        step: "Inner",
        event: "stepPendingApproval",
        state: "pendingManualApproval",
        block_type: "ManualApproval",
        resources: Vec::new,
    },
];

/// The `resources` an event reports, as a list of strings; empty when the member is absent.
fn resources_of(event: &Value) -> Vec<String> {
    event["resources"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|resource| resource.as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn an_event_about_a_step_reports_that_steps_block_type_and_resources() {
    for Row {
        case,
        steps,
        step,
        event: event_type,
        state,
        block_type,
        resources,
    } in ROWS
    {
        let emulator = Emulator::new();
        let plan_arn = plan_with_steps(&emulator, case, "event-detail", steps()).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, ACTIVATING).await;

        // The transition is the clock's, applied at the instant it comes due rather than
        // waited for.
        emulator.settle_ahead(PAST_THE_WINDOW);
        poll_until_state(&emulator, case, &plan_arn, &execution_id, &[state]).await;

        let timeline = events_of(&emulator, case, &plan_arn, &execution_id).await;
        let event = timeline
            .iter()
            .find(|event| {
                event["type"] == json!(event_type) && event["stepName"] == json!(step)
            })
            .cloned()
            .unwrap_or(Value::Null);
        assert!(
            !event.is_null(),
            "case {case:?}: expected a {event_type} event naming {step:?}, got {timeline:?}"
        );
        assert_eq!(
            event["executionBlockType"],
            json!(block_type),
            "case {case:?}: expected the {event_type} event of {step:?} to report the block \
             type {block_type:?}, got {event}"
        );
        let expected_resources = resources();
        let got_resources = resources_of(&event);
        assert_eq!(
            got_resources, expected_resources,
            "case {case:?}: expected the {event_type} event of {step:?} to report the \
             resources {expected_resources:?}, got {got_resources:?} in {event}"
        );
        if expected_resources.is_empty() {
            assert!(
                event["resources"].is_null(),
                "case {case:?}: expected no resources member on the {event_type} event of a \
                 block naming none, got {event}"
            );
        }
    }
}

/// The same rule read over a WHOLE timeline, including the events a cancel appends: every
/// event about a step reports the block type of that step, an execution-level event about
/// no step reports neither a block type nor resources, and an event the execution's own
/// ending appends while standing on a step is about that step — so a timeline filtered by
/// the step's name carries it.
#[tokio::test]
async fn a_whole_timeline_agrees_with_the_plan_about_every_step_it_names() {
    let case = "a canceled execution standing on a gate, with a step behind it";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "cancel-detail",
        vec![
            approval_step_with_window("Gate", GATE_MINUTES),
            unperformable_step("Flip"),
        ],
    )
    .await;
    let execution_id = start_execution(&emulator, case, &plan_arn, ACTIVATING).await;
    emulator.settle_ahead(PAST_THE_WINDOW);
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;

    let (status, body) = emulator
        .call(
            "CancelPlanExecution",
            &json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "comment": "switching back",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CancelPlanExecution expected 200, got {status} with {body}"
    );

    // What the plan says each step is: the block type the event about that step has to
    // report, and the resources that block names.
    let block_types = [("Gate", "ManualApproval"), ("Flip", "ARCRoutingControl")];
    let timeline = events_of(&emulator, case, &plan_arn, &execution_id).await;
    assert!(
        timeline.len() > 4,
        "case {case:?}: expected the whole timeline of a canceled execution, got {timeline:?}"
    );
    for event in &timeline {
        match event["stepName"].as_str() {
            Some(step) => {
                let expected = block_types
                    .iter()
                    .find(|(name, _)| *name == step)
                    .map(|(_, block_type)| *block_type)
                    .unwrap_or("<no such step>");
                assert_eq!(
                    event["executionBlockType"],
                    json!(expected),
                    "case {case:?}: expected the event about {step:?} to report {expected:?}, \
                     got {event}"
                );
                let expected_resources = if step == "Flip" {
                    vec![routing_control_arn()]
                } else {
                    Vec::new()
                };
                let got_resources = resources_of(event);
                assert_eq!(
                    got_resources, expected_resources,
                    "case {case:?}: expected the event about {step:?} to report the resources \
                     {expected_resources:?}, got {got_resources:?} in {event}"
                );
            }
            None => {
                assert!(
                    event["executionBlockType"].is_null() && event["resources"].is_null(),
                    "case {case:?}: an event about no step reported a block type or resources: \
                     {event}"
                );
            }
        }
    }

    // The cancel's own event is about the step the execution stood on, so the timeline
    // filtered by that step's name carries it — with that step's block type on it.
    let (status, filtered) = emulator
        .call(
            "ListPlanExecutionEvents",
            &json!({"planArn": plan_arn, "executionId": execution_id, "name": "Gate"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPlanExecutionEvents for Gate expected 200, got {status} with \
         {filtered}"
    );
    let about_the_gate = filtered["items"].as_array().cloned().unwrap_or_default();
    let canceled = about_the_gate
        .iter()
        .find(|event| event["type"] == json!("executionCanceled"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        canceled["executionBlockType"],
        json!("ManualApproval"),
        "case {case:?}: expected the cancel's event about the gate on the gate's own \
         timeline, got {about_the_gate:?}"
    );
    assert!(
        about_the_gate
            .iter()
            .all(|event| event["stepName"] == json!("Gate")),
        "case {case:?}: a filtered timeline carried another step's event: {about_the_gate:?}"
    );
}
