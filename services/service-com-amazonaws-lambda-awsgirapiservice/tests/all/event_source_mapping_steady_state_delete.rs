// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DeleteEventSourceMapping` on a mapping in a STEADY state — the
//! states a mapping rests in once the clock has closed whatever window it was in.
//!
//! RULE: a mapping is refused as unavailable only while its `State` is one of the
//! TRANSITIONAL values the model enumerates for a change a caller already accepted on it;
//! a mapping resting in a steady state (`Enabled` or `Disabled`) is deleted — the call
//! answers 202 with the mapping's own configuration carrying `Deleting`, and the removal the
//! clock then owes makes `GetEventSourceMapping` answer the modelled
//! `ResourceNotFoundException` and `ListEventSourceMappings` report the mapping no more.
//! (`EventSourceMappingConfiguration$State`: "It can be one of the following: Creating,
//! Enabling, Enabled, Disabling, Disabled, Updating, or Deleting";
//! `ResourceInUseException`: "The operation conflicts with the resource's availability. For
//! example, you tried to update an event source mapping in the CREATING state, or you tried
//! to delete an event source mapping currently UPDATING"; `DeleteEventSourceMapping`: "When
//! you delete an event source mapping, it enters a Deleting state and might not be
//! completely deleted for several seconds".)
//!
//! The siblings carry the neighbouring halves, and this suite repeats none of their claims:
//! `event_source_mapping_deletion` tables the record a delete leaves and the clock-owed
//! removal across the event sources, `event_source_mapping_delete_in_use` pins the window the
//! delete IS refused in and that the window a create opens is not one of them, and
//! `deleted_queue_mapping_absence_window` pins the absence a removed QUEUE mapping leaves.
//! What is asserted HERE is the REFUSAL that must not come back and the reporting that must
//! stop: that a mapping resting in a steady state is not answered the in-use refusal, that the
//! removal is refused with the whole fixed sentence of the not-found class, and that all three
//! narrowings of `ListEventSourceMappings` — by function, by event source, by both — report the
//! mapping no more. A mapping asked for with polling off settles into `Disabled` and never
//! leaves it by itself, so a refusal keyed on anything but a transitional state leaves it
//! undeletable for good — which is what every row here would catch.
//!
//! The rows differ along what the rule generalises over: the event source the mapping polls
//! (a queue, each of the two shard sources, an Amazon MSK cluster), the steady state it
//! rests in (polling, and polling paused), whether its create opened a window at all, and
//! which optional settings the create stated. The outcome is the same for all of them,
//! because the rule is about the state the mapping rests in and not about its source.
//!
//! Every wait is for a CONDITION with a generous deadline — the settle and the removal are
//! owed by the CLOCK — so nothing here sleeps on the emulator's behalf or measures how fast
//! the host ran.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_mapping_state, call, create_function, create_mapping, create_request, get_mapping,
    list_mappings, refusal_message, router_on, settled_state, Answer, CLOCK_BUDGET, DYNAMODB_SOURCE,
    KINESIS_SOURCE, LOOK_AGAIN, MAPPINGS_URI, MSK_SOURCE, QUEUE_SOURCE,
};

/// The `State` a delete moves a mapping into, from
/// `EventSourceMappingConfiguration$State`.
const STATE_DELETING: &str = "Deleting";

/// The modelled error a call naming a mapping this account no longer holds is refused with,
/// at HTTP 404, and the whole fixed sentence of that class
/// (`state::RESOURCE_NOT_FOUND_MESSAGE`), which interpolates nothing of the request.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
/// See [`RESOURCE_NOT_FOUND`].
const NOT_FOUND_MESSAGE: &str = "The resource you requested does not exist.";

/// The modelled error a mapping that is NOT available is refused with — the one a mapping
/// resting in a steady state must never answer, named here so a row that fails says which
/// refusal came back.
const RESOURCE_IN_USE: &str = "ResourceInUseException";

/// `DeleteEventSourceMapping` on the mapping `uuid` names.
async fn delete_mapping(router: &MultiServiceRouter, uuid: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &Value::Null,
    )
    .await
}

/// One row: a mapping on one event source, created as `create_extras` states.
struct SteadyCase {
    name: &'static str,
    function: &'static str,
    event_source: &'static str,
    /// What the create states, so the source's own required members are carried and the
    /// steady state the mapping settles into is the row's own
    /// (`event_source_mappings::settled_state`).
    create_extras: Value,
}

/// The rows: each event source in each of the two steady states.
fn steady_cases() -> Vec<SteadyCase> {
    vec![
        SteadyCase {
            name: "a dynamodb stream mapping resting with polling paused",
            function: "esm-steady-ddb-paused",
            event_source: DYNAMODB_SOURCE,
            create_extras: json!({
                "StartingPosition": "TRIM_HORIZON",
                "BatchSize": 10,
                "Enabled": false,
            }),
        },
        SteadyCase {
            name: "a dynamodb stream mapping that is polling",
            function: "esm-steady-ddb-polling",
            event_source: DYNAMODB_SOURCE,
            create_extras: json!({ "StartingPosition": "LATEST" }),
        },
        SteadyCase {
            name: "a kinesis stream mapping resting with polling paused",
            function: "esm-steady-kinesis-paused",
            event_source: KINESIS_SOURCE,
            create_extras: json!({ "StartingPosition": "TRIM_HORIZON", "Enabled": false }),
        },
        SteadyCase {
            name: "a kinesis stream mapping that is polling",
            function: "esm-steady-kinesis-polling",
            event_source: KINESIS_SOURCE,
            create_extras: json!({ "StartingPosition": "LATEST", "ParallelizationFactor": 2 }),
        },
        SteadyCase {
            name: "a queue mapping resting with polling paused",
            function: "esm-steady-queue-paused",
            event_source: QUEUE_SOURCE,
            create_extras: json!({ "BatchSize": 5, "Enabled": false }),
        },
        SteadyCase {
            name: "a queue mapping that is polling",
            function: "esm-steady-queue-polling",
            event_source: QUEUE_SOURCE,
            create_extras: json!({ "BatchSize": 10 }),
        },
        SteadyCase {
            name: "an msk cluster mapping that is polling",
            function: "esm-steady-msk-polling",
            event_source: MSK_SOURCE,
            create_extras: json!({
                "Topics": ["order-events"],
                "AmazonManagedKafkaEventSourceConfig": { "ConsumerGroupId": "order-consumers" },
            }),
        },
    ]
}

/// RULE: a mapping resting in a steady state is deleted — 202 carrying its configuration in
/// `Deleting` — and the removal the clock owes makes the read the modelled not-found and the
/// listing stop reporting it.
#[tokio::test]
async fn a_steady_state_mapping_is_deleted_and_stops_being_held() {
    for case in steady_cases() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        create_function(&router, case.function).await;

        let created = create_mapping(
            &router,
            &create_request(case.function, Some(case.event_source), &case.create_extras),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {:?}: the mapping under test must be created, got {} {}",
            case.name,
            created.status,
            created.text()
        );
        let uuid = created
            .string("UUID")
            .unwrap_or_else(|| panic!("case {:?}: no UUID in {}", case.name, created.text()));

        // The steady state the row rests in, reached by looking again rather than by sleeping
        // for the span the clock owes.
        let steady = settled_state(&case.create_extras);
        await_mapping_state(&router, case.name, &uuid, steady).await;
        let resting = get_mapping(&router, &uuid).await;
        assert_eq!(
            (resting.status, resting.string("State")),
            (200, Some(steady.to_string())),
            "case {:?}: the mapping must rest in {steady} before the delete, got {} {}",
            case.name,
            resting.status,
            resting.text()
        );

        // The delete of a mapping in that state is ACCEPTED, and what it answers is the
        // mapping's own configuration carrying the state the teardown is in — never the
        // refusal a mapping that is not available gets.
        let deleted = delete_mapping(&router, &uuid).await;
        assert!(
            !deleted.error_code().contains(RESOURCE_IN_USE),
            "case {:?}: a mapping resting in {steady} is available, so the delete must not be \
             refused {RESOURCE_IN_USE}, got {} {} {:?}",
            case.name,
            deleted.status,
            deleted.text(),
            refusal_message(&deleted)
        );
        assert_eq!(
            (
                deleted.status,
                deleted.string("State"),
                deleted.string("UUID"),
                deleted.string("EventSourceArn"),
            ),
            (
                202,
                Some(STATE_DELETING.to_string()),
                Some(uuid.clone()),
                Some(case.event_source.to_string()),
            ),
            "case {:?}: the delete must answer 202 with this mapping in {STATE_DELETING}, got \
             {} {}",
            case.name,
            deleted.status,
            deleted.text()
        );

        // And the removal the accepted delete owed falls due: the UUID stops addressing a
        // mapping this account holds, with the whole sentence of the not-found class.
        let deadline = Instant::now() + CLOCK_BUDGET;
        loop {
            let read = get_mapping(&router, &uuid).await;
            if read.status == 404 {
                assert!(
                    read.error_code().contains(RESOURCE_NOT_FOUND),
                    "case {:?}: the removed mapping must read as {RESOURCE_NOT_FOUND}, got {}",
                    case.name,
                    read.text()
                );
                assert_eq!(
                    refusal_message(&read).as_deref(),
                    Some(NOT_FOUND_MESSAGE),
                    "case {:?}: that refusal carries the whole fixed sentence of its class, got \
                     {}",
                    case.name,
                    read.text()
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: the removal the delete owed must fall due, and the mapping still \
                 reads {} {}",
                case.name,
                read.status,
                read.text()
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }

        // The mapping is reported no more, neither over its function nor over its event
        // source — the two narrowings a client tearing a trigger down checks.
        for query in [
            format!("FunctionName={}", case.function),
            format!("EventSourceArn={}", case.event_source),
            format!(
                "FunctionName={}&EventSourceArn={}",
                case.function, case.event_source
            ),
        ] {
            let listed = list_mappings(&router, &query).await;
            assert_eq!(
                (listed.status, listed.listed_uuids()),
                (200, Vec::new()),
                "case {:?}: ListEventSourceMappings?{query} must report the removed mapping no \
                 more, got {} {}",
                case.name,
                listed.status,
                listed.text()
            );
        }
    }
}
