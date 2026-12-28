// SPDX-License-Identifier: CC0-1.0

//! The PROGRESS an instance refresh of a group that has a warm pool reports.
//!
//! RULE under test: an instance refresh of such a group replaces the instances of BOTH pools and
//! reports them apart — "reports progress on replacing instances in an Auto Scaling group that
//! has a warm pool. This includes separate details for instances in the warm pool and instances
//! in the Auto Scaling group (the live pool)"
//! (`smithy_query(query="shape",shape="InstanceRefreshProgressDetails")`), one half
//! "report[ing] progress on replacing instances that are in the Auto Scaling group" and the
//! other "progress on replacing instances that are in the warm pool", each with "the number of
//! instances remaining to update". The two are replaced IN ORDER — the instances serving the
//! workload first, the pool's own after — so the warm pool's progress does not begin before the
//! live pool's is complete, and a refresh that ends `Successful` reports 100 for both with
//! nothing left to update in either.
//!
//! A refresh of a group with NO warm pool has one pool and reports no `ProgressDetails` at all,
//! which is the second test here.
//!
//! The progress is backed by the replacements themselves: the pool holds the size it maintains
//! when the refresh is over, and none of the instances it then holds is one it held before —
//! which is what makes the reported 100 a replacement rather than a number.
//!
//! Every wait looks again until the condition holds, never for a fixed span, and nothing here
//! asserts on the wall clock.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_launch_template, element_body, emulator, p, query, seed_subnets, tag_value,
    tag_values,
};

/// How long a case keeps looking for a condition the clock owes before calling it a failure —
/// generous on purpose, many times the spans a refresh moves over, because what is asserted is
/// that the condition is reached at all, never how fast the host runs.
const POLL_BUDGET: Duration = Duration::from_secs(300);

/// How often it looks again while it waits.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses a refresh of this suite passes through and ends in.
const SUCCESSFUL: &str = "Successful";

/// How many instances the group serves and how many its warm pool maintains: one live instance
/// and two pooled ones, so the pool's own progress has an intermediate value to report and the
/// two pools cannot be told apart by their totals.
const LIVE_CAPACITY: usize = 1;
const POOL_SIZE: usize = 2;

/// The pool state the warm pool is put with: "sets the instance state to transition to after
/// the lifecycle actions are complete" (`PutWarmPoolType$PoolState`), whose documented default
/// this suite states outright.
const POOL_STATE: &str = "Stopped";

/// What one read of a refresh reports: its status, the percentage it reports overall, and the
/// per-pool progress under `ProgressDetails` — `None` for a refresh reporting no details at all.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Progress {
    status: String,
    percentage_complete: String,
    details: Option<PoolProgress>,
}

/// The two halves of `ProgressDetails`, as a client reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PoolProgress {
    live_percentage: String,
    live_to_update: String,
    warm_percentage: String,
    warm_to_update: String,
}

/// Read the group's one instance refresh back over the awsQuery wire.
async fn reported(router: &MultiServiceRouter, case: &str, group: &str) -> Progress {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceRefreshes for {group:?} expected 200, got {status}: {body}"
    );
    let details = element_body(&body, "ProgressDetails").map(|details| {
        let live = element_body(details, "LivePoolProgress").unwrap_or_default();
        let warm = element_body(details, "WarmPoolProgress").unwrap_or_default();
        PoolProgress {
            live_percentage: tag_value(live, "PercentageComplete"),
            live_to_update: tag_value(live, "InstancesToUpdate"),
            warm_percentage: tag_value(warm, "PercentageComplete"),
            warm_to_update: tag_value(warm, "InstancesToUpdate"),
        }
    });
    Progress {
        status: tag_value(&body, "Status"),
        percentage_complete: tag_value(&body, "PercentageComplete"),
        details,
    }
}

/// Create one group of [`LIVE_CAPACITY`] members over the awsQuery wire.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    template: &str,
    subnet: &str,
) {
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", template),
        p("MinSize", "0"),
        p("MaxSize", (LIVE_CAPACITY + POOL_SIZE).to_string()),
        p("DesiredCapacity", LIVE_CAPACITY.to_string()),
        p("VPCZoneIdentifier", subnet),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup for {name:?} expected 200, got {status}: {body}"
    );
}

/// The instances the group's warm pool holds, as `DescribeWarmPool` reports them, with the
/// lifecycle state of each.
async fn pooled(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<(String, String)> {
    let (status, body) = query(
        router,
        "DescribeWarmPool",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeWarmPool for {group:?} expected 200, got {status}: {body}"
    );
    let ids = tag_values(&body, "InstanceId");
    let states = tag_values(&body, "LifecycleState");
    ids.into_iter().zip(states).collect()
}

/// Look again until the pool holds [`POOL_SIZE`] instances in the state it maintains them in,
/// and answer their ids sorted.
async fn settled_pool(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let warmed = format!("Warmed:{POOL_STATE}");
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let held = pooled(router, case, group).await;
        let ready: Vec<String> = held
            .iter()
            .filter(|(_, state)| *state == warmed)
            .map(|(instance_id, _)| instance_id.clone())
            .collect();
        if ready.len() == POOL_SIZE {
            let mut ready = ready;
            ready.sort();
            return ready;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the warm pool of {group:?} must prepare {POOL_SIZE} instance(s) in \
             {warmed}, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the group reports [`LIVE_CAPACITY`] members in service, and answer their ids
/// sorted.
async fn settled_members(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        let in_service: Vec<String> = crate::support::list_members(&body, "Instances")
            .into_iter()
            .filter(|member| tag_value(member, "LifecycleState") == "InService")
            .map(|member| tag_value(member, "InstanceId"))
            .collect();
        if in_service.len() == LIVE_CAPACITY {
            let mut in_service = in_service;
            in_service.sort();
            return in_service;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {group:?} must settle on {LIVE_CAPACITY} member(s) in service, got \
             {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Start one instance refresh of the group and assert it was accepted.
async fn start_refresh(router: &MultiServiceRouter, case: &str, group: &str) {
    let (status, body) = query(
        router,
        "StartInstanceRefresh",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh for {group:?} expected 200, got {status}: {body}"
    );
}

/// RULE: the refresh reports both pools under `ProgressDetails`, the warm pool's progress begins
/// only once the live pool's is complete, and a `Successful` refresh reports 100 for both — over
/// a pool whose instances have all actually been replaced.
#[tokio::test]
async fn a_refresh_reports_each_pools_progress_in_order() {
    let case = "a group serving one instance beside a warm pool of two";
    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    let template = "lt-refresh-warm-pool-progress";
    create_launch_template(&router, template).await;
    let group = "asg-refresh-warm-pool-progress";
    create_group(&router, case, group, template, &subnet).await;

    let (status, body) = query(
        &router,
        "PutWarmPool",
        &[
            ("AutoScalingGroupName", group),
            ("MinSize", POOL_SIZE.to_string().as_str()),
            ("PoolState", POOL_STATE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutWarmPool for {group:?} expected 200, got {status}: {body}"
    );

    let members_before = settled_members(&router, case, group).await;
    let pooled_before = settled_pool(&router, case, group).await;

    start_refresh(&router, case, group).await;

    // Every read of the refresh while it runs, so the ORDER the two pools are replaced in is
    // read off what a polling client would have seen rather than off one final answer.
    let deadline = Instant::now() + POLL_BUDGET;
    let mut seen: Vec<Progress> = Vec::new();
    let finished = loop {
        let progress = reported(&router, case, group).await;
        if seen.last() != Some(&progress) {
            seen.push(progress.clone());
        }
        if progress.status == SUCCESSFUL {
            break progress;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the refresh of {group:?} must reach {SUCCESSFUL}, saw {seen:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    // Every observation reports both halves, and the top-level percentage is the live pool's.
    for progress in &seen {
        let details = progress.details.clone().unwrap_or_else(|| {
            panic!(
                "case {case:?}: a refresh of a group with a warm pool must report \
                 ProgressDetails, got {progress:?}"
            )
        });
        assert_eq!(
            progress.percentage_complete, details.live_percentage,
            "case {case:?}: the refresh's own percentage must be the live pool's, got {progress:?}"
        );
        // The ORDER: the warm pool's progress does not begin before the live pool is done.
        if details.warm_percentage != "0" {
            assert_eq!(
                details.live_percentage, "100",
                "case {case:?}: the warm pool's progress must not begin before the live pool is \
                 complete, got {progress:?}"
            );
        }
    }

    let details = finished
        .details
        .clone()
        .expect("the finished refresh reports its progress details");
    assert_eq!(
        (
            details.live_percentage.as_str(),
            details.warm_percentage.as_str(),
            details.live_to_update.as_str(),
            details.warm_to_update.as_str(),
        ),
        ("100", "100", "0", "0"),
        "case {case:?}: a {SUCCESSFUL} refresh must report both pools complete with nothing left \
         to update, got {finished:?}"
    );

    // And the progress is backed by the replacements: the group serves its capacity again and
    // the pool holds the size it maintains, over instances none of which it held before.
    let members_after = settled_members(&router, case, group).await;
    assert!(
        members_after
            .iter()
            .all(|instance_id| !members_before.contains(instance_id)),
        "case {case:?}: every member the refresh reported replaced must be a new instance, got \
         {members_after:?} against {members_before:?}"
    );
    let pooled_after = settled_pool(&router, case, group).await;
    assert!(
        pooled_after
            .iter()
            .all(|instance_id| !pooled_before.contains(instance_id)),
        "case {case:?}: every pooled instance the refresh reported replaced must be a new \
         instance, got {pooled_after:?} against {pooled_before:?}"
    );
}

/// RULE, the other side: a refresh of a group with NO warm pool has one pool to replace and
/// reports no `ProgressDetails` at all, while still reporting its own percentage.
#[tokio::test]
async fn a_refresh_of_a_group_without_a_warm_pool_reports_no_pool_details() {
    let case = "a group serving one instance and holding no warm pool";
    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    let template = "lt-refresh-no-warm-pool";
    create_launch_template(&router, template).await;
    let group = "asg-refresh-no-warm-pool";
    create_group(&router, case, group, template, &subnet).await;
    settled_members(&router, case, group).await;

    start_refresh(&router, case, group).await;

    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let progress = reported(&router, case, group).await;
        assert_eq!(
            progress.details, None,
            "case {case:?}: a refresh of a group with no warm pool must report no \
             ProgressDetails, got {progress:?}"
        );
        assert!(
            !progress.percentage_complete.is_empty(),
            "case {case:?}: the refresh must report its own percentage, got {progress:?}"
        );
        if progress.status == SUCCESSFUL {
            assert_eq!(
                progress.percentage_complete, "100",
                "case {case:?}: a {SUCCESSFUL} refresh must report itself complete, got \
                 {progress:?}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the refresh of {group:?} must reach {SUCCESSFUL}, got {progress:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
