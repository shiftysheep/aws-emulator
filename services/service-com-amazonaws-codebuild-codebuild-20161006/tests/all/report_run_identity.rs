// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier a report run carries, driven end to end over the wire the router serves:
//! `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE under test: the run of a report group is produced BY A BUILD and is identified by that
//! build's own run identifier — the UUID half of the build's `<projectName>:<uuid>` id, the
//! same half every other resource a build names is named with — so the ARN of every run a
//! build minted is `…:report/<report group name>:<that uuid>`, whatever kind of report the
//! group holds and however many groups the buildspec declared. A client holding a build's id
//! therefore addresses the run that build produced for a group by composing it, and the raw
//! data of the run lands under the key that same id composes.
//!
//! The rows differ along what the rule generalises over: how many report groups one build
//! declares (one, two), which build of the project produced the run (the first, the next), and
//! the kind of report the group holds (`TEST`, `CODE_COVERAGE`) — the axis a single recorded
//! build is one point of.
//!
//! `build_report_ingestion.rs` beside this one owns WHAT a build puts into a group and
//! `report_raw_data_export.rs` owns WHERE the raw data goes; this suite owns the run's
//! IDENTITY, which both of those compose their answers from.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::artifact_upload_authorization::{create_bucket, keys_held};
use crate::build_log_delivery::{codebuild, project_body, role_stating};
use crate::project_build_lifecycle::{call, create_project, emulator, settled_build};
use crate::report_group_lifecycle::create_report_group_body;

/// The `ReportType` values of the groups below — the model's own `ReportType` catalogue
/// (`smithy_query(query="shape",shape="ReportType",model_path="services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json")`).
const TYPE_TEST: &str = "TEST";
/// See [`TYPE_TEST`].
const TYPE_CODE_COVERAGE: &str = "CODE_COVERAGE";

/// A JUnit document whose one case passed, read into a run of test cases.
const TEST_DOCUMENT: &str = "<testsuite><testcase name=\"a\"/></testsuite>";

/// A JaCoCo document counting one source file, read into a run of code coverage.
const COVERAGE_DOCUMENT: &str = "<report><sourcefile name=\"a.java\">\
     <line nr=\"1\" mi=\"0\" ci=\"1\" mb=\"0\" cb=\"0\"/></sourcefile></report>";

/// The `file-format` each document above is read in, as the buildspec reference spells it.
const TEST_FORMAT: &str = "JUNITXML";
/// See [`TEST_FORMAT`].
const COVERAGE_FORMAT: &str = "JACOCOXML";

/// The UUID half of a build's `<projectName>:<uuid>` id — the half that identifies the build
/// itself, which is what the run it produced is identified by.
fn build_uuid_half(build_id: &str) -> &str {
    build_id.rsplit_once(':').map_or(build_id, |(_, uuid)| uuid)
}

/// One buildspec command line, as a YAML double-quoted scalar: the documents below carry the
/// double quotes an XML attribute is written with.
fn command_line(command: &str) -> String {
    format!(
        "      - \"{}\"\n",
        command.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// A buildspec whose build writes each `(group, document, format)` into a file of its own and
/// declares that report group to be read from it.
fn buildspec(declared: &[(&str, &str, &str)]) -> String {
    let mut commands = String::new();
    let mut reports = String::new();
    for (at, (group, document, file_format)) in declared.iter().enumerate() {
        let file = format!("result-{at}.xml");
        commands.push_str(&command_line(&format!("echo '{document}' > {file}")));
        reports.push_str(&format!(
            "  \"{group}\":\n    files:\n      - \"{file}\"\n    file-format: {file_format}\n"
        ));
    }
    format!("version: 0.2\nphases:\n  build:\n    commands:\n{commands}reports:\n{reports}")
}

/// Create the report group `name` holding `report_type` with `export_config`, and hand back the
/// ARN and the name the service minted it under.
async fn create_group(
    router: &MultiServiceRouter,
    name: &str,
    report_type: &str,
    export_config: Value,
) -> String {
    let (status, response) = call(
        router,
        "CreateReportGroup",
        create_report_group_body(name, report_type, export_config, None),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateReportGroup {name:?}: expected 200, got {status} with {response}"
    );
    response["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateReportGroup {name:?} must mint an ARN, got {response}"))
        .to_string()
}

/// One row: the groups one build declares, each with the kind of report it holds.
struct Row {
    /// What every assertion of the row reports.
    case: &'static str,
    /// The kind of report each declared group holds, in the order the buildspec declares them.
    kinds: &'static [(&'static str, &'static str, &'static str)],
    /// How many builds of the project the row runs: every one of them mints its own runs.
    builds: usize,
}

/// The rows: the arrangements of declared groups and builds one rule has to hold over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one group of test cases",
            kinds: &[(TYPE_TEST, TEST_DOCUMENT, TEST_FORMAT)],
            builds: 1,
        },
        Row {
            case: "two groups declared by one build",
            kinds: &[
                (TYPE_TEST, TEST_DOCUMENT, TEST_FORMAT),
                (TYPE_TEST, TEST_DOCUMENT, TEST_FORMAT),
            ],
            builds: 1,
        },
        Row {
            case: "a group of test cases beside one of code coverage",
            kinds: &[
                (TYPE_TEST, TEST_DOCUMENT, TEST_FORMAT),
                (TYPE_CODE_COVERAGE, COVERAGE_DOCUMENT, COVERAGE_FORMAT),
            ],
            builds: 1,
        },
        Row {
            case: "three builds of one project, each minting its own run",
            kinds: &[(TYPE_TEST, TEST_DOCUMENT, TEST_FORMAT)],
            builds: 3,
        },
    ]
}

/// RULE: every run a build mints is identified by that build's own run id, so its ARN is the
/// group's own ARN with `report-group/` read as `report/` and that id after the group's name.
#[tokio::test]
async fn every_run_a_build_mints_carries_that_builds_own_run_id() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let mut groups = Vec::new();
        for (at, (report_type, _, _)) in row.kinds.iter().enumerate() {
            let name = format!("run-identity-{index}-{at}");
            let arn = create_group(
                &router,
                &name,
                report_type,
                json!({"exportConfigType": "NO_EXPORT"}),
            )
            .await;
            groups.push((name, arn));
        }
        let declared: Vec<(&str, &str, &str)> = row
            .kinds
            .iter()
            .zip(&groups)
            .map(|((_, document, file_format), (_, arn))| {
                (arn.as_str(), *document, *file_format)
            })
            .collect();
        let project = format!("run-identity-{index}");
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec(&declared)}}),
        )
        .await;

        let mut minted: Vec<String> = Vec::new();
        for build_number in 0..row.builds {
            let build = settled_build(&router, &project, json!({})).await;
            let id = build["id"].as_str().unwrap_or_default().to_string();
            let run_id = build_uuid_half(&id).to_string();
            // What the build STATES it produced is exactly the ARN the rule composes, one per
            // declared group, in the order the groups sort.
            let expected: Vec<String> = groups
                .iter()
                .map(|(name, _)| {
                    format!(
                        "arn:aws:codebuild:{}:{}:report/{name}:{run_id}",
                        crate::project_build_lifecycle::REGION,
                        engine::EMULATOR_ACCOUNT_ID
                    )
                })
                .collect();
            let mut stated: Vec<String> = build["reportArns"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|arn| arn.as_str().unwrap_or_default().to_string())
                .collect();
            stated.sort();
            let mut wanted = expected.clone();
            wanted.sort();
            assert_eq!(
                stated, wanted,
                "case {case:?} (build {build_number}): expected the runs {wanted:?}, got \
                 {stated:?} in {build}"
            );

            // And each of those ARNs resolves to the run of ITS group, produced by THIS build.
            for ((name, group_arn), arn) in groups.iter().zip(&expected) {
                let (status, read) =
                    call(&router, "BatchGetReports", json!({"reportArns": [arn]})).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} with {read}"
                );
                let report = read["reports"][0].clone();
                assert_eq!(
                    (
                        report["reportGroupArn"].as_str(),
                        report["name"].as_str(),
                        report["executionId"].as_str()
                    ),
                    (
                        Some(group_arn.as_str()),
                        Some(name.as_str()),
                        build["arn"].as_str()
                    ),
                    "case {case:?} (build {build_number}): expected {arn} to be {name}'s run of \
                     this build, got {read}"
                );
                minted.push(arn.clone());
            }
        }
        // Two builds of one project carry different halves, so no run of one build is the run
        // of another: every ARN above is distinct.
        let mut distinct = minted.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "case {case:?}: each build mints runs of its own, got {minted:?}"
        );
    }
}

/// RULE (the same identity, composed into the export key): the raw data of a run lands under
/// the key its group's destination composes from the run's own identifier, which is the id of
/// the build that produced it — so a client that holds the build addresses the exported object
/// without reading the report back.
#[tokio::test]
async fn the_exported_raw_data_lands_under_the_builds_own_run_id() {
    let case = "a group exporting the raw data of the run one build produced";
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );

    let bucket = "run-identity-export";
    create_bucket(case, &router, bucket).await;
    let role = role_stating(
        &router,
        "run-identity-export-role",
        json!([{"Effect": "Allow", "Action": "s3:PutObject", "Resource": "*"}]),
    )
    .await;

    let name = "run-identity-export-group";
    let path = "raw";
    let group_arn = codebuild(
        &router,
        case,
        "CreateReportGroup",
        &create_report_group_body(
            name,
            TYPE_TEST,
            json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": bucket, "path": path},
            }),
            None,
        ),
    )
    .await["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the group must report its ARN"))
        .to_string();

    let project = "run-identity-export-project";
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            project,
            &role,
            &buildspec(&[(&group_arn, TEST_DOCUMENT, TEST_FORMAT)]),
            json!({"logsConfig": {"cloudWatchLogs": {"status": "DISABLED"}}}),
        ),
    )
    .await;

    let build = crate::build_log_delivery::settled_build(&router, case, project).await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: every command exited zero and the role may write, got {build}"
    );
    let run_id = build_uuid_half(build["id"].as_str().unwrap_or_default()).to_string();
    // Composed from the build alone: the destination's path, the group and the kind of report,
    // then the run — the group and the build's own id — then the run's raw data.
    let key = format!("{path}/{name}/{TYPE_TEST}/{name}-{run_id}/{name}-raw/result-0.xml");
    assert_eq!(
        keys_held(case, &router, bucket).await,
        vec![key.clone()],
        "case {case:?}: expected the run's raw data at {key}"
    );
}
