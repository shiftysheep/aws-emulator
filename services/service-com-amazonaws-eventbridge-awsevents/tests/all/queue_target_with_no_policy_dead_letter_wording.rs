// SPDX-License-Identifier: CC0-1.0

//! WHAT a dead letter says when the queue a rule targets carries NO resource policy at all
//! — end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter` with Amazon
//! SQS beside EventBridge on one engine, so every row is read where a consumer of a
//! dead-letter queue reads it: off the message attributes of the parked copy.
//!
//! The RULE asserted here: a delivery to a queue target is the `sqs:SendMessage` this
//! service makes as its own principal, and what a dead letter reports for one that failed is
//! the ANSWER Amazon SQS gave that send. A queue that carries no document at all grants that
//! send nowhere, and that service does not disclose a queue it will not let the caller write
//! to: it answers under its NOT-FOUND code — HTTP 400
//! `AWS.SimpleQueueService.NonExistentQueue`, stating neither the queue nor the caller — so
//! the class beside it is the resource one (`NO_RESOURCE`), exactly as it is for a queue
//! whose document denies the send or admits it nowhere, and the `ERROR_MESSAGE` is that whole
//! answer, whose only varying part is the id of the one refused call. The one withheld send
//! that is NOT this class is a document that grants it and scoped the grant past this
//! delivery; that half of the rule is
//! `tests/all/queue_target_refusal_classification.rs`' and is not re-asserted here.
//!
//! The rows span what the rule generalises over rather than the one recorded case: which bus
//! the rule lives on (the account's default one and a custom one), how the dead-letter
//! queue's own grant is written (unconditioned, and scoped by `aws:SourceArn` to the
//! invoking rule, which is the form AWS's own dead-letter guidance writes), the retry
//! allowance the target carries (none at all, so the target's defaults apply, and a
//! `RetryPolicy` that allows no retry at all), and the rule's
//! state history before the publication (enabled throughout, and disabled then enabled
//! again, where nothing of the disabled window may be parked). The answer's own text comes
//! from this crate's shared test harness ([`crate::target_dispatch`]), where it is stated
//! from that suite's own literals rather than read from the implementation, so a wrong
//! sentence in the implementation cannot make a row pass and the two copies of one sentence
//! cannot drift.
//!
//! Beside the class and the answer, each row reads the WHOLE attribute set of the parked
//! copy: a send no document in force over the queue ever admitted is not retried, so the
//! letter carries exactly the four stamps that say which delivery failed and why, and no
//! retry accounting — whatever retry allowance the target carries, since there was never an
//! attempt to repeat.
//!
//! The harness (the router with EventBridge, Amazon SQS and the services a target lives in on
//! one engine) is `tests/all/target_dispatch.rs`'s.

use serde_json::{json, Value};

use crate::target_dispatch::{
    drain, emulator, events, given_queue_with_policy, is_request_id, not_disclosed_answer_head,
    Emulator, DETAIL_TYPE, SOURCE,
};

/// The service principal EventBridge delivers to a resource-policy target as, written out
/// here rather than imported so a wrong constant in the implementation cannot make a row
/// pass.
const SERVICE_PRINCIPAL: &str = "events.amazonaws.com";

/// The IAM action a delivery to a queue target performs on that queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The class EventBridge dead-letters such a refusal under: the one its not-found code
/// belongs to.
const NO_RESOURCE: &str = "NO_RESOURCE";

/// The dead-letter message attributes a consumer triages on.
const RULE_ARN_ATTRIBUTE: &str = "RULE_ARN";
const TARGET_ARN_ATTRIBUTE: &str = "TARGET_ARN";
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";
const ERROR_MESSAGE_ATTRIBUTE: &str = "ERROR_MESSAGE";

/// What closes the metadata block of a relayed answer, after the id of the ONE refused call.
const ANSWER_TAIL: &str = "; Proxy: null)";

/// The answer such a send reads back, up to the id of that one refused call: the sentence
/// that discloses neither the queue nor the caller, inside the metadata block an AWS error
/// carries. The sentence and its metadata are the harness's
/// ([`crate::target_dispatch::not_disclosed_answer_head`]), which is where this crate's
/// suites state that one answer, so the two cannot drift.
fn answer_head() -> String {
    not_disclosed_answer_head()
}

/// The id of the refused call `reported` names, where it is that answer with an id in place
/// of the call it names.
fn refused_call_id(reported: &str) -> Option<String> {
    reported
        .strip_prefix(&answer_head())
        .and_then(|rest| rest.strip_suffix(ANSWER_TAIL))
        .map(str::to_string)
}

/// The string value of the dead letter's message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One EventBridge call that must answer 200.
async fn served(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = events(emulator, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {status} with {answered}"
    );
    answered
}

/// How the dead-letter queue's own grant is written.
#[derive(Clone, Copy, Debug)]
enum Grant {
    /// `sqs:SendMessage` for the service principal on that queue, unconditionally.
    Unconditional,
    /// The same grant, scoped by `aws:SourceArn` to the ARN of the invoking rule.
    ScopedToTheRule,
}

/// The document a dead-letter queue carries, from its own ARN and the rule the row's grant
/// is scoped to.
fn grant_document(queue_arn: &str, rule_arn: Option<&str>) -> String {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": { "Service": SERVICE_PRINCIPAL },
        "Action": SEND_MESSAGE,
        "Resource": queue_arn,
    });
    if let Some(rule_arn) = rule_arn {
        statement["Condition"] = json!({ "ArnEquals": { "aws:SourceArn": rule_arn } });
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string()
}

/// One row: the case, the bus the rule lives on (`None` for the account's default one), how
/// the dead-letter queue's grant is written, the `MaximumRetryAttempts` the target's
/// `RetryPolicy` allows (`None` for a target carrying no `RetryPolicy` at all), and how many
/// events the row publishes while the rule is DISABLED before enabling it again.
struct Row {
    case: &'static str,
    bus: Option<&'static str>,
    grant: Grant,
    retry_attempts: Option<i64>,
    published_while_disabled: usize,
}

/// The `MaximumEventAgeInSeconds` a row stating a `RetryPolicy` writes beside its allowance:
/// the least that member takes, which is 60 (`smithy_query(query="shape",
/// shape="RetryPolicy")` — "the maximum amount of time, in seconds, to continue to make retry
/// attempts", `range` 60 to 86400).
const MAXIMUM_EVENT_AGE_IN_SECONDS: i64 = 60;

/// Every message attribute name `message` carries, in ascending order.
fn attribute_names(message: &Value) -> Vec<String> {
    let mut names: Vec<String> = message["MessageAttributes"]
        .as_object()
        .map(|attributes| attributes.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// Publish one matching event onto the row's bus, which must be accepted whole.
async fn publish(emulator: &Emulator, case: &str, bus: Option<&str>, marker: &str) {
    let mut entry = json!({
        "Source": SOURCE,
        "DetailType": DETAIL_TYPE,
        "Detail": json!({ "marker": marker }).to_string(),
    });
    if let Some(bus) = bus {
        entry["EventBusName"] = json!(bus);
    }
    let answered = served(emulator, case, "PutEvents", &json!({ "Entries": [entry] })).await;
    assert_eq!(
        answered["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutEvents reported a failed entry: {answered}"
    );
}

/// The `marker` each parked envelope's detail carries, in ascending order.
fn markers(messages: &[Value]) -> Vec<String> {
    let mut found: Vec<String> = messages
        .iter()
        .filter_map(|message| {
            let body = message["Body"].as_str()?;
            let envelope: Value = serde_json::from_str(body).ok()?;
            Some(envelope.pointer("/detail/marker")?.as_str()?.to_string())
        })
        .collect();
    found.sort();
    found
}

/// RULE: a queue target carrying no resource policy at all refuses the delivery with the
/// UNDISCLOSED answer Amazon SQS gives a send no document in force over the queue permits,
/// and the dead letter parks that answer in full beside the resource class and the rule and
/// target it failed for.
#[tokio::test]
async fn a_queue_target_with_no_document_is_dead_lettered_as_an_undisclosed_queue() {
    let rows = [
        Row {
            case: "the account's default bus, an unconditioned dead-letter grant",
            bus: None,
            grant: Grant::Unconditional,
            retry_attempts: None,
            published_while_disabled: 0,
        },
        Row {
            case: "the account's default bus, a target allowing no retry at all",
            bus: None,
            grant: Grant::Unconditional,
            retry_attempts: Some(0),
            published_while_disabled: 0,
        },
        Row {
            case: "a custom bus, a dead-letter grant scoped to the invoking rule",
            bus: Some("no-policy-target.bus"),
            grant: Grant::ScopedToTheRule,
            retry_attempts: None,
            published_while_disabled: 0,
        },
        Row {
            case: "a custom bus, two events swallowed by a disabled window, then enabled",
            bus: Some("no-policy-target-resumed.bus"),
            grant: Grant::ScopedToTheRule,
            retry_attempts: Some(0),
            published_while_disabled: 2,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = emulator();
        let rule = format!("no-policy-target-rule-{index}");

        if let Some(bus) = row.bus {
            served(&emulator, case, "CreateEventBus", &json!({ "Name": bus })).await;
        }
        let mut put_rule = json!({
            "Name": &rule,
            "EventPattern": json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] })
                .to_string(),
            "State": "ENABLED",
        });
        if let Some(bus) = row.bus {
            put_rule["EventBusName"] = json!(bus);
        }
        let ruled = served(&emulator, case, "PutRule", &put_rule).await;
        let rule_arn = ruled["RuleArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no RuleArn in {ruled}"))
            .to_string();

        // The target has granted this service nothing — it carries no document at all.
        let (target_url, target_arn) =
            given_queue_with_policy(&emulator, &format!("no-policy-target-{index}"), None).await;
        let scoped = match row.grant {
            Grant::Unconditional => None,
            Grant::ScopedToTheRule => Some(rule_arn.clone()),
        };
        let document = move |queue_arn: &str| grant_document(queue_arn, scoped.as_deref());
        let (dead_letter_url, dead_letter_arn) = given_queue_with_policy(
            &emulator,
            &format!("no-policy-dlq-{index}"),
            Some(&document),
        )
        .await;

        let mut target = json!({
            "Id": "bare",
            "Arn": &target_arn,
            "DeadLetterConfig": { "Arn": &dead_letter_arn },
        });
        if let Some(attempts) = row.retry_attempts {
            target["RetryPolicy"] = json!({
                "MaximumRetryAttempts": attempts,
                "MaximumEventAgeInSeconds": MAXIMUM_EVENT_AGE_IN_SECONDS,
            });
        }
        let mut put_targets = json!({
            "Rule": &rule,
            "Targets": [target],
        });
        if let Some(bus) = row.bus {
            put_targets["EventBusName"] = json!(bus);
        }
        let targeted = served(&emulator, case, "PutTargets", &put_targets).await;
        assert_eq!(
            targeted["FailedEntryCount"],
            json!(0),
            "case {case:?}: the queue target must be accepted, got {targeted}"
        );

        // A disabled window swallows its events: a rule that is not evaluated hands nothing
        // to its target, so nothing of that window is parked then or later.
        if row.published_while_disabled > 0 {
            let mut state_call = json!({ "Name": &rule });
            if let Some(bus) = row.bus {
                state_call["EventBusName"] = json!(bus);
            }
            served(&emulator, case, "DisableRule", &state_call).await;
            for event in 0..row.published_while_disabled {
                publish(&emulator, case, row.bus, &format!("disabled-{event}")).await;
            }
            let parked = drain(&emulator, &dead_letter_url).await;
            assert!(
                parked.is_empty(),
                "case {case:?}: a disabled rule parks nothing, got {:?}",
                markers(&parked)
            );
            served(&emulator, case, "EnableRule", &state_call).await;
        }

        // TWO publications while the rule is enabled: one dead letter each, and the id each
        // answer names belongs to its OWN refused call.
        publish(&emulator, case, row.bus, "enabled-0").await;
        publish(&emulator, case, row.bus, "enabled-1").await;

        let delivered = drain(&emulator, &target_url).await;
        assert!(
            delivered.is_empty(),
            "case {case:?}: a queue that granted nothing receives nothing, got {delivered:?}"
        );
        let parked = drain(&emulator, &dead_letter_url).await;
        assert_eq!(
            markers(&parked),
            vec!["enabled-0".to_string(), "enabled-1".to_string()],
            "case {case:?}: expected one dead letter for each event published while the rule \
             was enabled, got {:?}",
            markers(&parked)
        );

        let mut ids = Vec::with_capacity(parked.len());
        for message in &parked {
            let class = attribute(message, ERROR_CODE_ATTRIBUTE);
            assert_eq!(
                class, NO_RESOURCE,
                "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} \
                 {NO_RESOURCE:?}, got {class:?} in {message:?}"
            );
            let reported = attribute(message, ERROR_MESSAGE_ATTRIBUTE);
            let id = refused_call_id(&reported).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {:?} then the id of the refused call and \
                     {ANSWER_TAIL:?}, got {reported:?}",
                    answer_head()
                )
            });
            assert!(
                is_request_id(&id),
                "case {case:?}: expected a request id in the 8-4-4-4-12 form, got {id:?}"
            );
            // The class and the answer say nothing about WHICH delivery failed, so the
            // letter names the rule and the target beside them.
            let named_rule = attribute(message, RULE_ARN_ATTRIBUTE);
            assert_eq!(
                named_rule, rule_arn,
                "case {case:?}: expected {RULE_ARN_ATTRIBUTE} to name the invoking rule, got \
                 {named_rule:?}"
            );
            let named_target = attribute(message, TARGET_ARN_ATTRIBUTE);
            assert_eq!(
                named_target, target_arn,
                "case {case:?}: expected {TARGET_ARN_ATTRIBUTE} to name the refused target, \
                 got {named_target:?}"
            );
            // Those four are the WHOLE set: a send the documents in force over the queue
            // never admitted is not attempted again, so there is no retry accounting to
            // stamp beside them, whatever allowance the target's own `RetryPolicy` states.
            let mut stamped = [
                ERROR_CODE_ATTRIBUTE,
                ERROR_MESSAGE_ATTRIBUTE,
                RULE_ARN_ATTRIBUTE,
                TARGET_ARN_ATTRIBUTE,
            ]
            .map(str::to_string);
            stamped.sort();
            assert_eq!(
                attribute_names(message),
                stamped.to_vec(),
                "case {case:?}: expected exactly the four stamps on an unretried refusal, got \
                 {message:?}"
            );
            ids.push(id);
        }
        assert_ne!(
            ids[0], ids[1],
            "case {case:?}: expected each refused call its own id, got {:?} twice",
            ids[0]
        );
    }
}
