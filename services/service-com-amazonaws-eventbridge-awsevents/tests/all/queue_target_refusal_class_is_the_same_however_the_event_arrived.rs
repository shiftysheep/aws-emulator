// SPDX-License-Identifier: CC0-1.0

//! WHICH class and WHICH answer a dead letter carries for a queue target whose documents
//! admit this service's send NOWHERE, read over HOW the event reached the bus the failing
//! rule lives on — end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter` with Amazon
//! SQS and IAM beside EventBridge on one engine, so every row is read where a consumer of a
//! dead-letter queue reads it: off the message attributes of the parked copy.
//!
//! The RULE asserted here: a delivery to a queue target is the `sqs:SendMessage` this
//! service makes as its own principal and under no role ("for Lambda functions, Amazon SNS
//! topics and Amazon SQS queues, EventBridge relies on resource-based policies",
//! `PutTargets`), so the queue's own documents decide it; Amazon SQS does not disclose a
//! queue it will not let the caller write to — it models no authorization failure on
//! `SendMessage` at all (`smithy_query(query="operation", operation="SendMessage",
//! model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
//! and answers such a send under its not-found code (`QueueDoesNotExist`, `awsQueryError`
//! `AWS.SimpleQueueService.NonExistentQueue` at HTTP 400) carrying the fixed sentence that
//! states the absence and the want of access without saying which holds. So the dead letter
//! carries the class that answer's own code belongs to (`NO_RESOURCE`) and that answer in
//! full — and NEITHER is a function of how the event got onto the bus: the decision is made
//! from the documents in force over the TARGET and the one answer its service gave, which a
//! publication's provenance is no part of.
//!
//! That last clause is what this suite adds to the per-document suites beside it
//! (`tests/all/queue_target_with_no_policy_dead_letter_wording.rs` for the answer's own text
//! and `tests/all/withheld_delivery_class_spans_target_services.rs` for which class each
//! form of withholding earns, neither of which is re-asserted here): its rows differ along
//! the event's ARRIVAL — published by a client straight onto the account's default bus,
//! published straight onto a custom bus, and FORWARDED onto a custom bus by a rule on
//! another bus whose target names that bus, where the event the failing rule is handed is a
//! copy EventBridge itself published rather than the one the client did. The dead letter
//! then names the rule whose delivery failed (the receiving one) rather than the rule that
//! forwarded the event.
//!
//! Each arrival path is also driven with the target queue GRANTING the send, so no row can
//! pass by failing every delivery: those rows deliver to that same queue and park nothing.
//!
//! The answer's own text comes from this crate's shared test harness
//! ([`crate::target_dispatch`]), where it is stated from that suite's own literals rather
//! than read from the implementation, so a wrong sentence in the implementation cannot make
//! a row pass and the two copies of one sentence cannot drift. The harness (the router with
//! EventBridge, Amazon SQS, IAM and the other services a target lives in on one engine) is
//! that suite's too.

use serde_json::{json, Value};

use crate::target_dispatch::{
    drain, emulator, events, given_queue, given_queue_with_policy, given_role, is_request_id,
    not_disclosed_answer_head, Emulator, ANSWER_TAIL, DETAIL_TYPE, SOURCE,
};

/// The service principal EventBridge reaches a resource-policy target as, and the one a
/// forwarding role trusts. Written out here rather than imported so a wrong constant in the
/// implementation cannot make a row pass.
const SERVICE_PRINCIPAL: &str = "events.amazonaws.com";

/// The class EventBridge dead-letters a send no document in force over the queue admits
/// under: the one that answer's own not-found code belongs to.
const NO_RESOURCE: &str = "NO_RESOURCE";

/// The action a forward onto another event bus performs, which the forwarding role is
/// allowed so that every row turns on the TARGET queue's documents alone.
const PUT_EVENTS_ACTION: &str = "events:PutEvents";

/// The dead-letter message attributes a consumer triages on.
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";
const ERROR_MESSAGE_ATTRIBUTE: &str = "ERROR_MESSAGE";
const RULE_ARN_ATTRIBUTE: &str = "RULE_ARN";
const TARGET_ARN_ATTRIBUTE: &str = "TARGET_ARN";

/// The id the one queue target of the failing rule carries.
const TARGET_ID: &str = "withheld";

/// The `MaximumEventAgeInSeconds` the rows state beside an allowance of no retry at all:
/// the least that member takes (`smithy_query(query="shape", shape="RetryPolicy")` —
/// `MaximumEventAgeInSeconds` `@range(min: 60, max: 86400)`).
const MINIMUM_EVENT_AGE_IN_SECONDS: i64 = 60;

/// How the event reaches the bus the FAILING rule lives on.
#[derive(Clone, Copy, Debug)]
enum Arrival {
    /// A client's own `PutEvents` onto that bus — the account's default one when the row
    /// names no bus, or the custom bus it names.
    Published { bus: Option<&'static str> },
    /// A copy EventBridge published onto the custom bus itself, for a rule on another bus
    /// whose target names that bus.
    Forwarded {
        from: &'static str,
        onto: &'static str,
    },
}

/// One row: the case, how the event arrives, and whether the target queue's document grants
/// this service the send (the control that keeps the table from passing by failing every
/// delivery).
struct Row {
    case: &'static str,
    arrival: Arrival,
    granted: bool,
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

/// Create the bus `name`; answers the ARN that service minted for it, which a forwarding
/// target names it by.
async fn given_bus(emulator: &Emulator, case: &str, name: &str) -> String {
    let created = served(emulator, case, "CreateEventBus", &json!({ "Name": name })).await;
    created["EventBusArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no EventBusArn in {created}"))
        .to_string()
}

/// A rule called `name` on `bus` (the account's default one when `bus` is `None`) matching
/// every event these rows publish, carrying `targets`; answers the ARN that service minted
/// for it, which is what a dead letter names the failing rule by.
async fn given_rule(
    emulator: &Emulator,
    case: &str,
    bus: Option<&str>,
    name: &str,
    targets: Value,
) -> String {
    let pattern = json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] }).to_string();
    let mut put_rule = json!({ "Name": name, "EventPattern": pattern, "State": "ENABLED" });
    let mut put_targets = json!({ "Rule": name, "Targets": targets });
    if let Some(bus) = bus {
        put_rule["EventBusName"] = json!(bus);
        put_targets["EventBusName"] = json!(bus);
    }
    let ruled = served(emulator, case, "PutRule", &put_rule).await;
    let arn = ruled["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RuleArn in {ruled}"))
        .to_string();
    let targeted = served(emulator, case, "PutTargets", &put_targets).await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets on {name} reported a failed entry: {targeted}"
    );
    arn
}

/// Publish one matching event onto `bus` (the account's default one when `bus` is `None`),
/// which must be accepted whole.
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

/// The string value of the dead letter's message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Every message attribute name `message` carries, in ascending order.
fn attribute_names(message: &Value) -> Vec<String> {
    let mut names: Vec<String> = message["MessageAttributes"]
        .as_object()
        .map(|attributes| attributes.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// The id of the one refused call `reported` names, where it is the answer a send no
/// document in force over the queue admitted reads back, with an id in place of the call it
/// names.
fn refused_call_id(reported: &str) -> Option<String> {
    reported
        .strip_prefix(&not_disclosed_answer_head())
        .and_then(|rest| rest.strip_suffix(ANSWER_TAIL))
        .map(str::to_string)
}

/// Bring the row's arrival path about, and answer the bus the failing rule must live on
/// (`None` for the account's default one) together with the bus the event is published onto.
async fn given_arrival(
    emulator: &Emulator,
    case: &str,
    index: usize,
    arrival: Arrival,
) -> (Option<String>, Option<String>) {
    match arrival {
        Arrival::Published { bus } => {
            if let Some(bus) = bus {
                given_bus(emulator, case, bus).await;
            }
            (bus.map(str::to_string), bus.map(str::to_string))
        }
        Arrival::Forwarded { from, onto } => {
            given_bus(emulator, case, from).await;
            let destination_arn = given_bus(emulator, case, onto).await;
            // The identity half of the forward allows the publication, so the row turns on
            // the TARGET queue's documents alone.
            let role_arn = given_role(
                emulator,
                &format!("arrival-forward-role-{index}"),
                SERVICE_PRINCIPAL,
                Some(PUT_EVENTS_ACTION),
            )
            .await;
            given_rule(
                emulator,
                case,
                Some(from),
                &format!("arrival-forwards-{index}"),
                json!([{ "Id": "bus", "Arn": destination_arn, "RoleArn": role_arn }]),
            )
            .await;
            (Some(onto.to_string()), Some(from.to_string()))
        }
    }
}

/// RULE: a queue target whose documents admit this service's send nowhere is dead-lettered
/// under the class that answer's own not-found code belongs to, carrying the undisclosed
/// answer Amazon SQS gives such a send in full and naming the rule and target it failed for
/// — whether the event was published onto the bus by a client or forwarded onto it by
/// another rule.
#[tokio::test]
async fn the_class_of_a_withheld_queue_delivery_does_not_follow_how_the_event_arrived() {
    let rows = [
        Row {
            case: "published straight onto the account's default bus",
            arrival: Arrival::Published { bus: None },
            granted: false,
        },
        Row {
            case: "published straight onto a custom bus",
            arrival: Arrival::Published {
                bus: Some("arrival-direct.bus"),
            },
            granted: false,
        },
        Row {
            case: "forwarded onto a custom bus by a rule on another bus",
            arrival: Arrival::Forwarded {
                from: "arrival-source.bus",
                onto: "arrival-destination.bus",
            },
            granted: false,
        },
        Row {
            case: "published straight onto the account's default bus, the queue granting the send",
            arrival: Arrival::Published { bus: None },
            granted: true,
        },
        Row {
            case: "forwarded onto a custom bus, the queue granting the send",
            arrival: Arrival::Forwarded {
                from: "arrival-granted-source.bus",
                onto: "arrival-granted-destination.bus",
            },
            granted: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = emulator();

        // The target: a queue granting this service nothing — it carries no document at all
        // — unless the row is one of the controls, whose queue grants the send.
        let target_name = format!("arrival-target-{index}");
        let (target_url, target_arn) = if row.granted {
            given_queue(&emulator, &target_name).await
        } else {
            given_queue_with_policy(&emulator, &target_name, None).await
        };
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, &format!("arrival-dlq-{index}")).await;

        let (failing_bus, publishing_bus) =
            given_arrival(&emulator, case, index, row.arrival).await;
        let rule_arn = given_rule(
            &emulator,
            case,
            failing_bus.as_deref(),
            &format!("arrival-rule-{index}"),
            json!([{
                "Id": TARGET_ID,
                "Arn": &target_arn,
                "DeadLetterConfig": { "Arn": &dead_letter_arn },
                "RetryPolicy": {
                    "MaximumRetryAttempts": 0,
                    "MaximumEventAgeInSeconds": MINIMUM_EVENT_AGE_IN_SECONDS,
                },
            }]),
        )
        .await;

        publish(&emulator, case, publishing_bus.as_deref(), "arrived").await;

        let delivered = drain(&emulator, &target_url).await;
        let parked = drain(&emulator, &dead_letter_url).await;

        if row.granted {
            assert_eq!(
                delivered.len(),
                1,
                "case {case:?}: expected the granting queue to receive the event, got \
                 {delivered:?}"
            );
            assert!(
                parked.is_empty(),
                "case {case:?}: a delivery the queue's document admits parks nothing, got \
                 {parked:?}"
            );
            continue;
        }

        assert!(
            delivered.is_empty(),
            "case {case:?}: a queue that granted nothing receives nothing, got {delivered:?}"
        );
        assert_eq!(
            parked.len(),
            1,
            "case {case:?}: expected exactly one dead letter, got {parked:?}"
        );
        let message = &parked[0];

        let class = attribute(message, ERROR_CODE_ATTRIBUTE);
        assert_eq!(
            class, NO_RESOURCE,
            "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {NO_RESOURCE:?}, \
             got {class:?} in {message:?}"
        );
        let reported = attribute(message, ERROR_MESSAGE_ATTRIBUTE);
        let refused_id = refused_call_id(&reported).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {:?} then the id of the refused call and \
                 {ANSWER_TAIL:?}, got {reported:?}",
                not_disclosed_answer_head()
            )
        });
        assert!(
            is_request_id(&refused_id),
            "case {case:?}: expected a request id in the 8-4-4-4-12 form, got {refused_id:?}"
        );

        // The class and the answer say nothing about WHICH delivery failed, so the letter
        // names the rule whose delivery failed — the one on the bus the event reached, not
        // the rule that forwarded it there — and the target it failed for.
        let named_rule = attribute(message, RULE_ARN_ATTRIBUTE);
        assert_eq!(
            named_rule, rule_arn,
            "case {case:?}: expected {RULE_ARN_ATTRIBUTE} to name the rule whose delivery \
             failed, got {named_rule:?}"
        );
        let named_target = attribute(message, TARGET_ARN_ATTRIBUTE);
        assert_eq!(
            named_target, target_arn,
            "case {case:?}: expected {TARGET_ARN_ATTRIBUTE} to name the refused target, got \
             {named_target:?}"
        );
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
    }
}
