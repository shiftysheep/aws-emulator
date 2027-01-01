// SPDX-License-Identifier: CC0-1.0

//! What an array job has DELIVERED at the instant its parent reports a terminal status — the one
//! read a client that waited on the parent makes next.
//!
//! The RULE under test: **an array submit expands into one child per index of
//! `ArrayProperties$size`, each child is its own container execution carrying its own index, and
//! an entry in `dependsOn` whose type is `SEQUENTIAL` orders those children one at a time in
//! ascending index order whatever capacity is free — so by the instant the PARENT reports a
//! terminal `JobStatus`, every child has reported its own `arrayProperties.index`, the exit status
//! of its own run and its own log stream, the parent's `statusSummary` counts them, and the
//! children's log group ALREADY holds exactly one stream per child with exactly the lines that
//! child's container printed: nothing of the output arrives after the status that says the work is
//! over.**
//!
//! Why the completeness at that instant is the rule and not an implementation detail: a container's
//! output is delivered by its log driver as the program writes it, and a job reaches a terminal
//! status only once its container has exited (`JobDetail$stoppedAt` is "the Unix timestamp … when
//! the job was stopped (when the job transitioned from the `RUNNING` state to a terminal state)"),
//! so the lines cannot still be in flight when the status is there. CloudWatch Logs publishes no
//! "this stream is complete" signal, so the terminal status of the job that wrote it is the ONLY
//! completeness signal a client has: a client that polls the parent and then reads the group once
//! — the shape every waiter on an array job has, from a poller to a `.sync` task — reads a
//! truncated array if any line lands later, and a client that cannot trust the status has to fall
//! back on reading the whole group over and over until the view stops changing, which costs it one
//! more round of its own cadence per line that lags.
//!
//! `SubmitJob$arrayProperties` ("if you specify array properties for a job, it becomes an array
//! job") with `ArrayProperties$size` ("the size of the array job"); `SubmitJob$dependsOn`: "you
//! can specify a `SEQUENTIAL` type dependency without specifying a job ID for array jobs so that
//! each child array job completes sequentially, starting at index 0" — so the ordering is the
//! DEPENDENCY's, which is why the compute environment the rows run on offers far more vCPUs than
//! the children of any row ask for together. `ArrayPropertiesDetail$index` is "the job index
//! within the array that's associated with this job … returned for array job children",
//! `$statusSummary` is "a summary of the number of array job children in each available job status
//! … returned for parent array jobs", `ContainerDetail$exitCode` is "the exit code returned upon
//! completion" and `$logStreamName` is "the name of the Amazon CloudWatch Logs log stream that's
//! associated with the container".
//!
//! The rows differ along what the rule generalises over: the array's SIZE, whether the submit
//! orders its children with a `SEQUENTIAL` entry at all (the completeness is a property of an
//! array's delivery, not of the ordered form), and the shape of the program each child runs — one
//! that states a wait of its own and writes a line either side of it, and one that writes a single
//! line and ends at once.
//!
//! What the suites beside this one own, so it is not re-asserted here: what SERIALISES the children
//! and the ordering of their run windows
//! ([`crate::sequential_array_children_run_in_index_order`]), the finality of the view under
//! repeated reads made after the array settled ([`crate::settled_array_output_converges`], whose
//! reading of the group this suite reuses), every read a client makes WHILE the array is still
//! running ([`crate::array_group_view_only_grows_while_a_reader_watches`]) and the group SEARCH
//! path ([`crate::sequential_array_output_is_searchable`]). What this one adds is the single read a
//! client makes once the parent reports terminal, and that it finds the whole array already there.
//!
//! Nothing here asserts on elapsed time and nothing sleeps outside a poll loop: the only wait is
//! the poll for the parent's terminal status under a generous deadline, and what is asserted is the
//! state read after it.
//!
//! Sources: `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")`,
//! `smithy_query(query="doc",shape="SubmitJob",member="dependsOn")`,
//! `smithy_query(query="shape",shape="ContainerDetail")` and
//! `smithy_query(query="doc",shape="JobDetail",member="stoppedAt")`.

use std::collections::BTreeMap;

use serde_json::json;

use crate::fargate_job_execution_role_and_task_tags::{batch, FAILED, SUCCEEDED};
use crate::sequential_array_children_run_in_index_order::{
    container, fixture, logs, until_terminal, INDEX_VARIABLE, SEQUENTIAL,
};
use crate::settled_array_output_converges::{group_view, messages_of};

/// Every name this suite creates begins with this, so nothing of it collides with another suite's
/// resources in the one test binary.
const PREFIX: &str = "settledatonce";

/// The `JobStatus` values no child of a settled array is in any more. Source:
/// `smithy_query(query="shape",shape="JobStatus")`.
const LIVE_STATUSES: &[&str] = &["SUBMITTED", "PENDING", "RUNNABLE", "STARTING", "RUNNING"];

/// One row: what the submit asks for, and the program each of its children runs.
struct Row {
    case: &'static str,
    /// `ArrayProperties$size` — how many children the submit spawns.
    size: i32,
    /// Whether the submit orders the children with a `SEQUENTIAL` entry.
    ordered: bool,
    /// The program every child runs, as the `sh -c` text of its container's command.
    program: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "three children ordered by a SEQUENTIAL entry, each stating a wait of its own",
        size: 3,
        ordered: true,
        program: "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; \
                  echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
    },
    Row {
        case: "two children ordered by a SEQUENTIAL entry, each ending at once",
        size: 2,
        ordered: true,
        program: "echo ONLY=$AWS_BATCH_JOB_ARRAY_INDEX",
    },
    Row {
        // Ordered by nothing: the children run beside one another on the capacity that holds them
        // all, so the LAST line of the array is written by whichever child ends last.
        case: "three children of an array that names no dependency at all",
        size: 3,
        ordered: false,
        program: "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; \
                  echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
    },
];

/// The lines child `index` of `row` prints, in order: what its container really wrote, with the
/// index variable expanded to its own index.
fn expected_lines(row: &Row, index: i32) -> Vec<String> {
    if row.program.contains("BEGIN=") {
        vec![format!("BEGIN={index}"), format!("END={index}")]
    } else {
        vec![format!("ONLY={index}")]
    }
}

/// The log group this row's children deliver to: one per row, so "the group holds exactly these
/// streams" is a statement about this row's own children.
fn log_group(row_index: usize) -> String {
    format!("/emulator/batch/{PREFIX}-{row_index}")
}

/// RULE: by the instant an array job's parent reports a terminal status, every child has reported
/// its own index, exit status and stream, and the group holds the whole of what they printed — read
/// ONCE, the way a client that waited on the parent reads it.
#[tokio::test]
async fn an_arrays_output_is_whole_by_the_instant_its_parent_reports_terminal() {
    let (router, queue, role) = fixture().await;

    // Every row is submitted BEFORE any is waited on, so the spans the clocks owe the rows run
    // together rather than one row after another.
    let mut submitted: Vec<String> = Vec::with_capacity(ROWS.len());
    for (row_index, row) in ROWS.iter().enumerate() {
        let group = log_group(row_index);
        logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;
        let definition = format!("{PREFIX}-jd-{row_index}");
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &definition,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": container(row.program, &role, &group),
            }),
        )
        .await;
        let mut request = json!({
            "jobName": format!("{PREFIX}-job-{row_index}"),
            "jobQueue": &queue,
            "jobDefinition": &definition,
            "arrayProperties": {"size": row.size},
        });
        if row.ordered {
            // The documented sequential-array form: a type with no job id, so the dependency is
            // between the children of this very submission.
            request["dependsOn"] = json!([{"type": SEQUENTIAL}]);
        }
        let answered = batch(&router, "/v1/submitjob", request).await;
        submitted.push(
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {:?}: expected the array's jobId in {answered}", row.case)
                })
                .to_string(),
        );
    }

    for ((row_index, row), parent_id) in ROWS.iter().enumerate().zip(submitted.iter()) {
        let case = row.case;
        let group = log_group(row_index);
        // The ids a client addresses the children under, spelled out as the wire form rather than
        // taken from this crate's own `state::array_child_job_id`, so a changed id form fails this
        // suite instead of being echoed by it: "the job ID for an array job is the reference to the
        // job's parent and the index" is what every job-addressing call of this API takes.
        let child_ids: Vec<String> = (0..row.size)
            .map(|index| format!("{parent_id}:{index}"))
            .collect();

        // The one wait of this suite: the status a client polls the PARENT for.
        let parent = until_terminal(&router, case, parent_id).await;
        // Everything below is read AFTER that status, each fact once: this is the client that
        // waited on the parent and now reads what the array produced.
        let view = group_view(&router, &group).await;
        let described = batch(&router, "/v1/describejobs", json!({"jobs": child_ids})).await;

        assert_eq!(
            parent["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, \
             got {parent}"
        );
        assert_eq!(
            parent["arrayProperties"]["size"].as_i64(),
            Some(i64::from(row.size)),
            "case {case:?}: expected the parent to report the array's size, got {parent}"
        );
        let summary = &parent["arrayProperties"]["statusSummary"];
        assert_eq!(
            summary[SUCCEEDED].as_i64(),
            Some(i64::from(row.size)),
            "case {case:?}: expected all {} children counted as {SUCCEEDED}, got {parent}",
            row.size
        );
        assert_eq!(
            summary[FAILED].as_i64(),
            Some(0),
            "case {case:?}: no child failed, so {FAILED} counts none, got {parent}"
        );
        for live in LIVE_STATUSES {
            assert_eq!(
                summary[*live].as_i64(),
                Some(0),
                "case {case:?}: a terminal parent has no live child, so {live} counts none, got \
                 {parent}"
            );
        }

        // Each CHILD, as that one read answered it: its own index, the status its own program
        // exited with, and the stream its own container wrote to.
        let children = described["jobs"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            children.len(),
            row.size as usize,
            "case {case:?}: expected one JobDetail per child of the array, got {described}"
        );
        let mut wanted: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for detail in &children {
            let index = detail["arrayProperties"]["index"].as_i64().unwrap_or_else(|| {
                panic!("case {case:?}: an array child reports its own index, got {detail}")
            });
            let child_case = format!("{case}: child {index}");
            assert_eq!(
                detail["jobId"].as_str(),
                Some(format!("{parent_id}:{index}").as_str()),
                "case {child_case}: a child answers under the id its index gives it, got {detail}"
            );
            assert_eq!(
                detail["status"].as_str(),
                Some(SUCCEEDED),
                "case {child_case}: a terminal parent has only terminal children, got {detail}"
            );
            assert_eq!(
                detail["container"]["exitCode"].as_i64(),
                Some(0),
                "case {child_case}: expected the status its own program exited with, got {detail}"
            );
            let stream = detail["container"]["logStreamName"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {child_case}: expected the stream its container wrote to, got {detail}")
                })
                .to_string();
            let printed = expected_lines(
                row,
                i32::try_from(index).unwrap_or_else(|_| {
                    panic!("case {child_case}: an index is an array index, got {detail}")
                }),
            );
            assert!(
                wanted.insert(stream.clone(), printed).is_none(),
                "case {child_case}: each child writes to a stream of its own, got {stream:?} twice"
            );
        }

        // THE WHOLE OUTPUT, in that same one read: one stream per child, each already holding
        // exactly the lines that child's container printed with its own index substituted in.
        assert_eq!(
            messages_of(&view),
            wanted,
            "case {case:?}: a client that waited for the parent's terminal status must find the \
             whole array already delivered — one stream per child holding exactly the lines its \
             own container printed with {INDEX_VARIABLE} expanded to that child's index"
        );
    }
}
