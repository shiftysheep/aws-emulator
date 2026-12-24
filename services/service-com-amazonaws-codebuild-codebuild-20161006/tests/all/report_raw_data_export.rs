// SPDX-License-Identifier: CC0-1.0

//! WHERE the raw data of a report run really goes — read back out of the bucket the report
//! group is configured to export it to.
//!
//! RULE under test: a report group whose export configuration names a bucket ("S3: The report
//! results are exported to an S3 bucket") has the raw data of every run of it written there by
//! the build that produced the run: the result files the buildspec's `reports` section
//! declared, under the key that destination composes for that run — its own `path`, then the
//! group and the kind of report, then the run (the group and the run's own identifier) and
//! then the run's raw data — as one object per result file for the packaging that creates "the
//! raw data in the output bucket" and as one archive for the packaging that creates "a ZIP file
//! with the raw data". A group that exports nowhere, and a run whose declared files held
//! nothing, have nothing written for them. The write is made AS the build's service role, so
//! raw data the permissions in force on that role withhold is not written at all: the
//! `UPLOAD_ARTIFACTS` phase then ends FAILED carrying the object store's own refusal and the
//! build ends FAILED.
//!
//! Three services have to agree for that to hold — IAM holds the role's policies, Amazon S3
//! holds the bucket, CloudWatch Logs holds the group a build's output is delivered to — so
//! this suite mounts all three beside CodeBuild on ONE engine, the way the assembled emulator
//! does, and reads what arrived through Amazon S3's own reads rather than out of CodeBuild.
//!
//! The rows differ along what the rule generalises over: whether the group exports at all, the
//! path it exports under, the packaging the raw data takes, how many result files the run was
//! read from, the kind of report the group holds, a run whose declared files matched nothing,
//! and what the permissions in force on the build's role say about the write.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::artifact_upload_authorization::{create_bucket, keys_held, s3};
use crate::build_log_delivery::{
    codebuild, project_body, put_role_policy, role_stating, settled_build, LOG_ACTIONS,
};
use crate::report_group_lifecycle::create_report_group_body;

/// The `ReportType` of a group whose runs are test reports, and of one whose runs are code
/// coverage reports — the model's own `ReportType` catalogue.
const TYPE_TEST: &str = "TEST";
/// See [`TYPE_TEST`].
const TYPE_CODE_COVERAGE: &str = "CODE_COVERAGE";

/// The IAM action the write of one exported object performs, as a refusal names it.
const PUT_OBJECT: &str = "s3:PutObject";

/// The spelling a row's grant names this suite's bucket by, replaced with the row's own bucket.
const BUCKET_PLACEHOLDER: &str = "BUCKET";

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

/// A buildspec whose build writes each of `written` and declares the report group `group` to
/// be read from the files `declared` names, in `file_format` when the row declares one.
///
/// Each command is a YAML double-quoted scalar, since the documents written below carry the
/// double quotes an XML attribute is written with.
fn buildspec(
    written: &[(&str, &str)],
    group: &str,
    declared: &[&str],
    file_format: Option<&str>,
) -> String {
    let mut commands = String::new();
    for (path, document) in written {
        if let Some((directory, _)) = path.rsplit_once('/') {
            commands.push_str(&format!("      - \"mkdir -p {directory}\"\n"));
        }
        let command = format!("echo '{document}' > {path}").replace('"', "\\\"");
        commands.push_str(&format!("      - \"{command}\"\n"));
    }
    let listed: String = declared
        .iter()
        .map(|pattern| format!("      - \"{pattern}\"\n"))
        .collect();
    let format_line = file_format
        .map(|format| format!("    file-format: {format}\n"))
        .unwrap_or_default();
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n{commands}reports:\n  \"{group}\":\n    \
         files:\n{listed}{format_line}"
    )
}

/// Create the report group `name` of `report_type` with the export configuration
/// `export_config`, and hand back the ARN the service minted for it.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    report_type: &str,
    export_config: Value,
) -> String {
    let created = codebuild(
        router,
        case,
        "CreateReportGroup",
        &create_report_group_body(name, report_type, export_config, None),
    )
    .await;
    created["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the group must report its ARN, got {created}"))
        .to_string()
}

/// The identifier of the ONE run `build` minted: the part of the report's ARN after the group
/// it belongs to, which is what the key its raw data is exported under carries.
fn report_id(case: &str, build: &Value) -> String {
    let arn = build["reportArns"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the build must mint a run, got {build}"));
    arn.rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: a report ARN carries its run's id, got {arn:?}"))
        .1
        .to_string()
}

/// The body of the object `key` of `bucket`, as text — `None` when the store serves no such
/// object.
async fn object_text(router: &MultiServiceRouter, bucket: &str, key: &str) -> Option<String> {
    let object = s3(router)
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .ok()?;
    let bytes = object.body.collect().await.ok()?.into_bytes().to_vec();
    Some(String::from_utf8_lossy(&bytes).trim().to_string())
}

/// `value` with every [`BUCKET_PLACEHOLDER`] in it replaced by `bucket`, so each row's export
/// configuration names the bucket that row created.
fn with_bucket(value: &Value, bucket: &str) -> Value {
    serde_json::from_str(&value.to_string().replace(BUCKET_PLACEHOLDER, bucket))
        .unwrap_or(Value::Null)
}

/// One passing JUnit document, which a TEST group's runs are read from.
const TEST_DOCUMENT: &str = "<testsuite><testcase name=\"a\" time=\"0.5\"/></testsuite>";

/// One Clover document, which a CODE_COVERAGE group's runs are read from.
const COVERAGE_DOCUMENT: &str = "<coverage><project><metrics statements=\"20\" \
                                 coveredstatements=\"13\"/></project></coverage>";

/// One row of the export table.
struct Row {
    /// What every assertion of the row reports.
    case: &'static str,
    /// The `ReportType` the group holds.
    report_type: &'static str,
    /// The `exportConfig` the group is created with, over the row's own bucket
    /// ([`BUCKET_PLACEHOLDER`]).
    export_config: Value,
    /// The files the build's commands write, as (path, document).
    written: Vec<(&'static str, &'static str)>,
    /// The patterns the `reports` section declares.
    declared: Vec<&'static str>,
    /// The `file-format` the section declares, if any.
    file_format: Option<&'static str>,
    /// The keys the bucket must hold afterwards, each as the part of the key BEFORE the run's
    /// own segments — the destination's path — and the part after them, so the identifier the
    /// run was minted with is filled in from the build itself.
    exported: Vec<(&'static str, &'static str)>,
    /// The text the first exported object must hold — `None` for a row whose raw data is one
    /// archive, whose bytes are not a document's.
    contents: Option<&'static str>,
}

/// The rows: every shape a group's export configuration takes over one run's raw data.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a group exporting to a bucket with nothing else named",
            report_type: TYPE_TEST,
            export_config: json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": BUCKET_PLACEHOLDER},
            }),
            written: vec![("unit.xml", TEST_DOCUMENT)],
            declared: vec!["unit.xml"],
            file_format: None,
            exported: vec![("", "unit.xml")],
            contents: Some(TEST_DOCUMENT),
        },
        Row {
            case: "a group exporting under a path of its own",
            report_type: TYPE_TEST,
            export_config: json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": BUCKET_PLACEHOLDER, "path": "raw"},
            }),
            written: vec![("unit.xml", TEST_DOCUMENT)],
            declared: vec!["unit.xml"],
            file_format: None,
            exported: vec![("raw", "unit.xml")],
            contents: Some(TEST_DOCUMENT),
        },
        Row {
            case: "a group exporting under a nested path written with a trailing separator",
            report_type: TYPE_TEST,
            export_config: json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": BUCKET_PLACEHOLDER, "path": "team/raw/"},
            }),
            written: vec![("unit.xml", TEST_DOCUMENT)],
            declared: vec!["unit.xml"],
            file_format: None,
            exported: vec![("team/raw", "unit.xml")],
            contents: Some(TEST_DOCUMENT),
        },
        Row {
            // The packaging that creates the raw data itself writes one object per file, each
            // under the path the section stores it at.
            case: "a run read from two result files in a directory of its own",
            report_type: TYPE_TEST,
            export_config: json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": BUCKET_PLACEHOLDER, "path": "raw"},
            }),
            written: vec![
                ("results/first.xml", TEST_DOCUMENT),
                ("results/second.xml", TEST_DOCUMENT),
            ],
            declared: vec!["results/*.xml"],
            file_format: None,
            exported: vec![("raw", "results/first.xml"), ("raw", "results/second.xml")],
            contents: Some(TEST_DOCUMENT),
        },
        Row {
            // The packaging that creates a ZIP file writes ONE object, which is the run's raw
            // data itself rather than a folder of files.
            case: "a group packaging its raw data as one archive",
            report_type: TYPE_TEST,
            export_config: json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": BUCKET_PLACEHOLDER,
                    "path": "zipped-results",
                    "packaging": "ZIP",
                },
            }),
            written: vec![("unit.xml", TEST_DOCUMENT)],
            declared: vec!["unit.xml"],
            file_format: None,
            exported: vec![("zipped-results", "")],
            contents: None,
        },
        Row {
            // The kind of report the group holds is part of where its raw data goes.
            case: "a group of code coverage reports",
            report_type: TYPE_CODE_COVERAGE,
            export_config: json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": BUCKET_PLACEHOLDER, "path": "raw"},
            }),
            written: vec![("coverage.xml", COVERAGE_DOCUMENT)],
            declared: vec!["coverage.xml"],
            file_format: Some("CLOVERXML"),
            exported: vec![("raw", "coverage.xml")],
            contents: Some(COVERAGE_DOCUMENT),
        },
        Row {
            case: "a group that exports its raw data nowhere",
            report_type: TYPE_TEST,
            export_config: json!({"exportConfigType": "NO_EXPORT"}),
            written: vec![("unit.xml", TEST_DOCUMENT)],
            declared: vec!["unit.xml"],
            file_format: None,
            exported: Vec::new(),
            contents: None,
        },
        Row {
            // A run whose declared files matched nothing was read from no raw data, so there
            // is none to export.
            case: "a section whose declared files matched nothing the build produced",
            report_type: TYPE_TEST,
            export_config: json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": BUCKET_PLACEHOLDER, "path": "raw"},
            }),
            written: vec![("unit.xml", TEST_DOCUMENT)],
            declared: vec!["nothing-here.xml"],
            file_format: None,
            exported: Vec::new(),
            contents: None,
        },
    ]
}

/// RULE: the raw data of every run of a group configured to export it is written into that
/// group's bucket, under the key the destination composes for the run.
#[tokio::test]
async fn a_report_groups_raw_data_is_exported_where_the_group_says_it_goes() {
    let router = emulator();
    // A role allowed the delivery every build needs and every object write: WHETHER the write
    // is authorized is the sibling test's subject, not this one's.
    let role = role_stating(
        &router,
        "codebuild-report-export-role",
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
            {"Effect": "Allow", "Action": PUT_OBJECT, "Resource": "*"},
        ]),
    )
    .await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let bucket = format!("codebuild-report-export-{index}");
        create_bucket(case, &router, &bucket).await;
        let group_name = format!("report-export-group-{index}");
        let export_config = with_bucket(&row.export_config, &bucket);
        let group_arn = create_group(
            &router,
            case,
            &group_name,
            row.report_type,
            export_config,
        )
        .await;

        let project = format!("report-export-proj-{index}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(&row.written, &group_arn, &row.declared, row.file_format),
                json!({}),
            ),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: every command of the build exited zero and its role may write, so \
             it must have succeeded, got {build}"
        );

        let run = report_id(case, &build);
        // The key the destination composes for this run: its own path, then the group and the
        // kind of report, then the run, then the run's raw data — and the file itself for the
        // packaging that writes one object per result file.
        let run_folder = format!("{group_name}-{run}");
        let raw_folder = format!("{group_name}-raw");
        let expected: Vec<String> = row
            .exported
            .iter()
            .map(|(path, file)| {
                [
                    *path,
                    group_name.as_str(),
                    row.report_type,
                    run_folder.as_str(),
                    raw_folder.as_str(),
                    file,
                ]
                .iter()
                .filter(|part| !part.is_empty())
                .copied()
                .collect::<Vec<&str>>()
                .join("/")
            })
            .collect();
        let mut held = keys_held(case, &router, &bucket).await;
        held.sort();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the bucket to hold {expected:?}, got {held:?}"
        );
        if let (Some(contents), Some(key)) = (row.contents, expected.first()) {
            let text = object_text(&router, &bucket, key).await;
            assert_eq!(
                text.as_deref(),
                Some(contents),
                "case {case:?}: expected the exported object {key} to hold the document the \
                 build wrote, got {text:?}"
            );
        }
    }
}

/// RULE: the export of a run's raw data is authorized against the role the build runs as, so
/// raw data the permissions in force withhold is not written and the build FAILS at
/// `UPLOAD_ARTIFACTS`, while the build whose role may write it SUCCEEDS with the raw data at
/// the destination.
///
/// The rows differ along what the rule generalises over: whether the role's documents allow the
/// write, deny it outright or say nothing about it, and whether the grant's resource covers the
/// path the group really exports under.
#[tokio::test]
async fn exporting_a_runs_raw_data_is_authorized_against_the_builds_service_role() {
    let router = emulator();

    /// One row: the case, the statements the role carries besides the log-delivery grant, the
    /// path the group exports under, whether the export must be written, and the clause the
    /// refusal must name.
    type Row = (
        &'static str,
        Vec<(&'static str, &'static str, &'static str)>,
        &'static str,
        bool,
        Option<&'static str>,
    );

    let rows: Vec<Row> = vec![
        (
            "a role allowed to put every object of the bucket",
            vec![("Allow", PUT_OBJECT, "arn:aws:s3:::BUCKET/*")],
            "raw",
            true,
            None,
        ),
        (
            // The issue's own arm: a role that may run the build and may not write the raw
            // data of its reports.
            "a role that states permissions and allows no object write",
            Vec::new(),
            "raw",
            false,
            Some("because no identity-based policy allows the s3:PutObject action"),
        ),
        (
            "a role allowed everything and denied the object write",
            vec![
                ("Allow", "s3:*", "*"),
                ("Deny", PUT_OBJECT, "arn:aws:s3:::BUCKET/*"),
            ],
            "raw",
            false,
            Some("with an explicit deny in an identity-based policy"),
        ),
        (
            "a write scoped to another path than the group exports under",
            vec![("Allow", PUT_OBJECT, "arn:aws:s3:::BUCKET/elsewhere/*")],
            "raw",
            false,
            Some("because no identity-based policy allows the s3:PutObject action"),
        ),
        (
            "a write scoped to the very path the group exports under",
            vec![("Allow", PUT_OBJECT, "arn:aws:s3:::BUCKET/raw/*")],
            "raw",
            true,
            None,
        ),
    ];

    for (index, (case, grants, path, exports, reason)) in rows.into_iter().enumerate() {
        let bucket = format!("codebuild-report-export-authorization-{index}");
        create_bucket(case, &router, &bucket).await;
        let mut statements = vec![json!({"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"})];
        for (effect, action, resource) in &grants {
            statements.push(json!({
                "Effect": effect,
                "Action": action,
                "Resource": resource.replace(BUCKET_PLACEHOLDER, &bucket),
            }));
        }
        let role = role_stating(
            &router,
            &format!("codebuild-report-export-authorization-{index}"),
            Value::Array(statements),
        )
        .await;

        let group_name = format!("report-export-authorization-group-{index}");
        let group_arn = create_group(
            &router,
            case,
            &group_name,
            TYPE_TEST,
            json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": bucket.clone(), "path": path},
            }),
        )
        .await;
        let project = format!("report-export-authorization-proj-{index}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(&[("unit.xml", TEST_DOCUMENT)], &group_arn, &["unit.xml"], None),
                json!({}),
            ),
        )
        .await;
        let build = settled_build(&router, case, &project).await;

        let expected_status = if exports { "SUCCEEDED" } else { "FAILED" };
        assert_eq!(
            build["buildStatus"],
            json!(expected_status),
            "case {case:?}: expected the build to end {expected_status}, got {build}"
        );
        let phase = build["phases"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|phase| phase["phaseType"] == json!("UPLOAD_ARTIFACTS"))
            .unwrap_or_else(|| panic!("case {case:?}: an UPLOAD_ARTIFACTS phase, got {build}"));
        assert_eq!(
            phase["phaseStatus"],
            json!(expected_status),
            "case {case:?}: expected the phase that puts the build's output to be \
             {expected_status}, got {phase}"
        );

        let run = report_id(case, &build);
        let key = format!(
            "{path}/{group_name}/{TYPE_TEST}/{group_name}-{run}/{group_name}-raw/unit.xml"
        );
        let held = keys_held(case, &router, &bucket).await;
        let Some(reason) = reason else {
            assert_eq!(
                held,
                vec![key.clone()],
                "case {case:?}: expected the raw data at {key}, got {held:?}"
            );
            continue;
        };
        // Nothing of the export was written, so a client reading the bucket finds it as it
        // was, and the phase carries the object store's own refusal.
        assert!(
            held.is_empty(),
            "case {case:?}: a withheld export writes nothing, got {held:?}"
        );
        // The run itself was still PRODUCED: the build read the result files its buildspec
        // declared, so the group lists the run and a reader of the run gets it back — only its
        // raw data is not at the destination.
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
            "case {case:?}: expected the group to list the one run the build minted, got {listed}"
        );
        let read = codebuild(
            &router,
            case,
            "BatchGetReports",
            &json!({"reportArns": arns}),
        )
        .await;
        assert_eq!(
            read["reports"][0]["executionId"], build["arn"],
            "case {case:?}: expected the run to name the build that produced it, got {read}"
        );
        let context = phase["contexts"][0].clone();
        assert_eq!(
            context["statusCode"],
            json!("CLIENT_ERROR"),
            "case {case:?}: expected CodeBuild's client error, got {context}"
        );
        let message = context["message"].as_str().unwrap_or_default();
        for named in [
            "AccessDenied: ".to_string(),
            "status code: 403".to_string(),
            "AWSCodeBuild-".to_string(),
            format!(
                "is not authorized to perform: {PUT_OBJECT} on resource: \
                 arn:aws:s3:::{bucket}/{key}"
            ),
            reason.to_string(),
        ] {
            assert!(
                message.contains(&named),
                "case {case:?}: expected {named:?} in the phase context, got {message:?}"
            );
        }
    }
}

/// RULE (invariant): the export follows the permissions in force when the build RAN, so the
/// next build of the same project, once its role may write the group's path, exports its own
/// run's raw data there — and a run whose export was refused leaves nothing of itself behind.
#[tokio::test]
async fn the_next_build_exports_once_its_role_may_write_the_groups_path() {
    let router = emulator();
    let case = "a role granted the write after a build whose export it withheld";
    let bucket = "codebuild-report-export-regranted";
    create_bucket(case, &router, bucket).await;
    let role_name = "codebuild-report-export-regranted-role";
    // At first the role may run the build and write nothing of the object store.
    let role = role_stating(
        &router,
        role_name,
        json!([{"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"}]),
    )
    .await;
    let group_name = "report-export-regranted-group";
    let group_arn = create_group(
        &router,
        case,
        group_name,
        TYPE_TEST,
        json!({
            "exportConfigType": "S3",
            "s3Destination": {"bucket": bucket, "path": "raw"},
        }),
    )
    .await;
    let project = "report-export-regranted-proj";
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            project,
            &role,
            &buildspec(&[("unit.xml", TEST_DOCUMENT)], &group_arn, &["unit.xml"], None),
            json!({}),
        ),
    )
    .await;

    let refused = settled_build(&router, case, project).await;
    assert_eq!(
        refused["buildStatus"],
        json!("FAILED"),
        "case {case:?}: the build whose export was withheld fails, got {refused}"
    );
    assert!(
        keys_held(case, &router, bucket).await.is_empty(),
        "case {case:?}: the refused export wrote nothing"
    );

    // The same role, now allowed to write the group's path: the NEXT build exports its own
    // run's raw data, and the run of the refused build has nothing in the bucket.
    put_role_policy(
        &router,
        role_name,
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
            {"Effect": "Allow", "Action": PUT_OBJECT, "Resource": format!("arn:aws:s3:::{bucket}/raw/*")},
        ]),
    )
    .await;
    let exported = settled_build(&router, case, project).await;
    assert_eq!(
        exported["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: the build whose role may write exports and succeeds, got {exported}"
    );
    let run = report_id(case, &exported);
    let key =
        format!("raw/{group_name}/{TYPE_TEST}/{group_name}-{run}/{group_name}-raw/unit.xml");
    let held = keys_held(case, &router, bucket).await;
    assert_eq!(
        held,
        vec![key.clone()],
        "case {case:?}: expected the second run's raw data at {key} and nothing else, got \
         {held:?}"
    );
    // Both runs are still the group's own: the refusal cost the raw data, not the report.
    let listed = codebuild(
        &router,
        case,
        "ListReportsForReportGroup",
        &json!({"reportGroupArn": group_arn}),
    )
    .await;
    assert_eq!(
        listed["reports"].as_array().map(Vec::len),
        Some(2),
        "case {case:?}: expected the group to list both runs, got {listed}"
    );
}
