// SPDX-License-Identifier: CC0-1.0

//! Which message of a FIFO group a receive hands over once an earlier delivery of that group
//! has been RELEASED back to the queue, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! THE RULE: a FIFO queue hands each message group over in strict SEND order and serves
//! nothing of a group while one of its messages is in flight. A delivery that is RELEASED —
//! its visibility window lapsed, a consumer set that window to zero, or the receive took the
//! message under a zero-length window — puts the message back at its own position in that
//! send order, so it is handed over again AHEAD of every member of its group sent after it,
//! with one more delivery counted against it. The group moves past a message only when that
//! message is DELETED.
//!
//! The rows span what the rule generalises over: HOW the release happened (a receive that
//! asks for a zero-length window, a `ChangeMessageVisibility` to zero, and a window the
//! CLOCK ran out), how many messages the group holds (2, 3 and 5), HOW the group was written
//! (one `SendMessage` per message, one `SendMessageBatch`, or several — a batch send records
//! its entries in the order the request lists them, so either form leaves the same send order
//! to keep), how many messages one receive may carry (its head alone, or the group's whole
//! run), and whether the queue holds one group or several — order is defined within a group,
//! so a second group must not change which member of the first one comes over.
//!
//! A receive that carries the whole run is asserted POSITION by position: each element must
//! carry the `MD5OfBody` and the `ApproximateReceiveCount` of the body in its own position,
//! which is what tells the released head leading its group from the same set of bodies handed
//! over rotated.
//!
//! A visibility window is a documented duration measured in seconds at the shortest, so no
//! row sleeps for one: the row that lets a window lapse moves the instant the message stays
//! hidden until to the present through the engine seam
//! [`super::support::emulator_over_engine`], and everything it then asserts goes over the
//! wire like any other request.

use std::time::SystemTime;

use md5::{Digest, Md5};
use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::{
    queue_name_from_url, ComAmazonawsSqsAmazonsqsState,
};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{create_ok, emulator_over_engine, fifo_attributes, messages, ok, REGION};

/// The `VisibilityTimeout` a row's queue is created with: long enough that nothing comes back
/// on its own, so what a poll sees is the release the row made and not a lapsing window.
/// Inside the documented range of the attribute ("An integer from 0 to 43,200").
const HELD_FOR_SECONDS: &str = "600";

/// The group every row's messages under test belong to.
const UNDER_TEST: &str = "g00";

/// How a row hands a delivered message back to its group.
#[derive(Debug, Clone, Copy)]
enum Release {
    /// The receive asks for a zero-length window, so the message it hands over is available
    /// again at once.
    ZeroLengthWindow,
    /// The consumer changes the window of the handle it was given to zero.
    VisibilityChange,
    /// The window the receive was served under runs out.
    WindowLapsing,
}

/// How a row's producer wrote its group: one `SendMessage` per message, one
/// `SendMessageBatch` carrying them all, or two batches — a batch records its entries in the
/// order the request lists them, so every form leaves the same send order to keep.
#[derive(Debug, Clone, Copy)]
enum SendForm {
    /// One `SendMessage` request per message.
    OneAtATime,
    /// One `SendMessageBatch` carrying the whole group.
    OneBatch,
    /// Two `SendMessageBatch` requests, the group split between them.
    TwoBatches,
}

/// One delivery: the group it came from, the body handed over, the digest that body came
/// over with, the receipt handle minted for it and how many deliveries the queue has counted
/// against it.
#[derive(Debug, Clone)]
struct Delivered {
    group: String,
    body: String,
    md5_of_body: String,
    receipt_handle: String,
    receive_count: String,
}

/// The MD5 hex digest of `body`, derived here from the member's own rule — "an MD5 digest of
/// the non-URL-encoded message body string" — rather than from the emulator's helper.
fn md5_of(body: &str) -> String {
    hex::encode(Md5::digest(body.as_bytes()))
}

/// Receive at most `max` messages from the queue at `url` under a window of
/// `visibility_timeout` seconds, selecting the group and the delivery count of each.
async fn receive(
    router: &MultiServiceRouter,
    url: &str,
    max: i64,
    visibility_timeout: i64,
) -> Vec<Delivered> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": max,
            "VisibilityTimeout": visibility_timeout,
            "MessageSystemAttributeNames": ["MessageGroupId", "ApproximateReceiveCount"],
        }),
    )
    .await;
    messages(&reply)
        .iter()
        .map(|message| {
            let attribute = |name: &str| {
                message
                    .get("Attributes")
                    .and_then(|attributes| attributes.get(name))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            Delivered {
                group: attribute("MessageGroupId"),
                body: message["Body"].as_str().unwrap_or_default().to_string(),
                md5_of_body: message["MD5OfBody"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                receipt_handle: message["ReceiptHandle"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                receive_count: attribute("ApproximateReceiveCount"),
            }
        })
        .collect()
}

/// Make the window every message the queue at `url` still hides was handed over under run
/// out, by moving the instant it stays hidden until to the present — the end of a window
/// reached without sleeping for it. Nothing receives the message, so no later delivery can be
/// what released it.
fn lapse_window(engine: &engine::InMemoryEngine, url: &str) {
    let name = queue_name_from_url(url)
        .unwrap_or_else(|| panic!("case lapsing {url}: the url names no queue"))
        .to_string();
    let ended = SystemTime::now();
    let store = engine.state::<ComAmazonawsSqsAmazonsqsState>();
    let mut store = store.lock();
    let queue = store
        .queue_mut(REGION, &name)
        .unwrap_or_else(|| panic!("case lapsing {url}: no queue named {name}"));
    for message in &mut queue.messages {
        if message.invisible_until.is_some() {
            message.invisible_until = Some(ended);
        }
    }
}

/// Release `delivered` the way this row releases, so its group is open to a further receive.
async fn release(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    url: &str,
    how: Release,
    delivered: &[Delivered],
) {
    match how {
        // The receive already asked for a zero-length window, so the batch came back with it.
        Release::ZeroLengthWindow => {}
        Release::VisibilityChange => {
            for message in delivered {
                ok(
                    router,
                    "ChangeMessageVisibility",
                    json!({
                        "QueueUrl": url,
                        "ReceiptHandle": message.receipt_handle,
                        "VisibilityTimeout": 0,
                    }),
                )
                .await;
            }
        }
        Release::WindowLapsing => lapse_window(engine, url),
    }
}

/// The window a row's receive asks for: zero where that is how the row releases, and the
/// queue's own long window otherwise.
fn window(how: Release) -> i64 {
    match how {
        Release::ZeroLengthWindow => 0,
        _ => 600,
    }
}

/// Send `bodies` to `group` of the FIFO queue at `url`, one at a time, in order.
async fn send_each(router: &MultiServiceRouter, url: &str, group: &str, bodies: &[String]) {
    for body in bodies {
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

/// Send `bodies` to `group` of the FIFO queue at `url` as one `SendMessageBatch`, in order.
async fn send_batch(router: &MultiServiceRouter, url: &str, group: &str, bodies: &[String]) {
    let entries: Vec<Value> = bodies
        .iter()
        .enumerate()
        .map(|(index, body)| {
            json!({
                "Id": format!("e{index}"),
                "MessageBody": body,
                "MessageGroupId": group,
                "MessageDeduplicationId": body,
            })
        })
        .collect();
    let reply = ok(
        router,
        "SendMessageBatch",
        json!({ "QueueUrl": url, "Entries": entries }),
    )
    .await;
    let failed = reply
        .get("Failed")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        failed.is_empty(),
        "case batch send of {bodies:?} to {group}: every entry must be accepted, got {reply}"
    );
}

/// Write `bodies` to `group` of the FIFO queue at `url` the way `form` writes them.
async fn send_as(
    router: &MultiServiceRouter,
    url: &str,
    group: &str,
    bodies: &[String],
    form: SendForm,
) {
    match form {
        SendForm::OneAtATime => send_each(router, url, group, bodies).await,
        SendForm::OneBatch => send_batch(router, url, group, bodies).await,
        SendForm::TwoBatches => {
            let split = bodies.len().div_ceil(2);
            send_batch(router, url, group, &bodies[..split]).await;
            send_batch(router, url, group, &bodies[split..]).await;
        }
    }
}

/// Delete the message `receipt_handle` names, which is what lets its group move on.
async fn delete(router: &MultiServiceRouter, url: &str, receipt_handle: &str) {
    ok(
        router,
        "DeleteMessage",
        json!({ "QueueUrl": url, "ReceiptHandle": receipt_handle }),
    )
    .await;
}

/// The bodies a group holds, in send order.
fn group_bodies(group: &str, count: usize) -> Vec<String> {
    (0..count).map(|index| format!("{group}-m{index}")).collect()
}

/// The deliveries of `delivered` that came from the group under test.
fn under_test(delivered: &[Delivered]) -> Vec<Delivered> {
    delivered
        .iter()
        .filter(|message| message.group == UNDER_TEST)
        .cloned()
        .collect()
}

/// RULE: a released message is handed over AGAIN at its place in its group's send order, so a
/// consumer that lets a delivery go sees the same message once more — and the group reaches
/// the member behind it only once it is deleted.
#[tokio::test]
async fn a_released_message_is_redelivered_at_the_head_of_its_group() {
    // (case, messages in the group under test, how many groups the queue holds, release)
    let rows: &[(&str, usize, usize, Release)] = &[
        (
            "two messages, released by a zero-length window",
            2,
            1,
            Release::ZeroLengthWindow,
        ),
        (
            "two messages, released by a visibility change",
            2,
            1,
            Release::VisibilityChange,
        ),
        (
            "two messages, released by the window lapsing",
            2,
            1,
            Release::WindowLapsing,
        ),
        (
            "three messages, released by a visibility change",
            3,
            1,
            Release::VisibilityChange,
        ),
        (
            "five messages, released by the window lapsing",
            5,
            1,
            Release::WindowLapsing,
        ),
        // Order is defined WITHIN a group, so a second group sharing the queue cannot change
        // which member of the first one a poll hands over.
        (
            "three messages beside a second group, released by a zero-length window",
            3,
            2,
            Release::ZeroLengthWindow,
        ),
    ];

    for (index, (case, held, groups, how)) in rows.iter().copied().enumerate() {
        let (router, engine) = emulator_over_engine();
        let url = create_ok(
            &router,
            &format!("group-order-{index}.fifo"),
            &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
        )
        .await;
        let bodies = group_bodies(UNDER_TEST, held);
        send_each(&router, &url, UNDER_TEST, &bodies).await;
        for group in 1..groups {
            let other = format!("g{group:02}");
            let theirs = group_bodies(&other, held);
            send_each(&router, &url, &other, &theirs).await;
        }

        // The first delivery of the group is its head: nothing has been handed back yet, so
        // the group comes over from the member it was sent first.
        let first = receive(&router, &url, 10, window(how)).await;
        let mine = under_test(&first);
        assert_eq!(
            mine.first().map(|message| message.body.clone()),
            Some(bodies[0].clone()),
            "case {case}: the first poll must hand over the group's head, got {first:?}"
        );
        release(&router, &engine, &url, how, &first).await;

        // Released, so the SAME head comes over again — ahead of every member sent after it —
        // and the queue has counted a second delivery against it.
        let second = receive(&router, &url, 10, window(how)).await;
        let again = under_test(&second);
        assert_eq!(
            again
                .first()
                .map(|message| (message.body.clone(), message.receive_count.clone())),
            Some((bodies[0].clone(), "2".to_string())),
            "case {case}: the released head must be redelivered first, with a second delivery \
             counted against it, got {second:?}"
        );

        // Only a DELETE moves the group past it. The batch is released, taken again under a
        // window that keeps it in flight — so the handles it mints act on their messages — and
        // the head alone is deleted; the rest is released by its window running out.
        release(&router, &engine, &url, how, &second).await;
        let held = receive(&router, &url, 10, 600).await;
        let head = under_test(&held);
        let head = head
            .first()
            .unwrap_or_else(|| panic!("case {case}: the group handed nothing over, got {held:?}"));
        assert_eq!(
            head.body, bodies[0],
            "case {case}: the group must still begin at its head until that head is deleted, \
             got {held:?}"
        );
        delete(&router, &url, &head.receipt_handle).await;
        lapse_window(&engine, &url);
        let third = receive(&router, &url, 10, window(how)).await;
        let moved_on = under_test(&third);
        assert_eq!(
            moved_on.first().map(|message| message.body.clone()),
            Some(bodies[1].clone()),
            "case {case}: once the head is deleted the member behind it must come over, got \
             {third:?}"
        );
    }
}

/// RULE over a receive that may carry the group's WHOLE run: the run comes over in send order
/// with the released message at position 0 and every member sent after it behind it, and each
/// element carries the `MD5OfBody` and the `ApproximateReceiveCount` of the body in its own
/// position — one more delivery counted against the released head, one against each member
/// waiting for its first.
///
/// The rows span how the group was written (one message at a time, one batch, two batches),
/// how many messages it holds, and how the head was released.
#[tokio::test]
async fn a_released_head_leads_the_whole_run_its_group_hands_over() {
    // (case, messages in the group, how they were sent, release)
    let rows: &[(&str, usize, SendForm, Release)] = &[
        (
            "three sent in one batch, released by a visibility change",
            3,
            SendForm::OneBatch,
            Release::VisibilityChange,
        ),
        (
            "three sent in one batch, released by the window lapsing",
            3,
            SendForm::OneBatch,
            Release::WindowLapsing,
        ),
        (
            "two sent in one batch, released by a zero-length window",
            2,
            SendForm::OneBatch,
            Release::ZeroLengthWindow,
        ),
        (
            "five sent in two batches, released by a visibility change",
            5,
            SendForm::TwoBatches,
            Release::VisibilityChange,
        ),
        (
            "four sent one at a time, released by the window lapsing",
            4,
            SendForm::OneAtATime,
            Release::WindowLapsing,
        ),
    ];

    for (index, (case, held, form, how)) in rows.iter().copied().enumerate() {
        let (router, engine) = emulator_over_engine();
        let url = create_ok(
            &router,
            &format!("group-run-{index}.fifo"),
            &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
        )
        .await;
        let bodies = group_bodies(UNDER_TEST, held);
        send_as(&router, &url, UNDER_TEST, &bodies, form).await;

        // The head alone is taken, and handed back the way this row hands one back.
        let first = receive(&router, &url, 1, window(how)).await;
        assert_eq!(
            first.first().map(|message| message.body.clone()),
            Some(bodies[0].clone()),
            "case {case}: the first poll must hand over the group's head, got {first:?}"
        );
        release(&router, &engine, &url, how, &first).await;

        // One receive may now carry the group's whole run, which must be its send order with
        // the released head first.
        let whole = receive(&router, &url, 10, 600).await;
        let run = under_test(&whole);
        let handed: Vec<String> = run.iter().map(|message| message.body.clone()).collect();
        assert_eq!(
            handed, bodies,
            "case {case}: the group's run must come over in send order with the released head \
             first, got {whole:?}"
        );
        // Position by position: the digest and the delivery count belong to the body in that
        // position, so a run handed over rotated cannot pass by carrying the same set.
        for (position, message) in run.iter().enumerate() {
            let body = &bodies[position];
            let digest = md5_of(body);
            assert_eq!(
                message.md5_of_body, digest,
                "case {case}: position {position} ({body}) must carry MD5OfBody {digest}, got \
                 {message:?}"
            );
            let counted = if position == 0 { "2" } else { "1" };
            assert_eq!(
                message.receive_count, counted,
                "case {case}: position {position} ({body}) must carry ApproximateReceiveCount \
                 {counted}, got {message:?}"
            );
        }
    }
}

/// RULE, applied to a group a producer is still writing to: a message sent AFTER the release
/// joins the back of its group, so a drain hands the group over in pure send order with the
/// released head first.
#[tokio::test]
async fn a_message_sent_after_a_release_is_handed_over_behind_the_whole_group() {
    let case = "a send after the release of the group's head";
    let (router, engine) = emulator_over_engine();
    let url = create_ok(
        &router,
        "group-order-late-send.fifo",
        &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
    )
    .await;
    let waiting = group_bodies(UNDER_TEST, 3);
    send_each(&router, &url, UNDER_TEST, &waiting).await;

    // The head is handed over and released by a visibility change.
    let first = receive(&router, &url, 1, 600).await;
    assert_eq!(
        first.first().map(|message| message.body.clone()),
        Some(waiting[0].clone()),
        "case {case}: the first poll must hand over the group's head, got {first:?}"
    );
    release(&router, &engine, &url, Release::VisibilityChange, &first).await;

    // Only now is the late message sent: it is the newest member of the group, so it is served
    // last whatever the release did.
    let late = format!("{UNDER_TEST}-late");
    send_each(&router, &url, UNDER_TEST, std::slice::from_ref(&late)).await;

    // Drain one at a time, deleting each delivery so the group moves on.
    let mut handed: Vec<String> = Vec::new();
    for _ in 0..4 {
        let delivered = receive(&router, &url, 1, 600).await;
        let Some(message) = delivered.first() else {
            break;
        };
        handed.push(message.body.clone());
        delete(&router, &url, &message.receipt_handle).await;
    }
    let mut wanted = waiting.clone();
    wanted.push(late);
    assert_eq!(
        handed, wanted,
        "case {case}: the group must drain in send order, the released head first, got \
         {handed:?}"
    );
}

/// The invariant a release must not break: a group with a message IN FLIGHT hands over nothing
/// more, however many messages that group holds — "no two messages from the same group are
/// processed simultaneously".
#[tokio::test]
async fn a_group_holding_a_message_in_flight_still_hands_over_nothing() {
    let case = "a held head with two more messages waiting in the group";
    let (router, _engine) = emulator_over_engine();
    let url = create_ok(
        &router,
        "group-order-in-flight.fifo",
        &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
    )
    .await;
    let bodies = group_bodies(UNDER_TEST, 3);
    send_each(&router, &url, UNDER_TEST, &bodies).await;

    // One message of the group is taken and KEPT, which blocks the group.
    let held = receive(&router, &url, 1, 600).await;
    assert_eq!(
        held.first().map(|message| message.body.clone()),
        Some(bodies[0].clone()),
        "case {case}: the first poll must hand over the group's head, got {held:?}"
    );
    let blocked = receive(&router, &url, 10, 600).await;
    assert!(
        blocked.is_empty(),
        "case {case}: a group with a message in flight hands over nothing more, got {blocked:?}"
    );

    // Deleting the message in flight releases the group, which then resumes at the member
    // behind the one that was deleted.
    let handle = held
        .first()
        .unwrap_or_else(|| panic!("case {case}: the group handed nothing over"))
        .receipt_handle
        .clone();
    delete(&router, &url, &handle).await;
    let resumed = receive(&router, &url, 1, 600).await;
    assert_eq!(
        resumed.first().map(|message| message.body.clone()),
        Some(bodies[1].clone()),
        "case {case}: deleting the message in flight must open the group at the member behind \
         it, got {resumed:?}"
    );
}
