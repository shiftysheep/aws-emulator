// SPDX-License-Identifier: CC0-1.0

//! What a BATCH build is made of: the builds it fans out into, and when it is finished with
//! them — driven over the wire the router serves through the harness
//! [`super::project_build_lifecycle`] owns.
//!
//! Two rules, over the same batch:
//!
//! * a batch build is made of ITS BUILDS, so it is not finished while one of them is still in
//!   flight: `buildBatchStatus` stays `IN_PROGRESS` until the last of them ends, and the
//!   status the batch ends with is the one they settled on. A batch declared finished while a
//!   build of it was still running would report a FAILURE of builds that had not failed, since
//!   the only status a build that has not ended reports is `IN_PROGRESS`;
//! * the group the batch runs its SOURCE DOWNLOAD in builds nothing of the project — it
//!   fetches the source the declared builds are built from — so it produces no output artifact
//!   and uploads to no destination, whatever destination the project is bound for. A build
//!   with an output destination whose specification declares no artifact fails on the upload,
//!   so giving that group the batch's own destination would fail every batch of a project that
//!   stores its output in a bucket.
//!
//! The suite drives a batch whose groups form a DEPENDENCY CHAIN, so its builds are paced
//! across several spans and the batch is read while some of them are still running.

use serde_json::{json, Value};

use crate::project_build_lifecycle::{
    batch_enabled, call, create_project, emulator, merged, LOOK_AGAIN_AFTER, SETTLE_DEADLINE,
};

/// The identifier of the group a batch runs its source download in, from the service itself —
/// the group no batchspec declares.
const SOURCE_DOWNLOAD: &str =
    service_com_amazonaws_codebuild_codebuild_20161006::state::SOURCE_DOWNLOAD_IDENTIFIER;

/// A buildspec whose batch section declares three builds in a chain — `base`, then `middle`
/// behind it, then `leaf` behind that — and whose build phase writes the file its `artifacts`
/// section declares, so a build of it has something to upload wherever it is bound.
fn chained_buildspec() -> String {
    [
        "version: 0.2",
        "batch:",
        "  build-graph:",
        "    - identifier: base",
        "    - identifier: middle",
        "      depend-on:",
        "        - base",
        "    - identifier: leaf",
        "      depend-on:",
        "        - middle",
        "phases:",
        "  build:",
        "    commands:",
        "      - \"printf '%s' built > out.txt\"",
        "artifacts:",
        "  files:",
        "    - out.txt",
    ]
    .join("\n")
}

/// Read one batch build back, asserting the read succeeded.
async fn read_batch(router: &smithy_server_runtime::MultiServiceRouter, id: &str) -> Value {
    let (status, body) = call(router, "BatchGetBuildBatches", json!({"ids": [id]})).await;
    assert_eq!(
        status, 200,
        "BatchGetBuildBatches {id}: expected 200, got {status} with {body}"
    );
    body["buildBatches"][0].clone()
}

/// The `(identifier, buildStatus)` pairs the batch's groups report.
fn group_statuses(batch: &Value) -> Vec<(String, String)> {
    batch["buildGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|group| {
            (
                group["identifier"].as_str().unwrap_or_default().to_string(),
                group["currentBuildSummary"]["buildStatus"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: a batch build stays `IN_PROGRESS` while a build of it is in flight, and the group it
/// runs its source download in produces no artifact — so a batch bound for a bucket is not
/// failed by the one build of it that was never meant to produce output.
#[tokio::test]
async fn a_batch_is_not_finished_while_a_build_of_it_is_still_running() {
    let router = emulator();
    // The project is bound for a BUCKET, which is what makes the source-download group's
    // destination observable: a group given the batch's own destination would fail its
    // upload, since the specification that group runs declares no artifact.
    create_project(
        &router,
        "batch-in-flight",
        merged(
            json!({
                "source": {"type": "NO_SOURCE", "buildspec": chained_buildspec()},
                "artifacts": {"type": "NO_ARTIFACTS"},
            }),
            batch_enabled(),
        ),
    )
    .await;

    let (status, started) = call(
        &router,
        "StartBuildBatch",
        json!({"projectName": "batch-in-flight"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "StartBuildBatch: expected 200, got {status} with {started}"
    );
    let id = started["buildBatch"]["id"]
        .as_str()
        .expect("a batch build id")
        .to_string();

    // Every read until the batch reports itself complete: none of them may report a terminal
    // status, because a build of the batch is still running at each of them.
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    let mut reads = 0usize;
    let settled = loop {
        let batch = read_batch(&router, &id).await;
        if batch["complete"] == json!(true) {
            break batch;
        }
        reads += 1;
        assert_eq!(
            batch["buildBatchStatus"],
            json!("IN_PROGRESS"),
            "a batch whose builds are still running is still in progress, got {batch}"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "the batch never reported itself complete, last read {batch}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };
    assert!(
        reads > 0,
        "expected the batch to be read at least once while its builds ran, got {settled}"
    );

    // What its builds settled on is what the batch reports: every group of this batch builds
    // a specification whose commands succeed, so the batch succeeded.
    let statuses = group_statuses(&settled);
    for (identifier, status) in &statuses {
        assert_eq!(
            status, "SUCCEEDED",
            "group {identifier:?}: expected the build of it to have succeeded, got {settled}"
        );
    }
    assert!(
        statuses
            .iter()
            .any(|(identifier, _)| identifier == SOURCE_DOWNLOAD),
        "expected the batch to report its own source-download group, got {settled}"
    );
    assert_eq!(
        settled["buildBatchStatus"],
        json!("SUCCEEDED"),
        "expected the batch to take the status its builds settled on, got {settled}"
    );
    assert_eq!(
        settled["currentPhase"],
        json!("SUCCEEDED"),
        "a settled batch sits in the phase of its own outcome, got {settled}"
    );
}

/// RULE, for the destination: the source-download group's build uploads to NONE, so it
/// succeeds for a project bound for a bucket whose declared builds upload to it.
#[tokio::test]
async fn the_source_download_group_uploads_to_no_destination() {
    let router = emulator();
    create_project(
        &router,
        "batch-bound-for-a-bucket",
        merged(
            json!({
                "source": {"type": "NO_SOURCE", "buildspec": chained_buildspec()},
                "artifacts": {"type": "S3", "location": "batch-output", "name": "bundle"},
            }),
            batch_enabled(),
        ),
    )
    .await;
    let (status, started) = call(
        &router,
        "StartBuildBatch",
        json!({"projectName": "batch-bound-for-a-bucket"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "StartBuildBatch: expected 200, got {status} with {started}"
    );
    let id = started["buildBatch"]["id"]
        .as_str()
        .expect("a batch build id")
        .to_string();

    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    let settled = loop {
        let batch = read_batch(&router, &id).await;
        if batch["complete"] == json!(true) {
            break batch;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the batch never reported itself complete, last read {batch}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };

    let statuses = group_statuses(&settled);
    let source_download = statuses
        .iter()
        .find(|(identifier, _)| identifier == SOURCE_DOWNLOAD)
        .unwrap_or_else(|| panic!("expected a source-download group, got {settled}"));
    assert_eq!(
        source_download.1, "SUCCEEDED",
        "the build the batch runs for its own source download produces no artifact, so it \
         succeeds whatever destination the project is bound for, got {settled}"
    );
    let build_arn = settled["buildGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|group| group["identifier"] == json!(SOURCE_DOWNLOAD))
        .and_then(|group| {
            group["currentBuildSummary"]["arn"]
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_default();
    let (status, builds) = call(&router, "BatchGetBuilds", json!({"ids": [build_arn]})).await;
    assert_eq!(
        status, 200,
        "BatchGetBuilds: expected 200, got {status} with {builds}"
    );
    assert_eq!(
        builds["builds"][0]["artifacts"]["type"],
        json!("no_artifacts"),
        "the source-download build produces no output artifact, got {builds}"
    );
}
