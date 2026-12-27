// SPDX-License-Identifier: CC0-1.0

//! What a test report's `testSummary` states, driven end to end over the wire the router
//! serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE under test: a test report's summary COUNTS the cases its raw data was read from —
//! `total` is how many there were and `statusCounts` carries an entry for EVERY status a
//! test case is reported as (`TestCase$status`: "Valid statuses are SUCCEEDED, FAILED,
//! ERROR, SKIPPED, and UNKNOWN"), the ones no case ended in counting zero — while
//! `durationInNanoSeconds` is the span MEASURED while those cases ran, which a report read
//! from raw data has none of, so it is zero and never a total of the spans the result file
//! states for the cases themselves. Each case keeps its own stated span, which is what
//! `DescribeTestCases` reports for it.
//!
//! The rows differ along what the rule generalises over: the statuses the cases ended in,
//! how many there are, the declared `file-format` and the unit it states a span in, and
//! whether the raw data states a span — or any case — at all. Nothing is seeded: every
//! report asserted here was produced by a build whose own commands wrote the file it was
//! read from.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The helpers the suite that drives report ingestion already owns: the buildspec command
// quoting, the report group create, and the listing and read of the runs a group holds.
use super::build_report_ingestion::{command_line, create_group, listed, read_reports};
use super::project_build_lifecycle::{call, create_project, emulator, settled_build};

/// The `ReportType` of a group whose runs are test reports.
const TYPE_TEST: &str = "TEST";

/// The statuses ONE test case is reported as, from `TestCase$status`: "Valid statuses are
/// SUCCEEDED, FAILED, ERROR, SKIPPED, and UNKNOWN." They are the keys every `statusCounts`
/// carries.
const CASE_STATUSES: [&str; 5] = ["SUCCEEDED", "FAILED", "ERROR", "SKIPPED", "UNKNOWN"];

/// One row of the table: the case, the `file-format` the section declares, the document the
/// build writes, whether the section declares the file the build actually wrote, and the
/// count each status must come to.
struct Row {
    case: &'static str,
    file_format: &'static str,
    document: &'static str,
    file_written: bool,
    counts: [i32; 5],
}

/// The file row `index` writes its results into.
fn results_file(index: usize) -> String {
    format!("results-{index}.xml")
}

/// A buildspec whose build writes each row's document into that row's own file and declares
/// one report group per row — `groups[index]` read from that file, in the row's declared
/// format. A row that declares a file the build never wrote names one beside it, which is
/// how a report comes to be read from no raw data at all.
fn buildspec(rows: &[Row], groups: &[String]) -> String {
    let mut commands = String::new();
    let mut sections = String::new();
    for (index, (row, group)) in rows.iter().zip(groups).enumerate() {
        commands.push_str(&command_line(&format!(
            "echo '{}' > {}",
            row.document,
            results_file(index)
        )));
        let declared = if row.file_written {
            results_file(index)
        } else {
            format!("never-written-{index}.xml")
        };
        sections.push_str(&format!(
            "  \"{group}\":\n    files:\n      - \"{declared}\"\n    file-format: {}\n",
            row.file_format
        ));
    }
    format!("version: 0.2\nphases:\n  build:\n    commands:\n{commands}reports:\n{sections}")
}

/// The ONE report run `group_arn` holds, read back through `BatchGetReports`.
async fn run_of(router: &MultiServiceRouter, case: &str, group_arn: &str) -> Value {
    let (arns, listing) = listed(router, group_arn, json!({})).await;
    assert_eq!(
        arns.len(),
        1,
        "case {case:?}: expected the build to have minted one run, got {listing}"
    );
    read_reports(router, &arns)
        .await
        .first()
        .cloned()
        .unwrap_or(Value::Null)
}

/// RULE: a test report's summary counts every status a case is reported as, the ones no case
/// ended in as zero, and states no span for a run nothing timed — whatever spans the raw data
/// stated for the cases themselves.
#[tokio::test]
async fn a_test_report_counts_every_status_and_states_no_timed_span() {
    let rows = [
        Row {
            case: "JUnit XML, every case passing with a span of its own",
            file_format: "JUNITXML",
            document: "<testsuite name=\"s\"><testcase classname=\"pkg.C\" name=\"adds\" \
                       time=\"0.02\"/><testcase classname=\"pkg.C\" name=\"multiplies\" \
                       time=\"0.01\"/></testsuite>",
            file_written: true,
            counts: [2, 0, 0, 0, 0],
        },
        Row {
            case: "JUnit XML stating a case of each outcome element",
            file_format: "JUNITXML",
            document: "<testsuite name=\"s\"><testcase name=\"a\" time=\"1.5\"/>\
                       <testcase name=\"b\"><failure message=\"no\"/></testcase>\
                       <testcase name=\"c\"><error message=\"boom\"/></testcase>\
                       <testcase name=\"d\"><skipped/></testcase></testsuite>",
            file_written: true,
            counts: [1, 1, 1, 1, 0],
        },
        Row {
            case: "JUnit XML whose cases state no span at all",
            file_format: "JUNITXML",
            document: "<testsuite name=\"s\"><testcase name=\"a\"/><testcase name=\"b\"/>\
                       <testcase name=\"c\"/></testsuite>",
            file_written: true,
            counts: [3, 0, 0, 0, 0],
        },
        Row {
            case: "Cucumber JSON, spans in nanoseconds and an outcome word no schema writes",
            file_format: "CUCUMBERJSON",
            document: "[{\"name\":\"f\",\"elements\":[{\"name\":\"one\",\"steps\":\
                       [{\"result\":{\"status\":\"passed\",\"duration\":10000000}}]},\
                       {\"name\":\"two\",\"steps\":[{\"result\":{\"status\":\"borked\",\
                       \"duration\":20000000}}]}]}]",
            file_written: true,
            counts: [1, 0, 0, 0, 1],
        },
        Row {
            case: "a declared file the build never wrote, so no case was read",
            file_format: "JUNITXML",
            document: "<testsuite name=\"s\"><testcase name=\"a\" time=\"9\"/></testsuite>",
            file_written: false,
            counts: [0, 0, 0, 0, 0],
        },
    ];

    let router = emulator();
    let mut groups = Vec::new();
    for index in 0..rows.len() {
        groups.push(create_group(&router, &format!("summary-group-{index}"), TYPE_TEST).await);
    }
    // ONE build produces every row's run: the buildspec declares a section per row, so each
    // report below was read from that row's own file by the same build.
    create_project(
        &router,
        "summary-project",
        json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec(&rows, &groups)}}),
    )
    .await;
    let build = settled_build(&router, "summary-project", json!({})).await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "the build's own commands all exited zero, so it must have succeeded, got {build}"
    );

    for (row, group_arn) in rows.iter().zip(&groups) {
        let report = run_of(&router, row.case, group_arn).await;
        let summary = &report["testSummary"];
        let expected: BTreeMap<&str, i32> = CASE_STATUSES
            .into_iter()
            .zip(row.counts)
            .collect::<BTreeMap<_, _>>();
        let stated: BTreeMap<&str, i32> = CASE_STATUSES
            .into_iter()
            .map(|status| {
                (
                    status,
                    i32::try_from(summary["statusCounts"][status].as_i64().unwrap_or(-1))
                        .unwrap_or(-1),
                )
            })
            .collect();
        assert_eq!(
            stated, expected,
            "case {:?}: expected every status counted as {expected:?}, got {report}",
            row.case
        );
        let total: i64 = row.counts.iter().map(|count| i64::from(*count)).sum();
        assert_eq!(
            summary["total"].as_i64(),
            Some(total),
            "case {:?}: expected total {total}, got {report}",
            row.case
        );
        assert_eq!(
            summary["durationInNanoSeconds"].as_i64(),
            Some(0),
            "case {:?}: expected no span for a run nothing timed, got {report}",
            row.case
        );
    }

    // The spans the raw data DID state are still the cases' own, reported where a case
    // reports its span: the first row's two cases, in the order its file stated them.
    let first = run_of(&router, rows[0].case, &groups[0]).await;
    let arn = first["arn"].as_str().expect("the run's ARN");
    let (status, cases) = call(&router, "DescribeTestCases", json!({"reportArn": arn})).await;
    assert_eq!(
        status, 200,
        "DescribeTestCases: expected 200, got {status} with {cases}"
    );
    let spans: Vec<(Option<&str>, Option<i64>)> = cases["testCases"]
        .as_array()
        .expect("testCases is a list")
        .iter()
        .map(|case| {
            (
                case["name"].as_str(),
                case["durationInNanoSeconds"].as_i64(),
            )
        })
        .collect();
    assert_eq!(
        spans,
        vec![
            (Some("adds"), Some(20_000_000)),
            (Some("multiplies"), Some(10_000_000)),
        ],
        "each case must report the span its own entry stated, got {cases}"
    );
}
