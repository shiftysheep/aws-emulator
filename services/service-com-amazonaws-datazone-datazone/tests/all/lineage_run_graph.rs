// SPDX-License-Identifier: CC0-1.0

//! How a processed OpenLineage run event WIRES the nodes it contributes, and what a second
//! event about the SAME run does to the node that run stands for.
//!
//! The rules under test:
//!
//! 1. The graph an event states runs `dataset -> job RUN -> dataset`: a dataset the run wrote
//!    names that RUN as its upstream node — `amazon.datazone.JobRunLineageNodeType`, whose
//!    alternate id is the job's dotted identifier, then `/`, then the `runId` — and that run
//!    names the datasets the event listed as read as its own upstream; a dataset the run read
//!    names the run downstream of itself. The JOB node is not the dataset's neighbour: it
//!    stands above its runs, reporting the same two sides at job granularity — so a WALK
//!    upstream from a written dataset reaches the run and then what that run read, and
//!    reaches the job on no hop of that path.
//! 2. A run is ONE execution, named by the `runId` its events repeat, so a later event about
//!    that same run moves the node it already has — its history still holds exactly one node,
//!    whose `JobRunForm` reports the latest `OpenLineageRunState` — while another `runId` of
//!    the same job is another run and another node.
//!
//! The rows differ along what the rules generalise over: how many datasets the event lists on
//! each side, whether the OpenLineage namespaces carry separators of their own, whether the
//! event states a namespace at all, and which `OpenLineageRunState` it reports.
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A GENEROUS deadline for the graph the clock owes a posted event: far longer than the spans
/// the service gives the steps of processing one, so a loaded host still reaches it. The wait
/// is for the CONDITION; this only bounds how long it is looked for.
const GRAPH_DEADLINE: Duration = Duration::from_secs(90);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The node types the service gives the nodes a run event contributes.
const DATASET_NODE_TYPE: &str = "amazon.datazone.DatasetLineageNodeType";
const JOB_NODE_TYPE: &str = "amazon.datazone.JobLineageNodeType";
const JOB_RUN_NODE_TYPE: &str = "amazon.datazone.JobRunLineageNodeType";

/// The form a run node carries, and the type it is an instance of.
const JOB_RUN_FORM_NAME: &str = "JobRunForm";

fn events_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/lineage/events")
}

fn node_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}",
        urlencode(identifier)
    )
}

fn history_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}/history",
        urlencode(identifier)
    )
}

/// One OpenLineage name: the namespace it is unique in, when the event states one, and the
/// name.
#[derive(Clone, Copy)]
struct Named {
    namespace: Option<&'static str>,
    name: &'static str,
}

impl Named {
    fn stated(self) -> Value {
        match self.namespace {
            Some(namespace) => json!({ "namespace": namespace, "name": self.name }),
            None => json!({ "name": self.name }),
        }
    }

    /// The identifier of the node this name contributes as a DATASET: namespace and name
    /// joined with `/`.
    fn dataset_identifier(self) -> String {
        self.joined('/')
    }

    /// And as a JOB: the same two parts joined with `.`.
    fn job_identifier(self) -> String {
        self.joined('.')
    }

    /// The identifier of the node ONE RUN of this job contributes: the job's own identifier,
    /// then `/`, then the `runId`.
    fn run_identifier(self, run_id: &str) -> String {
        format!("{}/{run_id}", self.job_identifier())
    }

    fn joined(self, separator: char) -> String {
        match self.namespace {
            Some(namespace) => format!("{namespace}{separator}{}", self.name),
            None => self.name.to_string(),
        }
    }
}

/// One row: an event naming a job, one run of it, and the datasets that run read and wrote.
///
/// Each row names datasets of its own and states an instant of its own, so the rows cannot
/// touch one another's nodes.
struct Row {
    case: &'static str,
    state: &'static str,
    event_time: &'static str,
    job: Named,
    run_id: &'static str,
    inputs: Vec<Named>,
    outputs: Vec<Named>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one dataset read and one written",
            state: "COMPLETE",
            event_time: "2026-05-06T07:08:09Z",
            job: Named {
                namespace: Some("etl"),
                name: "nightly-copy",
            },
            run_id: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
            inputs: vec![Named {
                namespace: Some("raw"),
                name: "orders_raw",
            }],
            outputs: vec![Named {
                namespace: Some("curated"),
                name: "orders_clean",
            }],
        },
        Row {
            case: "two datasets read and one written",
            state: "COMPLETE",
            event_time: "2026-05-06T08:08:09Z",
            job: Named {
                namespace: Some("etl"),
                name: "join-two",
            },
            run_id: "2b3c4d5e-6f70-4b8c-9d0e-1f2a3b4c5d6e",
            inputs: vec![
                Named {
                    namespace: Some("raw"),
                    name: "invoices_raw",
                },
                Named {
                    namespace: Some("raw"),
                    name: "customers_raw",
                },
            ],
            outputs: vec![Named {
                namespace: Some("curated"),
                name: "orders_enriched",
            }],
        },
        Row {
            case: "one dataset read and two written, in namespaces carrying slashes",
            state: "OTHER",
            event_time: "2026-05-06T09:08:09Z",
            job: Named {
                namespace: Some("s3://pipeline-bucket/prefix"),
                name: "fan-out",
            },
            run_id: "3c4d5e6f-7081-4c9d-8e1f-2a3b4c5d6e7f",
            inputs: vec![Named {
                namespace: Some("s3://pipeline-bucket/prefix"),
                name: "landing",
            }],
            outputs: vec![
                Named {
                    namespace: Some("s3://pipeline-bucket/prefix"),
                    name: "staged_a",
                },
                Named {
                    namespace: Some("s3://pipeline-bucket/prefix"),
                    name: "staged_b",
                },
            ],
        },
        Row {
            case: "an event stating no namespace at all",
            state: "COMPLETE",
            event_time: "2026-05-06T10:08:09Z",
            job: Named {
                namespace: None,
                name: "standalone-job",
            },
            run_id: "4d5e6f70-8192-4d8e-9f2a-3b4c5d6e7f80",
            inputs: vec![Named {
                namespace: None,
                name: "standalone-feed",
            }],
            outputs: vec![Named {
                namespace: None,
                name: "standalone-report",
            }],
        },
    ]
}

/// One OpenLineage run event, as a producer sends it.
fn run_event(
    state: &str,
    job: Named,
    run_id: &str,
    inputs: &[Named],
    outputs: &[Named],
    event_time: &str,
) -> Vec<u8> {
    let event = json!({
        "eventTime": event_time,
        "producer": "https://github.com/OpenLineage/OpenLineage/tree/1.9.0/integration/airflow",
        "schemaURL": "https://openlineage.io/spec/1-0-5/OpenLineage.json#/definitions/RunEvent",
        "eventType": state,
        "run": { "runId": run_id },
        "job": job.stated(),
        "inputs": inputs.iter().map(|name| name.stated()).collect::<Vec<Value>>(),
        "outputs": outputs.iter().map(|name| name.stated()).collect::<Vec<Value>>(),
    });
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

async fn post_event(dz: &Emulator, domain: &str, case: &str, payload: &[u8]) {
    let posted = dz
        .call_payload("POST", &events_path(domain), payload, &[])
        .await;
    assert_eq!(
        posted.status, 200,
        "case {case:?}: posting the run event: expected 200, got {} {:?}",
        posted.status, posted.body
    );
}

/// A member of a reported node or form, as a string.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "<absent>".to_string())
}

/// The ids one side of a read node's edges names.
fn references(read: &Answer, member_name: &str) -> Vec<String> {
    read.body
        .get(member_name)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|reference| member(reference, "id"))
        .collect()
}

/// Look again until a read of `identifier` is served, or a generous deadline passes: the
/// graph is built by the CLOCK, so the wait is for that condition and never for a fixed time.
async fn await_node(dz: &Emulator, domain: &str, case: &str, identifier: &str) -> Answer {
    let started = Instant::now();
    loop {
        let read = dz.call("GET", &node_path(domain, identifier), None).await;
        if read.status == 200 {
            return read;
        }
        assert!(
            started.elapsed() < GRAPH_DEADLINE,
            "case {case:?}: node {identifier:?} never came into being: last answer {} {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE 1: the dataset a run wrote names that RUN upstream of itself, the run names the
/// datasets it read, and the dataset it read names the run downstream of itself — so a client
/// walking upstream from a dataset reaches the execution that produced it and, one hop on,
/// what that execution consumed.
#[tokio::test]
async fn an_output_dataset_names_the_run_that_wrote_it_and_the_run_names_what_it_read() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage run graph edges").await;

    for row in rows() {
        post_event(
            &dz,
            &domain,
            row.case,
            &run_event(
                row.state,
                row.job,
                row.run_id,
                &row.inputs,
                &row.outputs,
                row.event_time,
            ),
        )
        .await;
    }

    for row in rows() {
        let case = row.case;
        let run_node_identifier = row.job.run_identifier(row.run_id);
        let run_read = await_node(&dz, &domain, case, &run_node_identifier).await;
        assert_eq!(
            (run_read.s("typeName"), run_read.s("sourceIdentifier")),
            (JOB_RUN_NODE_TYPE.to_string(), run_node_identifier.clone()),
            "case {case:?}: expected the run node the event contributed, got {:?}",
            run_read.body
        );
        let run_id_of_node = run_read.s("id");

        // The ids of the datasets the event listed, read off their own nodes.
        let mut input_ids: Vec<String> = Vec::new();
        for input in &row.inputs {
            let read = await_node(&dz, &domain, case, &input.dataset_identifier()).await;
            assert_eq!(
                read.s("typeName"),
                DATASET_NODE_TYPE,
                "case {case:?}: expected a dataset node, got {:?}",
                read.body
            );
            // The dataset the run READ names that run downstream of itself, and nothing
            // upstream of it: nothing in this domain produced it.
            assert_eq!(
                (
                    references(&read, "downstreamNodes"),
                    references(&read, "upstreamNodes"),
                ),
                (vec![run_id_of_node.clone()], Vec::new()),
                "case {case:?}: the dataset the run read must name the run downstream of \
                 itself, got {:?}",
                read.body
            );
            input_ids.push(read.s("id"));
        }

        // Every dataset the run WROTE names exactly that run upstream of itself — never the
        // job, which is not on the path between the datasets.
        for output in &row.outputs {
            let read = await_node(&dz, &domain, case, &output.dataset_identifier()).await;
            assert_eq!(
                (read.s("typeName"), references(&read, "upstreamNodes")),
                (
                    DATASET_NODE_TYPE.to_string(),
                    vec![run_id_of_node.clone()]
                ),
                "case {case:?}: the dataset the run wrote must name that run as its one \
                 upstream node, got {:?}",
                read.body
            );
            // Which is to say: following that one edge reaches the RUN, by the identifier
            // AWS publishes a run under.
            let upstream = dz
                .call("GET", &node_path(&domain, &read.s("id")), None)
                .await;
            let hop = references(&upstream, "upstreamNodes");
            assert_eq!(hop, vec![run_id_of_node.clone()], "case {case:?}: {hop:?}");
            let reached = dz
                .call("GET", &node_path(&domain, &run_id_of_node), None)
                .await;
            assert_eq!(
                (reached.s("typeName"), reached.s("sourceIdentifier")),
                (JOB_RUN_NODE_TYPE.to_string(), run_node_identifier.clone()),
                "case {case:?}: the node upstream of the written dataset must be the run, \
                 got {:?}",
                reached.body
            );
        }

        // And the run's own upstream is the datasets that execution read.
        let mut expected_inputs = input_ids.clone();
        expected_inputs.sort();
        let mut reported_inputs = references(&run_read, "upstreamNodes");
        reported_inputs.sort();
        assert_eq!(
            reported_inputs, expected_inputs,
            "case {case:?}: the run must name the datasets it read, got {:?}",
            run_read.body
        );

        // The JOB node stands above the run: it is reachable by its own identifier and
        // carries the dotted alternate id, and it is NOT what a written dataset named.
        let job_read = await_node(&dz, &domain, case, &row.job.job_identifier()).await;
        assert_eq!(
            (job_read.s("typeName"), job_read.s("sourceIdentifier")),
            (JOB_NODE_TYPE.to_string(), row.job.job_identifier()),
            "case {case:?}: expected the job node, got {:?}",
            job_read.body
        );
        assert_ne!(
            job_read.s("id"),
            run_id_of_node,
            "case {case:?}: the job and the run of it are two nodes"
        );
        for output in &row.outputs {
            let read = await_node(&dz, &domain, case, &output.dataset_identifier()).await;
            assert!(
                !references(&read, "upstreamNodes").contains(&job_read.s("id")),
                "case {case:?}: the job must not be the written dataset's upstream node, \
                 got {:?}",
                read.body
            );
        }
    }
}

/// How many hops the upstream WALK below follows.
///
/// The dataset-to-dataset path one run event states is two hops long
/// (`dataset -> run -> dataset`), so a walk given one hop more than that reaches everything
/// the event wired above a written dataset and still has a hop left over to show the walk is
/// finished.
const MAX_UPSTREAM_HOPS: usize = 3;

/// Every node reached by following `upstreamNodes` from `start`, as its `sourceIdentifier`
/// and `typeName`.
///
/// Sorted, so what the walk reaches does not depend on the order one node happens to list its
/// neighbours in, and each node is visited once however many ways it is reachable.
async fn walk_upstream(
    dz: &Emulator,
    domain: &str,
    case: &str,
    start: &Answer,
) -> Vec<(String, String)> {
    let mut frontier: Vec<String> = references(start, "upstreamNodes");
    let mut seen: Vec<String> = Vec::new();
    let mut reached: Vec<(String, String)> = Vec::new();
    for _ in 0..MAX_UPSTREAM_HOPS {
        let mut next: Vec<String> = Vec::new();
        for id in std::mem::take(&mut frontier) {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id.clone());
            let read = await_node(dz, domain, case, &id).await;
            reached.push((read.s("sourceIdentifier"), read.s("typeName")));
            next.extend(references(&read, "upstreamNodes"));
        }
        frontier = next;
    }
    assert!(
        frontier.iter().all(|id| seen.contains(id)),
        "case {case:?}: the walk upstream reached further than {MAX_UPSTREAM_HOPS} hops, \
         still to visit {frontier:?}"
    );
    reached.sort();
    reached
}

/// RULE 1, WALKED: following `upstreamNodes` from a dataset the run wrote reaches the RUN that
/// produced it and, one hop on, the datasets that run read — and nothing else, so the JOB node
/// is on no hop of the dataset-to-dataset path and a client doing impact analysis recovers
/// which execution produced the data.
#[tokio::test]
async fn walking_upstream_from_a_written_dataset_reaches_the_run_then_what_it_read() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage upstream walk").await;

    for row in rows() {
        post_event(
            &dz,
            &domain,
            row.case,
            &run_event(
                row.state,
                row.job,
                row.run_id,
                &row.inputs,
                &row.outputs,
                row.event_time,
            ),
        )
        .await;
    }

    for row in rows() {
        let case = row.case;
        // What the walk must reach: the run the event reported, by the identifier a run is
        // published under, then every dataset that run read.
        let mut want: Vec<(String, String)> = vec![(
            row.job.run_identifier(row.run_id),
            JOB_RUN_NODE_TYPE.to_string(),
        )];
        for input in &row.inputs {
            want.push((input.dataset_identifier(), DATASET_NODE_TYPE.to_string()));
        }
        want.sort();

        for output in &row.outputs {
            let start = await_node(&dz, &domain, case, &output.dataset_identifier()).await;
            let reached = walk_upstream(&dz, &domain, case, &start).await;
            assert_eq!(
                reached, want,
                "case {case:?}: walking upstream from {:?} reached {reached:?}, expected {want:?}",
                output.dataset_identifier()
            );
            // The job the run belongs to is a node of its own, addressable by its own dotted
            // identifier — it is just not one of the nodes the walk above reaches.
            let job_read = await_node(&dz, &domain, case, &row.job.job_identifier()).await;
            assert!(
                !reached.contains(&(row.job.job_identifier(), JOB_NODE_TYPE.to_string()))
                    && job_read.s("typeName") == JOB_NODE_TYPE,
                "case {case:?}: the job must stand above its runs, not on the path between \
                 the datasets, got {reached:?} and {:?}",
                job_read.body
            );
        }
    }
}

/// The states a run moves through in this suite's second rule, each reported by an event of
/// its own about the SAME run.
const RUN_REPORTS: [(&str, &str); 3] = [
    ("START", "2026-05-06T07:08:09Z"),
    ("RUNNING", "2026-05-06T07:18:09Z"),
    ("ABORT", "2026-05-06T07:28:09Z"),
];

/// RULE 2: every event about one `runId` moves the node that run already has — its history
/// holds exactly one node, reporting the latest state — while another `runId` of the same job
/// is a node of its own.
#[tokio::test]
async fn every_event_about_one_run_moves_the_one_node_that_run_has() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage run state moves").await;
    let job = Named {
        namespace: Some("sim-batch"),
        name: "hourly-rollup",
    };
    let run_id = "5e6f7081-92a3-4e9f-8a3b-4c5d6e7f8091";
    let other_run_id = "6f708192-a3b4-4f80-9b4c-5d6e7f809102";
    let input = Named {
        namespace: Some("raw"),
        name: "events",
    };
    let output = Named {
        namespace: Some("curated"),
        name: "hourly",
    };
    let identifier = job.run_identifier(run_id);

    let mut node_ids: Vec<String> = Vec::new();
    for (state, event_time) in RUN_REPORTS {
        post_event(
            &dz,
            &domain,
            state,
            &run_event(
                state,
                job,
                run_id,
                std::slice::from_ref(&input),
                std::slice::from_ref(&output),
                event_time,
            ),
        )
        .await;

        // Look again until the node reports the state this event stated: the graph is built
        // by the clock, so the wait is for that condition.
        let started = Instant::now();
        let forms = loop {
            let read = dz.call("GET", &node_path(&domain, &identifier), None).await;
            let forms = read
                .body
                .get("formsOutput")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let reports_state = forms.iter().any(|form| {
                member(form, "content").contains(&format!("\"status\":\"{state}\""))
            });
            if read.status == 200 && reports_state {
                node_ids.push(read.s("id"));
                break forms;
            }
            assert!(
                started.elapsed() < GRAPH_DEADLINE,
                "case {state:?}: the run never reported that state: last answer {} {:?}",
                read.status,
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };

        // The form the run node carries reports the run as this event left it: the state,
        // the alternate id the node is addressed by, and the job the run is one execution of.
        let content: Value = forms
            .first()
            .map(|form| member(form, "content"))
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or(Value::Null);
        assert_eq!(
            (
                forms.len(),
                member(forms.first().unwrap_or(&Value::Null), "formName"),
                content,
            ),
            (
                1,
                JOB_RUN_FORM_NAME.to_string(),
                json!({
                    "jobRunId": run_id,
                    "status": state,
                    "jobRunSourceIdentifier": identifier,
                    "job": { "id": job.job_identifier() },
                }),
            ),
            "case {state:?}: expected the run's own form, got {forms:?}"
        );

        // However many events have reported this run, its history holds exactly one node.
        let history = dz
            .call("GET", &history_path(&domain, &identifier), None)
            .await;
        let ids: Vec<String> = history
            .body
            .get("nodes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|node| member(node, "id"))
            .collect();
        assert_eq!(
            ids,
            vec![node_ids[0].clone()],
            "case {state:?}: the run must still be the one node its first event created, \
             got {:?}",
            history.body
        );
    }
    assert!(
        node_ids.windows(2).all(|pair| pair[0] == pair[1]),
        "every event about one run must move the same node, got {node_ids:?}"
    );

    // ANOTHER run of the same job is another run: its own node, with its own identifier and
    // its own state, beside the first.
    post_event(
        &dz,
        &domain,
        "the other run",
        &run_event(
            "START",
            job,
            other_run_id,
            std::slice::from_ref(&input),
            std::slice::from_ref(&output),
            "2026-05-06T07:38:09Z",
        ),
    )
    .await;
    let other = await_node(
        &dz,
        &domain,
        "the other run",
        &job.run_identifier(other_run_id),
    )
    .await;
    assert_eq!(
        (other.s("typeName"), other.s("sourceIdentifier")),
        (
            JOB_RUN_NODE_TYPE.to_string(),
            job.run_identifier(other_run_id)
        ),
        "the other run must be its own node, got {:?}",
        other.body
    );
    assert_ne!(
        other.s("id"),
        node_ids[0],
        "two runs of one job must be two nodes"
    );
}
