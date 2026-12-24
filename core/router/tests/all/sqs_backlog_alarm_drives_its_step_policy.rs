// SPDX-License-Identifier: CC0-1.0

//! A step scaling policy fired by an alarm over a QUEUE'S OWN backlog series, beside a twin
//! policy whose alarm names a series holding no breach at all.
//!
//! RULE: what an alarm does is decided by the datapoints of the series its configuration names,
//! whoever published them — a client's `PutMetricData` and a service publishing its own resource's
//! measurements are the same series to the evaluation. Amazon SQS publishes each queue's backlog
//! as the `AWS/SQS` gauges dimensioned by the queue
//! (`ApproximateNumberOfMessagesVisible` is "the number of messages available for retrieval from
//! the queue"), so an alarm over the visible backlog of a queue holding more messages than its
//! threshold transitions into `ALARM` and executes the actions that state names — "the actions to
//! execute when this alarm transitions to the ALARM state from any other state"
//! (`PutMetricAlarmInput$AlarmActions`) — which, for a `StepScaling` policy's `PolicyARN`, moves
//! the `ecs:service:DesiredCount` the policy's target scales ("the task count of an ECS service")
//! and records that movement as a scaling activity. An alarm whose named series carries no
//! breaching datapoint invokes nothing: it holds the state its datapoints and its missing-data
//! treatment leave it in — the `INSUFFICIENT_DATA` a create leaves ("When this operation creates
//! an alarm, the alarm state is immediately set to INSUFFICIENT_DATA", `PutMetricAlarm`) for a
//! series nothing publishes at all under the documented default treatment `missing` — and the
//! capacity of the target its policy would scale does not move.
//!
//! The rows differ along what the rule generalises over: WHAT the subject alarm's named series
//! holds while the fed control breaches — nothing at all (a `QueueName` no queue carries, so
//! nothing samples the series), the zeros an idle queue publishes about itself, and the zeros a
//! busy queue's VISIBLE gauge publishes while every one of its messages is counted in the
//! in-flight gauge instead. The capacities and the step sizes vary with them; the fed control is
//! the constant that proves the chain is live at the instant the subject is judged.
//!
//! Why this suite is here rather than beside one service's own: the chain spans four services over
//! one engine — Amazon SQS publishes the backlog, CloudWatch grades it, Application Auto Scaling
//! decides the movement and Amazon ECS holds the task count it moves.
//!
//! Nothing here waits a fixed span. The gauges are sampled once a minute, so a reading the test
//! needs is made DUE through the engine seam and taken by one SQS call, and every wait polls for
//! the CONDITION — the alarm's state, the capacity the owning service reports — until a generous
//! deadline, so a loaded machine cannot turn a slow leg into a failure.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The namespace, dimension and metric names under test, read from the publishing service's own
// rule so this suite and the publisher cannot disagree about which series is meant.
use service_com_amazonaws_sqs_amazonsqs::state::queue_depth_metrics::{
    APPROXIMATE_NUMBER_OF_MESSAGES_VISIBLE, NAMESPACE as SQS_NAMESPACE, QUEUE_NAME_DIMENSION,
};

// The ONE emulator, SQS/CloudWatch callers and queue-reading seam this test crate keeps for the
// `AWS/SQS` series (`all/sqs_queue_metric_series.rs`), reused rather than written again.
use crate::sqs_queue_metric_series::{cloudwatch, emulator, given_queue, rpc, sqs, take_reading};

/// The Region the shared callers sign for, which the container instance's identity document also
/// names.
const REGION: &str = "us-east-1";

/// The account that document is read for, which is the account every emulated ARN carries
/// (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The ECS cluster, task-definition family and container every row creates. Each row builds its
/// own emulator, so the names are the same from row to row.
const CLUSTER: &str = "backlogstep";
const FAMILY: &str = "backlogstepfamily";
const CONTAINER: &str = "worker";

/// The namespace and dimension both targets are registered in: "ecs:service:DesiredCount — The
/// task count of an ECS service" (`RegisterScalableTarget$ScalableDimension`).
const NAMESPACE: &str = "ecs";
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The window both targets are registered with: both bounds leave every row's step room, so no
/// row's movement is held at a bound.
const MIN_CAPACITY: i64 = 1;
const MAX_CAPACITY: i64 = 8;

/// How many messages the CONTROL queue is given, and how many the subject queue is given in the
/// row whose messages are all with a consumer. Both are inside the ten a single poll may take
/// ("Valid values: 1 to 10", `ReceiveMessageRequest$MaxNumberOfMessages`).
const CONTROL_BACKLOG: i64 = 4;
const SUBJECT_BACKLOG: i64 = 3;

/// The backlog both alarms compare against: below every queue depth this suite puts in a control
/// queue and at or above every depth a subject's series reports.
const THRESHOLD: f64 = 1.0;

/// The cadence both alarms are evaluated at, in seconds: the resolution these gauges are
/// published at, so each period a reading falls in carries exactly one of them.
const ALARM_PERIOD: i64 = 60;

/// How long a consumer holds the messages it took, in seconds — far longer than a row lives, so
/// the row whose backlog is in flight keeps it there for every reading it takes.
const VISIBILITY_TIMEOUT: i64 = 600;

/// The wait each policy asks for, in seconds: "the amount of time, in seconds, to wait for a
/// previous scaling activity to take effect" (`StepScalingPolicyConfiguration$Cooldown`). Longer
/// than a row lives, so the one movement a row's control drives is the only one its log can hold.
const COOLDOWN: i64 = 900;

/// The `StateValue` values this suite reads
/// (`smithy_query(query="shape", shape="StateValue")`: `OK | ALARM | INSUFFICIENT_DATA`).
const ALARM_STATE: &str = "ALARM";
const OK: &str = "OK";
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// The `Description` an activity that SET a capacity carries, as its opening text.
const COUNT_SET: &str = "Setting desired count to";

/// How often a poll looks again, how long one waiting for an alarm's own evaluation keeps
/// looking, and how long one waiting for the movement that follows it keeps looking.
///
/// The alarm's wait is the generous one: a reading lands in the period the clock is in, and
/// nothing of that period is graded until it closes, so the leg is owed up to one period.
const POLL: Duration = Duration::from_millis(500);
const ALARM_BUDGET: Duration = Duration::from_secs(90);
const MOVEMENT_BUDGET: Duration = Duration::from_secs(30);

/// What the SUBJECT alarm of one row watches.
#[derive(Debug, Clone, Copy)]
enum Subject {
    /// A `QueueName` no queue carries: nothing samples a queue this store does not hold, so the
    /// series has no datapoint at all.
    Unpublished,
    /// A queue that exists and was never sent to, which reports zero in its depth gauges.
    Idle,
    /// A queue whose every message is with a consumer, so its VISIBLE gauge reports zero while
    /// the in-flight gauge counts them.
    InFlight,
}

/// One row: what the subject alarm watches, the state that leaves it in, and the capacities.
#[derive(Debug)]
struct Row {
    case: &'static str,
    subject: Subject,
    /// The `StateValue` the subject alarm holds while the control breaches.
    subject_state: &'static str,
    /// The `desiredCount` both services are created with, inside the registered window.
    starting: i64,
    /// The `ScalingAdjustment` of the control policy's single step.
    control_adjustment: i64,
    /// The `ScalingAdjustment` of the subject policy's single step — a different size, so a step
    /// it took could not be mistaken for the control's.
    subject_adjustment: i64,
}

/// One twin of a row: the ECS service whose task count its policy scales, the queue whose backlog
/// its alarm watches, and the names of that policy and alarm.
struct Twin {
    service: &'static str,
    queue: &'static str,
    policy: &'static str,
    alarm: &'static str,
}

/// The twin that IS fed: the positive control of every row.
const CONTROL: Twin = Twin {
    service: "controlworker",
    queue: "backlogstep-control",
    policy: "control-scale-out",
    alarm: "backlogstep-control-alarm",
};

/// The twin under test, whose alarm names a series holding no breach.
const SUBJECT: Twin = Twin {
    service: "subjectworker",
    queue: "backlogstep-subject",
    policy: "subject-scale-out",
    alarm: "backlogstep-subject-alarm",
};

/// One Amazon ECS call that must answer 200.
async fn ecs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        "1.1",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon ECS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// One Application Auto Scaling call that must answer 200.
async fn aas(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(
        router,
        "application-autoscaling",
        "AnyScaleFrontendService",
        "1.1",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Application Auto Scaling {operation}, got {status} \
         with {parsed}"
    );
    parsed
}

/// The `ResourceId` an `ecs:service:DesiredCount` target names one twin's service by: "the
/// resource type is service and the unique identifier is the cluster name and service name".
fn resource_id(twin: &Twin) -> String {
    format!("service/{CLUSTER}/{}", twin.service)
}

/// The three identity members of one twin's scalable target.
fn target(twin: &Twin) -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": resource_id(twin),
        "ScalableDimension": DIMENSION,
    })
}

/// The cluster, the instance its tasks are placed on, the revision they run and both twins'
/// services, which differ in nothing but their names.
async fn given_estate(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    ecs(router, case, "CreateCluster", &json!({"clusterName": CLUSTER})).await;
    ecs(
        router,
        case,
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/docker/library/busybox:1.36",
                "memory": 128,
            }],
        }),
    )
    .await;
    // "The EC2 launch type runs your tasks on Amazon EC2 instances registered to your cluster",
    // so the cluster is given one to place them on, the way the container agent registers it.
    let identity_document = json!({
        "instanceId": "i-0bac710900dbeef0",
        "region": REGION,
        "accountId": ACCOUNT,
        "imageId": "ami-00000000000000001",
        "instanceType": "m5.large",
        "availabilityZone": format!("{REGION}a"),
    })
    .to_string();
    ecs(
        router,
        case,
        "RegisterContainerInstance",
        &json!({
            "cluster": CLUSTER,
            "instanceIdentityDocument": identity_document,
            // What a signature IS of cannot be checked without the key that produced it; this is
            // base64 text of the length a 2048-bit signature has.
            "instanceIdentityDocumentSignature": "ZXhhbXBsZQ".repeat(35),
        }),
    )
    .await;
    for twin in [&CONTROL, &SUBJECT] {
        ecs(
            router,
            case,
            "CreateService",
            &json!({
                "cluster": CLUSTER,
                "serviceName": twin.service,
                "taskDefinition": FAMILY,
                "launchType": "EC2",
                "desiredCount": row.starting,
            }),
        )
        .await;
    }
}

/// Register one twin's scalable target, put its step scaling policy and create the alarm whose
/// `AlarmActions` name that policy over `watched`'s visible backlog.
async fn given_policy(router: &MultiServiceRouter, row: &Row, twin: &Twin, adjustment: i64) {
    let case = row.case;
    let mut registration = target(twin);
    registration["MinCapacity"] = json!(MIN_CAPACITY);
    registration["MaxCapacity"] = json!(MAX_CAPACITY);
    aas(router, case, "RegisterScalableTarget", &registration).await;

    let mut request = target(twin);
    request["PolicyName"] = json!(twin.policy);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        "Cooldown": COOLDOWN,
        // "If the metric value is above the breach threshold, the lower bound is inclusive": the
        // step of a scale-out is an interval of the difference ABOVE the threshold.
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0.0,
            "ScalingAdjustment": adjustment,
        }],
    });
    let put = aas(router, case, "PutScalingPolicy", &request).await;
    let policy_arn = put["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {put}"))
        .to_string();

    cloudwatch(
        router,
        case,
        "PutMetricAlarm",
        &json!({
            "AlarmName": twin.alarm,
            "Namespace": SQS_NAMESPACE,
            "MetricName": APPROXIMATE_NUMBER_OF_MESSAGES_VISIBLE,
            "Dimensions": [{"Name": QUEUE_NAME_DIMENSION, "Value": twin.queue}],
            // A gauge's `Maximum` over a period is what the queue stood at in it, which is the
            // backlog a client watching it alarms on.
            "Statistic": "Maximum",
            "Period": ALARM_PERIOD,
            "EvaluationPeriods": 1,
            "DatapointsToAlarm": 1,
            "Threshold": THRESHOLD,
            "ComparisonOperator": "GreaterThanThreshold",
            "AlarmActions": [policy_arn],
        }),
    )
    .await;
}

/// Send `count` messages to the queue at `url`, the work a queue's backlog IS.
async fn send_backlog(router: &MultiServiceRouter, case: &str, url: &str, count: i64) {
    for index in 0..count {
        sqs(
            router,
            case,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": format!("unit of work {index}")}),
        )
        .await;
    }
}

/// Hand every message of the queue at `url` to a consumer and keep it there, so the queue's
/// VISIBLE gauge reports none of them.
async fn take_delivery(router: &MultiServiceRouter, case: &str, url: &str, count: i64) {
    let taken = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": count,
            "VisibilityTimeout": VISIBILITY_TIMEOUT,
        }),
    )
    .await;
    let messages = taken["Messages"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        messages.len() as i64,
        count,
        "case {case:?}: expected the consumer to take all {count} message(s), got {taken}"
    );
}

/// The `StateValue` CloudWatch reports for `alarm`.
async fn alarm_state(router: &MultiServiceRouter, case: &str, alarm: &str) -> String {
    let described = cloudwatch(
        router,
        case,
        "DescribeAlarms",
        &json!({"AlarmNames": [alarm]}),
    )
    .await;
    described["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `desiredCount` Amazon ECS reports for one twin's service: the capacity its dimension
/// scales.
async fn desired_count(router: &MultiServiceRouter, case: &str, twin: &Twin) -> i64 {
    let described = ecs(
        router,
        case,
        "DescribeServices",
        &json!({"cluster": CLUSTER, "services": [twin.service]}),
    )
    .await;
    described["services"][0]["desiredCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a desiredCount, got {described}"))
}

/// One twin's scaling-activity log, including the activities that scaled nothing.
async fn activities(router: &MultiServiceRouter, case: &str, twin: &Twin) -> Vec<Value> {
    let mut request = target(twin);
    request["IncludeNotScaledActivities"] = json!(true);
    let body = aas(router, case, "DescribeScalingActivities", &request).await;
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ScalingActivities list, got {body}"))
}

/// The activities of a log that SET a capacity, by the description such a movement carries.
fn movements(listed: &[Value]) -> Vec<Value> {
    listed
        .iter()
        .filter(|activity| {
            activity["Description"]
                .as_str()
                .is_some_and(|text| text.starts_with(COUNT_SET))
        })
        .cloned()
        .collect()
}

/// Re-read `alarm` until it reports `wanted`, taking a fresh reading of every queue on each look.
/// Answers what it last read.
async fn until_alarm_state(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    alarm: &str,
    wanted: &str,
) -> String {
    let deadline = Instant::now() + ALARM_BUDGET;
    let mut last = alarm_state(router, case, alarm).await;
    while last != wanted && Instant::now() < deadline {
        tokio::time::sleep(POLL).await;
        take_reading(router, engine, case).await;
        last = alarm_state(router, case, alarm).await;
    }
    last
}

/// Re-read one twin's service until it reports `wanted` tasks. Answers what it last read.
async fn until_desired_count(
    router: &MultiServiceRouter,
    case: &str,
    twin: &Twin,
    wanted: i64,
) -> i64 {
    let deadline = Instant::now() + MOVEMENT_BUDGET;
    let mut last = desired_count(router, case, twin).await;
    while last != wanted && Instant::now() < deadline {
        tokio::time::sleep(POLL).await;
        last = desired_count(router, case, twin).await;
    }
    last
}

/// Drive ONE row end to end: the control queue's backlog breaches its alarm and the step its
/// policy names moves that service's task count, while the subject alarm holds the state its own
/// series leaves it in and the service its policy would scale does not move.
async fn backlog_breach_fires_only_the_fed_policy(row: &Row) {
    let case = row.case;
    let scaled = row.starting + row.control_adjustment;
    let (router, engine) = emulator();
    given_estate(&router, row).await;

    // The queues: the control's, and — for every row whose subject names one — the subject's.
    let control_url = given_queue(&router, case, CONTROL.queue, &json!({})).await;
    let subject_url = match row.subject {
        Subject::Unpublished => None,
        Subject::Idle | Subject::InFlight => {
            Some(given_queue(&router, case, SUBJECT.queue, &json!({})).await)
        }
    };

    send_backlog(&router, case, &control_url, CONTROL_BACKLOG).await;
    if let (Subject::InFlight, Some(url)) = (row.subject, subject_url.as_deref()) {
        send_backlog(&router, case, url, SUBJECT_BACKLOG).await;
        take_delivery(&router, case, url, SUBJECT_BACKLOG).await;
    }

    given_policy(&router, row, &CONTROL, row.control_adjustment).await;
    given_policy(&router, row, &SUBJECT, row.subject_adjustment).await;

    // Both services hold the count they were created with: a registration inside the window moves
    // nothing.
    for twin in [&CONTROL, &SUBJECT] {
        let held = desired_count(&router, case, twin).await;
        assert_eq!(
            held, row.starting,
            "case {case:?}: expected {} to hold the {} task(s) it was created with, got {held}",
            twin.service, row.starting
        );
    }

    // The positive control: the backlog the queue publishes about itself breaches, and the step
    // its policy names moves the task count Amazon ECS holds.
    take_reading(&router, &engine, case).await;
    let breached = until_alarm_state(&router, &engine, case, CONTROL.alarm, ALARM_STATE).await;
    assert_eq!(
        breached, ALARM_STATE,
        "case {case:?}: expected the alarm over the backlog of {} to breach, got {breached:?}",
        CONTROL.queue
    );
    let moved = until_desired_count(&router, case, &CONTROL, scaled).await;
    assert_eq!(
        moved, scaled,
        "case {case:?}: expected the breach to move {} to {scaled} task(s), got {moved}",
        CONTROL.service
    );
    let control_log = activities(&router, case, &CONTROL).await;
    let control_movements = movements(&control_log);
    assert_eq!(
        control_movements.len(),
        1,
        "case {case:?}: expected the control target to record the one movement it made, got \
         {control_log:?}"
    );
    let cause = control_movements[0]["Cause"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Cause, got {control_movements:?}"))
        .to_string();
    for named in [CONTROL.alarm, ALARM_STATE, CONTROL.policy] {
        assert!(
            cause.contains(named),
            "case {case:?}: expected the Cause to name {named:?}, got {cause:?}"
        );
    }

    // The subject, judged at the instant its control has already scaled: its alarm holds the
    // state its own series leaves it in, and never `ALARM`.
    let subject_state =
        until_alarm_state(&router, &engine, case, SUBJECT.alarm, row.subject_state).await;
    assert_eq!(
        subject_state, row.subject_state,
        "case {case:?}: expected the alarm over a series holding no breach to report {:?}, got \
         {subject_state:?}",
        row.subject_state
    );
    assert_ne!(
        subject_state, ALARM_STATE,
        "case {case:?}: an alarm whose series carries no breaching datapoint has not breached, \
         got {subject_state:?}"
    );

    // Its service keeps the count it was created with, and nothing in its log set a capacity.
    let held = desired_count(&router, case, &SUBJECT).await;
    assert_eq!(
        held, row.starting,
        "case {case:?}: expected {} to hold its {} task(s), got {held}",
        SUBJECT.service, row.starting
    );
    let subject_log = activities(&router, case, &SUBJECT).await;
    let subject_movements = movements(&subject_log);
    assert!(
        subject_movements.is_empty(),
        "case {case:?}: expected the subject target to record no movement, got \
         {subject_movements:?}"
    );

    // And reading any of it leaves the next reader the same answer.
    let again = activities(&router, case, &SUBJECT).await;
    assert_eq!(
        again, subject_log,
        "case {case:?}: expected a second read of the subject's log to answer identically, got \
         {again:?}"
    );
    let held_again = desired_count(&router, case, &SUBJECT).await;
    assert_eq!(
        held_again, held,
        "case {case:?}: expected a second read of {} to answer identically, got {held_again}",
        SUBJECT.service
    );
}

/// The row whose subject alarm names a queue that does not exist: nothing samples it, so the
/// series has no datapoint and the default treatment leaves the alarm undecided.
#[tokio::test]
async fn a_backlog_alarm_over_a_series_no_queue_publishes_applies_no_step() {
    backlog_breach_fires_only_the_fed_policy(&Row {
        case: "a subject alarm over the backlog of a queue no CreateQueue made",
        subject: Subject::Unpublished,
        subject_state: INSUFFICIENT_DATA,
        starting: 1,
        control_adjustment: 1,
        subject_adjustment: 3,
    })
    .await;
}

/// The row whose subject alarm watches a queue nothing was ever sent to: it publishes zero, which
/// is a decided state and still not one that executes an alarm action.
#[tokio::test]
async fn an_idle_queues_backlog_applies_no_step() {
    backlog_breach_fires_only_the_fed_policy(&Row {
        case: "a subject alarm over the backlog of a queue nothing was sent to",
        subject: Subject::Idle,
        subject_state: OK,
        starting: 2,
        control_adjustment: 2,
        subject_adjustment: 4,
    })
    .await;
}

/// The row whose subject queue holds work, all of it with a consumer: the VISIBLE gauge the alarm
/// watches reports none of those messages, so that alarm applies no step either.
#[tokio::test]
async fn a_backlog_that_is_all_in_flight_applies_no_step() {
    backlog_breach_fires_only_the_fed_policy(&Row {
        case: "a subject alarm over the visible backlog of a queue whose messages are in flight",
        subject: Subject::InFlight,
        subject_state: OK,
        starting: 1,
        control_adjustment: 3,
        subject_adjustment: 2,
    })
    .await;
}
