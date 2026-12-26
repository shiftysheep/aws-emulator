// SPDX-License-Identifier: CC0-1.0

//! WHERE a build's output objects land in the bucket its artifacts name, and what the build
//! then reports as their location.
//!
//! RULE under test: the destination composes the key from its own members —
//! `ProjectArtifacts$path` ("the path to the output artifact"), `$namespaceType` (`BUILD_ID`
//! "include[s] the build ID in the location of the build output artifact", `NONE` does not),
//! `$name` ("the name of the output artifact object"; "if you set the name to be a forward
//! slash … the artifact is stored in the root of the output bucket") and `$packaging` (`ZIP`
//! for "a ZIP file that contains the build output", one object; `NONE`, the default, for "a
//! folder that contains the build output"). AWS states the composition itself: "if path is set
//! to MyArtifacts, namespaceType is set to BUILD_ID, and name is set to MyArtifact.zip, then the
//! output artifact is stored in MyArtifacts/<build-ID>/MyArtifact.zip". The BUILD the namespace
//! names is the build's own half of its id — the uuid behind the `<projectName>:` prefix every
//! id this service mints carries, the same half that names the stream the build's output is
//! delivered to — because a build's id also carries the project it belongs to, and the project
//! is not part of where its output goes. `Build$artifacts.location` then addresses what was put
//! there: the folder an unzipped destination left, or the single object a zipped one produced.
//!
//! Three services have to agree for that to hold — CodeBuild runs the build, Amazon S3 holds the
//! objects, IAM holds the role the build runs as — so this suite mounts all three on ONE engine,
//! the way the assembled emulator does, and reads what arrived through Amazon S3's own reads
//! rather than out of CodeBuild.
//!
//! The rows span what the rule generalises over: whether a path is stated, whether an artifact
//! name is stated and which one, whether the namespace is asked for, and the packaging that
//! decides whether the output is one object or a folder of them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, emulator, keys_held, s3};
use super::build_log_delivery::{
    codebuild, project_body, role_stating, settled_build, LOG_ACTIONS,
};

/// What the build's one command writes into its artifact file, so the object at the
/// destination can be told from an empty one.
const MARKER: &str = "namespaced";

/// A buildspec that writes the marker into one file at the build's root and declares that file
/// as the build's artifact.
fn buildspec() -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      \
         - \"printf '%s' '{MARKER}' > result.txt\"\nartifacts:\n  files:\n    - result.txt\n"
    )
}

/// One row of the namespace table.
struct Row {
    case: &'static str,
    /// The `artifacts` the project is created with, beside its bucket and type.
    artifacts: Value,
    /// The key the build's one object must land at. `{uuid}` stands for the build's own half of
    /// its id and `{project}` for the project's name, which is the artifact name CodeBuild
    /// derives for a destination that names none.
    key: &'static str,
    /// The key `Build$artifacts.location` must address — the folder the objects went in, or the
    /// single object a zipped destination produced.
    location: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the build's namespace under a path, with a named artifact",
            artifacts: json!({"path": "MyArtifacts", "name": "out", "namespaceType": "BUILD_ID"}),
            key: "MyArtifacts/{uuid}/out/result.txt",
            location: "MyArtifacts/{uuid}/out",
        },
        Row {
            case: "the build's namespace with no path at all",
            artifacts: json!({"name": "out", "namespaceType": "BUILD_ID"}),
            key: "{uuid}/out/result.txt",
            location: "{uuid}/out",
        },
        Row {
            case: "the build's namespace with no artifact name, which derives the project's",
            artifacts: json!({"namespaceType": "BUILD_ID"}),
            key: "{uuid}/{project}/result.txt",
            location: "{uuid}/{project}",
        },
        Row {
            case: "the build's namespace with the name that asks for the bucket's root",
            artifacts: json!({"name": "/", "namespaceType": "BUILD_ID"}),
            key: "{uuid}/result.txt",
            location: "{uuid}",
        },
        Row {
            case: "the build's namespace, zipped into one object",
            artifacts: json!({
                "path": "MyArtifacts",
                "name": "MyArtifact.zip",
                "namespaceType": "BUILD_ID",
                "packaging": "ZIP",
            }),
            key: "MyArtifacts/{uuid}/MyArtifact.zip",
            location: "MyArtifacts/{uuid}/MyArtifact.zip",
        },
        Row {
            case: "a destination that asks for no namespace",
            artifacts: json!({"path": "MyArtifacts", "name": "out", "namespaceType": "NONE"}),
            key: "MyArtifacts/out/result.txt",
            location: "MyArtifacts/out",
        },
        Row {
            case: "a destination that states no namespace type, which includes none",
            artifacts: json!({"path": "MyArtifacts", "name": "out"}),
            key: "MyArtifacts/out/result.txt",
            location: "MyArtifacts/out",
        },
    ]
}

/// The build's own half of its id: the uuid after the `<projectName>:` prefix every id this
/// service mints carries.
///
/// Read here rather than through the crate's own reader on purpose: the expectation a row
/// asserts has to be derived independently of the composition under test, or the assertion
/// would only re-state whatever that composition does.
fn uuid_half(build_id: &str) -> String {
    build_id
        .rsplit_once(':')
        .map_or(build_id, |(_, uuid)| uuid)
        .to_string()
}

/// The role every build of this suite runs as: one that may deliver its log and put its output.
async fn namespace_role(router: &MultiServiceRouter, name: &str) -> String {
    role_stating(
        router,
        name,
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
            {"Effect": "Allow", "Action": "s3:PutObject", "Resource": "*"},
        ]),
    )
    .await
}

/// RULE: the namespace a destination asks the build for is the build's own half of its id, so
/// the object lands — and `artifacts.location` addresses — that half and not the whole id; a
/// destination that asks for none composes no such segment.
#[tokio::test]
async fn a_builds_artifact_namespace_is_the_builds_own_half_of_its_id() {
    let router = emulator();
    let role = namespace_role(&router, "codebuild-namespace-role").await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // One bucket per row, so the keys asserted below are this row's whole output.
        let bucket = format!("codebuild-namespace-{index}");
        create_bucket(case, &router, &bucket).await;
        let project = format!("codebuild-namespace-proj-{index}");
        let mut artifacts = row.artifacts.clone();
        if let Value::Object(members) = &mut artifacts {
            members.insert("type".to_string(), json!("S3"));
            members.insert("location".to_string(), json!(bucket.clone()));
        }
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(&project, &role, &buildspec(), json!({"artifacts": artifacts})),
        )
        .await;

        let build = settled_build(&router, case, &project).await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build must succeed to have uploaded anything, got {build}"
        );
        let id = build["id"].as_str().unwrap_or_default().to_string();
        let uuid = uuid_half(&id);
        assert!(
            !uuid.is_empty() && uuid != id,
            "case {case:?}: the build id must carry a project half and a uuid half, got {id:?}"
        );
        let resolve =
            |pattern: &str| pattern.replace("{uuid}", &uuid).replace("{project}", &project);

        // The objects at the destination: exactly the one the buildspec declared, at the key
        // the destination composes.
        let keys = keys_held(case, &router, &bucket).await;
        let expected = vec![resolve(row.key)];
        assert_eq!(
            keys, expected,
            "case {case:?}: expected the keys {expected:?}, got {keys:?}"
        );
        for key in &keys {
            assert!(
                !key.contains(&id),
                "case {case:?}: the whole build id {id:?} must not be part of the key {key:?}"
            );
        }

        // What the build REPORTS for its artifacts is the S3 ARN of what it put there.
        let location = build["artifacts"]["location"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let want = format!("arn:aws:s3:::{bucket}/{}", resolve(row.location));
        assert_eq!(
            location, want,
            "case {case:?}: expected artifacts.location {want:?}, got {location:?}"
        );

        // The same half of the id names the stream the build's output was delivered to, which is
        // what makes it the build's own name rather than a composition of this one destination.
        let stream = build["logs"]["streamName"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            stream, uuid,
            "case {case:?}: expected the log stream {uuid:?}, got {stream:?}"
        );
    }
}

/// RULE, on the bytes: the object the namespace composed holds what the build produced.
#[tokio::test]
async fn the_namespaced_object_holds_what_the_build_produced() {
    let case = "the namespaced object";
    let router = emulator();
    let role = namespace_role(&router, "codebuild-namespace-bytes-role").await;
    let bucket = "codebuild-namespace-bytes";
    create_bucket(case, &router, bucket).await;
    let project = "codebuild-namespace-bytes-proj";
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            project,
            &role,
            &buildspec(),
            json!({"artifacts": {
                "type": "S3",
                "location": bucket,
                "path": "MyArtifacts",
                "name": "out",
                "namespaceType": "BUILD_ID",
            }}),
        ),
    )
    .await;

    let build = settled_build(&router, case, project).await;
    let uuid = uuid_half(build["id"].as_str().unwrap_or_default());
    let key = format!("MyArtifacts/{uuid}/out/result.txt");
    let object = s3(&router)
        .get_object()
        .bucket(bucket)
        .key(&key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {key} must be there, got {error:?}"));
    let bytes = object
        .body
        .collect()
        .await
        .expect("the object's bytes")
        .into_bytes();
    let read = String::from_utf8_lossy(&bytes).to_string();
    assert_eq!(
        read, MARKER,
        "case {case:?}: {key} must hold the bytes the build produced, got {read:?}"
    );
}
