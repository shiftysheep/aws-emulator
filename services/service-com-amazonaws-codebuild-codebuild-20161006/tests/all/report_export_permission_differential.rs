// SPDX-License-Identifier: CC0-1.0

//! The permission DIFFERENTIAL a build's report export rests on: ONE build producing a run for
//! two groups that export into the same bucket, where the permissions in force on the build's
//! service role cover one group's destination and not the other's.
//!
//! RULE under test: the raw data of each report run is written to that run's own group's
//! destination AS the build's service role, so every destination the permissions withhold is
//! refused BEFORE anything is written while every destination they cover is written — and the
//! build still SETTLES either way: the `UPLOAD_ARTIFACTS` phase that puts the build's output
//! ends FAILED carrying ONE `PhaseContext` whose `statusCode` is a non-empty string when any
//! destination was refused and SUCCEEDED when none was, `Build$buildStatus` is that phase's own
//! status, the phases whose commands ran end SUCCEEDED either way, and every run is produced,
//! named by `Build$reportArns`, listed by its group and readable with the cases its result file
//! declared whatever became of its raw data. Because the decision is taken at the instant the
//! build RUNS, granting the withheld destination makes the NEXT build of the same project export
//! there and end SUCCEEDED.
//!
//! Three services have to agree for that to hold — IAM holds the role's policies, Amazon S3 holds
//! the bucket, CloudWatch Logs holds the group a build's output would be delivered to — so this
//! suite mounts all three beside CodeBuild on ONE engine, the way the assembled emulator does,
//! and reads what arrived through Amazon S3's own reads.
//!
//! The rows differ along what the rule generalises over: WHICH of the two destinations the grant
//! covers (the first, the second, both, neither), which is the axis a single recorded
//! arrangement is one point of.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::artifact_upload_authorization::{create_bucket, keys_held};
use crate::build_log_delivery::{
    codebuild, json_call, project_body, put_role_policy, role_stating, CODEBUILD_TARGET,
};
use crate::project_build_lifecycle::REGION;
use crate::report_group_lifecycle::create_report_group_body;

/// The `ReportType` the groups of this suite hold, which is part of the key their raw data
/// lands under.
const TYPE_TEST: &str = "TEST";

/// The IAM action one exported object's write performs.
const PUT_OBJECT: &str = "s3:PutObject";

/// The one result file each build writes, and the JUnit document it holds.
const RESULT_FILE: &str = "result.xml";
/// See [`RESULT_FILE`].
const RESULT_XML: &str = "<testsuite><testcase name=\"a\" time=\"0.5\"/></testsuite>";

/// The directory the build writes its result file into, which the `reports` sections declare as
/// their `base-directory`.
const RESULT_DIRECTORY: &str = "junit";

/// One emulator carrying IAM, CloudWatch Logs, Amazon S3 and CodeBuild over ONE shared engine.
fn emulator() -> MultiServiceRouter {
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
    router
}

/// A buildspec whose build phase writes the JUnit document into [`RESULT_DIRECTORY`] and whose
/// `reports` section declares that file for each group of `groups`, under a `base-directory`.
fn buildspec(groups: &[&str]) -> String {
    let mut declarations = String::new();
    for group in groups {
        declarations.push_str(&format!(
            "  \"{group}\":\n    files:\n      - \"{RESULT_FILE}\"\n    \
             base-directory: {RESULT_DIRECTORY}\n    file-format: JUNITXML\n"
        ));
    }
    let write =
        format!("echo '{RESULT_XML}' > {RESULT_DIRECTORY}/{RESULT_FILE}").replace('"', "\\\"");
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - \"mkdir -p \
         {RESULT_DIRECTORY}\"\n      - \"{write}\"\nreports:\n{declarations}"
    )
}

/// Create the TEST report group `name` exporting to `bucket` under `path`, and answer its ARN.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    bucket: &str,
    path: &str,
) -> String {
    let created = codebuild(
        router,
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
    .await;
    created["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the group must report its ARN, got {created}"))
        .to_string()
}

/// The run `build` minted for the group `group`, as the identifier its report ARN carries — the
/// part after the group, which is what the export key names the run by.
fn run_of_group(case: &str, build: &Value, group: &str) -> String {
    let needle = format!(":report/{group}:");
    let arn = build["reportArns"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .find(|arn| arn.contains(&needle))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a run of {group:?} among the build's, got {build}")
        });
    arn.rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: a report ARN carries its run's id, got {arn:?}"))
        .1
        .to_string()
}

/// The key the destination `path` composes for the run `run` of the group `group`: its own path,
/// then the group and the kind of report, then the run, then the run's raw data and the result
/// file itself.
fn export_key(path: &str, group: &str, run: &str) -> String {
    format!("{path}/{group}/{TYPE_TEST}/{group}-{run}/{group}-raw/{RESULT_FILE}")
}

/// The ONE phase of `build` that puts its output.
fn upload_phase(case: &str, build: &Value) -> Value {
    let phases: Vec<Value> = build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|phase| phase["phaseType"] == json!("UPLOAD_ARTIFACTS"))
        .collect();
    assert_eq!(
        phases.len(),
        1,
        "case {case:?}: a build reports exactly one UPLOAD_ARTIFACTS phase, got {build}"
    );
    phases.into_iter().next().unwrap_or(Value::Null)
}

/// The status of `build`'s phase `phase_type`.
fn phase_status(build: &Value, phase_type: &str) -> Option<String> {
    build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|phase| phase["phaseType"] == json!(phase_type))
        .and_then(|phase| phase["phaseStatus"].as_str().map(str::to_string))
}

/// One row of the differential: which of the two destinations the role's grant covers.
struct Row {
    /// What every assertion of the row reports.
    case: &'static str,
    /// The resources the row's grant of [`PUT_OBJECT`] names, as suffixes of the bucket.
    granted: Vec<&'static str>,
    /// Whether the run of the FIRST group has its raw data written, and the same for the second.
    exported: (bool, bool),
}

/// The rows: every arrangement of the grant over the two destinations one build exports to.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The issue's own arrangement: the first group's path is granted, its twin's is not.
            case: "the first destination granted and its twin withheld",
            granted: vec!["first/*"],
            exported: (true, false),
        },
        Row {
            // The same rule mirrored: WHICH destination is covered is what decides, not which
            // section the buildspec declares first.
            case: "the second destination granted and the first withheld",
            granted: vec!["second/*"],
            exported: (false, true),
        },
        Row {
            case: "both destinations granted",
            granted: vec!["first/*", "second/*"],
            exported: (true, true),
        },
        Row {
            case: "neither destination granted",
            granted: Vec::new(),
            exported: (false, false),
        },
    ]
}

/// RULE: every destination the permissions in force cover is written and every destination they
/// withhold is refused, and the build settles on the status its upload phase took either way.
#[tokio::test]
async fn each_export_destination_is_written_only_where_the_role_may_write_it() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let bucket = format!("report-export-differential-{index}");
        create_bucket(case, &router, &bucket).await;
        let role_name = format!("report-export-differential-role-{index}");
        let mut statements = Vec::new();
        for resource in &row.granted {
            statements.push(json!({
                "Effect": "Allow",
                "Action": PUT_OBJECT,
                "Resource": format!("arn:aws:s3:::{bucket}/{resource}"),
            }));
        }
        // Beside the object write, the actions a build takes on the reports it produces, scoped
        // to the groups of this row by the ARN prefix their names share — the shape a published
        // CodeBuild report policy takes.
        statements.push(json!({
            "Effect": "Allow",
            "Action": ["codebuild:CreateReport", "codebuild:UpdateReport", "codebuild:BatchPutTestCases"],
            "Resource": format!(
                "arn:aws:codebuild:{REGION}:{}:report-group/report-export-differential-{index}*",
                engine::EMULATOR_ACCOUNT_ID
            ),
        }));
        let role = role_stating(&router, &role_name, Value::Array(statements)).await;

        let first = format!("report-export-differential-{index}-first");
        let second = format!("report-export-differential-{index}-second");
        let first_arn = create_group(&router, case, &first, &bucket, "first").await;
        let second_arn = create_group(&router, case, &second, &bucket, "second").await;

        let project = format!("report-export-differential-{index}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(&[&first_arn, &second_arn]),
                // The build delivers its output nowhere, so no permission on a log stream is
                // part of this differential.
                json!({
                    "logsConfig": {"cloudWatchLogs": {"status": "DISABLED"}},
                    "timeoutInMinutes": 10,
                }),
            ),
        )
        .await;

        let build = crate::build_log_delivery::settled_build(&router, case, &project).await;
        let refused = !row.exported.0 || !row.exported.1;
        let expected_status = if refused { "FAILED" } else { "SUCCEEDED" };
        assert_eq!(
            build["buildStatus"],
            json!(expected_status),
            "case {case:?}: expected the build to settle {expected_status}, got {build}"
        );
        // The commands themselves ran and exited zero whatever the export came to.
        for ran in ["BUILD", "POST_BUILD"] {
            assert_eq!(
                phase_status(&build, ran).as_deref(),
                Some("SUCCEEDED"),
                "case {case:?}: expected the {ran} phase to have succeeded, got {build}"
            );
        }
        let phase = upload_phase(case, &build);
        assert_eq!(
            phase["phaseStatus"],
            json!(expected_status),
            "case {case:?}: the build's status is its upload phase's, got {phase}"
        );
        let contexts = phase["contexts"].as_array().cloned().unwrap_or_default();
        if refused {
            assert_eq!(
                contexts.len(),
                1,
                "case {case:?}: a refused export carries one context, got {phase}"
            );
            let status_code = contexts[0]["statusCode"].as_str().unwrap_or_default();
            assert!(
                !status_code.is_empty(),
                "case {case:?}: the context names the class of the failure, got {phase}"
            );
            let message = contexts[0]["message"].as_str().unwrap_or_default();
            assert!(
                message.contains(PUT_OBJECT),
                "case {case:?}: expected the refused action in the context, got {message:?}"
            );
        }

        // Each run was PRODUCED whatever became of its raw data: the build names it, its group
        // lists it, and it serves the case its result file declared.
        let mut expected_keys = Vec::new();
        for (group, path, exported) in [
            (&first, "first", row.exported.0),
            (&second, "second", row.exported.1),
        ] {
            let run = run_of_group(case, &build, group);
            if exported {
                expected_keys.push(export_key(path, group, &run));
            }
            let group_arn = if group == &first { &first_arn } else { &second_arn };
            let listed = codebuild(
                &router,
                case,
                "ListReportsForReportGroup",
                &json!({"reportGroupArn": group_arn}),
            )
            .await;
            let arns = listed["reports"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                arns.len(),
                1,
                "case {case:?}: expected {group} to list the one run the build minted, got {listed}"
            );
            let read = codebuild(
                &router,
                case,
                "BatchGetReports",
                &json!({"reportArns": arns.clone()}),
            )
            .await;
            let reports = read["reports"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                reports.len(),
                1,
                "case {case:?}: expected {group}'s run to be readable, got {read}"
            );
            assert_eq!(
                reports[0]["status"],
                json!("SUCCEEDED"),
                "case {case:?}: expected {group}'s run to report what its file held, got {read}"
            );
            let described = codebuild(
                &router,
                case,
                "DescribeTestCases",
                &json!({"reportArn": arns[0]}),
            )
            .await;
            assert_eq!(
                described["testCases"].as_array().map(Vec::len),
                Some(1),
                "case {case:?}: expected {group}'s run to serve its one case, got {described}"
            );
        }

        expected_keys.sort();
        let mut held = keys_held(case, &router, &bucket).await;
        held.sort();
        assert_eq!(
            held, expected_keys,
            "case {case:?}: expected the bucket to hold {expected_keys:?}, got {held:?}"
        );
    }
}

/// RULE (invariant): the export follows the permissions in force when the build RAN, so granting
/// the withheld destination makes the NEXT build of the same project export there and end
/// SUCCEEDED — and the run whose export was refused leaves nothing of itself in the bucket.
#[tokio::test]
async fn granting_the_withheld_destination_exports_the_next_builds_run() {
    let case = "a role granted the second destination after a build whose export it withheld";
    let router = emulator();
    let bucket = "report-export-regranted-twin";
    create_bucket(case, &router, bucket).await;
    let role_name = "report-export-regranted-twin-role";
    let granted_only = json!([{
        "Effect": "Allow",
        "Action": PUT_OBJECT,
        "Resource": format!("arn:aws:s3:::{bucket}/granted/*"),
    }]);
    let role = role_stating(&router, role_name, granted_only).await;

    let granted = "report-export-regranted-granted";
    let withheld = "report-export-regranted-withheld";
    let granted_arn = create_group(&router, case, granted, bucket, "granted").await;
    let withheld_arn = create_group(&router, case, withheld, bucket, "withheld").await;

    let project = "report-export-regranted-twin-project";
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            project,
            &role,
            &buildspec(&[&granted_arn, &withheld_arn]),
            json!({
                "logsConfig": {"cloudWatchLogs": {"status": "DISABLED"}},
                "timeoutInMinutes": 10,
            }),
        ),
    )
    .await;

    let refused = crate::build_log_delivery::settled_build(&router, case, project).await;
    assert_eq!(
        refused["buildStatus"],
        json!("FAILED"),
        "case {case:?}: the build whose twin export was withheld fails, got {refused}"
    );
    let first_run = run_of_group(case, &refused, granted);
    assert_eq!(
        keys_held(case, &router, bucket).await,
        vec![export_key("granted", granted, &first_run)],
        "case {case:?}: the granted destination holds its run's raw data alone"
    );

    // The same role, now allowed the second destination too.
    put_role_policy(
        &router,
        role_name,
        json!([{
            "Effect": "Allow",
            "Action": PUT_OBJECT,
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
        }]),
    )
    .await;
    let exported = crate::build_log_delivery::settled_build(&router, case, project).await;
    assert_eq!(
        exported["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: the build whose role may write both destinations succeeds, got {exported}"
    );
    let withheld_run = run_of_group(case, &exported, withheld);
    let key = export_key("withheld", withheld, &withheld_run);
    let held = keys_held(case, &router, bucket).await;
    assert!(
        held.contains(&key),
        "case {case:?}: expected the second run's raw data at {key}, got {held:?}"
    );
    assert_eq!(
        held.iter()
            .filter(|held| held.starts_with("withheld/"))
            .count(),
        1,
        "case {case:?}: exactly one object lands under the newly granted path, got {held:?}"
    );
    // The object holds the document the build wrote, byte for byte.
    let object = crate::artifact_upload_authorization::s3(&router)
        .get_object()
        .bucket(bucket)
        .key(&key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {key} must be served, got {error}"));
    let bytes = object
        .body
        .collect()
        .await
        .map(|body| body.into_bytes().to_vec())
        .unwrap_or_default();
    assert_eq!(
        String::from_utf8_lossy(&bytes).trim(),
        RESULT_XML,
        "case {case:?}: expected {key} to hold the document the build wrote"
    );
}

/// How long the loop below keeps looking for the run the clock owes a build. Generous: what is
/// waited for is the CONDITION (the group holding the run), never an elapsed time.
const RUN_OWED_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How long one attempt pauses before the next one.
const LOOK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(50);

/// How many groups one round of attempts is prepared with: a delete that is SERVED removes the
/// group it asked about, so each attempt needs a group of its own, and they are started together
/// so that every later attempt asks about a build whose run the clock has had longer to owe.
const ATTEMPTS_PER_ROUND: usize = 24;

/// Create a report group that exports nowhere, a project whose buildspec declares it, and START
/// a build of that project — WITHOUT reading the build, so the run it owes is still owed.
///
/// Answers the group's ARN.
async fn group_a_started_build_reports_into(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    index: usize,
) -> String {
    let created = codebuild(
        router,
        case,
        "CreateReportGroup",
        &create_report_group_body(
            &format!("report-run-owed-group-{index}"),
            TYPE_TEST,
            // The group exports NOWHERE, so what this looks at is the run itself rather than
            // its raw data.
            json!({"exportConfigType": "NO_EXPORT"}),
            None,
        ),
    )
    .await;
    let group_arn = created["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the group must report its ARN, got {created}"))
        .to_string();
    let project = format!("report-run-owed-project-{index}");
    codebuild(
        router,
        case,
        "CreateProject",
        &project_body(
            &project,
            role,
            &buildspec(&[&group_arn]),
            json!({"logsConfig": {"cloudWatchLogs": {"status": "DISABLED"}}}),
        ),
    )
    .await;
    codebuild(router, case, "StartBuild", &json!({"projectName": project})).await;
    group_arn
}

/// RULE (the same materialisation the export rests on, over the operation that REMOVES a group):
/// a report is produced by the run of a build whose buildspec declared its group, and that run is
/// owed at the instant the clock made it due whether or not anybody read the build — so every
/// operation whose answer depends on which reports a group holds materialises the runs the clock
/// owes before it answers. `DeleteReportGroup` that did not ask for the group's reports is
/// therefore refused for a group a build has reported into even when nothing has read that build,
/// and the call that DID ask for them takes group and reports together.
#[tokio::test]
async fn a_group_the_clock_owes_a_run_is_not_deleted_by_a_call_that_spared_its_reports() {
    let case = "a delete that spared the reports of a group whose run the clock owes";
    let router = emulator();
    let role = role_stating(
        &router,
        "report-run-owed-role",
        json!([{"Effect": "Allow", "Action": "s3:PutObject", "Resource": "*"}]),
    )
    .await;

    let giving_up_at = ::tokio::time::Instant::now() + RUN_OWED_DEADLINE;
    let mut prepared = 0;
    let (group_arn, refused) = 'looking: loop {
        // One round of groups, each with a build of its own already started and read by
        // nothing.
        let mut round = Vec::new();
        for _ in 0..ATTEMPTS_PER_ROUND {
            round.push(group_a_started_build_reports_into(&router, case, &role, prepared).await);
            prepared += 1;
        }
        for group_arn in round {
            // The one call of this attempt: nothing has read that build, so whether the group
            // holds the run it owes is this call's own to materialise.
            let (status, answer) = json_call(
                &router,
                "codebuild",
                CODEBUILD_TARGET,
                "DeleteReportGroup",
                &json!({"arn": group_arn.clone(), "deleteReports": false}),
            )
            .await;
            if status == 400 {
                break 'looking (group_arn, answer);
            }
            assert_eq!(
                status, 200,
                "case {case:?}: the delete must be served or refused, got {status} with {answer}"
            );
            assert!(
                ::tokio::time::Instant::now() < giving_up_at,
                "case {case:?}: a group whose build has reported into it must refuse a delete \
                 that spared its reports, yet every attempt was served; the last answered \
                 {answer}"
            );
            ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
    };
    assert_eq!(
        refused["__type"].as_str().unwrap_or_default(),
        "InvalidInputException",
        "case {case:?}: expected the input error the operation models, got {refused}"
    );

    // The refusal left the group AND its run where they were.
    let listed = codebuild(
        &router,
        case,
        "ListReportsForReportGroup",
        &json!({"reportGroupArn": group_arn.clone()}),
    )
    .await;
    assert_eq!(
        listed["reports"].as_array().map(Vec::len),
        Some(1),
        "case {case:?}: expected the group to still hold the run the build minted, got {listed}"
    );
    let read = codebuild(
        &router,
        case,
        "BatchGetReportGroups",
        &json!({"reportGroupArns": [group_arn.clone()]}),
    )
    .await;
    assert_eq!(
        read["reportGroups"].as_array().map(Vec::len),
        Some(1),
        "case {case:?}: expected the refused delete to have left the group, got {read}"
    );

    // The call that asked for the reports takes both.
    let (status, answer) = json_call(
        &router,
        "codebuild",
        CODEBUILD_TARGET,
        "DeleteReportGroup",
        &json!({"arn": group_arn.clone(), "deleteReports": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a delete that asked for the reports is served, got {status} with {answer}"
    );
    let read = codebuild(
        &router,
        case,
        "BatchGetReportGroups",
        &json!({"reportGroupArns": [group_arn]}),
    )
    .await;
    assert_eq!(
        read["reportGroups"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: expected the group to be gone, got {read}"
    );
}
