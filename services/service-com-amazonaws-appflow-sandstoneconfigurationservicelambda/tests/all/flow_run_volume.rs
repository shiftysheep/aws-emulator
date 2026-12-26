// SPDX-License-Identifier: CC0-1.0

//! How MUCH a flow run transfers, driven end to end over HTTP.
//!
//! The rule under test: a run transfers EVERY record its source location holds. AppFlow
//! publishes no per-run quota on the records, the files or the bytes one run moves — the
//! model declares no such error for `StartFlow`, and `ServiceQuotaExceededException` is
//! modelled for the number of flows an account holds — so the SIZE of a source never decides
//! a run's outcome: whatever the object store accepted at the source location is read, mapped
//! and written, and `DescribeFlowExecutionRecords` reports `Successful` with
//! `recordsProcessed` equal to the records the source held and `bytesProcessed` equal to the
//! bytes it held. Only a transfer that could not be made at all (a location that does not
//! exist, a grant that is missing, a file that cannot be read) ends a run in the modelled
//! failure state.
//!
//! What still bounds a run is what the process may HOLD while it makes the transfer, and how
//! long it is given: the service crate charges every source body, every record and every
//! encoded row to one allowance per run and one across the runs in flight, and the unit tests
//! beside that accounting drive a reading against a small allowance to see it stop. The
//! volumes below sit far inside it; what they walk past are the per-run RECORD, FILE and BYTE
//! ceilings this emulator used to end a run on.
//!
//! The rows span what the rule generalises over — the number of records, the number of source
//! files and the volume of data, each taken well past the sizes an emulator ceiling used to
//! stop a run at — and each case asserts the run's own counters as well as what the
//! destination holds, read back through Amazon S3's data plane.
//!
//! The harness is the one [`super::flow_run_transfer`] drives the two services with, so these
//! cases reach the emulator exactly as a client does.

use serde_json::{json, Value};

use super::flow_lifecycle::{
    appflow_bucket_policy, settled_runs, DESTINATION_POLICY_ACTIONS, SOURCE_POLICY_ACTIONS,
};
use super::flow_run_transfer::{map_all_task, s3_destination_at, s3_source_at, Emulator};

/// The buckets every case here transfers between.
const SOURCE_BUCKET: &str = "volume-source";
const DESTINATION_BUCKET: &str = "volume-destination";

/// The prefixes the source files sit under and the run writes under.
const SOURCE_PREFIX: &str = "inbound";
const DESTINATION_PREFIX: &str = "outbound";

/// The trigger of a flow that is run by the call ("for on-demand flows, this operation runs
/// the flow immediately").
fn on_demand() -> Value {
    json!({ "triggerType": "OnDemand" })
}

/// Two services on one engine with both buckets standing and the grants a run needs.
async fn transferring_emulator() -> Emulator {
    let emulator = Emulator::new();
    emulator.create_bucket(SOURCE_BUCKET).await;
    emulator.create_bucket(DESTINATION_BUCKET).await;
    emulator
        .put_bucket_policy(
            SOURCE_BUCKET,
            &appflow_bucket_policy(SOURCE_BUCKET, &SOURCE_POLICY_ACTIONS),
        )
        .await;
    emulator
        .put_bucket_policy(
            DESTINATION_BUCKET,
            &appflow_bucket_policy(DESTINATION_BUCKET, &DESTINATION_POLICY_ACTIONS),
        )
        .await;
    emulator
}

/// A CSV file holding `records` rows under three fields, each row carrying `padding` further
/// characters of payload — the two knobs that make a source hold many records, many bytes, or
/// both.
fn csv_of(records: usize, padding: usize) -> String {
    let payload = "x".repeat(padding);
    let mut body = String::from("id,name,payload\n");
    for row in 0..records {
        body.push_str(&format!("{row},name-{row},{payload}\n"));
    }
    body
}

/// Create the flow `flow_name` between the two buckets, run it, and answer the run the clock
/// settled: `(executionId, the record DescribeFlowExecutionRecords reports)`.
async fn run_flow(
    emulator: &Emulator,
    case: &str,
    flow_name: &str,
    output_file_type: Option<&str>,
) -> (String, Value) {
    let created = emulator
        .appflow(
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand(),
                "sourceFlowConfig": s3_source_at(SOURCE_BUCKET, SOURCE_PREFIX, Some("CSV")),
                "destinationFlowConfigList": [s3_destination_at(
                    DESTINATION_BUCKET, DESTINATION_PREFIX, output_file_type)],
                "tasks": [map_all_task(&[])],
            }),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.json()
    );

    let started = emulator
        .appflow("/start-flow", &json!({ "flowName": flow_name }))
        .await;
    assert_eq!(
        started.status,
        200,
        "case {case:?}: expected StartFlow to succeed, got {} {:?}",
        started.status,
        started.json()
    );
    let execution_id = started.string("executionId");
    assert!(
        !execution_id.is_empty(),
        "case {case:?}: expected StartFlow to report a run id, got {:?}",
        started.json()
    );

    // The terminal status is owed by the clock, so it is POLLED for rather than waited out.
    let runs = settled_runs(&emulator.router, flow_name).await;
    let run = runs.first().cloned().unwrap_or(Value::Null);
    (execution_id, run)
}

/// What the run reported: `(executionStatus, recordsProcessed, bytesProcessed, bytesWritten)`.
fn reported(run: &Value) -> (String, u64, u64, u64) {
    let result = run.get("executionResult").cloned().unwrap_or(Value::Null);
    let counter = |member: &str| {
        result
            .get(member)
            .and_then(Value::as_u64)
            .unwrap_or_default()
    };
    (
        run.get("executionStatus")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        counter("recordsProcessed"),
        counter("bytesProcessed"),
        counter("bytesWritten"),
    )
}

/// One row of the volume table: a source of this many records, each padded this far, spread
/// over this many files.
struct Volume {
    case: &'static str,
    /// How many records EACH source file holds.
    records_per_file: usize,
    /// How many characters of payload each record carries beyond its two other fields.
    padding: usize,
    files: usize,
}

/// The rows differ along every factor the size of a source is made of: how many records it
/// holds, how large each record is, and how many files they are spread over. The figures sit
/// well past the per-run ceilings this emulator used to stop a run at — 100 000 records, 8 MiB
/// of source and 1 000 source files — because a run transfers what the source holds whatever
/// that comes to.
const VOLUMES: &[Volume] = &[
    Volume {
        case: "a single record",
        records_per_file: 1,
        padding: 0,
        files: 1,
    },
    Volume {
        case: "more records than the emulator's former per-run record ceiling",
        records_per_file: 100_001,
        padding: 0,
        files: 1,
    },
    Volume {
        case: "more bytes than the emulator's former per-run byte ceiling",
        records_per_file: 40_000,
        padding: 256,
        files: 1,
    },
    Volume {
        case: "more files than the emulator's former per-run file ceiling",
        records_per_file: 1,
        padding: 0,
        files: 1_001,
    },
];

/// Every record the source holds is transferred, and the run reports the volume it moved.
#[tokio::test]
async fn a_run_transfers_every_record_the_source_holds() {
    for row in VOLUMES {
        let case = row.case;
        let emulator = transferring_emulator().await;
        let mut source_bytes = 0u64;
        for file in 0..row.files {
            let body = csv_of(row.records_per_file, row.padding);
            source_bytes += body.len() as u64;
            emulator
                .put_object(
                    SOURCE_BUCKET,
                    &format!("{SOURCE_PREFIX}/part-{file:05}.csv"),
                    &body,
                )
                .await;
        }

        let flow_name = "volume-flow";
        let (execution_id, run) = run_flow(&emulator, case, flow_name, Some("CSV")).await;
        let (status, records_processed, bytes_processed, bytes_written) = reported(&run);
        let expected_records = (row.records_per_file * row.files) as u64;
        assert_eq!(
            (status.as_str(), records_processed, bytes_processed),
            ("Successful", expected_records, source_bytes),
            "case {case:?}: expected a successful run of {expected_records} records over \
             {source_bytes} bytes, got {run:?}"
        );

        // What the run WROTE, read back through Amazon S3's own data plane: one header row
        // and one row per record the source held.
        let key = format!("{DESTINATION_PREFIX}/{flow_name}/{execution_id}");
        let written = emulator.object(DESTINATION_BUCKET, &key).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: expected the run to have written {key}, got {}",
            written.status
        );
        let rows = written
            .body
            .iter()
            .filter(|byte| **byte == b'\n')
            .count() as u64;
        assert_eq!(
            rows,
            expected_records + 1,
            "case {case:?}: expected the destination file to hold a header and \
             {expected_records} rows, got {rows}"
        );
        assert_eq!(
            bytes_written,
            written.body.len() as u64,
            "case {case:?}: expected the reported bytes written to be the bytes at the \
             destination, got {run:?}"
        );
    }
}

/// A run of a large source is still IN PROGRESS once the caller's next call is served, so it
/// can still be cancelled.
///
/// AppFlow reports a run as `InProgress` while its transfer is being made, and a transfer of
/// a large record set takes a while; this emulator makes the transfer inside `StartFlow`, so
/// the window the clock owes the run counts that work in. Without it, a client that starts
/// two flows over one large source finds the first run already finished before it can address
/// it — which is what `CancelFlowExecutions` is asked here, naming the run of the flow started
/// first.
#[tokio::test]
async fn a_run_of_a_large_source_can_still_be_addressed_after_the_next_call() {
    let case = "a run of a large source, addressed after another flow's run";
    let emulator = transferring_emulator().await;
    emulator
        .put_object(
            SOURCE_BUCKET,
            &format!("{SOURCE_PREFIX}/many.csv"),
            &csv_of(100_000, 0),
        )
        .await;

    let mut started = Vec::new();
    for flow_name in ["first-of-two", "second-of-two"] {
        let created = emulator
            .appflow(
                "/create-flow",
                &json!({
                    "flowName": flow_name,
                    "triggerConfig": on_demand(),
                    "sourceFlowConfig": s3_source_at(SOURCE_BUCKET, SOURCE_PREFIX, Some("CSV")),
                    "destinationFlowConfigList": [s3_destination_at(
                        DESTINATION_BUCKET, DESTINATION_PREFIX, Some("CSV"))],
                    "tasks": [map_all_task(&[])],
                }),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected CreateFlow for {flow_name} to succeed, got {} {:?}",
            created.status,
            created.json()
        );
        let run = emulator
            .appflow("/start-flow", &json!({ "flowName": flow_name }))
            .await;
        assert_eq!(
            run.status,
            200,
            "case {case:?}: expected StartFlow for {flow_name} to succeed, got {} {:?}",
            run.status,
            run.json()
        );
        started.push((flow_name, run.string("executionId")));
    }

    // The run started FIRST, addressed after the second flow's run was performed.
    let (flow_name, execution_id) = started.first().cloned().expect("two runs were started");
    let cancelled = emulator
        .appflow(
            "/cancel-flow-executions",
            &json!({ "flowName": flow_name, "executionIds": [execution_id] }),
        )
        .await;
    assert_eq!(
        (
            cancelled.status,
            cancelled.member("validExecutions"),
            cancelled.member("invalidExecutions")
        ),
        (200, json!([execution_id]), json!([])),
        "case {case:?}: expected the first flow's run to still be cancellable, got {:?}",
        cancelled.json()
    );
}


/// source as a document destination repeats every field name on every record, so the file the
/// run writes is a multiple of the file it read — past the ceiling this emulator used to stop
/// such a run at (32 MiB of output).
#[tokio::test]
async fn a_run_writes_an_output_file_larger_than_its_source() {
    let case = "a csv source written out as json";
    let emulator = transferring_emulator().await;
    let body = csv_of(60_000, 256);
    let source_bytes = body.len() as u64;
    emulator
        .put_object(SOURCE_BUCKET, &format!("{SOURCE_PREFIX}/wide.csv"), &body)
        .await;

    let flow_name = "amplifying-flow";
    let (execution_id, run) = run_flow(&emulator, case, flow_name, Some("JSON")).await;
    let (status, records_processed, bytes_processed, bytes_written) = reported(&run);
    assert_eq!(
        (status.as_str(), records_processed, bytes_processed),
        ("Successful", 60_000, source_bytes),
        "case {case:?}: expected a successful run of every record, got {run:?}"
    );
    assert!(
        bytes_written > source_bytes,
        "case {case:?}: expected the document output to be larger than the tabular source \
         ({source_bytes} bytes), got {bytes_written}"
    );

    let key = format!("{DESTINATION_PREFIX}/{flow_name}/{execution_id}");
    let written = emulator.object(DESTINATION_BUCKET, &key).await;
    assert_eq!(
        written.status,
        200,
        "case {case:?}: expected the run to have written {key}, got {}",
        written.status
    );
    assert_eq!(
        written.body.len() as u64,
        bytes_written,
        "case {case:?}: expected the whole output to be at the destination, got {} bytes",
        written.body.len()
    );
}
