// SPDX-License-Identifier: CC0-1.0

//! What a container's own program READS BACK about the process it is: its process id in the
//! container's process namespace, and the kernel capabilities the runtime started the container
//! with.
//!
//! RULE under test: **a container's program runs as a process of the container's own process
//! namespace and under the capability set its definition asks for, and both are readable from
//! inside the container the way a kernel publishes them — the shell's own `$$` ("the decimal
//! process ID of the invoked shell", POSIX) and the `Cap*` masks of `/proc/[pid]/status`
//! ("CapInh, CapPrm, CapEff ... CapBnd ... CapAmb", proc(5)). The program a container was
//! exec'd with IS the first process of that namespace — so its `$$` is 1 — unless the
//! definition asked for an init process, `LinuxParameters$initProcessEnabled` being "run an init
//! process inside the container that forwards signals and reaps processes. This parameter maps
//! to the `--init` option to docker run", in which case the init is that first process and the
//! program runs beside it. The capability masks hold the container runtime's own default set
//! with `KernelCapabilities$drop` taken out of it and `$add` put in, in that order — "the Linux
//! capabilities for the container that have been added to the default configuration provided by
//! Docker", and removed from it, the two options applied as a runtime applies them.**
//!
//! Sources: `smithy_query(query="shape", shape="LinuxParameters")` for `initProcessEnabled` and
//! `capabilities`, `smithy_query(query="shape", shape="KernelCapabilities")` for `add`/`drop`
//! and the catalog of capability names they accept, and `smithy_query(query="operation",
//! operation="DescribeTasks")` for the `Container$exitCode` ("the exit code returned from the
//! container") every row is read through.
//!
//! Each row's container runs ONE program that checks both facts and ends with a status saying
//! which check failed, exactly as a workload's own probe would: what is asserted is the
//! `exitCode` `DescribeTasks` reports for it, so nothing here reaches into the service's state.
//! The values the program compares against are handed to it in its ENVIRONMENT, so the
//! expectation is the row's rather than something the program computes for itself.
//!
//! The rows differ along what the rule generalises over: whether the container runs an init
//! process; whether its definition configures capabilities at all; whether it ADDS one (the one
//! a task on Fargate may add) or DROPS one the runtime grants by default; a capability named in
//! both lists at once, which the order the two are applied in decides; and the two together — an
//! init process beside an added capability.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, present_count, service,
    string,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "procstatus";

/// The one container of every revision below, and the image it starts from: a release the one
/// public gallery this emulator serves holds, so every row's image is fetched.
const CONTAINER: &str = "probe";
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:latest";

/// `Task$lastStatus` of a task that has stopped, which is the record each row is read on.
const STOPPED: &str = "STOPPED";

/// The status the probe ends with when both checks held, and the two it ends with when one did
/// not: a status per check, so the row says WHICH fact the container read wrongly.
const PROBE_PASSED: i64 = 0;
const WRONG_CAPABILITIES: i64 = 31;
const WRONG_PROCESS_ID: i64 = 32;

/// The bit each capability name stands for in a capability mask, as `capabilities(7)` numbers
/// the capabilities it documents (`CAP_CHOWN` is 0, `CAP_NET_RAW` 13, `CAP_SYS_PTRACE` 19) —
/// spelled out here rather than imported from the service crate, so a wrong table in the
/// implementation cannot make this suite pass. Only the names the rows below use.
const SYS_PTRACE_BIT: u32 = 19;
const NET_RAW_BIT: u32 = 13;

/// The capabilities a container runtime gives a container that asks for none, as the names
/// `KernelCapabilities$add` publishes them (Docker Engine, "Runtime privilege and Linux
/// capabilities"), with the `capabilities(7)` bit of each.
const DEFAULT_CAPABILITY_BITS: [u32; 14] = [
    29, // AUDIT_WRITE
    0,  // CHOWN
    1,  // DAC_OVERRIDE
    3,  // FOWNER
    4,  // FSETID
    5,  // KILL
    27, // MKNOD
    10, // NET_BIND_SERVICE
    13, // NET_RAW
    31, // SETFCAP
    6,  // SETGID
    8,  // SETPCAP
    7,  // SETUID
    18, // SYS_CHROOT
];

/// That set as the mask a kernel writes it as.
fn default_mask() -> u64 {
    DEFAULT_CAPABILITY_BITS
        .iter()
        .fold(0_u64, |mask, bit| mask | (1_u64 << bit))
}

/// One mask as `/proc/[pid]/status` writes it: sixteen hexadecimal digits of the 64-bit value.
fn written_mask(mask: u64) -> String {
    format!("{mask:016x}")
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// Whether the row's definition asks for an init process.
    init: bool,
    /// The capabilities its `add` list names, and the ones its `drop` list does — `None` for a
    /// definition that configures no `capabilities` member at all.
    add: Option<&'static [&'static str]>,
    drop: Option<&'static [&'static str]>,
    /// The mask the container must read back out of `/proc/self/status`.
    capabilities: fn() -> u64,
    /// Whether its program must be the FIRST process of the container's namespace.
    pid_one: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a container that configures nothing",
        init: false,
        add: None,
        drop: None,
        capabilities: default_mask,
        pid_one: true,
    },
    Row {
        case: "a container adding the capability a Fargate task may add",
        init: false,
        add: Some(&["SYS_PTRACE"]),
        drop: None,
        capabilities: added_ptrace_mask,
        pid_one: true,
    },
    Row {
        case: "a container dropping one the runtime grants by default",
        init: false,
        add: None,
        drop: Some(&["NET_RAW"]),
        capabilities: || default_mask() & !(1 << NET_RAW_BIT),
        pid_one: true,
    },
    Row {
        case: "a container that drops a capability and adds it back",
        init: false,
        add: Some(&["SYS_PTRACE"]),
        drop: Some(&["SYS_PTRACE"]),
        capabilities: added_ptrace_mask,
        pid_one: true,
    },
    Row {
        case: "a container running an init process",
        init: true,
        add: None,
        drop: None,
        capabilities: default_mask,
        pid_one: false,
    },
    Row {
        case: "an init process beside an added capability",
        init: true,
        add: Some(&["SYS_PTRACE"]),
        drop: None,
        capabilities: added_ptrace_mask,
        pid_one: false,
    },
];

/// The default set with the one capability a Fargate task may add in it, which the rows that
/// expect it share one reading of.
fn added_ptrace_mask() -> u64 {
    default_mask() | (1 << SYS_PTRACE_BIT)
}

/// The program every container below runs: it reads the capability mask its kernel publishes
/// and the process id it is, checks each against what its environment says it must be, and ends
/// with the status of the check that failed.
const PROBE: &str = "eff=$(awk '/^CapEff/ {print $2}' /proc/self/status)\n\
                     if [ \"$eff\" != \"$EXPECT_CAPEFF\" ]; then exit 31; fi\n\
                     if [ \"$$\" = \"1\" ]; then pid=one; else pid=other; fi\n\
                     if [ \"$pid\" != \"$EXPECT_PID\" ]; then exit 32; fi\n\
                     exit 0\n";

/// What the row's `linuxParameters` member carries, and `None` for a row that configures none.
fn linux_parameters(row: &Row) -> Option<serde_json::Value> {
    let mut parameters = json!({});
    if row.init {
        parameters["initProcessEnabled"] = json!(true);
    }
    if row.add.is_some() || row.drop.is_some() {
        let mut capabilities = json!({});
        if let Some(add) = row.add {
            capabilities["add"] = json!(add);
        }
        if let Some(dropped) = row.drop {
            capabilities["drop"] = json!(dropped);
        }
        parameters["capabilities"] = capabilities;
    }
    parameters
        .as_object()
        .is_some_and(|members| !members.is_empty())
        .then_some(parameters)
}

/// Register the row's revision and place one task of it, and answer that task's ARN.
async fn place(router: &MultiServiceRouter, family: &str, row: &Row) -> String {
    let case = row.case;
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "command": ["sh", "-c", PROBE],
        "environment": [
            { "name": "EXPECT_CAPEFF", "value": written_mask((row.capabilities)()) },
            { "name": "EXPECT_PID", "value": if row.pid_one { "one" } else { "other" } },
        ],
    });
    if let Some(parameters) = linux_parameters(row) {
        container["linuxParameters"] = parameters;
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
    string(&tasks[0], "taskArn", case)
}

/// RULE: every row's container reads back the process id and the capability set its definition
/// gave it, so its probe ends with [`PROBE_PASSED`] — and a container that read either wrongly
/// ends with the status of the check that failed.
#[tokio::test]
async fn a_container_reads_back_the_process_and_the_capabilities_it_was_given() {
    let router = service();
    create_cluster(&router, CLUSTER, "process status").await;
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("procstatus-{index}");
        let task_arn = place(&router, &family, row).await;
        let stopped = poll_until(
            case,
            "the task to report lastStatus STOPPED",
            || {
                ok(
                    &router,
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
        let reported = present_count(container, "exitCode", case);
        assert_eq!(
            reported,
            Some(PROBE_PASSED),
            "case {case:?}: expected the probe to pass (a status of {WRONG_CAPABILITIES} is the \
             capability mask the container read, {WRONG_PROCESS_ID} the process id it is), \
             expecting CapEff {:?} and the program {} PID 1, got {task}",
            written_mask((row.capabilities)()),
            if row.pid_one { "to be" } else { "not to be" },
        );
    }
}
