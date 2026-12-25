// SPDX-License-Identifier: CC0-1.0

//! A chain built through this service's creates delivers: end to end over the
//! real `MultiServiceRouter`, with Amazon SQS mounted beside EventBridge V2 on ONE engine, so
//! the delivery is asserted where a client observes it — in the depth the target queue reports
//! and in the messages it hands back.
//!
//! The rule under test: **a resource this service mints is a resource like any other: the bus
//! provisions, the subscriber on it runs, and an event published to that bus is delivered to the
//! subscriber's target.**
//!
//! Why this suite: a create refused mints no bus, so every resource
//! built on that bus — the subscriber and the delivery it owes — is impossible, and a client
//! watching the target queue sees a depth that never rises and a receive that returns nothing.
//! What each create does with the idempotency token it carries is
//! `crate::a_create_is_served_whether_or_not_it_states_a_token`'s rule; what is pinned HERE is
//! that a built chain really does carry an event to its target.
//!
//! The rows span the number of events one publish carries — one, two, and more than the ten a
//! single `SendMessageBatch` holds, so the fan-out crosses the batch bound — rather than one
//! recorded count. Each row asserts the depth the queue reports and that every message it hands
//! back carries `MessageId`, `ReceiptHandle`, `MD5OfBody` and `Body`.
//!
//! Nothing here waits on the wall clock: a publish performs the deliveries it has made due
//! before it answers, so a read that follows it is a read of a settled queue. The one wait is
//! for the bus's own provisioning transition, polled for the CONDITION (`ACTIVE`) under a
//! generous deadline.

use std::time::Instant;

use engine::InMemoryEngine;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::put_events::PutEvents;
use eventsv2::ops::types::{
    CreateEventBusInput, CreateSubscriberInput, DescribeEventBusInput, DescribeSubscriberInput,
    InvokeConfiguration, PutEventsInput, PutEventsRequestEntry,
};

use crate::subscriber_delivery::{
    emulator, eventsv2_ok, given_queue, queue_depth, received_bodies, PATIENCE, POLL_INTERVAL,
};

/// The role a subscriber's `InvokeConfiguration` names, of the modelled `RoleArn` shape.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/event-delivery";

/// The run state a subscriber reports while it is delivering.
/// Source: `smithy_query(query="shape", shape="SubscriberState")` — `RUNNING`.
const RUNNING: &str = "RUNNING";

/// How many messages one `SendMessageBatch` carries at most, per
/// `com.amazonaws.sqs#TooManyEntriesInBatchRequest`: "the maximum number of entries you can
/// include in a single `SendMessageBatch` … request is 10". A row past it makes the fan-out
/// cross the bound.
const MAX_QUEUE_BATCH_ENTRIES: usize = 10;

/// A bus called `name` created with the `ClientToken` every call of this service that takes one
/// is served only with, polled until it reports `ACTIVE` — the state `CreateSubscriber` requires
/// of it.
async fn tokenless_active_bus(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = eventsv2_ok::<CreateEventBus<InMemoryEngine>>(
        router,
        &CreateEventBusInput {
            name: name.to_string(),
            // The token a code-generated client fills in
            // (`crate::a_create_is_served_whether_or_not_it_states_a_token`);
            // what this suite is about is the DELIVERY chain, not the member.
            client_token: Some(format!("{name}-token")),
            ..Default::default()
        },
        case,
    )
    .await;
    let arn = created
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: CreateEventBus reported no EventBusArn"));

    let deadline = Instant::now() + PATIENCE;
    loop {
        let described = eventsv2_ok::<DescribeEventBus<InMemoryEngine>>(
            router,
            &DescribeEventBusInput {
                event_bus_arn: arn.clone(),
            },
            case,
        )
        .await;
        if described.state.as_deref() == Some("ACTIVE") {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the bus {arn} never became ACTIVE, last state {:?}",
            described.state
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A subscriber on `event_bus_arn` delivering to `target_arn`, created with the `ClientToken`
/// such a create is served with.
async fn tokenless_subscriber(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    event_bus_arn: &str,
    target_arn: &str,
) -> String {
    let created = eventsv2_ok::<CreateSubscriber<InMemoryEngine>>(
        router,
        &CreateSubscriberInput {
            name: name.to_string(),
            event_bus_arn: event_bus_arn.to_string(),
            invoke_configuration: InvokeConfiguration {
                role_arn: ROLE_ARN.to_string(),
                target_arn: target_arn.to_string(),
                ..Default::default()
            },
            client_token: Some(format!("{name}-token")),
            ..Default::default()
        },
        case,
    )
    .await;
    created
        .subscriber_arn
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubscriber reported no SubscriberArn"))
}

/// One event entry carrying `detail`.
fn entry(detail: &str) -> PutEventsRequestEntry {
    PutEventsRequestEntry {
        source: "orders.service".to_string(),
        detail_type: "OrderPlaced".to_string(),
        detail: Some(detail.to_string()),
        ..Default::default()
    }
}

/// A queue a tokenless subscriber targets holds every event a tokenless publish accepts onto
/// the tokenless bus the subscriber sits on, and hands those messages back.
#[tokio::test]
async fn a_chain_built_without_an_idempotency_token_delivers_to_its_target_queue() {
    let router = emulator();

    // (case, how many events one publish carries)
    // One, more than one, and one more than a single `SendMessageBatch` holds.
    let rows = [
        ("one published event", 1_usize),
        ("two published events", 2),
        (
            "more events than one batch carries",
            MAX_QUEUE_BATCH_ENTRIES + 1,
        ),
    ];

    for (index, (case, count)) in rows.into_iter().enumerate() {
        let (queue_url, queue_arn) =
            given_queue(&router, case, &format!("tokenless-target-{index}")).await;
        let bus = tokenless_active_bus(&router, case, &format!("tokenless-bus-{index}")).await;
        let subscriber = tokenless_subscriber(
            &router,
            case,
            &format!("tokenless-subscriber-{index}"),
            &bus,
            &queue_arn,
        )
        .await;

        // The subscriber the tokenless create minted is a real resource: its own read reports
        // it, running, on the bus the tokenless create minted.
        let described = eventsv2_ok::<DescribeSubscriber<InMemoryEngine>>(
            &router,
            &DescribeSubscriberInput {
                subscriber_arn: subscriber.clone(),
            },
            case,
        )
        .await;
        assert_eq!(
            described.state.as_deref(),
            Some(RUNNING),
            "case {case:?}: the subscriber must report {RUNNING}, got {:?}",
            described.state
        );
        assert_eq!(
            described.event_bus_arn.as_deref(),
            Some(bus.as_str()),
            "case {case:?}: the subscriber must sit on the bus the create named, got {:?}",
            described.event_bus_arn
        );

        // Nothing has been published yet, so the queue is empty.
        assert_eq!(
            queue_depth(&router, case, &queue_url).await,
            0,
            "case {case:?}: the target queue must start empty"
        );

        let entries: Vec<PutEventsRequestEntry> = (0..count)
            .map(|position| entry(&json!({ "position": position }).to_string()))
            .collect();
        let published = eventsv2_ok::<PutEvents<InMemoryEngine>>(
            &router,
            &PutEventsInput {
                event_bus_arn: bus.clone(),
                entries,
                deduplication_configuration: None,
            },
            case,
        )
        .await;
        assert_eq!(
            published.failed_entry_count, 0,
            "case {case:?}: every entry must be accepted, got {published:?}"
        );

        // The depth a client polls: it reports the messages the delivery really enqueued.
        assert_eq!(
            queue_depth(&router, case, &queue_url).await,
            count as u64,
            "case {case:?}: expected the target queue to hold {count} message(s)"
        );

        // And a receive hands those messages back — each with the members a received message
        // carries, which `received_bodies` asserts — carrying the events that were published.
        let bodies = received_bodies(&router, case, &queue_url, count).await;
        assert_eq!(
            bodies.len(),
            count,
            "case {case:?}: expected {count} received message(s), got {bodies:?}"
        );
        let mut positions: Vec<i64> = bodies
            .iter()
            .map(|body| position_of(case, body))
            .collect::<Vec<_>>();
        positions.sort_unstable();
        assert_eq!(
            positions,
            (0..count as i64).collect::<Vec<_>>(),
            "case {case:?}: every published event must arrive exactly once"
        );

        // The receive took them, so the queue the delivery filled is empty again.
        assert_eq!(
            queue_depth(&router, case, &queue_url).await,
            0,
            "case {case:?}: the queue must hold nothing once every message is taken"
        );
    }
}

/// The `position` the delivered event's detail carries, whichever shape the body wraps it in.
fn position_of(case: &str, body: &Value) -> i64 {
    for candidate in [&body["detail"]["position"], &body["position"]] {
        if let Some(position) = candidate.as_i64() {
            return position;
        }
    }
    panic!("case {case:?}: the delivered body names no position: {body}")
}
