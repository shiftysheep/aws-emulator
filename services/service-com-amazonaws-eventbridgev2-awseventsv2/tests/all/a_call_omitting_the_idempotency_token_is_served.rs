// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that is idempotent on a token does when the request states that
//! member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the store
//! afterwards.
//!
//! The rule under test: **a member this service's model does not mark `@required` refuses
//! nothing by its absence, so every call whose input declares the idempotency-token member is
//! SERVED when the request states it not at all; such a call is idempotent on no token, so it
//! mints a fresh resource and nothing replays it, and what the request DOES name — the bus or
//! the EventSource it is made on — is what decides the answer.**
//!
//! Where the rule comes from: the model. `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern` `^[\u0021-\u007E]+$`) is declared on each of the three creates and on the rotation
//! of a webhook credential, and marked `@required` on none of them
//! (`smithy_query(query="operation", operation="CreateEventBus")`); `@idempotencyToken` is a
//! client-side default, not a server-side requirement, so a request that carries no token asks
//! for a call that is deduplicated against nothing rather than for a refusal. The recorded wire
//! of such a create agrees: it is answered `200` with the whole minted bus.
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and of
//!   a subscriber, and the rotation of a webhook credential — so the rule is keyed to the member
//!   rather than to one operation or to creates alone;
//! * each of those calls stating a token, which is served too, so being served is keyed to the
//!   member's constraints and not to whether it was stated;
//! * what a tokenless call left behind: the resource it named, reported by a later enumeration
//!   exactly as the resource of a call that stated a token is;
//! * the ordering, over both resources a tokenless call can name that do not exist — an event
//!   bus and an EventSource — which is what answers such a call, since the absent member refuses
//!   nothing;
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
    rendered, source_names, subscriber_names, unminted_arn, Wire, REGION, WHOLE_PAGE,
};

/// The error a request naming a resource this store never minted earns, and its status — the
/// answer a tokenless request gets, because the absent member refuses nothing ahead of it.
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

/// RULE: every call whose input declares the member is served when the request states none, and
/// each of the same calls is served when it does state one.
#[tokio::test]
async fn every_call_that_takes_the_idempotency_token_is_served_without_it() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus the children are created on", "tokenless-parent-bus")
        .await;

    // Every call whose input declares the member, each sent stating the member not at all. The
    // three creates name a resource this store can mint, so each is served; the rotation names an
    // EventSource this store never minted, so what answers it is that resource and not the member.
    for (case, served) in [
        (
            "a bus create stating no token",
            wire.call::<CreateEventBus<InMemoryEngine>>(&create_bus("tokenless-bus", None))
                .await,
        ),
        (
            "an event-source create stating no token",
            wire.call::<CreateEventSource<InMemoryEngine>>(&create_source(
                "tokenless-source",
                &bus,
                None,
            ))
            .await,
        ),
        (
            "a subscriber create stating no token",
            wire.call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "tokenless-subscriber",
                &bus,
                None,
            ))
            .await,
        ),
    ] {
        let (status, body) = served;
        assert_eq!(
            status,
            200,
            "case {case:?}: a request stating no idempotency token must be served, got {status} \
             with {:?}",
            rendered(&body)
        );
    }

    let absent_source = unminted_source_arn();
    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: absent_source.clone(),
            client_token: None,
            ..Default::default()
        })
        .await;
    assert_refused(
        "a webhook-credential rotation stating no token",
        status,
        &body,
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        Some(&format!("EventSource not found: {absent_source}")),
    );

    // The same calls, each stating a token: every one of them answers exactly as its tokenless
    // twin did, so what the member carries decides replay and never whether the call is served.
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

/// RULE, on the ORDERING: nothing is decided for the absent member, so a request that states no
/// token and names a resource that does not exist is refused for that RESOURCE — the same answer
/// the identical request stating a token earns.
#[tokio::test]
async fn the_resource_the_request_names_decides_a_tokenless_call() {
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
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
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
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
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
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        Some(&format!("EventSource not found: {absent_source}")),
    );

    // The complement, which is what says the RESOURCE and not the member is what the rows above
    // show: the SAME requests, each stating a token, are refused for the same resource.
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
}

/// RULE, on what a tokenless call leaves behind: the resource it named, reported by a later
/// enumeration exactly as the resource of a call that stated a token is.
#[tokio::test]
async fn a_tokenless_call_mints_the_resource_it_names() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus the children are created on", "token-audit-bus")
        .await;

    let case = "what the tokenless creates left behind";
    wire.ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("minted-tokenless-bus", None))
        .await;
    wire.ok::<CreateEventSource<InMemoryEngine>>(
        case,
        &create_source("minted-tokenless-source", &bus, None),
    )
    .await;
    wire.ok::<CreateSubscriber<InMemoryEngine>>(
        case,
        &create_subscriber("minted-tokenless-subscriber", &bus, None),
    )
    .await;

    let buses = bus_names(&wire, case).await;
    assert!(
        buses.iter().any(|name| name == "minted-tokenless-bus"),
        "case {case:?}: the tokenless create must mint its bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &bus).await;
    assert!(
        sources.iter().any(|name| name == "minted-tokenless-source"),
        "case {case:?}: the tokenless create must mint its event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &bus).await;
    assert!(
        subscribers
            .iter()
            .any(|name| name == "minted-tokenless-subscriber"),
        "case {case:?}: the tokenless create must mint its subscriber, got {subscribers:?}"
    );

    // The complement: the same three creates stating a token mint their resource too, so the
    // enumeration above is what being served means for either kind of request.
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
