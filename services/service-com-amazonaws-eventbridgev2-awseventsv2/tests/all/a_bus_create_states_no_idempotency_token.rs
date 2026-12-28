// SPDX-License-Identifier: CC0-1.0

//! What the create of an event bus answers a request that states no idempotency token, read where
//! a client reads it: off the `rpcv2Cbor` wire, and in the store afterwards.
//!
//! The rule under test: **a create of an event bus whose stated members all satisfy the model is
//! SERVED, whatever optional member it leaves out — the `@idempotencyToken` `ClientToken` among
//! them. It is answered `200` with the bus it minted: an `EventBusArn` of the minted form, the
//! `Name` the request named, `State` `CREATING`, a `CreationTime` and a `StorageConfiguration`
//! carrying the bus's effective retention period beside a `RetentionWindowStartTime`; the bus is
//! in the store, reaches `ACTIVE`, and takes its name. What stating no token costs the caller is
//! REPLAY alone: a create idempotent on no token is the resource of no retry, so a repeat of it
//! is the name collision rather than a replay.**
//!
//! Where the rule comes from: the model. `CreateEventBus`'s input marks `Name` `@required` and
//! nothing else — `ClientToken` is `@idempotencyToken` with `@length` 1..64 and
//! `@pattern` `^[\u0021-\u007E]+$` and is NOT `@required`, so a request leaving it out breaks no
//! rule the model states, and `CreateEventBus`'s modelled refusals (`LimitExceededException` and
//! the service-common `InvalidInputException` on 400, the four 409s, 403, 429 and 500) hold none
//! for a first create of a bus whose every stated member sits inside its declared constraints
//! (`smithy_query(query="operation", operation="CreateEventBus")`). The recorded wire answers such
//! a create with the minted bus. What the absence of the member DOES cost — replay, and nothing
//! else — is `crate::an_idempotency_token_is_required`, which drives the same rule over the other
//! calls that declare it.
//!
//! The rows span what the rule generalises over: a tokenless create is served whatever ELSE the
//! request states or leaves out, so the rows vary
//!
//! * the optional members alongside the token — a storage configuration, a description, tags, and
//!   a request naming none of them;
//! * the retention period, at each published bound of `RetentionPeriodInDays`' own `@range`
//!   (1..365: `smithy_query(query="shape", shape="RetentionPeriodInDays")`), so no row sits only
//!   where the recorded case sat;
//! * the name, over the grammar `EventBusName` admits — the shortest it takes and one carrying
//!   every punctuation character it allows.
//!
//! And what the rule does NOT change, asserted beside it: the refusals a create still earns —
//! a second create of a name already taken, tokenless or tokened — and the replay a create that
//! DOES state a token still gets (`crate::modelled_input_refusal`'s RULE 2 and
//! `crate::idempotency_token_value_boundary` span the stated-value half).
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled for
//! that CONDITION under a generous deadline by the shared harness.

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::types::{CreateEventBusInput, StorageConfiguration};

use crate::modelled_input_refusal::{
    assert_created_bus, assert_refused, bus_names, create_bus, fresh_client_token, Wire,
    DEFAULT_RETENTION,
};

/// The error shape a create of a name already taken answers with, and the status its
/// `@httpError` declares.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")`.
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";
const RESOURCE_ALREADY_EXISTS_STATUS: u16 = 409;

/// The published bounds of `RetentionPeriodInDays`' own `@range`.
/// Source: `smithy_query(query="shape", shape="RetentionPeriodInDays")`.
const RETENTION_MIN: i32 = 1;
const RETENTION_MAX: i32 = 365;

/// One row: a create stating NO `ClientToken`, and the effective retention period the bus it
/// mints therefore holds.
struct Row {
    case: &'static str,
    request: CreateEventBusInput,
    effective_retention: i32,
}

/// A tokenless `CreateEventBusInput`, with the optional members this row states.
fn tokenless(
    name: &str,
    retention: Option<i32>,
    description: Option<&str>,
    tags: Option<&[(&str, &str)]>,
) -> CreateEventBusInput {
    CreateEventBusInput {
        storage_configuration: retention.map(|days| StorageConfiguration {
            retention_period_in_days: Some(days),
        }),
        description: description.map(str::to_string),
        tags: tags.map(|stated| {
            stated
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect()
        }),
        // The member under test, stated not at all.
        ..create_bus(name, None)
    }
}

/// Every row of the table: a tokenless create, varying what else the request states.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "naming only the member the model requires",
            request: tokenless("tokenless-plain-bus", None, None, None),
            effective_retention: DEFAULT_RETENTION,
        },
        Row {
            case: "stating the retention floor",
            request: tokenless("tokenless-floor-bus", Some(RETENTION_MIN), None, None),
            effective_retention: RETENTION_MIN,
        },
        Row {
            case: "stating the retention ceiling",
            request: tokenless("tokenless-ceiling-bus", Some(RETENTION_MAX), None, None),
            effective_retention: RETENTION_MAX,
        },
        Row {
            case: "stating a description beside the storage configuration",
            request: tokenless(
                "tokenless-described-bus",
                Some(30),
                Some("a bus created without an idempotency token"),
                None,
            ),
            effective_retention: 30,
        },
        Row {
            case: "stating tags",
            request: tokenless(
                "tokenless-tagged-bus",
                None,
                None,
                Some(&[("owner", "platform"), ("tier", "test")]),
            ),
            effective_retention: DEFAULT_RETENTION,
        },
        Row {
            case: "the shortest name the grammar admits",
            request: tokenless("A", None, None, None),
            effective_retention: DEFAULT_RETENTION,
        },
        Row {
            case: "every punctuation character the name grammar admits",
            request: tokenless("A.b-c_9", Some(RETENTION_MAX), None, None),
            effective_retention: RETENTION_MAX,
        },
    ]
}

/// RULE: every row is served and mints its bus, with the whole modelled success body backed by a
/// bus the store hands back on a read.
#[tokio::test]
async fn a_create_stating_no_token_mints_its_bus() {
    let wire = Wire::new();

    let mut minted: Vec<String> = Vec::new();
    let mut named: Vec<String> = Vec::new();
    for row in rows() {
        // `assert_created_bus` holds the answer to 200 and the whole projection — the ARN's
        // minted form, the requested Name, State CREATING, a CreationTime, the effective
        // retention period beside a RetentionWindowStartTime, and the Description exactly where
        // the request named one — then reads the bus back through `DescribeEventBus`.
        let created = assert_created_bus(&wire, row.case, &row.request, row.effective_retention)
            .await
            .event_bus_arn
            .unwrap_or_else(|| panic!("case {:?}: the projection asserts an ARN", row.case));
        minted.push(created);
        named.push(row.request.name.clone());
    }

    // Each row named a bus of its own and stated no token, so each minted a bus of its own: a
    // create idempotent on nothing replays nothing, not even another tokenless create.
    let mut distinct = minted.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "every tokenless create of a name of its own must mint its own bus, got {minted:?}"
    );

    // And the store is what the rows left behind: every name they took is listed.
    let case = "what the tokenless creates left behind";
    let held = bus_names(&wire, case).await;
    for name in &named {
        assert!(
            held.contains(name),
            "case {case:?}: the bus {name:?} a served create minted must be listed, got {held:?}"
        );
    }
}

/// RULE, on the asynchronous lifecycle a served create starts: the bus a tokenless create minted
/// is reported `CREATING` and reaches `ACTIVE`, so the create left a real resource rather than a
/// body assembled from the request.
#[tokio::test]
async fn the_bus_a_tokenless_create_minted_reaches_active() {
    let wire = Wire::new();
    let case = "a tokenless create whose bus is polled to ACTIVE";
    let created = assert_created_bus(
        &wire,
        case,
        &tokenless("tokenless-lifecycle-bus", Some(RETENTION_MIN), None, None),
        RETENTION_MIN,
    )
    .await;
    let arn = created
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: the projection asserts an ARN"));
    // Polled for the CONDITION under the harness's generous deadline, never for a fixed time.
    wire.await_active(case, &arn).await;
}

/// RULE, on what stating no token COSTS the caller: replay. A create idempotent on no token is
/// the resource of no retry, so a repeat of it — stating no token, or stating one — is the name
/// collision the model declares and not a replay of the first bus.
#[tokio::test]
async fn a_tokenless_create_is_replayed_by_nothing() {
    let wire = Wire::new();
    let case = "the first tokenless create";
    let first = assert_created_bus(
        &wire,
        case,
        &tokenless("tokenless-collision-bus", None, None, None),
        DEFAULT_RETENTION,
    )
    .await
    .event_bus_arn
    .unwrap_or_else(|| panic!("case {case:?}: the projection asserts an ARN"));

    for (case, repeat) in [
        (
            "a repeat of the same create, stating no token either",
            create_bus("tokenless-collision-bus", None),
        ),
        (
            "a repeat of the same create, now stating a token",
            create_bus("tokenless-collision-bus", Some(&fresh_client_token())),
        ),
    ] {
        let (status, body) = wire.call::<CreateEventBus<InMemoryEngine>>(&repeat).await;
        assert_refused(
            case,
            status,
            &body,
            RESOURCE_ALREADY_EXISTS_STATUS,
            RESOURCE_ALREADY_EXISTS_EXCEPTION,
            Some(eventsv2::state::RESOURCE_ALREADY_EXISTS_MESSAGE),
        );
    }

    // The collisions changed nothing: the one bus of that name is still the one the first create
    // minted.
    let case = "the bus the name still holds";
    let held = bus_names(&wire, case).await;
    assert_eq!(
        held.iter()
            .filter(|name| name.as_str() == "tokenless-collision-bus")
            .count(),
        1,
        "case {case:?}: the name must hold exactly the bus {first:?} the first create minted, got \
         {held:?}"
    );
}
