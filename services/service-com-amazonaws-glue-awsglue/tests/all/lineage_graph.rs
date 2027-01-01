// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the data LINEAGE surface: `PostLineageEvent` and `GetLineageNode`.
//!
//! RULE: processing a posted OpenLineage event materialises ONE lineage node per thing the
//! event names — the datasets it lists, the job and the run — each addressed by the identifier
//! the event names it by (a dataset `<namespace>/<name>`, a job `<namespace>.<name>`, a run
//! that job's identifier then `/<runId>`) as well as by the id the catalog minted for it; the
//! datasets the job read are wired upstream of the JOB node and the ones it wrote downstream
//! of it; and the job and run nodes report that run — its state as the event stated it, the
//! instants it started and ended at — so a further event about the same run moves those nodes
//! on rather than adding a second node beside them. A payload that is no OpenLineage run or
//! dataset event is refused with `InvalidInputException`, and an identifier the catalog holds
//! no node under with `EntityNotFoundException`.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour over state the catalog really holds.
//!
//! The rows differ along what the rule generalises over: which run state an event reports,
//! how many datasets it lists on each side, whether it states a namespace at all, whether it
//! is a run or a dataset event, and how a payload fails to be an OpenLineage event.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The `LineageNodeTypeName` the catalog reports for each kind of node, written out here
/// rather than read from the service's own constants, so a change to the projected node type
/// is caught by this suite instead of followed by it.
const DATASET_NODE_TYPE: &str = "DatasetLineageNode";
const JOB_NODE_TYPE: &str = "JobLineageNode";
const JOB_RUN_NODE_TYPE: &str = "JobRunLineageNode";

/// The `LineageForm$TypeName` of the form a node carries about a run, and of the one a JOB
/// node carries about itself.
const JOB_RUN_FORM: &str = "JobRun";
const JOB_FORM: &str = "Job";

/// Post one lineage event, which must be served.
async fn post(router: &MultiServiceRouter, event: &Value) {
    let answered = ok(router, "PostLineageEvent", &json!({ "Event": event.to_string() })).await;
    assert_eq!(
        answered,
        json!({}),
        "PostLineageEvent answers no data, got {answered}"
    );
}

/// Read one lineage node, which must be served.
async fn node(router: &MultiServiceRouter, identifier: &str) -> Value {
    ok(router, "GetLineageNode", &json!({ "Identifier": identifier })).await
}

/// One OpenLineage RUN event: the run and the job it belongs to, the state it reports and the
/// datasets that run read and wrote, each as a `(namespace, name)` pair.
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
        "producer": "https://github.com/OpenLineage/OpenLineage/tree/1.9.0/integration/airflow",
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

/// The member `member` of `body` as text, named in the panic when it is absent.
fn text(case: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {body}"))
        .to_string()
}

/// The ids one side of a node's edges names, in the order the read reports them.
fn neighbors(body: &Value, member: &str) -> Vec<String> {
    body.get(member)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("Id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The content of the form of type `type_name` on `body`, parsed, or `None` when the node
/// carries no such form.
fn form(body: &Value, type_name: &str) -> Option<Value> {
    body.get("FormsOutput")
        .and_then(Value::as_array)?
        .iter()
        .find(|entry| entry.get("TypeName").and_then(Value::as_str) == Some(type_name))
        .and_then(|entry| entry.get("Content"))
        .and_then(Value::as_str)
        .and_then(|content| serde_json::from_str(content).ok())
}

/// One row of the run-state table: the `eventType` an event reports and whether that state
/// says the run has ENDED, which is the side of the run the event's instant is reported as.
struct RunStateCase {
    /// The `eventType`, a member of the OpenLineage run-event vocabulary
    /// (`START | RUNNING | COMPLETE | ABORT | FAIL | OTHER`, from the OpenLineage run-event
    /// schema; the Glue model carries the posted event as one opaque `LineageEvent` string and
    /// enumerates none of it).
    event_type: &'static str,
    /// Whether an event of this state reports the run ending.
    ends_the_run: bool,
}

/// Every run state an event may report, with the side of the run it reports — the whole
/// vocabulary, including the two the issue's own event did not use and the one that names no
/// state of a run at all.
fn run_states() -> Vec<RunStateCase> {
    vec![
        RunStateCase {
            event_type: "START",
            ends_the_run: false,
        },
        RunStateCase {
            event_type: "RUNNING",
            ends_the_run: false,
        },
        RunStateCase {
            event_type: "COMPLETE",
            ends_the_run: true,
        },
        RunStateCase {
            event_type: "ABORT",
            ends_the_run: true,
        },
        RunStateCase {
            event_type: "FAIL",
            ends_the_run: true,
        },
        RunStateCase {
            event_type: "OTHER",
            ends_the_run: false,
        },
    ]
}

/// Every state a run event may report leaves the job and run nodes reporting that state, and
/// the instant the event stated as the instant the run started or ended at.
#[tokio::test]
async fn a_run_event_reports_the_state_it_states_on_the_job_and_the_run() {
    let router = emulator();
    for row in run_states() {
        let event_type = row.event_type;
        let run_id = format!("run-of-{}", event_type.to_lowercase());
        let job_name = format!("job-{}", event_type.to_lowercase());
        let instant = "2024-05-06T07:08:09.123Z";
        post(
            &router,
            &run_event(
                instant,
                event_type,
                &run_id,
                ("etl.ns", &job_name),
                &[("s3.ns", "source")],
                &[("s3.ns", "sink")],
            ),
        )
        .await;

        let job_identifier = format!("etl.ns.{job_name}");
        let run_identifier = format!("{job_identifier}/{run_id}");
        // The run form states the instant the run came to rest, so only a state that reports
        // the run ENDING puts one there — and it states it at whole-second resolution,
        // whatever resolution the event wrote.
        let ended_at = row.ends_the_run.then_some("2024-05-06T07:08:09Z");
        for (kind, identifier, type_name) in [
            ("job", job_identifier.as_str(), JOB_NODE_TYPE),
            ("run", run_identifier.as_str(), JOB_RUN_NODE_TYPE),
        ] {
            let case = format!("{event_type} {kind} node");
            let read = node(&router, identifier).await;
            assert_eq!(
                text(&case, &read, "TypeName"),
                type_name,
                "case {case:?}: expected the node type {type_name}, got {read}"
            );
            let run_form = form(&read, JOB_RUN_FORM).unwrap_or_else(|| {
                panic!("case {case:?}: expected a {JOB_RUN_FORM} form, got {read}")
            });
            assert_eq!(
                run_form.get("status").and_then(Value::as_str),
                Some(event_type),
                "case {case:?}: expected the status {event_type}, got {run_form}"
            );
            assert_eq!(
                run_form
                    .get("job")
                    .and_then(|job| job.get("id"))
                    .and_then(Value::as_str),
                Some(job_identifier.as_str()),
                "case {case:?}: expected the job {job_identifier}, got {run_form}"
            );
            assert_eq!(
                run_form.get("endTime").and_then(Value::as_str),
                ended_at,
                "case {case:?}: expected the endTime {ended_at:?}, got {run_form}"
            );
            assert_eq!(
                run_form
                    .as_object()
                    .map(|form| form.keys().map(String::as_str).collect::<Vec<&str>>())
                    .unwrap_or_default(),
                if ended_at.is_some() {
                    vec!["endTime", "job", "status"]
                } else {
                    vec!["job", "status"]
                },
                "case {case:?}: expected the form to carry only what it describes, got {run_form}"
            );
        }
    }
}

/// A second event about the SAME run moves that one node on — its id, and the id of the job's
/// node, are the ones the first event minted — while a run of the same job under another
/// `runId` is a second run node and becomes the job's latest.
#[tokio::test]
async fn a_further_event_moves_the_run_on_and_a_new_run_becomes_the_latest() {
    let router = emulator();
    let job = ("prod.ns", "nightly-roll-up");
    let job_identifier = "prod.ns.nightly-roll-up";
    post(
        &router,
        &run_event(
            "2024-05-06T07:08:09Z",
            "RUNNING",
            "run-one",
            job,
            &[("s3.ns", "raw")],
            &[],
        ),
    )
    .await;
    let opened_job = node(&router, job_identifier).await;
    let opened_run = node(&router, "prod.ns.nightly-roll-up/run-one").await;

    // The completion of that same run: the same nodes, moved on.
    post(
        &router,
        &run_event(
            "2024-05-06T07:18:09Z",
            "COMPLETE",
            "run-one",
            job,
            &[("s3.ns", "raw")],
            &[("s3.ns", "rolled")],
        ),
    )
    .await;
    let settled_job = node(&router, job_identifier).await;
    let settled_run = node(&router, "prod.ns.nightly-roll-up/run-one").await;
    for (case, opened, settled) in [
        ("job", &opened_job, &settled_job),
        ("run", &opened_run, &settled_run),
    ] {
        assert_eq!(
            text(case, opened, "Id"),
            text(case, settled, "Id"),
            "case {case:?}: expected the node the first event minted, got {settled}"
        );
        let form = form(settled, JOB_RUN_FORM)
            .unwrap_or_else(|| panic!("case {case:?}: expected a {JOB_RUN_FORM} form, got {settled}"));
        assert_eq!(
            form.get("status").and_then(Value::as_str),
            Some("COMPLETE"),
            "case {case:?}: expected the settled state, got {form}"
        );
        assert_eq!(
            form.get("endTime").and_then(Value::as_str),
            Some("2024-05-06T07:18:09Z"),
            "case {case:?}: expected the end the second event stated, got {form}"
        );
    }
    let job_form = form(&settled_job, JOB_FORM)
        .unwrap_or_else(|| panic!("expected a {JOB_FORM} form on the job node, got {settled_job}"));
    assert_eq!(
        job_form.get("latestRunId").and_then(Value::as_str),
        Some("prod.ns.nightly-roll-up/run-one"),
        "expected the job's latest run, got {job_form}"
    );

    // Another run of the same job: a node of its own, and the job's latest.
    post(
        &router,
        &run_event(
            "2024-05-07T07:08:09Z",
            "RUNNING",
            "run-two",
            job,
            &[("s3.ns", "raw")],
            &[],
        ),
    )
    .await;
    let second_run = node(&router, "prod.ns.nightly-roll-up/run-two").await;
    assert_ne!(
        text("second run", &second_run, "Id"),
        text("first run", &settled_run, "Id"),
        "expected a node of its own for a second run, got {second_run}"
    );
    let moved_job = node(&router, job_identifier).await;
    assert_eq!(
        text("job", &moved_job, "Id"),
        text("job", &opened_job, "Id"),
        "expected the job to keep its node across its runs, got {moved_job}"
    );
    let moved_form = form(&moved_job, JOB_FORM)
        .unwrap_or_else(|| panic!("expected a {JOB_FORM} form on the job node, got {moved_job}"));
    assert_eq!(
        moved_form.get("latestRunId").and_then(Value::as_str),
        Some("prod.ns.nightly-roll-up/run-two"),
        "expected the job's latest run to be the second one, got {moved_form}"
    );
    // The first run is still addressable, in the state its own events left it.
    let kept = node(&router, "prod.ns.nightly-roll-up/run-one").await;
    assert_eq!(
        form(&kept, JOB_RUN_FORM)
            .and_then(|form| form.get("status").and_then(Value::as_str).map(str::to_string)),
        Some("COMPLETE".to_string()),
        "expected the earlier run to keep its own state, got {kept}"
    );
}

/// One row of the dataset table: how many datasets an event lists on each side, and what the
/// graph it states therefore is.
struct GraphCase {
    case: &'static str,
    inputs: &'static [(&'static str, &'static str)],
    outputs: &'static [(&'static str, &'static str)],
}

/// The graph a run event states is `dataset -> JOB -> dataset`, for every shape of event: one
/// dataset a side, several, none at all, and one dataset the event lists on BOTH sides.
#[tokio::test]
async fn the_datasets_an_event_lists_are_wired_to_the_job_node() {
    let router = emulator();
    let cases = [
        GraphCase {
            case: "one dataset each side",
            inputs: &[("s3.ns", "orders")],
            outputs: &[("s3.ns", "orders_clean")],
        },
        GraphCase {
            case: "two datasets each side",
            inputs: &[("s3.ns", "orders"), ("s3.ns", "customers")],
            outputs: &[("s3.ns", "joined"), ("redshift.ns", "joined_table")],
        },
        GraphCase {
            case: "nothing read",
            inputs: &[],
            outputs: &[("s3.ns", "generated")],
        },
        GraphCase {
            case: "nothing written",
            inputs: &[("s3.ns", "audited")],
            outputs: &[],
        },
        GraphCase {
            case: "one dataset on both sides",
            inputs: &[("s3.ns", "ledger")],
            outputs: &[("s3.ns", "ledger")],
        },
    ];
    for (row, case) in cases.iter().enumerate() {
        let job_name = format!("graph-job-{row}");
        let job_identifier = format!("etl.ns.{job_name}");
        post(
            &router,
            &run_event(
                "2024-05-06T07:08:09Z",
                "COMPLETE",
                &format!("graph-run-{row}"),
                ("etl.ns", &job_name),
                case.inputs,
                case.outputs,
            ),
        )
        .await;
        let job = node(&router, &job_identifier).await;
        let job_id = text(case.case, &job, "Id");

        for (side, listed, job_side, dataset_side) in [
            ("read", case.inputs, "UpstreamNodes", "DownstreamNodes"),
            ("wrote", case.outputs, "DownstreamNodes", "UpstreamNodes"),
        ] {
            let case = format!("{} ({side})", case.case);
            let mut expected: Vec<String> = Vec::new();
            for (namespace, name) in listed {
                let identifier = format!("{namespace}/{name}");
                let dataset = node(&router, &identifier).await;
                assert_eq!(
                    text(&case, &dataset, "TypeName"),
                    DATASET_NODE_TYPE,
                    "case {case:?}: expected a dataset node for {identifier}, got {dataset}"
                );
                assert_eq!(
                    text(&case, &dataset, "SourceIdentifier"),
                    identifier,
                    "case {case:?}: expected the dataset to be named by the event, got {dataset}"
                );
                assert!(
                    neighbors(&dataset, dataset_side).contains(&job_id),
                    "case {case:?}: expected {identifier} to name the job node {job_id} as its \
                     {dataset_side}, got {dataset}"
                );
                assert!(
                    form(&dataset, JOB_RUN_FORM).is_none(),
                    "case {case:?}: expected no run form on a dataset node, got {dataset}"
                );
                let id = text(&case, &dataset, "Id");
                if !expected.contains(&id) {
                    expected.push(id);
                }
            }
            assert_eq!(
                neighbors(&job, job_side),
                expected,
                "case {case:?}: expected the job's {job_side} to be the datasets it {side}, got {job}"
            );
        }
    }
}

/// A node is addressed by the identifier the events name it by, by the id the catalog minted
/// for it, and — for a run — by the `runId` alone.
#[tokio::test]
async fn a_node_is_addressed_by_every_identifier_the_read_admits() {
    let router = emulator();
    post(
        &router,
        &run_event(
            "2024-05-06T07:08:09Z",
            "COMPLETE",
            "7b0ff5ed-5d7a-4b4e-8b7e-2e3f9a1c6d55",
            ("analytics.ns", "address-job"),
            &[("s3.ns", "in")],
            &[("s3.ns", "out")],
        ),
    )
    .await;
    let run_identifier = "analytics.ns.address-job/7b0ff5ed-5d7a-4b4e-8b7e-2e3f9a1c6d55";
    let by_identifier = node(&router, run_identifier).await;
    let minted = text("run", &by_identifier, "Id");
    for (case, identifier) in [
        ("the minted id", minted.as_str()),
        ("the runId alone", "7b0ff5ed-5d7a-4b4e-8b7e-2e3f9a1c6d55"),
    ] {
        let read = node(&router, identifier).await;
        assert_eq!(
            read, by_identifier,
            "case {case:?}: expected the same node as its source identifier reaches, got {read}"
        );
    }
    assert!(
        minted.len() <= 36 && !minted.is_empty(),
        "expected a LineageNodeId inside the modelled length 1..36, got {minted:?}"
    );
}

/// A DATASET event contributes the dataset's node alone: "Supported event types are run events
/// and dataset events" (`PostLineageEventRequest$Event`), and such an event names no run, so
/// the node it contributes carries no run form and no edge.
#[tokio::test]
async fn a_dataset_event_contributes_the_dataset_alone() {
    let router = emulator();
    post(
        &router,
        &json!({
            "eventTime": "2024-05-06T07:08:09Z",
            "producer": "https://github.com/OpenLineage/OpenLineage",
            "schemaURL": "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/DatasetEvent",
            "dataset": { "namespace": "s3.ns", "name": "standalone" },
        }),
    )
    .await;
    let read = node(&router, "s3.ns/standalone").await;
    assert_eq!(
        text("dataset event", &read, "TypeName"),
        DATASET_NODE_TYPE,
        "expected a dataset node, got {read}"
    );
    assert_eq!(
        text("dataset event", &read, "Name"),
        "standalone",
        "expected the name the event gave the dataset, got {read}"
    );
    assert_eq!(
        neighbors(&read, "UpstreamNodes"),
        Vec::<String>::new(),
        "expected no upstream on a dataset nothing has written, got {read}"
    );
    assert_eq!(
        neighbors(&read, "DownstreamNodes"),
        Vec::<String>::new(),
        "expected no downstream on a dataset nothing has read, got {read}"
    );
}

/// An event that states no namespace names its nodes by the name alone, which is all the
/// event gave them.
#[tokio::test]
async fn an_event_without_a_namespace_names_its_nodes_by_name_alone() {
    let router = emulator();
    post(
        &router,
        &json!({
            "eventTime": "2024-05-06T07:08:09Z",
            "eventType": "COMPLETE",
            "producer": "https://github.com/OpenLineage/OpenLineage",
            "schemaURL": "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/RunEvent",
            "run": { "runId": "bare-run" },
            "job": { "name": "bare-job" },
            "inputs": [{ "name": "bare-input" }],
            "outputs": [],
        }),
    )
    .await;
    for (case, identifier, type_name) in [
        ("job", "bare-job", JOB_NODE_TYPE),
        ("run", "bare-job/bare-run", JOB_RUN_NODE_TYPE),
        ("dataset", "bare-input", DATASET_NODE_TYPE),
    ] {
        let read = node(&router, identifier).await;
        assert_eq!(
            text(case, &read, "SourceIdentifier"),
            identifier,
            "case {case:?}: expected the node to be named by the name alone, got {read}"
        );
        assert_eq!(
            text(case, &read, "TypeName"),
            type_name,
            "case {case:?}: expected the node type {type_name}, got {read}"
        );
    }
}

/// An event states its own instant, and whatever that instant is the node reports it: the
/// rows span a sub-second instant, a whole second, an instant stated at an offset from UTC and
/// one BEFORE the epoch, which a producer whose clock is behind states. The run form states
/// that same instant at whole-second UTC resolution, whichever way the event wrote it.
#[tokio::test]
async fn a_node_reports_the_instant_the_event_states() {
    let router = emulator();
    let cases = [
        ("sub-second UTC", "2024-05-06T07:08:09.123Z"),
        ("a whole second", "2024-05-06T07:08:09Z"),
        ("an offset from UTC", "2024-05-06T09:08:09+02:00"),
        ("before the epoch", "1969-12-31T23:59:59.500Z"),
    ];
    for (row, (case, instant)) in cases.iter().enumerate() {
        let job_name = format!("instant-job-{row}");
        post(
            &router,
            &run_event(
                instant,
                "COMPLETE",
                &format!("instant-run-{row}"),
                ("etl.ns", &job_name),
                &[],
                &[("s3.ns", "written")],
            ),
        )
        .await;
        let read = node(&router, &format!("etl.ns.{job_name}")).await;
        let reported = read
            .get("EventTimestamp")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: expected an EventTimestamp, got {read}"));
        let run_form = form(&read, JOB_RUN_FORM)
            .unwrap_or_else(|| panic!("case {case:?}: expected a {JOB_RUN_FORM} form, got {read}"));
        // The same moment the event stated, rendered as the form renders one: UTC, whole
        // seconds, however the producer wrote it.
        let stated = match *case {
            "before the epoch" => "1969-12-31T23:59:59Z",
            _ => "2024-05-06T07:08:09Z",
        };
        assert_eq!(
            run_form.get("endTime").and_then(Value::as_str),
            Some(stated),
            "case {case:?}: expected the instant at whole-second UTC, got {run_form}"
        );
        // The same instant on the wire, as the seconds since the epoch an awsJson timestamp
        // is carried as — negative for an instant before it.
        let expected = match *case {
            "sub-second UTC" => 1_714_979_289.123,
            "a whole second" | "an offset from UTC" => 1_714_979_289.0,
            _ => -0.5,
        };
        assert!(
            (reported - expected).abs() < 0.001,
            "case {case:?}: expected the EventTimestamp {expected}, got {reported}"
        );
    }
}

/// A payload this surface cannot read as one of the event kinds it serves is refused with the
/// modelled `InvalidInputException`, in the sentence its failure calls for, and nothing is
/// recorded for it.
///
/// The rows differ along how a payload fails: it is no document at all, no event document, an
/// event with a member EVERY event states left out, an event of a kind this surface serves
/// with a member of that kind left out or malformed, or a complete event of ANOTHER kind.
#[tokio::test]
async fn a_payload_that_is_no_open_lineage_event_is_refused() {
    let router = emulator();
    // The sentence every payload this surface cannot read as an event is refused with.
    const MISSING_FIELDS: &str = "Event contains invalid or missing required fields";
    // What every event states beside the two the kind decides, so a row can leave exactly one
    // of them out.
    const PRODUCER: &str = "https://github.com/OpenLineage/OpenLineage";
    const SCHEMA_URL: &str = "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/RunEvent";
    let refused = [
        (
            "not JSON at all",
            "this is not a document".to_string(),
            MISSING_FIELDS,
        ),
        ("a JSON scalar", json!("event").to_string(), MISSING_FIELDS),
        (
            "a document naming no event at all",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "producer": PRODUCER,
                "schemaURL": SCHEMA_URL,
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "no instant",
            json!({
                "eventType": "COMPLETE",
                "producer": PRODUCER,
                "schemaURL": SCHEMA_URL,
                "run": { "runId": "r" },
                "job": { "name": "j" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "an instant no date-time can be read from",
            json!({
                "eventTime": "yesterday",
                "producer": PRODUCER,
                "schemaURL": SCHEMA_URL,
                "run": { "runId": "r" },
                "job": { "name": "j" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "no producer",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "eventType": "COMPLETE",
                "schemaURL": SCHEMA_URL,
                "run": { "runId": "r" },
                "job": { "name": "j" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "no schemaURL",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "eventType": "COMPLETE",
                "producer": PRODUCER,
                "run": { "runId": "r" },
                "job": { "name": "j" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "a run event naming no run id",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "producer": PRODUCER,
                "schemaURL": SCHEMA_URL,
                "run": {},
                "job": { "name": "j" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "a run event naming no job",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "producer": PRODUCER,
                "schemaURL": SCHEMA_URL,
                "run": { "runId": "r" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "a dataset event naming nothing",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "producer": PRODUCER,
                "schemaURL": SCHEMA_URL,
                "dataset": { "name": "" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "a job event, which reports neither a run nor a dataset",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "producer": PRODUCER,
                "schemaURL": SCHEMA_URL,
                "job": { "name": "j" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
        (
            "a job event naming its namespace too",
            json!({
                "eventTime": "2024-05-06T07:08:09Z",
                "producer": "https://github.com/OpenLineage/OpenLineage",
                "schemaURL": "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/JobEvent",
                "job": { "namespace": "etl.ns", "name": "j" },
            })
            .to_string(),
            MISSING_FIELDS,
        ),
    ];
    for (case, payload, expected) in refused {
        let (status, body) = call(&router, "PostLineageEvent", &json!({ "Event": payload })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled client refusal, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case:?}: expected the error Glue models for an input it cannot read, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the sentence this failure is refused with, got {body}"
        );
    }
    // Nothing the refusals named reached the graph.
    for identifier in ["j", "j/r", ""] {
        let (status, body) = call(
            &router,
            "GetLineageNode",
            &json!({ "Identifier": identifier }),
        )
        .await;
        assert_eq!(
            status, 400,
            "expected a refused payload to have contributed no node for {identifier:?}, got \
             {status} {body}"
        );
    }
}

/// An identifier this catalog holds no lineage node under is refused with the modelled
/// `EntityNotFoundException`, whose message is empty: the lineage surface words no sentence
/// for a node it holds nothing under, and echoes no identifier back.
#[tokio::test]
async fn an_identifier_that_reaches_no_node_is_refused() {
    let router = emulator();
    post(
        &router,
        &run_event(
            "2024-05-06T07:08:09Z",
            "COMPLETE",
            "known-run",
            ("etl.ns", "known-job"),
            &[("s3.ns", "known")],
            &[],
        ),
    )
    .await;
    for case in [
        "etl.ns.unknown-job",
        "etl.ns.known-job/other-run",
        "s3.ns/unknown",
        // The job's name alone: a job is named by its namespace and its name together.
        "known-job",
        // A dataset's name alone: unique only inside the namespace the event stated.
        "known",
    ] {
        let (status, body) = call(&router, "GetLineageNode", &json!({ "Identifier": case })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled miss, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "EntityNotFoundException",
            "case {case:?}: expected the error Glue models for an entity it does not hold, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "",
            "case {case:?}: expected the miss to carry the error class and no text, got {body}"
        );
    }
}

/// An event whose `eventType` states a value outside the run-state vocabulary is refused
/// naming THAT member and listing the values it admits, rather than with the one sentence a
/// payload that is no event document at all is refused with — and contributes nothing.
///
/// The refused rows differ along how the stated value misses the vocabulary: a word of another
/// vocabulary, a prefix and an extension of a legal value, the empty value, a value of another
/// JSON type, and a dataset event stating one. The accepted rows are the vocabulary itself,
/// written out from the OpenLineage run-event schema (`eventType`:
/// `START | RUNNING | COMPLETE | ABORT | FAIL | OTHER`; the Glue model carries the posted event
/// as one opaque `LineageEvent` string and enumerates none of it).
#[tokio::test]
async fn an_event_type_outside_the_vocabulary_is_refused_naming_the_member() {
    let router = emulator();
    // The sentence AWS refuses a value outside that vocabulary with: the member and the
    // values it admits.
    const INVALID_EVENT_TYPE: &str =
        "Invalid eventType; must be one of START, RUNNING, COMPLETE, ABORT, FAIL, OTHER";
    const PRODUCER: &str = "https://github.com/OpenLineage/OpenLineage";
    const SCHEMA_URL: &str = "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/RunEvent";
    // A complete run event but for the `eventType`, which is whatever the row states.
    let event_with = |event_type: Value, run_id: &str| {
        json!({
            "eventTime": "2024-05-06T07:08:09Z",
            "eventType": event_type,
            "producer": PRODUCER,
            "schemaURL": SCHEMA_URL,
            "run": { "runId": run_id },
            "job": { "namespace": "etl.ns", "name": "vocabulary-job" },
            "inputs": datasets(&[("s3.ns", "vocabulary-input")]),
            "outputs": datasets(&[]),
        })
        .to_string()
    };
    let refused = [
        ("a word of another vocabulary", json!("FINISHED")),
        ("a state of another run engine", json!("SUCCEEDED")),
        ("a prefix of a legal value", json!("COMPLET")),
        ("an extension of a legal value", json!("COMPLETED")),
        ("the empty value", json!("")),
        ("a value padded with spaces", json!(" COMPLETE ")),
        ("a value of another JSON type", json!(7)),
        ("a value that is an object", json!({ "state": "COMPLETE" })),
    ];
    for (case, event_type) in refused {
        let payload = event_with(event_type, "vocabulary-run");
        let (status, body) = call(&router, "PostLineageEvent", &json!({ "Event": payload })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled client refusal, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case:?}: expected the error Glue models for an input it cannot read, got {body}"
        );
        assert_eq!(
            error_message(&body),
            INVALID_EVENT_TYPE,
            "case {case:?}: expected the refusal to name the member and its values, got {body}"
        );
    }
    // A DATASET event stating one is judged by the same requirement: the member is the member
    // wherever it is stated.
    let dataset_payload = json!({
        "eventTime": "2024-05-06T07:08:09Z",
        "eventType": "FINISHED",
        "producer": PRODUCER,
        "schemaURL": "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/DatasetEvent",
        "dataset": { "namespace": "s3.ns", "name": "vocabulary-dataset" },
    })
    .to_string();
    let (status, body) = call(
        &router,
        "PostLineageEvent",
        &json!({ "Event": dataset_payload }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a dataset event stating a value outside the vocabulary: expected the modelled client \
         refusal, got {status} {body}"
    );
    assert_eq!(
        error_message(&body),
        INVALID_EVENT_TYPE,
        "a dataset event stating a value outside the vocabulary: expected the refusal to name \
         the member and its values, got {body}"
    );
    // Nothing a refusal named reached the graph.
    for identifier in [
        "etl.ns.vocabulary-job",
        "vocabulary-run",
        "s3.ns/vocabulary-input",
        "s3.ns/vocabulary-dataset",
    ] {
        let (status, body) = call(
            &router,
            "GetLineageNode",
            &json!({ "Identifier": identifier }),
        )
        .await;
        assert_eq!(
            status, 400,
            "expected a refused event to have contributed no node for {identifier:?}, got \
             {status} {body}"
        );
    }
    // Every value the vocabulary admits is served, so the refusal above is the boundary of the
    // set rather than a check that rejects run states at large.
    for (row, accepted) in ["START", "RUNNING", "COMPLETE", "ABORT", "FAIL", "OTHER"]
        .into_iter()
        .enumerate()
    {
        let payload = event_with(json!(accepted), &format!("served-run-{row}"));
        let (status, body) = call(&router, "PostLineageEvent", &json!({ "Event": payload })).await;
        assert_eq!(
            status, 200,
            "case {accepted:?}: expected the posted event to be served, got {status} {body}"
        );
    }
}
