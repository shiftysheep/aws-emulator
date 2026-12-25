// SPDX-License-Identifier: CC0-1.0

//! What the PRESENCE of the idempotency token changes about a create of an event bus — read
//! where a client reads it: off the `rpcv2Cbor` wire, member by member, and in the store
//! afterwards.
//!
//! The rule under test: **whether a request states `ClientToken` decides nothing about whether
//! a create is SERVED or about what its body carries: a create whose every stated member sits
//! inside the model's own constraints answers 200 with the whole modelled success body computed
//! from the bus it minted — `EventBusArn`, `Name`, `State` `CREATING`, `CreationTime` and the
//! effective `StorageConfiguration` — with the member stated and with the member absent alike.
//! All the member decides is what a later retry REPLAYS: a call stating no token is idempotent
//! on no token, so a repeat of it replays nothing and meets the resource's own collision
//! answer.**
//!
//! Where the rule comes from: `smithy_query(query="operation", operation="CreateEventBus")`
//! marks exactly one input member `@required` — `Name` (`EventBusName`, `@length` 1..256,
//! `@pattern` `^[A-Za-z0-9][\.\-_A-Za-z0-9]*$`) — and leaves `ClientToken`
//! (`@idempotencyToken`, `@length` 1..64, `@pattern` `^[\u0021-\u007E]+$`) optional, documented
//! as a member a code-generated client fills in ("The SDK generates one automatically when the
//! field is omitted"). The response shape declares `EventBusArn` (`@pattern`
//! `…:event-busv2\/<name>\/[a-z0-9]{25}$`), `Name`, `State` (`BusState`, which holds
//! `CREATING`), `StorageConfiguration` (`StorageConfigurationOutput`, which pairs
//! `RetentionPeriodInDays` with `RetentionWindowStartTime`) and `CreationTime`, and the
//! operation documents that "the bus
//! is returned in the CREATING state and transitions to ACTIVE when ready".
//! `ResourceAlreadyExistsException` and `IdempotentParameterMismatchException` are both
//! `@httpError` 409, so neither is an answer a well-formed create of a free name can earn.
//!
//! The rows span what the rule generalises over: each PAIR of requests below differs only in
//! whether it states the token, and the pairs themselves span the retention period the request
//! names (none at all, so the bus takes the service default, the published floor, a value
//! inside the `@range` and the published ceiling), whether the create also names a
//! `Description` and `Tags`, and the name grammar from a name beginning at the first character
//! the pattern admits to one carrying every punctuation character it allows. Every row's two
//! bodies are projected member by member by the crate's shared harness, and each minted bus is
//! read back through `DescribeEventBus`, so a body is backed by a stored resource rather than
//! assembled from the request.
//!
//! What this suite leaves to its neighbours: the whole success body a create answers, member
//! by member, is projected by the crate's shared harness
//! (`crate::modelled_input_refusal::assert_created_bus`), which every row below drives; the
//! values the member may carry while it IS stated
//! and the envelope a value outside them earns (`crate::idempotency_token_value_boundary`), the
//! refusals the model's own constraints declare (`crate::modelled_input_refusal`), and which
//! call of this service the member's absence reaches at all
//! (`crate::a_call_omitting_the_idempotency_token_is_served`).
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled
//! for that CONDITION under a generous deadline by the shared harness.

use std::collections::HashMap;

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::types::{CreateEventBusInput, StorageConfiguration};

use crate::modelled_input_refusal::{
    assert_created_bus, assert_refused, fresh_client_token, Wire, DEFAULT_RETENTION,
};

/// The published `@range` of `RetentionPeriodInDays`.
/// Source: `smithy_query(query="shape", shape="StorageConfiguration")` — 1..365.
const RETENTION_FLOOR: i32 = 1;
const RETENTION_CEILING: i32 = 365;

/// The refusal a create of a name already taken earns, and the status its shape declares.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")`.
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";
const CONFLICT_STATUS: u16 = 409;

/// One pair of requests: the same create sent once stating a token and once stating none.
struct Pair {
    case: &'static str,
    /// The `RetentionPeriodInDays` both requests name, if any.
    retention: Option<i32>,
    /// The `Description` both requests name, if any.
    description: Option<&'static str>,
    /// The `Tags` both requests name, if any.
    tags: Option<&'static [(&'static str, &'static str)]>,
    /// The shape of the name both requests use, as `{}` filled in with the row's side.
    name_template: &'static str,
}

impl Pair {
    /// The request of one side of the pair: `name` with the row's optional members, and the
    /// token exactly as `client_token` states it.
    fn request(&self, name: String, client_token: Option<String>) -> CreateEventBusInput {
        CreateEventBusInput {
            name,
            client_token,
            description: self.description.map(str::to_string),
            storage_configuration: self.retention.map(|days| StorageConfiguration {
                retention_period_in_days: Some(days),
            }),
            tags: self.tags.map(|pairs| {
                pairs
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect::<HashMap<_, _>>()
            }),
            ..Default::default()
        }
    }

    /// The bus's EFFECTIVE retention period: what the row asked for, or the service default
    /// where it asked for nothing.
    fn effective_retention(&self) -> i32 {
        self.retention.unwrap_or(DEFAULT_RETENTION)
    }
}

/// The pairs, spanning the retention period, the optional members and the name grammar.
fn pairs() -> Vec<Pair> {
    vec![
        Pair {
            case: "naming only the member the model requires",
            retention: None,
            description: None,
            tags: None,
            name_template: "plain-{}",
        },
        Pair {
            case: "a retention period at the published floor",
            retention: Some(RETENTION_FLOOR),
            description: None,
            tags: None,
            name_template: "retention-floor-{}",
        },
        Pair {
            case: "a retention period inside the published range",
            retention: Some(90),
            description: Some("ninety days of retention"),
            tags: None,
            name_template: "retention-mid-{}",
        },
        Pair {
            case: "a retention period at the published ceiling",
            retention: Some(RETENTION_CEILING),
            description: None,
            tags: None,
            name_template: "retention-ceiling-{}",
        },
        Pair {
            case: "every other optional member stated as well",
            retention: Some(7),
            description: Some("a bus described and tagged by its create"),
            tags: Some(&[("owner", "orders"), ("tier", "gold")]),
            name_template: "every-member-{}",
        },
        Pair {
            case: "a name beginning at the first character the grammar admits",
            retention: None,
            description: None,
            tags: None,
            // `A` plus the side, which the grammar admits as the remaining characters. The
            // shortest name the grammar admits is driven by
            // `crate::a_tokenless_create_reports_the_whole_minted_bus`.
            name_template: "A{}",
        },
        Pair {
            case: "a name carrying every punctuation character the grammar allows",
            retention: Some(RETENTION_CEILING),
            description: None,
            tags: None,
            name_template: "A.b-c_9.{}",
        },
    ]
}

/// One side of a pair: the whole modelled success body of that create, projected by the
/// crate's shared harness, and the ARN of the bus it minted.
async fn minted(wire: &Wire, pair: &Pair, side: &str, request: &CreateEventBusInput) -> String {
    let case = format!("{} ({side})", pair.case);
    assert_created_bus(wire, &case, request, pair.effective_retention())
        .await
        .event_bus_arn
        .expect("the shared projection asserts a served create reports an EventBusArn")
}

/// RULE: a create whose every stated member the model accepts is served with the whole minted
/// bus whether it states the idempotency token or not, and the two answers agree on every
/// member that is not a per-run value.
#[tokio::test]
async fn a_create_states_the_token_or_not_and_is_served_the_same_either_way() {
    let wire = Wire::new();
    let mut minted_buses: Vec<(String, String)> = Vec::new();

    for pair in pairs() {
        let tokenless_name = pair.name_template.replace("{}", "tokenless");
        let tokened_name = pair.name_template.replace("{}", "tokened");

        let tokenless_request = pair.request(tokenless_name.clone(), None);
        assert!(
            tokenless_request.client_token.is_none(),
            "case {:?}: the tokenless side must state no ClientToken at all, got {:?}",
            pair.case,
            tokenless_request.client_token
        );
        let tokened_request = pair.request(tokened_name.clone(), Some(fresh_client_token()));

        let tokenless_arn = minted(&wire, &pair, "stating no token", &tokenless_request).await;
        let tokened_arn = minted(&wire, &pair, "stating a token", &tokened_request).await;

        assert_ne!(
            tokenless_arn, tokened_arn,
            "case {:?}: the two sides name two buses, so they must mint two, got {tokenless_arn:?} \
             twice",
            pair.case
        );
        minted_buses.push((format!("{} (stating no token)", pair.case), tokenless_arn));
        minted_buses.push((format!("{} (stating a token)", pair.case), tokened_arn));
    }

    // Provisioning is asynchronous and the operation documents the transition, so every bus a
    // create minted — tokenless ones among them — is polled for the CONDITION under a generous
    // deadline, which is what says a create minted a resource with a lifecycle and not only a
    // response.
    for (case, arn) in &minted_buses {
        wire.await_active(case, arn).await;
    }
}

/// RULE, on the one thing the member DOES decide: a repeat replays only what a stated token
/// records. A repeat under the SAME token replays that create's bus (the same ARN, on 200); a
/// call stating no token is idempotent on no token, so a repeat of it replays nothing; and a
/// repeat under ANOTHER token has no replay record to match either. Each repeat that replays
/// nothing meets the resource's own collision answer, 409, rather than a replayed 200.
#[tokio::test]
async fn a_repeat_replays_only_what_a_stated_token_records() {
    let wire = Wire::new();

    // (case, the token the first create states, the token its repeat states, whether the
    // repeat must replay the first bus)
    let rows: [(&str, Option<&str>, Option<&str>, bool); 3] = [
        ("repeated under the same token", Some("repeat-token"), Some("repeat-token"), true),
        ("repeated stating no token", None, None, false),
        (
            "repeated under another token",
            Some("first-token"),
            Some("another-token"),
            false,
        ),
    ];

    for (index, (case, token, repeat_token, replays)) in rows.into_iter().enumerate() {
        let name = format!("repeat-{index}");
        let request = |client_token: Option<&str>| CreateEventBusInput {
            name: name.clone(),
            client_token: client_token.map(str::to_string),
            storage_configuration: Some(StorageConfiguration {
                retention_period_in_days: Some(RETENTION_FLOOR),
            }),
            ..Default::default()
        };

        let first = wire
            .ok::<CreateEventBus<InMemoryEngine>>(case, &request(token))
            .await;
        let arn = first.event_bus_arn.clone().unwrap_or_else(|| {
            panic!("case {case:?}: the first create must mint a bus, got {first:?}")
        });

        if replays {
            let repeated = wire
                .ok::<CreateEventBus<InMemoryEngine>>(case, &request(repeat_token))
                .await;
            assert_eq!(
                repeated.event_bus_arn.as_deref(),
                Some(arn.as_str()),
                "case {case:?}: a repeat under the same token must replay the bus that token \
                 minted, got {:?}",
                repeated.event_bus_arn
            );
        } else {
            let (status, body) = wire
                .call::<CreateEventBus<InMemoryEngine>>(&request(repeat_token))
                .await;
            assert_refused(
                case,
                status,
                &body,
                CONFLICT_STATUS,
                RESOURCE_ALREADY_EXISTS_EXCEPTION,
                None,
            );
        }
    }
}
