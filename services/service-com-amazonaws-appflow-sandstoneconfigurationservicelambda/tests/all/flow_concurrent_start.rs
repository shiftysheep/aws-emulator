// SPDX-License-Identifier: CC0-1.0

//! `StartFlow` issued again on an on-demand flow whose previous run has not finished,
//! driven over the wire.
//!
//! The rules under test:
//!
//! * an on-demand flow "runs the flow immediately" whenever it is asked, so a run that has
//!   not settled yet is no reason to refuse the next start: back-to-back starts each record
//!   a run of their own and each report that run's `executionId`, while a start repeating an
//!   earlier `clientToken` answers with the run that token already started rather than a
//!   second one — and every one of those runs goes on to move the records at the source;
//! * the one `StartFlow` AppFlow does refuse as a conflict is a call made while ANOTHER
//!   `StartFlow` of the same flow is still being served — a conflict between the two calls
//!   rather than with the state of a resource — so its `ConflictException` message is one
//!   fixed sentence with no variable part at all: it names neither the flow the request
//!   addressed nor the run already in flight.
//!
//! The rows differ along what the rules generalise over: the flow name, the file type the
//! source presents its records in, how many records there are, how many starts are issued
//! back to back, and which of them carry an idempotency token — the same one as an earlier
//! call, one of their own, or none at all.
//!
//! Both services are mounted on the ONE shared engine the router mounts them on: the AppFlow
//! calls go in as the `restJson1` requests a client sends, the source writes as the
//! path-style Amazon S3 requests a client sends.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{
    appflow, appflow_with_engine, call, filter_task, map_task, on_demand_trigger, s3_destination,
    salesforce_source, settled_runs, FIXTURE_ACCESS_KEY_ID, REGION,
};

/// The message AppFlow refuses a `StartFlow` with when another `StartFlow` of that flow is
/// being served at the same moment. The whole message is fixed text: no flow name, no
/// execution id, no trailing period. The model does not state it (`smithy_query(query="shape",
/// shape="ConflictException")` documents only the conflict class), so it is pinned here as
/// the sentence the service sends.
const RACING_START_CONFLICT: &str = "Conflicts detected while executing request";

/// The `executionStatus` a run of an Amazon S3 flow in this emulator finishes in
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const SUCCESSFUL: &str = "Successful";

/// One row of the back-to-back-starts table.
struct BackToBack {
    case: &'static str,
    /// The name every start of this row addresses the flow by.
    flow_name: &'static str,
    /// The fixture buckets this row's flow reads and writes.
    source_bucket: &'static str,
    destination_bucket: &'static str,
    /// The one source object every run of this flow reads, under the prefix the source
    /// configuration names.
    source_key: &'static str,
    source_body: &'static str,
    /// The file type the source declares for it, or `None` for a source declaring none.
    input_file_type: Option<&'static str>,
    /// The records each run of this flow is expected to have moved — every start reads the
    /// same source, so every run of it moves the same records.
    records: i64,
    /// The idempotency token of each start, issued in this order, each one after the
    /// previous call has answered. A token repeated from an earlier start makes that start's
    /// retry; `None` names no token at all.
    tokens: &'static [Option<&'static str>],
}

/// The table.
fn back_to_back_starts() -> Vec<BackToBack> {
    vec![
        BackToBack {
            case: "a token, its retry, then a fresh token, over CSV records",
            flow_name: "runs-race-flow",
            source_bucket: "runs-in",
            destination_bucket: "runs-out",
            source_key: "inbound/orders.csv",
            source_body: "id,amount\n1,10\n2,20\n3,30\n4,40\n",
            input_file_type: Some("CSV"),
            records: 4,
            tokens: &[Some("first-start-token"), Some("first-start-token"), Some("second-start-token")],
        },
        BackToBack {
            case: "four starts in a row, none of them naming a token",
            flow_name: "Race_Flow_2",
            source_bucket: "orders-in",
            destination_bucket: "orders-out",
            source_key: "inbound/orders.json",
            source_body: r#"[{"id":"1"},{"id":"2"}]"#,
            input_file_type: None,
            records: 2,
            tokens: &[None, None, None, None],
        },
        BackToBack {
            case: "a token, its retry, then a start naming no token at all",
            flow_name: "a.b-c_d9",
            source_bucket: "maps-in",
            destination_bucket: "maps-out",
            source_key: "inbound/one.json",
            source_body: r#"{"id":"7"}"#,
            input_file_type: Some("JSON"),
            records: 1,
            tokens: &[Some("only-token"), Some("only-token"), None],
        },
        BackToBack {
            case: "two tokens interleaved, each of them retried",
            flow_name: "dupes-race-flow",
            source_bucket: "dupes-in",
            destination_bucket: "dupes-out",
            source_key: "inbound/rows.csv",
            source_body: "id\n1\n2\n3\n",
            input_file_type: Some("CSV"),
            records: 3,
            tokens: &[Some("token-a"), Some("token-b"), Some("token-a"), Some("token-b")],
        },
    ]
}

/// AppFlow and Amazon S3 on ONE engine, the fixture buckets already granted: the AppFlow
/// calls reach the control plane, the Amazon S3 calls seed the source location a run reads.
fn appflow_and_object_store() -> MultiServiceRouter {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// `PUT /<bucket>/<key>` — Amazon S3's `PutObject`, as a client sends it.
async fn put_object(case: &str, router: &MultiServiceRouter, bucket: &str, key: &str, body: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{bucket}/{key}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::from(body.as_bytes().to_vec()))
        .expect("the request builds");
    let status = router.dispatch(request).await.status().as_u16();
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutObject of {bucket}/{key} to succeed, got {status}"
    );
}

/// The flow's Amazon S3 source, declaring the file type the row names.
fn s3_source_of(bucket: &str, input_file_type: Option<&str>) -> Value {
    let mut properties = json!({ "bucketName": bucket, "bucketPrefix": "inbound" });
    if let Some(file_type) = input_file_type {
        properties["s3InputFormatConfig"] = json!({ "s3InputFileType": file_type });
    }
    json!({
        "connectorType": "S3",
        "sourceConnectorProperties": { "S3": properties }
    })
}

/// A `StartFlow` request, with the idempotency token the row names.
fn start_request(flow_name: &str, token: Option<&str>) -> Value {
    let mut request = json!({ "flowName": flow_name });
    if let Some(token) = token {
        request["clientToken"] = json!(token);
    }
    request
}

/// The runs the flow's history holds, read ONCE so an assertion and the diagnostic it
/// prints judge the very same answer.
async fn recorded_runs(
    router: &smithy_server_runtime::MultiServiceRouter,
    flow_name: &str,
) -> Vec<Value> {
    let records = call(
        router,
        "/describe-flow-execution-records",
        &json!({ "flowName": flow_name }),
    )
    .await;
    records
        .get("flowExecutions")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Starting an on-demand flow again while its previous run has not settled is SERVED: each
/// start with a token of its own records a run of its own, a start repeating a token answers
/// with the run that token already started, and every run goes on to move the source's
/// records.
#[tokio::test]
async fn back_to_back_starts_each_record_a_run_of_their_own() {
    for row in back_to_back_starts() {
        let case = row.case;
        let flow_name = row.flow_name;
        let router = appflow_and_object_store();
        put_object(case, &router, row.source_bucket, row.source_key, row.source_body).await;

        let created = call(
            &router,
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source_of(row.source_bucket, row.input_file_type),
                "destinationFlowConfigList": [s3_destination(row.destination_bucket)],
                "tasks": [map_task("id", "id")],
            }),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.body
        );

        // The starts, each issued after the previous one has answered — so the only thing
        // that could refuse one is the run the previous call left behind.
        let mut by_token: Vec<(&str, String)> = Vec::new();
        let mut runs_started: Vec<String> = Vec::new();
        for (index, token) in row.tokens.iter().enumerate() {
            let answer = call(&router, "/start-flow", &start_request(flow_name, *token)).await;
            assert!(
                answer.is_ok(),
                "case {case:?}: expected start {index} (token {token:?}) to be served, got {} {:?}",
                answer.status,
                answer.body
            );
            let execution_id = answer.string("executionId").to_string();
            assert!(
                !execution_id.is_empty(),
                "case {case:?}: expected start {index} (token {token:?}) to report the run it \
                 started, got {:?}",
                answer.body
            );
            let already_started = token.and_then(|token| {
                by_token
                    .iter()
                    .find(|(known, _)| *known == token)
                    .map(|(_, execution_id)| execution_id.clone())
            });
            match already_started {
                Some(first) => assert_eq!(
                    execution_id, first,
                    "case {case:?}: expected start {index} to replay the run its token \
                     {token:?} already started, got {execution_id:?}"
                ),
                None => {
                    assert!(
                        !runs_started.contains(&execution_id),
                        "case {case:?}: expected start {index} (token {token:?}) to start a run \
                         of its own, got {execution_id:?}, which an earlier start reported"
                    );
                    if let Some(token) = token {
                        by_token.push((token, execution_id.clone()));
                    }
                    runs_started.push(execution_id);
                }
            }
        }

        // Every run that was started is in the flow's history, and every one of them moved
        // the records the source holds.
        let recorded = settled_runs(&router, flow_name).await;
        let mut recorded_ids: Vec<&str> = recorded
            .iter()
            .map(|run| run.get("executionId").and_then(Value::as_str).unwrap_or(""))
            .collect();
        recorded_ids.sort_unstable();
        let mut expected_ids: Vec<&str> = runs_started.iter().map(String::as_str).collect();
        expected_ids.sort_unstable();
        assert_eq!(
            recorded_ids, expected_ids,
            "case {case:?}: expected the history to hold every run the starts reported, got \
             {recorded:?}"
        );
        for run in &recorded {
            assert_eq!(
                run.get("executionStatus").and_then(Value::as_str),
                Some(SUCCESSFUL),
                "case {case:?}: expected every run to finish {SUCCESSFUL}, got {run:?}"
            );
            assert_eq!(
                run.get("executionResult")
                    .and_then(|result| result.get("recordsProcessed"))
                    .and_then(Value::as_i64),
                Some(row.records),
                "case {case:?}: expected every run to move {} records, got {run:?}",
                row.records
            );
        }
    }
}

/// A flow whose source is a connector this emulator reaches no endpoint of is started again
/// just the same: the run that is still in flight refuses nothing, whatever that run goes on
/// to report.
#[tokio::test]
async fn a_start_is_served_while_an_unperformed_run_is_still_in_flight() {
    let router = appflow();
    let flow_name = "salesforce-race-flow";
    let created = call(
        &router,
        "/create-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": salesforce_source("Contact"),
            "destinationFlowConfigList": [s3_destination("contacts")],
            "tasks": [filter_task(&["Id"])],
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.body
    );

    let first = call(
        &router,
        "/start-flow",
        &start_request(flow_name, Some("unreachable-one")),
    )
    .await;
    let second = call(&router, "/start-flow", &start_request(flow_name, None)).await;
    for (position, answer) in [("first", &first), ("second", &second)] {
        assert!(
            answer.is_ok() && !answer.string("executionId").is_empty(),
            "case {position:?}: expected the start to report a run, got {} {:?}",
            answer.status,
            answer.body
        );
    }
    assert_ne!(
        first.string("executionId"),
        second.string("executionId"),
        "expected the second start to run the flow again, got {:?}",
        second.body
    );
    let history = recorded_runs(&router, flow_name).await;
    assert_eq!(
        history.len(),
        2,
        "expected the history to hold both runs, got {history:?}"
    );
}

/// One row of the run-state table: what the flow's history already holds when the next
/// `StartFlow` arrives.
struct HeldRun {
    case: &'static str,
    /// Whether the clock has been handed this run's terminal status, which is what tells a
    /// run whose `StartFlow` has answered from one whose call is still being served.
    clock_owes_terminal_status: bool,
    /// The status the next `StartFlow` is answered with.
    expected_status: u16,
}

/// Whether the next `StartFlow` is served is decided by whether ANOTHER `StartFlow` of that
/// flow is still being served — not by the flow having a run that has not finished.
///
/// Driven through the stored run, because that is the only way to hold a flow in either
/// state for as long as it takes to make the next call: a run the clock owes a terminal
/// status is one whose starting call has already answered, and a run it owes nothing yet is
/// one whose starting call is still in flight.
#[tokio::test]
async fn only_a_start_still_being_served_refuses_the_next_one() {
    use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::{
        service_state, ExecutionStatus, FlowExecution, EXECUTION_SETTLES_AFTER,
    };

    let rows = [
        HeldRun {
            case: "a run whose start has answered and whose terminal status is owed",
            clock_owes_terminal_status: true,
            expected_status: 200,
        },
        HeldRun {
            case: "a run whose start is still being served",
            clock_owes_terminal_status: false,
            expected_status: 409,
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, engine) = appflow_with_engine();
        let flow_name = "held-run-flow";
        let created = call(
            &router,
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source_of("other-in", None),
                "destinationFlowConfigList": [s3_destination("other-out")],
                "tasks": [map_task("id", "id")],
            }),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.body
        );

        let now = std::time::SystemTime::now();
        let state = service_state(&*engine).expect("the AppFlow store is on this engine");
        {
            let mut store = state.lock();
            let flow = store
                .flows
                .get_mut(flow_name)
                .expect("the flow the create stored");
            flow.record_execution(FlowExecution {
                execution_id: "held-run".to_string(),
                client_token: None,
                execution_status: ExecutionStatus::InProgress,
                execution_result: None,
                started_at: now,
                last_updated_at: now,
                settles_at: row
                    .clock_owes_terminal_status
                    // Far enough out that the run is still unfinished when the next call
                    // reads it, however slowly this host runs.
                    .then(|| now + EXECUTION_SETTLES_AFTER + std::time::Duration::from_secs(3600)),
                outcome: None,
                data_pull_start_time: None,
                data_pull_end_time: None,
            });
        }

        let answer = call(
            &router,
            "/start-flow",
            &start_request(flow_name, Some("after-held-run")),
        )
        .await;
        assert_eq!(
            answer.status, row.expected_status,
            "case {case:?}: expected the next start to be answered {}, got {} {:?}",
            row.expected_status, answer.status, answer.body
        );
        if row.expected_status == 409 {
            assert_eq!(
                (answer.error.as_str(), answer.string("message")),
                ("ConflictException", RACING_START_CONFLICT),
                "case {case:?}: expected AppFlow's conflict sentence, got {:?}",
                answer.body
            );
        } else {
            assert!(
                !answer.string("executionId").is_empty(),
                "case {case:?}: expected the start to report the run it started, got {:?}",
                answer.body
            );
        }
    }
}

/// Two `StartFlow` calls issued together on one on-demand flow: exactly one is accepted
/// and reports a run, exactly one is refused as a conflict with the fixed sentence that
/// names nothing about either call, and the flow's history holds the single run that was
/// started.
#[tokio::test]
async fn two_starts_issued_together_accept_one_run_and_refuse_the_other() {
    let router = appflow();
    let flow_name = "together-race-flow";
    let created = call(
        &router,
        "/create-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source_of("fanout-in", None),
            "destinationFlowConfigList": [s3_destination("fanout-out")],
            "tasks": [map_task("id", "id")],
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.body
    );

    // Each call carries its OWN idempotency token, so neither is a retry of the other.
    let one = start_request(flow_name, Some("racer-one"));
    let two = start_request(flow_name, Some("racer-two"));
    let (first, second) = tokio::join!(
        call(&router, "/start-flow", &one),
        call(&router, "/start-flow", &two),
    );

    let answers = [("first", &first), ("second", &second)];
    let served: Vec<&str> = answers
        .iter()
        .filter(|(_, answer)| answer.is_ok())
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(
        served.len(),
        1,
        "expected exactly one of the two starts to be served, got {:?} and {:?}",
        first.body,
        second.body
    );
    let (loser, refused) = answers
        .into_iter()
        .find(|(_, answer)| !answer.is_ok())
        .expect("one of the two starts is refused");
    assert_eq!(
        (
            refused.status,
            refused.error.as_str(),
            refused.string("message")
        ),
        (409, "ConflictException", RACING_START_CONFLICT),
        "case {loser:?}: expected the refused start to carry AppFlow's conflict sentence, \
         got {} {:?}",
        refused.status,
        refused.body
    );
    let message = refused.string("message").to_string();
    assert!(
        !message.contains(flow_name),
        "case {loser:?}: expected no flow name in the message, got {message:?}"
    );
    let history = recorded_runs(&router, flow_name).await;
    assert_eq!(
        history.len(),
        1,
        "expected one run for two racing starts, got {history:?}"
    );
}
