// SPDX-License-Identifier: CC0-1.0

//! The managed-scaling WIRING Amazon ECS owns for a capacity provider, read through the three
//! services that hold its parts — over one engine, with Amazon EC2 Auto Scaling and CloudWatch
//! mounted beside this service ([`crate::ecs_wire::emulator_with_ec2_and_cloudwatch`]).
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
//! > `CapacityProviderReservation` series of that `(provider, cluster)` pair, whose target
//! > value AND whose scale-out alarm's threshold are the provider's own `targetCapacity`.** An
//! > update inside the published range moves provider, policy and alarm together; one OUTSIDE
//! > it is refused with `ClientException` and leaves all three exactly where they stood — and
//! > leaves them there, since nothing the clock owes afterwards moves them either.
//!
//! # What this suite adds
//!
//! The three services agree over one engine here, at the crate level: Amazon ECS decides the
//! policy, Amazon EC2 Auto Scaling owns the group and reports the policy through
//! `DescribePolicies`, and CloudWatch owns the alarm `DescribeAlarms` resolves. What no suite
//! pinned before is the AFTERMATH of a refusal: a `targetCapacity` outside the range leaves the
//! provider, the policy and the alarm unmoved over a WINDOW of repeated reads — not merely at
//! the next read — and the wiring is still re-targetable afterwards.
//!
//! The rows differ along what the rule generalises over: the target capacity the provider is
//! created with (each published bound, and the member left out so its documented default
//! stands), the in-range value an update moves it to, the values outside the range the refusal
//! is read with (each side of it, one step past and far past), and the value the repair after
//! the refusal moves it to.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    auto_scaling, cloudwatch, create_auto_scaling_group, create_cluster,
    emulator_with_ec2_and_cloudwatch, list, ok, poll_until, refusal, string, xml_element,
    xml_elements,
};

/// What the managed policy and its alarm ARE, spelled out here rather than imported from the
/// implementation, so a wrong constant in the implementation cannot make a row pass.
const TARGET_TRACKING: &str = "TargetTrackingScaling";
const METRIC_NAMESPACE: &str = "AWS/ECS/ManagedScaling";
const METRIC_NAME: &str = "CapacityProviderReservation";
const PROVIDER_DIMENSION: &str = "CapacityProviderName";
const CLUSTER_DIMENSION: &str = "ClusterName";

/// The comparison the alarm that makes the policy ADD capacity grades the metric with.
const SCALE_OUT_COMPARISON: &str = "GreaterThanThreshold";

/// `CapacityProvider$updateStatus` an applied update settles in.
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The error code and the sentence a `targetCapacity` outside the published range is refused
/// with: AWS's fixed text, which states the bounds and nothing from the request.
const CLIENT_EXCEPTION: &str = "ClientException";
const TARGET_CAPACITY_MESSAGE: &str =
    "The managed scaling target capacity value is invalid. Specify an integer greater than 0 \
     and less than or equal to 100 and try again.";

/// How many times a row looks again at a wiring that must NOT have moved. Together with the
/// shared poll interval a window past the span an applied update takes, so an unmoved target is
/// one that held rather than one read before anything could have moved it.
const QUIET_LOOKS: usize = 12;

/// One row: the estate it builds, the target capacity the provider is created with, the value an
/// in-range update moves it to, the values outside the published range the refusal is read with,
/// and the value the repair after those refusals moves it to.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    group: &'static str,
    /// `managedScaling.targetCapacity` as the create names it, or `None` to leave the member out
    /// so its documented default stands.
    created_with: Option<i64>,
    /// The target value the policy and the alarm must then hold.
    expected_target: f64,
    /// The in-range value an update moves the target capacity to.
    retarget_to: i64,
    /// The values outside the published range, each of which must be refused and change nothing.
    outside: &'static [i64],
    /// The in-range value the repair after the refusals moves it to.
    repair_to: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "the whole capacity reserved: the top of the published range, named",
        cluster: "mswiringfull",
        provider: "mswiringfullprovider",
        group: "mswiring-full",
        created_with: Some(100),
        expected_target: 100.0,
        retarget_to: 80,
        // One step past the top of the range, and the far side of the bottom.
        outside: &[101, 0],
        repair_to: 90,
    },
    Row {
        case: "the bottom of the published range, re-targeted to the top",
        cluster: "mswiringfloor",
        provider: "mswiringfloorprovider",
        group: "mswiring-floor",
        created_with: Some(1),
        expected_target: 1.0,
        retarget_to: 100,
        // Well past the top, and a negative utilization.
        outside: &[1000, -1],
        repair_to: 37,
    },
    Row {
        case: "no target capacity at all: the documented default stands",
        cluster: "mswiringdefault",
        provider: "mswiringdefaultprovider",
        group: "mswiring-default",
        created_with: None,
        expected_target: 100.0,
        retarget_to: 42,
        outside: &[0],
        repair_to: 1,
    },
];

/// The Amazon ECS-owned policy on `group`, as Amazon EC2 Auto Scaling reports it.
#[derive(Debug, Clone, PartialEq)]
struct Policy {
    /// The name Amazon EC2 Auto Scaling holds it under, which is the plan a cluster's
    /// attachment names.
    policy_name: String,
    policy_type: String,
    namespace: String,
    metric_name: String,
    /// The dimensions of the series it tracks, as `(name, value)` in document order.
    dimensions: Vec<(String, String)>,
    /// `TargetTrackingConfiguration$TargetValue`, as the wire spells it.
    target_value: String,
    /// The names of the CloudWatch alarms the policy reports.
    alarms: Vec<String>,
}

/// Every scaling policy Amazon EC2 Auto Scaling reports for `group`, read through that service's
/// own API.
///
/// At most ONE is expected throughout, so the read panics where the answer carries two: a second
/// policy on the group is the rule failing, and its members would otherwise be read as the first
/// one's.
async fn group_policies(router: &MultiServiceRouter, group: &str, case: &str) -> Vec<Policy> {
    let payload = auto_scaling(
        router,
        "DescribePolicies",
        &[("AutoScalingGroupName", group)],
        case,
    )
    .await;
    let names = xml_elements(&payload, "PolicyName");
    assert!(
        names.len() <= 1,
        "case {case:?}: expected at most one scaling policy on {group}, got {names:?} in \
         {payload}"
    );
    if names.is_empty() {
        return Vec::new();
    }
    // `Name`/`Value` elements appear only inside the tracked series' `Dimensions` block of this
    // answer; the policy's own name, ARN and target value carry element names of their own.
    let dimensions = xml_elements(&payload, "Name")
        .into_iter()
        .zip(xml_elements(&payload, "Value"))
        .collect();
    vec![Policy {
        policy_name: names[0].clone(),
        policy_type: xml_element(&payload, "PolicyType").unwrap_or_default(),
        namespace: xml_element(&payload, "Namespace").unwrap_or_default(),
        metric_name: xml_element(&payload, "MetricName").unwrap_or_default(),
        dimensions,
        target_value: xml_element(&payload, "TargetValue").unwrap_or_default(),
        alarms: xml_elements(&payload, "AlarmName"),
    }]
}

/// That policy as a JSON document, so the shared poll can wait on it.
pub(crate) async fn reported_policy(router: &MultiServiceRouter, group: &str, case: &str) -> Value {
    match group_policies(router, group, case).await.into_iter().next() {
        Some(policy) => json!({
            "PolicyName": policy.policy_name,
            "PolicyType": policy.policy_type,
            "Namespace": policy.namespace,
            "MetricName": policy.metric_name,
            "Dimensions": policy
                .dimensions
                .into_iter()
                .map(|(name, value)| json!({ "Name": name, "Value": value }))
                .collect::<Vec<Value>>(),
            "TargetValue": policy.target_value,
            "Alarms": policy.alarms,
        }),
        None => json!({}),
    }
}

/// Whether the policy document `reported` tracks `target`.
pub(crate) fn tracks(reported: &Value, target: f64) -> bool {
    reported["TargetValue"]
        .as_str()
        .and_then(|value| value.parse::<f64>().ok())
        == Some(target)
}

/// The one alarm among `names` that makes the policy ADD capacity: the one grading the series
/// ABOVE its threshold, read through CloudWatch's own API.
pub(crate) async fn scale_out_alarm(
    router: &MultiServiceRouter,
    names: &[String],
    case: &str,
) -> Value {
    assert!(
        !names.is_empty(),
        "case {case:?}: the policy reports no alarm at all"
    );
    let described = cloudwatch(router, "DescribeAlarms", json!({ "AlarmNames": names })).await;
    let mut above: Vec<Value> = list(&described, "MetricAlarms", case)
        .into_iter()
        .filter(|alarm| alarm["ComparisonOperator"] == json!(SCALE_OUT_COMPARISON))
        .collect();
    assert_eq!(
        above.len(),
        1,
        "case {case:?}: expected exactly one {SCALE_OUT_COMPARISON} alarm among {names:?}, got \
         {described}"
    );
    above.remove(0)
}

/// The dimensions a CloudWatch alarm grades its series by, as `(name, value)` in the order it
/// reports them.
pub(crate) fn alarm_dimensions(alarm: &Value, case: &str) -> Vec<(String, String)> {
    list(alarm, "Dimensions", case)
        .into_iter()
        .map(|dimension| {
            (
                string(&dimension, "Name", case),
                string(&dimension, "Value", case),
            )
        })
        .collect()
}

/// The series the wiring of `provider` in `cluster` must be over, as the pair of dimensions the
/// metric is counted by.
pub(crate) fn expected_dimensions(provider: &str, cluster: &str) -> Vec<(String, String)> {
    vec![
        (PROVIDER_DIMENSION.to_string(), provider.to_string()),
        (CLUSTER_DIMENSION.to_string(), cluster.to_string()),
    ]
}

/// The capacity provider as `DescribeCapacityProviders` reports it.
pub(crate) async fn provider_view(router: &MultiServiceRouter, provider: &str, case: &str) -> Value {
    let described = ok(
        router,
        "DescribeCapacityProviders",
        json!({ "capacityProviders": [provider] }),
        case,
    )
    .await;
    list(&described, "capacityProviders", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the provider back, got {described}"))
}

/// Assert that the whole wiring — the policy and the alarm it is driven by — states `target`,
/// and answer the alarms the policy reports.
async fn assert_wiring_tracks(
    router: &MultiServiceRouter,
    row: &Row,
    target: f64,
    what: &str,
) -> Vec<String> {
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
    alarms
}

/// THE RULE: the wiring Amazon ECS owns for a managed-scaling provider tracks that provider's
/// target capacity — and a target capacity outside the published range is refused and moves
/// none of it.
#[tokio::test]
async fn the_managed_scaling_wiring_tracks_its_target_and_refuses_one_outside_the_range() {
    let router = emulator_with_ec2_and_cloudwatch();

    for row in ROWS {
        let case = row.case;
        create_auto_scaling_group(&router, row.group, case).await;
        create_cluster(&router, row.cluster, case).await;

        let mut scaling = json!({ "status": "ENABLED" });
        if let Some(target) = row.created_with {
            scaling["targetCapacity"] = json!(target);
        }
        ok(
            &router,
            "CreateCapacityProvider",
            json!({
                "name": row.provider,
                "autoScalingGroupProvider": {
                    "autoScalingGroupArn": row.group,
                    "managedScaling": scaling,
                    "managedTerminationProtection": "DISABLED",
                },
            }),
            case,
        )
        .await;

        // The series is counted per capacity provider PER CLUSTER, so a provider that reserves
        // capacity for no cluster has no series to track and no policy.
        let before = group_policies(&router, row.group, case).await;
        assert!(
            before.is_empty(),
            "case {case:?}: a provider associated with no cluster has no series to track, got \
             {before:?}"
        );

        ok(
            &router,
            "PutClusterCapacityProviders",
            json!({
                "cluster": row.cluster,
                "capacityProviders": [row.provider],
                "defaultCapacityProviderStrategy": [],
            }),
            case,
        )
        .await;

        // The wiring the association brings into being tracks the provider's own target.
        assert_wiring_tracks(&router, row, row.expected_target, "as created").await;

        // An in-range update moves provider, policy and alarm together.
        ok(
            &router,
            "UpdateCapacityProvider",
            json!({
                "name": row.provider,
                "autoScalingGroupProvider": {
                    "managedScaling": { "status": "ENABLED", "targetCapacity": row.retarget_to },
                },
            }),
            case,
        )
        .await;
        let settled = poll_until(
            case,
            &format!("the provider to settle at {}", row.retarget_to),
            || provider_view(&router, row.provider, case),
            |provider| provider["updateStatus"] == json!(UPDATE_COMPLETE),
        )
        .await;
        assert_eq!(
            settled["autoScalingGroupProvider"]["managedScaling"]["targetCapacity"],
            json!(row.retarget_to),
            "case {case:?}: expected the applied update's target capacity, got {settled}"
        );
        #[allow(clippy::cast_precision_loss)]
        let retargeted = row.retarget_to as f64;
        let alarms = assert_wiring_tracks(&router, row, retargeted, "after the update").await;

        // A target capacity OUTSIDE the published range is refused, and moves nothing: not the
        // provider, not the policy, not the alarm — and not later either.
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
        // moves.
        ok(
            &router,
            "UpdateCapacityProvider",
            json!({
                "name": row.provider,
                "autoScalingGroupProvider": {
                    "managedScaling": { "status": "ENABLED", "targetCapacity": row.repair_to },
                },
            }),
            case,
        )
        .await;
        #[allow(clippy::cast_precision_loss)]
        let repaired = row.repair_to as f64;
        let repaired_alarms =
            assert_wiring_tracks(&router, row, repaired, "after the repair").await;
        assert_eq!(
            repaired_alarms, alarms,
            "case {case:?}: expected the same alarms to be re-targeted rather than replaced"
        );
    }
}
