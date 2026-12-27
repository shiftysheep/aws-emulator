// SPDX-License-Identifier: CC0-1.0

//! The managed-scaling wiring Amazon ECS owns for a capacity provider over an Auto Scaling group
//! that will never LAUNCH anything — a group at zero capacity whose `Launch` process the caller
//! suspended — read through the four services that hold the estate's parts
//! ([`crate::ecs_wire::emulator_with_ec2_and_cloudwatch`]).
//!
//! # The rule under test
//!
//! `ManagedScaling`'s own documentation ("When managed scaling is turned on, Amazon ECS manages
//! the scale-in and scale-out actions of the Auto Scaling group. Amazon ECS manages a target
//! tracking scaling policy using an Amazon ECS managed CloudWatch metric with the specified
//! `targetCapacity` value as the target value for the metric") and
//! `ManagedScaling$targetCapacity` ("The target capacity utilization as a percentage for the
//! capacity provider. The specified value must be greater than `0` and less than or equal to
//! `100`"):
//!
//! > **A capacity provider over a caller's Auto Scaling group whose managed scaling is ENABLED
//! > and which reserves capacity for a cluster has exactly ONE Amazon ECS-owned
//! > `TargetTrackingScaling` policy on that group, over the `AWS/ECS/ManagedScaling`
//! > `CapacityProviderReservation` series of that `(provider, cluster)` pair, whose target value
//! > and whose scale-out alarm's threshold are the provider's own `targetCapacity` — WHATEVER
//! > the group's own capacity and launching are doing, and whichever of the two forms the
//! > provider named that group by.** The cluster reports the plan Amazon ECS provisioned as an
//! > attachment of its own; an update inside the published range moves provider, policy and alarm
//! > together; one OUTSIDE it is refused with `ClientException` and leaves all three where they
//! > stood.
//!
//! # What this suite adds
//!
//! `managed_scaling_wiring_tracks_its_target.rs` drives the same rule over the SMALLEST group
//! Amazon EC2 Auto Scaling accepts. This one drives it over the estate a client really builds:
//! a VPC and a private subnet created through Amazon EC2's own API, a launch template created
//! through it too, a group placed in that subnet whose size range leaves room for hosts it is
//! not allowed to launch, with scaling processes SUSPENDED through Amazon EC2 Auto Scaling's own
//! API — a group that holds no host at all and can never acquire one, which is what a client
//! calibrating managed scaling starts from. The rows differ along what the rule generalises
//! over: which scaling processes the group has suspended, how much room its size range leaves,
//! whether the provider names the group by the ARN that service minted or by its short name, the
//! target capacity it is created with, the in-range value an update moves it to, the values
//! outside the range the refusal is read with, and the value the repair after the refusal moves
//! it to.
//!
//! Every wait here ends on the CONDITION a client polls for, never on a span of the clock.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    associate_capacity_providers, auto_scaling, auto_scaling_group_arn, cloudwatch, create_cluster,
    describe_cluster_attachments, ec2_element, ec2_form, emulator_with_ec2_and_cloudwatch, list,
    ok, poll_until, refusal, string, xml_element, xml_elements, SIGNED_REGION,
};
use crate::managed_scaling_wiring_tracks_its_target::{
    alarm_dimensions, expected_dimensions, provider_view, reported_policy, scale_out_alarm, tracks,
};

/// What the managed policy and its alarm ARE, spelled out here rather than imported from the
/// implementation, so a wrong constant in the implementation cannot make a row pass.
const TARGET_TRACKING: &str = "TargetTrackingScaling";
const METRIC_NAMESPACE: &str = "AWS/ECS/ManagedScaling";
const METRIC_NAME: &str = "CapacityProviderReservation";

/// `CapacityProvider$updateStatus` an applied update settles in.
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The error code and the sentence a `targetCapacity` outside the published range is refused
/// with: AWS's fixed text, which states the bounds and nothing from the request.
const CLIENT_EXCEPTION: &str = "ClientException";
const TARGET_CAPACITY_MESSAGE: &str =
    "The managed scaling target capacity value is invalid. Specify an integer greater than 0 \
     and less than or equal to 100 and try again.";

/// The details the attachment of a managed scaling plan carries: which provider it was
/// provisioned for, and the plan Amazon EC2 Auto Scaling holds for it.
const PROVIDER_DETAIL: &str = "capacityProviderName";
const PLAN_DETAIL: &str = "scalingPlanName";

/// The image and the instance type the row's launch template states. The groups below hold no
/// instance of their own, so what matters is that the template states each at all — a group is
/// refused a version no instance could be launched from. The id is one of the long form Amazon
/// EC2 issues, since a template is refused an image id that service could never have minted.
const IMAGE_ID: &str = "ami-00000000000000002";
const INSTANCE_TYPE: &str = "t3.micro";

/// How many times a row looks again at a wiring that must NOT have moved after a refusal.
const QUIET_LOOKS: usize = 6;

/// One row: the estate it builds, which processes its group has suspended, and the target
/// capacities it drives the provider through.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    group: &'static str,
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    /// The scaling processes the caller suspended on the group, from the set
    /// `SuspendProcesses` publishes for `ScalingProcessQuery$ScalingProcesses` ("Launch",
    /// "Terminate", "AddToLoadBalancer", "AlarmNotification", "AZRebalance",
    /// "HealthCheck", "InstanceRefresh", "ReplaceUnhealthy", "ScheduledActions").
    suspended: &'static [&'static str],
    /// The largest capacity the group may hold while holding none.
    max_size: &'static str,
    /// Whether the provider names its group by the ARN Amazon EC2 Auto Scaling minted for it, or
    /// by the short name the caller gave it.
    by_arn: bool,
    /// `managedScaling.targetCapacity` the provider is created with.
    created_with: i64,
    /// The in-range value an update moves the target capacity to.
    retarget_to: i64,
    /// The values outside the published range, each of which must be refused and change nothing.
    outside: &'static [i64],
    /// The in-range value the repair after the refusals moves it to.
    repair_to: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "a group that may hold hosts but may not launch them, named by its ARN",
        cluster: "msquietcluster",
        provider: "msquietprovider",
        group: "msquiet-asg",
        vpc_cidr: "10.61.0.0/16",
        subnet_cidr: "10.61.1.0/24",
        suspended: &["Launch"],
        max_size: "4",
        by_arn: true,
        created_with: 100,
        retarget_to: 80,
        // One step past the top of the published range.
        outside: &[101],
        repair_to: 90,
    },
    Row {
        case: "a group with every move suspended and no room at all, named by its short name",
        cluster: "msquietfloorcluster",
        provider: "msquietfloorprovider",
        group: "msquiet-floor-asg",
        vpc_cidr: "10.62.0.0/16",
        subnet_cidr: "10.62.1.0/24",
        suspended: &["Launch", "Terminate", "AlarmNotification"],
        max_size: "0",
        by_arn: false,
        created_with: 1,
        retarget_to: 100,
        // The far side of the bottom of the range, and well past its top.
        outside: &[0, 1000],
        repair_to: 37,
    },
];

/// Create the row's VPC and private subnet through Amazon EC2's own API, answering the subnet id
/// the group is placed in.
async fn network(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", row.vpc_cidr)], case).await,
        "vpcId",
        case,
    );
    let zone = format!("{SIGNED_REGION}a");
    let created = ec2_form(
        router,
        "CreateSubnet",
        &[
            ("VpcId", vpc.as_str()),
            ("CidrBlock", row.subnet_cidr),
            ("AvailabilityZone", zone.as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&created, "subnetId", case)
}

/// Build the row's Auto Scaling group: a launch template through Amazon EC2's own API, the group
/// in the row's subnet at zero capacity through Amazon EC2 Auto Scaling's own API, and the
/// suspension of the row's scaling processes through that same API. Answers the ARN that service
/// minted for the group.
async fn group_that_launches_nothing(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let subnet = network(router, row).await;
    let template = format!("{}-lt", row.group);
    ec2_form(
        router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
        case,
    )
    .await;
    auto_scaling(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", row.group),
            ("LaunchTemplate.LaunchTemplateName", template.as_str()),
            ("MinSize", "0"),
            ("MaxSize", row.max_size),
            ("DesiredCapacity", "0"),
            ("VPCZoneIdentifier", subnet.as_str()),
        ],
        case,
    )
    .await;
    let mut suspend: Vec<(String, &str)> = vec![("AutoScalingGroupName".to_string(), row.group)];
    for (index, process) in row.suspended.iter().enumerate() {
        suspend.push((format!("ScalingProcesses.member.{}", index + 1), process));
    }
    let borrowed: Vec<(&str, &str)> = suspend
        .iter()
        .map(|(name, value)| (name.as_str(), *value))
        .collect();
    auto_scaling(router, "SuspendProcesses", &borrowed, case).await;

    // The group really is the one the row describes: it reports every process the caller
    // suspended, and it holds no instance at all.
    let described = auto_scaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", row.group)],
        case,
    )
    .await;
    let suspended = xml_elements(&described, "ProcessName");
    for process in row.suspended {
        assert!(
            suspended.iter().any(|reported| reported == process),
            "case {case:?}: expected {process} to be suspended on {}, got {suspended:?} in \
             {described}",
            row.group
        );
    }
    assert_eq!(
        xml_element(&described, "InstanceId"),
        None,
        "case {case:?}: expected a group at zero capacity to hold no instance, got {described}"
    );
    auto_scaling_group_arn(router, row.group, case).await
}

/// Assert that the whole wiring — the policy and the alarm it is driven by — states `target`,
/// and answer the policy's name together with the alarms it reports.
async fn assert_wiring_tracks(
    router: &MultiServiceRouter,
    row: &Row,
    target: f64,
    what: &str,
) -> (String, Vec<String>) {
    let case = row.case;
    let reported = poll_until(
        case,
        &format!("the managed policy on {} to track {target} {what}", row.group),
        || reported_policy(router, row.group, case),
        |reported| tracks(reported, target),
    )
    .await;
    assert_eq!(
        reported["PolicyType"],
        json!(TARGET_TRACKING),
        "case {case:?} ({what}): the policy Amazon ECS manages tracks a target, got {reported}"
    );
    assert_eq!(
        (
            reported["Namespace"].as_str().unwrap_or_default(),
            reported["MetricName"].as_str().unwrap_or_default(),
        ),
        (METRIC_NAMESPACE, METRIC_NAME),
        "case {case:?} ({what}): expected the managed-scaling series, got {reported}"
    );
    let dimensions: Vec<(String, String)> = list(&reported, "Dimensions", case)
        .into_iter()
        .map(|dimension| {
            (
                string(&dimension, "Name", case),
                string(&dimension, "Value", case),
            )
        })
        .collect();
    assert_eq!(
        dimensions,
        expected_dimensions(row.provider, row.cluster),
        "case {case:?} ({what}): expected the series of this (provider, cluster) pair, got \
         {reported}"
    );

    let alarms: Vec<String> = list(&reported, "Alarms", case)
        .into_iter()
        .map(|name| {
            name.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an alarm name, got {name}"))
                .to_string()
        })
        .collect();
    let alarm = scale_out_alarm(router, &alarms, case).await;
    assert_eq!(
        alarm["Threshold"].as_f64(),
        Some(target),
        "case {case:?} ({what}): expected the scale-out alarm to grade the series against \
         {target}, got {alarm}"
    );
    assert_eq!(
        (
            alarm["Namespace"].as_str().unwrap_or_default(),
            alarm["MetricName"].as_str().unwrap_or_default(),
        ),
        (METRIC_NAMESPACE, METRIC_NAME),
        "case {case:?} ({what}): expected the alarm over the managed-scaling series, got {alarm}"
    );
    assert_eq!(
        alarm_dimensions(&alarm, case),
        expected_dimensions(row.provider, row.cluster),
        "case {case:?} ({what}): expected the alarm over this pair's series, got {alarm}"
    );
    (string(&reported, "PolicyName", case), alarms)
}

/// The detail `name` of the cluster attachment that names `provider`, as the cluster reports it.
fn attached_plan(cluster: &Value, provider: &str, case: &str) -> Option<String> {
    list(cluster, "attachments", case).into_iter().find_map(|attachment| {
        let details: Vec<(String, String)> = list(&attachment, "details", case)
            .into_iter()
            .map(|detail| (string(&detail, "name", case), string(&detail, "value", case)))
            .collect();
        let names_provider = details
            .iter()
            .any(|(name, value)| name == PROVIDER_DETAIL && value == provider);
        if !names_provider {
            return None;
        }
        details
            .iter()
            .find(|(name, _)| name == PLAN_DETAIL)
            .map(|(_, value)| value.clone())
    })
}

/// Drive one in-range update and wait for the provider to settle on it.
async fn retarget(router: &MultiServiceRouter, row: &Row, target: i64) {
    let case = row.case;
    ok(
        router,
        "UpdateCapacityProvider",
        json!({
            "name": row.provider,
            "autoScalingGroupProvider": {
                "managedScaling": { "status": "ENABLED", "targetCapacity": target },
            },
        }),
        case,
    )
    .await;
    let settled = poll_until(
        case,
        &format!("the provider to settle at {target}"),
        || provider_view(router, row.provider, case),
        |provider| provider["updateStatus"] == json!(UPDATE_COMPLETE),
    )
    .await;
    assert_eq!(
        settled["autoScalingGroupProvider"]["managedScaling"]["targetCapacity"],
        json!(target),
        "case {case:?}: expected the applied update's target capacity, got {settled}"
    );
}

/// THE RULE: a provider over a group that holds no host and may launch none is wired into the
/// managed-scaling policy and alarm all the same, that wiring tracks the provider's target
/// capacity, and a target capacity outside the published range is refused and moves none of it.
#[tokio::test]
async fn a_group_that_launches_nothing_is_still_wired_into_the_managed_scaling_policy() {
    let router = emulator_with_ec2_and_cloudwatch();

    for row in ROWS {
        let case = row.case;
        let group_arn = group_that_launches_nothing(&router, row).await;
        create_cluster(&router, row.cluster, case).await;

        let reference = if row.by_arn {
            group_arn.clone()
        } else {
            row.group.to_string()
        };
        ok(
            &router,
            "CreateCapacityProvider",
            json!({
                "name": row.provider,
                "autoScalingGroupProvider": {
                    "autoScalingGroupArn": reference,
                    "managedScaling": {
                        "status": "ENABLED",
                        "targetCapacity": row.created_with,
                    },
                    "managedTerminationProtection": "DISABLED",
                },
            }),
            case,
        )
        .await;
        associate_capacity_providers(&router, row.cluster, &[row.provider], case).await;

        // The wiring the association brings into being tracks the provider's own target, and the
        // cluster reports the plan Amazon ECS provisioned for the provider as its own attachment.
        #[allow(clippy::cast_precision_loss)]
        let created = row.created_with as f64;
        let (plan, alarms) = assert_wiring_tracks(&router, row, created, "as created").await;
        let cluster = describe_cluster_attachments(&router, row.cluster, case).await;
        assert_eq!(
            attached_plan(&cluster, row.provider, case),
            Some(plan.clone()),
            "case {case:?}: expected the cluster to attach the plan Amazon EC2 Auto Scaling \
             reports for {}, got {cluster}",
            row.provider
        );

        // An in-range update moves provider, policy and alarm together.
        retarget(&router, row, row.retarget_to).await;
        #[allow(clippy::cast_precision_loss)]
        let retargeted = row.retarget_to as f64;
        let (retargeted_plan, retargeted_alarms) =
            assert_wiring_tracks(&router, row, retargeted, "after the update").await;
        assert_eq!(
            (retargeted_plan.as_str(), &retargeted_alarms),
            (plan.as_str(), &alarms),
            "case {case:?}: expected the same plan and alarms to be re-targeted rather than \
             replaced"
        );

        // A target capacity OUTSIDE the published range is refused, and moves nothing: not the
        // provider, not the policy, not the alarm.
        for outside in row.outside {
            let (code, message) = refusal(
                &router,
                "UpdateCapacityProvider",
                json!({
                    "name": row.provider,
                    "autoScalingGroupProvider": {
                        "managedScaling": { "status": "ENABLED", "targetCapacity": outside },
                    },
                }),
                case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (CLIENT_EXCEPTION, TARGET_CAPACITY_MESSAGE),
                "case {case:?}: expected {outside} to be refused with the range sentence"
            );
            for look in 0..QUIET_LOOKS {
                let held = provider_view(&router, row.provider, case).await;
                assert_eq!(
                    held["autoScalingGroupProvider"]["managedScaling"]["targetCapacity"],
                    json!(row.retarget_to),
                    "case {case:?}: look {look} after refusing {outside}: expected the provider \
                     to hold its previous target capacity, got {held}"
                );
                assert_eq!(
                    held["updateStatus"],
                    json!(UPDATE_COMPLETE),
                    "case {case:?}: look {look} after refusing {outside}: a refused update \
                     leaves the last applied one's status, got {held}"
                );
                let reported = reported_policy(&router, row.group, case).await;
                assert!(
                    tracks(&reported, retargeted),
                    "case {case:?}: look {look} after refusing {outside}: expected the policy to \
                     still track {retargeted}, got {reported}"
                );
                let alarm = scale_out_alarm(&router, &alarms, case).await;
                assert_eq!(
                    alarm["Threshold"].as_f64(),
                    Some(retargeted),
                    "case {case:?}: look {look} after refusing {outside}: expected the alarm to \
                     still grade against {retargeted}, got {alarm}"
                );
                tokio::time::sleep(crate::ecs_wire::POLL_INTERVAL).await;
            }
        }

        // And the wiring the refusals left standing is still the wiring a later in-range update
        // moves — the group having launched nothing throughout.
        retarget(&router, row, row.repair_to).await;
        #[allow(clippy::cast_precision_loss)]
        let repaired = row.repair_to as f64;
        let (repaired_plan, repaired_alarms) =
            assert_wiring_tracks(&router, row, repaired, "after the repair").await;
        assert_eq!(
            (repaired_plan.as_str(), &repaired_alarms),
            (plan.as_str(), &alarms),
            "case {case:?}: expected the same plan and alarms to be re-targeted rather than \
             replaced"
        );
        let described = auto_scaling(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", row.group)],
            case,
        )
        .await;
        assert_eq!(
            xml_element(&described, "InstanceId"),
            None,
            "case {case:?}: expected the group to have launched nothing throughout, got \
             {described}"
        );

        // The alarm the policy is driven by is resolvable on its own, by the name the policy
        // reports — the read a client makes to graph or alarm on the reservation.
        let resolved = cloudwatch(
            &router,
            "DescribeAlarms",
            json!({ "AlarmNames": alarms.clone() }),
        )
        .await;
        assert_eq!(
            list(&resolved, "MetricAlarms", case).len(),
            alarms.len(),
            "case {case:?}: expected every alarm the policy reports to resolve, got {resolved}"
        );
    }
}
