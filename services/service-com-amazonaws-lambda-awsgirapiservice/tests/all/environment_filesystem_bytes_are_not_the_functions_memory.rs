// SPDX-License-Identifier: CC0-1.0

//! What a function's execution environment holds as its READ-ONLY FILESYSTEM — the deployment
//! package Lambda extracts into `/var/task` and the layers it extracts into `/opt` — is not the
//! memory that function is configured with.
//!
//! RULE: `MemorySize` is "the amount of memory available to your function at runtime", so it
//! bounds what the function's own code HOLDS while it runs. What the package and the layers
//! carry is a filesystem the environment presents, bounded by the unzipped deployment package
//! quota (250 MB, layers included) instead — so a function whose package and layers hold far
//! more bytes than its `MemorySize` is built, runs, reads those files and answers its caller.
//! An environment that charged them to the run ends it before a line of the handler is read,
//! and an asynchronous caller — a CloudFormation custom resource among them — is then never
//! answered at all.
//!
//! That is the shape of every provider a CDK `BucketDeployment` deploys: the construct
//! configures the smallest memory size there is and attaches a layer that ships a whole
//! bundled command-line tool, which is a tree far larger than that.
//!
//! The OTHER half of the rule — a handler that holds more than its own ceiling IS ended, and
//! only for memory it holds itself — is owned by sibling suites
//! (`invocation_memory_attribution.rs`, `released_run_memory_is_not_charged.rs`), so no row
//! here re-asserts it.
//!
//! The rows differ along what the rule generalises over: WHERE those bytes are (a layer, the
//! deployment package, both at once), how far past the configured memory they go, and how many
//! entries carry them. Every row drives the wire — `PublishLayerVersion` and `CreateFunction`
//! from Amazon S3 objects, as a toolkit stages them, then `Invoke` — and the handler REPORTS
//! what the environment's own filesystem holds at those paths, so a row whose mounts never
//! arrived fails here.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{create_function, make_activation_due, send, Answer, ROLE};
use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};
use crate::node_invoke_run::package;
use crate::s3_package_source::{emulator, publish_layer_version, s3_ok};

/// The bucket every row stages its archives in. Each row builds an emulator of its own, so the
/// name is shared and the state is not.
const BUCKET: &str = "environment-filesystem-archives";

/// The runtime every function here is configured with, and the one the layers declare.
const RUNTIME: &str = "python3.12";

/// The `Timeout` every function here carries, in seconds. Generous on purpose: what is under
/// test is WHAT the run answered, never how fast a loaded host got through it, and the suites
/// of this target share the emulator's run slots.
const FUNCTION_TIMEOUT_SECONDS: i64 = 60;

/// The smallest `MemorySize` the model allows (`smithy_query(query="shape",
/// shape="MemorySize")`: `@range(min: 128, max: 32768)`) — the one the CDK construct whose
/// provider ships a bundled CLI configures, and the one every row below is configured with, so
/// each row's mounts are larger than the memory its function has.
const MEMORY_SIZE_MB: i64 = 128;

/// How many bytes one filler entry of a mount holds.
const ENTRY_BYTES: usize = 4 * 1024 * 1024;

/// How many characters of a file the handler reads back, which is the marker each filler entry
/// opens with.
const MARKER_CHARS: usize = 16;

/// How many times an invocation is re-driven while the answer reports one of this test binary's
/// own HOST BOUNDS instead of a run of the handler, and how long one of those waits before the
/// next ([`is_host_bound`]).
const HOST_BOUND_ATTEMPTS: usize = 6;
const BEFORE_RETRYING: Duration = Duration::from_millis(250);

/// The header `Invoke$FunctionError` is bound to (`httpHeader: X-Amz-Function-Error`).
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";

/// The handler every row runs: it reports what the environment's own filesystem holds at each
/// path the event names — the size a `stat` of it reports and the characters it opens with — so
/// what the row asserts is a file of the mount really being there and readable.
const READS_WHAT_THE_MOUNTS_HOLD: &str = r#"
import os


def lambda_handler(event, context):
    held = {}
    for path in event["read"]:
        with open(path) as reading:
            head = reading.read(event["head"])
        held[path] = [os.path.getsize(path), head]
    return {"held": held}
"#;

/// The marker the filler entry `index` of `mount` opens with: [`MARKER_CHARS`] characters
/// naming which entry of which mount it is.
fn marker(mount: &str, index: usize) -> String {
    let named = format!("# {mount}{index:04}");
    format!("{named:<MARKER_CHARS$}")
}

/// One filler entry of a mount: its marker, then padding to [`ENTRY_BYTES`] — bytes a mount
/// carries and nothing imports, which is what a bundled tool's own tree is to a handler that
/// runs one file of it.
fn filler(mount: &str, index: usize) -> String {
    let mut held = marker(mount, index);
    held.push_str(&"x".repeat(ENTRY_BYTES - held.len()));
    held
}

/// The path the filler entry `index` of the layer is mounted at, and the entry it is archived
/// under: a layer's content is extracted into `/opt`.
fn layer_entry(index: usize) -> (String, String) {
    (
        format!("python/filler/layer{index:04}.py"),
        format!("/opt/python/filler/layer{index:04}.py"),
    )
}

/// The same for a filler entry of the deployment package, which is extracted into `/var/task`.
fn package_entry(index: usize) -> (String, String) {
    (
        format!("filler/task{index:04}.py"),
        format!("/var/task/filler/task{index:04}.py"),
    )
}

/// One row: how many filler entries each of the two mounts carries.
struct Row {
    case: &'static str,
    /// The entries the function's own deployment package carries beside its handler module.
    package_entries: usize,
    /// The entries the layer carries, or none at all for a function that has no layer.
    layer_entries: usize,
}

/// Every row's mounts hold more than [`MEMORY_SIZE_MB`], and together stay inside the unzipped
/// deployment package quota the real service bounds them by ("250 MB (unzipped), including
/// layers").
const ROWS: &[Row] = &[
    // The construct's own shape: the smallest memory size there is, and a layer shipping a tree
    // far larger than it.
    Row {
        case: "a layer that ships more bytes than the function's memory",
        package_entries: 0,
        layer_entries: 40,
    },
    // The same bytes in the function's OWN package, and no layer at all: the rule is about the
    // environment's filesystem, so which mount carries them does not change it.
    Row {
        case: "a deployment package larger than the function's memory",
        package_entries: 36,
        layer_entries: 0,
    },
    // Both mounts at once, each on its own smaller than the configured memory and together far
    // past it.
    Row {
        case: "a package and a layer that are together far past it",
        package_entries: 8,
        layer_entries: 28,
    },
];

/// Stage `bytes` under `key`, as a toolkit stages an archive before it deploys one.
async fn staged(router: &MultiServiceRouter, case: &str, key: &str, bytes: &[u8]) {
    s3_ok(router, case, "PUT", &format!("/{BUCKET}/{key}"), bytes).await;
}

/// Publish the row's layer out of the staged object and answer its version ARN.
async fn given_layer(router: &MultiServiceRouter, case: &str, name: &str, key: &str) -> String {
    let published = publish_layer_version(
        router,
        name,
        &json!({
            "Content": { "S3Bucket": BUCKET, "S3Key": key },
            "CompatibleRuntimes": [RUNTIME],
        }),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {case:?}: expected PublishLayerVersion to answer 201, got {} {}",
        published.status,
        String::from_utf8_lossy(&published.body)
    );
    published.json()["LayerVersionArn"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case {case:?}: expected a LayerVersionArn in {}", published.json()))
}

/// Create the row's function from the staged package, carrying `layers`, and bring the
/// activation the CLOCK owes it forward.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    key: &str,
    layers: &[String],
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": "lambda_function.lambda_handler",
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "MemorySize": MEMORY_SIZE_MB,
            "Layers": layers,
            "Code": { "S3Bucket": BUCKET, "S3Key": key },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `Invoke` the function and answer what came back, re-driven while the answer reports one of
/// this test binary's own host bounds instead of a run of the handler.
async fn invoked(router: &MultiServiceRouter, name: &str, event: &Value) -> Answer {
    let mut answered = invoked_once(router, name, event).await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answered.status, &String::from_utf8_lossy(&answered.body)) {
            break;
        }
        tokio::time::sleep(BEFORE_RETRYING).await;
        answered = invoked_once(router, name, event).await;
    }
    answered
}

/// One `Invoke` request, as it came back.
async fn invoked_once(router: &MultiServiceRouter, name: &str, event: &Value) -> Answer {
    send(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the event serializes"),
        &[],
    )
    .await
}

/// The whole rule, driven end to end: a function whose mounts hold more than its `MemorySize`
/// runs, reads them, and answers.
#[tokio::test]
async fn a_function_whose_mounts_outweigh_its_memory_still_runs() {
    let _stream = one_invocation_stream_at_a_time().await;
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = emulator(&engine);
        s3_ok(&router, case, "PUT", &format!("/{BUCKET}"), &[]).await;

        // The deployment package: the handler module and whatever filler this row's package
        // carries beside it.
        let package_filler: Vec<(String, String)> = (0..row.package_entries)
            .map(|entry| {
                let (archived, _) = package_entry(entry);
                (archived, filler("task", entry))
            })
            .collect();
        let mut entries: Vec<(&str, &str)> = vec![(
            "lambda_function.py",
            READS_WHAT_THE_MOUNTS_HOLD,
        )];
        entries.extend(
            package_filler
                .iter()
                .map(|(path, held)| (path.as_str(), held.as_str())),
        );
        let package_key = format!("packages/row{index}.zip");
        staged(&router, case, &package_key, &package(&entries)).await;

        // ... and the layer, for a row whose function carries one.
        let mut layers: Vec<String> = Vec::new();
        if row.layer_entries > 0 {
            let layer_filler: Vec<(String, String)> = (0..row.layer_entries)
                .map(|entry| {
                    let (archived, _) = layer_entry(entry);
                    (archived, filler("layer", entry))
                })
                .collect();
            let entries: Vec<(&str, &str)> = layer_filler
                .iter()
                .map(|(path, held)| (path.as_str(), held.as_str()))
                .collect();
            let layer_key = format!("layers/row{index}.zip");
            staged(&router, case, &layer_key, &package(&entries)).await;
            layers.push(
                given_layer(
                    &router,
                    case,
                    &format!("bundled-tree-row{index}"),
                    &layer_key,
                )
                .await,
            );
        }

        let function = format!("mounts-outweigh-memory-row{index}");
        given_function(&router, &engine, case, &function, &package_key, &layers).await;

        // WHICH files the handler reads back: the first and the last entry of every mount this
        // row's environment has, so a mount that arrived in part fails the row too.
        let mut read: Vec<String> = Vec::new();
        let mut expected: Vec<(String, String)> = Vec::new();
        for entry in [0, row.package_entries.saturating_sub(1)] {
            if row.package_entries > 0 {
                let (_, at) = package_entry(entry);
                read.push(at.clone());
                expected.push((at, marker("task", entry)));
            }
        }
        for entry in [0, row.layer_entries.saturating_sub(1)] {
            if row.layer_entries > 0 {
                let (_, at) = layer_entry(entry);
                read.push(at.clone());
                expected.push((at, marker("layer", entry)));
            }
        }

        let answered = invoked(
            &router,
            &function,
            &json!({ "read": read, "head": MARKER_CHARS }),
        )
        .await;
        let body = String::from_utf8_lossy(&answered.body).to_string();
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected Invoke to answer 200, got {} {body}",
            answered.status
        );
        assert_eq!(
            answered.header(FUNCTION_ERROR_HEADER),
            None,
            "case {case:?}: expected the run to be the handler's own, got {body}"
        );
        let held = answered.json()["held"].clone();
        for (path, marker) in &expected {
            assert_eq!(
                held[path][0],
                json!(ENTRY_BYTES),
                "case {case:?}: expected {path:?} to report the size the mount holds, got {held}"
            );
            assert_eq!(
                held[path][1],
                json!(marker),
                "case {case:?}: expected {path:?} to open with its own marker, got {held}"
            );
        }
    }
}
