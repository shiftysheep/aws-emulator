// SPDX-License-Identifier: CC0-1.0

//! The instant a message driven back out of a dead-letter queue by a message movement task
//! was SENT to the queue it arrives in, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! The rule under test: `SentTimestamp` "returns the time the message was sent to the
//! queue" a receive reads it from (`ReceiveMessage`'s `MessageSystemAttributeNames`), so a
//! movement task — which DELIVERS each message it takes to its destination queue — stamps
//! the copy that arrives there at the move, while a `RedrivePolicy` moving a message to a
//! dead-letter queue re-sends nothing and leaves the instant it carries alone. Each row
//! therefore pins both halves: the dead-letter copy reports the instant the source queue
//! reported, and the redriven copy reports an instant inside the window the move ran in.
//!
//! The rows span what the rule generalises over: the TYPE of the queue pair (standard and
//! FIFO) and how long the message lay in the dead-letter queue before the move (seconds and
//! an hour). The dwell is a documented span measured in minutes at the longest useful
//! scale, so this suite reaches it the way [`super::dead_letter_instants`] does: it moves
//! the send instants a stored message carries into the past through the engine seam rather
//! than sleeping, and every request still goes over the wire.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::{
    queue_name_from_url, ComAmazonawsSqsAmazonsqsState,
};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    create_ok, emulator_over_engine, expected_arn, fifo_attributes, messages, ok, REGION,
};

/// How long a row waits for the state the clock and the task owe. Far longer than any row's
/// own schedule, so a slow machine cannot fail a row the emulator is still working through.
const DEADLINE: Duration = Duration::from_secs(20);

/// Make every message the queue at `url` holds as old as if it had been SENT `by` ago: that
/// is how a message that has lain in a dead-letter queue is reached without waiting for it.
fn age_sends(engine: &engine::InMemoryEngine, case: &str, url: &str, by: Duration) {
    let name = queue_name_from_url(url)
        .unwrap_or_else(|| panic!("case {case}: the url {url} names no queue"))
        .to_string();
    let store = engine.state::<ComAmazonawsSqsAmazonsqsState>();
    let mut store = store.lock();
    let queue = store
        .queue_mut(REGION, &name)
        .unwrap_or_else(|| panic!("case {case}: no queue named {name}"));
    for message in &mut queue.messages {
        message.sent_at = message.sent_at.checked_sub(by).unwrap_or(message.sent_at);
        message.retention_from = message
            .retention_from
            .checked_sub(by)
            .unwrap_or(message.retention_from);
    }
}

/// Now, as the epoch milliseconds a receive reports an instant in.
fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or_default()
}

/// Receive one message from the queue at `url`, releasing it at once so the row can read it
/// again, and answer `None` when the queue handed nothing over.
async fn receive_one(router: &MultiServiceRouter, url: &str) -> Option<Value> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 1,
            "VisibilityTimeout": 0,
            "WaitTimeSeconds": 1,
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    messages(&reply).first().cloned()
}

/// Receive from the queue at `url` until a message comes over or the deadline passes.
async fn await_message(router: &MultiServiceRouter, case: &str, url: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        if let Some(message) = receive_one(router, url).await {
            return message;
        }
    }
    panic!("case {case}: no message came over within {DEADLINE:?}")
}

/// `SentTimestamp` as the epoch milliseconds a receive reports it in.
fn sent_timestamp(case: &str, message: &Value) -> u128 {
    message
        .get("Attributes")
        .and_then(|attributes| attributes.get("SentTimestamp"))
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<u128>().ok())
        .unwrap_or_else(|| panic!("case {case}: no SentTimestamp in {message}"))
}

/// The `MessageId` a receive reported.
fn message_id(case: &str, message: &Value) -> String {
    message["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: no MessageId in {message}"))
        .to_string()
}

/// A message a movement task drives back out of a dead-letter queue is SENT to its
/// destination at the move, so it reports a `SentTimestamp` of the move — while the
/// dead-letter copy it was made from reports the one the source queue reported for it.
#[tokio::test]
async fn a_redriven_message_is_sent_to_its_destination_at_the_move() {
    // (case, whether the pair is FIFO, how long the message lay in the dead-letter queue)
    let rows: &[(&str, bool, Duration)] = &[
        ("a standard pair, seconds in the DLQ", false, Duration::from_secs(5)),
        ("a standard pair, an hour in the DLQ", false, Duration::from_secs(3_600)),
        ("a FIFO pair, seconds in the DLQ", true, Duration::from_secs(5)),
        ("a FIFO pair, an hour in the DLQ", true, Duration::from_secs(3_600)),
    ];

    for (index, (case, fifo, dwell)) in rows.iter().copied().enumerate() {
        let (router, engine) = emulator_over_engine();
        let suffix = if fifo { ".fifo" } else { "" };
        let dead_letter_name = format!("resent-{index}-dlq{suffix}");
        let source_name = format!("resent-{index}-source{suffix}");
        let dead_letter_arn = expected_arn(&dead_letter_name);
        let source_arn = expected_arn(&source_name);

        // Both queues hand a message straight back, so a row spends the source queue's
        // delivery allowance without waiting a visibility window out.
        let mut dead_letter_attributes = if fifo {
            fifo_attributes(&[])
        } else {
            json!({})
        };
        dead_letter_attributes["VisibilityTimeout"] = json!("0");
        let dead_letter_url = create_ok(&router, &dead_letter_name, &dead_letter_attributes).await;

        let mut source_attributes = dead_letter_attributes.clone();
        source_attributes["RedrivePolicy"] = json!(json!({
            "deadLetterTargetArn": &dead_letter_arn,
            "maxReceiveCount": 1,
        })
        .to_string());
        if fifo {
            source_attributes["ContentBasedDeduplication"] = json!("false");
        }
        let source_url = create_ok(&router, &source_name, &source_attributes).await;

        let body = format!("{case}: the poison message");
        let mut send = json!({"QueueUrl": &source_url, "MessageBody": &body});
        if fifo {
            send["MessageGroupId"] = json!("group");
            send["MessageDeduplicationId"] = json!(format!("token-{index}"));
        }
        ok(&router, "SendMessage", send).await;

        // The source queue's one delivery, and what IT reported the message was sent at.
        let from_source = await_message(&router, case, &source_url).await;
        let sent_to_source = sent_timestamp(case, &from_source);
        let source_id = message_id(case, &from_source);

        // The allowance is spent, so the next delivery attempt dead-letters the message
        // instead of handing it over again.
        let deadline = Instant::now() + DEADLINE;
        let from_dead_letter = loop {
            assert!(
                Instant::now() < deadline,
                "case {case}: expected the message to reach the dead-letter queue within \
                 {DEADLINE:?}"
            );
            if let Some(message) = receive_one(&router, &dead_letter_url).await {
                break message;
            }
            receive_one(&router, &source_url).await;
        };
        // The dead-letter move re-sends nothing: the copy carries the instant and the id
        // the send that put the message on the source queue gave it.
        assert_eq!(
            (
                sent_timestamp(case, &from_dead_letter),
                message_id(case, &from_dead_letter).as_str()
            ),
            (sent_to_source, source_id.as_str()),
            "case {case}: a dead-letter move does not re-send the message, so the copy \
             reports the send the source queue reported, got {from_dead_letter}"
        );

        // The message lies in the dead-letter queue for `dwell` before the task takes it.
        age_sends(&engine, case, &dead_letter_url, dwell);
        let lain = await_message(&router, case, &dead_letter_url).await;
        let sent_to_dead_letter = sent_timestamp(case, &lain);
        let dwell_millis = dwell.as_millis();
        assert_eq!(
            sent_to_dead_letter.saturating_add(dwell_millis),
            sent_to_source,
            "case {case}: the row only says anything if the copy has lain in the dead-letter \
             queue for {dwell:?}, got SentTimestamp {sent_to_dead_letter} against \
             {sent_to_source}"
        );

        // Driven back to the queue it came from.
        let before_move = now_millis();
        ok(
            &router,
            "StartMessageMoveTask",
            json!({"SourceArn": &dead_letter_arn, "DestinationArn": &source_arn}),
        )
        .await;
        let moved = await_message(&router, case, &source_url).await;
        let after_move = now_millis();

        assert_eq!(
            moved["Body"].as_str(),
            Some(body.as_str()),
            "case {case}: the redriven message must carry the body it was sent with, got \
             {moved}"
        );
        let moved_sent = sent_timestamp(case, &moved);
        assert!(
            moved_sent != sent_to_dead_letter,
            "case {case}: the task re-sends the message to its destination, so the copy must \
             not report the dead-letter copy's SentTimestamp {sent_to_dead_letter}, got \
             {moved_sent}"
        );
        assert!(
            (before_move..=after_move).contains(&moved_sent),
            "case {case}: the redriven copy was sent to its destination by the move, so its \
             SentTimestamp falls in [{before_move}, {after_move}], got {moved_sent}"
        );
        assert_ne!(
            message_id(case, &moved),
            message_id(case, &lain),
            "case {case}: a redriven message is a new message of its destination, so it is \
             delivered under an id of its own, got {moved}"
        );
    }
}
