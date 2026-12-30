// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a LINEAGE node read projects: the forms a node carries and the
//! two instants the catalog holds for the record itself.
//!
//! RULE: every lineage node reports the form of the thing it stands for, whose content
//! document carries exactly the keys that thing's form describes — a dataset's form an empty
//! document, a job's form the identifier of its latest run, a run's form the instant it came
//! to rest (whole-second UTC), the job it is one execution of and its state — and beside the
//! graph members every node reports the instant the catalog recorded it and the instant it
//! last wrote it, so a client walking the graph can date every node it reaches.
//!
//! The rows differ along what the rule generalises over: the kind of node (dataset, job, run),
//! which event contributed it (a dataset event, a run event's input or output side), the run
//! state the event reported and therefore whether the run has come to rest, and the resolution
//! the event stated its instant at.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour over state the catalog really holds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// The `LineageForm$TypeName` of each form a node carries, written out here rather than read
/// from the service's own constants, so a change to the projection is caught by this suite
/// instead of followed by it.
const DATASET_FORM: &str = "Dataset";
const JOB_FORM: &str = "Job";
const JOB_RUN_FORM: &str = "JobRun";

/// Post one lineage event, which must be served.
async fn post(router: &MultiServiceRouter, event: &Value) {
    ok(router, "PostLineageEvent", &json!({ "Event": event.to_string() })).await;
}

/// Read one lineage node, which must be served.
async fn node(router: &MultiServiceRouter, identifier: &str) -> Value {
    ok(router, "GetLineageNode", &json!({ "Identifier": identifier })).await
}

/// The forms a read reports, as `(TypeName, parsed Content)` pairs in the order they are
/// reported — the shape of the whole `FormsOutput` member, so a form the node should not carry
/// fails here too.
fn forms(case: &str, read: &Value) -> Vec<(String, Value)> {
    read.get("FormsOutput")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a FormsOutput, got {read}"))
        .iter()
        .map(|entry| {
            let type_name = entry
                .get("TypeName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a form TypeName, got {entry}"))
                .to_string();
            let content = entry
                .get("Content")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a form Content, got {entry}"));
            let parsed: Value = serde_json::from_str(content).unwrap_or_else(|_| {
                panic!("case {case:?}: expected the Content to be a JSON document, got {content:?}")
            });
            (type_name, parsed)
        })
        .collect()
}

/// The instant a read reports under `member`: an awsJson timestamp, carried as the seconds
/// since the epoch.
fn instant(case: &str, read: &Value, member: &str) -> f64 {
    read.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} timestamp, got {read}"))
}

/// One OpenLineage RUN event: the run and the job it belongs to, the state it reports and the
/// datasets that run read and wrote.
fn run_event(
    event_time: &str,
    event_type: &str,
    run_id: &str,
    job: (&str, &str),
    inputs: &[(&str, &str)],
    outputs: &[(&str, &str)],
) -> Value {
    json!({
        "eventTime": event_time,
        "eventType": event_type,
        "producer": "https://github.com/OpenLineage/OpenLineage",
        "schemaURL": "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/RunEvent",
        "run": { "runId": run_id },
        "job": { "namespace": job.0, "name": job.1 },
        "inputs": datasets(inputs),
        "outputs": datasets(outputs),
    })
}

/// The `inputs`/`outputs` list of a run event.
fn datasets(named: &[(&str, &str)]) -> Value {
    Value::Array(
        named
            .iter()
            .map(|(namespace, name)| json!({ "namespace": namespace, "name": name }))
            .collect(),
    )
}

/// One row of the form table: the node a posted event contributes, and the forms it must
/// carry.
struct FormCase {
    case: &'static str,
    /// The identifier the read addresses the node by.
    identifier: String,
    /// Every form the node reports, in order.
    expected: Vec<(&'static str, Value)>,
}

/// Every kind of node carries the form of the thing it stands for, and that form's content
/// carries exactly the keys that form describes.
#[tokio::test]
async fn every_node_carries_the_form_of_the_thing_it_stands_for() {
    let router = emulator();

    // A run that has come to rest, with a dataset on each side: the job, its run and the two
    // datasets. The event states milliseconds, which the form states as whole seconds.
    post(
        &router,
        &run_event(
            "2026-11-30T12:00:00.000Z",
            "COMPLETE",
            "run-settled",
            ("etl.ns", "daily-rollup"),
            &[("s3.ns", "raw")],
            &[("s3.ns", "rolled")],
        ),
    )
    .await;
    // A run still in flight: no instant of coming to rest, so no endTime.
    post(
        &router,
        &run_event(
            "2026-11-30T12:00:00Z",
            "START",
            "run-open",
            ("etl.ns", "hourly-rollup"),
            &[],
            &[],
        ),
    )
    .await;
    // A dataset event, which names a dataset and no run at all.
    post(
        &router,
        &json!({
            "eventTime": "2026-11-30T12:00:00Z",
            "producer": "https://github.com/OpenLineage/OpenLineage",
            "schemaURL": "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/DatasetEvent",
            "dataset": { "namespace": "s3.ns", "name": "standalone" },
        }),
    )
    .await;

    let cases = [
        FormCase {
            case: "a job whose latest run has come to rest",
            identifier: "etl.ns.daily-rollup".to_string(),
            expected: vec![
                (
                    JOB_FORM,
                    json!({ "latestRunId": "etl.ns.daily-rollup/run-settled" }),
                ),
                (
                    JOB_RUN_FORM,
                    json!({
                        "endTime": "2026-11-30T12:00:00Z",
                        "job": { "id": "etl.ns.daily-rollup" },
                        "status": "COMPLETE",
                    }),
                ),
            ],
        },
        FormCase {
            case: "a run that has come to rest",
            identifier: "etl.ns.daily-rollup/run-settled".to_string(),
            expected: vec![(
                JOB_RUN_FORM,
                json!({
                    "endTime": "2026-11-30T12:00:00Z",
                    "job": { "id": "etl.ns.daily-rollup" },
                    "status": "COMPLETE",
                }),
            )],
        },
        FormCase {
            case: "a run still in flight",
            identifier: "etl.ns.hourly-rollup/run-open".to_string(),
            expected: vec![(
                JOB_RUN_FORM,
                json!({ "job": { "id": "etl.ns.hourly-rollup" }, "status": "START" }),
            )],
        },
        FormCase {
            case: "a job whose latest run is still in flight",
            identifier: "etl.ns.hourly-rollup".to_string(),
            expected: vec![
                (
                    JOB_FORM,
                    json!({ "latestRunId": "etl.ns.hourly-rollup/run-open" }),
                ),
                (
                    JOB_RUN_FORM,
                    json!({ "job": { "id": "etl.ns.hourly-rollup" }, "status": "START" }),
                ),
            ],
        },
        FormCase {
            case: "a dataset a run read",
            identifier: "s3.ns/raw".to_string(),
            expected: vec![(DATASET_FORM, json!({}))],
        },
        FormCase {
            case: "a dataset a run wrote",
            identifier: "s3.ns/rolled".to_string(),
            expected: vec![(DATASET_FORM, json!({}))],
        },
        FormCase {
            case: "a dataset a dataset event named",
            identifier: "s3.ns/standalone".to_string(),
            expected: vec![(DATASET_FORM, json!({}))],
        },
    ];

    for row in cases {
        let case = row.case;
        let read = node(&router, &row.identifier).await;
        let reported = forms(case, &read);
        let expected: Vec<(String, Value)> = row
            .expected
            .into_iter()
            .map(|(type_name, content)| (type_name.to_string(), content))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the forms {expected:?}, got {reported:?}"
        );
    }
}

/// Every node reports the instant the catalog recorded it and the instant it last wrote it:
/// a later event naming the node keeps the first and never moves the second backwards, and a
/// read moves neither.
#[tokio::test]
async fn a_node_reports_when_the_catalog_recorded_it_and_last_wrote_it() {
    let router = emulator();
    post(
        &router,
        &run_event(
            "2026-11-30T12:00:00Z",
            "START",
            "dated-run",
            ("etl.ns", "dated-job"),
            &[("s3.ns", "dated-input")],
            &[],
        ),
    )
    .await;

    let identifiers = [
        ("job", "etl.ns.dated-job".to_string()),
        ("run", "etl.ns.dated-job/dated-run".to_string()),
        ("dataset", "s3.ns/dated-input".to_string()),
    ];
    let mut opened: Vec<(f64, f64)> = Vec::new();
    for (case, identifier) in &identifiers {
        let read = node(&router, identifier).await;
        let created = instant(case, &read, "CreatedAt");
        let updated = instant(case, &read, "UpdatedAt");
        assert!(
            updated >= created,
            "case {case:?}: expected the write instant at or after the creation instant, got \
             {updated} and {created}"
        );
        // A read reports, so reading the node again reports the same two instants.
        let again = node(&router, identifier).await;
        assert_eq!(
            (
                instant(case, &again, "CreatedAt"),
                instant(case, &again, "UpdatedAt")
            ),
            (created, updated),
            "case {case:?}: expected a read to leave both instants where they are, got {again}"
        );
        opened.push((created, updated));
    }

    // A second event about the same run names every one of those nodes again.
    post(
        &router,
        &run_event(
            "2026-11-30T12:10:00Z",
            "COMPLETE",
            "dated-run",
            ("etl.ns", "dated-job"),
            &[("s3.ns", "dated-input")],
            &[],
        ),
    )
    .await;
    for ((case, identifier), (created, updated)) in identifiers.iter().zip(opened) {
        let read = node(&router, identifier).await;
        assert_eq!(
            instant(case, &read, "CreatedAt"),
            created,
            "case {case:?}: expected the node to keep the instant it was recorded at, got {read}"
        );
        assert!(
            instant(case, &read, "UpdatedAt") >= updated,
            "case {case:?}: expected the write instant not to move backwards, got {read}"
        );
    }
}
