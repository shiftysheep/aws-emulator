// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for which log groups an export may be started from, and the ORDER
//! `DescribeExportTasks` enumerates the account's tasks in.
//!
//! Two rules, both about the account's export tasks:
//!
//! * a log group's CLASS decides which features it supports, and reading its stored events
//!   back out of CloudWatch Logs is outside the subset the classes other than Standard
//!   support, so an export from such a group is refused — `ValidationException` with the
//!   service's one sentence for a feature only the Standard class supports — and no task is
//!   recorded for it;
//! * an unfiltered read of the account's export tasks reports the NEWEST task first, so a
//!   client reading the first page sees the task it started last.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response a handler does not actually compute cannot pass.
//!
//! The tables span what the rules generalise over: every log group class the model declares,
//! and a read over several tasks created in sequence, paged and unpaged. Each wait here is a
//! poll loop over the condition it waits for, never a pause of a fixed length.

use serde_json::{json, Value};

use crate::harness::{now_ms, Logs};

/// The operations under test.
const CREATE: &str = "CreateExportTask";
const DESCRIBE: &str = "DescribeExportTasks";

/// The log group classes the model's `LogGroupClass` enum declares. Source:
/// `smithy_query(query="shape", shape="LogGroupClass")`.
const CLASSES: [&str; 4] = ["STANDARD", "INFREQUENT_ACCESS", "ESSENTIALS", "DELIVERY"];

/// The one class whose stored events an export reads: "The `Standard` log class supports all
/// CloudWatch Logs features" while every other class "supports a subset"
/// (`smithy_query(query="doc", shape="CreateLogGroupRequest", member="logGroupClass")`).
const STANDARD: &str = "STANDARD";

/// The error the refusal travels under, and the sentence it carries, as the service words a
/// call asking for a feature the log group's class does not support.
const VALIDATION: &str = "ValidationException";
const CLASS_UNSUPPORTED: &str = "This operation is only supported on the Standard log class.";

/// The tasks one read reports.
async fn described(logs: &Logs, body: &Value) -> Vec<Value> {
    let page = logs.ok(DESCRIBE, body).await;
    page["exportTasks"]
        .as_array()
        .unwrap_or_else(|| panic!("{DESCRIBE} reports an exportTasks list, got {page}"))
        .clone()
}

/// A body that exports the whole of `group`'s history to a bucket.
fn export_body(group: &str) -> Value {
    let now = now_ms();
    json!({
        "logGroupName": group,
        "from": now - 60 * 60 * 1_000,
        "to": now,
        "destination": "export-bucket",
    })
}

/// An export is accepted only from a Standard-class log group, and a refused one records no
/// task at all.
#[tokio::test]
async fn an_export_runs_only_on_the_standard_log_class() {
    for class in CLASSES {
        // One account per row, so what it holds afterwards is attributable to that row alone.
        let logs = Logs::new();
        let group = format!("/export/class/{}", class.to_lowercase());
        logs.ok(
            "CreateLogGroup",
            &json!({"logGroupName": group, "logGroupClass": class}),
        )
        .await;

        if class == STANDARD {
            let answer = logs.ok(CREATE, &export_body(&group)).await;
            assert!(
                answer["taskId"].as_str().is_some(),
                "case {class}: this class supports an export, got {answer}"
            );
            continue;
        }

        let (code, message) = logs.refusal(CREATE, &export_body(&group)).await;
        assert_eq!(
            code, VALIDATION,
            "case {class}: this class supports no export, got {code}: {message}"
        );
        assert_eq!(
            message, CLASS_UNSUPPORTED,
            "case {class}: expected the class sentence, got {message}"
        );
        let held = described(&logs, &json!({})).await;
        assert!(
            held.is_empty(),
            "case {class}: a refused export records no task, got {held:?}"
        );
    }
}

/// An unfiltered read lists the account's export tasks newest first, and a client paging
/// through them walks that same order once each.
#[tokio::test]
async fn the_newest_export_task_is_reported_first() {
    const GROUPS: [&str; 3] = [
        "/export/order/one",
        "/export/order/two",
        "/export/order/three",
    ];
    // How many tasks the read below enumerates.
    let tasks = i64::try_from(GROUPS.len()).expect("a handful of tasks fits in an i64");

    let logs = Logs::new();
    let mut created: Vec<String> = Vec::new();
    for group in GROUPS {
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
        let answer = logs.ok(CREATE, &export_body(group)).await;
        let id = answer["taskId"]
            .as_str()
            .unwrap_or_else(|| panic!("{CREATE} answers a taskId, got {answer}"))
            .to_string();
        // "Each account can only have one active (RUNNING or PENDING) export task at a time",
        // so the task is cancelled rather than waited out: the record stays, carrying the
        // instant it was created, which is what this order is over.
        logs.ok("CancelExportTask", &json!({"taskId": id})).await;
        created.push(id);
        // The next create must land in a later millisecond than this one, because every
        // CloudWatch Logs timestamp is in milliseconds.
        next_millisecond().await;
    }

    // The order the creates ran in, newest first.
    let newest_first: Vec<String> = created.iter().rev().cloned().collect();

    // Each row: the case and the page size the read asks for; `None` asks for the default
    // page, which holds every task this account has.
    let rows: Vec<(&str, Option<i64>)> = vec![
        ("one-page", None),
        ("the-whole-set-in-one-page", Some(tasks)),
        ("one-task-per-page", Some(1)),
        ("two-tasks-per-page", Some(2)),
    ];

    for (case, limit) in rows {
        let mut walked: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut body = json!({});
            if let Some(limit) = limit {
                body["limit"] = json!(limit);
            }
            if let Some(token) = &next {
                body["nextToken"] = json!(token);
            }
            let page = logs.ok(DESCRIBE, &body).await;
            for task in page["exportTasks"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case}: expected exportTasks, got {page}"))
            {
                walked.push(
                    task["taskId"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case}: a task carries a taskId, got {task}")
                        })
                        .to_string(),
                );
            }
            next = page["nextToken"].as_str().map(str::to_string);
            if next.is_none() {
                break;
            }
            assert!(
                walked.len() <= GROUPS.len(),
                "case {case}: pagination must end, walked {walked:?}"
            );
        }
        assert_eq!(
            walked, newest_first,
            "case {case}: expected the newest task first, got {walked:?}"
        );
    }

    // The creation times the report carries are themselves descending, which is what "newest
    // first" means. `ExportTask$executionInfo` is where "the status of the export task"
    // carries "the creation time" (`smithy_query(query="shape",shape="ExportTaskExecutionInfo")`).
    let times: Vec<i64> = described(&logs, &json!({}))
        .await
        .iter()
        .map(|task| {
            task["executionInfo"]["creationTime"]
                .as_i64()
                .unwrap_or_else(|| panic!("a task carries a creationTime, got {task}"))
        })
        .collect();
    let mut descending = times.clone();
    descending.sort_by(|left, right| right.cmp(left));
    assert_eq!(
        times, descending,
        "case creation-times: expected creation times newest first, got {times:?}"
    );
    assert!(
        times.windows(2).all(|pair| pair[0] > pair[1]),
        "case creation-times: each task was created in a later millisecond than the last, got {times:?}"
    );
}

/// Wait until the wall clock has moved into another millisecond, so the next write lands at a
/// later instant than the last one: every CloudWatch Logs timestamp is in milliseconds.
///
/// A poll loop rather than a wait of a fixed length — it looks again until the condition it
/// waits for holds, so how fast the host runs decides only how many times it looks.
async fn next_millisecond() {
    let started = now_ms();
    while now_ms() <= started {
        tokio::task::yield_now().await;
    }
}
