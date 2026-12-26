// SPDX-License-Identifier: CC0-1.0

//! Which message of a FIFO group a receive hands over once an earlier delivery of that group
//! has been RELEASED back to the queue, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! THE RULE: a FIFO queue hands its messages over in the order they became AVAILABLE for
//! delivery, inside a message group and across the groups alike. A message nothing has
//! delivered is available from its send, so a group nothing has handed back drains in send
//! order from its head; a message a delivery hid and that came back — its visibility window
//! lapsed, or a consumer handed it back by changing that window to zero — is available again
//! from the instant it came back, so it is handed over BEHIND the members that have been
//! waiting since they were sent. Delivery therefore resumes at the group's current head: a
//! consumer that releases a message and polls again reaches the group's next message instead of
//! the one it just handed back, and every member is reached rather than withheld behind a
//! message that keeps returning.
//!
//! The rows span what the rule generalises over: HOW the release happened (a receive that
//! asks for a zero-length window, a `ChangeMessageVisibility` to zero, and a window the
//! CLOCK ran out), how many messages the group holds (2, 3 and 5), and whether the queue
//! holds one group or several — order is defined within a group, so a second group must not
//! change what the first one hands over.
//!
//! A visibility window is a documented duration measured in seconds at the shortest, so no
//! row sleeps for one: the row that lets a window lapse moves the instant the message stays
//! hidden until to the present through the engine seam
//! [`super::support::emulator_over_engine`], and everything it then asserts goes over the
//! wire like any other request.

use std::collections::BTreeSet;
use std::time::SystemTime;

use serde_json::json;
use service_com_amazonaws_sqs_amazonsqs::state::{
    queue_name_from_url, ComAmazonawsSqsAmazonsqsState,
};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    create_ok, emulator_over_engine, fifo_attributes, messages, ok, REGION,
};

/// The `VisibilityTimeout` a row's queue is created with: long enough that nothing comes back
/// on its own, so what a poll sees is the release the row made and not a lapsing window.
/// Inside the documented range of the attribute ("An integer from 0 to 43,200").
const HELD_FOR_SECONDS: &str = "600";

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

/// One delivery: the body handed over and the receipt handle minted for it.
type Delivered = (String, String);

/// Receive one message from the queue at `url`, under a window of `visibility_timeout`
/// seconds, or `None` when the queue hands nothing over.
async fn receive_one(
    router: &MultiServiceRouter,
    url: &str,
    visibility_timeout: i64,
) -> Option<Delivered> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 1,
            "VisibilityTimeout": visibility_timeout,
        }),
    )
    .await;
    messages(&reply).first().map(|message| {
        (
            message["Body"].as_str().unwrap_or_default().to_string(),
            message["ReceiptHandle"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    })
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

/// Hand one message of the group over and release it the way this row releases, answering the
/// body that was handed over.
async fn deliver_and_release(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    url: &str,
    release: Release,
    case: &str,
) -> String {
    let window = match release {
        Release::ZeroLengthWindow => 0,
        _ => 600,
    };
    let (body, receipt_handle) = receive_one(router, url, window)
        .await
        .unwrap_or_else(|| panic!("case {case}: expected a message, the queue handed none over"));
    match release {
        Release::ZeroLengthWindow => {}
        Release::VisibilityChange => {
            ok(
                router,
                "ChangeMessageVisibility",
                json!({
                    "QueueUrl": url,
                    "ReceiptHandle": receipt_handle,
                    "VisibilityTimeout": 0,
                }),
            )
            .await;
        }
        Release::WindowLapsing => lapse_window(engine, url),
    }
    body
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

/// The bodies a group holds, in send order.
fn group_bodies(group: &str, count: usize) -> Vec<String> {
    (0..count).map(|index| format!("{group}-m{index}")).collect()
}

/// RULE: a consumer that releases each message it is handed and polls again walks its group
/// forward — every poll resumes at the group's current head, so the whole group is reached in
/// send order instead of the first message being served over and over.
#[tokio::test]
async fn releasing_a_message_resumes_the_group_at_the_message_behind_it() {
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
        // which member of the first one a poll resumes at.
        (
            "three messages beside a second group, released by a zero-length window",
            3,
            2,
            Release::ZeroLengthWindow,
        ),
    ];

    for (index, (case, held, groups, release)) in rows.iter().copied().enumerate() {
        let (router, engine) = emulator_over_engine();
        let url = create_ok(
            &router,
            &format!("group-order-{index}.fifo"),
            &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
        )
        .await;
        let mut expected: Vec<String> = Vec::new();
        for group in 0..groups {
            let group = format!("g{group:02}");
            let bodies = group_bodies(&group, held);
            send_each(&router, &url, &group, &bodies).await;
            expected.extend(bodies);
        }

        // One poll per message the queue holds, each one releasing what it was handed: every
        // message has to come over, and each group's members in send order.
        let mut handed: Vec<String> = Vec::with_capacity(expected.len());
        for _ in 0..expected.len() {
            handed.push(deliver_and_release(&router, &engine, &url, release, case).await);
        }
        let reached: BTreeSet<&String> = handed.iter().collect();
        let wanted: BTreeSet<&String> = expected.iter().collect();
        assert_eq!(
            reached, wanted,
            "case {case}: releasing each message must walk the queue's groups forward, got \
             {handed:?}"
        );
        for group in 0..groups {
            let group = format!("g{group:02}");
            let wanted = group_bodies(&group, held);
            let actual: Vec<String> = handed
                .iter()
                .filter(|body| body.starts_with(&group))
                .cloned()
                .collect();
            assert_eq!(
                actual, wanted,
                "case {case}: group {group} must come over in send order, got {handed:?}"
            );
        }
    }
}

/// RULE, the other half: a message that came BACK is available from the release, so a message
/// sent after that release is handed over behind it — the group's order is the order its
/// messages became available, which a late send joins at the back of.
#[tokio::test]
async fn a_released_message_is_handed_over_before_a_later_send() {
    let case = "a send after the release of the group's head";
    let (router, engine) = emulator_over_engine();
    let url = create_ok(
        &router,
        "group-order-late-send.fifo",
        &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
    )
    .await;
    let waiting = group_bodies("g00", 3);
    send_each(&router, &url, "g00", &waiting).await;

    // The head is handed over and released, so it is available again from that instant.
    let released = deliver_and_release(&router, &engine, &url, Release::VisibilityChange, case).await;
    assert_eq!(
        released, waiting[0],
        "case {case}: the first poll must hand over the group's head, got {released}"
    );

    // Only now is the late message sent: it became available after the release, so it is the
    // last of the group.
    let late = "g00-late".to_string();
    send_each(&router, &url, "g00", std::slice::from_ref(&late)).await;

    let mut handed: Vec<String> = Vec::new();
    for _ in 0..4 {
        handed.push(
            deliver_and_release(&router, &engine, &url, Release::VisibilityChange, case).await,
        );
    }
    let mut wanted: Vec<String> = waiting[1..].to_vec();
    wanted.push(waiting[0].clone());
    wanted.push(late);
    assert_eq!(
        handed, wanted,
        "case {case}: the messages still waiting come first, then the released head, then the \
         message sent after it, got {handed:?}"
    );
}

/// The invariant a release must not break: a group with a message IN FLIGHT hands over nothing
/// more, however the rest of the group stands — "no two messages from the same group are
/// processed simultaneously".
#[tokio::test]
async fn a_group_holding_a_message_in_flight_still_hands_over_nothing() {
    let case = "a held message with the rest of the group released";
    let (router, _engine) = emulator_over_engine();
    let url = create_ok(
        &router,
        "group-order-in-flight.fifo",
        &fifo_attributes(&[("VisibilityTimeout", HELD_FOR_SECONDS)]),
    )
    .await;
    let bodies = group_bodies("g00", 3);
    send_each(&router, &url, "g00", &bodies).await;

    // The head is released, so the next poll resumes at the message behind it — and that one
    // is KEPT, which blocks the group.
    let (head, _) = receive_one(&router, &url, 0)
        .await
        .unwrap_or_else(|| panic!("case {case}: expected the group's head"));
    assert_eq!(
        head, bodies[0],
        "case {case}: the first poll must hand over the group's head, got {head}"
    );
    let (held, _) = receive_one(&router, &url, 600)
        .await
        .unwrap_or_else(|| panic!("case {case}: expected the message behind the released head"));
    assert_eq!(
        held, bodies[1],
        "case {case}: the poll after the release must resume at the group's current head, got \
         {held}"
    );
    let blocked = receive_one(&router, &url, 600).await;
    assert!(
        blocked.is_none(),
        "case {case}: a group with a message in flight hands over nothing more, got {blocked:?}"
    );
}
