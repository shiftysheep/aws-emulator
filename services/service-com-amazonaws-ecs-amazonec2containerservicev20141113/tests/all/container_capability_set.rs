// SPDX-License-Identifier: CC0-1.0

//! What a container's program reads about the Linux CAPABILITIES its own definition gave it,
//! and the end of the task that program runs in.
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > A container runs on a kernel that publishes the reading process's own status at
//! > `/proc/self/status` (`proc(5)`), whose `CapInh`/`CapPrm`/`CapEff`/`CapBnd`/`CapAmb` rows
//! > carry its capability sets as hexadecimal masks of the bits `capabilities(7)` numbers; the
//! > set a container holds is "the default configuration provided by Docker" with the
//! > capabilities its `linuxParameters.capabilities.drop` names removed and the ones its
//! > `add` names added (`KernelCapabilities$add`/`$drop`). So a program that asks what its
//! > container may do reads the answer there, runs to its end and reports the status it chose
//! > as `Container$exitCode` — and the exit of the task's essential container stops the task.
//!
//! Why it matters: a one-shot task is the ordinary way to run a probe, and a client that
//! launches one waits on `DescribeTasks` for a terminal `lastStatus`. A container whose program
//! reads a file the kernel publishes and finds nothing there produces no status at all, so such
//! a client waits forever and never reaches the verdict it placed the task for.
//!
//! The rows differ along what the rule generalises over: which MEMBER configured the set (none
//! at all, `add`, `drop`, both at once), which capability was named (the one Fargate admits
//! adding, one it does not, one of the default set, the whole set), the LAUNCH TYPE the task
//! runs on, and whether the set the program asks about holds the capability. The capability
//! BITS the probes test are written here from `capabilities(7)`, independently of the table the
//! service holds, so a wrong bit on either side fails a row.
//!
//! Nothing here reaches into a state struct: the cluster, the revisions and the launches go
//! through the Amazon ECS front door, and every value asserted is read back through
//! `DescribeTasks`. Every wait polls for its CONDITION until a generous deadline passes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cluster_with_capacity, container_of, list, ok, poll_until,
    service, string,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "capabilityset";

/// The image every container names, from the gallery this emulator serves.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The one container of every row of the first table.
const CONTAINER: &str = "probe";

/// The statuses a probe ends with: one for a set that HOLDS the capability it asked about and
/// one for a set that does not, so the exit code alone says which the container read.
const EXIT_HOLDS: i64 = 81;
const EXIT_LACKS: i64 = 82;

/// The bit each capability this suite probes stands for, written from `capabilities(7)`'s own
/// numbering — `CAP_CHOWN` 0, `CAP_NET_ADMIN` 12, `CAP_SYS_PTRACE` 19, `CAP_MKNOD` 27 — as the
/// mask a program tests the published set with.
const CHOWN_BIT: &str = "0x1";
const NET_ADMIN_BIT: &str = "0x1000";
const SYS_PTRACE_BIT: &str = "0x80000";
const MKNOD_BIT: &str = "0x8000000";

/// The program a probe runs: it reads the effective set out of the status file the kernel
/// publishes for it, asks whether `bit` is in it, and exits with the status that says which.
fn probe(bit: &str) -> String {
    format!(
        "caps=$(grep CapEff /proc/self/status | awk '{{print $2}}')\n\
         if [ $(( 0x$caps & {bit} )) -ne 0 ]; then exit {EXIT_HOLDS}; else exit {EXIT_LACKS}; fi\n"
    )
}

/// One row of the first table: a container whose definition configures a capability set, and
/// the capability its program asks the published set about.
struct Row {
    case: &'static str,
    /// The task-definition family the row registers and places.
    family: &'static str,
    /// `RunTask$launchType` it is placed with, and the network mode its revision declares with
    /// it.
    launch_type: &'static str,
    /// `linuxParameters.capabilities`, and `None` for a container that declares none at all.
    capabilities: Option<Value>,
    /// The program the container runs.
    program: String,
    /// The status that program must end with.
    exit_status: i64,
}

/// The rows, each its own family and its own standalone task.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a container that configures no capabilities at all",
            family: "capsdefault",
            launch_type: "FARGATE",
            capabilities: None,
            program: probe(SYS_PTRACE_BIT),
            // The default configuration a container runtime provides does not hold it.
            exit_status: EXIT_LACKS,
        },
        Row {
            case: "a Fargate container that adds the one capability Fargate admits",
            family: "capsptrace",
            launch_type: "FARGATE",
            capabilities: Some(json!({ "add": ["SYS_PTRACE"] })),
            program: probe(SYS_PTRACE_BIT),
            exit_status: EXIT_HOLDS,
        },
        Row {
            case: "an EC2 container that adds a capability Fargate does not admit",
            family: "capsnetadmin",
            launch_type: "EC2",
            capabilities: Some(json!({ "add": ["NET_ADMIN"] })),
            program: probe(NET_ADMIN_BIT),
            exit_status: EXIT_HOLDS,
        },
        Row {
            case: "a container that drops one capability of the default set",
            family: "capsdropmknod",
            launch_type: "FARGATE",
            capabilities: Some(json!({ "drop": ["MKNOD"] })),
            program: probe(MKNOD_BIT),
            exit_status: EXIT_LACKS,
        },
        Row {
            case: "a container that drops the whole set, asked about a default capability",
            family: "capsdropallchown",
            launch_type: "EC2",
            capabilities: Some(json!({ "drop": ["ALL"], "add": ["NET_ADMIN"] })),
            program: probe(CHOWN_BIT),
            exit_status: EXIT_LACKS,
        },
        Row {
            case: "a container that drops the whole set and adds one back, asked about that one",
            family: "capsdropalladd",
            launch_type: "EC2",
            capabilities: Some(json!({ "drop": ["ALL"], "add": ["NET_ADMIN"] })),
            program: probe(NET_ADMIN_BIT),
            exit_status: EXIT_HOLDS,
        },
        Row {
            case: "the capability rows the status file carries",
            family: "capsrows",
            launch_type: "FARGATE",
            capabilities: None,
            // `CapInh`, `CapPrm`, `CapEff`, `CapBnd` and `CapAmb`: the five sets `proc(5)`
            // publishes for a process.
            program: "exit $(grep -c Cap /proc/self/status)".to_string(),
            exit_status: 5,
        },
    ]
}

/// Register one revision carrying `containers` under `family`, placed on `launch_type`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    launch_type: &str,
    containers: Value,
    case: &str,
) {
    let fargate = launch_type == "FARGATE";
    let mut definition = json!({
        "family": family,
        // An `awsvpc` task is given its own interface; a task on capacity of the cluster shares
        // its host's networking.
        "networkMode": if fargate { "awsvpc" } else { "bridge" },
        "containerDefinitions": containers,
    });
    if fargate {
        definition["requiresCompatibilities"] = json!(["FARGATE"]);
        // The smallest documented Fargate task size: "256 (.25 vCPU) - Available memory values:
        // 512 (0.5 GB)".
        definition["cpu"] = json!("256");
        definition["memory"] = json!("512");
    }
    ok(router, "RegisterTaskDefinition", definition, case).await;
}

/// Place one standalone task of `family` and answer its ARN.
async fn run_task(
    router: &MultiServiceRouter,
    family: &str,
    launch_type: &str,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": CLUSTER,
        "taskDefinition": family,
        "count": 1,
        "launchType": launch_type,
    });
    if launch_type == "FARGATE" {
        request["networkConfiguration"] = awsvpc_network_configuration();
    }
    let placed = ok(router, "RunTask", request, case).await;
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {placed}"
    );
    string(&tasks[0], "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// That task once it has STOPPED, looked for until it has: when a one-shot task goes terminal
/// is the clock's and its program's, so this waits for the CONDITION rather than for a span.
async fn stopped_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    poll_until(
        case,
        "the task to stop",
        || describe(router, task_arn, case),
        |task| task["lastStatus"] == json!("STOPPED"),
    )
    .await
}

/// RULE: the capability set a container's program reads out of `/proc/self/status` is the
/// default configuration a container runtime provides with the container's own
/// `linuxParameters.capabilities` applied — so the status the program exits with says what its
/// definition configured, whatever member configured it and whatever launch type the task runs
/// on.
#[tokio::test]
async fn a_container_reads_the_capability_set_its_definition_configured() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "the cluster every row's task runs in").await;

    let rows = rows();
    // Every row's task is placed up front, so the runs happen beside one another rather than
    // one row's after another's.
    let mut placed: Vec<String> = Vec::new();
    for row in &rows {
        let mut container = json!({
            "name": CONTAINER,
            "image": IMAGE,
            "memory": 128,
            "essential": true,
            "command": ["sh", "-c", row.program],
        });
        if let Some(capabilities) = &row.capabilities {
            container["linuxParameters"] = json!({ "capabilities": capabilities });
        }
        register(
            &router,
            row.family,
            row.launch_type,
            json!([container]),
            row.case,
        )
        .await;
        placed.push(run_task(&router, row.family, row.launch_type, row.case).await);
    }

    for (row, task_arn) in rows.iter().zip(&placed) {
        let case = row.case;
        let task = stopped_task(&router, task_arn, case).await;
        let container = container_of(&task, CONTAINER, case);
        assert_eq!(
            container["exitCode"],
            json!(row.exit_status),
            "case {case:?}: expected the container to exit with {} for the set its definition \
             configured, got {container}",
            row.exit_status
        );
    }
}

/// The two containers of the task below: one the task outlives and one whose exit ends it.
const PLAIN: &str = "plain";
const GRANTED: &str = "granted";

/// The statuses each of those two probes ends with, kept apart so one container's verdict can
/// never be read as the other's.
const PLAIN_HOLDS: i64 = 91;
const PLAIN_LACKS: i64 = 92;

/// RULE: each container of one task holds the set ITS OWN definition configured — the container
/// whose `add` names `SYS_PTRACE` finds `CAP_SYS_PTRACE` in its effective set and its sibling
/// does not — and a task whose containers run one after another, the second waiting for the
/// first to COMPLETE, reaches `STOPPED` with each container reporting the status its own program
/// ended with.
#[tokio::test]
async fn each_container_of_a_fargate_task_holds_its_own_capability_set() {
    let case = "a Fargate task whose containers probe their own capability set";
    let router = service();
    cluster_with_capacity(&router, CLUSTER, case).await;

    let plain_program = format!(
        "caps=$(grep CapEff /proc/self/status | awk '{{print $2}}')\n\
         if [ $(( 0x$caps & {SYS_PTRACE_BIT} )) -ne 0 ]; then exit {PLAIN_HOLDS}; \
         else exit {PLAIN_LACKS}; fi\n"
    );
    let containers = json!([
        {
            "name": PLAIN,
            "image": IMAGE,
            // "If a container that is marked as essential fails or stops for any reason, all
            // other containers that are part of the task are stopped": this one is the task's
            // first step rather than its work, so the task outlives it.
            "essential": false,
            "command": ["sh", "-c", plain_program],
        },
        {
            "name": GRANTED,
            "image": IMAGE,
            "essential": true,
            "linuxParameters": { "capabilities": { "add": ["SYS_PTRACE"] } },
            // "COMPLETE - This condition validates that a dependent container runs to completion
            // (exits) before permitting other containers to start."
            "dependsOn": [{ "containerName": PLAIN, "condition": "COMPLETE" }],
            "command": ["sh", "-c", probe(SYS_PTRACE_BIT)],
        },
    ]);
    register(&router, "capsfargatepair", "FARGATE", containers, case).await;
    let task_arn = run_task(&router, "capsfargatepair", "FARGATE", case).await;

    let task = stopped_task(&router, &task_arn, case).await;
    assert_eq!(
        container_of(&task, GRANTED, case)["exitCode"],
        json!(EXIT_HOLDS),
        "case {case:?}: expected the granted container to find CAP_SYS_PTRACE in its effective \
         set, got {task}"
    );
    assert_eq!(
        container_of(&task, PLAIN, case)["exitCode"],
        json!(PLAIN_LACKS),
        "case {case:?}: expected the container that added nothing to lack it, got {task}"
    );
    // The task ended because the container it was placed to run ended, which is the stop a
    // client polling for a terminal status is waiting for.
    assert_eq!(
        string(&task, "stopCode", case),
        "EssentialContainerExited",
        "case {case:?}: expected the stop an essential container's exit earns, got {task}"
    );
}
