// SPDX-License-Identifier: CC0-1.0

//! What a READ of an event source mapping on an Amazon MQ broker reports of the source as it
//! stands AT THAT INSTANT.
//!
//! RULE: `LastProcessingResult` is "the result of the event source mapping's last processing
//! attempt", so the reading a mapping reports is owed by its SOURCE as it stands rather than by
//! whichever pass of its poller happens to come next — a client that makes the source
//! unconsumable and reads the mapping straight afterwards is answered that it could not be
//! reached, without waiting for anything, and a pass that found the source reachable and
//! holding nothing attempted no batch at all, so it reports that no record was processed and
//! never invents a failure.
//!
//! This is the half of that rule a READ owes. The other half — that a pass which processed no
//! record leaves the reading of an attempt that DID happen exactly as it was — is asserted over
//! the record itself (`state::EventSourceMappingRecord::record_processing_pass`) and end to end
//! by the suites that deliver a batch (`crate::mq_event_source_delivery`,
//! `crate::mq_management_declared_queue_delivery`).
//!
//! Two crates have to agree for it to hold, so this suite stands both of them up: Amazon MQ owns
//! the broker, its management API and its queues, and AWS Lambda owns the mapping and the poller
//! that reads them. The queue is declared and removed the way a client does it — over the
//! address the broker's control plane published for its console — and the mapping is read back
//! through both operations that report one (`GetEventSourceMapping` and
//! `ListEventSourceMappings`).
//!
//! Nothing here is decided by how fast the host runs: the spans the chain takes (the broker
//! coming up, the function going `Active`, the mapping settling, the first pass of its poller)
//! are waited for as the CONDITIONS they end in, on a budget far longer than the spans
//! themselves, and the reading the rule is about is read ONCE — the point of the rule is that it
//! needs no waiting at all.

use serde_json::json;

use crate::event_source_mappings::{
    create_request, create_running_function, get_mapping, given_enabled_mapping, list_mappings,
    router_with_queues, Answer, LOOK_AGAIN, NO_RECORDS_PROCESSED, STATE_ENABLED,
};
use crate::mq_management_declared_queue_delivery::{
    management, running_broker, ENCODED_VIRTUAL_HOST,
};
use service_com_amazonaws_lambda_awsgirapiservice::state::LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED;
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

/// The function the mappings of this suite invoke. Nothing is ever published to their queues,
/// so it is never invoked: what the suite asserts is what a mapping REPORTS, not what it
/// delivers.
const FUNCTION: &str = "rmq-reading-consumer";

/// The handler that function carries: it is never run, so it only has to be a module the
/// runtime accepts.
const IDLE_HANDLER: &str = "def lambda_handler(event, context):\n    return {}\n";

/// The `Timeout` the function is created with, in seconds. Generous, and asserted on by
/// nothing.
const FUNCTION_TIMEOUT: i64 = 60;

/// How long this suite waits for the work no caller controls — the broker coming up, the
/// function going `Active`, the mapping settling and the first pass of its poller. Generous: it
/// fails only when that work did not happen at all.
const BUDGET: std::time::Duration = std::time::Duration::from_secs(120);

/// One row: how the mapping's queue stands when the reading the rule is about is taken.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The queue the mapping names, declared on the broker for this row alone.
    queue: &'static str,
    /// Whether the queue is DECLARED on the broker before the mapping is made, and then
    /// removed again — the client action that makes a reachable source unconsumable.
    declared_then_removed: bool,
}

/// The rows, which differ along the one thing the rule generalises over: how the source the
/// mapping names came to be unconsumable at the instant it is read.
const ROWS: &[Row] = &[
    // A queue the broker held and that the client removed again: the mapping had reached that
    // source and reported a pass over it, so the reading the removal owes replaces one that was
    // already there.
    Row {
        case: "a queue the client removed from the broker",
        queue: "rmq-reading-removed",
        declared_then_removed: true,
    },
    // A queue nothing ever declared: the mapping has never reached its source, so the reading
    // the read owes is the first one it reports at all.
    Row {
        case: "a queue the broker never held",
        queue: "rmq-reading-absent",
        declared_then_removed: false,
    },
];

/// The `LastProcessingResult` `GetEventSourceMapping` reports for `uuid` right now, read ONCE.
async fn reported_now(router: &MultiServiceRouter, case: &str, uuid: &str) -> Option<String> {
    let reading = get_mapping(router, uuid).await;
    assert_eq!(
        reading.status,
        200,
        "case {case:?}: expected GetEventSourceMapping to answer 200, got {} {}",
        reading.status,
        reading.text()
    );
    assert_eq!(
        reading.string("State").as_deref(),
        Some(STATE_ENABLED),
        "case {case:?}: nothing disables a mapping whose source it cannot reach, got {}",
        reading.text()
    );
    reading.string("LastProcessingResult")
}

/// The same reading as `ListEventSourceMappings` reports it for `uuid`, read ONCE.
async fn listed_now(router: &MultiServiceRouter, case: &str, uuid: &str) -> Option<String> {
    let listed: Answer = list_mappings(router, "").await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?}: expected ListEventSourceMappings to answer 200, got {} {}",
        listed.status,
        listed.text()
    );
    listed
        .mappings()
        .into_iter()
        .find(|mapping| mapping["UUID"].as_str() == Some(uuid))
        .and_then(|mapping| {
            mapping["LastProcessingResult"]
                .as_str()
                .map(ToString::to_string)
        })
}

/// Look at the mapping until it reports `wanted`, which is the span its poller's own first pass
/// takes; answers what was last read either way.
async fn reading_until(
    router: &MultiServiceRouter,
    case: &str,
    uuid: &str,
    wanted: &str,
) -> Option<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let reported = reported_now(router, case, uuid).await;
        if reported.as_deref() == Some(wanted) || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the reading a mapping reports of its Amazon MQ source is owed by that source as it
/// stands, so the read that FOLLOWS the queue going away is answered that the source could not
/// be reached — with no waiting at all — while a queue that is there and empty is reported as a
/// pass that processed no record and never as a failure.
#[tokio::test]
async fn a_read_after_the_queue_goes_reports_that_the_source_could_not_be_reached() {
    let router = router_with_queues();
    let (broker_arn, console, port) = running_broker(&router, "the broker these rows read").await;
    assert!(
        !console.is_empty(),
        "the broker must publish the console address its queues are declared over"
    );
    create_running_function(
        &router,
        "the function these mappings name",
        FUNCTION,
        IDLE_HANDLER,
        FUNCTION_TIMEOUT,
        &json!({}),
    )
    .await;

    for row in ROWS {
        let case = row.case;
        if row.declared_then_removed {
            let declared = management(
                case,
                port,
                "PUT",
                &format!("/api/queues/{ENCODED_VIRTUAL_HOST}/{}", row.queue),
                Some(&json!({ "durable": true })),
            )
            .await;
            assert_eq!(
                declared.status, 201,
                "case {case:?}: declaring the queue must create it, got {} {:?}",
                declared.status, declared.body
            );
        }

        // The mapping, polling as its `Enabled` setting asks once the clock has settled it.
        let uuid = given_enabled_mapping(
            &router,
            case,
            &create_request(
                FUNCTION,
                Some(&broker_arn),
                &json!({ "Queues": [row.queue], "BatchSize": 1 }),
            ),
        )
        .await;

        if row.declared_then_removed {
            // The queue IS there: the mapping's first pass finds it and holds nothing, which is
            // a pass that attempted no batch — reported as no record processed, and never as a
            // failure to reach a source it did reach.
            let settled = reading_until(&router, case, &uuid, NO_RECORDS_PROCESSED).await;
            assert_eq!(
                settled.as_deref(),
                Some(NO_RECORDS_PROCESSED),
                "case {case:?}: a pass over a queue the broker holds and that holds nothing must \
                 report that no record was processed, got {settled:?}"
            );
            // And the client takes that queue away again.
            let removed = management(
                case,
                port,
                "DELETE",
                &format!("/api/queues/{ENCODED_VIRTUAL_HOST}/{}", row.queue),
                None,
            )
            .await;
            assert_eq!(
                removed.status, 204,
                "case {case:?}: deleting the declared queue must remove it, got {} {:?}",
                removed.status, removed.body
            );
        } else {
            // The queue was never there, so the mapping reports the reading of a pass that
            // could not reach it as soon as it is polling at all.
            let enabled = reading_until(
                &router,
                case,
                &uuid,
                LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED,
            )
            .await;
            assert_eq!(
                enabled.as_deref(),
                Some(LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED),
                "case {case:?}: a mapping whose broker holds no such queue must report that it \
                 could not reach its source, got {enabled:?}"
            );
        }

        // THE READING THE RULE IS ABOUT, taken ONCE: the source is unconsumable now, so this is
        // what the mapping reports now, through both operations that report one.
        let reported = reported_now(&router, case, &uuid).await;
        assert_eq!(
            reported.as_deref(),
            Some(LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED),
            "case {case:?}: the read that follows the source going away must report that it \
             could not be reached, got {reported:?}"
        );
        let listed = listed_now(&router, case, &uuid).await;
        assert_eq!(
            listed.as_deref(),
            Some(LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED),
            "case {case:?}: the listing reports the same reading as the read of one mapping, got \
             {listed:?}"
        );
    }
}
