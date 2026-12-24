// SPDX-License-Identifier: CC0-1.0

//! The ACKNOWLEDGEMENT a device's command-execution report is answered with on the reserved
//! MQTT topics.
//!
//! RULE: a report a device publishes on
//! `$aws/commands/things/{thingName}/executions/{executionId}/response/{format}` is answered
//! with exactly one message on that execution's own
//! `…/response/accepted/{format}` topic when the service APPLIED it, and on
//! `…/response/rejected/{format}` when it did not — so a device that waits for the service's
//! answer before clearing its local state is told the outcome either way, whichever status
//! it reported.
//!
//! The rows span what the rule generalises over: each status a device may report
//! (`service_common::iot_mqtt_broker::commands::DEVICE_REPORTABLE_STATUSES` — `IN_PROGRESS`,
//! `SUCCEEDED`, `FAILED`, `REJECTED`), a report carrying a `statusReason` and one carrying
//! none, and a report the service cannot apply at all (a body that is no report, and an
//! execution the device does not hold), over both payload format levels the reserved topics
//! are published with.
//!
//! The device's own subscription is the one a device agent makes — the single-level wildcard
//! over the execution level — and it is held OFFLINE on a persistent session, so what the
//! broker published for it is read off the session rather than over a socket this suite would
//! have to hold open (the socket half of this exchange is driven by the router suite
//! `core/router/tests/all/iot_command_execution_over_reserved_mqtt_topics.rs`).

use serde_json::{json, Value};
use service_common::iot_mqtt_broker::commands::{
    accepted_topic, rejected_topic, response_topic, CommandsPlane, CBOR_FORMAT, JSON_FORMAT,
};
use service_common::iot_mqtt_broker::{broker_state, publish_to_subscribers};

use crate::support::Emulator;

/// The filter a device agent subscribes its own acknowledgements under: every execution of
/// this device (`+` over the execution level), on one payload format.
fn accepted_filter(thing: &str, format: &str) -> String {
    format!("$aws/commands/things/{thing}/executions/+/response/accepted/{format}")
}

/// The same for the answers a refused report is given.
fn rejected_filter(thing: &str, format: &str) -> String {
    format!("$aws/commands/things/{thing}/executions/+/response/rejected/{format}")
}

/// Put `thing`'s MQTT session in the shared broker, subscribed to both answer filters and
/// OFFLINE on a persistent session — so every answer the broker publishes for it is kept on
/// the session for this suite to read ([`Emulator::subscribe_to`], the one session seam this
/// crate's suites share).
fn subscribe_to_answers(emulator: &Emulator, thing: &str) {
    let filters: Vec<String> = [JSON_FORMAT, CBOR_FORMAT]
        .into_iter()
        .flat_map(|format| [accepted_filter(thing, format), rejected_filter(thing, format)])
        .collect();
    emulator.subscribe_to(thing, &filters);
}

/// Serve one device report exactly as the broker's own PUBLISH path serves it: the report is
/// applied to the execution it addresses and the answer is published to the device's
/// subscriptions. Answers the messages that reached the device's session, oldest first
/// ([`Emulator::announcements`], which drains the session the way every suite of this crate
/// reads what was published for a device).
fn report(emulator: &Emulator, topic: &str, body: &[u8], thing: &str) -> Vec<(String, Value)> {
    let engine = emulator.engine();
    let plane = CommandsPlane::of(&**engine).expect("the shared IoT commands plane");
    let broker = broker_state(&**engine).expect("the shared MQTT broker store");
    if let Some(answer) = plane.apply_report(topic, body) {
        publish_to_subscribers(&broker, &answer);
    }
    emulator.announcements(thing)
}

/// What one row reports and what the device must be answered with.
struct Row {
    case: &'static str,
    /// The payload format level the report is published on, which the answer is published on
    /// too.
    format: &'static str,
    /// The report body the device publishes.
    body: &'static str,
    /// The status the execution must then hold, for a report the service applies.
    applied: Option<&'static str>,
}

/// RULE: every report the service applies is acknowledged once on the execution's `accepted`
/// topic, naming the execution and the status it now holds.
#[tokio::test]
async fn an_applied_device_report_is_acknowledged_on_the_executions_accepted_topic() {
    // The rows span every status a device may report, with and without a reason, over both
    // payload format levels.
    let rows = [
        Row {
            case: "a device taking the work up",
            format: JSON_FORMAT,
            body: r#"{"status":"IN_PROGRESS"}"#,
            applied: Some("IN_PROGRESS"),
        },
        Row {
            case: "a device succeeding with a reason",
            format: JSON_FORMAT,
            body: r#"{"status":"SUCCEEDED","statusReason":{"reasonCode":"DONE"}}"#,
            applied: Some("SUCCEEDED"),
        },
        Row {
            case: "a device failing",
            format: CBOR_FORMAT,
            body: r#"{"status":"FAILED","statusReason":{"reasonCode":"DEVICE_ERROR"}}"#,
            applied: Some("FAILED"),
        },
        Row {
            case: "a device rejecting the work",
            format: JSON_FORMAT,
            body: r#"{"status":"REJECTED","statusReason":{"reasonCode":"UNSUPPORTED_COMMAND","reasonDescription":"the device will not run it"}}"#,
            applied: Some("REJECTED"),
        },
        Row {
            case: "a device rejecting the work with no reason",
            format: CBOR_FORMAT,
            body: r#"{"status":"REJECTED"}"#,
            applied: Some("REJECTED"),
        },
        Row {
            case: "a body that is no report",
            format: JSON_FORMAT,
            body: r#"{"status":"NOT_A_STATUS"}"#,
            applied: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let thing = format!("report-ack-{index}");
        let emulator = Emulator::new();
        subscribe_to_answers(&emulator, &thing);
        let execution_id = emulator.start_command_on(&thing, None).await;

        let answers = report(
            &emulator,
            &response_topic(&thing, &execution_id, row.format),
            row.body.as_bytes(),
            &thing,
        );
        assert_eq!(
            answers.len(),
            1,
            "case {case:?}: the report must be answered exactly once, got {answers:?}"
        );
        let (topic, body) = &answers[0];
        match row.applied {
            Some(status) => {
                assert_eq!(
                    (topic.as_str(), body["executionId"].as_str(), body["status"].as_str()),
                    (
                        accepted_topic(&thing, &execution_id, row.format).as_str(),
                        Some(execution_id.as_str()),
                        Some(status)
                    ),
                    "case {case:?}: expected the report acknowledged on the execution's \
                     accepted topic, got {topic} with {body}"
                );
                let (stored, _) = emulator.stored(&thing, &execution_id);
                assert_eq!(
                    stored, status,
                    "case {case:?}: the acknowledged status must be the one the execution \
                     now holds, got {stored:?}"
                );
            }
            None => {
                assert_eq!(
                    topic.as_str(),
                    rejected_topic(&thing, &execution_id, row.format).as_str(),
                    "case {case:?}: a report the service cannot apply is answered on the \
                     execution's rejected topic, got {topic} with {body}"
                );
                assert!(
                    body["error"].as_str().is_some_and(|code| !code.is_empty()),
                    "case {case:?}: a refusal names its code, got {body}"
                );
            }
        }
    }
}

/// RULE (the other half): a report naming an execution the device does not hold is answered
/// on that execution's own `rejected` topic, and a publication that is no report at all is
/// answered on neither.
#[tokio::test]
async fn a_report_the_service_cannot_place_is_answered_on_the_rejected_topic() {
    const THING: &str = "report-ack-unplaceable";
    let emulator = Emulator::new();
    subscribe_to_answers(&emulator, THING);
    // The device holds one execution, so the store is not empty when the rows below name
    // another.
    let held = emulator.start_command_on(THING, None).await;
    assert!(!held.is_empty(), "setup: the start must mint an execution id");

    let absent = "nosuchcommandexecution";
    let answers = report(
        &emulator,
        &response_topic(THING, absent, JSON_FORMAT),
        br#"{"status":"SUCCEEDED"}"#,
        THING,
    );
    assert_eq!(
        answers.len(),
        1,
        "case \"an execution the device does not hold\": the report must be answered once, \
         got {answers:?}"
    );
    assert_eq!(
        answers[0].0.as_str(),
        rejected_topic(THING, absent, JSON_FORMAT).as_str(),
        "case \"an execution the device does not hold\": expected the answer on that \
         execution's rejected topic, got {:?}",
        answers[0]
    );

    // A publication on a topic that is no report addresses no execution, so nothing is
    // applied and nothing is answered.
    let carried = report(
        &emulator,
        &format!("$aws/commands/things/{THING}/executions/{held}/request/json"),
        br#"{"status":"SUCCEEDED"}"#,
        THING,
    );
    assert!(
        carried.is_empty(),
        "case \"the request topic\": a publication that is no report is answered with \
         nothing, got {carried:?}"
    );
    let (stored, _) = emulator.stored(THING, &held);
    assert_eq!(
        stored, "QUEUED",
        "case \"the request topic\": the execution the publication named is left as the \
         start created it, got {stored:?}"
    );
}

/// RULE, the shape the recorded exchange takes: a device's FIRST and ONLY report — a
/// terminal status, with no progress report before it — is applied and acknowledged once on
/// that execution's own `accepted` topic, for a device subscribed to that topic ALONE.
///
/// The axes it adds to the table above are the ones that exchange turns on: the device asked
/// for no request topic, so the acknowledgement is the only message the broker ever hands it;
/// the terminal report is the first one the execution ever sees; and the start armed an
/// `executionTimeoutSeconds` window the report answers inside. The reason the device gave
/// travels onto the record the control plane then reads.
#[tokio::test]
async fn a_terminal_first_report_is_acknowledged_to_a_device_subscribed_to_that_topic_alone() {
    // (case, the device, the terminal status it reports first, the window the start armed)
    let rows: [(&str, &str, &str, Option<i64>); 3] = [
        ("a rejection inside the start's own window", "report-ack-only-1", "REJECTED", Some(300)),
        ("a rejection with no window armed", "report-ack-only-2", "REJECTED", None),
        ("a failure inside the start's own window", "report-ack-only-3", "FAILED", Some(300)),
    ];

    for (case, thing, status, window) in rows {
        let emulator = Emulator::new();
        // The device listens for the ACKNOWLEDGEMENT of its own reports and for nothing
        // else: no request topic, no rejected topic.
        emulator.subscribe_to(thing, &[accepted_filter(thing, JSON_FORMAT)]);
        let execution_id = emulator.start_command_on(thing, window).await;

        let answers = report(
            &emulator,
            &response_topic(thing, &execution_id, JSON_FORMAT),
            format!(
                r#"{{"status":"{status}","statusReason":{{"reasonCode":"DEVICE_BUSY","reasonDescription":"another command is running"}}}}"#
            )
            .as_bytes(),
            thing,
        );
        assert_eq!(
            answers.len(),
            1,
            "case {case:?}: the terminal report must be acknowledged exactly once, got \
             {answers:?}"
        );
        let (topic, body) = &answers[0];
        assert_eq!(
            (topic.as_str(), body["executionId"].as_str(), body["status"].as_str()),
            (
                accepted_topic(thing, &execution_id, JSON_FORMAT).as_str(),
                Some(execution_id.as_str()),
                Some(status)
            ),
            "case {case:?}: expected the acknowledgement on the execution's accepted topic, \
             got {topic} with {body}"
        );
        let (stored, _) = emulator.stored(thing, &execution_id);
        assert_eq!(
            stored, status,
            "case {case:?}: the acknowledged status must be the one the execution now holds, \
             got {stored:?}"
        );
    }
}

/// The two answers carry the members AWS publishes on them, which is what a device agent
/// reads: `executionId` and `status` on the accepted one, `executionId`, `error` and
/// `errorMessage` on the rejected one.
#[tokio::test]
async fn each_answer_carries_the_members_a_device_reads() {
    const THING: &str = "report-ack-members";
    let emulator = Emulator::new();
    subscribe_to_answers(&emulator, THING);
    let execution_id = emulator.start_command_on(THING, None).await;

    let accepted = report(
        &emulator,
        &response_topic(THING, &execution_id, JSON_FORMAT),
        br#"{"status":"IN_PROGRESS"}"#,
        THING,
    );
    let (_, body) = &accepted[0];
    assert_eq!(
        body,
        &json!({ "executionId": execution_id, "status": "IN_PROGRESS" }),
        "case \"an applied report\": expected the accepted answer's own members, got {body}"
    );

    let refused = report(
        &emulator,
        &response_topic(THING, &execution_id, JSON_FORMAT),
        b"not a json document",
        THING,
    );
    let (_, body) = &refused[0];
    assert_eq!(
        body["executionId"].as_str(),
        Some(execution_id.as_str()),
        "case \"a refused report\": the answer names the execution it addressed, got {body}"
    );
    assert!(
        body["error"].as_str().is_some_and(|code| !code.is_empty())
            && body["errorMessage"]
                .as_str()
                .is_some_and(|message| !message.is_empty()),
        "case \"a refused report\": the answer carries the code and the sentence of the \
         refusal, got {body}"
    );
}
