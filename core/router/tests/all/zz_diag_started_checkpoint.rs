// SPDX-License-Identifier: CC0-1.0

//! A CHECKPOINTED instance refresh announces the threshold it reached on the account's default
//! event bus, and that announcement reaches the SQS target of a rule matching it — against the
//! emulator a customer STARTS: the built binary on its own TLS port, every call signed as an
//! SDK signs it, and the queue admitting the delivery through its own resource policy.
//!
//! RULE under test: a refresh running under `CheckpointPercentages` announces, as each
//! threshold is REACHED, one event on the default bus of the group's Region with `source`
//! `aws.autoscaling` and `detail-type`
//! `EC2 Auto Scaling Instance Refresh Checkpoint Reached`, naming the group as its resource and
//! carrying `InstanceRefreshId`, `AutoScalingGroupName`, `CheckpointPercentage` and
//! `CheckpointDelay` in its `detail` as text; the threshold announced is the HIGHEST the step
//! that reached it crossed, so a threshold the progress had already passed is skipped, and the
//! refresh then HOLDS at that checkpoint for its delay — announcing nothing further while it
//! does.
//!
//! Five crates have to agree for that to hold, which is why this leg lives here: Auto Scaling
//! replaces the instances and publishes, Amazon EC2 owns the instances and the launch template,
//! Systems Manager answers the image the template names, EventBridge matches and delivers, and
//! Amazon SQS holds the queue the envelope is read off. Nothing below reads the publisher's own
//! store: every fact is written and read through the service that owns it, over the wire, with
//! the front door verifying each signature.
//!
//! The case is a group of TWO under a floor that lets one instance be replaced at a time, so
//! its first replacement carries the progress to half the group: of the thresholds 10, 40 and
//! 100 that one step reaches 40, skipping the 10 it had already passed, and the 100 its list
//! ends with is not reached by it at all.
//!
//! Nothing here waits a fixed time: the two spans crossed (the group's launches, and each move
//! of the replacement) are stored due instants, so each wait LOOKS AGAIN until its condition
//! holds or a generous deadline passes, and no assertion is made about elapsed time. The one
//! span the case states is the refresh's own `CheckpointDelay`, which is what the refresh holds
//! at the checkpoint for.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::element;
use crate::started_emulator::Started;
use crate::zz_diag_router_checkpoint::{
    asg, drain, given_watched_rule, ASG_API_VERSION, REGION,
};

/// The `source` and the `detail-type` the announcement carries, written out here rather than
/// imported, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.autoscaling";
const CHECKPOINT_REACHED: &str = "EC2 Auto Scaling Instance Refresh Checkpoint Reached";

/// The group this case refreshes, and the thresholds its request states.
const GROUP: &str = "asg-checkpoint-reached";
const THRESHOLDS: [&str; 3] = ["10", "40", "100"];

/// The delay the refresh holds at each checkpoint for, in the seconds the request states it in
/// — long enough that the hold is still in force for every look this suite makes, so an
/// envelope arriving after the first one would be a second announcement rather than the next
/// checkpoint.
const CHECKPOINT_DELAY: &str = "3600";

/// The floor the refresh runs under: the percentage of the group's capacity that must keep
/// serving, which for a group of two leaves one instance replaceable at a time.
const MIN_HEALTHY_PERCENTAGE: &str = "50";

/// How long a wait keeps looking before it reports its condition never held, and how often it
/// looks. Generous against every span this path crosses, so a loaded host changes only how many
/// looks a wait takes.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// How many further looks the queue is read over once the first announcement has arrived: the
/// refresh is holding at its checkpoint for the whole of them, so a second envelope would be an
/// announcement the hold does not owe.
const HELD_READS: usize = 10;

/// The instance ids `DescribeAutoScalingGroups` reports the group holding in service.
fn in_service(started: &Started, case: &str, group: &str) -> usize {
    let described = asg(
        started,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    );
    described.matches("<LifecycleState>InService<").count()
}

/// The text of `member` in an envelope's `detail`.
fn detail_text(case: &str, envelope: &Value, member: &str) -> String {
    envelope["detail"][member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no detail.{member} in {envelope}"))
        .to_string()
}

#[test]
fn a_checkpointed_refresh_announces_the_threshold_it_reached_to_its_queue() {
    let case = "two instances, thresholds 10, 40 and 100, and a floor of 50 percent";
    let started = Started::start("asg-checkpoint-reached");
    let watched = given_watched_rule(
        &started,
        case,
        ("asg-checkpoint", GROUP, CHECKPOINT_REACHED),
        EVENT_SOURCE,
    );

    asg(
        &started,
        case,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            ("MinSize", "2"),
            ("MaxSize", "2"),
            ("DesiredCapacity", "2"),
            ("HealthCheckGracePeriod", "0"),
            ("LaunchTemplate.LaunchTemplateName", &watched.launch_template),
            ("VPCZoneIdentifier", &watched.subnet),
        ],
    );
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        if in_service(&started, case, GROUP) == 2 {
            break;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected both members of {GROUP} in service"
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
    let described = asg(
        &started,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", GROUP)],
    );
    let group_arn = element(&described, "AutoScalingGroupARN");

    let mut parameters: Vec<(&str, &str)> = vec![
        ("AutoScalingGroupName", GROUP),
        ("Preferences.MinHealthyPercentage", MIN_HEALTHY_PERCENTAGE),
        ("Preferences.InstanceWarmup", "0"),
        ("Preferences.SkipMatching", "false"),
        ("Preferences.CheckpointDelay", CHECKPOINT_DELAY),
    ];
    let members: Vec<String> = (1..=THRESHOLDS.len())
        .map(|position| format!("Preferences.CheckpointPercentages.member.{position}"))
        .collect();
    for (member, threshold) in members.iter().zip(THRESHOLDS) {
        parameters.push((member.as_str(), threshold));
    }
    let started_refresh = asg(&started, case, "StartInstanceRefresh", &parameters);
    let refresh_id = element(&started_refresh, "InstanceRefreshId");
    assert!(
        !refresh_id.is_empty(),
        "case {case:?}: a started refresh carries its id, got {started_refresh}"
    );

    // A second start while that one is replacing is refused, which is what says the refresh
    // this suite then watches is the one it started.
    let (status, refused) = crate::zz_diag_router_checkpoint::form_call(
        &started,
        "autoscaling",
        ASG_API_VERSION,
        "StartInstanceRefresh",
        &[("AutoScalingGroupName", GROUP)],
    );
    assert_eq!(
        status, 400,
        "case {case:?}: a second refresh of one group is refused, got {status} with {refused}"
    );

    // The announcement of the threshold the first replacement reached, read off the queue and
    // off nothing else.
    let giving_up_at = Instant::now() + DEADLINE;
    let mut seen: Vec<Value> = Vec::new();
    let announced = loop {
        seen.extend(drain(&started, case, &watched.queue_url));
        if let Some(found) = seen
            .iter()
            .find(|envelope| envelope["detail-type"] == json!(CHECKPOINT_REACHED))
        {
            break found.clone();
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected a {CHECKPOINT_REACHED} envelope on the queue, got {seen:?}; \
             the emulator's log:\n{}",
            started.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };

    assert_eq!(
        (
            announced["source"].as_str(),
            announced["region"].as_str(),
            announced["resources"].clone(),
        ),
        (
            Some(EVENT_SOURCE),
            Some(REGION),
            json!([group_arn.as_str()]),
        ),
        "case {case:?}: the announcement must name this service, the group's Region and the \
         group itself, got {announced}"
    );
    assert_eq!(
        (
            detail_text(case, &announced, "InstanceRefreshId"),
            detail_text(case, &announced, "AutoScalingGroupName"),
            detail_text(case, &announced, "CheckpointPercentage"),
            detail_text(case, &announced, "CheckpointDelay"),
        ),
        (
            refresh_id.clone(),
            GROUP.to_string(),
            "40".to_string(),
            CHECKPOINT_DELAY.to_string(),
        ),
        "case {case:?}: the announcement must name the refresh, the group, the threshold its \
         step reached and the delay it holds for, got {announced}"
    );

    // The 10 the first replacement had already passed is announced by nothing, and the 100 its
    // list ends with is not reached while the refresh holds — so no further envelope arrives
    // over a run of reads.
    for read in 0..HELD_READS {
        let quiet = drain(&started, case, &watched.queue_url);
        assert!(
            quiet.is_empty(),
            "case {case:?}, read {read}: a refresh holding at the threshold it announced owes no \
             further envelope, got {quiet:?}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    }

    // And the refresh a client then cancels is the one that announced it, which is how a client
    // that has seen the checkpoint ends the hold.
    let cancelled = asg(
        &started,
        case,
        "CancelInstanceRefresh",
        &[("AutoScalingGroupName", GROUP)],
    );
    assert_eq!(
        element(&cancelled, "InstanceRefreshId"),
        refresh_id,
        "case {case:?}: the cancelled refresh must be the one that announced the checkpoint, got \
         {cancelled}"
    );
}
