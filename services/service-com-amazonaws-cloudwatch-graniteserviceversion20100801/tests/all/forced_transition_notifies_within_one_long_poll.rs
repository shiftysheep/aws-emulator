// SPDX-License-Identifier: CC0-1.0

//! A forced alarm transition's SNS action is executed BY the call that makes the transition, so
//! the subscribed queue is holding the notification for the consumer's very next long poll.
//!
//! The RULE under test: **when an alarm's `StateValue` changes, the actions configured for the
//! state it moved TO are invoked as part of that change, and an SNS topic among them receives the
//! alarm's notification envelope — so a queue subscribed to that topic hands the notification to
//! the FIRST `ReceiveMessage` that waits for one, without the consumer having to poll again.**
//! Sources: "When the updated state differs from the previous value, the action configured for
//! the appropriate state is invoked. For example, if your alarm is configured to send an Amazon
//! SNS message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an
//! SNS message" (`smithy_query(query="operation",operation="SetAlarmState")`), and "the actions to
//! execute when this alarm transitions to the ALARM state from any other state" with its
//! `OKActions` and `InsufficientDataActions` siblings (`PutMetricAlarmInput$AlarmActions`).
//!
//! What only this suite reaches is the PROMPTNESS of that delivery and the ENVELOPE it is wrapped
//! in. The sibling suites ([`crate::suppressed_transition_is_never_delivered_late`],
//! [`crate::sns_action_publish_grant`] and the started-emulator suite of the router target) poll
//! the queue again and again until a notification turns up and read only the alarm document inside
//! it, so a delivery the emulator deferred to a later evaluation, or an envelope that named no
//! topic and declared no type, is a failure none of them can see: a consumer that filters what it
//! receives on the envelope's own members would discard every such message and wait for one that
//! never comes. Here ONE receive is made per transition, long-polling for as long as Amazon SQS
//! lets a consumer wait, and every member the envelope announces the notification with is read.
//!
//! The rows differ along what the rule generalises over: which of the three modelled `StateValue`
//! values the alarm is moved to (`SetAlarmStateInput$StateValue`: one of ALARM | INSUFFICIENT_DATA
//! | OK) and therefore which of the alarm's three action lists the transition selects — the alarm
//! carries ONLY that row's list, so a delivery proves the list belonging to the state moved to was
//! the one executed.

use serde_json::{json, Value};

use crate::harness::{
    element, emulator, given_queue, grant_sns_delivery_from, rpc, sns, subscribe_queue, Emulator,
    TARGET_PREFIX,
};

/// How long the ONE receive each leg makes waits for the notification: the longest an Amazon SQS
/// consumer may long-poll ("The duration (in seconds) for which the call waits for a message to
/// arrive in the queue before returning", `ReceiveMessageRequest$WaitTimeSeconds`, maximum 20).
/// Generous on purpose — the receive returns as soon as something arrives, so a loaded host is
/// given room rather than failed, while a delivery that waits for a later evaluation still fails
/// the leg.
const WAIT_TIME_SECONDS: u32 = 20;

/// The state an alarm rests in while it is not in the one a row's action list fires on, so the
/// force a row makes is a state CHANGE and the resting force itself fires nothing (the alarm
/// carries no action list for the resting state).
fn resting_state(firing: &str) -> &'static str {
    match firing {
        "OK" => "ALARM",
        _ => "OK",
    }
}

/// One CloudWatch call, which must answer 200.
async fn cw(emulator: &Emulator, operation: &str, body: &Value) -> Value {
    rpc(emulator, "monitoring", TARGET_PREFIX, operation, body).await
}

/// Force the alarm `alarm` into `state` with `reason`, which is the call that invokes the actions
/// configured for `state`.
async fn force(emulator: &Emulator, alarm: &str, state: &str, reason: &str) {
    cw(
        emulator,
        "SetAlarmState",
        &json!({
            "AlarmName": alarm,
            "StateValue": state,
            "StateReason": reason,
        }),
    )
    .await;
}

/// A topic with a queue subscribed to it, the queue granting SNS the send scoped by
/// `aws:SourceArn` to that topic. Answers the topic's ARN and the queue's url.
async fn given_topic_with_subscriber(emulator: &Emulator, name: &str) -> (String, String) {
    let topic = element(
        &sns(emulator, "CreateTopic", &[("Name", name)]).await,
        "TopicArn",
    );
    let (url, queue_arn) = given_queue(emulator, name).await;
    grant_sns_delivery_from(emulator, &url, &queue_arn, &[&topic]).await;
    subscribe_queue(emulator, &topic, &queue_arn).await;
    (topic, url)
}

/// Everything ONE long-polling receive hands over from the queue at `url`, as the raw messages
/// Amazon SQS answers with.
async fn received_once(emulator: &Emulator, url: &str) -> Vec<Value> {
    let answered = rpc(
        emulator,
        "sqs",
        "AmazonSQS",
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": WAIT_TIME_SECONDS,
        }),
    )
    .await;
    answered["Messages"].as_array().cloned().unwrap_or_default()
}

/// RULE: a forced transition's SNS action is delivered to the subscribed queue within the one
/// long poll that follows it, enveloped as an Amazon SNS notification of the alarm's own topic.
#[tokio::test]
async fn a_forced_transition_is_delivered_within_the_first_long_poll() {
    // (case, the state the alarm is moved to, the action list that state selects)
    let rows: &[(&str, &str, &str)] = &[
        ("a move into ALARM fires AlarmActions", "ALARM", "AlarmActions"),
        ("a move into OK fires OKActions", "OK", "OKActions"),
        (
            "a move into INSUFFICIENT_DATA fires InsufficientDataActions",
            "INSUFFICIENT_DATA",
            "InsufficientDataActions",
        ),
    ];

    for (index, (case, firing, action_list)) in rows.iter().enumerate() {
        let emulator = emulator();
        let name = format!("prompt-notification-{index}");
        let (topic, url) = given_topic_with_subscriber(&emulator, &name).await;

        let alarm = format!("prompt-alarm-{index}");
        let mut written = json!({
            "AlarmName": alarm,
            "Namespace": "Custom/PromptNotification",
            "MetricName": "Errors",
            "Statistic": "Average",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanThreshold",
            // The series nothing publishes into, with the alarm keeping whatever state it is in
            // while it is unmeasured, so the only thing that moves this alarm is a force.
            "TreatMissingData": "missing",
        });
        // ONLY the list the row's state selects, so a delivery proves which list was executed.
        written[*action_list] = json!([topic.clone()]);
        cw(&emulator, "PutMetricAlarm", &written).await;

        // The alarm is parked in the state its own action list says nothing about, so the force
        // below is a state CHANGE. That move fires nothing of its own — the alarm carries no
        // action list for the resting state — which the single receive below also shows: a
        // notification it had published would be waiting in the same queue, and the receive takes
        // up to ten of them at once.
        force(
            &emulator,
            &alarm,
            resting_state(firing),
            "parked away from the firing state",
        )
        .await;

        // The transition under test, and the ONE receive that must already find its notification.
        let reason = format!("the reason {case} supplied");
        force(&emulator, &alarm, firing, &reason).await;
        let delivered = received_once(&emulator, &url).await;
        assert_eq!(
            delivered.len(),
            1,
            "case {case:?}: the transition into {firing:?} must hand the subscribed queue exactly \
             one notification within one long poll, got {delivered:?}"
        );

        // The envelope: what a consumer filters its own topic's notifications on.
        let body = delivered[0]["Body"].as_str().unwrap_or_default();
        let envelope: Value = serde_json::from_str(body).unwrap_or_else(|error| {
            panic!("case {case:?}: the body is not the SNS envelope ({error}): {body}")
        });
        assert_eq!(
            envelope["Type"].as_str(),
            Some("Notification"),
            "case {case:?}: the envelope must declare the notification type, got {envelope}"
        );
        assert_eq!(
            envelope["TopicArn"].as_str(),
            Some(topic.as_str()),
            "case {case:?}: the envelope must name the topic published to, got {envelope}"
        );
        assert!(
            envelope["MessageId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: the envelope must carry a message id, got {envelope}"
        );
        assert!(
            envelope["Timestamp"]
                .as_str()
                .is_some_and(|stamp| !stamp.is_empty()),
            "case {case:?}: the envelope must carry the instant it was published, got {envelope}"
        );

        // And the alarm document inside it: the alarm that moved, where it moved to and why.
        let message = envelope["Message"].as_str().unwrap_or_default();
        let notification: Value = serde_json::from_str(message).unwrap_or_else(|error| {
            panic!("case {case:?}: the message is not an alarm notification ({error}): {message}")
        });
        assert_eq!(
            notification["AlarmName"].as_str(),
            Some(alarm.as_str()),
            "case {case:?}: the notification must name the alarm that produced it, got \
             {notification}"
        );
        assert_eq!(
            notification["NewStateValue"].as_str(),
            Some(*firing),
            "case {case:?}: the notification must carry the state moved to, got {notification}"
        );
        assert_eq!(
            notification["NewStateReason"].as_str(),
            Some(reason.as_str()),
            "case {case:?}: the notification must carry the reason the force supplied, got \
             {notification}"
        );
    }
}
