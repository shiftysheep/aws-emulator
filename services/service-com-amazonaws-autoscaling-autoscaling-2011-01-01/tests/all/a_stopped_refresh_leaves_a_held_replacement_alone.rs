// SPDX-License-Identifier: CC0-1.0

//! What an instance-refresh STOP does to a replacement a launching lifecycle hook is still
//! holding.
//!
//! RULE under test: a lifecycle hook's hold ends only when the client passes the action back
//! or the hook's own deadline runs out — "if you need more time, record the lifecycle action
//! heartbeat to keep the instance in a wait state. If you finish before the timeout period
//! ends, send a callback by using the CompleteLifecycleAction API call"
//! (`smithy_query(query="operation",operation="CompleteLifecycleAction")`) — so nothing an
//! instance refresh does moves an instance a hook is holding. Stopping the refresh is no
//! exception, whichever stop it is: a `CancelInstanceRefresh` and a `RollbackInstanceRefresh`
//! issued while the refresh's replacement waits in the launching transition's wait state both
//! leave that instance, and the member it stands in for, exactly where they are, and the hold
//! stays the client's to complete — `CompleteLifecycleAction` addressed at it by `InstanceId`
//! is served, and the stop's own work on that instance is made only once the hold resolves.
//!
//! The same rule bounds what a stop may LAUNCH: `MaxHealthyPercentage` "specifies the maximum
//! percentage of the group that can be in service and healthy, or pending, to support your
//! workload when replacing instances. The value is expressed as a percentage of the desired
//! capacity of the Auto Scaling group"
//! (`smithy_query(query="doc",shape="RefreshPreferences",member="MaxHealthyPercentage")`), so
//! a replacement launches its new instance before taking the old one out only while the group
//! has room inside that ceiling for one more. A group already holding every instance the
//! ceiling admits — the group a stop found holding the surge the refresh had launched — has
//! none, so the replacement that puts that surge back takes it out rather than launching a
//! third instance for capacity the group already holds.
//!
//! The rows span what the rule generalises over: WHICH stop was issued (a cancellation
//! stating nothing about the group's transitioning instances, one that states it waits for
//! none of them, and a rollback) and how many members the group serves while the refresh runs
//! (one and two). Every group here pins a numbered launch-template version and every refresh
//! carries a desired configuration, so a rollback has one configuration to go back to and
//! another to come from, and the Amazon EC2 instance type each version launches is what says
//! which configuration a member is running.
//!
//! Nothing here sleeps for a span: every wait looks again until the condition it needs holds,
//! so a loaded or a fast host changes only how many looks it takes.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::support::{borrowed, ec2_query, emulator, list_members, p, query, tag_value};

/// The zone the groups in this suite place their instances in.
const ZONE: &str = "us-west-2a";

/// The AMI the launch templates here carry: one of the account's own published images.
const IMAGE_ID: &str = "ami-00000000000000031";

/// The instance type the FIRST version of the template launches, and the one its SECOND
/// version launches: two members of Amazon EC2's own instance-type catalog, so which
/// configuration an instance is running is a fact EC2 reports rather than a string this suite
/// invents.
const FIRST_TYPE: &str = "t3.micro";
const NEXT_TYPE: &str = "t3.small";

/// The transition the hook of every group here is created for, spelled as the model's own
/// documentation for `PutLifecycleHookType$LifecycleTransition` does.
const LAUNCHING: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";

/// The result the hook defaults to and every callback here carries ("Valid values: CONTINUE |
/// ABANDON").
const CONTINUE: &str = "CONTINUE";

/// The hook every group of this suite carries.
const HOOK: &str = "hold-launch";

/// The `LifecycleState` values asserted here, spelled as the model's own
/// `com.amazonaws.autoscaling#LifecycleState` enum does
/// (`smithy_query(query="shape",shape="LifecycleState")`).
const PENDING_WAIT: &str = "Pending:Wait";
const IN_SERVICE: &str = "InService";

/// A BACKSTOP for every wait, not a schedule, and an interval between looks: nothing in the
/// emulator sleeps for a due instant, so each wait looks again until its condition holds.
const PATIENCE: Duration = Duration::from_secs(90);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How many times, back to back, the group is read again right after the stop to show the stop
/// released and launched nothing.
const READS_AFTER_THE_STOP: usize = 5;

/// What STOPPED the refresh while its replacement was held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// `CancelInstanceRefresh`, with the `WaitForTransitioningInstances` the row states.
    Cancel { wait_for_transitioning: Option<bool> },
    /// `RollbackInstanceRefresh`, which puts the group back to the configuration it was
    /// using.
    Rollback,
}

impl Stop {
    /// The operation that issues it.
    fn action(self) -> &'static str {
        match self {
            Self::Cancel { .. } => "CancelInstanceRefresh",
            Self::Rollback => "RollbackInstanceRefresh",
        }
    }

    /// The status the refresh reaches once the stop has run its course, spelled out here
    /// rather than taken from the crate so a wrong constant in the implementation cannot make
    /// a row pass (`smithy_query(query="doc",shape="InstanceRefresh",member="Status")`).
    fn terminal_status(self) -> &'static str {
        match self {
            Self::Cancel { .. } => "Cancelled",
            Self::Rollback => "RollbackSuccessful",
        }
    }

    /// Whether the stop puts the group back to the configuration it was using, which is what
    /// says what its members must be running once the stop is over.
    fn restores_the_configuration(self) -> bool {
        self == Self::Rollback
    }
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The stop issued while the replacement is held.
    stop: Stop,
    /// How many members the group serves when the refresh starts.
    capacity: i32,
}

const ROWS: &[Row] = &[
    Row {
        case: "one member, cancelled while the replacement is held",
        stop: Stop::Cancel {
            wait_for_transitioning: None,
        },
        capacity: 1,
    },
    Row {
        case: "two members, cancelled without waiting for transitioning instances",
        stop: Stop::Cancel {
            wait_for_transitioning: Some(false),
        },
        capacity: 2,
    },
    Row {
        case: "one member, rolled back while the replacement is held",
        stop: Stop::Rollback,
        capacity: 1,
    },
    Row {
        case: "two members, rolled back while the replacement is held",
        stop: Stop::Rollback,
        capacity: 2,
    },
];

/// Create a launch template with TWO versions — one per instance type — and answer both
/// version numbers, as Amazon EC2 minted them.
async fn two_version_template(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let (status, body) = ec2_query(
        router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", IMAGE_ID),
            p("LaunchTemplateData.InstanceType", FIRST_TYPE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateLaunchTemplate for {name} expected 200, got {status}: {body}"
    );
    let first = tag_value(&body, "latestVersionNumber");
    let (status, body) = ec2_query(
        router,
        "CreateLaunchTemplateVersion",
        &[
            p("LaunchTemplateName", name),
            p("SourceVersion", first.clone()),
            p("LaunchTemplateData.ImageId", IMAGE_ID),
            p("LaunchTemplateData.InstanceType", NEXT_TYPE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateLaunchTemplateVersion for {name} expected 200, got {status}: {body}"
    );
    let next = tag_value(&body, "versionNumber");
    assert!(
        !first.is_empty() && !next.is_empty(),
        "Amazon EC2 must report both version numbers of {name}, got {first:?} and {next:?}"
    );
    (first, next)
}

/// The `(instance id, LifecycleState)` pairs the group reports, read inside its own
/// `Instances` list so each state is paired with the instance it belongs to.
async fn members(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<(String, String)> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {group:?} must be readable, got {status} with {body:?}"
    );
    list_members(&body, "Instances")
        .into_iter()
        .map(|member| {
            (
                tag_value(member, "InstanceId"),
                tag_value(member, "LifecycleState"),
            )
        })
        .collect()
}

/// The `Status` the newest refresh of the group reports.
async fn refresh_status(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the refreshes of {group:?} must be readable, got {status} with {body:?}"
    );
    tag_value(&body, "Status")
}

/// What Amazon EC2 reports as the instance type of one instance — the service that OWNS the
/// instance is what says which configuration it is running.
async fn ec2_instance_type(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) =
        ec2_query(router, "DescribeInstances", &[p("InstanceId.1", instance_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances({instance_id}) must answer, got {status} with {body:?}"
    );
    tag_value(&body, "instanceType")
}

/// The instances of the group that carry an outstanding lifecycle action, read off the store
/// because a hold's own token reaches a client through the hook's notification target rather
/// than through an API read.
fn held_instances(engine: &std::sync::Arc<engine::InMemoryEngine>, group: &str) -> Vec<String> {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the Auto Scaling store is mounted on this engine");
    let store = state.lock();
    let Some(stored) = store.groups.get(group) else {
        return Vec::new();
    };
    stored
        .instances
        .iter()
        .filter(|instance| !instance.pending_lifecycle_actions.is_empty())
        .map(|instance| instance.instance_id.clone())
        .collect()
}

/// `CompleteLifecycleAction` carrying `CONTINUE` for one instance, addressed by `InstanceId`.
async fn complete(
    router: &MultiServiceRouter,
    group: &str,
    instance_id: &str,
) -> (u16, String) {
    query(
        router,
        "CompleteLifecycleAction",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookName", HOOK),
            ("LifecycleActionResult", CONTINUE),
            ("InstanceId", instance_id),
        ],
    )
    .await
}

/// Every row: the stop leaves the held replacement exactly where it stands, launches nothing
/// for capacity the group already holds, and the hold is still the client's to complete.
async fn the_stop_leaves_the_hold_alone_for(index: usize, row: &Row) {
    let case = row.case;
    let (router, engine) = emulator();
    let template = format!("lt-held-stop-{index}");
    let (first_version, next_version) = two_version_template(&router, &template).await;
    let group = format!("asg-held-stop-{index}");
    let capacity = usize::try_from(row.capacity).expect("a capacity is a count");

    // The group is PINNED to the first version — the configuration a rollback restores — and
    // may hold one instance more than its capacity, which is the room a surging replacement
    // launches into.
    let params = [
        p("AutoScalingGroupName", group.as_str()),
        p("LaunchTemplate.LaunchTemplateName", template.as_str()),
        p("LaunchTemplate.Version", first_version.as_str()),
        p("MinSize", "0"),
        p("MaxSize", (row.capacity + 1).to_string()),
        p("DesiredCapacity", row.capacity.to_string()),
        p("AvailabilityZones.member.1", ZONE),
    ];
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group must be created, got {status} with {body:?}"
    );

    // The members the group serves before the refresh: the ones a rollback leaves serving.
    let deadline = Instant::now() + PATIENCE;
    let original = loop {
        let reported = members(&router, case, &group).await;
        let serving: Vec<String> = reported
            .iter()
            .filter(|(_, state)| state == IN_SERVICE)
            .map(|(instance_id, _)| instance_id.clone())
            .collect();
        if serving.len() == capacity {
            break serving;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group must serve the {capacity} member(s) it was created with, \
             last saw {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };

    // The hook is stored once those members are serving, so it holds the refresh's
    // replacements and none of them.
    let (status, body) = query(
        &router,
        "PutLifecycleHook",
        &[
            ("AutoScalingGroupName", group.as_str()),
            ("LifecycleHookName", HOOK),
            ("LifecycleTransition", LAUNCHING),
            ("DefaultResult", CONTINUE),
            ("HeartbeatTimeout", "3600"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the hook must be stored, got {status} with {body:?}"
    );

    // A refresh that holds a replacement beside the member it replaces — the ceiling that
    // opens the room, with the floor it requires — moving the group to the second version.
    let refresh = [
        p("AutoScalingGroupName", group.as_str()),
        p("Preferences.MinHealthyPercentage", "100"),
        p("Preferences.MaxHealthyPercentage", "200"),
        p("Preferences.InstanceWarmup", "0"),
        p(
            "DesiredConfiguration.LaunchTemplate.LaunchTemplateName",
            template.as_str(),
        ),
        p(
            "DesiredConfiguration.LaunchTemplate.Version",
            next_version.as_str(),
        ),
    ];
    let (status, body) = query(&router, "StartInstanceRefresh", &borrowed(&refresh)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh must be served, got {status} with {body:?}"
    );

    // The replacement the hook holds: an instance the group did not hold when the refresh
    // started, reported in the launching transition's wait state.
    let deadline = Instant::now() + PATIENCE;
    let held = loop {
        let reported = members(&router, case, &group).await;
        let waiting = reported
            .iter()
            .find(|(instance_id, state)| state == PENDING_WAIT && !original.contains(instance_id))
            .map(|(instance_id, _)| instance_id.clone());
        if let Some(instance_id) = waiting {
            break instance_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the refresh's replacement must be held at {PENDING_WAIT:?}, last saw \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    let at_the_stop = members(&router, case, &group).await;
    assert_eq!(
        at_the_stop.len(),
        capacity + 1,
        "case {case:?}: the group holds its members and the one replacement, got {at_the_stop:?}"
    );

    // The stop, issued while that hold stands.
    let mut stop_params = vec![p("AutoScalingGroupName", group.as_str())];
    if let Stop::Cancel {
        wait_for_transitioning: Some(wait),
    } = row.stop
    {
        stop_params.push(p("WaitForTransitioningInstances", wait.to_string()));
    }
    let (status, body) = query(&router, row.stop.action(), &borrowed(&stop_params)).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: {} must be served, got {status} with {body:?}",
        row.stop.action()
    );

    // The stop moved nothing: the replacement is still held, every member it stands in for is
    // still serving, and no further instance was launched for capacity the group already
    // holds. Read back to back, with nothing slept for and nothing timed.
    for read in 0..READS_AFTER_THE_STOP {
        let reported = members(&router, case, &group).await;
        assert_eq!(
            reported
                .iter()
                .find(|(instance_id, _)| *instance_id == held)
                .map(|(_, state)| state.as_str()),
            Some(PENDING_WAIT),
            "case {case:?}: read {read} after {} must still report {held} {PENDING_WAIT:?}, got \
             {reported:?}",
            row.stop.action()
        );
        for member in &original {
            assert_eq!(
                reported
                    .iter()
                    .find(|(instance_id, _)| instance_id == member)
                    .map(|(_, state)| state.as_str()),
                Some(IN_SERVICE),
                "case {case:?}: read {read} after {} must keep {member} serving, got {reported:?}",
                row.stop.action()
            );
        }
        assert_eq!(
            reported.len(),
            capacity + 1,
            "case {case:?}: read {read} after {} must leave the group holding the {} instance(s) \
             it held at the stop, got {reported:?}",
            row.stop.action(),
            capacity + 1
        );
        assert_eq!(
            held_instances(&engine, &group),
            vec![held.clone()],
            "case {case:?}: read {read} after {} must leave the hold on {held} outstanding",
            row.stop.action()
        );
    }

    // And the hold is still the client's to complete, addressed by the instance the group
    // reports waiting.
    let (status, body) = complete(&router, &group, &held).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the hold on {held} must be the client's to complete after {}, got \
         {status} with {body:?}",
        row.stop.action()
    );

    // Once released, the stop's own work on that instance is made — and every further hold it
    // takes is the client's to complete too, which is what lets the stop run its course to the
    // status it ends in, with every member it leaves behind settled in service.
    let deadline = Instant::now() + PATIENCE;
    let mut released: Vec<String> = vec![held.clone()];
    loop {
        let status = refresh_status(&router, case, &group).await;
        let reported = members(&router, case, &group).await;
        let settled = !reported.is_empty() && reported.iter().all(|(_, state)| state == IN_SERVICE);
        if status == row.stop.terminal_status() && settled {
            break;
        }
        for instance_id in held_instances(&engine, &group) {
            if released.contains(&instance_id) {
                continue;
            }
            let (status, body) = complete(&router, &group, &instance_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the hold on {instance_id} must be the client's to complete, got \
                 {status} with {body:?}"
            );
            released.push(instance_id);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the refresh {:?} with every member settled in service, last \
             saw {status:?} and {reported:?}",
            row.stop.terminal_status()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }

    // What the group is left holding once the stop is over: at least the capacity it is
    // configured for, every member of it in service.
    let settled = members(&router, case, &group).await;
    let serving: Vec<String> = settled
        .iter()
        .filter(|(_, state)| state == IN_SERVICE)
        .map(|(instance_id, _)| instance_id.clone())
        .collect();
    assert!(
        serving.len() >= capacity,
        "case {case:?}: the group must still serve the {capacity} member(s) it is configured \
         for once {} is over, got {settled:?}",
        row.stop.action()
    );
    // And where the stop RESTORES the configuration, the instance the refresh had added is
    // gone and every member runs the version the group was pinned to: the rollback replaced
    // its surge back rather than leaving the group running the configuration it was moving to.
    if row.stop.restores_the_configuration() {
        assert!(
            !serving.contains(&held),
            "case {case:?}: a rolled-back group holds none of the refresh's own replacements, \
             got {settled:?}"
        );
        for instance_id in &serving {
            let instance_type = ec2_instance_type(&router, case, instance_id).await;
            assert_eq!(
                instance_type, FIRST_TYPE,
                "case {case:?}: a rolled-back group serves the configuration it was pinned to, \
                 so {instance_id} must run {FIRST_TYPE:?}, got {instance_type:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_cancellation_leaves_the_held_replacement_of_one_member_alone() {
    the_stop_leaves_the_hold_alone_for(0, &ROWS[0]).await;
}

#[tokio::test]
async fn a_cancellation_that_waits_for_nothing_leaves_the_held_replacement_alone() {
    the_stop_leaves_the_hold_alone_for(1, &ROWS[1]).await;
}

#[tokio::test]
async fn a_rollback_leaves_the_held_replacement_of_one_member_alone() {
    the_stop_leaves_the_hold_alone_for(2, &ROWS[2]).await;
}

#[tokio::test]
async fn a_rollback_leaves_the_held_replacement_of_two_members_alone() {
    the_stop_leaves_the_hold_alone_for(3, &ROWS[3]).await;
}
