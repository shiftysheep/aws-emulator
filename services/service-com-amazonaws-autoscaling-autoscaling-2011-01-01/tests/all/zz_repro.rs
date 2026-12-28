// SPDX-License-Identifier: CC0-1.0

//! WHEN the checkpoint a refresh reaches is announced: within the moves ONE replacement takes.
//!
//! The rule under test: a refresh retires each instance replacement in TWO moves — the move its
//! window makes room with, and the move that completes it one span later, which is the span the
//! moved instance's own lifecycle transition takes — so the threshold that replacement's progress
//! reaches is on the account's default event bus, and through a matching rule on its target,
//! within those two moves. The announcement is what starts the delay the refresh then holds for
//! ("the amount of time, in seconds, to wait after a checkpoint before continuing",
//! `smithy_query(query="doc",shape="RefreshPreferences",member="CheckpointDelay")`), so a client
//! that gates a deployment on it has to see it while the refresh is still held rather than a span
//! later.
//!
//! What this suite asserts that [`crate::instance_refresh_checkpoint_events`] does not: that one
//! replacement is made in TWO moves rather than three. That suite (and the crate's other refresh
//! suites) derive their waits from the service's own step count, so they pass whatever that count
//! is; the bound here is WRITTEN OUT — two moves of the service's own replacement span, plus
//! scheduling slack — so a plan that takes a third move for one replacement fails it. The limit
//! under test is that bound; every other limit here is a wait for the CONDITION with generous
//! room, and nothing sleeps outside a poll loop.
//!
//! The envelope's own members are asserted where they belong — the suite named above, and
//! `core/router/tests/all/autoscaling_refresh_checkpoint_event_reaches_its_queue_target.rs` for
//! the whole chain on an authenticating router — so this suite asserts only the threshold it
//! announces and the hold that announcement starts.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;

use crate::support::{borrowed, create_launch_template, p, query, seed_subnets, tag_value};

/// The `detail-type` a reached checkpoint is announced under, written out here rather than
/// imported, so a wrong constant in the implementation cannot make this suite pass.
const CHECKPOINT_REACHED: &str = "EC2 Auto Scaling Instance Refresh Checkpoint Reached";

/// The launch source the group launches from, the rule that delivers its announcements and the
/// group this suite refreshes.
const TEMPLATE: &str = "lt-checkpoint-span";
const RULE: &str = "asg-checkpoint-span";
const GROUP: &str = "asg-checkpoint-span";

/// The thresholds the request states and the delay it holds at each of them for: a group of two
/// under a floor that permits ONE replacement reaches 40 with that replacement, and holds there
/// for the hour the model documents as `CheckpointDelay`'s default — far longer than this suite
/// waits, so the announcement is asserted while the refresh is still held.
const THRESHOLDS: [i32; 3] = [10, 40, 100];
const CHECKPOINT_DELAY: i32 = 3_600;

/// The service's own replacement span and the number of MOVES one replacement takes, written out
/// rather than taken from `autoscaling::state::INSTANCE_REFRESH_REPLACEMENT` and
/// `autoscaling::state::STEPS_PER_REPLACEMENT`: a bound derived from the values under test cannot
/// fail when they change, which is the whole point of this suite.
const REPLACEMENT_SPAN: Duration = Duration::from_secs(3);
const MOVES_PER_REPLACEMENT: u32 = 2;

/// The slack the bound allows on top of those moves: the pump that retires a due instant wakes
/// shortly after it, and each look costs a call. It is well under one further move, so a
/// replacement made in three moves cannot pass as one made in two.
const SCHEDULING_SLACK: Duration = Duration::from_secs(2);

/// How often a wait looks again, and how long a wait that is NOT the bound under test keeps
/// looking.
const POLL: Duration = Duration::from_millis(50);
const PATIENCE: Duration = Duration::from_secs(90);

/// One emulator: Auto Scaling, Amazon EC2, EventBridge and Amazon SQS over ONE shared engine —
/// the four services a published announcement travels through.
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

/// A queue every announcement of this group reaches, and the rule that delivers them to it.
async fn given_rule_and_queue(router: &MultiServiceRouter, case: &str) -> String {
    let pattern = json!({
        "source": ["aws.autoscaling"],
        "detail-type": [CHECKPOINT_REACHED],
        "detail": { "AutoScalingGroupName": [GROUP] },
    })
    .to_string();
    let (status, body) = events(
        router,
        "PutRule",
        json!({ "Name": RULE, "EventPattern": pattern, "State": "ENABLED" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRule answered {status} {body}"
    );
    let (status, body) = sqs(
        router,
        "CreateQueue",
        json!({ "QueueName": "checkpoint-span" }),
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
        router,
        "GetQueueAttributes",
        json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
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
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowEventBridgeDelivery",
            "Effect": "Allow",
            "Principal": { "Service": "events.amazonaws.com" },
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
        }],
    })
    .to_string();
    let (status, body) = sqs(
        router,
        "SetQueueAttributes",
        json!({ "QueueUrl": &url, "Attributes": { "Policy": policy } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SetQueueAttributes answered {status} {body}"
    );
    let (status, body) = events(
        router,
        "PutTargets",
        json!({ "Rule": RULE, "Targets": [{ "Id": "sqs-target", "Arn": &queue_arn }] }),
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
    url
}

/// RULE: the threshold the one permitted replacement reaches is announced within the two moves
/// that replacement takes — and the refresh is then held at the progress it reached.
#[tokio::test]
async fn a_checkpoint_is_announced_within_the_moves_one_replacement_takes() {
    let case = "two instances under a floor that permits one replacement";
    let (router, engine) = emulator();
    create_launch_template(&router, TEMPLATE).await;
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    let url = given_rule_and_queue(&router, case).await;

    // The group, and its two members in service: the refresh's own moves start from here, so the
    // bound below is measured from the call that starts it rather than from this wait.
    let params = vec![
        p("AutoScalingGroupName", GROUP),
        p("MinSize", "2"),
        p("MaxSize", "2"),
        p("DesiredCapacity", "2"),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("VPCZoneIdentifier", &subnet),
        p("HealthCheckGracePeriod", "0"),
    ];
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
    let deadline = Instant::now() + PATIENCE;
    loop {
        let (status, body) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", GROUP)],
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
        if in_service == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected two members in service, got {body}"
        );
        tokio::time::sleep(POLL).await;
    }

    // The refresh, under a floor that permits one replacement at a time.
    let mut params = vec![
        p("AutoScalingGroupName", GROUP),
        p("Preferences.MinHealthyPercentage", "50"),
        p("Preferences.InstanceWarmup", "0"),
        p("Preferences.SkipMatching", "false"),
        p("Preferences.CheckpointDelay", CHECKPOINT_DELAY.to_string()),
    ];
    for (index, threshold) in THRESHOLDS.iter().enumerate() {
        params.push(p(
            &format!("Preferences.CheckpointPercentages.member.{}", index + 1),
            threshold.to_string(),
        ));
    }
    let (status, body) = query(&router, "StartInstanceRefresh", &borrowed(&params)).await;
    let started = Instant::now();
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
    );

    // THE BOUND UNDER TEST: the announcement is on the queue within the two moves the one
    // permitted replacement takes. A plan that takes a third move for it misses this by a whole
    // move, and nothing here calls Auto Scaling meanwhile: a client that waits for a checkpoint
    // watches its queue and nothing else.
    let within = REPLACEMENT_SPAN * MOVES_PER_REPLACEMENT + SCHEDULING_SLACK;
    let deadline = started + within;
    let mut seen: Vec<Value> = Vec::new();
    let announced = loop {
        let (status, body) = sqs(
            &router,
            "ReceiveMessage",
            json!({ "QueueUrl": &url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ReceiveMessage answered {status} {body}"
        );
        for message in body["Messages"].as_array().cloned().unwrap_or_default() {
            let raw = message["Body"].as_str().unwrap_or_default();
            seen.push(serde_json::from_str(raw).unwrap_or(Value::Null));
        }
        if let Some(event) = seen.first().cloned() {
            break event;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the {CHECKPOINT_REACHED} envelope within the \
             {MOVES_PER_REPLACEMENT} moves one replacement takes ({within:?} of the start), got \
             {seen:?}"
        );
        tokio::time::sleep(POLL).await;
    };

    assert_eq!(
        announced["detail"]["CheckpointPercentage"],
        json!("40"),
        "case {case:?}: expected the 40 threshold the one replacement reached, got {announced}"
    );

    // And the refresh is HELD at the progress that replacement made when the announcement
    // arrives: the announcement is what starts the delay, not what ends it.
    let (status, body) = query(
        &router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", GROUP)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceRefreshes expected 200, got {status}: {body}"
    );
    assert_eq!(
        (
            tag_value(&body, "Status"),
            tag_value(&body, "PercentageComplete"),
            tag_value(&body, "InstancesToUpdate"),
        ),
        (
            "InProgress".to_string(),
            "50".to_string(),
            "1".to_string()
        ),
        "case {case:?}: a refresh held at a checkpoint is still replacing, got {body}"
    );
}
