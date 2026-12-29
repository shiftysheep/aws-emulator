// SPDX-License-Identifier: CC0-1.0

//! A QUEUE target's occurrence is performed by the emulator a client STARTS: the built binary,
//! on its own port, with request authentication on, reached over TLS with SigV4-signed calls.
//!
//! RULE: at the instant its `ScheduleExpression` names — and never before it — an `ENABLED`
//! schedule whose `Target.Arn` names an Amazon SQS queue acts as `Target.RoleArn` and issues
//! `sqs:SendMessage` to that queue with `MessageBody` equal to `Target.Input` verbatim. A FIFO
//! queue's send carries the message group its `Target.SqsParameters` states — `SqsParameters`
//! is "the templated target type for the Amazon SQS `SendMessage` API operation. Contains the
//! message group ID to use when the target is a FIFO queue" and `MessageGroupId` is "the FIFO
//! message group ID to use as the target" (`smithy_query(query="shape",
//! shape="com.amazonaws.scheduler#SqsParameters")`) — and a standard queue's send carries no
//! such attribute at all. Neither half depends on anybody WATCHING the queue: an occurrence is
//! owed to the clock, so it is performed whether or not a consumer has called.
//!
//! What this suite adds to the invocation suites of the owning crate
//! (`services/service-com-amazonaws-scheduler-awschronosservice/tests/all/queue_target_message_group.rs`,
//! `.../queue_target_long_poll_consumer.rs`, `.../owed_occurrences_reach_a_watching_consumer.rs`),
//! which drive the same rule over a router assembled inside the test process, is the
//! configuration a client really runs: the credentials are verified, each call arrives over its
//! own TLS connection, the invocations are made on the binary's own multi-thread runtime, and
//! one process serves every call. A delivery that holds in process and not on the started
//! binary is a failure this suite reports rather than one only a client sees.
//!
//! The rows span the class rather than one case: they differ along the kind of queue (FIFO and
//! standard), along what the accepted write states for `Target.SqsParameters` (a group, a group
//! as long as the member takes, no block at all, a block stating no group), along the schedule
//! group the pair is written in (a created one and the built-in one) and along the form of the
//! payload (JSON, plain text and the one character `Input`'s own `@length` minimum admits).
//! Beside each accepted write stands the twin the very same queue refuses, so the refusal legs
//! the recorded checks assert first are driven here too.
//!
//! Nothing here waits for a fixed span and nothing asserts on the clock: the consumer makes NO
//! call at all until the instant the expressions name — the position a client of a time-based
//! service is in — and then looks again for the delivery until a generous deadline, which ends
//! as soon as the message is there.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};

/// How far ahead of the writes the rows state their one occurrence: room for every row's two
/// writes and reads over TLS on a loaded host, so the instant is still ahead while they are
/// made. Not a latency expectation — a row whose instant the host reaches first simply skips
/// the before-the-instant read.
const LEAD: u64 = 20;

/// How long a row keeps looking for its delivery once the instant has passed: generous room for
/// the invocation and the in-process call, not a latency expectation. The wait ends as soon as
/// the message is there.
const PATIENCE: Duration = Duration::from_secs(60);

/// How often the suite looks again while waiting for the instant or for the delivery.
const LOOK_INTERVAL: Duration = Duration::from_millis(250);

/// `MessageGroupId` as Amazon SQS's own `ReceiveMessage` reports it: the message system
/// attribute a FIFO send records on the message.
const MESSAGE_GROUP_ID_ATTRIBUTE: &str = "MessageGroupId";

/// `MessageGroupId`'s own `@length` maximum (`smithy_query(query="shape",
/// shape="com.amazonaws.scheduler#SqsParameters")`: `MessageGroupId` is `length 1..128`).
const LONGEST_MESSAGE_GROUP_ID: usize = 128;

/// The group a write that names none lands in.
const BUILT_IN_GROUP: &str = "default";

/// The group the rows that name one are written in, created by this suite.
const CREATED_GROUP: &str = "started-queue-target-group";

/// The schedule nobody watches the target of: its `ActionAfterCompletion` is `DELETE`, so its
/// removal is what says its occurrence was performed, and it is pointed at a queue of its own so
/// that what the rows' queues hold stays each row's alone.
const UNWATCHED_SCHEDULE: &str = "unwatched";

/// The queue that schedule's occurrence is handed to.
const UNWATCHED_QUEUE: &str = "started-unwatched";

/// What a write states for `Target.SqsParameters`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parameters {
    /// No block at all.
    Absent,
    /// The block, stating no message group.
    WithoutGroup,
    /// The block, stating this message group.
    Group(&'static str),
    /// The block, stating a group as long as the member takes.
    LongestGroup,
}

/// One row: the queue a pair of schedules points at, what the ACCEPTED one of the pair states,
/// the group the pair is written in, and the payload the accepted one hands its target.
struct Row {
    case: &'static str,
    /// The target queue's name, whose `.fifo` suffix decides which kind of queue it is.
    queue: &'static str,
    parameters: Parameters,
    /// The schedule group the pair is written in, `None` for a write naming none at all.
    group: Option<&'static str>,
    /// `Target.Input`, which is what the delivered message's body has to be, verbatim.
    input: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a FIFO queue in a created group, whose target states a message group",
        queue: "started-orders.fifo",
        parameters: Parameters::Group("billing"),
        group: Some(CREATED_GROUP),
        input: "{\"order\":\"ord-nightly\"}",
    },
    Row {
        case: "a FIFO queue in the built-in group, stating a group as long as the member takes",
        queue: "started-roll-ups.fifo",
        parameters: Parameters::LongestGroup,
        group: None,
        input: "a payload that is no JSON at all",
    },
    Row {
        case: "a standard queue in a created group, whose target states no parameters",
        queue: "started-jobs",
        parameters: Parameters::Absent,
        group: Some(CREATED_GROUP),
        input: "{\"job\":\"nightly-fan-out\"}",
    },
    Row {
        // `Input`'s own `@length` minimum is 1 (`smithy_query(query="operation",
        // operation="CreateSchedule")`), so one character is as little as a schedule may hand
        // its target.
        case: "a standard queue in the built-in group, whose block states no group",
        queue: "started-plain",
        parameters: Parameters::WithoutGroup,
        group: None,
        input: "x",
    },
];

/// One Amazon SQS call over the started emulator's TLS endpoint, answered as its parsed body.
fn sqs(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, text) = emulator.rpc(
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

/// One EventBridge Scheduler call, which that service binds to a REST route.
fn scheduler(emulator: &Started, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let payload = body
        .map(|body| body.to_string().into_bytes())
        .unwrap_or_default();
    let (status, text) = emulator.call(
        "scheduler",
        method,
        path,
        &[("content-type", "application/json")],
        payload,
    );
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

/// One IAM call over its own form wire.
fn iam(emulator: &Started, case: &str, action: &str, params: &[(&str, &str)]) {
    let (status, answered) = emulator.form_call("iam", "2010-05-08", action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: iam {action} answered {status} {answered}"
    );
}

/// The error CODE a refusal names, as this service's wire reports it.
fn error_code(answered: &Value) -> String {
    let named = answered["__type"].as_str().unwrap_or_default();
    named.rsplit('#').next().unwrap_or_default().to_string()
}

/// The error MESSAGE a refusal carries, under either spelling of the member.
fn error_message(answered: &Value) -> String {
    answered["Message"]
        .as_str()
        .or_else(|| answered["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// Whether the row's queue is a FIFO one, which is what its name's suffix says.
fn is_fifo(row: &Row) -> bool {
    row.queue.ends_with(".fifo")
}

/// The group the row's pair really lives in.
fn group_of(row: &Row) -> &str {
    row.group.unwrap_or(BUILT_IN_GROUP)
}

/// The block a write states for `parameters`, or `None` for one stating no block at all.
fn parameters_body(parameters: Parameters) -> Option<Value> {
    match parameters {
        Parameters::Absent => None,
        Parameters::WithoutGroup => Some(json!({})),
        Parameters::Group(group) => Some(json!({ "MessageGroupId": group })),
        Parameters::LongestGroup => {
            Some(json!({ "MessageGroupId": "g".repeat(LONGEST_MESSAGE_GROUP_ID) }))
        }
    }
}

/// The message group the row's accepted write states, which is the group its delivery has to be
/// made under — `None` for a write stating none, whose delivery carries no such attribute.
fn message_group_of(parameters: Parameters) -> Option<String> {
    match parameters {
        Parameters::Absent | Parameters::WithoutGroup => None,
        Parameters::Group(group) => Some(group.to_string()),
        Parameters::LongestGroup => Some("g".repeat(LONGEST_MESSAGE_GROUP_ID)),
    }
}

/// What the row's TWIN states: the parameters that row's own queue will not take — none at all
/// for a FIFO queue, whose `SendMessage` cannot be made without a group, and a group for a
/// standard queue, whose `SendMessage` has nothing to do with one.
fn twin_parameters(row: &Row) -> Parameters {
    if is_fifo(row) {
        Parameters::Absent
    } else {
        Parameters::Group("tenant-a")
    }
}

/// The sentence the row's twin is refused with, as this service words it.
fn twin_refusal(row: &Row) -> String {
    if is_fifo(row) {
        "Parameters not valid due to the following reason: Parameters SqsParameters must be \
         specified."
            .to_string()
    } else {
        "Parameters MessageGroupId not valid for the target.".to_string()
    }
}

/// One write of a row: its one occurrence at `at`, pointed at `queue_arn` under `role`, stating
/// `parameters`.
fn write_body(
    row: &Row,
    queue_arn: &str,
    role: &str,
    parameters: Parameters,
    at: SystemTime,
) -> Value {
    let mut target = json!({ "Arn": queue_arn, "RoleArn": role, "Input": row.input });
    if let Some(block) = parameters_body(parameters) {
        target["SqsParameters"] = block;
    }
    let mut body = json!({
        "ScheduleExpression": format!("at({})", at_expression_body(at)),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "ActionAfterCompletion": "NONE",
        "State": "ENABLED",
        "Target": target,
    });
    if let Some(group) = row.group {
        body["GroupName"] = json!(group);
    }
    body
}

/// The instant `seconds` ahead of the clock, at the second an `at(...)` expression states.
fn seconds_from_now(seconds: u64) -> SystemTime {
    let ahead = SystemTime::now() + Duration::from_secs(seconds);
    let whole = ahead
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(whole)
}

/// `at(...)`'s body as a client writes one: the instant without a zone offset, which is how
/// EventBridge Scheduler states a one-time expression.
fn at_expression_body(at: SystemTime) -> String {
    let rendered = ::aws_smithy_types::DateTime::from(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("a renderable instant");
    rendered.trim_end_matches('Z').to_string()
}

/// The row's target queue, created, and the `(url, ARN)` a client and a schedule name it by.
///
/// A name ending in `.fifo` is created as a FIFO queue with content-based deduplication, which
/// is what a queue a schedule targets has to carry: a schedule's target states no deduplication
/// id of its own.
fn given_queue(emulator: &Started, case: &str, name: &str) -> (String, String) {
    let attributes = if name.ends_with(".fifo") {
        json!({ "FifoQueue": "true", "ContentBasedDeduplication": "true" })
    } else {
        json!({})
    };
    let (status, created) = sqs(
        emulator,
        "CreateQueue",
        &json!({ "QueueName": name, "Attributes": attributes }),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateQueue answered {status} {created}"
    );
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let (status, attributes) = sqs(
        emulator,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueueAttributes answered {status} {attributes}"
    );
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    (url, arn)
}

/// A role EventBridge Scheduler may assume, granted `sqs:SendMessage` on `queues` and nothing
/// else — the execution role AWS documents for a queue target, scoped by the confused-deputy
/// guard its trust policy carries.
fn given_execution_role(
    emulator: &Started,
    case: &str,
    name: &str,
    account: &str,
    queues: &[&str],
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "scheduler.amazonaws.com" },
            "Action": "sts:AssumeRole",
            "Condition": { "StringEquals": { "aws:SourceAccount": account } },
        }],
    })
    .to_string();
    iam(
        emulator,
        case,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    );
    let grant = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "sqs:SendMessage",
            "Resource": queues,
        }],
    })
    .to_string();
    iam(
        emulator,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "send-to-the-target-queues"),
            ("PolicyDocument", &grant),
        ],
    );
    format!("arn:aws:iam::{account}:role/{name}")
}

/// What the queue at `url` holds right now, with the message SYSTEM attributes each carries —
/// the group a FIFO send recorded among them. The messages are left on the queue, so a later
/// look still sees them.
fn held(emulator: &Started, case: &str, url: &str) -> Vec<Value> {
    let (status, received) = sqs(
        emulator,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "VisibilityTimeout": 0,
            "MessageSystemAttributeNames": ["All"],
        }),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {received}"
    );
    received["Messages"].as_array().cloned().unwrap_or_default()
}

/// Every row: the occurrence of a one-time schedule pointed at a queue reaches that queue on the
/// started binary, carrying the schedule's own `Input` and the message group its queue takes —
/// beside the twin the very same queue refused, and with nobody watching the queue until the
/// instant.
#[test]
fn a_queue_targets_occurrence_reaches_its_queue_on_the_started_binary() {
    let emulator = Started::start();
    let table = "the started queue-target table";

    // One queue per row, so what each row's occurrence delivered is read on its own.
    let queues: Vec<(String, String)> = ROWS
        .iter()
        .map(|row| given_queue(&emulator, row.case, row.queue))
        .collect();
    let account = queues
        .first()
        .and_then(|(_, arn)| arn.split(':').nth(4))
        .unwrap_or_else(|| panic!("case {table:?}: no account in the first queue's ARN"))
        .to_string();
    let (_, unwatched_arn) = given_queue(&emulator, table, UNWATCHED_QUEUE);
    let arns: Vec<&str> = queues
        .iter()
        .map(|(_, arn)| arn.as_str())
        .chain(::std::iter::once(unwatched_arn.as_str()))
        .collect();
    let role = given_execution_role(
        &emulator,
        table,
        "started-queue-target-role",
        &account,
        &arns,
    );

    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedule-groups/{CREATED_GROUP}"),
        Some(json!({ "ClientToken": "started-queue-target-group-token" })),
    );
    assert_eq!(
        status, 200,
        "case {table:?}: CreateScheduleGroup answered {status} {created}"
    );

    // One instant for every row, so the whole table is observed through ONE wait.
    let at = seconds_from_now(LEAD);

    // One more schedule at that same instant, whose `ActionAfterCompletion` is `DELETE`: it
    // stops resolving only once its occurrence has been handed to its target, so its removal
    // is what says the occurrence was performed — read through this service's own API, with no
    // call on the target queue in between.
    let (status, answered) = scheduler(
        &emulator,
        "POST",
        &format!("/schedules/{UNWATCHED_SCHEDULE}"),
        Some(json!({
            "ScheduleExpression": format!("at({})", at_expression_body(at)),
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "ActionAfterCompletion": "DELETE",
            "State": "ENABLED",
            "Target": {
                "Arn": unwatched_arn,
                "RoleArn": role,
                "Input": "{\"order\":\"unwatched\"}",
            },
        })),
    );
    assert_eq!(
        status, 200,
        "case {table:?}: CreateSchedule answered {status} {answered} for the unwatched schedule"
    );

    for (index, (row, (_, queue_arn))) in ROWS.iter().zip(&queues).enumerate() {
        let case = row.case;
        let accepted = format!("delivering-{index}");
        let refused = format!("refused-{index}");
        let group = group_of(row);

        let (status, answered) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{accepted}"),
            Some(write_body(row, queue_arn, &role, row.parameters, at)),
        );
        let arn = format!("arn:aws:scheduler:{REGION}:{account}:schedule/{group}/{accepted}");
        assert_eq!(
            (status, answered["ScheduleArn"].as_str()),
            (200, Some(arn.as_str())),
            "case {case:?}: expected the agreeing write stored as {arn:?}, got {status} {answered}"
        );

        // The twin, whose parameters the very same queue will not take.
        let (status, refusal) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{refused}"),
            Some(write_body(row, queue_arn, &role, twin_parameters(row), at)),
        );
        let expected = twin_refusal(row);
        assert_eq!(
            (
                status,
                error_code(&refusal).as_str(),
                error_message(&refusal).as_str()
            ),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected the twin refused with the rule's own sentence, got {status} \
             {refusal}"
        );
        let (status, missing) = scheduler(
            &emulator,
            "GET",
            &format!("/schedules/{refused}?groupName={group}"),
            None,
        );
        assert_eq!(
            (
                status,
                error_code(&missing).as_str(),
                error_message(&missing).as_str()
            ),
            (
                404,
                "ResourceNotFoundException",
                format!("Schedule {refused} does not exist.").as_str()
            ),
            "case {case:?}: a refused twin must store nothing, got {status} {missing}"
        );
    }

    // Nothing has been delivered yet, so what arrives below is the occurrence and not the write.
    // Read only while the instant is still ahead, so a host slow enough to reach it first is not
    // asserted against.
    if SystemTime::now() < at {
        for (row, (url, _)) in ROWS.iter().zip(&queues) {
            let early = held(&emulator, row.case, url);
            assert!(
                early.is_empty(),
                "case {:?}: expected nothing on the queue before the occurrence, got {early:?}",
                row.case
            );
        }
    }

    // From here the consumer calls nothing at all until the instant the expressions named: a
    // client of a time-based service writes its schedules and waits.
    while SystemTime::now() < at {
        std::thread::sleep(LOOK_INTERVAL);
    }

    // The first thing asked after the instant is this service's own reader, so what it reports
    // was decided with no read of any target queue since the instant: the schedule whose action
    // is `DELETE` stops resolving once its occurrence has reached its target, and looking for
    // that drives nothing of its own.
    let deadline = Instant::now() + PATIENCE;
    let mut unwatched = scheduler(
        &emulator,
        "GET",
        &format!("/schedules/{UNWATCHED_SCHEDULE}"),
        None,
    );
    while unwatched.0 == 200 && Instant::now() < deadline {
        std::thread::sleep(LOOK_INTERVAL);
        unwatched = scheduler(
            &emulator,
            "GET",
            &format!("/schedules/{UNWATCHED_SCHEDULE}"),
            None,
        );
    }
    assert_eq!(
        (unwatched.0, error_code(&unwatched.1).as_str()),
        (404, "ResourceNotFoundException"),
        "case {table:?}: expected the unwatched occurrence performed and its schedule gone, got \
         {} {}; the emulator's log:\n{}",
        unwatched.0,
        unwatched.1,
        emulator.log()
    );

    for (row, (url, _)) in ROWS.iter().zip(&queues) {
        let case = row.case;
        let deadline = Instant::now() + PATIENCE;
        let mut delivered: Vec<Value> = Vec::new();
        while delivered.is_empty() && Instant::now() < deadline {
            delivered = held(&emulator, case, url);
            if delivered.is_empty() {
                std::thread::sleep(LOOK_INTERVAL);
            }
        }
        let message = delivered.first().cloned().unwrap_or(Value::Null);
        assert_eq!(
            message["Body"].as_str(),
            Some(row.input),
            "case {case:?}: expected the schedule's own Input {:?} on {url}, got {delivered:?}; \
             the emulator's log:\n{}",
            row.input,
            emulator.log()
        );
        let group = message_group_of(row.parameters);
        assert_eq!(
            message["Attributes"]
                .get(MESSAGE_GROUP_ID_ATTRIBUTE)
                .and_then(Value::as_str),
            group.as_deref(),
            "case {case:?}: expected the message group {group:?}, got {message}"
        );
    }
}
