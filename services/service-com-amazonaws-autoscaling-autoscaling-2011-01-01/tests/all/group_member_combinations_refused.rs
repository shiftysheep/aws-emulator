// SPDX-License-Identifier: CC0-1.0

//! The combinations of group-configuration members Amazon EC2 Auto Scaling will not store,
//! taken against `CreateAutoScalingGroup` and `UpdateAutoScalingGroup` alike.
//!
//! The rules under test:
//!
//! 1. A Capacity Reservation specification that states a preference launching into no
//!    Capacity Reservation the request itself names — `none` ("Auto Scaling will not launch
//!    instances into a Capacity Reservation") or `default` ("Auto Scaling uses the Capacity
//!    Reservation preference from your launch template or an open Capacity Reservation") —
//!    may not also name a `CapacityReservationTarget`
//!    (`smithy_query(query="shape",shape="CapacityReservationSpecification")`: "if you
//!    specify `open` or `none` for `CapacityReservationPreference`, do not specify a
//!    `CapacityReservationTarget`"). The refused create leaves no group and the refused
//!    update leaves the stored specification exactly as it was. And a target names ONE
//!    reservation: a target carrying more than one `CapacityReservationIds` entry, more than one
//!    `CapacityReservationResourceGroupArns` entry, or one of each names no single destination
//!    and is refused the same way.
//! 2. `SpotInstancePools` is "valid only when the `SpotAllocationStrategy` is `lowest-price`"
//!    (`InstancesDistribution$SpotInstancePools`), so a pool count beside any other published
//!    strategy is refused.
//! 3. "If you specify a value for `WeightedCapacity` for one instance type, you must specify a
//!    value for `WeightedCapacity` for all of them"
//!    (`LaunchTemplateOverrides$WeightedCapacity`), so a partially weighted override list is
//!    refused.
//! 4. An `InstanceLifecyclePolicy` whose `TerminateHookAbandon` retention trigger is `retain`
//!    and the terminate lifecycle hooks of the SAME request must agree: the policy and a
//!    group's lifecycle hooks are independently mutable members, so a request that configures
//!    no terminate hook is accepted and stores the policy (the hook that lets it fire may
//!    follow in its own `PutLifecycleHook`), while a request that configures terminate hooks
//!    of which NONE can abandon a termination — none of the scale-in transition whose
//!    `DefaultResult` is `ABANDON`, the documented default for that member — contradicts
//!    itself and is refused with `InvalidQueryParameter`, leaving no group.
//!
//! Each table spans what its rule generalises over: both preferences that take no target and
//! the preferences that do, every published Spot allocation strategy, which overrides of a
//! list carry a weight, and which transition and default result the configured hooks carry.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, element_body, emulator, p, query, tag_value, xml_unescape, REGION,
    TERMINATE_TRANSITION,
};

/// The launch template every group here launches from, seeded by the shared harness.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// A second instance type for the override tables, so a weighted list has more than one
/// entry to be partial about.
const FIRST_TYPE: &str = "t3.micro";
const SECOND_TYPE: &str = "t3.small";

/// The launch transition, which a hook that abandons a LAUNCH acts on: "to create a lifecycle
/// hook for scale-out events, specify `autoscaling:EC2_INSTANCE_LAUNCHING`"
/// (`LifecycleHookSpecification$LifecycleTransition`).
const LAUNCH_TRANSITION: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";

/// The Region's first Availability Zone, from Amazon EC2's own catalog.
fn zone() -> String {
    ec2::availability_zones_in_region(REGION)
        .first()
        .expect("the Region has Availability Zones")
        .zone_name
        .clone()
}

/// The parameters of a create that is valid apart from what a row adds.
fn base_create(name: &str) -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("AvailabilityZones.member.1", zone()),
    ]
}

/// POST one action and answer the status, the error code and the message.
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String, String) {
    let (status, body) = query(router, action, &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// Whether the account holds a group of this name.
async fn group_exists(router: &MultiServiceRouter, name: &str) -> bool {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {name:?} expected 200, got {status}: {body}"
    );
    !tag_value(&body, "AutoScalingGroupName").is_empty()
}

/// The `TerminateHookAbandon` retention trigger the group reports.
async fn reported_retention_trigger(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
    );
    tag_value(&body, "TerminateHookAbandon")
}

/// The `CapacityReservationSpecification` the group reports, as the XML inside that element.
async fn reported_reservation(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
    );
    element_body(&body, "CapacityReservationSpecification")
        .unwrap_or_else(|| {
            panic!("case {case:?}: the group must report its Capacity Reservation specification, got {body}")
        })
        .to_string()
}

/// The `CapacityReservationSpecification.*` parameters of one case: the preference it states,
/// and whether it names a target.
fn reservation_params(preference: Option<&str>, target: bool) -> Vec<(String, String)> {
    let mut params = Vec::new();
    if let Some(preference) = preference {
        params.push(p(
            "CapacityReservationSpecification.CapacityReservationPreference",
            preference,
        ));
    }
    if target {
        params.push(p(
            "CapacityReservationSpecification.CapacityReservationTarget.CapacityReservationIds.member.1",
            "cr-00000000000000001",
        ));
    }
    params
}

/// The sentence a specification whose preference takes no target is refused with: all fixed
/// text.
const RESERVATION_CONFLICT: &str =
    "You can't specify CapacityReservationPreference as default or none and provide a \
     CapacityReservationTarget in the same request.";

/// One row of the Capacity Reservation table: the preference stated, whether a target is
/// named beside it, and whether the request is refused.
struct ReservationRow {
    case: &'static str,
    preference: Option<&'static str>,
    target: bool,
    refused: bool,
}

/// The preference and target rows, shared by the create and the update: the rule is about the
/// specification's own members, so the two writers of a group answer it identically.
fn reservation_rows() -> Vec<ReservationRow> {
    vec![
        ReservationRow {
            case: "none with a target",
            preference: Some("none"),
            target: true,
            refused: true,
        },
        ReservationRow {
            case: "default with a target",
            preference: Some("default"),
            target: true,
            refused: true,
        },
        ReservationRow {
            case: "none with no target",
            preference: Some("none"),
            target: false,
            refused: false,
        },
        ReservationRow {
            case: "default with no target",
            preference: Some("default"),
            target: false,
            refused: false,
        },
        ReservationRow {
            case: "a preference that launches into the target, with one",
            preference: Some("capacity-reservations-only"),
            target: true,
            refused: false,
        },
        ReservationRow {
            case: "the other targeting preference, with one",
            preference: Some("capacity-reservations-first"),
            target: true,
            refused: false,
        },
        ReservationRow {
            case: "a target with no preference stated at all",
            preference: None,
            target: true,
            refused: false,
        },
    ]
}

/// `CreateAutoScalingGroup` refuses a Capacity Reservation specification whose preference
/// takes no target and names one, and leaves no group behind.
#[tokio::test]
async fn a_create_refuses_a_capacity_reservation_target_the_preference_takes_none_of() {
    for (index, row) in reservation_rows().iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-reservation-{index}");
        let mut params = base_create(&name);
        params.extend(reservation_params(row.preference, row.target));

        let (status, code, message) = call(&router, "CreateAutoScalingGroup", &params).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message, RESERVATION_CONFLICT,
                "case {case:?}: expected {RESERVATION_CONFLICT:?}, got {message:?}"
            );
            assert!(
                !group_exists(&router, &name).await,
                "case {case:?}: the refused create must leave no group"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} with {message:?}"
        );
        assert!(
            group_exists(&router, &name).await,
            "case {case:?}: the served create must leave a group"
        );
    }
}

/// `UpdateAutoScalingGroup` answers the same rows the same way, and a refused update leaves
/// the stored specification exactly as it was.
#[tokio::test]
async fn an_update_refuses_the_same_capacity_reservation_combination() {
    for (index, row) in reservation_rows().iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-reservation-update-{index}");
        // The group starts under a preference that takes a target, so a refused update is
        // seen to leave the stored specification alone.
        let mut created = base_create(&name);
        created.extend(reservation_params(Some("capacity-reservations-only"), true));
        let (status, _, message) = call(&router, "CreateAutoScalingGroup", &created).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group must be created, got {status} with {message:?}"
        );
        let before = reported_reservation(&router, case, &name).await;

        let mut params = vec![p("AutoScalingGroupName", &name)];
        params.extend(reservation_params(row.preference, row.target));
        let (status, code, message) = call(&router, "UpdateAutoScalingGroup", &params).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the update to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message, RESERVATION_CONFLICT,
                "case {case:?}: expected {RESERVATION_CONFLICT:?}, got {message:?}"
            );
            let after = reported_reservation(&router, case, &name).await;
            assert_eq!(
                after, before,
                "case {case:?}: the refused update must leave the stored specification as it was"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be served, got {status} with {message:?}"
        );
    }
}

/// The sentence a Capacity Reservation target naming more than one reservation is refused with:
/// all fixed text, spelled as the service spells it.
const ONE_TARGET_REFUSAL: &str = "Specifying more than one target CapacityReservationIds or \
                                  CapacityReservationResoureGroupArns is not supported.";

/// The `CapacityReservationSpecification.*` parameters that name `ids` reservation ids and
/// `arns` reservation resource groups, under the preference that launches into the target.
fn target_params(ids: usize, arns: usize) -> Vec<(String, String)> {
    let mut params = vec![p(
        "CapacityReservationSpecification.CapacityReservationPreference",
        "capacity-reservations-only",
    )];
    for index in 1..=ids {
        params.push(p(
            &format!(
                "CapacityReservationSpecification.CapacityReservationTarget.\
                 CapacityReservationIds.member.{index}"
            ),
            format!("cr-0000000000000000{index}"),
        ));
    }
    for index in 1..=arns {
        params.push(p(
            &format!(
                "CapacityReservationSpecification.CapacityReservationTarget.\
                 CapacityReservationResourceGroupArns.member.{index}"
            ),
            format!("arn:aws:resource-groups:{REGION}:000000000000:group/reservations-{index}"),
        ));
    }
    params
}

/// One row of the target-cardinality table: how many reservation ids and resource group ARNs the
/// target names, and whether the request is refused.
struct TargetRow {
    case: &'static str,
    ids: usize,
    arns: usize,
    refused: bool,
}

/// The cardinality rows, shared by the create and the update: the rule is about the target's own
/// members, so the two writers of a group answer it identically.
fn target_rows() -> Vec<TargetRow> {
    vec![
        TargetRow {
            case: "one reservation id",
            ids: 1,
            arns: 0,
            refused: false,
        },
        TargetRow {
            case: "one reservation resource group",
            ids: 0,
            arns: 1,
            refused: false,
        },
        TargetRow {
            case: "two reservation ids",
            ids: 2,
            arns: 0,
            refused: true,
        },
        TargetRow {
            case: "three reservation ids",
            ids: 3,
            arns: 0,
            refused: true,
        },
        TargetRow {
            case: "two reservation resource groups",
            ids: 0,
            arns: 2,
            refused: true,
        },
        TargetRow {
            case: "one of each",
            ids: 1,
            arns: 1,
            refused: true,
        },
    ]
}

/// RULE 1b: a Capacity Reservation target names ONE reservation, so a create whose target names
/// more than one is refused and leaves no group behind.
#[tokio::test]
async fn a_create_refuses_a_target_naming_more_than_one_reservation() {
    for (index, row) in target_rows().iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-reservation-target-{index}");
        let mut params = base_create(&name);
        params.extend(target_params(row.ids, row.arns));

        let (status, code, message) = call(&router, "CreateAutoScalingGroup", &params).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message, ONE_TARGET_REFUSAL,
                "case {case:?}: expected {ONE_TARGET_REFUSAL:?}, got {message:?}"
            );
            assert!(
                !group_exists(&router, &name).await,
                "case {case:?}: the refused create must leave no group"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} with {message:?}"
        );
        assert!(
            group_exists(&router, &name).await,
            "case {case:?}: the served create must leave a group"
        );
    }
}

/// The same rows against the update, which leaves the stored specification exactly as it was.
#[tokio::test]
async fn an_update_refuses_a_target_naming_more_than_one_reservation() {
    for (index, row) in target_rows().iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-reservation-target-update-{index}");
        let mut created = base_create(&name);
        created.extend(target_params(1, 0));
        let (status, _, message) = call(&router, "CreateAutoScalingGroup", &created).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group must be created, got {status} with {message:?}"
        );
        let before = reported_reservation(&router, case, &name).await;

        let mut params = vec![p("AutoScalingGroupName", &name)];
        params.extend(target_params(row.ids, row.arns));
        let (status, code, message) = call(&router, "UpdateAutoScalingGroup", &params).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the update to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message, ONE_TARGET_REFUSAL,
                "case {case:?}: expected {ONE_TARGET_REFUSAL:?}, got {message:?}"
            );
            let after = reported_reservation(&router, case, &name).await;
            assert_eq!(
                after, before,
                "case {case:?}: the refused update must leave the stored specification as it was"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be served, got {status} with {message:?}"
        );
    }
}

/// The sentence a pool count stated beside another strategy is refused with: all fixed text.
const SPOT_POOLS_REFUSAL: &str =
    "SpotInstancePools option is only available with the lowest-price allocation strategy.";

/// A number of Spot Instance pools is stored only beside the strategy that chooses pools by
/// price, and refused beside every other published strategy.
#[tokio::test]
async fn spot_instance_pools_need_the_lowest_price_allocation_strategy() {
    // The values `InstancesDistribution$SpotAllocationStrategy` publishes
    // (`smithy_query(query="doc",shape="InstancesDistribution",member="SpotAllocationStrategy")`),
    // and whether a pool count may be stated beside each.
    let rows: &[(&str, Option<&str>, bool)] = &[
        ("the strategy the member belongs to", Some("lowest-price"), false),
        ("capacity by available Spot capacity", Some("capacity-optimized"), true),
        (
            "capacity, honouring the override order",
            Some("capacity-optimized-prioritized"),
            true,
        ),
        ("price and capacity together", Some("price-capacity-optimized"), true),
        ("no strategy stated at all", None, false),
    ];

    for (index, (case, strategy, refused)) in rows.iter().enumerate() {
        let (router, _engine) = emulator();
        let name = format!("asg-pools-{index}");
        let mut params: Vec<(String, String)> = base_create(&name)
            .into_iter()
            .filter(|(key, _)| key != "LaunchTemplate.LaunchTemplateName")
            .collect();
        params.push(p(
            "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
            LAUNCH_TEMPLATE,
        ));
        params.push(p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.InstanceType",
            FIRST_TYPE,
        ));
        params.push(p(
            "MixedInstancesPolicy.InstancesDistribution.SpotInstancePools",
            "2",
        ));
        if let Some(strategy) = strategy {
            params.push(p(
                "MixedInstancesPolicy.InstancesDistribution.SpotAllocationStrategy",
                *strategy,
            ));
        }

        let (status, code, message) = call(&router, "CreateAutoScalingGroup", &params).await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message, SPOT_POOLS_REFUSAL,
                "case {case:?}: expected {SPOT_POOLS_REFUSAL:?}, got {message:?}"
            );
            assert!(
                !group_exists(&router, &name).await,
                "case {case:?}: the refused create must leave no group"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} with {message:?}"
        );
    }
}

/// The sentence a partially weighted override list is refused with: all fixed text.
const PARTIAL_WEIGHTS_REFUSAL: &str =
    "Not all instance types have a defined WeightedCapacity. Specify missing weights, or \
     remove all weights, and try again.";

/// The `MixedInstancesPolicy.*` parameters for two overrides, each weighted or not.
fn override_params(weights: (Option<&str>, Option<&str>)) -> Vec<(String, String)> {
    let mut params = vec![p(
        "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
        LAUNCH_TEMPLATE,
    )];
    for (position, (instance_type, weight)) in
        [(FIRST_TYPE, weights.0), (SECOND_TYPE, weights.1)]
            .into_iter()
            .enumerate()
    {
        let member = position + 1;
        params.push(p(
            &format!("MixedInstancesPolicy.LaunchTemplate.Overrides.member.{member}.InstanceType"),
            instance_type,
        ));
        if let Some(weight) = weight {
            params.push(p(
                &format!(
                    "MixedInstancesPolicy.LaunchTemplate.Overrides.member.{member}.WeightedCapacity"
                ),
                weight,
            ));
        }
    }
    params
}

/// One row of the weight table: which of the two overrides carry a weight, and whether the
/// request is refused.
struct WeightRow {
    case: &'static str,
    weights: (Option<&'static str>, Option<&'static str>),
    refused: bool,
}

/// Every instance type of a mixed instances policy carries a weight, or none of them does —
/// on the create and on the update alike.
#[tokio::test]
async fn weights_are_stated_for_every_override_or_for_none() {
    let rows: &[WeightRow] = &[
        WeightRow {
            case: "every override weighted",
            weights: (Some("2"), Some("4")),
            refused: false,
        },
        WeightRow {
            case: "no override weighted",
            weights: (None, None),
            refused: false,
        },
        WeightRow {
            case: "only the first override weighted",
            weights: (Some("2"), None),
            refused: true,
        },
        WeightRow {
            case: "only the second override weighted",
            weights: (None, Some("4")),
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-weights-{index}");
        let mut params: Vec<(String, String)> = base_create(&name)
            .into_iter()
            .filter(|(key, _)| key != "LaunchTemplate.LaunchTemplateName")
            .collect();
        params.extend(override_params(row.weights));

        let (status, code, message) = call(&router, "CreateAutoScalingGroup", &params).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message, PARTIAL_WEIGHTS_REFUSAL,
                "case {case:?}: expected {PARTIAL_WEIGHTS_REFUSAL:?}, got {message:?}"
            );
            assert!(
                !group_exists(&router, &name).await,
                "case {case:?}: the refused create must leave no group"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {message:?}"
            );
        }

        // The same policy through the other writer of a group: a group created from the
        // launch template alone, then updated onto this policy.
        let updated = format!("asg-weights-update-{index}");
        let (status, _, message) = call(&router, "CreateAutoScalingGroup", &base_create(&updated))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group to update must be created, got {status} with {message:?}"
        );
        let mut params = vec![p("AutoScalingGroupName", &updated)];
        params.extend(override_params(row.weights));
        let (status, code, message) = call(&router, "UpdateAutoScalingGroup", &params).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the update to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message, PARTIAL_WEIGHTS_REFUSAL,
                "case {case:?}: expected {PARTIAL_WEIGHTS_REFUSAL:?}, got {message:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} with {message:?}"
            );
        }
    }
}

/// The sentence a retention policy with no hook that can abandon a termination is refused
/// with: all fixed text.
const RETENTION_REFUSAL: &str =
    "InstanceLifecyclePolicy requires at least one terminate lifecycle hook with default \
     result ABANDON. Configure a terminate lifecycle hook with ABANDON result, or remove \
     InstanceLifecyclePolicy and try again.";

/// One row of the retention table: the retention trigger the request states, the lifecycle
/// hooks it configures as `(transition, default result)` pairs, and whether it is refused.
struct RetentionRow {
    case: &'static str,
    trigger: Option<&'static str>,
    hooks: &'static [(&'static str, Option<&'static str>)],
    refused: bool,
}

/// A retention trigger of `retain` is refused only by the terminate lifecycle hooks the SAME
/// request configures: a request configuring none of them stores the policy, and one whose
/// terminate hooks can none of them abandon a termination contradicts itself.
#[tokio::test]
async fn a_retention_trigger_is_refused_only_by_the_hooks_of_its_own_request() {
    let rows: &[RetentionRow] = &[
        RetentionRow {
            case: "retain with no hook at all",
            trigger: Some("retain"),
            hooks: &[],
            refused: false,
        },
        RetentionRow {
            case: "retain with a terminate hook that continues",
            trigger: Some("retain"),
            hooks: &[(TERMINATE_TRANSITION, Some("CONTINUE"))],
            refused: true,
        },
        RetentionRow {
            case: "retain with a launch hook that abandons",
            trigger: Some("retain"),
            hooks: &[(LAUNCH_TRANSITION, Some("ABANDON"))],
            refused: false,
        },
        RetentionRow {
            case: "retain with a launch hook that continues",
            trigger: Some("retain"),
            hooks: &[(LAUNCH_TRANSITION, Some("CONTINUE"))],
            refused: false,
        },
        RetentionRow {
            case: "retain with a terminate hook that abandons",
            trigger: Some("retain"),
            hooks: &[(TERMINATE_TRANSITION, Some("ABANDON"))],
            refused: false,
        },
        RetentionRow {
            case: "retain with a terminate hook stating no default result",
            trigger: Some("retain"),
            hooks: &[(TERMINATE_TRANSITION, None)],
            refused: false,
        },
        RetentionRow {
            case: "retain with a continuing terminate hook beside an abandoning launch one",
            trigger: Some("retain"),
            hooks: &[
                (TERMINATE_TRANSITION, Some("CONTINUE")),
                (LAUNCH_TRANSITION, Some("ABANDON")),
            ],
            refused: true,
        },
        RetentionRow {
            case: "retain with a continuing terminate hook beside an abandoning terminate one",
            trigger: Some("retain"),
            hooks: &[
                (TERMINATE_TRANSITION, Some("CONTINUE")),
                (TERMINATE_TRANSITION, Some("ABANDON")),
            ],
            refused: false,
        },
        RetentionRow {
            case: "terminate with no hook at all",
            trigger: Some("terminate"),
            hooks: &[],
            refused: false,
        },
        RetentionRow {
            case: "terminate with a terminate hook that continues",
            trigger: Some("terminate"),
            hooks: &[(TERMINATE_TRANSITION, Some("CONTINUE"))],
            refused: false,
        },
        RetentionRow {
            case: "no retention trigger stated at all",
            trigger: None,
            hooks: &[],
            refused: false,
        },
        RetentionRow {
            case: "no retention trigger stated beside a continuing terminate hook",
            trigger: None,
            hooks: &[(TERMINATE_TRANSITION, Some("CONTINUE"))],
            refused: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let name = format!("asg-retention-{index}");
        let mut params = base_create(&name);
        if let Some(trigger) = row.trigger {
            params.push(p(
                "InstanceLifecyclePolicy.RetentionTriggers.TerminateHookAbandon",
                trigger,
            ));
        }
        for (position, (transition, default_result)) in row.hooks.iter().enumerate() {
            let member = position + 1;
            params.push(p(
                &format!("LifecycleHookSpecificationList.member.{member}.LifecycleHookName"),
                format!("hook-{member}"),
            ));
            params.push(p(
                &format!("LifecycleHookSpecificationList.member.{member}.LifecycleTransition"),
                *transition,
            ));
            if let Some(default_result) = default_result {
                params.push(p(
                    &format!("LifecycleHookSpecificationList.member.{member}.DefaultResult"),
                    *default_result,
                ));
            }
        }

        let (status, code, message) = call(&router, "CreateAutoScalingGroup", &params).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with {message:?}"
            );
            assert_eq!(
                code, "InvalidQueryParameter",
                "case {case:?}: expected the InvalidQueryParameter code, got {code:?}: \
                 {message:?}"
            );
            assert_eq!(
                message, RETENTION_REFUSAL,
                "case {case:?}: expected {RETENTION_REFUSAL:?}, got {message:?}"
            );
            assert!(
                !group_exists(&router, &name).await,
                "case {case:?}: the refused create must leave no group"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} with {message:?}"
        );
        assert!(
            group_exists(&router, &name).await,
            "case {case:?}: the served create must leave a group"
        );
        // The served create STORES what it stated: the group reports the trigger the request
        // carried, or the documented default (`terminate`) when it carried none.
        let reported = reported_retention_trigger(&router, case, &name).await;
        let expected = row.trigger.unwrap_or("terminate");
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the group to report TerminateHookAbandon {expected:?}, got \
             {reported:?}"
        );
    }
}

/// The retention policy and the terminate hook it needs in order to fire are INDEPENDENTLY
/// mutable members of one group: a group created with the policy and no hooks takes that hook
/// from a later `PutLifecycleHook`, and the policy it was created with survives the second
/// write.
#[tokio::test]
async fn a_retention_policy_takes_its_terminate_hook_from_a_later_call() {
    let (router, _engine) = emulator();
    let name = "asg-retention-attached-later";
    let mut params = base_create(name);
    params.push(p(
        "InstanceLifecyclePolicy.RetentionTriggers.TerminateHookAbandon",
        "retain",
    ));

    let (status, code, message) = call(&router, "CreateAutoScalingGroup", &params).await;
    assert_eq!(
        status, 200,
        "the create carrying only the retention policy must be served, got {status} {code:?}: \
         {message:?}"
    );
    let reported = reported_retention_trigger(&router, "attached later", name).await;
    assert_eq!(
        reported, "retain",
        "the created group must report the stated retention trigger, got {reported:?}"
    );

    // The hook the policy needs in order to fire, attached in its own call.
    let hook = "terminate-abandon";
    let (status, code, message) = call(
        &router,
        "PutLifecycleHook",
        &[
            p("AutoScalingGroupName", name),
            p("LifecycleHookName", hook),
            p("LifecycleTransition", TERMINATE_TRANSITION),
            p("DefaultResult", "ABANDON"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "PutLifecycleHook on the retaining group must be served, got {status} {code:?}: \
         {message:?}"
    );

    let (status, body) = query(
        &router,
        "DescribeLifecycleHooks",
        &[("AutoScalingGroupName", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeLifecycleHooks expected 200, got {status}: {body}"
    );
    let reported_hook = tag_value(&body, "LifecycleHookName");
    assert_eq!(
        reported_hook, hook,
        "the attached hook must be read back, got {reported_hook:?}: {body}"
    );
    let reported_result = tag_value(&body, "DefaultResult");
    assert_eq!(
        reported_result, "ABANDON",
        "the attached hook must keep its ABANDON default result, got {reported_result:?}: {body}"
    );
    let reported = reported_retention_trigger(&router, "attached later", name).await;
    assert_eq!(
        reported, "retain",
        "the retention trigger must survive the hook that was put onto the group, got \
         {reported:?}"
    );
}
