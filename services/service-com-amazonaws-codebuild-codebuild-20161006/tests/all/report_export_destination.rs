// SPDX-License-Identifier: CC0-1.0

//! WHERE a report run says its raw data was exported, driven end to end over the wire the
//! router serves through the harness [`super::project_build_lifecycle`] owns.
//!
//! RULE under test: a report run states, in `Report$exportConfig` ("Information about where
//! the raw data used to generate this report was exported"), the export configuration of the
//! report group whose series the run belongs to — the very `ReportExportConfig` that group
//! reports, whichever destination it names, so a client reading a run alone learns where its
//! raw results landed and whether they landed anywhere at all.
//!
//! The rows differ along what the rule generalises over: whether the group exports at all,
//! which bucket and path it exports under, how the raw data is packaged, which account owns
//! the bucket, which key the data is encrypted under, and whether the group was configured by
//! a caller or created by the build itself.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::artifact_upload_authorization::create_bucket;
use crate::project_build_lifecycle::{call, create_project, settled_build, REGION};
use crate::report_group_lifecycle::create_report_group_body;

/// The buckets the rows below export their raw data into, created before each build runs: a
/// group configured to export to a bucket is configured with one the account HOLDS, so the
/// export of every run of it really lands there.
const EXPORT_BUCKETS: [&str; 2] = ["raw-results", "zipped-results"];

/// One router carrying Amazon S3 beside CodeBuild over ONE shared engine: a report group's raw
/// data is exported INTO a bucket, so the store that holds buckets is mounted beside the
/// service whose builds write into it, the way the assembled emulator does.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// The file the buildspec below writes its test results into.
const RESULTS_FILE: &str = "results-file.xml";

/// A buildspec whose build writes one passing test case into [`RESULTS_FILE`] and declares
/// the report group `group` — either a group ARN or a plain name — to be read from it.
///
/// The command is written as a YAML double-quoted scalar, since the document it echoes
/// carries the double quotes an XML attribute is written with.
fn buildspec(group: &str) -> String {
    let document = "<testsuite><testcase name=\"a\" time=\"0.5\"/></testsuite>";
    let command = format!("echo '{document}' > {RESULTS_FILE}").replace('"', "\\\"");
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - \"{command}\"\nreports:\n  \
         \"{group}\":\n    files:\n      - \"{RESULTS_FILE}\"\n"
    )
}

/// Create the report group `name` with the export configuration `export_config`, asserting
/// it succeeded, and hand back the ARN the service minted for it.
async fn create_group(router: &MultiServiceRouter, name: &str, export_config: Value) -> String {
    let (status, body) = call(
        router,
        "CreateReportGroup",
        create_report_group_body(name, "TEST", export_config, None),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateReportGroup {name:?}: expected 200, got {status} with {body}"
    );
    body["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The report group record `BatchGetReportGroups` reports for `arn`, asserting the call
/// succeeded.
async fn read_group(router: &MultiServiceRouter, arn: &str) -> Value {
    let (status, body) = call(
        router,
        "BatchGetReportGroups",
        json!({"reportGroupArns": [arn]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReportGroups {arn:?}: expected 200, got {status} with {body}"
    );
    body["reportGroups"][0].clone()
}

/// The report record `BatchGetReports` reports for `arn`, asserting the call succeeded.
async fn read_report(router: &MultiServiceRouter, arn: &str) -> Value {
    let (status, body) = call(router, "BatchGetReports", json!({"reportArns": [arn]})).await;
    assert_eq!(
        status, 200,
        "BatchGetReports {arn:?}: expected 200, got {status} with {body}"
    );
    body["reports"][0].clone()
}

/// RULE: a run reports the export configuration of the group it belongs to, as that group
/// itself reports it.
#[tokio::test]
async fn a_report_states_where_its_raw_results_were_exported() {
    let account = engine::EMULATOR_ACCOUNT_ID;
    let managed = state::default_encryption_key(REGION);

    /// One row: the case, the `exportConfig` the group is configured with — `None` for a
    /// group the BUILD creates, which nobody configured — and the configuration the run must
    /// state.
    type Row = (&'static str, Option<Value>, Value);
    let rows: Vec<Row> = vec![
        (
            "a group that exports its raw data nowhere",
            Some(json!({"exportConfigType": "NO_EXPORT"})),
            json!({"exportConfigType": "NO_EXPORT"}),
        ),
        (
            "a group exporting to a bucket, with nothing else named",
            Some(json!({"exportConfigType": "S3", "s3Destination": {"bucket": "raw-results"}})),
            json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": "raw-results",
                    "bucketOwner": account,
                    "packaging": "NONE",
                    "encryptionKey": managed,
                },
            }),
        ),
        (
            "a group exporting under a path",
            Some(json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": "raw-results", "path": "raw"},
            })),
            json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": "raw-results",
                    "bucketOwner": account,
                    "path": "raw",
                    "packaging": "NONE",
                    "encryptionKey": managed,
                },
            }),
        ),
        (
            "a group packaging its raw data as a zip under another account's bucket, with \
             its own key and no encryption",
            Some(json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": "zipped-results",
                    "bucketOwner": "210987654321",
                    "path": "archives/",
                    "packaging": "ZIP",
                    "encryptionKey": "alias/reports",
                    "encryptionDisabled": true,
                },
            })),
            json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": "zipped-results",
                    "bucketOwner": "210987654321",
                    "path": "archives/",
                    "packaging": "ZIP",
                    "encryptionKey": "alias/reports",
                    "encryptionDisabled": true,
                },
            }),
        ),
        (
            // A group the build itself created was configured by nobody, so it exports
            // nowhere — and the run of it says so rather than saying nothing.
            "a group the build created for a plain name",
            None,
            json!({"exportConfigType": "NO_EXPORT"}),
        ),
    ];

    for (index, (case, configured, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        for bucket in EXPORT_BUCKETS {
            create_bucket(case, &router, bucket).await;
        }
        let project = format!("report-export-proj-{index:02}");
        // A group an ARN names is a group the account already holds; a plain name is the
        // group `<project name>-<declared name>`, which the build creates.
        let (declared, group_arn) = match configured {
            Some(export_config) => {
                let name = format!("report-export-group-{index:02}");
                let arn = create_group(&router, &name, export_config).await;
                (arn.clone(), arn)
            }
            None => {
                let declared = "built-group";
                let arn = state::report_group_arn(REGION, &format!("{project}-{declared}"));
                (declared.to_string(), arn)
            }
        };

        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec(&declared)}}),
        )
        .await;
        let build = settled_build(&router, &project, json!({})).await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build's own commands all exited zero, so it must have \
             succeeded, got {build}"
        );
        let report_arn = build["reportArns"][0]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the build must mint a run, got {build}"))
            .to_string();

        let report = read_report(&router, &report_arn).await;
        assert_eq!(
            report["exportConfig"], expected,
            "case {case:?}: expected the run to state the export configuration {expected}, \
             got {report}"
        );
        // Whatever the group is configured with, the run states exactly what the group
        // itself reports — a client reading either learns the same destination.
        let group = read_group(&router, &group_arn).await;
        assert_eq!(
            report["exportConfig"], group["exportConfig"],
            "case {case:?}: a run must state its group's own export configuration, got \
             {} for the run and {} for the group",
            report["exportConfig"],
            group["exportConfig"]
        );
    }
}
