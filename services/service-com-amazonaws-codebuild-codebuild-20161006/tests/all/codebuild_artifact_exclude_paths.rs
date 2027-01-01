// SPDX-License-Identifier: CC0-1.0

//! Which files a build's declared artifact is made of once its buildspec EXCLUDES some of
//! them, and what a build whose declaration then names nothing reports.
//!
//! RULE: a buildspec's `artifacts/exclude-paths` is the complement of its `files` — both are
//! path patterns matched against the SAME path, the one relative to the section's
//! `base-directory`, resolved before anything is flattened — so a file any of the exclusions
//! matches is no part of the artifact however `discard-paths` would have stored it, and a
//! declaration whose resolved set is EMPTY uploads nothing: the `UPLOAD_ARTIFACTS` phase
//! fails with the client error CodeBuild states for paths that matched nothing, and the
//! destination is left as it was.
//!
//! The rows span what the rule generalises over: the FORM of the exclusion (a suffix glob
//! across directories, a directory of the tree, one exact path, a name glob, a single scalar
//! rather than a list, a pattern matching nothing, a pattern matching everything), and
//! whether `discard-paths` flattens what is left.
//!
//! The suite drives CodeBuild, S3 and IAM on one engine through the harness
//! [`crate::codebuild_s3_build_output`] owns, because what lands is read out of the bucket
//! the build really wrote to.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::codebuild_s3_build_output::{
    codebuild, codebuild_role, create_bucket, emulator, object_bytes, object_keys, settled,
};

/// What each row's build writes into its working tree before its artifacts are resolved:
/// files at two depths under the base directory, one of them a log, and one log outside it.
const PRODUCED: [(&str, &str); 4] = [
    ("out/alpha/deep/one.txt", "first file"),
    ("out/beta/two.txt", "second file"),
    ("out/beta/scratch.log", "scratch notes"),
    ("notes.log", "outside the base directory"),
];

/// A buildspec whose build phase writes [`PRODUCED`] and whose `artifacts` section declares
/// every file under `out`, with `extra` written into that section (`discard-paths`, the
/// exclusions).
fn buildspec_excluding(extra: &str) -> String {
    let mut spec = String::from("version: 0.2\nphases:\n  build:\n    commands:\n");
    for (path, contents) in PRODUCED {
        let directory = path.rsplit_once('/').map(|(above, _)| above);
        if let Some(directory) = directory {
            spec.push_str(&format!("      - \"mkdir -p {directory}\"\n"));
        }
        spec.push_str(&format!("      - \"printf '%s' '{contents}' > {path}\"\n"));
    }
    spec.push_str("artifacts:\n  base-directory: out\n  files:\n    - '**/*'\n");
    spec.push_str(extra);
    spec
}

/// Create the project `name` whose source carries `buildspec` and whose output goes to
/// `bucket` under `out/build`.
async fn create_project(
    router: &MultiServiceRouter,
    name: &str,
    role_arn: &str,
    buildspec: &str,
    bucket: &str,
) {
    let (status, answer) = codebuild(
        router,
        "CreateProject",
        json!({
            "name": name,
            "source": {"type": "NO_SOURCE", "buildspec": buildspec},
            "artifacts": {
                "type": "S3",
                "location": bucket,
                "path": "out",
                "name": "build",
            },
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": role_arn,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateProject({name:?}) must succeed, got {status} / {answer}"
    );
}

/// Start a build of `project` and look again until it reports itself complete.
async fn settled_build(router: &MultiServiceRouter, project: &str) -> Value {
    let (status, started) = codebuild(router, "StartBuild", json!({"projectName": project})).await;
    assert_eq!(
        status, 200,
        "StartBuild({project:?}): expected 200, got {status} / {started}"
    );
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("StartBuild({project:?}) must mint a build, got {started}"))
        .to_string();
    settled(router, &id).await
}

/// The phase `phase_type` as the build reports it.
fn phase_of(build: &Value, phase_type: &str) -> Value {
    build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|phase| phase["phaseType"] == json!(phase_type))
        .unwrap_or(Value::Null)
}

/// One row of the exclusion table.
struct Row {
    case: &'static str,
    /// What is written into the buildspec's `artifacts` section beside `files` and
    /// `base-directory`.
    extra: &'static str,
    /// The build's terminal status.
    status: &'static str,
    /// The keys the bucket must hold afterwards, in order.
    keys: Vec<&'static str>,
}

/// The `PhaseContext$statusCode` CodeBuild reports when the fault is the build's own
/// declaration rather than a command's.
const CLIENT_ERROR: &str = "CLIENT_ERROR";

/// What CodeBuild states when the artifact paths a buildspec names match nothing to upload,
/// from the service itself rather than a second copy of the sentence.
const NO_MATCHING_PATHS: &str =
    service_com_amazonaws_codebuild_codebuild_20161006::state::NO_MATCHING_ARTIFACT_PATHS_MESSAGE;

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no exclusions at all",
            extra: "",
            status: "SUCCEEDED",
            keys: vec![
                "out/build/alpha/deep/one.txt",
                "out/build/beta/scratch.log",
                "out/build/beta/two.txt",
            ],
        },
        Row {
            case: "a suffix glob across directories, with the paths discarded",
            extra: "  discard-paths: yes\n  exclude-paths:\n    - '**/*.log'\n",
            status: "SUCCEEDED",
            keys: vec!["out/build/one.txt", "out/build/two.txt"],
        },
        Row {
            case: "the same suffix glob with the paths kept",
            extra: "  exclude-paths:\n    - '**/*.log'\n",
            status: "SUCCEEDED",
            keys: vec!["out/build/alpha/deep/one.txt", "out/build/beta/two.txt"],
        },
        Row {
            case: "a whole directory of the tree",
            extra: "  exclude-paths:\n    - 'beta/**/*'\n",
            status: "SUCCEEDED",
            keys: vec!["out/build/alpha/deep/one.txt"],
        },
        Row {
            case: "one exact path",
            extra: "  exclude-paths:\n    - 'beta/scratch.log'\n",
            status: "SUCCEEDED",
            keys: vec!["out/build/alpha/deep/one.txt", "out/build/beta/two.txt"],
        },
        Row {
            case: "a name glob under one directory",
            extra: "  exclude-paths:\n    - 'beta/scratch.*'\n",
            status: "SUCCEEDED",
            keys: vec!["out/build/alpha/deep/one.txt", "out/build/beta/two.txt"],
        },
        Row {
            case: "a single scalar naming one pattern",
            extra: "  exclude-paths: '**/*.log'\n",
            status: "SUCCEEDED",
            keys: vec!["out/build/alpha/deep/one.txt", "out/build/beta/two.txt"],
        },
        Row {
            case: "two patterns, together covering every log and the deep file",
            extra: "  exclude-paths:\n    - '**/*.log'\n    - 'alpha/**/*'\n",
            status: "SUCCEEDED",
            keys: vec!["out/build/beta/two.txt"],
        },
        Row {
            case: "a pattern matching nothing the build produced",
            extra: "  exclude-paths:\n    - '**/*.tmp'\n",
            status: "SUCCEEDED",
            keys: vec![
                "out/build/alpha/deep/one.txt",
                "out/build/beta/scratch.log",
                "out/build/beta/two.txt",
            ],
        },
        Row {
            case: "a pattern covering every match of files",
            extra: "  exclude-paths:\n    - '**/*'\n",
            status: "FAILED",
            keys: vec![],
        },
    ]
}

/// RULE: the files an artifact is made of are the ones `files` names and `exclude-paths`
/// does not, resolved under the `base-directory` before `discard-paths` flattens anything —
/// and a declaration whose resolved set is empty fails the upload and lands nothing.
#[tokio::test]
async fn exclude_paths_drops_its_matches_from_the_uploaded_artifact() {
    let router = emulator();
    let role = codebuild_role(&router, "codebuild-exclude-role").await;

    for (index, row) in rows().into_iter().enumerate() {
        // One bucket per row, so the keys asserted below are this row's whole output.
        let bucket = format!("codebuild-exclude-{index}");
        create_bucket(&router, &bucket).await;
        let project = format!("codebuild-exclude-proj-{index}");
        create_project(
            &router,
            &project,
            &role,
            &buildspec_excluding(row.extra),
            &bucket,
        )
        .await;

        let build = settled_build(&router, &project).await;
        assert_eq!(
            build["buildStatus"],
            json!(row.status),
            "case {:?}: expected buildStatus {}, got {build}",
            row.case,
            row.status
        );
        // Whatever the artifacts came to, the build's own commands ran: the exclusion is a
        // question about the UPLOAD, so the BUILD phase succeeded either way.
        assert_eq!(
            phase_of(&build, "BUILD")["phaseStatus"],
            json!("SUCCEEDED"),
            "case {:?}: the build's commands must have succeeded, got {build}",
            row.case
        );

        let keys = object_keys(&router, &bucket).await;
        let expected: Vec<String> = row.keys.iter().map(|key| (*key).to_string()).collect();
        assert_eq!(
            keys, expected,
            "case {:?}: expected the keys {expected:?}, got {keys:?}",
            row.case
        );
        // What landed holds what the build produced for it, so an exclusion shifted nothing
        // from one key to another.
        for key in &keys {
            let name = key.rsplit_once('/').map_or(key.as_str(), |(_, name)| name);
            let produced = PRODUCED
                .iter()
                .find(|(path, _)| path.ends_with(&format!("/{name}")))
                .map(|(_, contents)| *contents)
                .unwrap_or_default();
            let read = object_bytes(&router, &bucket, key)
                .await
                .map(|bytes| String::from_utf8_lossy(&bytes).to_string());
            assert_eq!(
                read.as_deref(),
                Some(produced),
                "case {:?}: the object {key} must hold what the build wrote, got {read:?}",
                row.case
            );
        }

        let upload = phase_of(&build, "UPLOAD_ARTIFACTS");
        if row.keys.is_empty() {
            // Nothing was left to upload: the phase reports exactly the one client error
            // CodeBuild states for paths that matched nothing.
            assert_eq!(
                (
                    upload["phaseStatus"].clone(),
                    upload["contexts"].clone(),
                ),
                (
                    json!("FAILED"),
                    json!([{"statusCode": CLIENT_ERROR, "message": NO_MATCHING_PATHS}]),
                ),
                "case {:?}: expected the upload to fail with {NO_MATCHING_PATHS:?}, got {build}",
                row.case
            );
        } else {
            assert_eq!(
                upload["phaseStatus"],
                json!("SUCCEEDED"),
                "case {:?}: expected the upload to have succeeded, got {build}",
                row.case
            );
        }
    }
}
