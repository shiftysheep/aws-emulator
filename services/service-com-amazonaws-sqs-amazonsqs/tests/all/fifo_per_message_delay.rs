// SPDX-License-Identifier: CC0-1.0

//! What a per-message `DelaySeconds` does on a FIFO queue, driven over the wire (`POST /`
//! with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! THE RULE, from `SendMessage$DelaySeconds` ("When you set FifoQueue, you can't set
//! DelaySeconds per message. You can set this parameter only on a queue level"): a FIFO queue
//! takes no per-message delay at all. A POSITIVE value is refused as a parameter that queue
//! type does not take, and a value of zero — which asks for nothing — is accepted and counts
//! for exactly as much as leaving the member out, so the QUEUE's own `DelaySeconds` still
//! holds the message back and a consumer sees it only once that delay has elapsed. A standard
//! queue does take a per-message delay, so there an explicit zero IS the message's delay.
//!
//! The rows span what the rule generalises over: the send API (`SendMessage` and
//! `SendMessageBatch`), the form the delay takes (omitted, an explicit zero, and a positive
//! value), the queue's own `DelaySeconds` (none and a configured one) and the queue TYPE, so
//! the rule is the FIFO rule and not a rule about zero.
//!
//! A delivery delay is a documented duration measured in seconds, so no row sleeps for one:
//! the row that watches a delayed message become receivable moves the instant it is withheld
//! until to the present through the engine seam [`super::support::emulator_over_engine`], and
//! everything it then asserts goes over the wire like any other request.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::{
    queue_name_from_url, ComAmazonawsSqsAmazonsqsState,
};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    call, create_ok, emulator_over_engine, error_code, fifo_attributes, message_counts, messages,
    ok, REGION,
};

/// The queue-level `DelaySeconds` a row configures, as the attribute carries it (text) and as
/// a row reasons about it. Inside the documented range of the attribute ("An integer from 0 to
/// 900 (15 minutes)").
const QUEUE_DELAY_SECONDS: &str = "10";

/// The error class a per-message delay on a FIFO queue is refused as, and the status it comes
/// with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const REFUSED_STATUS: u16 = 400;

/// How a row's send carries `DelaySeconds`.
#[derive(Debug, Clone, Copy)]
enum Delay {
    /// The member is left out altogether.
    Omitted,
    /// The member is carried, holding the value given.
    Given(i64),
}

/// Which API a row sends through.
#[derive(Debug, Clone, Copy)]
enum Through {
    Single,
    Batch,
}

/// Send `body` to the queue at `url` through `api`, carrying `delay` and — on a FIFO queue —
/// the group and deduplication token such a send needs. Answers the call's status and body.
async fn send(
    router: &MultiServiceRouter,
    url: &str,
    fifo: bool,
    api: Through,
    delay: Delay,
    body: &str,
) -> (u16, Value) {
    match api {
        Through::Single => {
            let mut request = json!({ "QueueUrl": url, "MessageBody": body });
            if fifo {
                request["MessageGroupId"] = json!("delayed-group");
                request["MessageDeduplicationId"] = json!(body);
            }
            if let Delay::Given(seconds) = delay {
                request["DelaySeconds"] = json!(seconds);
            }
            call(router, "SendMessage", &request).await
        }
        Through::Batch => {
            let mut entry = json!({ "Id": "only", "MessageBody": body });
            if fifo {
                entry["MessageGroupId"] = json!("delayed-group");
                entry["MessageDeduplicationId"] = json!(body);
            }
            if let Delay::Given(seconds) = delay {
                entry["DelaySeconds"] = json!(seconds);
            }
            call(
                router,
                "SendMessageBatch",
                &json!({ "QueueUrl": url, "Entries": [entry] }),
            )
            .await
        }
    }
}

/// The bodies one immediate receive of the queue at `url` hands over.
async fn received(router: &MultiServiceRouter, url: &str) -> Vec<String> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            // A short poll: the question is what is RECEIVABLE now, so the call waits for
            // nothing ("WaitTimeSeconds ... 0 ... short polling").
            "WaitTimeSeconds": 0,
        }),
    )
    .await;
    messages(&reply)
        .iter()
        .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Make every delay the queue at `url` is still withholding a message for elapse, by moving
/// the instant the message becomes available to the present — the end of a delay reached
/// without sleeping for it.
fn elapse_delay(engine: &engine::InMemoryEngine, url: &str) {
    let name = queue_name_from_url(url)
        .unwrap_or_else(|| panic!("case elapsing {url}: the url names no queue"))
        .to_string();
    let elapsed = SystemTime::now();
    let store = engine.state::<ComAmazonawsSqsAmazonsqsState>();
    let mut store = store.lock();
    let queue = store
        .queue_mut(REGION, &name)
        .unwrap_or_else(|| panic!("case elapsing {url}: no queue named {name}"));
    for message in &mut queue.messages {
        message.available_at = elapsed;
    }
}

/// RULE: on a FIFO queue a `DelaySeconds` of zero counts for as much as no `DelaySeconds` at
/// all — the queue's own delay still withholds the message — while on a standard queue that
/// same zero is the message's own delay and the message is receivable at once.
#[tokio::test]
async fn an_explicit_zero_delay_leaves_a_fifo_message_under_the_queues_own_delay() {
    // (case, FIFO, the send API, how the send carries DelaySeconds, whether the message must be
    //  receivable at once)
    let rows: &[(&str, bool, Through, Delay, bool)] = &[
        (
            "a FIFO send with no DelaySeconds",
            true,
            Through::Single,
            Delay::Omitted,
            false,
        ),
        (
            "a FIFO send carrying DelaySeconds 0",
            true,
            Through::Single,
            Delay::Given(0),
            false,
        ),
        (
            "a FIFO batch entry carrying DelaySeconds 0",
            true,
            Through::Batch,
            Delay::Given(0),
            false,
        ),
        (
            "a FIFO batch entry with no DelaySeconds",
            true,
            Through::Batch,
            Delay::Omitted,
            false,
        ),
        // A standard queue DOES take a per-message delay, so an explicit zero overrides the
        // queue's own value and the message is receivable straight away.
        (
            "a standard send carrying DelaySeconds 0",
            false,
            Through::Single,
            Delay::Given(0),
            true,
        ),
        (
            "a standard batch entry carrying DelaySeconds 0",
            false,
            Through::Batch,
            Delay::Given(0),
            true,
        ),
        (
            "a standard send with no DelaySeconds",
            false,
            Through::Single,
            Delay::Omitted,
            false,
        ),
    ];

    for (index, (case, fifo, api, delay, receivable_at_once)) in rows.iter().copied().enumerate() {
        let (router, engine) = emulator_over_engine();
        let name = format!(
            "per-message-delay-{index}{}",
            if fifo { ".fifo" } else { "" }
        );
        let attributes = if fifo {
            fifo_attributes(&[("DelaySeconds", QUEUE_DELAY_SECONDS)])
        } else {
            json!({ "DelaySeconds": QUEUE_DELAY_SECONDS })
        };
        let url = create_ok(&router, &name, &attributes).await;

        let body = format!("payload-{index}");
        let (status, answer) = send(&router, &url, fifo, api, delay, &body).await;
        assert_eq!(
            status, 200,
            "case {case}: the send must be accepted, got {status} with {answer}"
        );

        let delivered = received(&router, &url).await;
        let expected: Vec<String> = if receivable_at_once {
            vec![body.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            delivered, expected,
            "case {case}: with the queue's DelaySeconds at {QUEUE_DELAY_SECONDS}, expected \
             {expected:?} receivable at once, got {delivered:?}"
        );
        let counts = message_counts(&router, &url).await;
        let delayed = i64::from(!receivable_at_once);
        assert_eq!(
            counts.1, delayed,
            "case {case}: expected {delayed} delayed message(s), got {counts:?} (available, \
             delayed, in flight)"
        );

        // A withheld message is held back, not lost: once the delay has elapsed it is handed
        // over like any other.
        if !receivable_at_once {
            elapse_delay(&engine, &url);
            let after = received(&router, &url).await;
            assert_eq!(
                after,
                vec![body.clone()],
                "case {case}: the message must be receivable once the delay has elapsed, got \
                 {after:?}"
            );
        }
    }
}

/// The other half of the rule: a POSITIVE per-message delay is a parameter a FIFO queue does
/// not take, and is refused — which is what makes the accepted zero the only per-message value
/// such a queue sees.
#[tokio::test]
async fn a_positive_per_message_delay_is_refused_on_a_fifo_queue() {
    // (case, the send API, the delay asked for)
    let rows: &[(&str, Through, i64)] = &[
        ("a FIFO send asking for 5 seconds", Through::Single, 5),
        ("a FIFO send asking for 1 second", Through::Single, 1),
        ("a FIFO send asking for 900 seconds", Through::Single, 900),
    ];

    for (index, (case, api, seconds)) in rows.iter().copied().enumerate() {
        let (router, _engine) = emulator_over_engine();
        let url = create_ok(
            &router,
            &format!("per-message-delay-refused-{index}.fifo"),
            &fifo_attributes(&[("DelaySeconds", QUEUE_DELAY_SECONDS)]),
        )
        .await;
        let (status, answer) = send(
            &router,
            &url,
            true,
            api,
            Delay::Given(seconds),
            &format!("refused-{index}"),
        )
        .await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (REFUSED_STATUS, INVALID_PARAMETER_VALUE),
            "case {case}: expected a {REFUSED_STATUS} {INVALID_PARAMETER_VALUE}, got {status} \
             with {answer}"
        );
        let counts = message_counts(&router, &url).await;
        assert_eq!(
            counts,
            (0, 0, 0),
            "case {case}: a refused send must store nothing, got {counts:?} (available, \
             delayed, in flight)"
        );
    }
}
