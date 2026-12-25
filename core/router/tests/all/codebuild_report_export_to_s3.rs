// SPDX-License-Identifier: CC0-1.0

//! What a report group's S3 EXPORT puts in the account's object store, and what it is sealed
//! with.
//!
//! RULE: a report group whose export configuration names an S3 destination has the RAW DATA of
//! every report run of that group written to that bucket by the build that produced the run —
//! `S3ReportExportConfig$packaging` documents the two forms it takes ("NONE: CodeBuild creates
//! the raw data in the output bucket. This is the default if packaging is not specified" /
//! "ZIP: CodeBuild creates a ZIP file with the raw data in the output bucket") — under the key
//! the destination composes from its own `path`, the group, the kind of report and the run
//! (`<path>/<group>/<reportType>/<group>-<reportId>/<group>-raw[/<file>]`, where the `-raw`
//! suffix and the separators are fixed and every other part comes from the request and the run
//! the build minted). Each object is sealed with the key the destination's `encryptionKey`
//! names — whichever of the two documented spellings it is given in, since CodeBuild stores an
//! alias as the alias's own ARN and the object store resolves it to the key it points at — and
//! a destination that opts out (`$encryptionDisabled`) names no encryption at all, so its
//! objects take the bucket's own default. A group that exports NOWHERE has nothing written for
//! it.
//!
//! Four services have to agree for that to hold — CodeBuild runs the build and minted the
//! report, Amazon S3 holds the object and records what it was stored under, KMS resolves the
//! key a reference names and IAM holds the role the build runs as — so the suite lives here
//! rather than in the CodeBuild crate, exactly as `codebuild_artifact_encryption.rs` does for
//! the objects a build's ARTIFACTS go to. The wire those services are driven over is
//! `codebuild_s3_build_output.rs`'s, shared rather than copied: the router's one
//! integration-test target compiles every suite into one binary whose code has to stay inside
//! the link budget.
//!
//! The rows span what the rule generalises over: each `ReportPackagingType` value, the two
//! spellings of a key reference, the destination that opts out of encryption, and the group
//! that exports nowhere at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::codebuild_artifact_encryption::{
    customer_key, emulator, sealed_under, SSE_KMS, SSE_S3_MANAGED,
};
use crate::codebuild_s3_build_output::{codebuild, codebuild_role, create_bucket, object_keys};

/// The bucket every row of this suite exports into.
const BUCKET: &str = "report-raw-exports";

/// The `path` each destination is configured with, which is the first segment of the key its
/// objects land under.
const EXPORT_PATH: &str = "raw";

/// The one result file the builds of this suite declare, and the document it holds: the JUnit
/// XML a build's own commands write, which is the raw data the export carries.
const RESULT_FILE: &str = "unit.xml";
/// See [`RESULT_FILE`].
const RESULT_XML: &str = "<testsuite name=\"unit\" tests=\"1\"><testcase name=\"one\"/></testsuite>";

/// A buildspec whose build phase writes [`RESULT_FILE`] and declares it as the raw data of the
/// group `group_arn`.
fn buildspec(group_arn: &str) -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - mkdir -p results\n      \
         - printf '%s' '{RESULT_XML}' > results/{RESULT_FILE}\nreports:\n  \
         \"{group_arn}\":\n    files:\n      - {RESULT_FILE}\n    base-directory: results\n    \
         file-format: JUNITXML\n"
    )
}

/// Create the report group `name`, exporting as `export_config` states, and answer its ARN.
async fn report_group(router: &MultiServiceRouter, name: &str, export_config: Value) -> String {
    let (status, created) = codebuild(
        router,
        "CreateReportGroup",
        json!({"name": name, "type": "TEST", "exportConfig": export_config}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateReportGroup({name:?}) must succeed, got {status} / {created}"
    );
    created["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the group must carry an ARN, got {created}"))
        .to_string()
}

/// Create the project `name`, whose buildspec declares `group_arn`'s raw data.
async fn exporting_project(
    router: &MultiServiceRouter,
    name: &str,
    role_arn: &str,
    group_arn: &str,
) {
    let (status, created) = codebuild(
        router,
        "CreateProject",
        json!({
            "name": name,
            "source": {"type": "NO_SOURCE", "buildspec": buildspec(group_arn)},
            "artifacts": {"type": "NO_ARTIFACTS"},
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
        "setup: CreateProject({name:?}) must succeed, got {status} / {created}"
    );
}

/// Start a build of `project` and poll until it reports itself complete, answering the settled
/// record.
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
    crate::codebuild_s3_build_output::settled(router, &id).await
}

/// The identifier of the run a report ARN names: a report is
/// `arn:<partition>:codebuild:<region>:<account>:report/<group>:<id>`, and it is that `<id>`
/// the export key carries.
fn report_id(report_arn: &str) -> String {
    report_arn
        .rsplit_once(':')
        .map(|(_, id)| id.to_string())
        .unwrap_or_default()
}

/// What ONE row expects of the export its group is configured with.
struct Row {
    /// The case, named in every assertion of the row.
    case: &'static str,
    /// The stem the row's group and project are named after.
    stem: &'static str,
    /// The `s3Destination` members the row configures beyond its bucket and path.
    destination: Value,
    /// The key the raw data lands under, as a suffix after `<path>/<group>/TEST/<group>-<id>/`
    /// — the folder's own file for the packaging that writes the raw data itself, and the
    /// empty string for the one that writes a single archive.
    file: &'static str,
    /// Whether every object of the export is sealed under the customer key this suite created
    /// — `false` for a destination that opted out and takes the bucket's own default.
    sealed: bool,
    /// Whether the exported object's body is the result file byte for byte, which only the
    /// packaging that writes the raw data itself claims; the archive the other packaging writes
    /// is checked for the entry it holds instead.
    raw_body: bool,
}

/// RULE: every report run of a group with an S3 export destination has its raw data written to
/// that destination, in the packaging it states and sealed with the key it names.
#[tokio::test]
async fn a_report_groups_raw_data_is_exported_under_the_key_its_destination_names() {
    let router = emulator();
    let role = codebuild_role(&router, "report-export-role").await;
    create_bucket(&router, BUCKET).await;
    let (key_arn, alias_name) = customer_key(&router, "report-export").await;

    let rows: Vec<Row> = vec![
        Row {
            case: "the raw data itself, under a customer key named by its ARN",
            stem: "export-by-arn",
            destination: json!({"packaging": "NONE", "encryptionKey": key_arn.clone()}),
            file: RESULT_FILE,
            sealed: true,
            raw_body: true,
        },
        Row {
            case: "the raw data itself, under the same key named by its ALIAS",
            stem: "export-by-alias",
            destination: json!({"packaging": "NONE", "encryptionKey": alias_name.clone()}),
            file: RESULT_FILE,
            sealed: true,
            raw_body: true,
        },
        Row {
            case: "no packaging stated at all, which is the documented default",
            stem: "export-defaulted",
            destination: json!({"encryptionKey": key_arn.clone()}),
            file: RESULT_FILE,
            sealed: true,
            raw_body: true,
        },
        Row {
            case: "a ZIP archive of the raw data",
            stem: "export-zipped",
            destination: json!({"packaging": "ZIP", "encryptionKey": key_arn.clone()}),
            file: "",
            sealed: true,
            raw_body: false,
        },
        Row {
            case: "a destination that opts out of encryption",
            stem: "export-plain",
            destination: json!({"packaging": "NONE", "encryptionDisabled": true}),
            file: RESULT_FILE,
            sealed: false,
            raw_body: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let group = format!("{}-group", row.stem);
        let mut destination = json!({"bucket": BUCKET, "path": EXPORT_PATH});
        if let (Value::Object(target), Value::Object(stated)) =
            (&mut destination, &row.destination)
        {
            for (member, value) in stated {
                target.insert(member.clone(), value.clone());
            }
        }
        let group_arn = report_group(
            &router,
            &group,
            json!({"exportConfigType": "S3", "s3Destination": destination}),
        )
        .await;
        let project = format!("{}-project", row.stem);
        exporting_project(&router, &project, &role, &group_arn).await;

        let build = settled_build(&router, &project).await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build writing the report must succeed, got {build}"
        );
        let reports: Vec<String> = build["reportArns"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|arn| arn.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            reports.len(),
            1,
            "case {case:?}: the build must mint the one report it declared, got {build}"
        );

        // The key the destination composes for this run: its own path, the group, the kind of
        // report, the run, and the raw data of it.
        let run = format!("{group}-{}", report_id(&reports[0]));
        let folder = format!("{EXPORT_PATH}/{group}/TEST/{run}/{group}-raw");
        let key = if row.file.is_empty() {
            folder
        } else {
            format!("{folder}/{}", row.file)
        };

        let keys = object_keys(&router, BUCKET).await;
        let exported: Vec<&String> = keys
            .iter()
            .filter(|held| held.starts_with(&format!("{EXPORT_PATH}/{group}/")))
            .collect();
        assert_eq!(
            exported,
            vec![&key],
            "case {case:?}: expected the one exported object at {key:?}, got {keys:?}"
        );

        let (algorithm, recorded) = sealed_under(&router, BUCKET, &key).await;
        if row.sealed {
            assert_eq!(
                (algorithm.as_str(), recorded.as_deref()),
                (SSE_KMS, Some(key_arn.as_str())),
                "case {case:?}: expected the object sealed under {key_arn:?}, got \
                 {algorithm:?}/{recorded:?}"
            );
        } else {
            assert_eq!(
                algorithm, SSE_S3_MANAGED,
                "case {case:?}: a destination that opted out takes the bucket's own default, \
                 got {algorithm:?}/{recorded:?}"
            );
        }

        if row.raw_body {
            let body =
                crate::codebuild_s3_build_output::object_bytes(&router, BUCKET, &key).await;
            assert_eq!(
                body.as_deref().map(String::from_utf8_lossy).as_deref(),
                Some(RESULT_XML),
                "case {case:?}: the exported object must hold the result file the build wrote"
            );
        } else {
            // The packaging that writes ONE archive: what the object holds is a ZIP of the
            // run's raw data, so it carries the archive's own local-file-header signature
            // (`PK\x03\x04`, PKWARE's APPNOTE 4.3.7) and the entry the run was read from.
            let body = crate::codebuild_s3_build_output::object_bytes(&router, BUCKET, &key)
                .await
                .unwrap_or_default();
            assert!(
                body.starts_with(b"PK\x03\x04"),
                "case {case:?}: expected a ZIP archive, got {} byte(s) beginning {:?}",
                body.len(),
                body.get(..4)
            );
            assert!(
                body.windows(RESULT_FILE.len())
                    .any(|window| window == RESULT_FILE.as_bytes()),
                "case {case:?}: the archive must carry the {RESULT_FILE:?} entry, got {} byte(s)",
                body.len()
            );
        }
    }
}

/// The other half of the same rule: a group that exports NOWHERE has nothing written for it,
/// so the bucket a sibling group exports into holds that sibling's object alone.
#[tokio::test]
async fn a_report_group_that_exports_nowhere_writes_nothing() {
    let router = emulator();
    let role = codebuild_role(&router, "no-export-role").await;
    create_bucket(&router, BUCKET).await;

    let group_arn = report_group(
        &router,
        "no-export-group",
        json!({"exportConfigType": "NO_EXPORT"}),
    )
    .await;
    exporting_project(&router, "no-export-project", &role, &group_arn).await;

    let build = settled_build(&router, "no-export-project").await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "the build writing the report must succeed, got {build}"
    );
    assert_eq!(
        build["reportArns"]
            .as_array()
            .map(|arns| arns.len())
            .unwrap_or_default(),
        1,
        "the build must mint the report it declared, got {build}"
    );
    let keys = object_keys(&router, BUCKET).await;
    assert!(
        keys.is_empty(),
        "a group that exports nowhere writes nothing, yet the bucket holds {keys:?}"
    );
}
