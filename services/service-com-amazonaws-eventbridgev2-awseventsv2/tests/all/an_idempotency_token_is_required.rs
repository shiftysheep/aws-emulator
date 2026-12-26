// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that is idempotent on a token does when the request states that
//! member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the store
//! afterwards.
//!
//! The rule under test: **every call of this service whose input declares the idempotency-token
//! member requires the request to STATE it: a request stating the member not at all is refused
//! with the modelled `InvalidInputException` on its own `@httpError(400)` and the whole `Message`
//! "ClientToken is required", and the refusal is decided from the REQUEST alone — so it is
//! answered before any resource the request names is resolved, and the call leaves nothing
//! behind. A request that does state the member reaches the resource it names.**
//!
//! Where the rule comes from: the recorded wire of such a call. The model declares `ClientToken`
//! (`@idempotencyToken`, `@length` 1..64, `@pattern ^[\u0021-\u007E]+$`) on each of the three
//! creates and on the rotation of a webhook credential, and marks none of them `@required`
//! (`smithy_query(query="operation", operation="CreateEventBus")`), so the MODEL refuses nothing
//! for the absence and the requirement is the SERVICE's own: the recording answers a create
//! stating no token with `InvalidInputException` (the error that operation models for "A request
//! parameter is missing or not valid.", `@httpError` 400) and that one sentence, whose only
//! variable part is the input member the request left out. The same recording fixes the
//! ORDERING: a request that states no token AND names an event bus that does not exist is
//! refused for the TOKEN, not with the `ResourceNotFoundException` (`@httpError` 404) the same
//! operations model.
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and of
//!   a subscriber, and the rotation of a webhook credential — so the rule is keyed to the member
//!   rather than to one operation or to creates alone;
//! * each of those calls stating a token, which is served, so the refusal is keyed to the
//!   member's absence and not to the operation;
//! * the ordering, over both resources a tokenless call can name that do not exist: an event bus
//!   and an EventSource;
//! * what a refused call left behind: nothing — the resource it named joins no enumeration;
//! * what the rule does NOT reach: a call whose input declares no such member, which is served
//!   without one.
//!
//! What this suite leaves to its neighbours: the values the member may carry while it IS stated
//! and the envelope a value outside them earns (`crate::idempotency_token_value_boundary`), what
//! a stated token then REPLAYS (`crate::a_create_replays_only_under_the_token_it_states`),
//! and the refusals the model's own constraints declare (`crate::modelled_input_refusal`).
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled for
//! that CONDITION under a generous deadline by the shared harness.

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{ListEventBusesInput, RotateWebhookCredentialsInput};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, fresh_client_token,
    rendered, source_names, subscriber_names, unminted_arn, Wire, INVALID_INPUT_EXCEPTION, REGION,
    WHOLE_PAGE,
};

/// The status the refusal is served on: `InvalidInputException`'s own `@httpError(400)`.
const INVALID_INPUT_STATUS: u16 = 400;

/// The whole `Message` that refusal carries: fixed text whose one variable part is the input
/// member the request left out, as the model spells it (`CreateEventBusRequest$ClientToken`).
const CLIENT_TOKEN_REQUIRED: &str = "ClientToken is required";

/// The error a request naming a resource this store never minted earns, and its status — the
/// answer the ordering rule says a tokenless request does NOT get.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// A webhook EventSource ARN of the form the member's own `@pattern` admits, naming no stored
/// source: the member's constraints are judged at the request boundary, so a value outside them
/// would be refused for the ARN before any rule of this suite is reached.
fn unminted_source_arn() -> String {
    format!(
        "arn:aws:events:{REGION}:000000000000:event-sourcev2/webhook/no-such-source/\
         zzzzzzzzzzzzzzzzzzzzzzzzz"
    )
}

/// RULE: every call whose input declares the member is refused when the request states none, and
/// each of the same calls gets past the member when it does state one.
#[tokio::test]
async fn every_call_that_takes_the_idempotency_token_requires_it() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus the children are created on", "token-required-bus")
        .await;
    let absent_source = unminted_source_arn();

    // Every call whose input declares the member, each sent stating the member not at all.
    for (case, refused) in [
        (
            "a bus create",
            wire.call::<CreateEventBus<InMemoryEngine>>(&create_bus("tokenless-bus", None))
                .await,
        ),
        (
            "an event-source create",
            wire.call::<CreateEventSource<InMemoryEngine>>(&create_source(
                "tokenless-source",
                &bus,
                None,
            ))
            .await,
        ),
        (
            "a subscriber create",
            wire.call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "tokenless-subscriber",
                &bus,
                None,
            ))
            .await,
        ),
        (
            "a webhook-credential rotation",
            wire.call::<RotateWebhookCredentials<InMemoryEngine>>(
                &RotateWebhookCredentialsInput {
                    event_source_arn: absent_source.clone(),
                    client_token: None,
                    ..Default::default()
                },
            )
            .await,
        ),
    ] {
        let (status, body) = refused;
        assert_refused(
            case,
            status,
            &body,
            INVALID_INPUT_STATUS,
            INVALID_INPUT_EXCEPTION,
            Some(CLIENT_TOKEN_REQUIRED),
        );
    }

    // The same three creates, each stating a token: every one of them is served on the bus it
    // names, so the refusal above is keyed to the member and not to the operation.
    for (case, served) in [
        (
            "a bus create stating a token",
            wire.call::<CreateEventBus<InMemoryEngine>>(&create_bus(
                "tokened-bus",
                Some(&fresh_client_token()),
            ))
            .await,
        ),
        (
            "an event-source create stating a token",
            wire.call::<CreateEventSource<InMemoryEngine>>(&create_source(
                "tokened-source",
                &bus,
                Some(&fresh_client_token()),
            ))
            .await,
        ),
        (
            "a subscriber create stating a token",
            wire.call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "tokened-subscriber",
                &bus,
                Some(&fresh_client_token()),
            ))
            .await,
        ),
    ] {
        let (status, body) = served;
        assert_eq!(
            status,
            200,
            "case {case:?}: a request stating the idempotency token must be served, got {status} \
             with {:?}",
            rendered(&body)
        );
    }

    // And the rotation stating a token gets past the member too: what answers it is the
    // EventSource it names, which this store never minted.
    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: absent_source.clone(),
            client_token: Some(fresh_client_token()),
            ..Default::default()
        })
        .await;
    assert_refused(
        "a webhook-credential rotation stating a token",
        status,
        &body,
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        Some(&format!("EventSource not found: {absent_source}")),
    );
}

/// RULE, on the ORDERING: a request that states no token and names a resource that does not
/// exist is refused for the TOKEN, so the not-found answer the same operations model is never
/// reached.
#[tokio::test]
async fn the_member_is_decided_before_the_resource_the_request_names() {
    let wire = Wire::new();
    let absent_bus = unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz");
    let absent_source = unminted_source_arn();

    let (status, body) = wire
        .call::<CreateEventSource<InMemoryEngine>>(&create_source(
            "orphan-source",
            &absent_bus,
            None,
        ))
        .await;
    assert_refused(
        "an event-source create stating no token on a bus that does not exist",
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );

    let (status, body) = wire
        .call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
            "orphan-subscriber",
            &absent_bus,
            None,
        ))
        .await;
    assert_refused(
        "a subscriber create stating no token on a bus that does not exist",
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );

    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: absent_source.clone(),
            client_token: None,
            ..Default::default()
        })
        .await;
    assert_refused(
        "a rotation stating no token on an EventSource that does not exist",
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );

    // The complement, which is what says the ordering and not the resource is what the rows
    // above show: the SAME requests, each stating a token, reach the resource they name and are
    // refused for IT.
    let (status, body) = wire
        .call::<CreateEventSource<InMemoryEngine>>(&create_source(
            "orphan-source-tokened",
            &absent_bus,
            Some(&fresh_client_token()),
        ))
        .await;
    assert_refused(
        "an event-source create stating a token on a bus that does not exist",
        status,
        &body,
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );

    let (status, body) = wire
        .call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
            "orphan-subscriber-tokened",
            &absent_bus,
            Some(&fresh_client_token()),
        ))
        .await;
    assert_refused(
        "a subscriber create stating a token on a bus that does not exist",
        status,
        &body,
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );

    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: absent_source.clone(),
            client_token: Some(fresh_client_token()),
            ..Default::default()
        })
        .await;
    assert_refused(
        "a rotation stating a token on an EventSource that does not exist",
        status,
        &body,
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        Some(&format!("EventSource not found: {absent_source}")),
    );
}

/// RULE, on what a refused call leaves behind: nothing. Each tokenless create names a resource
/// no later enumeration reports, while the same create stating a token mints one that is
/// reported.
#[tokio::test]
async fn a_refused_call_mints_nothing() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus the children are created on", "token-audit-bus")
        .await;

    for (case, refused) in [
        (
            "a bus create stating no token",
            wire.call::<CreateEventBus<InMemoryEngine>>(&create_bus("unminted-bus", None))
                .await,
        ),
        (
            "an event-source create stating no token",
            wire.call::<CreateEventSource<InMemoryEngine>>(&create_source(
                "unminted-source",
                &bus,
                None,
            ))
            .await,
        ),
        (
            "a subscriber create stating no token",
            wire.call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "unminted-subscriber",
                &bus,
                None,
            ))
            .await,
        ),
    ] {
        let (status, body) = refused;
        assert_refused(
            case,
            status,
            &body,
            INVALID_INPUT_STATUS,
            INVALID_INPUT_EXCEPTION,
            Some(CLIENT_TOKEN_REQUIRED),
        );
    }

    let case = "what the refused creates left behind";
    let buses = bus_names(&wire, case).await;
    assert!(
        !buses.iter().any(|name| name == "unminted-bus"),
        "case {case:?}: the refused create must mint no bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &bus).await;
    assert!(
        !sources.iter().any(|name| name == "unminted-source"),
        "case {case:?}: the refused create must mint no event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &bus).await;
    assert!(
        !subscribers.iter().any(|name| name == "unminted-subscriber"),
        "case {case:?}: the refused create must mint no subscriber, got {subscribers:?}"
    );

    // The complement: the same three creates, each stating a token, mint the resource they name.
    let case = "what the creates stating a token left behind";
    wire.ok::<CreateEventBus<InMemoryEngine>>(
        case,
        &create_bus("minted-bus", Some(&fresh_client_token())),
    )
    .await;
    wire.ok::<CreateEventSource<InMemoryEngine>>(
        case,
        &create_source("minted-source", &bus, Some(&fresh_client_token())),
    )
    .await;
    wire.ok::<CreateSubscriber<InMemoryEngine>>(
        case,
        &create_subscriber("minted-subscriber", &bus, Some(&fresh_client_token())),
    )
    .await;

    let buses = bus_names(&wire, case).await;
    assert!(
        buses.iter().any(|name| name == "minted-bus"),
        "case {case:?}: the create stating a token must mint its bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &bus).await;
    assert!(
        sources.iter().any(|name| name == "minted-source"),
        "case {case:?}: the create stating a token must mint its event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &bus).await;
    assert!(
        subscribers.iter().any(|name| name == "minted-subscriber"),
        "case {case:?}: the create stating a token must mint its subscriber, got {subscribers:?}"
    );
}

/// What the rule does NOT reach: a call whose input declares no such member is served without
/// one, so what the rows above show is the MEMBER and not every call of this service.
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
