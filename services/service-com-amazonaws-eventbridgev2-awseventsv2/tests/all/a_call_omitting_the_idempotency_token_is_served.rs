// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that is idempotent on a token does when the request states that
//! member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the store
//! afterwards.
//!
//! The rule under test: **`ClientToken` is a member the model does not require, so a call whose
//! input declares it is SERVED when the request states it not at all: the call is simply
//! idempotent on no token, the resource it mints is real and readable back, and nothing about
//! the member is refused. What a request about a RESOURCE is refused for is that resource — a
//! tokenless call naming one that does not exist earns the resource's own not-found — so the
//! absence of the member decides nothing.**
//!
//! Where the rule comes from: the recorded wire of a create that states no token, which is
//! served. The model marks only the resource's own members `@required` and documents the token
//! as one a code-generated client fills in ("The SDK generates one automatically when the field
//! is omitted"), so only a caller writing the request itself can leave it out. The member is
//! held to its OWN constraints while it IS stated: a value its `@length` 1..64 and `@pattern`
//! exclude earns AWS's constraint envelope instead
//! (`crate::idempotency_token_value_boundary`).
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and of
//!   a subscriber, and the rotation of a webhook credential — so the rule is keyed to the member
//!   rather than to one operation or to creates alone;
//! * what a served tokenless call left behind: the resource it minted, listed afterwards;
//! * what a tokenless call about a resource that does NOT exist earns: that resource's own
//!   not-found, so nothing is answered about the member;
//! * what the rule does NOT reach: a call whose input declares no such member, which is served
//!   without one as well.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled for
//! that CONDITION under a generous deadline by the shared harness.

use engine::InMemoryEngine;
use smithy_server_runtime::Operation;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::types::{ListEventBusesInput, RotateWebhookCredentialsInput};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, encoded, rendered,
    source_names, subscriber_names, unminted_arn, Wire, REGION, WHOLE_PAGE,
};

/// The status the not-found of a resource this store never minted is served on:
/// `ResourceNotFoundException`'s own `@httpError(404)`.
const NOT_FOUND_STATUS: u16 = 404;

/// The error that refusal names.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// RULE: every CREATE whose input declares the member is served without one, and the resource it
/// minted is listed afterwards.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus the children are created on", "token-omitted")
        .await;

    // (what the row is, the operation's routing key, the tokenless body) — one row per create
    // whose input declares the member.
    let rows: Vec<(&str, &str, Vec<u8>)> = vec![
        (
            "a bus create",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&create_bus("tokenless-bus", None)),
        ),
        (
            "an event-source create",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "tokenless-source",
                &bus,
                None,
            )),
        ),
        (
            "a subscriber create",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "tokenless-subscriber",
                &bus,
                None,
            )),
        ),
    ];

    for (case, operation, tokenless) in rows {
        let (status, body) = wire.send(operation, tokenless).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a request stating no idempotency token must be served, got {status} \
             with {:?}",
            rendered(&body)
        );
    }

    // What each served tokenless create left behind: its own resource, readable back through
    // the listing that reports it.
    let case = "what the tokenless creates left behind";
    let buses = bus_names(&wire, case).await;
    assert!(
        buses.iter().any(|name| name == "tokenless-bus"),
        "case {case:?}: the tokenless create minted a bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &bus).await;
    assert!(
        sources.iter().any(|name| name == "tokenless-source"),
        "case {case:?}: the tokenless create minted an event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &bus).await;
    assert!(
        subscribers.iter().any(|name| name == "tokenless-subscriber"),
        "case {case:?}: the tokenless create minted a subscriber, got {subscribers:?}"
    );
}

/// RULE, on what a tokenless call about an absent RESOURCE earns: that resource's own
/// not-found, so the member's absence is answered with nothing.
#[tokio::test]
async fn a_tokenless_create_is_refused_for_the_bus_it_names() {
    let wire = Wire::new();
    let absent = unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz");

    for (case, operation, body) in [
        (
            "an event-source create on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "orphan-source",
                &absent,
                None,
            )),
        ),
        (
            "a subscriber create on a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "orphan-subscriber",
                &absent,
                None,
            )),
        ),
    ] {
        let (status, body) = wire.send(operation, body).await;
        assert_refused(
            case,
            status,
            &body,
            NOT_FOUND_STATUS,
            RESOURCE_NOT_FOUND_EXCEPTION,
            None,
        );
    }
}

/// RULE, on the one call that is not a create: the ROTATION of a webhook credential takes the
/// same member and is served without it too, so a rotation naming a source that does not exist
/// is refused for the SOURCE.
#[tokio::test]
async fn a_rotation_that_states_no_token_is_refused_for_the_source_it_names() {
    let wire = Wire::new();
    // A webhook event-source ARN of the form the member's own `@pattern` admits, naming no
    // stored source: the member's constraints are judged at the request boundary, so a value
    // outside them would be refused for the ARN before this rule is reached.
    let absent_source = format!(
        "arn:aws:events:{REGION}:000000000000:event-sourcev2/webhook/no-such-source/\
         zzzzzzzzzzzzzzzzzzzzzzzzz"
    );

    let (status, body) = wire
        .call::<eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials<InMemoryEngine>>(
            &RotateWebhookCredentialsInput {
                event_source_arn: absent_source.clone(),
                client_token: None,
                ..Default::default()
            },
        )
        .await;
    assert_refused(
        "a rotation stating the member not at all",
        status,
        &body,
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        Some(&format!("EventSource not found: {absent_source}")),
    );
}

/// What the rule does NOT reach: a call whose input declares no such member is served without
/// one either, so what the rows above show is the member and not one operation.
#[tokio::test]
async fn a_call_that_takes_no_such_member_is_served_without_one() {
    let wire = Wire::new();
    let (status, body) = wire
        .call::<ListEventBuses<InMemoryEngine>>(&ListEventBusesInput {
            max_results: WHOLE_PAGE,
            ..Default::default()
        })
        .await;
    assert_eq!(
        status, 200,
        "case \"a listing, whose input declares no idempotency token\": expected 200, got \
         {status} with {:?}",
        rendered(&body)
    );
}
