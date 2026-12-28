// SPDX-License-Identifier: CC0-1.0

//! What a group does about a member a caller STOPPED through Amazon EC2's own API.
//!
//! RULE under test: a member of an Auto Scaling group contributes its unit of the group's
//! capacity only while Amazon EC2 is RUNNING it, so the group's EC2 health check condemns a
//! member Amazon EC2 holds in any other state — the sentence the check records says so itself,
//! "an EC2 health check indicating it has been terminated or stopped" — reports it `Unhealthy`,
//! takes it out of the group and launches a replacement for the capacity it was providing, at
//! the capacity the group was already configured for. A member Amazon EC2 is still bringing up
//! is not condemned: `pending` is the transient state of a launch in flight, which ends in
//! `running` on Amazon EC2's own clock.
//!
//! The rows span what the rule generalises over: HOW MANY of a group's members were stopped
//! (the whole of a one-member group, and one of two, where the member still running stays in
//! service), and WHICH out-of-band call took the member out of `running` — a stop and a
//! terminate, which the check reaches the same verdict about.
//!
//! Both services are mounted on ONE engine and driven over their own wire protocols — awsQuery
//! for Auto Scaling, ec2Query for Amazon EC2 — so every assertion is made where a client makes
//! it. Every wait looks again until the condition holds, never for a fixed span, and nothing
//! here asserts on the wall clock.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_launch_template, ec2_query, emulator, list_members, p, query, seed_subnets,
    tag_value, SeededSubnet,
};

/// The `LifecycleState` a member in service is reported in, and the two `HealthStatus` values a
/// member is reported with.
const IN_SERVICE: &str = "InService";
const HEALTHY: &str = "Healthy";

/// How long a case keeps looking for a condition the clock owes before calling it a failure —
/// generous on purpose, many times the spans this service moves an instance over, because what
/// is asserted is that the condition is reached at all, never how fast the host runs.
const POLL_BUDGET: Duration = Duration::from_secs(120);

/// How often it looks again while it waits.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The sentence the activity taking a member out of service carries when the check that
/// condemned it read the member's Amazon EC2 state, and the sentence the activity launching its
/// replacement carries.
///
/// Written out here rather than read from the crate: the activity log is what a client reads
/// the reason off, so the assertion states the wording itself.
const TAKEN_OUT_BY_EC2_CHECK: &str = "an instance was taken out of service in response to an \
                                      EC2 health check indicating it has been terminated or \
                                      stopped";

/// Which out-of-band call takes a member out of `running`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutOfBand {
    /// `ec2:StopInstances`, which leaves the instance `stopping` and then `stopped`.
    Stop,
    /// `ec2:TerminateInstances`, which leaves it `shutting-down` and then `terminated`.
    Terminate,
}

impl OutOfBand {
    /// The Amazon EC2 action a case makes.
    fn action(self) -> &'static str {
        match self {
            Self::Stop => "StopInstances",
            Self::Terminate => "TerminateInstances",
        }
    }
}

/// One row: how many members the group holds, how many of them are taken out of `running`, and
/// which call does it.
struct Row {
    case: &'static str,
    capacity: usize,
    taken: usize,
    out_of_band: OutOfBand,
}

const ROWS: &[Row] = &[
    Row {
        case: "the one member of a one-member group, stopped",
        capacity: 1,
        taken: 1,
        out_of_band: OutOfBand::Stop,
    },
    Row {
        case: "one of two members, stopped",
        capacity: 2,
        taken: 1,
        out_of_band: OutOfBand::Stop,
    },
    Row {
        case: "the one member of a one-member group, terminated",
        capacity: 1,
        taken: 1,
        out_of_band: OutOfBand::Terminate,
    },
];

/// One member of a group, as a client reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Member {
    instance_id: String,
    lifecycle_state: String,
    health_status: String,
}

/// Read one group's members back over the awsQuery wire, where a client reads them.
async fn members(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Member> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups for {name:?} expected 200, got {status}: {body}"
    );
    list_members(&body, "Instances")
        .into_iter()
        .map(|member| Member {
            instance_id: tag_value(member, "InstanceId"),
            lifecycle_state: tag_value(member, "LifecycleState"),
            health_status: tag_value(member, "HealthStatus"),
        })
        .collect()
}

/// The ids of the members a group reports in service, sorted.
fn in_service(held: &[Member]) -> Vec<String> {
    let mut ids: Vec<String> = held
        .iter()
        .filter(|member| member.lifecycle_state == IN_SERVICE)
        .map(|member| member.instance_id.clone())
        .collect();
    ids.sort();
    ids
}

/// Create one group over the awsQuery wire: `capacity` members placed over `subnets`, checked
/// against their Amazon EC2 state with no grace period holding a verdict off.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    template: &str,
    subnets: &[SeededSubnet],
    capacity: usize,
) {
    let placement: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", template),
        p("MinSize", "0"),
        p("MaxSize", (capacity + 1).to_string()),
        p("DesiredCapacity", capacity.to_string()),
        p("VPCZoneIdentifier", placement.join(",")),
        p("HealthCheckType", "EC2"),
        p("HealthCheckGracePeriod", "0"),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup for {name:?} expected 200, got {status}: {body}"
    );
}

/// Look again until the group reports exactly `capacity` members in service, and answer their
/// ids sorted: the steady state every case starts from.
async fn settled_members(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    capacity: usize,
) -> Vec<String> {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let held = members(router, case, name).await;
        let settled = held.len() == capacity && in_service(&held).len() == capacity;
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected {name:?} to settle on {capacity} member(s) in \
                 {IN_SERVICE}, got {held:?}"
            );
            return in_service(&held);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Take `instance_ids` out of `running` through Amazon EC2's OWN API — out of band, as far as
/// the group holding them is concerned.
async fn out_of_band(
    router: &MultiServiceRouter,
    case: &str,
    call: OutOfBand,
    instance_ids: &[String],
) {
    let params: Vec<(String, String)> = instance_ids
        .iter()
        .enumerate()
        .map(|(index, instance_id)| p(&format!("InstanceId.{}", index + 1), instance_id.clone()))
        .collect();
    let (status, body) = ec2_query(router, call.action(), &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {} for {instance_ids:?} expected 200, got {status}: {body}",
        call.action()
    );
}

/// The causes of the group's scaling activities that state `sentence`.
async fn activities_stating(router: &MultiServiceRouter, name: &str, sentence: &str) -> usize {
    crate::support::activity_causes(router, name)
        .await
        .iter()
        .filter(|cause| cause.contains(sentence))
        .count()
}

/// RULE: a member Amazon EC2 no longer RUNS — stopped out of band as much as terminated — is
/// condemned by the group's health check, taken out and replaced, while a member Amazon EC2
/// still runs stays in service under the id it already had.
#[tokio::test]
async fn a_member_amazon_ec2_no_longer_runs_is_replaced() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator();
        let subnets = seed_subnets(&engine, 2);
        let template = format!("lt-out-of-band-{index}");
        create_launch_template(&router, &template).await;

        let name = format!("asg-out-of-band-{index}");
        create_group(&router, case, &name, &template, &subnets, row.capacity).await;
        let original = settled_members(&router, case, &name, row.capacity).await;

        let taken: Vec<String> = original.iter().take(row.taken).cloned().collect();
        let untouched: Vec<String> = original.iter().skip(row.taken).cloned().collect();
        out_of_band(&router, case, row.out_of_band, &taken).await;

        // The group converges back on the capacity it was configured for, over members none of
        // which is one the caller took out of `running`.
        let deadline = Instant::now() + POLL_BUDGET;
        let serving = loop {
            let held = members(&router, case, &name).await;
            let serving = in_service(&held);
            let replaced = held.len() == row.capacity
                && serving.len() == row.capacity
                && serving.iter().all(|id| !taken.contains(id));
            if replaced || Instant::now() >= deadline {
                assert!(
                    replaced,
                    "case {case:?}: expected {name:?} to hold {} member(s) in {IN_SERVICE}, none \
                     of {taken:?}, got {held:?}",
                    row.capacity
                );
                break serving;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        };

        // The member Amazon EC2 still runs is one of them, under the id it already had.
        for instance_id in &untouched {
            assert!(
                serving.contains(instance_id),
                "case {case:?}: expected the member Amazon EC2 still runs ({instance_id}) to \
                 stay in {IN_SERVICE}, got {serving:?}"
            );
        }
        // And the replacements are reported healthy: the check that condemned the member it
        // replaced says nothing about an instance Amazon EC2 runs.
        let held = members(&router, case, &name).await;
        assert_eq!(
            held.iter()
                .filter(|member| member.lifecycle_state == IN_SERVICE
                    && member.health_status == HEALTHY)
                .count(),
            row.capacity,
            "case {case:?}: expected every member of {name:?} to be {IN_SERVICE} and {HEALTHY}, \
             got {held:?}"
        );
        // The sizes the group was created with are unchanged: the replacement restores the
        // capacity rather than changing it.
        let (status, body) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        assert_eq!(
            (
                tag_value(&body, "MinSize"),
                tag_value(&body, "DesiredCapacity"),
                tag_value(&body, "MaxSize")
            ),
            (
                "0".to_string(),
                row.capacity.to_string(),
                (row.capacity + 1).to_string()
            ),
            "case {case:?}: expected {name:?} to keep the sizes it was created with, got {body}"
        );
        // One termination recorded per member the check condemned, under the check's own
        // sentence.
        let taken_out = activities_stating(&router, &name, TAKEN_OUT_BY_EC2_CHECK).await;
        assert_eq!(
            taken_out, row.taken,
            "case {case:?}: expected {} termination(s) under {TAKEN_OUT_BY_EC2_CHECK:?}, got {:?}",
            row.taken,
            crate::support::activity_causes(&router, &name).await
        );
    }
}
