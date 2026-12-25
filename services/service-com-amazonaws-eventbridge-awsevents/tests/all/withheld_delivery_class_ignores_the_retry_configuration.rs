// SPDX-License-Identifier: CC0-1.0

//! WHAT the class on a dead letter is a function of, end to end over the wire (`awsJson1_1`,
//! `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter`
//! with Amazon SQS beside EventBridge on one engine — so every row is read where a consumer of
//! a dead-letter queue reads it: off the message attributes of the parked copy.
//!
//! The RULE asserted here: the class a dead letter reports is decided by the documents in force
//! over the TARGET and the one answer that target's service gave the delivery, and by nothing
//! else about the delivery — so it does not vary with how the target was configured to retry,
//! nor with what the rule's other targets did with the same event. A queue target reached with
//! `sqs:SendMessage` as the service principal and no role ("for Lambda functions, Amazon SNS
//! topics and Amazon SQS queues, EventBridge relies on resource-based policies", `PutTargets`)
//! is therefore classified the same way whether its `RetryPolicy` is absent, allows no retry at
//! all, or allows the published maxima (`smithy_query(query="shape", shape="RetryPolicy")`:
//! `MaximumRetryAttempts` `@range` 0..185, `MaximumEventAgeInSeconds` `@range` 60..86400), and
//! whether it fails alone or beside a sibling target the same rule delivered to.
//!
//! The rows span that configuration against the two document forms whose classes differ, so no
//! row can pass on a class that is constant:
//!
//! * a queue no document admits this service's send on is answered by Amazon SQS without the
//!   queue being disclosed, under its not-found code (HTTP 400, `awsQueryError`
//!   `AWS.SimpleQueueService.NonExistentQueue`,
//!   `smithy_query(query="shape", shape="QueueDoesNotExist", model_path=…)`, that service
//!   modelling no authorization failure on `SendMessage` at all) — the RESOURCE class;
//! * a queue whose document GRANTS this service's send on that queue and withheld only this
//!   rule's deliveries through a `Condition` on the grant named the caller, the call and the
//!   queue — the PERMISSION class, under that same answer.
//!
//! The second test then drives the repair a consumer of either class performs: a queue that
//! carried no document at all takes the NEXT matching event once its own policy grants the
//! send, with the rule, the target and the queue otherwise untouched — so the queue the earlier
//! dead letter was written for was there and addressed as the rule named it throughout, which
//! is what the answer behind that class states without disclosing which of the two holds.
//!
//! The harness (the router with EventBridge, Amazon SQS and the other services a target lives
//! in, on one engine) is `tests/all/target_dispatch.rs`'s, and the answer's own text is stated
//! from that suite's literals rather than read from the implementation.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    rule_arn, DEFAULT_EVENT_BUS_NAME, NO_PERMISSIONS, NO_RESOURCE, SERVICE_PRINCIPAL,
};

use crate::target_dispatch::{
    drain, emulator, given_queue, given_queue_with_policy, given_rule, granting_events, publish,
    sqs, Emulator, QUEUE_NOT_DISCLOSED_SENTENCE, REGION,
};

/// The rule every row below publishes through.
const RULE: &str = "class-ignores-retry-configuration";

/// The ids the failing target and the sibling target of that rule carry.
const TARGET_ID: &str = "withheld";
const SIBLING_ID: &str = "admitted";

/// The dead-letter message attributes this suite reads.
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";
const ERROR_MESSAGE_ATTRIBUTE: &str = "ERROR_MESSAGE";
const TARGET_ARN_ATTRIBUTE: &str = "TARGET_ARN";

/// The IAM action a delivery to a queue target performs on that queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// A grant of THIS service's send on THIS queue, scoped by `aws:SourceArn` to the deliveries of
/// a rule other than the one publishing: a document that names the caller, the call and the
/// queue and only scopes them more narrowly than this delivery.
fn granting_another_rule(queue_arn: &str) -> String {
    let other = rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, "somebody-elses-rule");
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": SERVICE_PRINCIPAL},
            "Action": SEND_MESSAGE,
            "Resource": queue_arn,
            "Condition": {"ArnEquals": {"aws:SourceArn": other}},
        }],
    })
    .to_string()
}

/// How a row configures the failing target's retries: the two bounds it states, or none at all
/// where the target carries no `RetryPolicy`.
type Retries = Option<(u32, u32)>;

/// One row: the case, the document its target queue carries (`None` for a queue carrying none
/// at all), how that target retries, whether a sibling target the document admits shares the
/// rule, and the class the dead letter is to report.
struct Row {
    case: &'static str,
    policy: Option<fn(&str) -> String>,
    retries: Retries,
    sibling: bool,
    class: &'static str,
}

/// The string value of the dead letter's message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The target entry a row's failing target is registered as.
fn target_entry(target_arn: &str, dead_letter_arn: &str, retries: Retries) -> Value {
    let mut entry = json!({
        "Id": TARGET_ID,
        "Arn": target_arn,
        "DeadLetterConfig": { "Arn": dead_letter_arn },
    });
    if let Some((attempts, age)) = retries {
        entry["RetryPolicy"] = json!({
            "MaximumRetryAttempts": attempts,
            "MaximumEventAgeInSeconds": age,
        });
    }
    entry
}

/// Write `policy` onto the queue at `url`, as a client repairing the grant does.
async fn write_policy(emulator: &Emulator, case: &str, url: &str, policy: &str) {
    let (status, body) = sqs(
        emulator,
        "SetQueueAttributes",
        &json!({ "QueueUrl": url, "Attributes": { "Policy": policy } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SetQueueAttributes answered {status} {body}"
    );
}

/// RULE: the class on a dead letter follows the documents in force over the target and the
/// answer its service gave, so the same withheld delivery is classified the same way however
/// the target was configured to retry and whatever the rule's other targets did with the event.
#[tokio::test]
async fn the_class_of_a_withheld_delivery_ignores_how_the_target_retries() {
    let rows = [
        Row {
            case: "a queue carrying no document, with no RetryPolicy at all",
            policy: None,
            retries: None,
            sibling: false,
            class: NO_RESOURCE,
        },
        Row {
            case: "a queue carrying no document, allowed no retry attempt",
            policy: None,
            retries: Some((0, 60)),
            sibling: false,
            class: NO_RESOURCE,
        },
        Row {
            case: "a queue carrying no document, allowed the published maxima",
            policy: None,
            retries: Some((185, 86400)),
            sibling: false,
            class: NO_RESOURCE,
        },
        Row {
            case: "a queue carrying no document, beside a sibling target the event reached",
            policy: None,
            retries: Some((0, 60)),
            sibling: true,
            class: NO_RESOURCE,
        },
        Row {
            case: "a grant scoped to another rule, with no RetryPolicy at all",
            policy: Some(granting_another_rule),
            retries: None,
            sibling: false,
            class: NO_PERMISSIONS,
        },
        Row {
            case: "a grant scoped to another rule, allowed no retry attempt",
            policy: Some(granting_another_rule),
            retries: Some((0, 60)),
            sibling: false,
            class: NO_PERMISSIONS,
        },
        Row {
            case: "a grant scoped to another rule, allowed the published maxima beside a sibling",
            policy: Some(granting_another_rule),
            retries: Some((185, 86400)),
            sibling: true,
            class: NO_PERMISSIONS,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, &format!("retry-class-dlq-{index}")).await;
        let policy: Option<&dyn Fn(&str) -> String> = row
            .policy
            .as_ref()
            .map(|written| written as &dyn Fn(&str) -> String);
        let (target_url, target_arn) =
            given_queue_with_policy(&emulator, &format!("retry-class-target-{index}"), policy)
                .await;
        let mut targets = vec![target_entry(&target_arn, &dead_letter_arn, row.retries)];
        let sibling = if row.sibling {
            let (url, arn) =
                given_queue(&emulator, &format!("retry-class-sibling-{index}")).await;
            targets.push(json!({ "Id": SIBLING_ID, "Arn": arn }));
            Some(url)
        } else {
            None
        };
        given_rule(&emulator, RULE, json!(targets)).await;

        publish(&emulator).await;

        let delivered = drain(&emulator, &target_url).await;
        assert!(
            delivered.is_empty(),
            "case {case:?}: a withheld delivery leaves the target queue empty, got {delivered:?}"
        );
        if let Some(url) = &sibling {
            let taken = drain(&emulator, url).await;
            assert_eq!(
                taken.len(),
                1,
                "case {case:?}: expected the sibling target the document admits to receive the \
                 event, got {taken:?}"
            );
        }
        let parked = drain(&emulator, &dead_letter_url).await;
        assert_eq!(
            parked.len(),
            1,
            "case {case:?}: expected exactly one dead letter, got {parked:?}"
        );
        let message = &parked[0];
        let reported_class = attribute(message, ERROR_CODE_ATTRIBUTE);
        assert_eq!(
            reported_class, row.class,
            "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {:?}, got \
             {reported_class:?} in {message:?}",
            row.class
        );
        // One answer for every row, whatever the document said and however the target retries.
        let reported = attribute(message, ERROR_MESSAGE_ATTRIBUTE);
        assert!(
            reported.contains(QUEUE_NOT_DISCLOSED_SENTENCE),
            "case {case:?}: expected the answer that service gives such a send to state \
             {QUEUE_NOT_DISCLOSED_SENTENCE:?}, got {reported:?}"
        );
        let named_target = attribute(message, TARGET_ARN_ATTRIBUTE);
        assert_eq!(
            named_target, target_arn,
            "case {case:?}: expected {TARGET_ARN_ATTRIBUTE} to name the refused target, got \
             {named_target:?}"
        );
    }
}

/// The queue a dead letter was written for is there and addressed as the rule names it: a queue
/// that carried NO document at all takes the next matching event once its own policy grants this
/// service the send, with the rule, the target and the queue otherwise untouched.
#[tokio::test]
async fn a_queue_that_carried_no_document_takes_the_next_event_once_it_grants_the_send() {
    let case = "a queue whose first document is written after the delivery was withheld";
    let emulator = emulator();
    let (dead_letter_url, dead_letter_arn) = given_queue(&emulator, "retry-class-repair-dlq").await;
    let (target_url, target_arn) =
        given_queue_with_policy(&emulator, "retry-class-repair-target", None).await;
    given_rule(
        &emulator,
        RULE,
        json!([target_entry(&target_arn, &dead_letter_arn, Some((0, 60)))]),
    )
    .await;

    publish(&emulator).await;

    let parked = drain(&emulator, &dead_letter_url).await;
    assert_eq!(
        parked.len(),
        1,
        "case {case:?}: expected one dead letter before the policy is written, got {parked:?}"
    );
    let class = attribute(&parked[0], ERROR_CODE_ATTRIBUTE);
    assert_eq!(
        class, NO_RESOURCE,
        "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {NO_RESOURCE:?}, got \
         {class:?} in {:?}",
        parked[0]
    );
    let delivered = drain(&emulator, &target_url).await;
    assert!(
        delivered.is_empty(),
        "case {case:?}: the withheld delivery reached the target, got {delivered:?}"
    );

    // Nothing but the queue's own document changes.
    write_policy(
        &emulator,
        case,
        &target_url,
        &granting_events(&target_arn),
    )
    .await;

    publish(&emulator).await;

    let delivered = drain(&emulator, &target_url).await;
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: expected the same queue to receive the next event once its policy grants \
         the send, got {delivered:?}"
    );
    let parked = drain(&emulator, &dead_letter_url).await;
    assert!(
        parked.is_empty(),
        "case {case:?}: expected nothing further on the dead-letter queue, got {parked:?}"
    );
}
