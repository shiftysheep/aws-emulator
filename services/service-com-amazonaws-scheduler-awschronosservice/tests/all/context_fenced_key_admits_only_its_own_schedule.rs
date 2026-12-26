// SPDX-License-Identifier: CC0-1.0

//! A customer managed key FENCED to one schedule through its encryption context: which write
//! the fence admits, and what the admitted schedule then delivers — end to end over the wire
//! through the real `MultiServiceRouter`, with Amazon SQS, IAM and KMS mounted beside
//! EventBridge Scheduler on ONE engine, so every key is minted with its own key policy by
//! KMS's own handlers and every write is decided by that policy.
//!
//! RULE: encrypting a schedule's data under the key a write names is a cryptographic
//! operation performed FOR that schedule, carrying an encryption context whose
//! [`SCHEDULE_ARN_CONTEXT_KEY`](service_com_amazonaws_scheduler_awschronosservice::state::SCHEDULE_ARN_CONTEXT_KEY)
//! entry is the schedule's own ARN — so a key policy conditioned on
//! `kms:EncryptionContext:` over that entry decides each write by the schedule it names,
//! whichever way the condition is written and whichever effect carries it, and a write the
//! policy's decision withholds is refused 400 `ValidationException` with this service's
//! sentence for a key it cannot use
//! ([`kms_key_refusal`](service_com_amazonaws_scheduler_awschronosservice::state::kms_key_refusal))
//! and persists nothing. A write the decision admits is a schedule like any other: it is
//! invoked at the instant its expression names and hands its target `Target.Input` with the
//! schedule's context attributes substituted, so the delivery of a key-fenced schedule names
//! that very schedule.
//!
//! What [`crate::kms_key_use_authorization`] tables is the fence written as an ALLOW scoped
//! to one schedule; this suite spans the other half of the class — the fence written as an
//! explicit DENY over the NEGATED comparison, the form a client writes when the key's
//! authority is otherwise the account's own `kms:*` — and carries the admitted schedule
//! through to its target. The rows differ along the operator the negated comparison is made
//! with (string equality, ARN equality, a string pattern), along how wide the pattern the
//! comparison names is, and — for the delivery — along the GROUP the schedule lives in,
//! which is part of the ARN both the context entry and the substituted payload carry.
//!
//! Nothing here sleeps for an occurrence: the delivery rows state an instant seconds ahead of
//! their own write and poll the target queue for the CONDITION, with a generous deadline that
//! only bounds how long the suite looks.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_scheduler_awschronosservice::state::{
    kms_key_refusal, SCHEDULE_ARN_CONTEXT_KEY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::kms_key_resolution::{emulator_with_kms, kms};
use crate::schedule_invocation::{
    at_expression_body, bodies_once, given_execution_role_granting, given_queue, schedule_read,
    scheduler, seconds_from_now, REGION,
};
use crate::wire_harness::{account_id, error_code, error_message};

/// The group a write that names none lands in.
pub(crate) const DEFAULT_GROUP: &str = "default";

/// The error code and status every write of this service declares for an input it does not
/// admit (`smithy_query(query="operation", operation="CreateSchedule")`: `ValidationException`,
/// `@httpError 400`), which is how EventBridge Scheduler reports a key it cannot use.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The status a read of a schedule that was never stored answers
/// (`smithy_query(query="operation", operation="GetSchedule")`: `ResourceNotFoundException`,
/// `@httpError 404`).
const NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// How far ahead the schedules of the WRITE table state their one occurrence: far enough that
/// no occurrence falls due while the suite writes and reads them, because what those rows
/// assert is the write.
pub(crate) const WRITE_OCCURRENCE_IN: u64 = 3_600;

/// How far ahead a DELIVERY row states its one occurrence: enough room for the write, the
/// refusal and the read that follow it, so the instant is still ahead when the suite starts
/// watching the queue.
const DELIVERY_OCCURRENCE_IN: u64 = 5;

/// How long a delivery row keeps looking at its target queue: room for the invocation clock's
/// tick and the hand-over on a host running every suite at once, not a latency expectation.
const DELIVERY_PATIENCE: Duration = Duration::from_secs(60);

/// The condition key a key policy fencing a key to one schedule is written against: the
/// `kms:EncryptionContext:` family over the one entry this service's cryptographic operations
/// carry.
pub(crate) fn schedule_arn_condition_key() -> String {
    format!("kms:EncryptionContext:{SCHEDULE_ARN_CONTEXT_KEY}")
}

/// A schedule's ARN as every reader of this service reports it, which is the value the
/// encryption context carries and the value a key policy's condition is written against.
pub(crate) fn schedule_arn(group: &str, name: &str) -> String {
    format!(
        "arn:aws:scheduler:{REGION}:{}:schedule/{group}/{name}",
        account_id()
    )
}

/// The account's own principal, which is the principal a key policy written for this account
/// names and the principal the suite's requests speak for.
fn account_principal() -> String {
    format!("arn:aws:iam::{}:root", account_id())
}

/// A key policy whose only authority is the account's own — every KMS action, as a client
/// writes it for a key its own account administers — FENCED by one explicit `Deny` over the
/// encryption context, which is the shape a client scopes a key to one schedule with.
pub(crate) fn fenced_key_policy(condition: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "Enable IAM User Permissions",
                "Effect": "Allow",
                "Principal": {"AWS": account_principal()},
                "Action": "kms:*",
                "Resource": "*",
            },
            {
                "Sid": "Deny every schedule but the named one",
                "Effect": "Deny",
                "Principal": {"AWS": account_principal()},
                "Action": ["kms:Encrypt", "kms:Decrypt", "kms:GenerateDataKey"],
                "Resource": "*",
                "Condition": condition,
            },
        ],
    })
    .to_string()
}

/// Mint a key under `policy` through the mounted KMS service and answer its ARN.
pub(crate) async fn given_key_with_policy(
    router: &MultiServiceRouter,
    case: &str,
    policy: &str,
) -> String {
    let (status, created) = kms(router, REGION, "CreateKey", &json!({ "Policy": policy })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey answered {status} {created}"
    );
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no KeyMetadata.Arn in {created}"))
        .to_string()
}

/// The schedule body a write states: one occurrence `occurrence_in` seconds ahead, the queue
/// the suite's role may reach, the key the row is about, and the payload the target is handed.
pub(crate) fn schedule_body(
    group: &str,
    queue_arn: &str,
    role_arn: &str,
    key_arn: &str,
    occurrence_in: u64,
    payload: &str,
) -> Value {
    json!({
        "GroupName": group,
        "ScheduleExpression":
            format!("at({})", at_expression_body(seconds_from_now(occurrence_in))),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "ENABLED",
        "KmsKeyArn": key_arn,
        "Target": { "Arn": queue_arn, "RoleArn": role_arn, "Input": payload },
    })
}

/// A role EventBridge Scheduler may assume for a key-encrypted queue target: the permissions
/// AWS documents for one — the target's own API, and the key the schedule's data is read back
/// under.
pub(crate) async fn given_target_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    queue_arn: &str,
    key_arn: &str,
) -> String {
    given_execution_role_granting(
        router,
        case,
        name,
        &[("sqs:SendMessage", queue_arn), ("kms:Decrypt", key_arn)],
    )
    .await
}

/// One row of the write table: the fence a key carries, and whether a write naming the
/// schedule the fence is written for — and one naming a SIBLING of it in the same group — is
/// served.
struct Row {
    case: &'static str,
    /// The `Condition` the key's one `Deny` carries, built from the NAME of the schedule the
    /// fence is written for.
    condition: fn(&str) -> Value,
    /// Whether the write naming that very schedule is served.
    admitted_served: bool,
    /// Whether the write naming a sibling schedule under the same key is served.
    sibling_served: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Deny on every context value but this schedule's, compared as a string",
            condition: |admitted| {
                json!({"StringNotEquals": {
                    schedule_arn_condition_key(): schedule_arn(DEFAULT_GROUP, admitted)
                }})
            },
            admitted_served: true,
            sibling_served: false,
        },
        Row {
            case: "a Deny on every context value but this schedule's, compared as an ARN",
            condition: |admitted| {
                json!({"ArnNotEquals": {
                    schedule_arn_condition_key(): schedule_arn(DEFAULT_GROUP, admitted)
                }})
            },
            admitted_served: true,
            sibling_served: false,
        },
        Row {
            case: "a Deny on every context value outside this schedule's own pattern",
            condition: |admitted| {
                json!({"StringNotLike": {
                    schedule_arn_condition_key():
                        format!(
                            "arn:aws:scheduler:*:{}:schedule/{DEFAULT_GROUP}/{admitted}",
                            account_id()
                        )
                }})
            },
            admitted_served: true,
            sibling_served: false,
        },
        Row {
            // The same fence written around EVERY schedule of the account denies none of
            // them: what the condition names is what the key may be used for.
            case: "a Deny on every context value outside the account's own schedules",
            condition: |_| {
                json!({"StringNotLike": {
                    schedule_arn_condition_key():
                        format!("arn:aws:scheduler:*:{}:schedule/*/*", account_id())
                }})
            },
            admitted_served: true,
            sibling_served: true,
        },
    ]
}

/// What one write of the table answered, asserted against what the row's fence admits — and,
/// for a refused write, that the schedule it named exists nowhere afterwards.
pub(crate) async fn assert_write(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    body: Value,
    key_arn: &str,
    served: bool,
) {
    let (status, answered) =
        scheduler(router, "POST", &format!("/schedules/{name}"), Some(body)).await;
    let (read_status, read) = schedule_read(router, DEFAULT_GROUP, name).await;
    if served {
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create of {name:?} to be served, got {status} {answered}"
        );
        assert_eq!(
            (read_status, read["KmsKeyArn"].as_str()),
            (200, Some(key_arn)),
            "case {case:?}: expected {name:?} to report the key it was written with, got \
             {read_status} {read}"
        );
    } else {
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (VALIDATION_STATUS, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled refusal for {name:?}, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            kms_key_refusal(key_arn),
            "case {case:?}: expected the key sentence for {name:?}, got {answered}"
        );
        assert_eq!(
            (read_status, error_code(&read).as_str()),
            (NOT_FOUND_STATUS, NOT_FOUND_EXCEPTION),
            "case {case:?}: a refused create must store no schedule, got {read_status} {read}"
        );
        assert_eq!(
            error_message(&read),
            format!("Schedule {name} does not exist."),
            "case {case:?}: expected the read of {name:?} to name it, got {read}"
        );
    }
}

/// Every row: a write is served exactly where the key's own policy admits the schedule
/// encryption for the schedule that write names, so a key fenced to one schedule's
/// encryption context refuses a sibling of the same group and stores nothing for it, while
/// the same fence drawn around every schedule of the account refuses none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_context_fenced_key_decides_each_write_by_the_schedule_it_names() {
    let emulator = emulator_with_kms(true);
    let (_, queue_arn) = given_queue(&emulator, "the suite", "context-fence-target").await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let admitted = format!("context-fence-admitted-{index}");
        let sibling = format!("context-fence-sibling-{index}");
        // Each row mints its own key, fenced around that row's own admitted schedule, so one
        // row's writes never decide another's.
        let key =
            given_key_with_policy(&emulator, case, &fenced_key_policy((row.condition)(&admitted)))
                .await;
        let role = given_target_role(
            &emulator,
            case,
            &format!("context-fence-role-{index}"),
            &queue_arn,
            &key,
        )
        .await;

        for (name, served) in [
            (admitted.as_str(), row.admitted_served),
            (sibling.as_str(), row.sibling_served),
        ] {
            assert_write(
                &emulator,
                case,
                name,
                schedule_body(
                    DEFAULT_GROUP,
                    &queue_arn,
                    &role,
                    &key,
                    WRITE_OCCURRENCE_IN,
                    "{}",
                ),
                &key,
                served,
            )
            .await;
        }
    }
}

/// One delivery row: the group the admitted schedule lives in, which is part of the ARN its
/// encryption context carries and of the ARN its payload is substituted with.
struct Delivery {
    case: &'static str,
    /// The group both schedules are written in, created by the suite when it is not the
    /// built-in one.
    group: &'static str,
    /// The schedule the key's fence is written for, and the sibling the same key is then
    /// asked for.
    admitted: &'static str,
    sibling: &'static str,
}

const DELIVERIES: &[Delivery] = &[
    Delivery {
        case: "a schedule of the built-in group",
        group: DEFAULT_GROUP,
        admitted: "fenced-delivery-admitted",
        sibling: "fenced-delivery-sibling",
    },
    Delivery {
        case: "a schedule of a group the client created",
        group: "context-fence-group",
        admitted: "fenced-delivery-admitted",
        sibling: "fenced-delivery-sibling",
    },
];

/// Every delivery row: the schedule a context fence admits is not merely stored — its one
/// occurrence reaches the queue its target names, carrying `Target.Input` with the schedule's
/// own ARN substituted for the schedule-ARN context attribute, while the sibling the fence
/// refused delivers nothing at all because it exists nowhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_schedule_a_context_fence_admits_delivers_under_its_own_arn() {
    let emulator = emulator_with_kms(true);

    for (index, row) in DELIVERIES.iter().enumerate() {
        let case = row.case;
        if row.group != DEFAULT_GROUP {
            let (status, created) = scheduler(
                &emulator,
                "POST",
                &format!("/schedule-groups/{}", row.group),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateScheduleGroup answered {status} {created}"
            );
        }
        let (queue_url, queue_arn) =
            given_queue(&emulator, case, &format!("fenced-delivery-target-{index}")).await;
        let admitted_arn = schedule_arn(row.group, row.admitted);
        let key = given_key_with_policy(
            &emulator,
            case,
            &fenced_key_policy(json!({"StringNotEquals": {
                schedule_arn_condition_key(): admitted_arn.clone()
            }})),
        )
        .await;
        let role = given_target_role(
            &emulator,
            case,
            &format!("fenced-delivery-role-{index}"),
            &queue_arn,
            &key,
        )
        .await;

        // The payload a client writes to learn WHICH schedule fired: the one context
        // attribute naming the schedule's own ARN.
        let payload = r#"{"from":"<aws.scheduler.schedule-arn>"}"#;
        let (status, created) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{}", row.admitted),
            Some(schedule_body(
                row.group,
                &queue_arn,
                &role,
                &key,
                DELIVERY_OCCURRENCE_IN,
                payload,
            )),
        )
        .await;
        assert_eq!(
            (status, created["ScheduleArn"].as_str()),
            (200, Some(admitted_arn.as_str())),
            "case {case:?}: expected the fenced schedule to be stored, got {status} {created}"
        );

        // The sibling the same key is asked for is refused, so nothing of it is ever
        // delivered to the same queue.
        let (status, refused) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{}", row.sibling),
            Some(schedule_body(
                row.group,
                &queue_arn,
                &role,
                &key,
                DELIVERY_OCCURRENCE_IN,
                payload,
            )),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (VALIDATION_STATUS, VALIDATION_EXCEPTION),
            "case {case:?}: expected the sibling to be refused, got {status} {refused}"
        );
        assert_eq!(
            error_message(&refused),
            kms_key_refusal(&key),
            "case {case:?}: expected the key sentence for the sibling, got {refused}"
        );
        let (read_status, read) = schedule_read(&emulator, row.group, row.sibling).await;
        assert_eq!(
            (read_status, error_code(&read).as_str()),
            (NOT_FOUND_STATUS, NOT_FOUND_EXCEPTION),
            "case {case:?}: the refused sibling must exist nowhere, got {read_status} {read}"
        );

        // From here the client calls Amazon SQS and nothing else: it waits on the queue the
        // target names until the occurrence is handed to it.
        let expected = format!(r#"{{"from":"{admitted_arn}"}}"#);
        let bodies = bodies_once(&emulator, &queue_url, 1, DELIVERY_PATIENCE).await;
        assert_eq!(
            bodies,
            vec![expected.clone()],
            "case {case:?}: expected the occurrence of the admitted schedule to hand the queue \
             {expected:?}, got {bodies:?}"
        );
    }
}
