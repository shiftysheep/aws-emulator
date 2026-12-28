// SPDX-License-Identifier: CC0-1.0

//! What the closing `REPORT` line states the invocation USED, as a MEASUREMENT of that run.
//!
//! RULE: `Max Memory Used` on a run's `REPORT` line is the host's own reading of the memory
//! that invocation held — so a handler that allocates a block of N MiB and writes over every
//! page of it is reported to have used at least N MiB and never more than the `MemorySize` the
//! function is configured for, whatever runtime ran it and whether the execution environment
//! was built for this invocation or already standing. A handler that holds nothing of its own
//! is reported at the one-megabyte floor the field is stated in, which is what makes a
//! memory-hungry invocation distinguishable from a cheap one: a figure that did not move with
//! what the handler held would read the same for every run.
//!
//! The rows differ along what the rule generalises over: which RUNTIME ran the handler (the
//! two engines this emulator embeds, each with its own allocator), how much the handler holds
//! (nothing of its own, tens of megabytes, hundreds of them) and whether the invocation built
//! its own execution environment or was served in the one the row's first invocation left
//! standing.
//!
//! What this suite does NOT re-assert, because a sibling suite owns it: the fields the line
//! carries and where the handler's own output sits around it
//! (`invocation_report_memory_used.rs`), and the arithmetic that turns a reading into the
//! field (`state::execution::tests`).
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use base64::Engine as _;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call};
use crate::invocation_log_delivery::{emulator, invoke, NODE_RUNTIME, PYTHON_RUNTIME};
use crate::invoke_request_id::one_invocation_stream_at_a_time;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A well-formed execution role ARN, provisioned in the IAM store this harness mounts.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The field under test on the `REPORT RequestId: <id>\tDuration: … \tMax Memory Used: <m> MB`
/// line, and the unit it is stated in.
const USED_FIELD: &str = "Max Memory Used: ";
/// See [`USED_FIELD`].
const MEGABYTES: &str = " MB";

/// The `MemorySize` every function here is created with, in MB: above every block a row asks
/// its handler to hold, so no row is about the bound and every row's figure is free to state
/// what the run really held.
const MEMORY_SIZE_MB: i64 = 1024;

/// The `Timeout` every function here carries, in seconds: far above what any of these handlers
/// takes on any host, because what is under test is the figure a run is reported with and not
/// how fast a loaded host gets through it.
const TIMEOUT_SECONDS: i64 = 120;

/// The floor the field is stated at for a run that held nothing of its own: a run that executed
/// code held memory, so the smallest figure the field can state is the unit itself.
const FLOOR_MB: i64 = 1;

/// How many bytes one mebibyte is, which a row's block is sized in.
const BYTES_PER_MIB: usize = 1024 * 1024;

/// One row: which runtime runs it and how many mebibytes its handler holds.
struct Row {
    case: &'static str,
    runtime: &'static str,
    held_mib: usize,
}

/// The table. Each row's handler allocates its block and writes one byte into every page of it,
/// so the pages really are the run's however a host accounts for an allocation nothing touched.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a node handler that holds nothing of its own",
            runtime: NODE_RUNTIME,
            held_mib: 0,
        },
        Row {
            case: "a node handler that holds tens of megabytes",
            runtime: NODE_RUNTIME,
            held_mib: 64,
        },
        Row {
            case: "a node handler that holds hundreds of megabytes",
            runtime: NODE_RUNTIME,
            held_mib: 512,
        },
        Row {
            case: "a python handler that holds nothing of its own",
            runtime: PYTHON_RUNTIME,
            held_mib: 0,
        },
        Row {
            case: "a python handler that holds tens of megabytes",
            runtime: PYTHON_RUNTIME,
            held_mib: 64,
        },
    ]
}

/// The handler of a node row: a buffer of `held_mib` mebibytes with every page written over.
fn node_handler(held_mib: usize) -> String {
    format!(
        "exports.handler = async () => {{\n    \
             const held = Buffer.alloc({held_mib} * {BYTES_PER_MIB});\n    \
             for (let at = 0; at < held.length; at += 4096) {{ held[at] = 1; }}\n    \
             return {{ held: held.length }};\n\
         }};"
    )
}

/// The same for a python row, over the standard library's own mutable byte container.
fn python_handler(held_mib: usize) -> String {
    format!(
        "def lambda_handler(event, context):\n    \
             held = bytearray({held_mib} * {BYTES_PER_MIB})\n    \
             for at in range(0, len(held), 4096):\n        \
                 held[at] = 1\n    \
             return {{'held': len(held)}}\n"
    )
}

/// Create the row's function and wait until it reports `Active`.
async fn given_function(router: &MultiServiceRouter, row: &Row, name: &str) {
    crate::event_source_mapping_role_access::given_execution_role(router, row.case, ROLE).await;
    let (handler, package) = if row.runtime.starts_with("python") {
        (
            "lambda_function.lambda_handler",
            crate::synchronous_invoke_run::package(&python_handler(row.held_mib)),
        )
    } else {
        (
            "index.handler",
            crate::node_invoke_run::package(&[("index.js", node_handler(row.held_mib).as_str())]),
        )
    };
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": row.runtime,
            "Handler": handler,
            "Timeout": TIMEOUT_SECONDS,
            "MemorySize": MEMORY_SIZE_MB,
            "Code": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(package) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        row.case,
        created.status,
        created.text()
    );
    await_function_active(router, row.case, name).await;
}

/// The megabytes the `REPORT` line of `log` states the run USED.
fn used_megabytes(case: &str, log: &str) -> i64 {
    let report = log
        .lines()
        .next_back()
        .unwrap_or_else(|| panic!("case {case:?}: expected a log at all, got {log:?}"));
    let field = report
        .split('\t')
        .find(|field| field.starts_with(USED_FIELD))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a {USED_FIELD:?} field, got {report:?}")
        });
    let stated = field
        .strip_prefix(USED_FIELD)
        .and_then(|rest| rest.strip_suffix(MEGABYTES))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the memory used in whole megabytes, got {field:?}")
        });
    stated.parse().unwrap_or_else(|error| {
        panic!("case {case:?}: expected the memory used as an integer, got {stated:?}: {error}")
    })
}

/// RULE (above), over the table: the figure the report states is at least the block the handler
/// held and never more than the memory the function is configured for — for a cold environment
/// and for the standing one the same function's second invocation is served in.
#[tokio::test]
async fn the_report_states_the_memory_each_run_was_measured_holding() {
    let _stream = one_invocation_stream_at_a_time().await;
    for (index, row) in rows().iter().enumerate() {
        let router = emulator();
        let name = format!("report-measured-memory-{index}");
        given_function(&router, row, &name).await;

        // The block the handler holds is what the figure has to cover, and the one-megabyte
        // floor is what a run holding nothing of its own is stated at.
        let owed = i64::try_from(row.held_mib).unwrap_or(i64::MAX).max(FLOOR_MB);
        // Twice: the first invocation BUILDS the execution environment, the second is served
        // in the one it left standing — and a measurement of the run has to cover both.
        for (phase, served_in) in ["a new execution environment", "a standing one"]
            .iter()
            .enumerate()
        {
            let case = format!("{} in {served_in}", row.case);
            let (log, payload) = invoke(&router, &case, &name).await;
            assert_eq!(
                payload,
                json!({ "held": row.held_mib * BYTES_PER_MIB }),
                "case {case:?}: the handler must have returned having held its block, got \
                 {payload} with the log {log:?}"
            );
            let used = used_megabytes(&case, &log);
            assert!(
                used >= owed,
                "case {case:?}: expected the report to state at least the {} MiB the handler \
                 held, got {used} MB (invocation {phase}) in {log:?}",
                row.held_mib
            );
            assert!(
                used <= MEMORY_SIZE_MB,
                "case {case:?}: expected the report to state no more than the configured \
                 {MEMORY_SIZE_MB} MB, got {used} MB in {log:?}"
            );
        }
    }
}
