// SPDX-License-Identifier: CC0-1.0

//! An instance refresh is a stored resource whose progress is the work it has done.
//!
//! The rule under test: `StartInstanceRefresh` stores one refresh for the group it
//! names, answers the unique id it is tracked by, and the clock then REPLACES the
//! group's instances one at a time — so the progress `DescribeInstanceRefreshes`
//! reports (its status, the percentage complete and the instances left to update) is
//! what those replacements have actually done to the group, the group's instance ids
//! are the ids of the replacements once it has succeeded, and a group has at most one
//! active refresh at a time.
//!
//! The tables below span what that rule generalises over: how many instances the group
//! holds (none, one, two, three), which strategy the request names (none, so the
//! model's default, or either value the enum admits), whether the refresh carries a
//! desired configuration — which the group's own settings reflect once the refresh
//! succeeds — and whether `SkipMatching` leaves instances that already run the target
//! configuration alone. A second table spans the requests the operation refuses, and a
//! third the CloudWatch monitors a refresh may not START under.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch_service;

use crate::support::{
    json_rpc, new_engine, query, router_with, tag_value, tag_values, xml_unescape,
};

/// The PHASES a refresh moves through before it is complete — that it is created running,
/// that it bakes where the request asked it to wait at the end, and that it is cancellable
/// in each of them — in its own file beside this one, this suite's sibling concern.
/// `tests/all.rs` declares one module per suite FILE, and this is that file's module; the
/// `#[path]` points it into this suite's own directory, as that file's own declaration
/// points into `tests/all/`.
#[path = "instance_refresh_lifecycle/refresh_phases.rs"]
mod refresh_phases;

/// The launch template the groups in this suite launch from.
const LAUNCH_TEMPLATE: &str = "lt-refresh";

/// The launch template a desired configuration moves a group to.
const DESIRED_TEMPLATE: &str = "lt-refresh-next";

/// The zone the groups in this suite place their instances in.
const ZONE: &str = "us-west-2a";

/// Wait until the clock has certainly brought `steps` of a refresh's own steps due,
/// each of which starts a lifecycle transition of its own. Derived from the service's
/// own spans, so this and the implementation cannot drift apart.
///
/// `pub(crate)` so a sibling suite that waits for a refresh's steps waits the same span
/// rather than growing a copy of this.
pub(crate) async fn past_refresh_steps(steps: u32) {
    let span = autoscaling::state::INSTANCE_REFRESH_REPLACEMENT
        .max(autoscaling::state::LIFECYCLE_TRANSITION);
    tokio::time::sleep(span * (steps + 2) + Duration::from_millis(250)).await;
}

/// Wait until the clock has certainly brought every step of a refresh that replaces
/// `instances` instances due: each replacement takes
/// `autoscaling::state::STEPS_PER_REPLACEMENT` of the refresh's steps, and one more step
/// brings the refresh itself to a terminal status.
///
/// `pub(crate)` for the same reason as [`past_refresh_steps`].
pub(crate) async fn past_refresh_replacements(instances: u32) {
    past_refresh_steps(instances * autoscaling::state::STEPS_PER_REPLACEMENT + 1).await;
}

/// One row of the refresh table.
struct Row {
    case: &'static str,
    /// How many instances the group holds when the refresh starts.
    capacity: i32,
    /// The `Strategy` the request names, or `None` to leave it to the model's default.
    strategy: Option<&'static str>,
    /// Whether the refresh carries a `DesiredConfiguration` naming another launch
    /// template.
    desired_configuration: bool,
    /// Whether the request asks for `SkipMatching`.
    skip_matching: bool,
    /// How many instances the refresh must set out to replace.
    expected_to_update: i32,
}

/// The `InstanceRefreshStatus` values a refresh is still RUNNING under, from the model's own
/// enumeration (`smithy_query(query="shape",shape="InstanceRefreshStatus")`): every other
/// value of it is a status the refresh has come to rest in.
const IN_FLIGHT_STATUSES: &[&str] = &[
    "Pending",
    "InProgress",
    "Baking",
    "Cancelling",
    "RollbackInProgress",
];

/// How long a poll in this suite keeps looking before it gives up. Generous on purpose: every
/// wait here is for a CONDITION — an instance reaching service, a refresh coming to rest —
/// that nothing inside the emulator sleeps for, so a loaded host may need many passes to
/// reach it.
const POLL_DEADLINE: Duration = Duration::from_secs(300);

/// How long one poll waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// Look again until the newest refresh of `name` has come to REST, and answer what the group
/// then reports about it.
///
/// The CONDITION, never a fixed wait: every step of a refresh is owed on a clock nothing
/// sleeps for, so a reader waits for the status rather than for a span.
async fn refresh_at_rest(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    case: &str,
) -> ReportedRefresh {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (_, reported) = newest_refresh(router, name).await;
        if !IN_FLIGHT_STATUSES.contains(&reported.status.as_str()) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the refresh never came to rest, it reports {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until the group reports `capacity` instances, and answer their ids.
///
/// The CONDITION, never a fixed wait: a launch is owed on a clock nothing sleeps for.
async fn placed_instances(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    capacity: usize,
    case: &str,
) -> Vec<String> {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let ids = group_instance_ids(router, name).await;
        if ids.len() == capacity {
            return ids;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group never held {capacity} instance(s), it reports {ids:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Create one group holding `capacity` instances.
async fn create_group(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    capacity: i32,
) {
    let capacity = capacity.to_string();
    let (status, body) = query(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", name),
            ("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
            ("MinSize", "0"),
            ("MaxSize", capacity.as_str()),
            ("DesiredCapacity", capacity.as_str()),
            ("AvailabilityZones.member.1", ZONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateAutoScalingGroup for {name} expected 200, got {status}: {body}"
    );
}

/// The instance ids one group reports.
async fn group_instance_ids(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {name} expected 200, got {status}: {body}"
    );
    tag_values(&body, "InstanceId")
}

/// What `DescribeInstanceRefreshes` reports for the newest refresh of a group.
#[derive(Debug, Clone, Default)]
struct ReportedRefresh {
    instance_refresh_id: String,
    auto_scaling_group_name: String,
    status: String,
    strategy: String,
    percentage_complete: String,
    instances_to_update: String,
    end_time: String,
    /// The launch template name the refresh's desired configuration names, when it
    /// carries one.
    desired_template: String,
}

/// Describe one group's refreshes and read the newest one out of the answer.
async fn newest_refresh(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> (Vec<String>, ReportedRefresh) {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeInstanceRefreshes for {name} expected 200, got {status}: {body}"
    );
    let ids = tag_values(&body, "InstanceRefreshId");
    let reported = ReportedRefresh {
        instance_refresh_id: tag_value(&body, "InstanceRefreshId"),
        auto_scaling_group_name: tag_value(&body, "AutoScalingGroupName"),
        status: tag_value(&body, "Status"),
        strategy: tag_value(&body, "Strategy"),
        percentage_complete: tag_value(&body, "PercentageComplete"),
        instances_to_update: tag_value(&body, "InstancesToUpdate"),
        end_time: tag_value(&body, "EndTime"),
        desired_template: tag_value(&body, "LaunchTemplateName"),
    };
    (ids, reported)
}

/// Start one refresh as the row asks for it, and answer the status, body and the id
/// the answer carries.
async fn start_refresh(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    row: &Row,
) -> (u16, String) {
    let mut params: Vec<(&str, &str)> = vec![("AutoScalingGroupName", name)];
    if let Some(strategy) = row.strategy {
        params.push(("Strategy", strategy));
    }
    if row.desired_configuration {
        params.push((
            "DesiredConfiguration.LaunchTemplate.LaunchTemplateName",
            DESIRED_TEMPLATE,
        ));
    }
    if row.skip_matching {
        params.push(("Preferences.SkipMatching", "true"));
    }
    let (status, body) = query(router, "StartInstanceRefresh", &params).await;
    (status, body)
}

/// Every row: the refresh is stored, reported while it runs, and once it has succeeded
/// the group holds the instances it launched.
///
/// One row per test, so each row's own clock spans run beside the others' rather than after
/// them, and each test's name says which case failed.
async fn a_refresh_replaces_the_groups_instances(index: usize, row: &Row) {
    // One emulator per row: each row is its own account, so the ids of one row
    // never explain another's.
    let router = router_with(new_engine());
    let name = format!("asg-refresh-{index}");
    create_group(&router, &name, row.capacity).await;
    let capacity = usize::try_from(row.capacity).expect("a capacity is a count");
    let before = placed_instances(&router, &name, capacity, row.case).await;

    let (status, body) = start_refresh(&router, &name, row).await;
    assert_eq!(
        status, 200,
        "case {:?}: StartInstanceRefresh expected 200, got {status}: {body}",
        row.case
    );
    let instance_refresh_id = tag_value(&body, "InstanceRefreshId");
    assert!(
        !instance_refresh_id.is_empty(),
        "case {:?}: the answer must carry the refresh's id, got {body}",
        row.case
    );

    // Asked for FIRST, while the refresh it was started beside is certainly still
    // running: a group has only one active refresh at a time.
    let (status, body) = start_refresh(&router, &name, row).await;
    assert_eq!(
        status, 400,
        "case {:?}: a second refresh must be refused, got {status}: {body}",
        row.case
    );
    assert_eq!(
        tag_value(&body, "Code"),
        "InstanceRefreshInProgress",
        "case {:?}: expected the InstanceRefreshInProgress code, got {body}",
        row.case
    );
    assert_eq!(
        xml_unescape(&tag_value(&body, "Message")),
        IN_PROGRESS_MESSAGE,
        "case {:?}: expected the fixed in-progress sentence, got {body}",
        row.case
    );

    // While it runs it is the group's refresh, under that same id.
    let (ids, running) = newest_refresh(&router, &name).await;
    assert_eq!(
        ids,
        vec![instance_refresh_id.clone()],
        "case {:?}: the group reports exactly the refresh it was given, got {ids:?}",
        row.case
    );
    assert_eq!(
        running.auto_scaling_group_name, name,
        "case {:?}: the refresh belongs to the group it was started on, got {running:?}",
        row.case
    );
    assert!(
        running.status == "Pending" || running.status == "InProgress",
        "case {:?}: a refresh that has just started is still running, got {running:?}",
        row.case
    );
    assert_eq!(
        running.strategy,
        row.strategy.unwrap_or("Rolling"),
        "case {:?}: expected the strategy the request asked for, got {running:?}",
        row.case
    );
    assert_eq!(
        running.instances_to_update,
        row.expected_to_update.to_string(),
        "case {:?}: expected {} instances to update, got {running:?}",
        row.case,
        row.expected_to_update
    );
    if row.desired_configuration {
        assert_eq!(
            running.desired_template, DESIRED_TEMPLATE,
            "case {:?}: the refresh reports the desired configuration it carries, \
             got {running:?}",
            row.case
        );
    }

    let (status, body) = start_refresh(&router, &name, row).await;
    assert_eq!(
        status, 400,
        "case {:?}: a second refresh must still be refused, got {status}: {body}",
        row.case
    );

    // Once every replacement the clock owed has come due, the refresh has
    // succeeded and reports no instance left to update.
    let finished = refresh_at_rest(&router, &name, row.case).await;
    assert_eq!(
        finished.status, "Successful",
        "case {:?}: expected the refresh to have succeeded, got {finished:?}",
        row.case
    );
    assert_eq!(
        finished.percentage_complete, "100",
        "case {:?}: a succeeded refresh is complete, got {finished:?}",
        row.case
    );
    assert_eq!(
        finished.instances_to_update, "0",
        "case {:?}: a succeeded refresh has nothing left to update, got {finished:?}",
        row.case
    );
    assert!(
        !finished.end_time.is_empty(),
        "case {:?}: a succeeded refresh reports when it ended, got {finished:?}",
        row.case
    );
    assert_eq!(
        finished.instance_refresh_id, instance_refresh_id,
        "case {:?}: the refresh keeps the id it was given, got {finished:?}",
        row.case
    );

    // The group holds its capacity again. WHICH instances those are is what the refresh's
    // strategy decides: a `Rolling` refresh replaced every member it set out to, so the ids
    // are the ids of the instances it launched, while a `ReplaceRootVolume` refresh replaced
    // the members' root volumes and kept the members themselves — the instance goes on
    // running, under the id it already had.
    let after = placed_instances(&router, &name, capacity, row.case).await;
    let kept = after.iter().filter(|id| before.contains(id)).count();
    let expected_kept = if autoscaling::state::refresh_strategy::replaces_root_volumes(
        row.strategy
            .unwrap_or(autoscaling::state::DEFAULT_REFRESH_STRATEGY),
    ) {
        capacity
    } else {
        usize::try_from(row.capacity - row.expected_to_update)
            .expect("the instances the refresh skipped are a count")
    };
    assert_eq!(
        kept, expected_kept,
        "case {:?}: expected {expected_kept} of the instances {before:?} to be kept, \
         got {after:?}",
        row.case
    );

    // "Once the instance refresh succeeds, Amazon EC2 Auto Scaling updates the
    // settings of the Auto Scaling group to reflect the new desired configuration"
    // (smithy_query(query="operation",operation="StartInstanceRefresh")).
    let (status, body) = query(
        &router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the read-back expected 200, got {status}: {body}",
        row.case
    );
    let expected_template = if row.desired_configuration {
        DESIRED_TEMPLATE
    } else {
        LAUNCH_TEMPLATE
    };
    assert_eq!(
        tag_value(&body, "LaunchTemplateName"),
        expected_template,
        "case {:?}: expected the group to launch from {expected_template}, got {body}",
        row.case
    );
}

/// A group holding no instance: the refresh has nothing to replace.
#[tokio::test]
async fn a_refresh_of_a_group_holding_no_instance() {
    a_refresh_replaces_the_groups_instances(
        0,
        &Row {
            case: "a group holding no instance: the refresh has nothing to replace",
            capacity: 0,
            strategy: None,
            desired_configuration: false,
            skip_matching: false,
            expected_to_update: 0,
        },
    )
    .await;
}

/// One instance, the strategy left to the model's default.
#[tokio::test]
async fn a_refresh_of_one_instance_under_the_default_strategy() {
    a_refresh_replaces_the_groups_instances(
        1,
        &Row {
            case: "one instance, the strategy left to the model's default",
            capacity: 1,
            strategy: None,
            desired_configuration: false,
            skip_matching: false,
            expected_to_update: 1,
        },
    )
    .await;
}

/// Two instances, the `Rolling` strategy named explicitly.
#[tokio::test]
async fn a_refresh_of_two_instances_under_the_rolling_strategy() {
    a_refresh_replaces_the_groups_instances(
        2,
        &Row {
            case: "two instances, the Rolling strategy named explicitly",
            capacity: 2,
            strategy: Some("Rolling"),
            desired_configuration: false,
            skip_matching: false,
            expected_to_update: 2,
        },
    )
    .await;
}

/// Three instances, the `ReplaceRootVolume` strategy.
#[tokio::test]
async fn a_refresh_of_three_instances_under_the_replace_root_volume_strategy() {
    a_refresh_replaces_the_groups_instances(
        3,
        &Row {
            case: "three instances, the ReplaceRootVolume strategy",
            capacity: 3,
            strategy: Some("ReplaceRootVolume"),
            desired_configuration: false,
            skip_matching: false,
            expected_to_update: 3,
        },
    )
    .await;
}

/// Two instances and a desired configuration the group moves to.
#[tokio::test]
async fn a_refresh_carrying_a_desired_configuration() {
    a_refresh_replaces_the_groups_instances(
        4,
        &Row {
            case: "two instances and a desired configuration the group moves to",
            capacity: 2,
            strategy: None,
            desired_configuration: true,
            skip_matching: false,
            expected_to_update: 2,
        },
    )
    .await;
}

/// `SkipMatching` on instances that already run the group's own template.
#[tokio::test]
async fn a_refresh_skipping_instances_that_already_match() {
    a_refresh_replaces_the_groups_instances(
        5,
        &Row {
            case: "SkipMatching on instances that already run the group's own template",
            capacity: 2,
            strategy: None,
            desired_configuration: false,
            skip_matching: true,
            expected_to_update: 0,
        },
    )
    .await;
}

/// `SkipMatching` with a desired configuration none of the instances runs.
#[tokio::test]
async fn a_refresh_skipping_matches_against_a_desired_configuration() {
    a_refresh_replaces_the_groups_instances(
        6,
        &Row {
            case: "SkipMatching with a desired configuration none of them runs",
            capacity: 2,
            strategy: Some("Rolling"),
            desired_configuration: true,
            skip_matching: true,
            expected_to_update: 2,
        },
    )
    .await;
}

/// The sentence a second refresh on one group is refused with, which has no variable
/// part.
const IN_PROGRESS_MESSAGE: &str =
    "An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.";

/// One row of the refusal table: the request's members beyond the group name, and
/// whether the service accepts it.
struct Refusal {
    case: &'static str,
    members: &'static [(&'static str, &'static str)],
    /// The wire error code expected, or `None` for a request the service accepts.
    code: Option<&'static str>,
}

/// The preference combinations the service refuses, and the neighbouring ones it
/// accepts: the rules the model documents on the members themselves.
#[tokio::test]
async fn the_preferences_a_refresh_refuses() {
    let rows = [
        Refusal {
            case: "no preferences at all",
            members: &[],
            code: None,
        },
        Refusal {
            case: "MinHealthyPercentage alone",
            members: &[("Preferences.MinHealthyPercentage", "50")],
            code: None,
        },
        Refusal {
            case: "MaxHealthyPercentage without MinHealthyPercentage",
            members: &[("Preferences.MaxHealthyPercentage", "150")],
            code: Some("ValidationError"),
        },
        Refusal {
            case: "a healthy range exactly 100 wide",
            members: &[
                ("Preferences.MinHealthyPercentage", "50"),
                ("Preferences.MaxHealthyPercentage", "150"),
            ],
            code: None,
        },
        Refusal {
            case: "a healthy range wider than 100",
            members: &[
                ("Preferences.MinHealthyPercentage", "20"),
                ("Preferences.MaxHealthyPercentage", "200"),
            ],
            code: Some("ValidationError"),
        },
        Refusal {
            case: "checkpoint thresholds in ascending order",
            members: &[
                ("Preferences.CheckpointPercentages.member.1", "20"),
                ("Preferences.CheckpointPercentages.member.2", "60"),
                ("Preferences.CheckpointPercentages.member.3", "100"),
            ],
            code: None,
        },
        Refusal {
            case: "checkpoint thresholds out of order",
            members: &[
                ("Preferences.CheckpointPercentages.member.1", "60"),
                ("Preferences.CheckpointPercentages.member.2", "20"),
            ],
            code: Some("ValidationError"),
        },
        Refusal {
            case: "a checkpoint threshold repeated",
            members: &[
                ("Preferences.CheckpointPercentages.member.1", "50"),
                ("Preferences.CheckpointPercentages.member.2", "50"),
            ],
            code: Some("ValidationError"),
        },
        Refusal {
            case: "every other preference the model carries",
            members: &[
                ("Preferences.InstanceWarmup", "120"),
                ("Preferences.ScaleInProtectedInstances", "Ignore"),
                ("Preferences.StandbyInstances", "Terminate"),
                ("Preferences.BakeTime", "60"),
            ],
            code: None,
        },
        Refusal {
            // "A rollback is not supported in the following situations: there is no
            // desired configuration specified for the instance refresh"
            // (`smithy_query(query="doc",shape="RefreshPreferences",member="AutoRollback")`),
            // and these rows carry none.
            case: "AutoRollback asked for with no desired configuration to go back from",
            members: &[("Preferences.AutoRollback", "true")],
            code: Some("ValidationError"),
        },
        Refusal {
            case: "AutoRollback asked NOT to happen, which needs nothing to go back from",
            members: &[("Preferences.AutoRollback", "false")],
            code: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = router_with(new_engine());
        let name = format!("asg-preferences-{index}");
        create_group(&router, &name, 0).await;

        let mut params: Vec<(&str, &str)> = vec![("AutoScalingGroupName", name.as_str())];
        params.extend_from_slice(row.members);
        let (status, body) = query(&router, "StartInstanceRefresh", &params).await;
        match row.code {
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the refresh to be accepted, got {status}: {body}",
                    row.case
                );
                assert!(
                    !tag_value(&body, "InstanceRefreshId").is_empty(),
                    "case {:?}: an accepted refresh carries an id, got {body}",
                    row.case
                );
            }
            Some(code) => {
                assert_eq!(
                    status, 400,
                    "case {:?}: expected the refresh to be refused, got {status}: {body}",
                    row.case
                );
                assert_eq!(
                    tag_value(&body, "Code"),
                    code,
                    "case {:?}: expected the {code} code, got {body}",
                    row.case
                );
            }
        }
    }
}

/// A refresh of a group the account does not hold is refused by its name, and so is a
/// read of its refreshes: neither invents a group.
#[tokio::test]
async fn an_absent_group_is_refused_by_both_operations() {
    let router = router_with(new_engine());

    // Names differing in length, case and character set, each of which the boundary
    // validator admits, so only the handler can refuse them.
    let names = [
        "a",
        "asg-does-not-exist",
        "ASG-UPPER-CASE",
        "asg.name_with-separators 1",
        "グループ-ünïcode",
    ];

    // Each operation answers the absent-group refusal in the form IT serves: the read
    // fills the detail field after the dash with the group it was asked for, while the
    // refresh leaves that field unfilled.
    for action in ["StartInstanceRefresh", "DescribeInstanceRefreshes"] {
        for name in names {
            let (status, body) = query(&router, action, &[("AutoScalingGroupName", name)]).await;
            assert_eq!(
                status, 400,
                "case {action} {name:?}: expected HTTP 400, got {status}: {body}"
            );
            assert_eq!(
                tag_value(&body, "Code"),
                "ValidationError",
                "case {action} {name:?}: expected the ValidationError code, got {body}"
            );
            let expected = if action == "DescribeInstanceRefreshes" {
                format!("AutoScalingGroup name not found - AutoScalingGroup {name} not found")
            } else {
                "AutoScalingGroup name not found - null".to_string()
            };
            assert_eq!(
                xml_unescape(&tag_value(&body, "Message")),
                expected,
                "case {action} {name:?}: expected the message {expected:?}, got {body}"
            );
        }
    }
}

/// A group's refreshes are reported newest first, one page at a time, and a token this
/// service never issued is refused.
#[tokio::test]
async fn the_refreshes_of_a_group_are_paged_newest_first() {
    let router = router_with(new_engine());
    let name = "asg-refresh-history";
    create_group(&router, name, 0).await;

    // Three refreshes, each started once the one before it has finished: a group has
    // only one active refresh at a time, so they are serialized.
    let mut ids = Vec::new();
    for _ in 0..3 {
        let (status, body) = query(
            &router,
            "StartInstanceRefresh",
            &[("AutoScalingGroupName", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "starting a refresh expected 200, got {status}: {body}"
        );
        ids.push(tag_value(&body, "InstanceRefreshId"));
        past_refresh_steps(1).await;
    }
    assert_eq!(
        ids.iter().collect::<std::collections::BTreeSet<_>>().len(),
        ids.len(),
        "each refresh is tracked by its own id, got {ids:?}"
    );

    let (status, body) = query(
        &router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", name)],
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status}: {body}");
    let reported = tag_values(&body, "InstanceRefreshId");
    let newest_first: Vec<String> = ids.iter().rev().cloned().collect();
    assert_eq!(
        reported, newest_first,
        "expected the refreshes newest first, got {reported:?} for {ids:?}"
    );

    // One page at a time: the first page holds one refresh and names where the next
    // one starts.
    let (status, body) = query(
        &router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", name), ("MaxRecords", "1")],
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status}: {body}");
    assert_eq!(
        tag_values(&body, "InstanceRefreshId"),
        vec![newest_first[0].clone()],
        "the first page holds the newest refresh alone, got {body}"
    );
    let next_token = tag_value(&body, "NextToken");
    assert!(
        !next_token.is_empty(),
        "a page that does not hold everything names the next one, got {body}"
    );

    let (status, body) = query(
        &router,
        "DescribeInstanceRefreshes",
        &[
            ("AutoScalingGroupName", name),
            ("MaxRecords", "1"),
            ("NextToken", next_token.as_str()),
        ],
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status}: {body}");
    assert_eq!(
        tag_values(&body, "InstanceRefreshId"),
        vec![newest_first[1].clone()],
        "the second page resumes where the first ended, got {body}"
    );

    // A token this service never issued names no page to resume from.
    let (status, body) = query(
        &router,
        "DescribeInstanceRefreshes",
        &[
            ("AutoScalingGroupName", name),
            ("NextToken", "not-a-token-this-service-issued"),
        ],
    )
    .await;
    assert_eq!(status, 400, "expected 400, got {status}: {body}");
    assert_eq!(
        tag_value(&body, "Code"),
        "InvalidNextToken",
        "expected the InvalidNextToken code, got {body}"
    );

    // A group that has never been refreshed reports no refresh rather than refusing.
    create_group(&router, "asg-never-refreshed", 0).await;

    let (status, body) = query(
        &router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", "asg-never-refreshed")],
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status}: {body}");
    assert!(
        tag_values(&body, "InstanceRefreshId").is_empty(),
        "a group nobody has refreshed reports no refresh, got {body}"
    );
}

/// The sentence a refresh is refused with while one of the CloudWatch monitors its
/// preferences name is sounding. Fixed text, with no part of the request in it.
const MONITOR_IN_ALARM_MESSAGE: &str =
    "A CloudWatch monitor is in alarm. The instance refresh cannot start.";

/// The signing name a client scopes a CloudWatch request to, and the `x-amz-target` prefix
/// and awsJson version CloudWatch's own protocol names its operations under.
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_JSON_VERSION: &str = "1.0";

/// A router carrying Amazon EC2 Auto Scaling and CloudWatch on ONE engine: the monitors a
/// refresh names are CloudWatch's own alarms, so they are created and forced through
/// CloudWatch's own API rather than written into this service's store.
fn router_with_cloudwatch() -> smithy_server_runtime::MultiServiceRouter {
    let engine = new_engine();
    crate::support::seed_launch_templates(&engine, &[LAUNCH_TEMPLATE]);
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(cloudwatch_service::EmulatedService::new(engine));
    router
}

/// One CloudWatch call that must succeed, answered as the JSON a client parses.
async fn cloudwatch_call(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    body: serde_json::Value,
) -> serde_json::Value {
    let (status, answer) = json_rpc(
        router,
        CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_TARGET_PREFIX,
        CLOUDWATCH_JSON_VERSION,
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CloudWatch {operation} expected 200, got {status} with {answer}"
    );
    answer
}

/// Create one metric alarm and force it into `state`, both through CloudWatch's own API.
async fn monitor_in_state(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
    state: &str,
) {
    cloudwatch_call(
        router,
        case,
        "PutMetricAlarm",
        json!({
            "AlarmName": name,
            "Namespace": "Custom/Refresh",
            "MetricName": "Latency",
            "Statistic": "Average",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 10.0,
            "ComparisonOperator": "GreaterThanThreshold",
        }),
    )
    .await;
    cloudwatch_call(
        router,
        case,
        "SetAlarmState",
        json!({
            "AlarmName": name,
            "StateValue": state,
            "StateReason": "forced by this suite",
        }),
    )
    .await;
}

/// The `StateValue` CloudWatch's own `DescribeAlarms` reports for one alarm.
async fn monitor_state(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let answer = cloudwatch_call(
        router,
        case,
        "DescribeAlarms",
        json!({"AlarmNames": [name]}),
    )
    .await;
    answer["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Create one group holding no instance, without waiting for any placement: a group with
/// no capacity places nothing, and these rows are about what the monitors decide.
async fn create_empty_group(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    let (status, body) = query(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", name),
            ("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
            ("MinSize", "0"),
            ("MaxSize", "2"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", ZONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateAutoScalingGroup for {name} expected 200, got {status}: {body}"
    );
}

/// The fixed lead of the sentence a refresh naming a monitor the account holds no alarm for
/// is refused with: the names that did not resolve follow it as a bracketed list.
const MISSING_MONITORS_LEAD: &str =
    "One or more of the following CloudWatch alarms do not exist or are not valid: ";

/// One row of the monitor table: the state of each monitor the request names, and whether
/// the refresh is allowed to start.
struct Monitors {
    case: &'static str,
    /// The state each named monitor is in, in the order the request names them; `None`
    /// creates no alarm of that name at all, so the name resolves to no monitor.
    states: &'static [Option<&'static str>],
    /// The healthy-percentage preferences the request carries beside the specification,
    /// so the gate is pinned for a request that states other preferences too.
    healthy_percentages: Option<(&'static str, &'static str)>,
}

impl Monitors {
    /// Which monitors of this row the account holds no alarm for, by their position in the
    /// request: a name the row leaves uncreated resolves to nothing.
    fn missing(&self) -> Vec<usize> {
        self.states
            .iter()
            .enumerate()
            .filter(|(_, state)| state.is_none())
            .map(|(position, _)| position)
            .collect()
    }

    /// Whether any monitor of this row is sounding.
    fn sounding(&self) -> bool {
        self.states.contains(&Some("ALARM"))
    }

    /// Whether the refresh starts: every monitor it names exists, and none of them sounds.
    fn starts(&self) -> bool {
        self.missing().is_empty() && !self.sounding()
    }
}

/// A refresh does not START while a monitor its `AlarmSpecification` names is in ALARM, and
/// does not start AT ALL while one of them names no alarm the account holds.
///
/// The rule: "the names of one or more CloudWatch alarms to monitor for the instance
/// refresh" (`smithy_query(query="doc",shape="AlarmSpecification",member="Alarms")`) — the
/// alarms named there are what the refresh is watched against, so each name must resolve to
/// an alarm of the account before the refresh is admitted (`ValidationError` and
/// [`MISSING_MONITORS_LEAD`] followed by the names that did not resolve), and Amazon EC2 Auto
/// Scaling refuses to begin a refresh while any monitor is sounding (`ValidationError` and
/// [`MONITOR_IN_ALARM_MESSAGE`]). Either refusal creates nothing, and the identical call is
/// served once the monitors exist and none of them sounds.
///
/// The rows differ along what the rule generalises over: how many monitors the request
/// names, which of the three `StateValue` values each is in, WHERE in the list the sounding
/// one and the unresolved one sit, how many names do not resolve, and whether the request
/// states other preferences beside the specification.
#[tokio::test]
async fn a_refresh_starts_only_under_monitors_that_exist_and_are_not_sounding() {
    let rows = [
        Monitors {
            case: "no monitor named at all",
            states: &[],
            healthy_percentages: None,
        },
        Monitors {
            case: "one monitor, in OK",
            states: &[Some("OK")],
            healthy_percentages: None,
        },
        Monitors {
            case: "one monitor, in INSUFFICIENT_DATA",
            states: &[Some("INSUFFICIENT_DATA")],
            healthy_percentages: None,
        },
        Monitors {
            case: "one monitor, in ALARM",
            states: &[Some("ALARM")],
            healthy_percentages: None,
        },
        Monitors {
            case: "one monitor in ALARM, beside the healthy-percentage preferences",
            states: &[Some("ALARM")],
            healthy_percentages: Some(("100", "200")),
        },
        Monitors {
            case: "two monitors, the first of them sounding",
            states: &[Some("ALARM"), Some("OK")],
            healthy_percentages: None,
        },
        Monitors {
            case: "three monitors, the last of them sounding",
            states: &[Some("OK"), Some("INSUFFICIENT_DATA"), Some("ALARM")],
            healthy_percentages: None,
        },
        Monitors {
            case: "three monitors, none of them sounding",
            states: &[Some("OK"), Some("INSUFFICIENT_DATA"), Some("OK")],
            healthy_percentages: Some(("90", "110")),
        },
        Monitors {
            case: "a name no alarm answers to",
            states: &[None],
            healthy_percentages: None,
        },
        Monitors {
            case: "a name no alarm answers to, beside the healthy-percentage preferences",
            states: &[None],
            healthy_percentages: Some(("90", "110")),
        },
        Monitors {
            case: "a name no alarm answers to, beside one that is sounding",
            states: &[None, Some("ALARM")],
            healthy_percentages: None,
        },
        Monitors {
            case: "two names no alarm answers to, between two that exist",
            states: &[Some("OK"), None, None, Some("INSUFFICIENT_DATA")],
            healthy_percentages: None,
        },
        Monitors {
            case: "the last of three names unresolved",
            states: &[Some("OK"), Some("OK"), None],
            healthy_percentages: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // One emulator per row: each row is its own account, so neither a group nor an
        // alarm of one row explains another's outcome.
        let router = router_with_cloudwatch();
        let group = format!("asg-monitored-{index}");
        create_empty_group(&router, &group).await;

        // The monitors this row names, each created in CloudWatch and forced into the
        // state the row states — except the ones the row leaves uncreated.
        let names: Vec<String> = (0..row.states.len())
            .map(|position| format!("monitor-{index}-{position}"))
            .collect();
        for (name, state) in names.iter().zip(row.states) {
            if let Some(state) = state {
                monitor_in_state(&router, row.case, name, state).await;
            }
        }

        let mut params: Vec<(String, String)> = vec![
            ("AutoScalingGroupName".to_string(), group.clone()),
            ("Strategy".to_string(), "Rolling".to_string()),
        ];
        for (position, name) in names.iter().enumerate() {
            params.push((
                format!(
                    "Preferences.AlarmSpecification.Alarms.member.{}",
                    position + 1
                ),
                name.clone(),
            ));
        }
        if let Some((min, max)) = row.healthy_percentages {
            params.push((
                "Preferences.MinHealthyPercentage".to_string(),
                min.to_string(),
            ));
            params.push((
                "Preferences.MaxHealthyPercentage".to_string(),
                max.to_string(),
            ));
        }
        let borrowed = crate::support::borrowed(&params);
        let (status, body) = query(&router, "StartInstanceRefresh", &borrowed).await;

        if row.starts() {
            assert_eq!(
                status, 200,
                "case {:?}: expected the refresh to start, got {status}: {body}",
                row.case
            );
            let id = tag_value(&body, "InstanceRefreshId");
            assert!(
                !id.is_empty(),
                "case {:?}: a started refresh carries an id, got {body}",
                row.case
            );
            let (reported, _) = newest_refresh(&router, &group).await;
            assert_eq!(
                reported,
                vec![id],
                "case {:?}: the group reports the refresh it started, got {reported:?}",
                row.case
            );
            continue;
        }

        // Which refusal the row expects: a name that resolves to no alarm is answered with
        // the unresolved names, and a monitor that exists and sounds with the fixed
        // sentence. The names come from the request, in the order it named them.
        let missing = row.missing();
        let expected_message = if missing.is_empty() {
            MONITOR_IN_ALARM_MESSAGE.to_string()
        } else {
            let unresolved: Vec<String> = missing
                .iter()
                .map(|position| names[*position].clone())
                .collect();
            format!("{MISSING_MONITORS_LEAD}[{}]", unresolved.join(", "))
        };

        assert_eq!(
            status, 400,
            "case {:?}: expected the refresh to be refused, got {status}: {body}",
            row.case
        );
        assert_eq!(
            tag_value(&body, "Code"),
            "ValidationError",
            "case {:?}: expected the ValidationError code, got {body}",
            row.case
        );
        assert_eq!(
            xml_unescape(&tag_value(&body, "Message")),
            expected_message,
            "case {:?}: expected {expected_message:?}, got {body}",
            row.case
        );
        // Nothing was created: the group has no refresh at all, so nothing is left in
        // flight for a later caller to find.
        let (reported, _) = newest_refresh(&router, &group).await;
        assert!(
            reported.is_empty(),
            "case {:?}: a refused refresh leaves no refresh behind, got {reported:?}",
            row.case
        );
        // The refusal read the monitors; it did not move one.
        for (name, state) in names.iter().zip(row.states) {
            if let Some(state) = state {
                let held = monitor_state(&router, row.case, name).await;
                assert_eq!(
                    held, *state,
                    "case {:?}: the monitor {name} must still be in {state}, got {held:?}",
                    row.case
                );
            }
        }

        // With every monitor the row left unresolved CREATED, and every one of them back in
        // OK, the identical call starts a refresh: the gate is what the monitors are right
        // now, not a mark left on the group.
        for name in &names {
            monitor_in_state(&router, row.case, name, "OK").await;
        }
        let (status, body) = query(&router, "StartInstanceRefresh", &borrowed).await;
        assert_eq!(
            status, 200,
            "case {:?}: with the monitors in place and cleared the same call must start a \
             refresh, got {status}: {body}",
            row.case
        );
        assert!(
            !tag_value(&body, "InstanceRefreshId").is_empty(),
            "case {:?}: the cleared call carries the refresh's id, got {body}",
            row.case
        );
    }
}

/// One row of the monitor-COUNT table: how many monitors the specification names, and whether
/// the account holds an alarm for each of them.
struct MonitorCount {
    case: &'static str,
    /// How many names the `AlarmSpecification` carries.
    named: usize,
    /// Whether an alarm is created for each name: a specification OVER the cap is refused on
    /// the list it states, so the cap is pinned both where the names resolve and where they
    /// do not.
    created: bool,
}

impl MonitorCount {
    /// Whether the refresh starts: the specification is inside the cap and every name it
    /// carries resolves to an alarm of the account.
    fn starts(&self) -> bool {
        self.named <= autoscaling::state::refresh_alarms::MAX_MONITORS && self.created
    }
}

/// A refresh is watched against at most the number of monitors the member publishes.
///
/// The rule: "the names of one or more CloudWatch alarms to monitor for the instance refresh.
/// You can specify up to 10 alarms"
/// (`smithy_query(query="doc",shape="AlarmSpecification",member="Alarms")`), so a
/// specification naming more than that many is refused with the sentence that states the cap
/// ([`autoscaling::state::refresh_alarms::too_many_monitors_message`]) and creates nothing —
/// judged on the list the request states, before any name in it is resolved against the
/// account's own CloudWatch store.
///
/// The rows differ along what the rule generalises over: how many monitors the specification
/// names (none, one, the cap itself, one past it and further past it) and whether the account
/// holds an alarm for each of them.
#[tokio::test]
async fn a_refresh_is_watched_against_at_most_the_monitors_the_member_publishes() {
    let cap = autoscaling::state::refresh_alarms::MAX_MONITORS;
    let rows = [
        MonitorCount {
            case: "no monitor named at all",
            named: 0,
            created: true,
        },
        MonitorCount {
            case: "one monitor",
            named: 1,
            created: true,
        },
        MonitorCount {
            case: "the cap itself",
            named: cap,
            created: true,
        },
        MonitorCount {
            case: "one monitor past the cap, every name an alarm of the account",
            named: cap + 1,
            created: true,
        },
        MonitorCount {
            case: "one monitor past the cap, no name an alarm of the account",
            named: cap + 1,
            created: false,
        },
        MonitorCount {
            case: "well past the cap",
            named: cap + 5,
            created: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // One emulator per row, exactly as the monitor table above takes one.
        let router = router_with_cloudwatch();
        let group = format!("asg-monitor-count-{index}");
        create_empty_group(&router, &group).await;

        let names: Vec<String> = (0..row.named)
            .map(|position| format!("count-{index}-{position}"))
            .collect();
        if row.created {
            for name in &names {
                monitor_in_state(&router, row.case, name, "OK").await;
            }
        }

        let mut params: Vec<(String, String)> = vec![
            ("AutoScalingGroupName".to_string(), group.clone()),
            ("Strategy".to_string(), "Rolling".to_string()),
        ];
        for (position, name) in names.iter().enumerate() {
            params.push((
                format!(
                    "Preferences.AlarmSpecification.Alarms.member.{}",
                    position + 1
                ),
                name.clone(),
            ));
        }
        let borrowed = crate::support::borrowed(&params);
        let (status, body) = query(&router, "StartInstanceRefresh", &borrowed).await;

        if row.starts() {
            assert_eq!(
                status, 200,
                "case {:?}: expected the refresh to start, got {status}: {body}",
                row.case
            );
            let (reported, _) = newest_refresh(&router, &group).await;
            assert_eq!(
                reported.len(),
                1,
                "case {:?}: the group reports the refresh it started, got {reported:?}",
                row.case
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {:?}: expected the specification to be refused, got {status}: {body}",
            row.case
        );
        assert_eq!(
            tag_value(&body, "Code"),
            "ValidationError",
            "case {:?}: expected the ValidationError code, got {body}",
            row.case
        );
        let expected = autoscaling::state::refresh_alarms::too_many_monitors_message();
        assert_eq!(
            xml_unescape(&tag_value(&body, "Message")),
            expected,
            "case {:?}: expected {expected:?}, got {body}",
            row.case
        );
        // Nothing was created: the refused specification leaves the group with no refresh at
        // all, so nothing is in flight for a later caller to find.
        let (reported, _) = newest_refresh(&router, &group).await;
        assert!(
            reported.is_empty(),
            "case {:?}: a refused specification leaves no refresh behind, got {reported:?}",
            row.case
        );
    }
}
