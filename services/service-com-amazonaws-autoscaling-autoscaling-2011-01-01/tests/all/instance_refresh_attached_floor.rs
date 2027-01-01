// SPDX-License-Identifier: CC0-1.0

//! The FLOOR an instance refresh holds its group's membership at while it replaces.
//!
//! RULE under test: `MinHealthyPercentage` is "the minimum percentage of the group to keep in
//! service, healthy, and ready to use to support your workload to allow the operation to
//! continue. The value is expressed as a percentage of the desired capacity of the Auto
//! Scaling group"
//! (`smithy_query(query="doc",shape="RefreshPreferences",member="MinHealthyPercentage")`,
//! whose range is 0 to 100 and whose default is "90 percent, or the percentage set in the
//! instance maintenance policy for the Auto Scaling group, if defined"). An instance cannot
//! serve a fraction of itself, so the count that percentage of the capacity keeps is rounded
//! UP, and at every instant of the refresh the group has at least that many members ATTACHED
//! to it: members it reports `InService`, and members it has taken out of service that are
//! still draining — reported in a `Terminating` lifecycle state and not yet gone. A member
//! taken out of service therefore stays attached until the replacement launched for it is in
//! service, which also bounds how many of the group's members may be draining at one instant
//! to `DesiredCapacity - floor + 1`.
//!
//! The rows span what that rule generalises over: how many instances the group holds (one,
//! two, three), the floor it runs under (both published bounds of the member's range, a value
//! between them, and none stated at all, which is the member's documented default) and
//! whether the refresh runs under a ceiling that lets it surge above the capacity — the
//! window it replaces inside ([`crate::instance_refresh_replacement_window`]) changes WHICH
//! of the two moves a replacement starts with, and the floor holds either way.
//!
//! Both services are mounted on ONE engine, so the members these assertions count are the
//! account's own instances. Nothing here sleeps for a span: the refresh is sampled by looking
//! again as often as a client can, until it reaches a status it never leaves.

use std::time::Duration;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::support::{borrowed, emulator, p, query, tag_values};

/// The launch template the groups in this suite launch from.
const LAUNCH_TEMPLATE: &str = "lt-refresh";

/// The zone the groups in this suite place their instances in.
const ZONE: &str = "us-west-2a";

/// How often a client that watches a refresh as closely as it can looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// A BACKSTOP for every wait below, not a schedule: nothing in the emulator sleeps for a due
/// instant, so each wait looks again until the condition it needs holds. Generous on purpose
/// — these rows run beside every other suite — and derived from the service's own spans, so
/// this and the implementation cannot drift apart.
fn patience() -> Duration {
    autoscaling::state::INSTANCE_REFRESH_REPLACEMENT.max(autoscaling::state::LIFECYCLE_TRANSITION)
        * 160
}

/// The lifecycle state a member the group is serving from reports.
const IN_SERVICE: &str = "InService";

/// What the lifecycle state of a member the group has taken out of service STARTS WITH:
/// `Terminating`, `Terminating:Wait` and `Terminating:Proceed` are all a member that is
/// draining and has not yet left the group.
const TERMINATING: &str = "Terminating";

/// One row of the floor table.
struct Row {
    case: &'static str,
    /// How many instances the group holds when the refresh starts.
    capacity: i32,
    /// `Preferences.MinHealthyPercentage`, when the request states one; `None` leaves the
    /// member's own documented default in force.
    floor_percentage: Option<i32>,
    /// `Preferences.MaxHealthyPercentage`, when the request states one: a ceiling above the
    /// capacity lets the refresh launch each replacement before taking out the instance it
    /// replaces.
    ceiling_percentage: Option<i32>,
}

impl Row {
    /// The percentage the floor is read at: the one the request states, or the member's
    /// documented default.
    fn percentage(&self) -> i32 {
        self.floor_percentage
            .unwrap_or(autoscaling::state::refresh_preferences::DEFAULT_MIN_HEALTHY_PERCENTAGE)
    }

    /// How many members the group must keep attached throughout: that percentage of its
    /// desired capacity, rounded up.
    fn floor(&self) -> usize {
        let capacity = i64::from(self.capacity);
        let kept = (capacity * i64::from(self.percentage()) + 99) / 100;
        usize::try_from(kept.max(0)).expect("a floor is a count")
    }

    /// How many of the group's members may be draining at one instant: the capacity, less the
    /// members the floor keeps, plus the one the group is replacing.
    fn draining_allowed(&self) -> usize {
        usize::try_from(self.capacity).expect("a capacity is a count") - self.floor() + 1
    }
}

/// Every row of the table, each driven by its own test below so the rows run beside each
/// other rather than one after another.
const ROWS: &[Row] = &[
    Row {
        case: "two instances at the top of the floor's range, with no ceiling to surge into",
        capacity: 2,
        floor_percentage: Some(100),
        ceiling_percentage: None,
    },
    Row {
        case: "two instances under the floor's own default, stated nowhere at all",
        capacity: 2,
        floor_percentage: None,
        ceiling_percentage: None,
    },
    Row {
        case: "two instances under a floor halfway down its range",
        capacity: 2,
        floor_percentage: Some(50),
        ceiling_percentage: None,
    },
    Row {
        case: "three instances at the top of the floor's range",
        capacity: 3,
        floor_percentage: Some(100),
        ceiling_percentage: None,
    },
    Row {
        case: "three instances at the bottom of the floor's range",
        capacity: 3,
        floor_percentage: Some(0),
        ceiling_percentage: None,
    },
    Row {
        case: "one instance at the top of the floor's range",
        capacity: 1,
        floor_percentage: Some(100),
        ceiling_percentage: None,
    },
    Row {
        case: "two instances at the top of the floor's range under a ceiling to surge into",
        capacity: 2,
        floor_percentage: Some(100),
        ceiling_percentage: Some(200),
    },
];

/// What one look at the group's membership saw.
#[derive(Debug, Clone, Copy)]
struct Sample {
    /// How many members are ATTACHED: serving, or taken out of service and still draining.
    attached: usize,
    /// How many of those are draining.
    draining: usize,
}

/// The samples rendered as the TIMELINE they are: consecutive looks that saw the same
/// membership become one entry, so a failure reports the states the group went through
/// rather than one line for every look a client took.
fn timeline(samples: &[Sample]) -> String {
    let mut entries: Vec<String> = Vec::new();
    for sample in samples {
        let entry = format!("{} attached of which {} draining", sample.attached, sample.draining);
        if entries.last() != Some(&entry) {
            entries.push(entry);
        }
    }
    format!("{} look(s): {}", samples.len(), entries.join(" -> "))
}

/// The instances one group reports, each with the lifecycle state it is in.
async fn group_members(router: &MultiServiceRouter, name: &str) -> Vec<(String, String)> {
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
        .into_iter()
        .zip(tag_values(&body, "LifecycleState"))
        .collect()
}

/// The `Status` of the newest refresh of one group.
async fn refresh_status(router: &MultiServiceRouter, name: &str) -> String {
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
    crate::support::tag_value(&body, "Status")
}

/// Create the row's group and look again until every instance it was created with is serving.
async fn create_group(router: &MultiServiceRouter, name: &str, row: &Row) -> Vec<String> {
    let capacity = row.capacity.to_string();
    // The maximum leaves room for the replacement a refresh under a ceiling launches before
    // it takes out the instance that replacement stands in for.
    let max_size = (row.capacity + 1).to_string();
    let params = [
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", max_size),
        p("DesiredCapacity", capacity),
        p("AvailabilityZones.member.1", ZONE),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateAutoScalingGroup expected 200, got {status}: {body}",
        row.case
    );
    let wanted = usize::try_from(row.capacity).expect("a capacity is a count");
    let deadline = tokio::time::Instant::now() + patience();
    loop {
        let members = group_members(router, name).await;
        let serving: Vec<String> = members
            .iter()
            .filter(|(_, state)| state == IN_SERVICE)
            .map(|(instance_id, _)| instance_id.clone())
            .collect();
        if serving.len() == wanted {
            return serving;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {:?}: the group must serve the capacity it was created with, last saw \
             {members:?}",
            row.case
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Start the refresh the row asks for.
async fn start_refresh(router: &MultiServiceRouter, name: &str, row: &Row) -> String {
    let mut params = vec![
        p("AutoScalingGroupName", name),
        // Nothing here is about the wait after a replacement comes into service, so the
        // refresh runs under none.
        p("Preferences.InstanceWarmup", "0"),
    ];
    if let Some(floor) = row.floor_percentage {
        params.push(p("Preferences.MinHealthyPercentage", floor.to_string()));
    }
    if let Some(ceiling) = row.ceiling_percentage {
        params.push(p("Preferences.MaxHealthyPercentage", ceiling.to_string()));
    }
    let (status, body) = query(router, "StartInstanceRefresh", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: StartInstanceRefresh expected 200, got {status}: {body}",
        row.case
    );
    let instance_refresh_id = crate::support::tag_value(&body, "InstanceRefreshId");
    assert!(
        !instance_refresh_id.is_empty(),
        "case {:?}: the answer must carry the refresh's id, got {body}",
        row.case
    );
    instance_refresh_id
}

/// Every row: the group keeps at least the members its floor keeps ATTACHED at every instant
/// of the refresh, never has more draining at once than the floor leaves room for, and ends
/// the refresh serving its capacity from instances that replaced every one it started with.
async fn the_floor_holds_for(index: usize, row: &Row) {
    // One emulator per row: each row is its own account, so the instances of one row never
    // explain another's.
    let (router, _engine) = emulator();
    let name = format!("asg-refresh-floor-{index}");
    let before = create_group(&router, &name, row).await;

    let started = start_refresh(&router, &name, row).await;

    // What the refresh did, sampled as often as a client can look until it reaches a status
    // it never leaves.
    let mut samples: Vec<Sample> = Vec::new();
    let deadline = tokio::time::Instant::now() + patience();
    let status = loop {
        let members = group_members(&router, &name).await;
        let draining = members
            .iter()
            .filter(|(_, state)| state.starts_with(TERMINATING))
            .count();
        let attached = members
            .iter()
            .filter(|(_, state)| state == IN_SERVICE || state.starts_with(TERMINATING))
            .count();
        samples.push(Sample { attached, draining });
        let status = refresh_status(&router, &name).await;
        if status == autoscaling::state::REFRESH_SUCCESSFUL {
            break status;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {:?}: expected the refresh {started} to succeed, last saw {status:?} after \
             {}",
            row.case,
            timeline(&samples)
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        status,
        autoscaling::state::REFRESH_SUCCESSFUL,
        "case {:?}: expected the refresh to have succeeded, got {status:?}",
        row.case
    );

    let floor = row.floor();
    let attached_floor = samples
        .iter()
        .map(|sample| sample.attached)
        .min()
        .unwrap_or(0);
    assert!(
        attached_floor >= floor,
        "case {:?}: a floor of {}% of {} instance(s) keeps {floor} member(s) attached — \
         serving, or draining and not yet gone — at every instant, got as few as \
         {attached_floor} in {}",
        row.case,
        row.percentage(),
        row.capacity,
        timeline(&samples)
    );
    let draining_at_once = samples
        .iter()
        .map(|sample| sample.draining)
        .max()
        .unwrap_or(0);
    assert!(
        draining_at_once <= row.draining_allowed(),
        "case {:?}: that floor leaves room for {} member(s) to drain at one instant, got as \
         many as {draining_at_once} in {}",
        row.case,
        row.draining_allowed(),
        timeline(&samples)
    );
    // And the refresh really did replace members, so the floor above was weighed against a
    // group that was being replaced rather than one nothing happened to.
    assert!(
        draining_at_once >= 1,
        "case {:?}: the refresh must take members out of service to replace them, got none \
         draining in {}",
        row.case,
        timeline(&samples)
    );

    let after = group_members(&router, &name).await;
    let serving: Vec<String> = after
        .iter()
        .filter(|(_, state)| state == IN_SERVICE)
        .map(|(instance_id, _)| instance_id.clone())
        .collect();
    assert_eq!(
        serving.len(),
        usize::try_from(row.capacity).expect("a capacity is a count"),
        "case {:?}: the group serves its capacity after the refresh, got {after:?}",
        row.case
    );
    assert!(
        serving.iter().all(|instance_id| !before.contains(instance_id)),
        "case {:?}: every instance of {before:?} had to be replaced, got {serving:?}",
        row.case
    );
}

/// One test per row, so the rows run beside each other: each drives the same rule over the
/// row it names.
#[tokio::test]
async fn two_instances_at_the_top_of_the_floors_range_stay_attached() {
    the_floor_holds_for(0, &ROWS[0]).await;
}

#[tokio::test]
async fn two_instances_under_the_floors_own_default_stay_attached() {
    the_floor_holds_for(1, &ROWS[1]).await;
}

#[tokio::test]
async fn two_instances_under_a_floor_halfway_down_its_range_stay_attached() {
    the_floor_holds_for(2, &ROWS[2]).await;
}

#[tokio::test]
async fn three_instances_at_the_top_of_the_floors_range_stay_attached() {
    the_floor_holds_for(3, &ROWS[3]).await;
}

#[tokio::test]
async fn three_instances_at_the_bottom_of_the_floors_range_stay_attached() {
    the_floor_holds_for(4, &ROWS[4]).await;
}

#[tokio::test]
async fn one_instance_at_the_top_of_the_floors_range_stays_attached() {
    the_floor_holds_for(5, &ROWS[5]).await;
}

#[tokio::test]
async fn a_surging_refresh_keeps_the_floor_attached_too() {
    the_floor_holds_for(6, &ROWS[6]).await;
}
