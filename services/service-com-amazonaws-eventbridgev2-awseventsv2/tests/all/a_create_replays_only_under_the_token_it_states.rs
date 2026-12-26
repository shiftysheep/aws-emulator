// SPDX-License-Identifier: CC0-1.0

//! What the idempotency token a create states decides — read where a client reads it: off the
//! `rpcv2Cbor` wire, and in the ARN each answer names.
//!
//! The rule under test: **the token a create states is its REPLAY key: a repeat carrying the same
//! token answers the resource that token minted, the same ARN on 200, while a repeat carrying
//! ANOTHER token has no replay record to match and meets the resource's own collision answer,
//! `ResourceAlreadyExistsException` on its `@httpError(409)`.**
//!
//! Where the rule comes from: `smithy_query(query="operation", operation="CreateEventBus")` —
//! `ClientToken` is `@idempotencyToken` and the operation documents "Retries carrying the same
//! ClientToken are idempotent"; `ResourceAlreadyExistsException` and
//! `IdempotentParameterMismatchException` are both `@httpError` 409, so neither is an answer a
//! create of a free name can earn.
//!
//! The rows span what the rule generalises over: the token the repeat states — the same one, and
//! another one. What a repeat under the same token with OTHER parameters earns is the mismatch
//! the model names (`crate::idempotent_parameter_mismatch_wording`). That a create stating NO
//! token at all is refused for the member, before any of this is reached, is
//! `crate::an_idempotency_token_is_required`'s rule; the whole success body a served create
//! answers is `crate::a_tokenless_create_reports_the_whole_minted_bus`'s.

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::types::{CreateEventBusInput, StorageConfiguration};

use crate::modelled_input_refusal::{assert_refused, Wire};

/// The published floor of `RetentionPeriodInDays`.
/// Source: `smithy_query(query="shape", shape="StorageConfiguration")` — `@range` 1..365.
const RETENTION_FLOOR: i32 = 1;

/// The refusal a create of a name already taken earns, and the status its shape declares.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")`.
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";
const CONFLICT_STATUS: u16 = 409;

/// RULE: a repeat replays only what the token it states recorded.
#[tokio::test]
async fn a_repeat_replays_only_what_the_token_it_states_records() {
    let wire = Wire::new();

    // (case, the token the first create states, the token its repeat states, whether the repeat
    // must replay the first bus)
    let rows: [(&str, &str, &str, bool); 2] = [
        ("repeated under the same token", "repeat-token", "repeat-token", true),
        (
            "repeated under another token",
            "first-token",
            "another-token",
            false,
        ),
    ];

    for (index, (case, token, repeat_token, replays)) in rows.into_iter().enumerate() {
        let name = format!("repeat-{index}");
        let request = |client_token: &str| CreateEventBusInput {
            name: name.clone(),
            client_token: Some(client_token.to_string()),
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
