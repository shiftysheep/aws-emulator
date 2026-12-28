// SPDX-License-Identifier: CC0-1.0

//! How ONE receive of a FIFO queue lays several message groups out in its batch, driven over
//! the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness
//! in [`super::support`].
//!
//! THE RULE: a single `ReceiveMessage` on a FIFO queue may span several message groups, but it
//! fills the batch group by group — the run it carries of one group goes in whole, in that
//! group's send order, before another group is reached — so no group appears twice in a batch
//! and no group is fragmented across it. A consumer that splits the batch on group boundaries
//! (the documented way to hand each group to its own worker) therefore gets one slice per
//! group.
//!
//! The rows span what the rule generalises over: how many groups the queue holds (2, 3, 4 and
//! 5), how many messages each of them holds (2, 3 and 5), and what one receive asks for (1,
//! 3, 10), including a batch that fills up part-way through a group's run. Every row sends
//! the messages INTERLEAVED, so consecutive sends never share a group: that arrival order is
//! what tells a group-by-group fill apart from a walk over the arrival order.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{create_ok, emulator, fifo_attributes, messages, ok};

/// The `VisibilityTimeout` every row's queue is created with: long enough that nothing the
/// receive hands over comes back while the batch is being read. Inside the documented range of
/// the attribute ("An integer from 0 to 43,200").
const HELD_FOR_SECONDS: &str = "600";

/// `(group, body)` for `groups` groups of `per_group` messages each, interleaved so
/// consecutive sends never share a group.
fn interleaved(groups: usize, per_group: usize) -> Vec<(String, String)> {
    let mut sends = Vec::with_capacity(groups * per_group);
    for index in 0..per_group {
        for group in 0..groups {
            sends.push((format!("g{group:02}"), format!("g{group:02}-m{index:02}")));
        }
    }
    sends
}

/// Send `sends` to the FIFO queue at `url`, one message at a time, in order.
async fn send_each(router: &MultiServiceRouter, url: &str, sends: &[(String, String)]) {
    for (group, body) in sends {
        ok(
            router,
            "SendMessage",
            json!({
                "QueueUrl": url,
                "MessageBody": body,
                "MessageGroupId": group,
                "MessageDeduplicationId": body,
            }),
        )
        .await;
    }
}

/// One receive of at most `max` messages, as `(group, body)` per message in the order the
/// batch carries them.
async fn receive(router: &MultiServiceRouter, url: &str, max: i64) -> Vec<(String, String)> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": max,
            "MessageSystemAttributeNames": ["MessageGroupId"],
        }),
    )
    .await;
    messages(&reply)
        .iter()
        .map(|message| {
            (
                message
                    .get("Attributes")
                    .and_then(|attributes| attributes.get("MessageGroupId"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                message["Body"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The groups the batch names, in the order their runs appear — one entry per RUN, so a group
/// that appears in two separate runs appears twice here.
fn runs(batch: &[(String, String)]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for (group, _) in batch {
        if seen.last() != Some(group) {
            seen.push(group.clone());
        }
    }
    seen
}

/// RULE: one receive carries each message group it reaches as ONE contiguous run, in that
/// group's send order.
#[tokio::test]
async fn one_receive_carries_each_message_group_as_one_contiguous_run() {
    // (case, groups, messages per group, what one receive asks for)
    let rows: &[(&str, usize, usize, i64)] = &[
        ("three groups of three, ten at a time", 3, 3, 10),
        ("two groups of five, ten at a time", 2, 5, 10),
        ("four groups of two, ten at a time", 4, 2, 10),
        // More messages than one receive carries, so the batch fills up part-way through a
        // group's run: what it did carry is still contiguous and in send order.
        ("five groups of three, ten at a time", 5, 3, 10),
        ("three groups of three, three at a time", 3, 3, 3),
        // A receive that carries one message is one run of one, which the rule covers too.
        ("three groups of three, one at a time", 3, 3, 1),
    ];

    for (index, (case, groups, per_group, max)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let url = create_ok(
            &router,
            &format!("group-runs-{index}.fifo"),
            &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
        )
        .await;
        let sends = interleaved(groups, per_group);
        send_each(&router, &url, &sends).await;

        let batch = receive(&router, &url, max).await;
        let wanted = usize::try_from(max).unwrap_or(1).min(sends.len());
        assert_eq!(
            batch.len(),
            wanted,
            "case {case}: one receive of at most {max} over {} message(s) must carry {wanted}, \
             got {batch:?}",
            sends.len()
        );

        // Each group appears as exactly one run of the batch.
        let appearances = runs(&batch);
        let mut distinct = appearances.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(
            appearances.len(),
            distinct.len(),
            "case {case}: every group must come over as one contiguous run, got the run order \
             {appearances:?} for {batch:?}"
        );

        // And each run is that group's own send order, from the group's head.
        let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (group, body) in &sends {
            expected.entry(group.clone()).or_default().push(body.clone());
        }
        let mut carried: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (group, body) in &batch {
            carried.entry(group.clone()).or_default().push(body.clone());
        }
        for (group, bodies) in &carried {
            let sent = expected.get(group).cloned().unwrap_or_default();
            assert_eq!(
                bodies.as_slice(),
                &sent[..bodies.len()],
                "case {case}: group {group} must come over from its head in send order, got \
                 {batch:?}"
            );
        }
    }
}

/// The same fill read the other way round: a batch large enough for the whole queue carries
/// every group, each as its own run, and nothing is left behind.
#[tokio::test]
async fn a_batch_that_fits_the_queue_carries_every_group_as_its_own_run() {
    let case = "three groups of three, the shape a consumer splits on group boundaries";
    let router = emulator();
    let url = create_ok(
        &router,
        "group-runs-whole-queue.fifo",
        &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
    )
    .await;
    let sends = interleaved(3, 3);
    send_each(&router, &url, &sends).await;

    let batch = receive(&router, &url, 10).await;
    let appearances = runs(&batch);
    assert_eq!(
        appearances.len(),
        3,
        "case {case}: the batch must hold one run per group, got the run order {appearances:?} \
         for {batch:?}"
    );
    let carried: Vec<String> = batch.iter().map(|(_, body)| body.clone()).collect();
    for group in &appearances {
        let run: Vec<String> = carried
            .iter()
            .filter(|body| body.starts_with(group.as_str()))
            .cloned()
            .collect();
        let sent: Vec<String> = sends
            .iter()
            .filter(|(sent_group, _)| sent_group == group)
            .map(|(_, body)| body.clone())
            .collect();
        assert_eq!(
            run, sent,
            "case {case}: group {group} must come over whole and in send order, got {batch:?}"
        );
    }
}
