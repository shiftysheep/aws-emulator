// SPDX-License-Identifier: CC0-1.0

//! The `/proc/[pid]/status` a container's own program reads: the two paths that name the
//! process it IS, and what every one of them carries.
//!
//! RULE under test: **a container's kernel publishes the status of the process a session IS at
//! BOTH paths that name it — `/proc/self/status`, since "when a process accesses this magic
//! symbolic link, it resolves to the process's own /proc/[pid] directory", and the
//! `/proc/[pid]/status` of that process's own id, "the subdirectory [being] named by the
//! process ID" (proc(5)) — so a program reads one file through either, whichever process id its
//! container gave it, and reads NOTHING at the path of a process it is not. What those files
//! carry about the capabilities the container was started with is one fact of the container, so
//! what a program reads through either path is the same set.**
//!
//! Source: proc(5) for the files, `smithy_query(query="shape", shape="KernelCapabilities")` for
//! the capability lists whose effect they publish, and `smithy_query(query="operation",
//! operation="DescribeTasks")` for the `Container$exitCode` the rows are read through.
//!
//! The container's program makes the comparisons itself — it has no other way to read its own
//! procfs — and ends with the status of the check that failed, so what is asserted is the
//! `exitCode` `DescribeTasks` reports for it. The rows differ along the one thing the rule
//! leaves open: whether the container runs an init process, which changes which process id its
//! own program has.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, present_count, service,
    string,
};

/// The cluster both tasks below run in.
const CLUSTER: &str = "procself";

/// The one container of each revision, and the image it starts from.
const CONTAINER: &str = "probe";
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:latest";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// A process id the container's own program is not: far above the handful of processes one
/// container of this emulator holds, and under the value process ids wrap at.
const UNUSED_PID: i64 = 30_000;

/// The statuses the program ends with: all checks held, the two files disagreed, the file
/// carried no capability mask at all, and a process id that is not this program's had a status.
const PROBE_PASSED: i64 = 0;
const FILES_DISAGREE: i64 = 61;
const NO_MASK: i64 = 62;
const STATUS_WITHOUT_A_PROCESS: i64 = 63;

/// The program each container runs: it reads the capability mask its kernel publishes through
/// both paths of its OWN process, and looks for the status of a process it is not.
fn probe() -> String {
    format!(
        "own=$(awk '/^CapEff/ {{print $2}}' /proc/self/status)\n\
         mine=$(awk '/^CapEff/ {{print $2}}' /proc/$$/status)\n\
         if [ \"$own\" != \"$mine\" ]; then exit {FILES_DISAGREE}; fi\n\
         if [ -z \"$own\" ]; then exit {NO_MASK}; fi\n\
         if grep -q CapEff /proc/{UNUSED_PID}/status; then exit {STATUS_WITHOUT_A_PROCESS}; fi\n\
         exit 0\n"
    )
}

/// Place one task whose container asks for an init process exactly when `init`, and answer the
/// status its program ended with.
async fn probe_status(
    router: &MultiServiceRouter,
    family: &str,
    init: bool,
    case: &str,
) -> Option<i64> {
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "command": ["sh", "-c", probe()],
    });
    if init {
        container["linuxParameters"] = json!({ "initProcessEnabled": true });
    }
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {placed}"
    );
    let task_arn = string(&tasks[0], "taskArn", case);
    let stopped = poll_until(
        case,
        "the task to report lastStatus STOPPED",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                case,
            )
        },
        |body| body["tasks"][0]["lastStatus"] == json!(STOPPED),
    )
    .await;
    let task = list(&stopped, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one task back, got {stopped}"));
    let containers = list(&task, "containers", case);
    let container = containers
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the one container, got {task}"));
    present_count(container, "exitCode", case)
}

/// RULE: both paths of a container's own process read one status, and a path naming a process
/// id that program is not reads nothing — whichever process id the container's own program has.
#[tokio::test]
async fn a_containers_procfs_publishes_a_status_for_each_process_it_runs() {
    let router = service();
    create_cluster(&router, CLUSTER, "proc self").await;
    // (case, whether the definition asks for an init process)
    let rows = [
        ("a container whose program is the first process", false),
        ("a container whose program runs beside an init", true),
    ];
    for (index, (case, init)) in rows.into_iter().enumerate() {
        let status = probe_status(&router, &format!("procself-{index}"), init, case).await;
        assert_eq!(
            status,
            Some(PROBE_PASSED),
            "case {case:?}: expected the probe to pass (a status of {FILES_DISAGREE} is the two \
             paths disagreeing, {NO_MASK} a file with no mask in it, \
             {STATUS_WITHOUT_A_PROCESS} a status at the path of the process {UNUSED_PID} it is \
             not), got {status:?}"
        );
    }
}
