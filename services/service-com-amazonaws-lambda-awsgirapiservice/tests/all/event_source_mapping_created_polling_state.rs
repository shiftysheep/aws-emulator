// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `State` a mapping is CREATED in, over every operation that
//! answers an `EventSourceMappingConfiguration`.
//!
//! THE RULE: `CreateEventSourceMapping` only ACCEPTS the mapping — it answers 202 — so it
//! reports the transitional `Creating` for as long as it left something to be stood up: the
//! POLLER the request asked for ("when true, the event source
//! mapping is active. When false, Lambda pauses polling and invocation. Default: True",
//! `smithy_query(query="doc", shape="CreateEventSourceMappingRequest", member="Enabled")`), or
//! the mapping's own place in a source read from a position in a stream
//! (`smithy_query(query="doc", shape="CreateEventSourceMappingRequest",
//! member="StartingPosition")`), which is fixed at creation whatever the polling setting.
//! The CLOCK then settles such a mapping
//! into the state its setting asks for — `Enabled` for the mapping that polls, `Disabled` for
//! the one that rests — while a mapping asked for with polling OFF on a source that holds no
//! position, a queue, has nothing being stood up and is created in the terminal `Disabled` it
//! already rests in. Every later read
//! of the record reports the same state. A client that polls a mapping it has just created
//! therefore watches it leave `Creating` for the state it asked for, whichever that is.
//!
//! The rows differ along what the rule generalises over: how `Enabled` is stated (omitted,
//! `true`, `false`) and WHICH event source the mapping polls — a queue, each of the two
//! shard sources, an MSK cluster, an Amazon DocumentDB change stream and an Amazon MQ broker —
//! so that both of the sets the rule turns on are spanned: the sources read from a POSITION
//! (the shard sources, the Kafka cluster, the change stream) and the two whose messages are
//! handed to their consumer instead (the queue and the broker), including sources beyond the
//! queue the wire fixture this suite was written for used.
//!
//! Every row drives real HTTP requests through the router, over the ONE mapping harness this
//! test binary has ([`crate::event_source_mappings`]), and reads each mapping back through
//! `GetEventSourceMapping` and `ListEventSourceMappings`, so a state that was answered but
//! never stored fails here. Nothing waits for a span of wall clock: the one transition any
//! row owes is waited for by looking again until the mapping REPORTS it
//! ([`crate::event_source_mappings::await_mapping_state`]).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_mapping_state, create_function, create_mapping, create_request, created_state,
    get_mapping, given_broker, list_mappings, router_on, DYNAMODB_SOURCE, KINESIS_SOURCE,
    MQ_BROKER_NAME, MSK_SOURCE, QUEUE_SOURCE, STATE_CREATING, STATE_DISABLED, STATE_ENABLED,
};

/// An Amazon DocumentDB change stream, "Amazon DocumentDB – The ARN of the DocumentDB change
/// stream", whose ARNs are in the `rds` namespace: a source read from a POSITION that is not one
/// of the stream sources the model's error-handling options name, so it is the row that tells the
/// two sets apart.
const DOCDB_SOURCE: &str = "arn:aws:rds:us-east-1:000000000000:cluster:order-docdb";

/// The Amazon MQ broker [`MQ_BROKER_NAME`] names ("Amazon MQ – The ARN of the broker"): the
/// other source whose messages are handed to its consumer rather than read from a place in a
/// stream.
const MQ_SOURCE: &str = "arn:aws:mq:us-east-1:000000000000:broker:order-broker:b-1111";

/// One row: the mapping to create, the `State` its create must answer, and the terminal
/// `State` it must report once every transition the create owes is due.
struct Row {
    case: &'static str,
    function: &'static str,
    event_source: &'static str,
    /// What the create states beside the function and the event source.
    extras: Value,
    /// The `State` the create itself must answer.
    created_as: &'static str,
    /// The terminal `State` the mapping must report.
    settles_into: &'static str,
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a queue mapping stating no polling setting at all",
            function: "created-state-queue-default",
            event_source: QUEUE_SOURCE,
            extras: json!({}),
            created_as: STATE_CREATING,
            settles_into: STATE_ENABLED,
        },
        Row {
            case: "a queue mapping asked to be active",
            function: "created-state-queue-active",
            event_source: QUEUE_SOURCE,
            extras: json!({ "Enabled": true, "BatchSize": 4 }),
            created_as: STATE_CREATING,
            settles_into: STATE_ENABLED,
        },
        Row {
            case: "a queue mapping asked for with polling paused",
            function: "created-state-queue-paused",
            event_source: QUEUE_SOURCE,
            extras: json!({ "Enabled": false }),
            created_as: STATE_DISABLED,
            settles_into: STATE_DISABLED,
        },
        Row {
            case: "a kinesis mapping asked for with polling paused",
            function: "created-state-kinesis-paused",
            event_source: KINESIS_SOURCE,
            extras: json!({ "Enabled": false, "StartingPosition": "LATEST" }),
            created_as: STATE_CREATING,
            settles_into: STATE_DISABLED,
        },
        Row {
            case: "a dynamodb stream mapping asked to be active",
            function: "created-state-dynamodb-active",
            event_source: DYNAMODB_SOURCE,
            extras: json!({ "Enabled": true, "StartingPosition": "TRIM_HORIZON" }),
            created_as: STATE_CREATING,
            settles_into: STATE_ENABLED,
        },
        Row {
            case: "an msk mapping asked for with polling paused",
            function: "created-state-msk-paused",
            event_source: MSK_SOURCE,
            extras: json!({ "Enabled": false, "Topics": ["orders"] }),
            created_as: STATE_CREATING,
            settles_into: STATE_DISABLED,
        },
        Row {
            case: "a documentdb mapping asked for with polling paused",
            function: "created-state-docdb-paused",
            event_source: DOCDB_SOURCE,
            extras: json!({
                "Enabled": false,
                "DocumentDBEventSourceConfig": { "DatabaseName": "orders" },
            }),
            created_as: STATE_CREATING,
            settles_into: STATE_DISABLED,
        },
        Row {
            case: "an amazon mq mapping asked for with polling paused",
            function: "created-state-mq-paused",
            event_source: MQ_SOURCE,
            extras: json!({ "Enabled": false, "Queues": ["orders"] }),
            created_as: STATE_DISABLED,
            settles_into: STATE_DISABLED,
        },
        Row {
            case: "an amazon mq mapping asked to be active",
            function: "created-state-mq-active",
            event_source: MQ_SOURCE,
            extras: json!({ "Enabled": true, "Queues": ["orders"] }),
            created_as: STATE_CREATING,
            settles_into: STATE_ENABLED,
        },
    ]
}

/// The `State` the listing of `event_source` reports for the mapping `uuid` names.
async fn listed_state(
    router: &MultiServiceRouter,
    case: &str,
    event_source: &str,
    uuid: &str,
) -> Option<String> {
    let listed = list_mappings(router, &format!("EventSourceArn={event_source}")).await;
    listed
        .mappings()
        .into_iter()
        .find(|mapping| mapping.get("UUID").and_then(Value::as_str) == Some(uuid))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must report this mapping, got {}",
                listed.text()
            )
        })
        .get("State")
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[tokio::test]
async fn a_mapping_is_created_transitional_and_settles_where_its_polling_asks() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // The broker the Amazon MQ rows map, created through the service that OWNS brokers: a
    // mapping onto a broker is accepted only against one that service holds.
    given_broker(&router, MQ_BROKER_NAME).await;

    let mut created_rows = Vec::new();
    for row in rows() {
        let case = row.case;
        create_function(&router, row.function).await;
        let created = create_mapping(
            &router,
            &create_request(row.function, Some(row.event_source), &row.extras),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: the create must answer 202 Accepted, got {} {}",
            created.status,
            created.text()
        );
        assert_eq!(
            created.string("State").as_deref(),
            Some(row.created_as),
            "case {case:?}: the create must answer State {}, got {}",
            row.created_as,
            created.text()
        );
        // The row's expectation is the one statement of this rule these suites share, read off
        // the request rather than off the answer being checked.
        assert_eq!(
            created_state(Some(row.event_source), &row.extras),
            row.created_as,
            "case {case:?}: the row's created state is the one the rule reads off the request"
        );
        let uuid = created.string("UUID").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the create answers a UUID, got {}",
                created.text()
            )
        });

        // A mapping is still being stood up when the create answers, and the clock may
        // have settled it before a read-back arrives, so the STORED state is asserted below
        // once the settle is certainly due — which is what makes the state a reader answers
        // one the record carries rather than a value an answer made up.
        created_rows.push((row, uuid));
    }

    // Every row ends in the state its polling setting asks for: the transition the CLOCK owes
    // brings it there — waited for by looking again until the mapping reports it.
    for (row, uuid) in created_rows {
        let case = row.case;
        await_mapping_state(&router, case, &uuid, row.settles_into).await;
        let settled = get_mapping(&router, &uuid).await;
        assert_eq!(
            (settled.status, settled.string("State").as_deref()),
            (200, Some(row.settles_into)),
            "case {case:?}: the mapping must report {} once every transition it owes is due, \
             got {} {}",
            row.settles_into,
            settled.status,
            settled.text()
        );
        assert_eq!(
            listed_state(&router, case, row.event_source, &uuid)
                .await
                .as_deref(),
            Some(row.settles_into),
            "case {case:?}: the listing must report {} too",
            row.settles_into
        );
    }
}
