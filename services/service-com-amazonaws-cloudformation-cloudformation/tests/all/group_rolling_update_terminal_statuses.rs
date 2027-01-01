// SPDX-License-Identifier: CC0-1.0

//! An `UpdatePolicy`'s `AutoScalingRollingUpdate` and the TERMINAL status the stack update it
//! governs reaches, end to end over the awsQuery wire.
//!
//! RULE: **a stack update of an Auto Scaling group governed by that policy reaches a terminal
//! status inside the wait a client gives a deploy — whatever rewrote the configuration the group
//! launches from, a launch template declared under a NEW logical id included — and a policy whose
//! `MinInstancesInService` is not below the group's own `MaxSize` is refused in CloudFormation's
//! own words at once, failing the group's update and rolling the stack back, rather than being
//! held until the batch it could never start runs out of time.** "`MinInstancesInService` … the
//! minimum number of instances that must be in service within the Auto Scaling group while
//! CloudFormation updates old instances. This value must be less than the `MaxSize` of the Auto
//! Scaling group": a floor at or above that ceiling leaves the replacement no instance it may
//! take out of service and no room to launch one ahead of it, so no update could be carried out
//! under it. A policy that states a floor BELOW the ceiling is carried out, and a client blocking
//! on `DescribeStacks` gets its answer either way.
//!
//! Why a client cares: every CloudFormation deployment waits on the stack. An update that reaches
//! no terminal status inside that wait is an answer a pipeline never gets — neither the
//! replacement confirmed nor the rollback observed — and a deployment carrying an impossible
//! rolling-update policy hangs where AWS rejects it, so the one thing the client asked about
//! (whether this template deploys) is never reported.
//!
//! The rows span what the rule generalises over: which side of the group's ceiling the floor
//! falls on (at it, above it, below it), how the two values are SPELLED (as numbers, as text, and
//! with the ceiling stated by a parameter the deployment resolves), a policy stating no floor at
//! all, how many instances the group holds, and how the update rewrites the launch configuration
//! (a launch template moved to a new logical id, which replaces the template resource and moves
//! the group onto the replacement).
//!
//! What this suite does NOT re-pin is the PACE of a replacement that is carried out —
//! `rolling_update_pacing.rs` and `paced_batch_hold_per_batch.rs` beside it hold the emulator to
//! the budget the batches share and the hold each one gets.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::rolling_update::PACED_REPLACEMENT_WINDOW;

use crate::auto_scaling_group_reads::{described_group, in_service_now};
use crate::computed_instance_signal_status::{event_trail, physical_id};
use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_reason, router, xml_blocks, xml_text,
};

/// The AMI the groups launch from, in Amazon EC2's own id form, and a published instance type.
const IMAGE_ID: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";

/// The availability zone every group below is declared in, inside the Region these suites deploy
/// in.
const ZONE: &str = "us-east-1a";

/// The logical id every template here declares its group under, which is what the stack's events
/// report the group's own failure on.
const GROUP: &str = "Group";

/// The status a group's event carries when CloudFormation would not carry its update out.
const UPDATE_FAILED: &str = "UPDATE_FAILED";

/// How long one leg of a flow is given to reach a terminal stack status.
///
/// Twice the budget a whole batched replacement's holds share, plus room for the stack's own
/// transitions and the calls each batch makes on a loaded host — so what a row holds the emulator
/// to is the BOUND the rule states (a leg settles inside the wait a client gives a deploy) with
/// generous room inside it, and what each wait below looks for is the STATUS rather than any span
/// of time.
const LEG_WINDOW: Duration = Duration::from_secs(PACED_REPLACEMENT_WINDOW.as_secs() * 2 + 30);

/// How often a wait below LOOKS again for the condition it is about.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// The `StackStatus` the stack reports right now.
async fn stack_status(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStacks({stack}) to answer, got {code} {body}"
    );
    xml_text(&body, "StackStatus").unwrap_or_default()
}

/// Poll the stack the way a client's waiter does and answer the status it SETTLED on, failing the
/// case when no terminal status has been reported inside [`LEG_WINDOW`].
async fn settled(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let deadline = Instant::now() + LEG_WINDOW;
    loop {
        let reported = stack_status(case, router, stack).await;
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the update to reach a terminal status within \
             {LEG_WINDOW:?}, got {reported:?}; events {:?}",
            event_trail(router, stack).await
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The launch template id the GROUP itself launches from (`LaunchTemplateSpecification$Id`), read
/// off its own `LaunchTemplate` — the first one the answer carries, the group's own, ahead of the
/// specification each instance reports, exactly as the shared reader of its `Version` beside it
/// does ([`crate::auto_scaling_group_reads::group_launch_template_version`]).
async fn group_launch_template_id(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let body = described_group(case, router, name).await;
    xml_blocks(&body, "LaunchTemplate")
        .first()
        .and_then(|specification| xml_text(specification, "LaunchTemplateId"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the group {name:?} reports no launch template id: {body}")
        })
}

// ---------------------------------------------------------------------------
// The floor the policy keeps, against the ceiling the group was declared with
// ---------------------------------------------------------------------------

/// The capacity every group of the floor table is declared with, which is also how many instances
/// a replacement of it has to work through.
const CAPACITY: usize = 2;

/// One row of the floor table: what the group's `MaxSize` and the policy's `MinInstancesInService`
/// state, and whether CloudFormation can carry an update out under them.
struct Floor {
    case: &'static str,
    /// The stack the row deploys, one of its own so the rows share nothing.
    stack: &'static str,
    /// `MaxSize`, as the group's declaration states it — a number, text, or an intrinsic the
    /// deployment resolves.
    max_size: Value,
    /// `MinInstancesInService`, as the policy states it, or `None` for a policy stating none.
    min_instances_in_service: Option<Value>,
    /// Whether CloudFormation refuses the policy, which fails the group's update.
    refused: bool,
}

/// The template one floor row deploys: the launch template its group boots from, and the group
/// whose `UpdatePolicy` governs the replacement of its instances.
///
/// `generation` is what makes one revision's launch configuration differ from another's, so an
/// update of it is a change to what the group launches from — the change the policy governs.
fn floor_template(row: &Floor, generation: u32) -> String {
    let mut policy = json!({"MaxBatchSize": 1});
    if let Some(floor) = &row.min_instances_in_service {
        policy["MinInstancesInService"] = floor.clone();
    }
    json!({
        "Parameters": {"Size": {"Type": "Number", "Default": CAPACITY}},
        "Resources": {
            "Launch": {
                "Type": "AWS::EC2::LaunchTemplate",
                "Properties": {"LaunchTemplateData": {
                    "ImageId": IMAGE_ID,
                    "InstanceType": INSTANCE_TYPE,
                    "UserData": {"Fn::Base64": format!("#!/bin/bash\n# generation {generation}\n")},
                }},
            },
            GROUP: {
                "Type": "AWS::AutoScaling::AutoScalingGroup",
                "Properties": {
                    "MinSize": "0",
                    "MaxSize": row.max_size,
                    "DesiredCapacity": CAPACITY.to_string(),
                    "AvailabilityZones": [ZONE],
                    "LaunchTemplate": {
                        "LaunchTemplateId": {"Ref": "Launch"},
                        "Version": {"Fn::GetAtt": ["Launch", "LatestVersionNumber"]},
                    },
                },
                "UpdatePolicy": {"AutoScalingRollingUpdate": policy},
            },
        },
    })
    .to_string()
}

/// RULE: an update of a group whose policy states a floor that is not below the group's own
/// `MaxSize` fails that group with CloudFormation's own account of the conflict and rolls the
/// stack back to a terminal status with the group left exactly as it was; one that states a floor
/// below it is carried out and the stack completes.
#[tokio::test]
async fn a_floor_that_is_not_below_the_groups_ceiling_fails_the_groups_update() {
    let rows = vec![
        Floor {
            case: "a floor exactly at the group's ceiling",
            stack: "rolling-floor-at-the-ceiling",
            max_size: json!(2),
            min_instances_in_service: Some(json!(2)),
            refused: true,
        },
        Floor {
            case: "a floor above the group's ceiling",
            stack: "rolling-floor-above-the-ceiling",
            max_size: json!(2),
            min_instances_in_service: Some(json!(3)),
            refused: true,
        },
        Floor {
            case: "a floor and a ceiling both stated as text, the floor at the ceiling",
            stack: "rolling-floor-as-text",
            max_size: json!("2"),
            min_instances_in_service: Some(json!("2")),
            refused: true,
        },
        Floor {
            case: "a ceiling stated by a parameter the deployment resolves, the floor at it",
            stack: "rolling-floor-at-a-resolved-ceiling",
            max_size: json!({"Ref": "Size"}),
            min_instances_in_service: Some(json!(2)),
            refused: true,
        },
        Floor {
            case: "a floor one instance below the group's ceiling",
            stack: "rolling-floor-below-the-ceiling",
            max_size: json!(2),
            min_instances_in_service: Some(json!(1)),
            refused: false,
        },
        Floor {
            case: "a policy stating no floor at all",
            stack: "rolling-floor-unstated",
            max_size: json!(2),
            min_instances_in_service: None,
            refused: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();

        // The create: the policy governs UPDATES, so every row's group comes up whatever its
        // policy states.
        let (code, body) = create_stack(&router, row.stack, &floor_template(&row, 1), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to succeed, got {code} {body}"
        );
        let created = settled(case, &router, row.stack).await;
        assert_eq!(
            created, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {created:?}; events {:?}",
            event_trail(&router, row.stack).await
        );
        let group = physical_id(&router, row.stack, GROUP).await;
        let before = in_service_now(case, &router, &group).await;
        assert_eq!(
            before.len(),
            CAPACITY,
            "case {case:?}: expected the created group to serve {CAPACITY} instance(s), got \
             {before:?}"
        );

        // The update: a rewritten boot configuration, which is a new launch template version and
        // so a change to the group's own launch configuration — the change the policy governs.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &floor_template(&row, 2)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected UpdateStack to be accepted, got {code} {body}"
        );
        let status = settled(case, &router, row.stack).await;
        let after = in_service_now(case, &router, &group).await;

        if row.refused {
            assert_eq!(
                status, "UPDATE_ROLLBACK_COMPLETE",
                "case {case:?}: expected the refused policy to roll the stack back, got \
                 {status:?}; events {:?}",
                event_trail(&router, row.stack).await
            );
            // The group's own failure carries the rule, which is what a client reads to find out
            // WHY the deployment was rejected.
            let reason = resource_event_reason(&router, row.stack, GROUP, UPDATE_FAILED).await;
            assert_eq!(
                reason, "MinInstancesInService must be less than the autoscaling group's MaxSize",
                "case {case:?}: expected the group's failure to state the rule, got {reason:?}"
            );
            // ...and nothing was replaced: the group holds the very instances it held before, so
            // no batch of a replacement no policy could carry out was ever started.
            assert_eq!(
                after, before,
                "case {case:?}: expected the refused update to leave the group's instances \
                 {before:?} exactly as they were, got {after:?}"
            );
        } else {
            assert_eq!(
                status, "UPDATE_COMPLETE",
                "case {case:?}: expected the update to complete, got {status:?}; events {:?}",
                event_trail(&router, row.stack).await
            );
            // ...and it really replaced the fleet: the group serves its capacity out of
            // instances the replacement brought up.
            assert_eq!(
                after.len(),
                CAPACITY,
                "case {case:?}: expected the group to serve {CAPACITY} instance(s) after the \
                 update, got {after:?}"
            );
            let kept: Vec<&String> = after.iter().filter(|held| before.contains(held)).collect();
            assert!(
                kept.is_empty(),
                "case {case:?}: expected every pre-update instance of {before:?} to be replaced, \
                 got {kept:?} still serving"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A launch template moved to another logical id
// ---------------------------------------------------------------------------

/// One row of the logical-id table: a group whose launch template the update declares under a
/// DIFFERENT logical id, so the template resource is replaced and the group moved onto the
/// replacement.
struct Moved {
    case: &'static str,
    stack: &'static str,
    /// How many instances the group holds, which is also how many the replacement works through.
    instances: usize,
}

/// The template one logical-id row deploys, with its launch template declared under `launch`.
fn moved_template(row: &Moved, launch: &str) -> String {
    json!({"Resources": {
        launch: {
            "Type": "AWS::EC2::LaunchTemplate",
            "Properties": {"LaunchTemplateData": {
                "ImageId": IMAGE_ID,
                "InstanceType": INSTANCE_TYPE,
            }},
        },
        GROUP: {
            "Type": "AWS::AutoScaling::AutoScalingGroup",
            "Properties": {
                "MinSize": "0",
                "MaxSize": (row.instances * 2).to_string(),
                "DesiredCapacity": row.instances.to_string(),
                "AvailabilityZones": [ZONE],
                "LaunchTemplate": {
                    "LaunchTemplateId": {"Ref": launch},
                    "Version": {"Fn::GetAtt": [launch, "LatestVersionNumber"]},
                },
            },
            "UpdatePolicy": {"AutoScalingRollingUpdate": {
                "MaxBatchSize": 1,
                "MinInstancesInService": 0,
            }},
        },
    }})
    .to_string()
}

/// RULE: an update that declares the group's launch template under a new logical id replaces that
/// template, moves the group onto the replacement, rolls the group's instances onto it and
/// reaches a terminal status inside the wait a client gives the deploy.
#[tokio::test]
async fn a_launch_template_moved_to_a_new_logical_id_rolls_the_group_and_completes() {
    let rows = vec![
        Moved {
            case: "a group of one instance, its launch template moved",
            stack: "rolling-moved-one-instance",
            instances: 1,
        },
        Moved {
            case: "a group of two instances replaced one at a time, its launch template moved",
            stack: "rolling-moved-two-instances",
            instances: 2,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();

        let (code, body) =
            create_stack(&router, row.stack, &moved_template(&row, "LaunchA"), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to succeed, got {code} {body}"
        );
        let created = settled(case, &router, row.stack).await;
        assert_eq!(
            created, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {created:?}; events {:?}",
            event_trail(&router, row.stack).await
        );
        let group = physical_id(&router, row.stack, GROUP).await;
        let before = in_service_now(case, &router, &group).await;
        assert_eq!(
            before.len(),
            row.instances,
            "case {case:?}: expected the created group to serve {} instance(s), got {before:?}",
            row.instances
        );
        let launched_from = group_launch_template_id(case, &router, &group).await;
        assert_eq!(
            launched_from,
            physical_id(&router, row.stack, "LaunchA").await,
            "case {case:?}: expected the group to launch from the template the stack created"
        );

        // The update: the same launch template declared under ANOTHER logical id, so the stack
        // creates a template of its own for it, moves the group onto it and takes the old one
        // down.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &moved_template(&row, "LaunchB")),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected UpdateStack to be accepted, got {code} {body}"
        );
        let status = settled(case, &router, row.stack).await;
        assert_eq!(
            status, "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {status:?}; events {:?}",
            event_trail(&router, row.stack).await
        );

        // The group launches from the template the new logical id created, which is a template
        // of its own rather than the one the stack had.
        let replacement = physical_id(&router, row.stack, "LaunchB").await;
        assert!(
            replacement.starts_with("lt-") && replacement != launched_from,
            "case {case:?}: expected the new logical id to carry a launch template of its own, \
             got {replacement:?} against the {launched_from:?} the group started on"
        );
        let launching_from = group_launch_template_id(case, &router, &group).await;
        assert_eq!(
            launching_from, replacement,
            "case {case:?}: expected the group to be moved onto the replacement template \
             {replacement:?}, got {launching_from:?}"
        );

        // ...and the group's instances were rolled onto it: it serves its capacity out of
        // instances the replacement brought up.
        let after = in_service_now(case, &router, &group).await;
        assert_eq!(
            after.len(),
            row.instances,
            "case {case:?}: expected the group to serve {} instance(s) after the update, got \
             {after:?}",
            row.instances
        );
        let kept: Vec<&String> = after.iter().filter(|held| before.contains(held)).collect();
        assert!(
            kept.is_empty(),
            "case {case:?}: expected every pre-update instance of {before:?} to be replaced, got \
             {kept:?} still serving"
        );
    }
}
