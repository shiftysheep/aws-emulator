// SPDX-License-Identifier: CC0-1.0

//! How many containers whose program is PYTHON this emulator performs AT ONCE, over HTTP end to
//! end: `RunTask`, the programs the containers run, and the lines their `awslogs` driver delivers
//! to CloudWatch Logs.
//!
//! RULE under test: a container's program is performed from the moment that container STARTS —
//! `Container$lastStatus` `RUNNING` is reported for a container whose program is running — so the
//! containers a caller starts together run together, bounded only by the one ceiling on how many
//! container programs this process performs at once
//! (`state::MAX_CONTAINER_RUNS`), whichever language a program is
//! written in. A second, smaller ceiling on the PYTHON ones would hold a fanned-out workload's
//! containers behind one another — each waiting for a container ahead of it to finish — while the
//! very same containers running a shell program all run together, a difference nothing about
//! either program accounts for.
//!
//! What makes it observable: each container's program writes a line, WAITS, and writes a second
//! line, and the `awslogs` driver delivers each line as it is written
//! (`LogConfiguration$logDriver`, `awslogs-stream-prefix`). So the instants CloudWatch Logs holds
//! for those lines say when each program was in flight: if the programs really ran together, every
//! container's FIRST line was written before any container's LAST one. If they were serialised
//! behind a handful of places, a container at the back wrote its first line only after a container
//! at the front had written its last.
//!
//! The rows differ along what the rule generalises over: HOW MANY containers one call starts
//! together (more than a handful, and the most one `RunTask` places) — the number is the only
//! thing the ceiling is about.
//!
//! Nothing here asserts on elapsed time or sleeps outside a poll loop: every wait looks again for
//! the CONDITION under a generous deadline, and what the assertions read is the ORDER of the
//! instants the log service holds, which is state rather than this test's own clock.
//!
//! Sources: `smithy_query(query="operation",operation="RunTask")` for `count` ("the number of
//! instantiations of the specified task to place ... up to 10 tasks"),
//! `smithy_query(query="shape",shape="Container")` for `lastStatus`, and
//! `smithy_query(query="shape",shape="LogConfiguration")` for the `awslogs` driver.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, emulator_with_cloudwatch_and_logs, list, logs, ok, poll_until,
    string, SIGNED_REGION,
};

/// The cluster every row places into.
const CLUSTER: &str = "guestprograms";

/// The one container of every revision below, and so the middle segment of each stream.
const CONTAINER: &str = "app";

/// The log group the containers deliver to, and the stream prefix they configure.
const LOG_GROUP: &str = "/emulator/ecs/guest-programs";
const STREAM_PREFIX: &str = "guest";

/// The image the containers start from: one this emulator knows no image of, so what each row
/// observes is the container's own program and nothing an image shipped into it.
const IMAGE: &str = "public.ecr.aws/docker/library/python:3.12";

/// The lines each program writes, around the wait between them.
const BEGAN_LINE: &str = "began";
const ENDED_LINE: &str = "ended";

/// How long the program of each container WAITS between its two lines, in seconds.
///
/// A span of the PROGRAM's own, not of this test: it is what gives each run a window to be in
/// flight in, and the assertion reads the ORDER of the instants the log service holds rather than
/// any duration. Generous — several times the standing-up of one interpreter on a loaded host —
/// so a program that was really started together with the others writes its first line well
/// before any of them writes its last.
const WAIT_SECONDS: u64 = 5;

/// One row: how many containers the row starts together.
struct Row {
    case: &'static str,
    family: &'static str,
    /// `RunTask$count`: "the number of instantiations of the specified task to place".
    count: usize,
}

/// The table. The rows differ along what the rule generalises over — see the module header.
const ROWS: &[Row] = &[
    Row {
        case: "five containers started together",
        family: "guestprogramsfive",
        count: 5,
    },
    Row {
        // "You can specify up to 10 tasks for each call" (`RunTask$count`), which is the most one
        // call starts together.
        case: "ten containers started together",
        family: "guestprogramsten",
        count: 10,
    },
];

/// The program every container runs: a line, a wait, and a line after it.
fn program() -> String {
    format!(
        "import time\nprint({BEGAN_LINE:?}, flush=True)\ntime.sleep({WAIT_SECONDS})\n\
         print({ENDED_LINE:?}, flush=True)\n"
    )
}

/// Register one revision of `family` whose single container runs that program under the Python
/// interpreter, delivering its output to [`LOG_GROUP`].
async fn register(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "essential": true,
                "command": ["python3", "-c", program()],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// Start `count` tasks of `task_definition` in ONE call and answer their ARNs.
async fn run_tasks(
    router: &MultiServiceRouter,
    task_definition: &str,
    count: usize,
    case: &str,
) -> Vec<String> {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": task_definition,
            "launchType": "EC2",
            "count": count,
        }),
        case,
    )
    .await;
    let tasks = list(&body, "tasks", case);
    assert_eq!(
        tasks.len(),
        count,
        "case {case:?}: expected RunTask to place {count} tasks, got {body}"
    );
    tasks
        .iter()
        .map(|task| string(task, "taskArn", case))
        .collect()
}

/// The events CloudWatch Logs holds in one container's own stream, oldest first, as
/// (message, timestamp) pairs — and none at all for a stream it does not hold yet.
async fn delivered(router: &MultiServiceRouter, task_arn: &str) -> Vec<(String, i64)> {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}"),
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| {
                    Some((
                        event["message"].as_str()?.to_string(),
                        event["timestamp"].as_i64()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Both of one container's lines, waited for until the second of them is there: a line is
/// delivered as the program writes it, so this waits for the CONDITION and never for a span.
async fn both_lines(router: &MultiServiceRouter, task_arn: &str, case: &str) -> (i64, i64) {
    let settled = poll_until(
        case,
        "the container's program to deliver both of its lines",
        || async {
            json!({
                "events": delivered(router, task_arn)
                    .await
                    .into_iter()
                    .map(|(message, at)| json!({"message": message, "at": at}))
                    .collect::<Vec<Value>>(),
            })
        },
        |body| {
            body["events"].as_array().is_some_and(|events| {
                events
                    .iter()
                    .any(|event| event["message"] == json!(ENDED_LINE))
            })
        },
    )
    .await;
    let events = list(&settled, "events", case);
    let at = |line: &str| {
        events
            .iter()
            .find(|event| event["message"] == json!(line))
            .and_then(|event| event["at"].as_i64())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a {line:?} line among {events:?}")
            })
    };
    (at(BEGAN_LINE), at(ENDED_LINE))
}

/// RULE: the containers one call starts together have their programs performed together — so
/// every one of them had begun before any of them had ended — whichever language those programs
/// are written in.
#[tokio::test]
async fn the_containers_started_together_run_their_python_programs_together() {
    let case = "the containers started together";
    let router = emulator_with_cloudwatch_and_logs();
    cluster_with_capacity(&router, CLUSTER, case).await;
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the log group to be created, got {status} with {created}"
    );

    for row in ROWS {
        let case = row.case;
        let definition = register(&router, row.family, case).await;
        let tasks = run_tasks(&router, &definition, row.count, case).await;

        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(tasks.len());
        for task_arn in &tasks {
            windows.push(both_lines(&router, task_arn, case).await);
        }
        let last_began = windows.iter().map(|(began, _)| *began).max().unwrap_or(0);
        let first_ended = windows.iter().map(|(_, ended)| *ended).min().unwrap_or(0);
        assert!(
            last_began <= first_ended,
            "case {case:?}: every one of the {} containers started together must have BEGUN its \
             program before any of them ENDED one, so the last to begin (at {last_began}) cannot \
             be after the first to end (at {first_ended}); got the windows {windows:?}",
            row.count
        );
    }
}
