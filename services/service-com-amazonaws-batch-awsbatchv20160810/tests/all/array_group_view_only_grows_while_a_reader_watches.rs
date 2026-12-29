// SPDX-License-Identifier: CC0-1.0

//! What a client that reads an array job's log group THROUGHOUT the run sees — every read it
//! makes from the submit on, not only the ones after the array has settled.
//!
//! The RULE under test: **the output an array job's children deliver is APPENDED and never
//! rewritten, so the view of their log group only ever GROWS — a stream the group held is still
//! there on the next read, the events a stream held are still the first events it holds, no event
//! is served twice and nothing of a child that has not run yet is there — and once every child is
//! terminal the view STOPS CHANGING, holding exactly one stream per child with exactly the lines
//! that child's own container printed.**
//!
//! Why that is a RULE and not an implementation detail: CloudWatch Logs publishes no "this stream
//! is complete" signal, so a client that has to know an array's output is all in has one
//! observable standing in for one — it reads the whole group over and over and goes on once the
//! view stops changing. Such a client CONVERGES only if the delivery is append-only and final: a
//! group whose streams were re-opened, whose events were re-delivered, or which lost an event
//! already served would keep that client reading forever, however correct a single read of it
//! looked afterwards. That is the gate a client applies to a `SEQUENTIAL` array in particular,
//! because its children deliver one after another and the view therefore changes several times
//! before it settles — the reads in between are exactly where a retraction would show.
//!
//! The members the view is read through: `ContainerDetail$logStreamName` is "the name of the
//! Amazon CloudWatch Logs log stream that's associated with the container",
//! `DescribeLogStreams$logStreams` is "the log streams" of the named group and `GetLogEvents`
//! "lists log events from the specified log stream", whose "returned tokens are never null" — so
//! the walk of one stream ends where a page hands back the token it was called with.
//! `SubmitJob$dependsOn`: "You can specify a `SEQUENTIAL` type dependency without specifying a job
//! ID for array jobs so that each child array job completes sequentially, starting at index 0".
//!
//! The rows differ along what the rule generalises over: the array's SIZE, whether the submit
//! orders the children with a `SEQUENTIAL` entry at all (the rule is a property of an array's
//! delivery, not of the ordered form), and the shape of the program each child runs — one that
//! states a wait of its own and writes two lines, so its stream is read half-written, and one that
//! writes a single line and ends at once.
//!
//! What the suites beside this one own, so it is not re-asserted here: what SERIALISES the children
//! and the ordering of their run windows
//! ([`crate::sequential_array_children_run_in_index_order`]), the finality of the result under
//! repeated reads made AFTER the array settled ([`crate::settled_array_output_converges`], whose
//! reading of the group this suite reuses), and the group SEARCH path
//! ([`crate::sequential_array_output_is_searchable`]). What this one adds is every read a watching
//! client makes WHILE the array is still running.
//!
//! Nothing here asserts on elapsed time and nothing sleeps outside a poll loop: every wait looks
//! again for the CONDITION under a generous deadline, and what is compared is one read of the view
//! against the read before it.
//!
//! Sources: `smithy_query(query="shape",shape="ContainerDetail")`,
//! `smithy_query(query="doc",shape="SubmitJob",member="dependsOn")`, and
//! `smithy_query(query="shape",shape="LogStream",
//! model_path="services/service-com-amazonaws-cloudwatchlogs-logs-20140328/smithy-model/com-amazonaws-cloudwatchlogs-logs-20140328.json")`.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{batch, FAILED, SUCCEEDED};
use crate::sequential_array_children_run_in_index_order::{
    container, fixture, logs, INDEX_VARIABLE, POLL_INTERVAL, SEQUENTIAL, SETTLES_WITHIN,
};
use crate::settled_array_output_converges::group_view;

/// Every name this suite creates begins with this, so nothing of it collides with another suite's
/// resources in the one test binary.
const PREFIX: &str = "growingarray";

/// How many reads in a row must answer the same view before a watching client calls it settled.
///
/// More than two, so a reader that answered one stale copy and then changed is caught as well as
/// one that changes on every read — the shape a convergence-gated client watches for.
const SETTLED_READS: usize = 3;

/// One view of a log group: its streams, each with the events it holds oldest first.
type View = BTreeMap<String, Vec<(i64, String)>>;

/// What one row submits, and what its children then deliver.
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
        // A chain whose children are each read half-written: the wait between the two lines is
        // where a read lands while one stream holds its first line and the next stream does not
        // exist yet.
        case: "three children ordered by a SEQUENTIAL entry, each stating a wait of its own",
        size: 3,
        ordered: true,
        program: "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 2; \
                  echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
    },
    Row {
        case: "two children ordered by a SEQUENTIAL entry, each ending at once",
        size: 2,
        ordered: true,
        program: "echo ONLY=$AWS_BATCH_JOB_ARRAY_INDEX",
    },
    Row {
        // Ordered by nothing, so its children deliver together rather than one after another: the
        // rule is a property of the delivery and not of the ordered form.
        case: "two children of an array that orders them with nothing",
        size: 2,
        ordered: false,
        program: "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 2; \
                  echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
    },
];

/// The lines child `index` of `row` prints, in order — what its container really wrote, with the
/// reserved index variable expanded to its own index.
fn expected_lines(row: &Row, index: i32) -> Vec<String> {
    if row.program.contains("BEGIN=") {
        vec![format!("BEGIN={index}"), format!("END={index}")]
    } else {
        vec![format!("ONLY={index}")]
    }
}

/// How many lines the whole array of `row` prints between its children.
fn expected_events(row: &Row) -> usize {
    (0..row.size).map(|index| expected_lines(row, index).len()).sum()
}

/// The log group this row's children deliver to: one per row, so "the group holds exactly these
/// streams" is a statement about this row's own children.
fn log_group(row_index: usize) -> String {
    format!("/emulator/batch/{PREFIX}-{row_index}")
}

/// How many events `view` holds across its streams.
fn events_in(view: &View) -> usize {
    view.values().map(Vec::len).sum()
}

/// Every way `later` could have RETRACTED something `earlier` had already served, as sentences —
/// empty when `later` only added to what `earlier` held.
///
/// A stream that is gone, a stream whose events are no longer the ones it served first (an event
/// rewritten, re-ordered or dropped), and a stream that shrank: each of them is a view a client
/// gating on convergence could read twice and never see settle.
fn retractions(earlier: &View, later: &View) -> Vec<String> {
    let mut found = Vec::new();
    for (stream, events) in earlier {
        let Some(now) = later.get(stream) else {
            found.push(format!("the stream {stream:?} the group held is gone"));
            continue;
        };
        if now.len() < events.len() {
            found.push(format!(
                "the stream {stream:?} held {} event(s) and now holds {}",
                events.len(),
                now.len()
            ));
            continue;
        }
        if &now[..events.len()] != events.as_slice() {
            found.push(format!(
                "the stream {stream:?} served {events:?} and now serves {:?} first",
                &now[..events.len()]
            ));
        }
    }
    found
}

/// Whether every event of `view` is served once: one stream serves one line once, so a view whose
/// stream repeats an event is one a client would count twice.
fn repeated_events(view: &View) -> Vec<String> {
    view.iter()
        .filter_map(|(stream, events)| {
            let mut seen: Vec<&(i64, String)> = events.iter().collect();
            let served = seen.len();
            seen.sort_unstable();
            seen.dedup();
            (seen.len() != served)
                .then(|| format!("the stream {stream:?} serves an event twice: {events:?}"))
        })
        .collect()
}

/// The `JobDetail`s `DescribeJobs` reports for `ids`, keyed by job id — ONE call, so every value
/// comes from one instant of the store.
async fn described(router: &MultiServiceRouter, ids: &[String]) -> BTreeMap<String, Value> {
    let body = batch(router, "/v1/describejobs", json!({"jobs": ids})).await;
    body["jobs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|detail| {
            let id = detail["jobId"].as_str().unwrap_or_default().to_string();
            (id, detail)
        })
        .collect()
}

/// RULE: a client reading an array's log group from the submit on sees it only grow — never a
/// stream or an event taken back, never one served twice — and then stop changing, holding exactly
/// one stream per child with exactly that child's own lines.
#[tokio::test]
async fn an_arrays_log_group_only_grows_for_a_reader_watching_the_run_and_then_settles() {
    let (router, queue, role) = fixture().await;

    // Every row is submitted BEFORE any is watched, so the spans the clocks owe the rows run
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
                    panic!("case {}: expected the array's jobId in {answered}", row.case)
                })
                .to_string(),
        );
    }

    for ((row_index, row), parent_id) in ROWS.iter().enumerate().zip(submitted.iter()) {
        let case = row.case;
        let group = log_group(row_index);
        let wanted_events = expected_events(row);

        // WATCH the group the way a convergence-gated client watches it: read it again and again
        // from here — while the children are still running — and go on only once the array is
        // terminal, the whole of its output is in and the last reads answered the same view.
        let deadline = Instant::now() + SETTLES_WITHIN;
        let mut settled: View = View::new();
        let mut same_reads = 0usize;
        let mut reads = 0usize;
        loop {
            let view = group_view(&router, &group).await;
            reads += 1;
            // Nothing already served may be taken back, and nothing may be served twice.
            let taken_back = retractions(&settled, &view);
            assert!(
                taken_back.is_empty(),
                "case {case:?}: read {reads} of {group} took back what the read before it served: \
                 {taken_back:?}"
            );
            let repeated = repeated_events(&view);
            assert!(
                repeated.is_empty(),
                "case {case:?}: read {reads} of {group} serves an event more than once: \
                 {repeated:?}"
            );
            // And nothing of a child that has not run can be there: the array has one stream per
            // child and each child writes the lines of its own program and no more.
            assert!(
                view.len() <= usize::try_from(row.size).unwrap_or_default(),
                "case {case:?}: read {reads} of {group} holds more streams than the array has \
                 children ({}), got {view:?}",
                row.size
            );
            assert!(
                events_in(&view) <= wanted_events,
                "case {case:?}: read {reads} of {group} holds more than the {wanted_events} \
                 line(s) the array prints, got {view:?}"
            );

            if view == settled {
                same_reads += 1;
            } else {
                same_reads = 0;
                settled = view;
            }
            let parent = described(&router, std::slice::from_ref(parent_id))
                .await
                .remove(parent_id)
                .unwrap_or_default();
            let status = parent["status"].as_str().unwrap_or_default().to_string();
            let terminal = status == SUCCEEDED || status == FAILED;
            if terminal && events_in(&settled) == wanted_events && same_reads >= SETTLED_READS {
                assert_eq!(
                    status, SUCCEEDED,
                    "case {case:?}: every child's program exits zero, so the parent settles \
                     {SUCCEEDED}, got {parent}"
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {group} to settle holding the {wanted_events} line(s) \
                 the array prints and to answer {SETTLED_READS} identical read(s) in a row inside \
                 {SETTLES_WITHIN:?}, got the parent {status:?} after {reads} read(s) over \
                 {settled:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // WHAT it settled on: exactly the stream each child REPORTS, holding exactly the lines
        // that child's own container printed with the index variable expanded to its own index.
        let child_ids: Vec<String> = (0..row.size)
            .map(|index| format!("{parent_id}:{index}"))
            .collect();
        let children = described(&router, &child_ids).await;
        let mut streams: Vec<String> = Vec::with_capacity(child_ids.len());
        for (index, child_id) in child_ids.iter().enumerate() {
            let child_case = format!("{case}: child {index}");
            let detail = children
                .get(child_id)
                .unwrap_or_else(|| panic!("case {child_case}: expected a JobDetail for {child_id}"));
            streams.push(
                detail["container"]["logStreamName"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {child_case}: expected the stream it wrote to, got {detail}")
                    })
                    .to_string(),
            );
        }
        let wanted: BTreeMap<String, Vec<String>> = (0..row.size)
            .map(|index| {
                (
                    streams[usize::try_from(index).unwrap_or_default()].clone(),
                    expected_lines(row, index),
                )
            })
            .collect();
        let held: BTreeMap<String, Vec<String>> = settled
            .iter()
            .map(|(stream, events)| {
                (
                    stream.clone(),
                    events.iter().map(|(_, line)| line.clone()).collect(),
                )
            })
            .collect();
        assert_eq!(
            held, wanted,
            "case {case:?}: expected {group} to settle holding one stream per child, each with \
             exactly the lines its own container printed with {INDEX_VARIABLE} expanded"
        );
    }
}
