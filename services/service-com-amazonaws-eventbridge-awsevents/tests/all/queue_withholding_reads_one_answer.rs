// SPDX-License-Identifier: CC0-1.0

//! EVERY send the documents in force over a queue target leave ungranted reads the SAME
//! answer and the same class, end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter` with Amazon
//! SQS beside EventBridge on one engine — so each row is read where a consumer of a
//! dead-letter queue reads it: off the message attributes of the parked copy.
//!
//! The RULE asserted here: a delivery to a queue target is the `sqs:SendMessage` this
//! service makes as its own principal and no role ("for Lambda functions, Amazon SNS topics
//! and Amazon SQS queues, EventBridge relies on resource-based policies", `PutTargets`), and
//! Amazon SQS does not disclose a queue it will not let the caller write to: it models no
//! authorization failure on `SendMessage` at all
//! (`smithy_query(query="operation", operation="SendMessage",
//! model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
//! and answers `QueueDoesNotExist` (HTTP 400, `awsQueryError` code
//! `AWS.SimpleQueueService.NonExistentQueue`,
//! `smithy_query(query="shape", shape="QueueDoesNotExist", model_path=…)`) under the fixed
//! sentence that states the absence and the want of access without saying which holds. WHAT
//! the document says is not part of that answer: a document that denies the send, one that
//! admits it nowhere and NO document at all are one case here, because none of them grants
//! the send and none of them is disclosed to the sender. So every such delivery is
//! dead-lettered under the class that answer's own not-found code belongs to
//! (`NO_RESOURCE`), carrying that one sentence, and nothing of the queue, the principal or
//! the action it asked for appears in it.
//!
//! The rows span the FORM the withholding takes rather than the one case: no document at
//! all, an explicit `Deny` alone, a `Deny` beside a grant, a
//! grant of another action of the same service, a grant to another service principal, a
//! grant naming another queue as its resource, and a document whose only grant is to
//! another principal under a condition. Two contrast rows keep the class from swallowing
//! every delivery: a grant that NAMES this service's send on this queue and withheld only
//! this rule's deliveries through a `Condition` on the grant is the PERMISSION class
//! (`NO_PERMISSIONS`) under that same sentence, because such a document established the
//! queue and the caller; and a queue that grants the send receives the event and parks
//! nothing.
//!
//! The condition operators and keys the rows use are IAM's own, because a queue's `Policy`
//! is an IAM policy document
//! (`smithy_query(query="doc", shape="com.amazonaws.sqs#QueueAttributeName")`).
//!
//! The harness (the router with EventBridge, Amazon SQS and the services a target lives in,
//! on one engine) is `tests/all/target_dispatch.rs`'s, and the answer's own text is stated
//! from that suite's literals rather than read from the implementation.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    rule_arn, DEFAULT_EVENT_BUS_NAME, NO_PERMISSIONS, NO_RESOURCE, SERVICE_PRINCIPAL,
};

use crate::target_dispatch::{
    answered_request_id, drain, emulator, given_queue, given_queue_with_policy, given_rule,
    granting_events, is_request_id, not_disclosed_answer_head, publish, Emulator,
    QUEUE_ABSENT_SENTENCE, QUEUE_NOT_DISCLOSED_SENTENCE, REGION,
};

/// The rule every row below publishes through.
const RULE: &str = "withholding-reads-one-answer";

/// The id the one withheld target of that rule carries.
const TARGET_ID: &str = "withheld";

/// The IAM action a delivery to a queue target performs on that queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The dead-letter message attributes this suite reads.
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";
const ERROR_MESSAGE_ATTRIBUTE: &str = "ERROR_MESSAGE";
const RULE_ARN_ATTRIBUTE: &str = "RULE_ARN";
const TARGET_ARN_ATTRIBUTE: &str = "TARGET_ARN";

/// A statement list wrapped as a policy document.
fn document(statements: Value) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// A statement about `action` by the service principal `principal` on `resource`, with the
/// effect `effect` and scoped by `condition` where the row states one.
fn statement(
    effect: &str,
    principal: &str,
    action: &str,
    resource: &str,
    condition: Option<Value>,
) -> Value {
    let mut statement = json!({
        "Effect": effect,
        "Principal": {"Service": principal},
        "Action": action,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// An explicit `Deny` of the send and nothing else.
fn denying_only(queue_arn: &str) -> String {
    document(json!([statement(
        "Deny",
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        None
    )]))
}

/// A grant of the send with an explicit `Deny` of it behind the grant.
fn granting_then_denying(queue_arn: &str) -> String {
    document(json!([
        statement("Allow", SERVICE_PRINCIPAL, SEND_MESSAGE, queue_arn, None),
        statement("Deny", SERVICE_PRINCIPAL, SEND_MESSAGE, queue_arn, None),
    ]))
}

/// A grant of another action of the same service.
fn granting_another_action(queue_arn: &str) -> String {
    document(json!([statement(
        "Allow",
        SERVICE_PRINCIPAL,
        "sqs:ReceiveMessage",
        queue_arn,
        None
    )]))
}

/// A grant of the send to another service principal.
fn granting_another_principal(queue_arn: &str) -> String {
    document(json!([statement(
        "Allow",
        "s3.amazonaws.com",
        SEND_MESSAGE,
        queue_arn,
        None
    )]))
}

/// A grant of the send naming another queue as its resource.
fn granting_another_resource(queue_arn: &str) -> String {
    let other = format!("{queue_arn}-unrelated");
    document(json!([statement(
        "Allow",
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        &other,
        None
    )]))
}

/// A grant of the send to another principal, itself scoped by a condition: nothing in it is
/// a grant of THIS caller's send, so the document establishes nothing about it.
fn granting_another_principal_conditionally(queue_arn: &str) -> String {
    document(json!([statement(
        "Allow",
        "s3.amazonaws.com",
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"StringEquals": {"aws:SourceAccount": ::engine::emulator_account_id()}})),
    )]))
}

/// A grant of THIS service's send on THIS queue, scoped by `aws:SourceArn` to the deliveries
/// of a rule other than the one publishing — the one withheld send whose document named the
/// queue and the caller.
fn granting_another_rule(queue_arn: &str) -> String {
    let other = rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, "somebody-elses-rule");
    document(json!([statement(
        "Allow",
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"ArnEquals": {"aws:SourceArn": other}})),
    )]))
}

/// One row: the case, the document the row's target queue carries (`None` for a queue
/// carrying none at all), and the class the dead letter is to report — `None` for the
/// control row whose queue grants the send and is delivered to.
struct Row {
    case: &'static str,
    policy: Option<fn(&str) -> String>,
    class: Option<&'static str>,
}

/// The string value of the dead letter's message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The queue the row's target names, with the row's document already written on it.
async fn given_target(emulator: &Emulator, index: usize, row: &Row) -> (String, String) {
    let policy: Option<&dyn Fn(&str) -> String> = row
        .policy
        .as_ref()
        .map(|written| written as &dyn Fn(&str) -> String);
    given_queue_with_policy(emulator, &format!("one-answer-target-{index}"), policy).await
}

/// RULE: every send the documents in force over the queue leave ungranted — a document that
/// denies it, one that admits it nowhere, and no document at all — reads the ONE answer
/// Amazon SQS gives a caller it will not disclose the queue to, and is dead-lettered under
/// the class that answer's own code belongs to; only a document that GRANTS this service's
/// send and scoped the grant past this delivery is the permission class instead.
#[tokio::test]
async fn every_ungranted_send_reads_the_undisclosed_answer() {
    let rows = [
        Row {
            case: "a queue carrying no document at all",
            policy: None,
            class: Some(NO_RESOURCE),
        },
        Row {
            case: "an explicit Deny of the send and nothing else",
            policy: Some(denying_only),
            class: Some(NO_RESOURCE),
        },
        Row {
            case: "a grant of the send an explicit Deny refuses behind it",
            policy: Some(granting_then_denying),
            class: Some(NO_RESOURCE),
        },
        Row {
            case: "a grant of another action of the same service",
            policy: Some(granting_another_action),
            class: Some(NO_RESOURCE),
        },
        Row {
            case: "a grant of the send to another service principal",
            policy: Some(granting_another_principal),
            class: Some(NO_RESOURCE),
        },
        Row {
            case: "a grant of the send naming another queue",
            policy: Some(granting_another_resource),
            class: Some(NO_RESOURCE),
        },
        Row {
            case: "a conditioned grant of the send to another service principal",
            policy: Some(granting_another_principal_conditionally),
            class: Some(NO_RESOURCE),
        },
        Row {
            case: "a grant of this service's send scoped to another rule",
            policy: Some(granting_another_rule),
            class: Some(NO_PERMISSIONS),
        },
        Row {
            case: "a grant of this service's send",
            policy: Some(granting_events),
            class: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, &format!("one-answer-dlq-{index}")).await;
        let (target_url, target_arn) = given_target(&emulator, index, row).await;
        given_rule(
            &emulator,
            RULE,
            json!([{
                "Id": TARGET_ID,
                "Arn": target_arn,
                "DeadLetterConfig": { "Arn": dead_letter_arn },
                "RetryPolicy": { "MaximumRetryAttempts": 0, "MaximumEventAgeInSeconds": 60 },
            }]),
        )
        .await;

        publish(&emulator).await;

        let parked = drain(&emulator, &dead_letter_url).await;
        let delivered = drain(&emulator, &target_url).await;
        let Some(class) = row.class else {
            assert_eq!(
                delivered.len(),
                1,
                "case {case:?}: expected the granting queue to receive the event, got \
                 {delivered:?}"
            );
            assert!(
                parked.is_empty(),
                "case {case:?}: a delivery the document grants parks nothing, got {parked:?}"
            );
            continue;
        };

        assert!(
            delivered.is_empty(),
            "case {case:?}: a withheld delivery leaves the target queue empty, got {delivered:?}"
        );
        assert_eq!(
            parked.len(),
            1,
            "case {case:?}: expected exactly one dead letter, got {parked:?}"
        );
        let message = &parked[0];
        let reported_class = attribute(message, ERROR_CODE_ATTRIBUTE);
        assert_eq!(
            reported_class, class,
            "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {class:?}, got \
             {reported_class:?} in {message:?}"
        );
        // ONE answer for every row, whatever the document said: the undisclosed sentence
        // inside that service's metadata block, with the id of the one refused call.
        let reported = attribute(message, ERROR_MESSAGE_ATTRIBUTE);
        let head = not_disclosed_answer_head();
        let request_id = answered_request_id(&reported, &head).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {head:?} then the id of the refused call, got \
                 {reported:?}"
            )
        });
        assert!(
            is_request_id(&request_id),
            "case {case:?}: expected a request id in the 8-4-4-4-12 form, got {request_id:?}"
        );
        assert!(
            reported.contains(QUEUE_NOT_DISCLOSED_SENTENCE),
            "case {case:?}: expected the undisclosed sentence, got {reported:?}"
        );
        // That answer discloses nothing of the send it refused, and is never the sentence
        // that service keeps for a queue it is sure is gone.
        for withheld in [
            target_arn.as_str(),
            SERVICE_PRINCIPAL,
            SEND_MESSAGE,
            QUEUE_ABSENT_SENTENCE,
        ] {
            assert!(
                !reported.contains(withheld),
                "case {case:?}: that service discloses nothing of the refused send, so \
                 {withheld:?} must not appear in {reported:?}"
            );
        }
        // The class and the answer say nothing about WHICH delivery failed, so the letter
        // names the rule and the target beside them.
        let named_rule = attribute(message, RULE_ARN_ATTRIBUTE);
        assert_eq!(
            named_rule,
            rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, RULE),
            "case {case:?}: expected {RULE_ARN_ATTRIBUTE} to name the invoking rule, got \
             {named_rule:?}"
        );
        let named_target = attribute(message, TARGET_ARN_ATTRIBUTE);
        assert_eq!(
            named_target, target_arn,
            "case {case:?}: expected {TARGET_ARN_ATTRIBUTE} to name the refused target, got \
             {named_target:?}"
        );
    }
}
