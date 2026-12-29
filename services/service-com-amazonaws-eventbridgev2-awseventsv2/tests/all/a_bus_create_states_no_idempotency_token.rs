// SPDX-License-Identifier: CC0-1.0

//! What the create of an event bus answers a request that states no idempotency token, read where
//! a client reads it: off the `rpcv2Cbor` wire, and in the store afterwards.
//!
//! The rule under test: **a create of an event bus takes the idempotency token for REPLAY and
//! does not require it on the wire. A request stating none of the member is SERVED and mints its
//! bus, with the whole modelled success body backed by a stored resource, exactly as the identical
//! request stating a token is; what it is not is idempotent on anything, so the name it took is
//! taken.**
//!
//! Where the rule comes from: `ClientToken` (`@idempotencyToken`, `@length` 1..64, `@pattern`
//! `^[\u0021-\u007E]+$`) is marked `@required` on none of this service's creates
//! (`smithy_query(query="operation", operation="CreateEventBus")`), so what the member's ABSENCE
//! earns is not the model's to state — recorded behaviour is, and it serves the create.
//!
//! The rows span what the rule generalises over: a create is served whatever ELSE the request
//! states or leaves out beside the absent member, so the rows vary
//!
//! * the optional members alongside the token — a storage configuration, a description, tags, and
//!   a request naming none of them;
//! * the retention period, at each published bound of `RetentionPeriodInDays`' own `@range`
//!   (1..365: `smithy_query(query="shape", shape="RetentionPeriodInDays")`), so no row sits only
//!   where the recorded case sat;
//! * the name, over the grammar `EventBusName` admits — the shortest it takes and one carrying
//!   every punctuation character it allows.
//!
//! And the complement, asserted over the same rows: each of them stating a token is served too —
//! so what the rows show is the member's absence costing the create nothing. What a STATED token
//! is required FOR — replay — is `crate::an_idempotency_token_is_required`, and the values the
//! member may carry while it IS stated are `crate::idempotency_token_value_boundary`.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled for
//! that CONDITION under a generous deadline by the shared harness.

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::types::{CreateEventBusInput, StorageConfiguration};

use crate::modelled_input_refusal::{
    assert_created_bus, bus_names, create_bus, fresh_client_token, Wire, DEFAULT_RETENTION,
};

/// The published bounds of `RetentionPeriodInDays`' own `@range`.
/// Source: `smithy_query(query="shape", shape="RetentionPeriodInDays")`.
const RETENTION_MIN: i32 = 1;
const RETENTION_MAX: i32 = 365;

/// One row: a create stating NO `ClientToken`, and the effective retention period the bus the
/// same request WITH a token mints.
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
                Some("a bus create stating no idempotency token"),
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

/// RULE: every row is SERVED, each minting the bus it named with the whole modelled success body
/// backed by a stored resource.
#[tokio::test]
async fn a_create_stating_no_token_is_served() {
    let wire = Wire::new();

    let mut minted: Vec<String> = Vec::new();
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
    }

    // Each row named a bus of its own, so each minted one, and every one of them is enumerated.
    let case = "what the tokenless creates left behind";
    let held = bus_names(&wire, case).await;
    for row in rows() {
        let name = row.request.name.clone();
        assert!(
            held.contains(&name),
            "case {case:?}: a create stating no token must mint the bus {name:?}, got {held:?}"
        );
    }
    let mut distinct = minted.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "every create must mint a bus of its own, got {minted:?}"
    );
}

/// RULE, on the name a tokenless create TOOK: the create reached the store, so the name is taken
/// — the same name created again under a token of its own collides rather than being minted
/// twice, and the bus the first create minted reaches `ACTIVE`.
#[tokio::test]
async fn a_tokenless_create_takes_the_name_it_named() {
    let wire = Wire::new();

    let case = "a create stating no token, on a name nothing holds";
    let arn = assert_created_bus(
        &wire,
        case,
        &tokenless(
            "tokenless-then-tokened-bus",
            Some(RETENTION_MIN),
            None,
            None,
        ),
        RETENTION_MIN,
    )
    .await
    .event_bus_arn
    .unwrap_or_else(|| panic!("case {case:?}: the projection asserts an ARN"));

    let case = "the same name, now under a token of its own";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&CreateEventBusInput {
            client_token: Some(fresh_client_token()),
            ..tokenless(
                "tokenless-then-tokened-bus",
                Some(RETENTION_MIN),
                None,
                None,
            )
        })
        .await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected the name the tokenless create took to collide, got {status}: \
         {body:?}"
    );
    // Polled for the CONDITION under the harness's generous deadline, never for a fixed time.
    wire.await_active(case, &arn).await;
}
