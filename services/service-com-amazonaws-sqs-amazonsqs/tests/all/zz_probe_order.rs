// SPDX-License-Identifier: CC0-1.0

//! What a FIFO receive hands over when a whole BATCH of a message group became available
//! again at the same instant, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! THE RULE, the tie in the availability order [`super::fifo_group_order_after_a_release`]
//! asserts: a FIFO queue hands its messages over in the order they became available, and
//! members that became available at the SAME instant — the whole batch one delivery hid and
//! one release handed back together — keep the order they arrived in. So a consumer that
//! takes a batch and hands all of it back is served that batch again from its oldest member,
//! in send order, rather than in some order of its own.
//!
//! The rows span what the rule generalises over: how the batch came back (the receive's own
//! zero-length window and a `ChangeMessageVisibilityBatch` whose entries are in the reverse
//! of the delivery order, which must not reorder the group either) and how many messages the
//! batch carried (two and five).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::support::{create_ok, emulator, fifo_attributes, messages, ok};

/// The `VisibilityTimeout` the rows' queues are created with, in seconds: long enough that
/// nothing comes back on its own. Inside the documented range of the attribute ("An integer
/// from 0 to 43,200").
const HELD_FOR_SECONDS: &str = "600";

/// Send `count` messages to one message group of the FIFO queue at `url`, in order, and answer
/// the bodies in that order.
async fn send_each(router: &MultiServiceRouter, url: &str, count: usize) -> Vec<String> {
    let mut sent = Vec::with_capacity(count);
    for ordinal in 0..count {
        let body = format!("m{ordinal:02}");
        ok(
            router,
            "SendMessage",
            json!({
                "QueueUrl": url,
                "MessageBody": &body,
                "MessageGroupId": "one-group",
                "MessageDeduplicationId": &body,
            }),
        )
        .await;
        sent.push(body);
    }
    sent
}

/// Receive up to `max` messages under a window of `visibility_timeout` seconds, as
/// `(body, receipt handle)` in the order they were handed over.
async fn receive(
    router: &MultiServiceRouter,
    url: &str,
    max: usize,
    visibility_timeout: i64,
) -> Vec<(String, String)> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": max,
            "VisibilityTimeout": visibility_timeout,
        }),
    )
    .await;
    messages(&reply)
        .iter()
        .map(|message| {
            (
                message["Body"].as_str().unwrap_or_default().to_string(),
                message["ReceiptHandle"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: a batch of one group that came back together is handed over again in send order.
#[tokio::test]
async fn a_batch_released_together_comes_back_in_send_order() {
    // (case, how many messages the group holds, whether a batch visibility change releases
    // them in the reverse of the order they were handed over in)
    let rows: &[(&str, usize, bool)] = &[
        ("two messages handed back by the receive itself", 2, false),
        ("five messages handed back by the receive itself", 5, false),
        ("five messages handed back in the reverse order", 5, true),
    ];

    for (index, (case, held, reversed)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let url = create_ok(
            &router,
            &format!("batch-release-{index}.fifo"),
            &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
        )
        .await;
        let sent = send_each(&router, &url, held).await;

        // The whole group, handed over in send order and handed straight back — by the
        // receive's own zero-length window, or by a batch visibility change whose entries run
        // the other way.
        let handed = receive(&router, &url, held, if reversed { 600 } else { 0 }).await;
        let bodies: Vec<String> = handed.iter().map(|(body, _)| body.clone()).collect();
        assert_eq!(
            bodies, sent,
            "case {case}: the first receive must hand the group over in send order, got \
             {bodies:?}"
        );
        if reversed {
            let entries: Vec<_> = handed
                .iter()
                .rev()
                .enumerate()
                .map(|(position, (_, receipt_handle))| {
                    json!({
                        "Id": format!("e{position}"),
                        "ReceiptHandle": receipt_handle,
                        "VisibilityTimeout": 0,
                    })
                })
                .collect();
            ok(
                &router,
                "ChangeMessageVisibilityBatch",
                json!({ "QueueUrl": url, "Entries": entries }),
            )
            .await;
        }

        // They became available again together, so the next receive is the same group from its
        // oldest member on.
        let again = receive(&router, &url, held, 600).await;
        let bodies: Vec<String> = again.iter().map(|(body, _)| body.clone()).collect();
        assert_eq!(
            bodies, sent,
            "case {case}: a batch that came back together must be handed over in send order \
             again, got {bodies:?}"
        );
    }
}
