// SPDX-License-Identifier: CC0-1.0

//! The PROCESS TABLE a container's own program reads inside it, for a container that runs an
//! init process beside that program.
//!
//! RULE under test: **a container whose `LinuxParameters$initProcessEnabled` is true runs an
//! init process — "run an init process inside the container that forwards signals and reaps
//! processes. This parameter maps to the `--init` option to docker run" — so a program inside
//! such a container reads ONE MORE process in its namespace than the same program in a container
//! that asked for none: the init beside everything that container was already running.**
//!
//! Source: `smithy_query(query="shape", shape="LinuxParameters")` for the member, and
//! `smithy_query(query="operation", operation="DescribeTasks")` for the `Container$exitCode`
//! ("the exit code returned from the container") each row is read through.
//!
//! The container's program reads its namespace the way a workload does — the process listing its
//! own utilities write — and ends with the number of lines it read, so what is asserted is the
//! `exitCode` `DescribeTasks` reports and the two rows are compared against EACH OTHER rather
//! than against a count written here: both run the very same program, so the one process that
//! differs between their tables is the init the member asked for.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, present_count, service,
    string,
};

/// The cluster both tasks below run in.
const CLUSTER: &str = "initprocess";

/// The one container of each revision, and the image it starts from.
const CONTAINER: &str = "probe";
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:latest";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// The program each container runs: it counts the lines of its own namespace's process listing
/// and ends with that count, which is what the container reports as its status.
const PROBE: &str = "rows=$(ps -eo pid,comm | wc -l)\nexit $rows\n";

/// Place one task of a revision whose container asks for an init process exactly when `init`,
/// and answer the status its program ended with.
async fn listed_rows(
    router: &MultiServiceRouter,
    family: &str,
    init: bool,
    case: &str,
) -> Option<i64> {
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "command": ["sh", "-c", PROBE],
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

/// RULE: the container that asked for an init process reads one more process than the container
/// that did not — the init the runtime started beside its own program.
#[tokio::test]
async fn an_init_process_runs_beside_the_containers_own_program() {
    let router = service();
    create_cluster(&router, CLUSTER, "init process").await;
    let bare_case = "a container that asked for no init process";
    let init_case = "a container running an init process";
    let bare = listed_rows(&router, "initprocess-bare", false, bare_case).await;
    let with_init = listed_rows(&router, "initprocess-init", true, init_case).await;
    let bare = bare.unwrap_or_else(|| panic!("case {bare_case:?}: expected a status back"));
    let with_init =
        with_init.unwrap_or_else(|| panic!("case {init_case:?}: expected a status back"));
    assert!(
        bare >= 2,
        "case {bare_case:?}: expected the listing to write its header and the container's own \
         program, got {bare} line(s)"
    );
    assert_eq!(
        with_init,
        bare + 1,
        "case {init_case:?}: expected one more process than the {bare} the same program read \
         without an init, got {with_init}"
    );
}
