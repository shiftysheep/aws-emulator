// SPDX-License-Identifier: CC0-1.0

//! Deleting a data lineage event.
//!
//! RULE: `DeleteLineageEvent` removes the event the request names from the domain that
//! holds it and answers that event's own identifier, the domain it was recorded in and the
//! phase of the DELETION it accepted — never the ingestion status the removed record carried
//! — so afterwards the identifier names no event: `GetLineageEvent` and a repeat of the
//! delete are both HTTP 404 `ResourceNotFoundException`, and `ListLineageEvents` no longer
//! reports it. The lineage NODES that event's processing built go with it: the graph is what
//! the domain's REMAINING events state, so a node no remaining event names is gone and one
//! other events still name keeps its identifier. The removal reaches exactly that one event:
//! every other event of the domain stays readable, an identifier recorded in another domain
//! is a miss here, and a call scoped to a domain this store serves none of is denied before
//! any event is resolved.
//!
//! The rows of the table below differ along what the rule generalises over: how far the
//! event's processing has got when it is deleted (a freshly accepted one, still in a
//! non-terminal status, and one the clock has processed to its terminal status), which
//! `OpenLineageRunState` the event is in and whether it states one at all, how many datasets
//! the run read and wrote, and whether the post that recorded it carried an
//! `@idempotencyToken`.
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::{Answer, Emulator};
use crate::lineage_events::{dataset, event_path, events_path, post_event, run_event, with_datasets};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A GENEROUS deadline for the processing the clock owes a posted event: far longer than the
/// span the service gives one step of it, so a loaded host still reaches the terminal status.
/// The wait is for the CONDITION; this only bounds how long it is looked for.
const PROCESSED_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The `LineageEventProcessingStatus` members the model publishes (smithy_query
/// shape="LineageEventProcessingStatus"): REQUESTED | PROCESSING | SUCCESS | FAILED.
const PROCESSING_STATUS_VALUES: &[&str] = &["REQUESTED", "PROCESSING", "SUCCESS", "FAILED"];

/// The status a delete answers with: the phase of the DELETION it accepted. Recorded
/// behaviour, and outside the published member set above — an AWS enum is open, so a phase
/// the model has no member for is still reported on the wire.
const DELETE_PENDING: &str = "DELETE_PENDING";

/// The terminal status a processed event reports.
const PROCESSED: &str = "SUCCESS";

/// The one sentence the service answers for a lineage event it cannot find — recorded
/// behaviour, worded the way a missing lineage node's is, and fixed text: nothing the caller
/// sent appears in it.
const EVENT_NOT_FOUND: &str =
    "The given Lineage Event doesn't exist. Try creating Lineage Event before accessing it.";

/// The one sentence the service answers for a lineage NODE it cannot find — worded the same
/// way, and fixed text too.
const NODE_NOT_FOUND: &str =
    "The given LineageNode doesn't exist. Try creating LineageNode before accessing it.";

/// One event the rule is asserted over: the case it stands for, the payload posted, the
/// token the post carried, and whether the case waits for the clock to process the event
/// before deleting it.
struct Case {
    case: &'static str,
    payload: Value,
    token: Option<&'static str>,
    processed_first: bool,
}

/// Every row the rule is asserted over.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a freshly accepted event, still in a non-terminal status",
            payload: run_event(
                Some("START"),
                "a1b2c3d4-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
                json!({ "namespace": "sales-etl", "name": "daily-rollup" }),
                "2026-02-03T04:05:06Z",
            ),
            token: None,
            processed_first: false,
        },
        Case {
            case: "an event the clock has processed to its terminal status",
            payload: run_event(
                Some("COMPLETE"),
                "b2c3d4e5-6f7a-4b8c-9d0e-1f2a3b4c5d6e",
                json!({ "namespace": "sales-etl", "name": "daily-rollup" }),
                "2026-02-03T05:06:07Z",
            ),
            token: None,
            processed_first: true,
        },
        Case {
            case: "an event listing the datasets its run read and wrote",
            payload: with_datasets(
                run_event(
                    Some("ABORT"),
                    "c3d4e5f6-7a8b-4c9d-8e1f-2a3b4c5d6e7f",
                    json!({ "namespace": "sales-etl", "name": "hourly-rollup" }),
                    "2026-02-03T06:07:08+02:00",
                ),
                vec![dataset("glue://sales", "orders"), dataset("glue://sales", "returns")],
                vec![dataset("glue://warehouse", "revenue")],
            ),
            token: None,
            processed_first: true,
        },
        Case {
            case: "an event stating no run state at all",
            payload: run_event(
                None,
                "d4e5f6a7-8b9c-4d0e-9f2a-3b4c5d6e7f80",
                json!({ "name": "unnamespaced-job" }),
                "2026-02-03T07:08:09Z",
            ),
            token: None,
            processed_first: false,
        },
        Case {
            case: "an event recorded by a post carrying a client token",
            payload: run_event(
                Some("RUNNING"),
                "e5f6a7b8-9c0d-4e1f-8a3b-4c5d6e7f8091",
                json!({ "namespace": "sales-etl", "name": "tokened-job" }),
                "2026-02-03T08:09:10Z",
            ),
            token: Some("delete-lineage-event-token"),
            processed_first: false,
        },
    ]
}

/// Post `payload` to `domain` and answer the identifier the service minted for it.
async fn recorded(dz: &Emulator, domain: &str, payload: &Value, token: Option<&str>) -> String {
    let bytes = serde_json::to_vec(payload).expect("a JSON payload serializes");
    let posted = post_event(dz, domain, &bytes, token).await;
    assert_eq!(
        posted.status, 200,
        "posting the fixture event must be served, got {} {:?}",
        posted.status, posted.body
    );
    posted.s("id")
}

/// Look again until `GetLineageEvent` reports `event` in its terminal processing status, or a
/// generous deadline passes. The wait is for the CONDITION the clock owes, never for a fixed
/// time.
async fn await_processed(dz: &Emulator, domain: &str, event: &str, case: &str) {
    let started = Instant::now();
    loop {
        let read = dz.call("GET", &event_path(domain, event), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the recorded event must stay readable while it is processed, got \
             {} {:?}",
            read.status, read.body
        );
        let status = read.h("processing-status");
        if status == PROCESSED {
            return;
        }
        assert!(
            started.elapsed() < PROCESSED_DEADLINE,
            "case {case:?}: event {event:?} was never processed, last status {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The identifiers `ListLineageEvents` reports for `domain`.
async fn listed(dz: &Emulator, domain: &str) -> Vec<String> {
    let page = dz.call("GET", &events_path(domain), None).await;
    assert_eq!(
        page.status, 200,
        "listing the domain's events must be served, got {} {:?}",
        page.status, page.body
    );
    page.body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn deleting_a_lineage_event_removes_it_and_reports_the_record_it_removed() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage event deletion").await;

    for Case {
        case,
        payload,
        token,
        processed_first,
    } in cases()
    {
        let id = recorded(&dz, &domain, &payload, token).await;
        if processed_first {
            await_processed(&dz, &domain, &id, case).await;
        }

        // The INGESTION status the record carries at the instant it is deleted: one of the
        // members the model publishes, and whichever of them this case has reached. The
        // delete's own answer is asserted against it below, so a handler that answered with
        // the status the removed record carried fails here whatever that status is.
        let before = dz.call("GET", &event_path(&domain, &id), None).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: the recorded event must be readable before it is deleted, got {} {:?}",
            before.status, before.body
        );
        let ingestion = before.h("processing-status");
        assert!(
            PROCESSING_STATUS_VALUES.contains(&ingestion.as_str()),
            "case {case:?}: a stored event's status is one of {PROCESSING_STATUS_VALUES:?}, got \
             {ingestion:?}"
        );

        let deleted = dz.call("DELETE", &event_path(&domain, &id), None).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: deleting a recorded event must be served, got {} {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            (deleted.s("id").as_str(), deleted.s("domainId").as_str()),
            (id.as_str(), domain.as_str()),
            "case {case:?}: the delete must report the event and domain it removed, got {:?}",
            deleted.body
        );
        let reported = deleted.s("processingStatus");
        assert_eq!(
            reported, DELETE_PENDING,
            "case {case:?}: the delete must report the phase of the deletion it accepted, got \
             {reported:?}"
        );
        assert!(
            !PROCESSING_STATUS_VALUES.contains(&reported.as_str()),
            "case {case:?}: the deletion's phase is none of the ingestion statuses \
             {PROCESSING_STATUS_VALUES:?}, got {reported:?}"
        );
        assert_ne!(
            reported, ingestion,
            "case {case:?}: the delete must not answer the ingestion status the removed record \
             carried ({ingestion:?}), got {reported:?}"
        );

        // The identifier names no event any more: its own read is a miss, and so is a
        // repeat of the delete.
        let read = dz.call("GET", &event_path(&domain, &id), None).await;
        assert_eq!(
            (read.status, read.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a deleted event must not be readable, got {} {:?}",
            read.status,
            read.body
        );
        assert_eq!(
            read.s("message"),
            EVENT_NOT_FOUND,
            "case {case:?}: the miss must answer the one not-found text for this kind, got {:?}",
            read.body
        );
        let again = dz.call("DELETE", &event_path(&domain, &id), None).await;
        assert_eq!(
            (again.status, again.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a repeat of the delete addresses no event, got {} {:?}",
            again.status,
            again.body
        );
        assert_eq!(
            again.s("message"),
            EVENT_NOT_FOUND,
            "case {case:?}: the repeat must answer the one not-found text for this kind, got {:?}",
            again.body
        );
        assert!(
            !again.s("message").contains(&id),
            "case {case:?}: the miss must not echo the identifier asked for, got {:?}",
            again.body
        );

        // And the listing of the domain's events no longer reports it.
        let reported_ids = listed(&dz, &domain).await;
        assert!(
            !reported_ids.contains(&id),
            "case {case:?}: a deleted event must not be listed, got {reported_ids:?}"
        );
    }
}

#[tokio::test]
async fn a_delete_removes_only_the_event_it_names() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage event deletion scope").await;
    let other = dz.available_domain("lineage event deletion elsewhere").await;

    // Three events in one domain, differing in the run they report, so what is removed can
    // be told apart from what stays.
    let mut ids: Vec<String> = Vec::new();
    for (index, run_state) in ["START", "RUNNING", "COMPLETE"].into_iter().enumerate() {
        let payload = run_event(
            Some(run_state),
            &format!("f6a7b8c9-0d1e-4f2a-8b4c-5d6e7f80{index:04}"),
            json!({ "namespace": "sales-etl", "name": "kept-job" }),
            "2026-03-04T05:06:07Z",
        );
        ids.push(recorded(&dz, &domain, &payload, None).await);
    }
    let removed = ids[1].clone();

    // An event's identifier is scoped to the domain it was recorded in, so the same
    // identifier addressed in another domain names nothing.
    let elsewhere = dz.call("DELETE", &event_path(&other, &removed), None).await;
    assert_eq!(
        (elsewhere.status, elsewhere.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "an event of another domain is a miss here, got {} {:?}",
        elsewhere.status,
        elsewhere.body
    );

    let deleted = dz.call("DELETE", &event_path(&domain, &removed), None).await;
    assert_eq!(
        deleted.status, 200,
        "deleting the event named must be served, got {} {:?}",
        deleted.status, deleted.body
    );

    for id in &ids {
        let read = dz.call("GET", &event_path(&domain, id), None).await;
        let expected = if *id == removed { 404 } else { 200 };
        assert_eq!(
            read.status, expected,
            "event {id:?} after deleting {removed:?}: expected {expected}, got {} {:?}",
            read.status, read.body
        );
    }

    let reported_ids = listed(&dz, &domain).await;
    for id in &ids {
        assert_eq!(
            reported_ids.contains(id),
            *id != removed,
            "event {id:?} after deleting {removed:?}: the listing reported {reported_ids:?}"
        );
    }
}

#[tokio::test]
async fn a_delete_outside_a_served_domain_is_denied() {
    let dz = Emulator::new();

    // A `DomainId` this store serves no domain for: well-formed, so it has passed every
    // modelled constraint, and a permission is held ON a domain, so the caller holds none
    // here.
    let unserved = "dzd_nolineagedomain";
    let denied = dz
        .call("DELETE", &event_path(unserved, "abcdefgh123456"), None)
        .await;
    assert_eq!(
        (denied.status, denied.error_code.as_str()),
        (403, "AccessDeniedException"),
        "a delete scoped to an unserved domain is denied, got {} {:?}",
        denied.status,
        denied.body
    );
    assert_eq!(
        denied.s("message"),
        "User is not permitted to perform operation: DeleteLineageEvent",
        "the denial must name the operation refused, got {:?}",
        denied.body
    );
}

#[tokio::test]
async fn deleting_an_event_releases_the_client_token_that_posted_it() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage event token release").await;

    let payload = run_event(
        Some("COMPLETE"),
        "07182930-4a5b-4c6d-8e7f-8091a2b3c4d5",
        json!({ "namespace": "sales-etl", "name": "tokened-job" }),
        "2026-04-05T06:07:08Z",
    );
    let token = "delete-lineage-event-token-release";
    let first = recorded(&dz, &domain, &payload, Some(token)).await;

    let deleted = dz.call("DELETE", &event_path(&domain, &first), None).await;
    assert_eq!(
        deleted.status, 200,
        "deleting the tokened event must be served, got {} {:?}",
        deleted.status, deleted.body
    );

    // The token stood for an event this store no longer holds, so a post carrying it again
    // is a request of its own and records a NEW event rather than answering the deleted one.
    let second = recorded(&dz, &domain, &payload, Some(token)).await;
    assert_ne!(
        second, first,
        "a post repeating the token of a deleted event must record a new event, got {second:?} \
         for the deleted {first:?}"
    );
    let read = dz.call("GET", &event_path(&domain, &second), None).await;
    assert_eq!(
        read.status, 200,
        "the event the repeat recorded must be readable, got {} {:?}",
        read.status, read.body
    );
}

/// The path one lineage node's history is addressed at (smithy_query
/// operation="ListLineageNodeHistory"), with `identifier` percent-encoded as a client puts a
/// `@httpLabel` on the wire — a node identifier carries the `/` that joins its parts.
fn history_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}/history",
        urlencode(identifier)
    )
}

/// Ask for one node's history.
async fn node_history(dz: &Emulator, domain: &str, identifier: &str) -> Answer {
    dz.call("GET", &history_path(domain, identifier), None).await
}

/// The rows an answered history holds.
fn rows_of(answer: &Answer) -> Vec<Value> {
    answer
        .body
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Look again until the node `identifier` addresses has `rows` rows of history, or a generous
/// deadline passes: the graph is built by the CLOCK, so the wait is for that condition and
/// never for a fixed time.
async fn await_node_history(dz: &Emulator, domain: &str, identifier: &str, rows: usize) -> Answer {
    let started = Instant::now();
    loop {
        let answered = node_history(dz, domain, identifier).await;
        if answered.status == 200 && rows_of(&answered).len() >= rows {
            return answered;
        }
        assert!(
            started.elapsed() < PROCESSED_DEADLINE,
            "node {identifier:?} never reached {rows} row(s) of history: last answer {} {:?}",
            answered.status,
            answered.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The entities a LINEAGE/IN graph query reports upstream of `identifier`, by the identifier
/// the events name each of them by.
async fn upstream_of(dz: &Emulator, domain: &str, identifier: &str) -> Vec<String> {
    let answered = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/graph/query"),
            Some(json!({ "match": [
                { "entityPattern": { "entityType": "LINEAGE_NODE", "identifier": identifier } },
                { "relationPattern": { "relationType": "LINEAGE", "relationDirection": "IN" } },
            ] })),
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "a graph query must be served, got {} {:?}",
        answered.status, answered.body
    );
    let mut reported: Vec<String> = answered
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("lineageNode"))
                .filter_map(|node| node.get("sourceIdentifier").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    reported.sort();
    reported
}

#[tokio::test]
async fn deleting_an_event_takes_the_nodes_it_alone_built_with_it() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage event graph teardown").await;

    // Two events in one domain: two different jobs, each reading a dataset of its own and
    // both writing the SAME dataset. Deleting the first leaves the graph the second states.
    let removed_job = json!({ "namespace": "sales-etl", "name": "removed-writer" });
    let kept_job = json!({ "namespace": "sales-etl", "name": "kept-writer" });
    let removed_run = "1b2c3d4e-5f60-4718-8293-a4b5c6d7e8f9";
    let kept_run = "2c3d4e5f-6071-4829-93a4-b5c6d7e8f901";
    let shared = "glue://warehouse/revenue";
    let removed_event = recorded(
        &dz,
        &domain,
        &with_datasets(
            run_event(Some("COMPLETE"), removed_run, removed_job, "2026-05-06T07:08:09Z"),
            vec![dataset("glue://sales", "orders")],
            vec![dataset("glue://warehouse", "revenue")],
        ),
        None,
    )
    .await;
    let kept_event = recorded(
        &dz,
        &domain,
        &with_datasets(
            run_event(Some("COMPLETE"), kept_run, kept_job, "2026-05-06T08:09:10Z"),
            vec![dataset("glue://sales", "returns")],
            vec![dataset("glue://warehouse", "revenue")],
        ),
        None,
    )
    .await;
    for (event, case) in [(&removed_event, "the event deleted"), (&kept_event, "the event kept")] {
        await_processed(&dz, &domain, event, case).await;
    }

    // Both events have named the shared dataset, so its history holds a version per event and
    // both jobs are upstream of it.
    let before = await_node_history(&dz, &domain, shared, 2).await;
    let shared_id = rows_of(&before)
        .first()
        .and_then(|row| row.get("id").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| panic!("the shared dataset must be a node, got {:?}", before.body));
    assert_eq!(
        upstream_of(&dz, &domain, shared).await,
        vec![
            "sales-etl.kept-writer".to_string(),
            "sales-etl.removed-writer".to_string()
        ],
        "both jobs must be upstream of the dataset they wrote, got {:?}",
        before.body
    );

    let deleted = dz
        .call("DELETE", &event_path(&domain, &removed_event), None)
        .await;
    assert_eq!(
        (deleted.status, deleted.s("processingStatus")),
        (200, DELETE_PENDING.to_string()),
        "the delete must be served and report the deletion's phase, got {} {:?}",
        deleted.status,
        deleted.body
    );

    // One row per node of the graph, differing along whether an event other than the deleted
    // one still names it: a node only that event named is gone with it, and one another event
    // still names stays.
    for (case, identifier, still_held) in [
        ("a dataset only the deleted event named", "glue://sales/orders", false),
        ("the job only the deleted event named", "sales-etl.removed-writer", false),
        (
            "the run the deleted event reported",
            "sales-etl.removed-writer/1b2c3d4e-5f60-4718-8293-a4b5c6d7e8f9",
            false,
        ),
        ("a dataset another event still names", shared, true),
        ("a dataset only the kept event names", "glue://sales/returns", true),
        ("the job of the kept event", "sales-etl.kept-writer", true),
        (
            "the run the kept event reported",
            "sales-etl.kept-writer/2c3d4e5f-6071-4829-93a4-b5c6d7e8f901",
            true,
        ),
    ] {
        let answered = node_history(&dz, &domain, identifier).await;
        let expected = if still_held { 200 } else { 404 };
        assert_eq!(
            answered.status, expected,
            "case {case:?}: expected {expected} for {identifier:?} after the delete, got {} {:?}",
            answered.status, answered.body
        );
        if !still_held {
            assert_eq!(
                answered.s("message"),
                NODE_NOT_FOUND,
                "case {case:?}: the miss must answer the one not-found text for this kind, got \
                 {:?}",
                answered.body
            );
        }
    }

    // The node both events named keeps its identifier and now holds exactly what the event
    // that stays states: one version, at that event's instant.
    let after = node_history(&dz, &domain, shared).await;
    let kept_rows = rows_of(&after);
    assert_eq!(
        kept_rows
            .iter()
            .map(|row| (
                row.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
                row.get("eventTimestamp").map(ToString::to_string).unwrap_or_default(),
            ))
            .collect::<Vec<(String, String)>>(),
        vec![(shared_id, "1778054950".to_string())],
        "the kept node must keep its id and hold the remaining event's version alone, got {:?}",
        after.body
    );
    assert_eq!(
        upstream_of(&dz, &domain, shared).await,
        vec!["sales-etl.kept-writer".to_string()],
        "only the job of the event that stays must be upstream of the dataset now"
    );
}
