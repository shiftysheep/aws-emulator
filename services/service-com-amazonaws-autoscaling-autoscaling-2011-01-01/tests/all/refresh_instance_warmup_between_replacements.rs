// SPDX-License-Identifier: CC0-1.0

//! WHERE the warmup an instance refresh runs under stands: BETWEEN two replacements.
//!
//! RULE: `InstanceWarmup` is "a time period, in seconds, during which an instance refresh
//! waits before moving on to replacing the next instance after a new instance enters the
//! `InService` state"
//! (`smithy_query(query="doc",shape="RefreshPreferences",member="InstanceWarmup")`), so the
//! wait is what the NEXT replacement waits out — a refresh that has one left holds for it
//! before starting that one, and a refresh with none left has nothing to move on to and
//! completes without it. The value itself is the refresh's own, resolved once when it is
//! recorded: the `Preferences` the request stated, else the group's `DefaultInstanceWarmup`,
//! else its `HealthCheckGracePeriod` (that member's own documentation), so every source of it
//! is one source of the same wait.
//!
//! The rows below span both sides of the rule and the sources of the value: a refresh whose
//! last replacement is done settles whatever warmup it runs under and wherever that warmup
//! came from, and one that still has an instance to replace is still holding, reported
//! `InProgress` at the progress it has made.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{borrowed, emulator, p, query, seed_subnets, tag_value, tag_values};

/// The launch template every group here launches from, seeded by the harness.
const TEMPLATE: &str = "lt-refresh";

/// A warmup far longer than any wait this suite is willing to sit through, so a refresh that
/// waits one is plainly still waiting and one that settles plainly did not wait it. In
/// seconds, the unit both members carry.
const LONG_WARMUP: &str = "300";

/// The `InstanceRefreshStatus` values a refresh is still RUNNING under, from the model's own
/// enumeration (`smithy_query(query="shape",shape="InstanceRefreshStatus")`).
const IN_FLIGHT_STATUSES: &[&str] = &[
    "Pending",
    "InProgress",
    "Baking",
    "Cancelling",
    "RollbackInProgress",
];

/// How long a poll here keeps looking before it gives up. Generous against the few seconds a
/// refresh of one instance owes, and far short of [`LONG_WARMUP`], so a refresh still holding
/// for that warmup is told apart from one merely taking its time.
const POLL_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(90);

/// How long one poll waits before looking again.
const LOOK_AGAIN: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// Where the warmup a row runs under is stated.
#[derive(Clone, Copy, Debug)]
enum WarmupSource {
    /// Nowhere: the group states neither member, so the refresh runs under none.
    None,
    /// The group's `HealthCheckGracePeriod`, the last fallback the member documents.
    GracePeriod,
    /// The group's `DefaultInstanceWarmup`, the one it documents before that.
    GroupDefault,
    /// The refresh's own `Preferences.InstanceWarmup`.
    Preference,
}

impl WarmupSource {
    /// The group parameters this source adds to a create.
    fn group_params(self) -> Vec<(String, String)> {
        match self {
            Self::GracePeriod => vec![p("HealthCheckGracePeriod", LONG_WARMUP)],
            Self::GroupDefault => vec![p("DefaultInstanceWarmup", LONG_WARMUP)],
            Self::None | Self::Preference => Vec::new(),
        }
    }

    /// The refresh parameters it adds to a `StartInstanceRefresh`.
    fn refresh_params(self) -> Vec<(String, String)> {
        match self {
            Self::Preference => vec![p("Preferences.InstanceWarmup", LONG_WARMUP)],
            Self::None | Self::GracePeriod | Self::GroupDefault => Vec::new(),
        }
    }
}

/// Create one group holding `capacity` instances, with whatever `warmup` states on it.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    capacity: i32,
    warmup: WarmupSource,
    subnet: &str,
) {
    let capacity = capacity.to_string();
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", capacity.clone()),
        p("DesiredCapacity", capacity),
        p("VPCZoneIdentifier", subnet),
    ];
    params.extend(warmup.group_params());
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
}

/// The `(Status, PercentageComplete)` the group's newest refresh reports.
async fn reported_refresh(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> (String, String) {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceRefreshes expected 200, got {status}: {body}"
    );
    (
        tag_value(&body, "Status"),
        tag_value(&body, "PercentageComplete"),
    )
}

/// Look again until the group holds `wanted` instances, and answer their ids.
///
/// The CONDITION, never a fixed wait: a launch is owed on a clock nothing sleeps for.
async fn placed_instances(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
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
        let ids = tag_values(&body, "InstanceId");
        if ids.len() == wanted {
            return ids;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the group never held {wanted} instance(s), it reports {ids:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Start one refresh of `group` under `warmup` and assert it was served.
async fn start_refresh(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    warmup: WarmupSource,
) {
    let mut params = vec![p("AutoScalingGroupName", group)];
    params.extend(warmup.refresh_params());
    let (status, body) = query(router, "StartInstanceRefresh", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
    );
}

/// RULE, the tail of a refresh: once its LAST replacement is made there is no next instance to
/// move on to, so the refresh completes rather than holding for the warmup it ran under —
/// whichever member stated that warmup.
#[tokio::test]
async fn a_refresh_with_nothing_left_to_replace_does_not_wait_the_warmup() {
    let rows = [
        (WarmupSource::None, "no warmup stated anywhere"),
        (
            WarmupSource::GracePeriod,
            "the group's HealthCheckGracePeriod states the warmup",
        ),
        (
            WarmupSource::GroupDefault,
            "the group's DefaultInstanceWarmup states it",
        ),
        (
            WarmupSource::Preference,
            "the refresh's own Preferences.InstanceWarmup states it",
        ),
    ];

    for (index, (warmup, case)) in rows.iter().enumerate() {
        let (router, engine) = emulator();
        let subnet = seed_subnets(&engine, 1)
            .first()
            .expect("one seeded subnet")
            .clone();
        let group = format!("asg-refresh-warmup-tail-{index}");
        create_group(&router, case, &group, 1, *warmup, &subnet.id).await;
        placed_instances(&router, case, &group, 1).await;

        start_refresh(&router, case, &group, *warmup).await;

        // The CONDITION the refresh is waited on: it comes to rest, which a refresh holding
        // for a warmup of [`LONG_WARMUP`] seconds could not do inside this deadline.
        let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
        let reported = loop {
            let reported = reported_refresh(&router, case, &group).await;
            if !IN_FLIGHT_STATUSES.contains(&reported.0.as_str()) {
                break reported;
            }
            assert!(
                ::std::time::Instant::now() < deadline,
                "case {case:?}: the refresh never came to rest, it reports {reported:?}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        };
        assert_eq!(
            reported.0, "Successful",
            "case {case:?}: expected the refresh to have succeeded, got {reported:?}"
        );
        assert_eq!(
            reported.1, "100",
            "case {case:?}: a succeeded refresh is complete, got {reported:?}"
        );
    }
}

/// RULE, between two replacements: a refresh that still has an instance to replace DOES hold
/// for the warmup before moving on to it, so it is still reported `InProgress` at the progress
/// it has made.
#[tokio::test]
async fn a_refresh_with_an_instance_left_holds_for_the_warmup() {
    let case = "two instances, the group's HealthCheckGracePeriod states the warmup";
    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .clone();
    let group = "asg-refresh-warmup-between";
    create_group(
        &router,
        case,
        group,
        2,
        WarmupSource::GracePeriod,
        &subnet.id,
    )
    .await;
    placed_instances(&router, case, group, 2).await;

    start_refresh(&router, case, group, WarmupSource::GracePeriod).await;

    // The CONDITION: the first of the two replacements is made, which is the refresh reporting
    // half its instances updated.
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    let reported = loop {
        let reported = reported_refresh(&router, case, group).await;
        if reported.1 == "50" {
            break reported;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the refresh never reported its first replacement, it reports \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    // And there it holds: the second replacement waits out a warmup no host could have passed
    // by now, so the refresh is still running rather than complete.
    assert_eq!(
        reported.0, "InProgress",
        "case {case:?}: expected the refresh to be holding for the warmup, got {reported:?}"
    );
}
