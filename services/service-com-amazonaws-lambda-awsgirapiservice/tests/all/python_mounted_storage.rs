// SPDX-License-Identifier: CC0-1.0

//! The WRITABLE FILESYSTEMS a caller mounts into one `python3.x` execution environment
//! (`state::execution::guest_ephemeral`), driven at the engine the way a run of a function is.
//!
//! THE RULE under test: an execution environment serves the writable filesystems its host
//! mounted into it beside the one writable directory of its own storage — each at its own
//! absolute path, each a MOUNT POINT of its own (a program asking whether it is one is told it
//! is, and the device a reading of it reports is not the device of the directory it sits in),
//! each as large as the filesystem it IS, and each readable and writable with ordinary
//! filesystem calls. An environment the host mounted NOTHING into has the one writable
//! directory alone, so such a path is as unreachable as it ever was: this widens what an
//! environment has and takes nothing away.
//!
//! The rows span what the rule generalises over: HOW MANY filesystems the host mounts (none,
//! one, two), WHERE each is mounted, and HOW LARGE each one is (a gibibyte, a mebibyte, and a
//! size far past the storage this host really holds) — the storage root's own reading is
//! asserted in every row, because what a mount reports is its own and not the root's.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::package::PackageModule;
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::python::{
    run_against_rooted_within, GuestEnvironment, MountedStorage, Run, LAMBDA_STORAGE_ROOT,
};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    Budget, Clock, Completion, Finished, RUN_STACK_BYTES,
};

/// The module one run's package holds, and the handler it is entered through.
const MODULE: &str = "lambda_function.py";
/// See [`MODULE`].
const HANDLER: &str = "lambda_function.handler";

/// How large the ephemeral storage of every run here is, which is what a reading of the storage
/// ROOT reports however much is mounted beside it: the smallest `EphemeralStorage.Size` a
/// function may have ("the size of the function's /tmp directory in MB", from 512 to 10,240), in
/// bytes.
const EPHEMERAL_BYTES: u64 = 512 * 1024 * 1024;

/// A memory ceiling no row here can reach: the largest `MemorySize` a function may have
/// (`smithy_query(query="shape", shape="MemorySize")`: `@range(min: 128, max: 32768)`), in
/// bytes. The ceiling is read from the whole PROCESS as well as from the run, and in a test
/// binary running many suites at once that growth is other suites' and no row's own.
const CEILING_OUT_OF_REACH: u64 = 32_768 * 1024 * 1024;

/// What one gibibyte and one mebibyte are, which the sizes below are stated in.
const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

/// The handler every row runs: for each path the event names it reports whether that path is a
/// mount point, the device a reading of it answers, how large the filesystem there is, and what
/// writing a file under it and reading it back came to — so what is asserted is what the
/// environment answered the guest.
const HANDLER_SOURCE: &str = r#"
import os


def _seen(path):
    seen = {}
    try:
        seen["mounted"] = os.path.ismount(path)
    except OSError as error:
        seen["mounted"] = repr(error)
    try:
        seen["device"] = os.lstat(path).st_dev
    except OSError as error:
        seen["device"] = repr(error)
    try:
        above = os.path.dirname(path.rstrip("/")) or "/"
        seen["parent_device"] = os.lstat(above).st_dev
    except OSError as error:
        seen["parent_device"] = repr(error)
    try:
        held = os.statvfs(path)
        seen["total_bytes"] = held.f_frsize * held.f_blocks
    except OSError as error:
        seen["total_bytes"] = repr(error)
    at = path.rstrip("/") + "/written-here"
    try:
        with open(at, "w") as handle:
            handle.write("the guest wrote this")
        with open(at) as handle:
            seen["read_back"] = handle.read()
    except OSError as error:
        seen["read_back"] = repr(error)
    return seen


def handler(event, context):
    return {str(path): _seen(str(path)) for path in event["paths"]}
"#;

/// A budget large enough for any handler here, with every bound a row is not about out of its
/// reach.
fn budget() -> Budget {
    Budget {
        wall_clock: Duration::from_secs(5),
        steps: 2_000_000,
        memory_bytes: CEILING_OUT_OF_REACH,
        ephemeral_bytes: EPHEMERAL_BYTES,
        log_bytes: 16 * 1024,
        response_bytes: 64 * 1024,
        recursion_limit: 2_000,
    }
}

/// Run the handler with `mounted` mounted into its environment, asking it about `paths`.
///
/// The answer is waited for on the run's own thread, with no span of this host's time bounding
/// the wait: every bound of the run is held inside it.
fn ran(case: &str, mounted: Vec<MountedStorage>, paths: &[&str]) -> Finished {
    let modules = vec![PackageModule {
        path: MODULE.to_string(),
        source: HANDLER_SOURCE.to_string(),
    }];
    let event = json!({ "paths": paths }).to_string();
    let (answered, answer) = mpsc::channel();
    thread::Builder::new()
        .stack_size(RUN_STACK_BYTES)
        .spawn(move || {
            let environment = BTreeMap::new();
            let finished = run_against_rooted_within(
                &Run {
                    modules: &modules,
                    handler: HANDLER,
                    environment: &environment,
                    architecture:
                        service_com_amazonaws_lambda_awsgirapiservice::state::DEFAULT_ARCHITECTURE,
                    event: Some(&event),
                    request_id: "11111111-2222-3333-4444-555555555555",
                    invoked_function_arn: "arn:aws:lambda:us-west-2:000000000000:function:probe",
                    client_context: None,
                    tenant_id: None,
                    cognito_identity: None,
                    budget: budget(),
                    // These runs are about the environment's own filesystems: no seam, no
                    // durable execution and no network file system stands behind them.
                    aws: None,
                    durable: None,
                    file_systems: &[],
                },
                // A clock whose span this host's speed cannot spend, so what a row answers is
                // the environment's own filesystems and never a deadline.
                &Clock::still(),
                LAMBDA_STORAGE_ROOT,
                &GuestEnvironment::default().mounting(mounted),
            );
            let _ = answered.send(finished);
        })
        .unwrap_or_else(|error| panic!("case {case:?}: a run thread: {error}"));
    answer.recv().unwrap_or_else(|_| {
        panic!("case {case:?}: the run's own thread ended without answering")
    })
}

/// The JSON the handler returned, or a panic naming what the run came to instead.
fn returned(finished: &Finished, case: &str) -> Value {
    match &finished.completion {
        Completion::Returned(payload) => serde_json::from_str(payload)
            .unwrap_or_else(|_| panic!("case {case:?}: expected JSON, got {payload:?}")),
        other => panic!("case {case:?}: expected the handler's own answer, got {other:?}"),
    }
}

/// One row: what the host mounts into the environment, and what the guest must find.
struct Row {
    case: &'static str,
    /// The filesystems mounted into the environment, as `(path, size in bytes)`.
    mounted: Vec<(&'static str, u64)>,
    /// A path on NO filesystem of the environment, which stays unreachable.
    unreachable: &'static str,
}

/// An environment serves every filesystem its host mounted into it, each as the filesystem it
/// is, and nothing else becomes reachable.
#[test]
fn an_environment_serves_the_filesystems_its_host_mounted_into_it() {
    let rows = vec![
        Row {
            case: "nothing mounted at all, which is a function's own environment",
            mounted: Vec::new(),
            unreachable: "/mnt/workspace",
        },
        Row {
            case: "one filesystem of a gibibyte",
            mounted: vec![("/mnt/workspace", GIB)],
            unreachable: "/mnt/elsewhere",
        },
        Row {
            case: "two filesystems, of a mebibyte and of three gibibytes",
            mounted: vec![("/mnt/state", MIB), ("/mnt/archive", 3 * GIB)],
            unreachable: "/var/data",
        },
        Row {
            case: "a filesystem larger than this host really holds",
            mounted: vec![("/mnt/wide", 64 * GIB)],
            unreachable: "/mnt/wide-elsewhere",
        },
    ];
    for row in rows {
        let case = row.case;
        let mut paths: Vec<&str> = vec![LAMBDA_STORAGE_ROOT];
        paths.extend(row.mounted.iter().map(|(path, _)| *path));
        paths.push(row.unreachable);
        let mounted: Vec<MountedStorage> = row
            .mounted
            .iter()
            .map(|(path, size_bytes)| MountedStorage {
                path: (*path).to_string(),
                size_bytes: *size_bytes,
            })
            .collect();
        let finished = ran(case, mounted, &paths);
        let answered = returned(&finished, case);

        // The storage ROOT is the environment's own, whatever is mounted beside it.
        let root = &answered[LAMBDA_STORAGE_ROOT];
        assert_eq!(
            root["total_bytes"].as_u64(),
            Some(EPHEMERAL_BYTES),
            "case {case:?}: expected the storage root to report its own size, got {root}"
        );
        assert_eq!(
            root["read_back"].as_str(),
            Some("the guest wrote this"),
            "case {case:?}: expected the storage root to be writable, got {root}"
        );

        for (path, size_bytes) in &row.mounted {
            let seen = &answered[*path];
            assert_eq!(
                seen["mounted"].as_bool(),
                Some(true),
                "case {case:?}: expected {path} to be a mount point, got {seen}"
            );
            assert_eq!(
                seen["total_bytes"].as_u64(),
                Some(*size_bytes),
                "case {case:?}: expected the filesystem at {path} to report {size_bytes} bytes, \
                 got {seen}"
            );
            assert_eq!(
                seen["read_back"].as_str(),
                Some("the guest wrote this"),
                "case {case:?}: expected {path} to be writable, got {seen}"
            );
            let device = seen["device"].as_i64();
            assert!(
                device.is_some() && device != seen["parent_device"].as_i64(),
                "case {case:?}: expected the filesystem at {path} to report a device of its \
                 own, got {seen}"
            );
            assert_ne!(
                device,
                root["device"].as_i64(),
                "case {case:?}: expected {path} to report a device of its own rather than the \
                 storage root's, got {seen}"
            );
        }

        // A path on no filesystem of the environment is as unreachable as it was.
        let nowhere = &answered[row.unreachable];
        assert!(
            nowhere["read_back"].as_str().is_some_and(|reported| reported != "the guest wrote this"),
            "case {case:?}: expected {} to stay unreachable, got {nowhere}",
            row.unreachable
        );
    }
}
