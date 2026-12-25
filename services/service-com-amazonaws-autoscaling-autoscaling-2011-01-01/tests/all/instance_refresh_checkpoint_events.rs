// SPDX-License-Identifier: CC0-1.0

//! What a client watching a group through EventBridge sees while an instance refresh with
//! CHECKPOINTS replaces that group's instances.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded case:
//!
//! 1. A refresh running under checkpoint thresholds ANNOUNCES each checkpoint it reaches on
//!    the account's default event bus, under this service's own `source` and the checkpoint
//!    `detail-type`, naming the refresh, the group, the threshold reached and the delay it
//!    then holds for — the delay exists for work outside this service to be done in, so the
//!    announcement is what starts it, and it is published at the instant the threshold was
//!    reached rather than when the refresh carries on.
//! 2. ONE event per step, for the HIGHEST threshold that step crossed: a replacement of a
//!    small group carries the progress past several thresholds at once, and a threshold the
//!    progress has already passed is not reached again, so the lower one is skipped.
//! 3. The boundary: a refresh that states no threshold has no checkpoint to reach and
//!    announces none, while the group's instance lifecycle events go out exactly as ever.
//!
//! EventBridge and Amazon SQS are mounted BESIDE Auto Scaling and Amazon EC2 on the SAME
//! engine, so a publication travels the real in-process callback, through the real bus, to a
//! real SQS target: nothing here reads the publisher's own queue.
//!
//! Every wait here is a wait for the CONDITION — one more look at the queue, or one more call
//! to `DescribeInstanceRefreshes` — and ends as soon as the condition holds, so a loaded or a
//! fast host changes nothing but how many looks it takes. The only span a case states is the
//! checkpoint delay itself, kept to a few seconds so no case sits out a long wait.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;

use crate::support::{borrowed, create_launch_template, p, query, seed_subnets, tag_value};

/// The `source` every event of this service carries and the `detail-type` this suite asserts,
/// written out here rather than imported, so a wrong constant in the implementation cannot
/// make a case pass.
const EVENT_SOURCE: &str = "aws.autoscaling";
const CHECKPOINT_REACHED: &str = "EC2 Auto Scaling Instance Refresh Checkpoint Reached";

/// The launch source every group here launches from, created over Amazon EC2's own wire.
const TEMPLATE: &str = "lt-refresh-checkpoints";

/// The rule that delivers every event of this service to the queue.
const RULE: &str = "autoscaling-refresh-events";

/// The terminal status a refresh that replaced every instance ends in
/// (`smithy_query(query="doc",shape="InstanceRefresh",member="Status")`).
const SUCCESSFUL: &str = "Successful";

/// The delay every case states for its checkpoints: a few seconds, so a case that waits for
/// the refresh to finish waits out its holds without sitting through a long one. Stated
/// explicitly because a refresh stating thresholds and no delay runs under the hour the model
/// documents for it.
const CHECKPOINT_DELAY_SECONDS: i32 = 2;

/// How often a wait looks again. An interval between looks, not a budget.
const POLL: Duration = Duration::from_millis(50);

/// How long a wait keeps looking before it reports the condition never held. Generous against
/// every span this service owes a refresh, so no case is decided by the host's pace.
const PATIENCE: Duration = Duration::from_secs(90);

/// One emulator: Auto Scaling, Amazon EC2, EventBridge and Amazon SQS over ONE shared engine —
/// the four services a published event travels through.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// One EventBridge call.
async fn events(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    crate::support::json_rpc(router, "events", "AWSEvents", "1.1", operation, body).await
}

/// One Amazon SQS call.
async fn sqs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    crate::support::json_rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await
}

/// An emulator whose default bus delivers every Auto Scaling event to one SQS queue, with a
/// launch template to launch from and a subnet to place into; answers the queue's url and that
/// subnet.
async fn fixture(case: &str) -> (MultiServiceRouter, String, String) {
    let (router, engine) = emulator();
    create_launch_template(&router, TEMPLATE).await;
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();

    let (status, body) = sqs(
        &router,
        "CreateQueue",
        json!({ "QueueName": "refresh-events" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateQueue answered {status} {body}"
    );
    let url = body["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {body}"))
        .to_string();
    let (status, body) = sqs(
        &router,
        "GetQueueAttributes",
        json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueueAttributes answered {status} {body}"
    );
    let queue_arn = body["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {body}"))
        .to_string();

    // EventBridge delivers as its own service principal, so the queue has to grant it the
    // `sqs:SendMessage` a target delivery makes.
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "events.amazonaws.com" },
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
        }],
    })
    .to_string();
    let (status, body) = sqs(
        &router,
        "SetQueueAttributes",
        json!({ "QueueUrl": url, "Attributes": { "Policy": policy } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SetQueueAttributes answered {status} {body}"
    );

    // ONE rule for every event of this service: which step an envelope reports is read off the
    // envelope, not off which rule delivered it.
    let (status, body) = events(
        &router,
        "PutRule",
        json!({
            "Name": RULE,
            "EventPattern": json!({ "source": [EVENT_SOURCE] }).to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRule answered {status} {body}"
    );
    let (status, body) = events(
        &router,
        "PutTargets",
        json!({ "Rule": RULE, "Targets": [{ "Id": "sqs-target", "Arn": queue_arn }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutTargets answered {status} {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets reported a failed entry: {body}"
    );
    (router, url, subnet)
}

/// Create one group holding `capacity` instances, bounded by `bounds` (`MinSize`, `MaxSize`),
/// and wait until it reports them all in service; answer the group's ARN, which is the
/// resource its events name.
async fn given_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    subnet: &str,
    capacity: i32,
    bounds: (i32, i32),
) -> String {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("MinSize", bounds.0.to_string()),
        p("MaxSize", bounds.1.to_string()),
        p("DesiredCapacity", capacity.to_string()),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("VPCZoneIdentifier", subnet),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
    let wanted = usize::try_from(capacity).expect("a capacity is a count");
    let deadline = Instant::now() + PATIENCE;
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
        let in_service = crate::support::tag_values(&body, "LifecycleState")
            .into_iter()
            .filter(|state| state == "InService")
            .count();
        if in_service == wanted {
            return tag_value(&body, "AutoScalingGroupARN");
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} instances in service, got {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Start one refresh on `group` with `thresholds` as its `CheckpointPercentages` (and the
/// suite's own `CheckpointDelay` beside them, when it states any), and answer the id the
/// service tracks it by.
async fn start_refresh(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    thresholds: &[i32],
    extra: &[(&str, &str)],
) -> String {
    let mut params = vec![p("AutoScalingGroupName", group)];
    for (key, value) in extra {
        params.push(p(key, *value));
    }
    for (index, threshold) in thresholds.iter().enumerate() {
        params.push(p(
            &format!("Preferences.CheckpointPercentages.member.{}", index + 1),
            threshold.to_string(),
        ));
    }
    if !thresholds.is_empty() {
        params.push(p(
            "Preferences.CheckpointDelay",
            CHECKPOINT_DELAY_SECONDS.to_string(),
        ));
    }
    let (status, body) = query(router, "StartInstanceRefresh", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
    );
    let id = tag_value(&body, "InstanceRefreshId");
    assert!(
        !id.is_empty(),
        "case {case:?}: a started refresh carries its id, got {body}"
    );
    id
}

/// Put one lifecycle hook on `group` for `transition`, defaulting to CONTINUE: a hook holds
/// the instance a refresh launches or takes out, which is one of the shapes the rule has to
/// hold under.
async fn given_hook(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    hook: &str,
    transition: &str,
) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LifecycleHookName", hook),
        p("LifecycleTransition", transition),
        p("DefaultResult", "CONTINUE"),
        p("HeartbeatTimeout", "300"),
    ];
    let (status, body) = query(router, "PutLifecycleHook", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutLifecycleHook expected 200, got {status}: {body}"
    );
}

/// The status one group's newest refresh reports.
async fn refresh_status(router: &MultiServiceRouter, case: &str, group: &str) -> String {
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
    tag_value(&body, "Status")
}

/// Every envelope waiting on the queue right now.
async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let (status, body) = sqs(
        router,
        "ReceiveMessage",
        json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {body}"
    );
    body["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            let raw = message["Body"].as_str().unwrap_or_default();
            serde_json::from_str::<Value>(raw).unwrap_or(Value::Null)
        })
        .collect()
}

/// The checkpoint envelopes among everything delivered so far, in delivery order.
fn checkpoints(buffer: &[Value]) -> Vec<Value> {
    buffer
        .iter()
        .filter(|event| event["detail-type"] == json!(CHECKPOINT_REACHED))
        .cloned()
        .collect()
}

/// Release every hold the group's lifecycle hooks have taken, under the hook holding it.
///
/// A client that configures lifecycle hooks is by definition one that CALLS BACK: "if you
/// finish before the timeout period ends, send a callback by using the
/// CompleteLifecycleAction API call"
/// (`smithy_query(query="operation",operation="CompleteLifecycleAction")`), and a refresh
/// waits at each hold until it is released. So the rows that carry hooks release each hold as
/// it appears, which is what lets the refresh they are in front of carry on; the rows that
/// carry none never reach this.
async fn release_holds(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    hooks: &[(&str, &str)],
) {
    if hooks.is_empty() {
        return;
    }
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
    let held: Vec<(String, String)> = crate::support::list_members(&body, "Instances")
        .into_iter()
        .map(|member| {
            (
                tag_value(member, "InstanceId"),
                tag_value(member, "LifecycleState"),
            )
        })
        .collect();
    for (instance_id, state) in held {
        // The wait state an instance is held in says WHICH transition is holding it, and so
        // which of the group's hooks the callback is addressed to.
        let transition = match state.as_str() {
            "Pending:Wait" => "autoscaling:EC2_INSTANCE_LAUNCHING",
            "Terminating:Wait" => "autoscaling:EC2_INSTANCE_TERMINATING",
            _ => continue,
        };
        for (hook, _) in hooks.iter().filter(|(_, held_at)| *held_at == transition) {
            let (status, body) = query(
                router,
                "CompleteLifecycleAction",
                &[
                    ("AutoScalingGroupName", group),
                    ("LifecycleHookName", hook),
                    ("InstanceId", instance_id.as_str()),
                    ("LifecycleActionResult", "CONTINUE"),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the hold {hook:?} took on {instance_id} must be the client's to \
                 complete, got {status}: {body}"
            );
        }
    }
}

/// Poll the queue until `wanted` checkpoint envelopes have been delivered, buffering
/// everything else that arrives.
///
/// Nothing in this loop calls Auto Scaling for a group carrying NO hook, which is the point: a
/// client that waits for a checkpoint makes no further call to the service that publishes it.
/// A group whose hooks hold each move is the exception the hooks themselves make: such a
/// client is one that calls back ([`release_holds`]).
async fn await_checkpoints(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
    buffer: &mut Vec<Value>,
    group: &str,
    hooks: &[(&str, &str)],
) -> Vec<Value> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        buffer.extend(drain(router, case, url).await);
        let found = checkpoints(buffer);
        if found.len() >= wanted {
            return found;
        }
        release_holds(router, case, group, hooks).await;
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} {CHECKPOINT_REACHED} envelopes, got {buffer:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The text of `member` in an envelope's `detail`.
fn detail_text(case: &str, event: &Value, member: &str) -> String {
    event["detail"][member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no detail.{member} in {event}"))
        .to_string()
}

/// Assert one checkpoint envelope announces `percentage` of the refresh `refresh_id` on
/// `group`, with the delay the refresh runs under and the group as its resource.
fn assert_checkpoint(
    case: &str,
    event: &Value,
    (group, group_arn, refresh_id): (&str, &str, &str),
    percentage: i32,
) {
    assert_eq!(
        event["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: the checkpoint must be published by this service, got {event}"
    );
    assert_eq!(
        detail_text(case, event, "InstanceRefreshId"),
        refresh_id,
        "case {case:?}: the checkpoint must name the refresh that reached it, got {event}"
    );
    assert_eq!(
        detail_text(case, event, "AutoScalingGroupName"),
        group,
        "case {case:?}: the checkpoint must name the group being refreshed, got {event}"
    );
    assert_eq!(
        detail_text(case, event, "CheckpointPercentage"),
        percentage.to_string(),
        "case {case:?}: the checkpoint must name the threshold reached, got {event}"
    );
    assert_eq!(
        detail_text(case, event, "CheckpointDelay"),
        CHECKPOINT_DELAY_SECONDS.to_string(),
        "case {case:?}: the checkpoint must name the delay the refresh holds for, got {event}"
    );
    assert_eq!(
        event["resources"],
        json!([group_arn]),
        "case {case:?}: the checkpoint must name the group as its resource, got {event}"
    );
}

/// One row of the table of refreshes that reach checkpoints.
struct Row {
    case: &'static str,
    /// How many instances the group holds when the refresh starts.
    capacity: i32,
    /// The group's own `MinSize` and `MaxSize`, which decide whether its capacity has room
    /// above and below it while a replacement is in flight.
    bounds: (i32, i32),
    /// The thresholds the request states.
    thresholds: &'static [i32],
    /// Any further preferences the request states beside them.
    extra: &'static [(&'static str, &'static str)],
    /// The lifecycle hooks the group carries while the refresh runs, each named with the
    /// transition it holds.
    hooks: &'static [(&'static str, &'static str)],
    /// The thresholds the refresh must announce, in order: one per step that crossed any, each
    /// the highest that step crossed.
    announced: &'static [i32],
}

/// RULES 1 and 2: every checkpoint a refresh reaches is announced, once, for the highest
/// threshold the step that reached it crossed.
///
/// Driven row by row by [`assert_row`], whose cases differ along what the rule generalises
/// over: how many instances the group holds (so how far one replacement carries the
/// progress), how many thresholds the request states, and whether a single step crosses one
/// threshold or several at once.
async fn assert_row(row: &Row, index: usize) {
    {
        let case = row.case;
        let (router, url, subnet) = fixture(case).await;
        let group = format!("asg-refresh-checkpoints-{index}");
        let group_arn =
            given_group(&router, case, &group, &subnet, row.capacity, row.bounds).await;
        for (hook, transition) in row.hooks {
            given_hook(&router, case, &group, hook, transition).await;
        }
        let refresh_id = start_refresh(&router, case, &group, row.thresholds, row.extra).await;

        let mut buffer: Vec<Value> = Vec::new();
        let delivered = await_checkpoints(
            &router,
            case,
            &url,
            row.announced.len(),
            &mut buffer,
            &group,
            row.hooks,
        )
        .await;
        let reported: Vec<String> = delivered
            .iter()
            .map(|event| detail_text(case, event, "CheckpointPercentage"))
            .collect();
        let expected: Vec<String> = row
            .announced
            .iter()
            .map(::std::string::ToString::to_string)
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the thresholds {expected:?} to be announced in order, got \
             {reported:?}"
        );
        for (event, percentage) in delivered.iter().zip(row.announced) {
            assert_checkpoint(
                case,
                event,
                (&group, &group_arn, &refresh_id),
                *percentage,
            );
        }

        // The refresh carries on past its last checkpoint and reaches its terminal status, and
        // no further checkpoint is announced: a threshold the progress already passed is not
        // reached again.
        let deadline = Instant::now() + PATIENCE;
        loop {
            let status = refresh_status(&router, case, &group).await;
            if status == SUCCESSFUL {
                break;
            }
            release_holds(&router, case, &group, row.hooks).await;
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the refresh to reach {SUCCESSFUL}, got {status:?}"
            );
            tokio::time::sleep(POLL).await;
        }
        buffer.extend(drain(&router, case, &url).await);
        let all = checkpoints(&buffer);
        assert_eq!(
            all.len(),
            row.announced.len(),
            "case {case:?}: expected exactly {} checkpoint envelopes, got {all:?}",
            row.announced.len()
        );
    }
}

/// RULE 1 over the rows whose steps each cross ONE threshold: the group's size and the number
/// of thresholds stated differ, and each threshold is announced as its step reaches it.
#[tokio::test]
async fn every_checkpoint_a_refresh_reaches_is_announced() {
    let rows = [
        Row {
            case: "one instance and a single threshold at 100",
            capacity: 1,
            bounds: (0, 4),
            thresholds: &[100],
            extra: &[],
            hooks: &[],
            announced: &[100],
        },
        Row {
            case: "two instances, no room either side, and a threshold at each replacement",
            capacity: 2,
            bounds: (2, 2),
            thresholds: &[50, 100],
            extra: &[],
            hooks: &[],
            announced: &[50, 100],
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        assert_row(row, index).await;
    }
}

/// RULE 2 at its own rows, the boundary of rule 1: one replacement carries the progress past
/// TWO of the thresholds stated, and only the higher of them is announced — the lower one the
/// progress had already passed is skipped.
///
/// The rows differ along how far ONE replacement carries the progress — the whole group, or
/// half of it — and over where the skipped threshold sits: the second row is a group of two
/// whose first replacement reaches 50 percent, so a refresh stating a threshold below that
/// (10), one inside it (40) and the 100 its list must end with announces 40 for that
/// replacement and 100 for the one that finishes the group, never the 10 the first replacement
/// had already passed. It runs under the floor a caller states for such a group
/// (`MinHealthyPercentage`, the percentage of the capacity that must keep serving), with no
/// warmup and no skipping, which is the shape a client refreshing a two-instance group under
/// checkpoints sends.
#[tokio::test]
async fn a_step_crossing_two_thresholds_announces_only_the_higher() {
    let rows = [
        Row {
            case: "one instance and two thresholds inside its one replacement",
            capacity: 1,
            bounds: (0, 4),
            thresholds: &[25, 50],
            extra: &[],
            hooks: &[],
            announced: &[50],
        },
        Row {
            case: "two instances, a threshold under the first replacement's progress and one \
                   inside it",
            capacity: 2,
            bounds: (2, 2),
            thresholds: &[10, 40, 100],
            extra: &[
                ("Preferences.MinHealthyPercentage", "50"),
                ("Preferences.InstanceWarmup", "0"),
                ("Preferences.SkipMatching", "false"),
            ],
            hooks: &[],
            announced: &[40, 100],
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        assert_row(row, index).await;
    }
}

/// RULE 1 for a group whose LIFECYCLE HOOKS hold each move a replacement makes — the
/// replacement launched into a launch hook's wait state, the instance it replaces held at a
/// termination hook: the progress is what reaches a threshold, so the hooks change nothing
/// about the announcement.
#[tokio::test]
async fn a_refresh_of_a_group_with_lifecycle_hooks_announces_its_checkpoints() {
    let row = Row {
        case: "one instance replaced behind a launch hook and a termination hook",
        capacity: 1,
        bounds: (0, 4),
        thresholds: &[25, 50],
        extra: &[],
        hooks: &[
            ("launch-hold", "autoscaling:EC2_INSTANCE_LAUNCHING"),
            ("terminate-hold", "autoscaling:EC2_INSTANCE_TERMINATING"),
        ],
        announced: &[50],
    };
    assert_row(&row, 1).await;
}

/// RULE 1 under a refresh that SURGES: the replacement is launched before the instance it
/// replaces is taken out, which is the other order a replacement is made in
/// (`RefreshPreferences$MaxHealthyPercentage`), and the checkpoints are announced just the
/// same — the progress is what reaches a threshold, not the order of the two moves.
#[tokio::test]
async fn a_surging_refresh_announces_its_checkpoints_too() {
    let row = Row {
        case: "one instance replaced with room to surge above the capacity",
        capacity: 1,
        bounds: (1, 4),
        thresholds: &[25, 50],
        extra: &[
            ("Preferences.MinHealthyPercentage", "100"),
            ("Preferences.MaxHealthyPercentage", "200"),
        ],
        hooks: &[],
        announced: &[50],
    };
    assert_row(&row, 0).await;
}

/// RULE 1 for a refresh that moves the group ONTO A DESIRED CONFIGURATION rather than
/// refreshing it onto its own launch source: what reaches a threshold is the progress, so the
/// configuration the replacements launch from changes nothing about the announcement.
#[tokio::test]
async fn a_refresh_onto_a_desired_configuration_announces_its_checkpoints() {
    let row = Row {
        case: "one instance replaced onto a desired configuration",
        capacity: 1,
        bounds: (0, 4),
        thresholds: &[25, 50],
        extra: &[
            (
                "DesiredConfiguration.LaunchTemplate.LaunchTemplateName",
                TEMPLATE,
            ),
            ("DesiredConfiguration.LaunchTemplate.Version", "1"),
        ],
        hooks: &[],
        announced: &[50],
    };
    assert_row(&row, 0).await;
}

/// RULE 3: a refresh stating no threshold announces no checkpoint at all, while the group's
/// own instance lifecycle events go out as ever — so the absence is about the checkpoints and
/// not about a bus nothing reaches.
#[tokio::test]
async fn a_refresh_without_thresholds_announces_no_checkpoint() {
    let case = "one instance and no checkpoint thresholds";
    let (router, url, subnet) = fixture(case).await;
    let group = "asg-refresh-no-checkpoints";
    given_group(&router, case, group, &subnet, 1, (0, 4)).await;
    start_refresh(&router, case, group, &[], &[]).await;

    let deadline = Instant::now() + PATIENCE;
    loop {
        let status = refresh_status(&router, case, group).await;
        if status == SUCCESSFUL {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the refresh to reach {SUCCESSFUL}, got {status:?}"
        );
        tokio::time::sleep(POLL).await;
    }

    let mut buffer: Vec<Value> = Vec::new();
    buffer.extend(drain(&router, case, &url).await);
    assert!(
        buffer
            .iter()
            .any(|event| event["source"] == json!(EVENT_SOURCE)),
        "case {case:?}: the group's own lifecycle events must still reach the queue, got \
         {buffer:?}"
    );
    assert!(
        checkpoints(&buffer).is_empty(),
        "case {case:?}: no {CHECKPOINT_REACHED} envelope may be published, got {buffer:?}"
    );
}
