// SPDX-License-Identifier: CC0-1.0

//! How `ListReports` reports the report runs the ACCOUNT holds, driven end to end over the
//! wire the router serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on
//! awsJson1_1.
//!
//! RULE under test: a reporting read of the account's report runs reports the ARNs of every
//! run the account holds, whichever group each belongs to — the runs the clock owes a build
//! among them, materialised by this read like by every other reader of a report — ordered by
//! the instant each run occurred (newest first unless the request asks for ascending order),
//! narrowed to one status when the request filters on one, and cut into pages of at most
//! `maxResults` entries whose token resumes the walk where it left off.
//!
//! `report_runs_listing.rs` beside this one owns the same rule for the narrower selection one
//! report GROUP holds, and `build_report_ingestion.rs` owns what a build puts into a group.
//! The rows here differ along what the account-wide selection generalises over: how many
//! groups the runs are spread over, the order asked for, the status filtered on (every word of
//! the `ReportStatusType` catalogue), the page size (each bound of `PageSize` and one past it)
//! and where a walk resumes. Nothing is seeded into the store: every run listed here was
//! minted by a build whose own commands wrote the file it was read from.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{call, create_project, emulator, error_type, settled_build};
use super::report_group_lifecycle::create_report_group_body;

/// The `ReportType` of a group whose runs are test reports — one word of the model's
/// `ReportType` catalogue
/// (`smithy_query(query="shape",shape="ReportType",model_path="services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json")`).
const TYPE_TEST: &str = "TEST";

/// Every word of the model's `ReportStatusType` catalogue
/// (`smithy_query(query="shape",shape="ReportStatusType",…)`), which is what
/// `ReportFilter$status` — "the status used to filter reports" — takes.
const REPORT_STATUSES: [&str; 5] = [
    "GENERATING",
    "SUCCEEDED",
    "FAILED",
    "INCOMPLETE",
    "DELETING",
];

/// The file a case's buildspec writes its results into.
const RESULTS_FILE: &str = "results-file.xml";

/// A document whose every case passed, so the run it is read into succeeded.
const PASSING_DOCUMENT: &str = "<testsuite><testcase name=\"a\"/></testsuite>";

/// A document one of whose cases did not pass, so the run it is read into failed.
const FAILING_DOCUMENT: &str =
    "<testsuite><testcase name=\"b\"><failure message=\"no\"/></testcase></testsuite>";

/// How long a poll waits for the run the clock owes a build. Generous: what is waited for is
/// the CONDITION (the listing reporting the run), never an elapsed time.
const RUN_OWED_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How long one attempt pauses before the next one.
const LOOK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(50);

/// A buildspec whose build writes `document` into [`RESULTS_FILE`] and declares the report
/// group `group` to be read from it.
fn buildspec_for(group: &str, document: &str) -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - \"{}\"\nreports:\n  \
         \"{group}\":\n    files:\n      - \"{RESULTS_FILE}\"\n    file-format: JUNITXML\n",
        format!("echo '{document}' > {RESULTS_FILE}").replace('"', "\\\"")
    )
}

/// Create the TEST report group `name` over the wire, exporting nowhere, and hand back the
/// ARN the service minted for it.
async fn create_group(router: &MultiServiceRouter, name: &str) -> String {
    let (status, response) = call(
        router,
        "CreateReportGroup",
        create_report_group_body(name, TYPE_TEST, json!({"exportConfigType": "NO_EXPORT"}), None),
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

/// The ARNs `ListReports` reports with `body`'s members in the request, asserting the call
/// succeeded.
async fn listed(router: &MultiServiceRouter, body: Value) -> (Vec<String>, Value) {
    let (status, response) = call(router, "ListReports", body.clone()).await;
    assert_eq!(
        status, 200,
        "ListReports {body}: expected 200, got {status} with {response}"
    );
    let arns = response["reports"]
        .as_array()
        .unwrap_or_else(|| panic!("ListReports {body}: the answer must carry a list, got {response}"))
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect();
    (arns, response)
}

/// Create the project `project` declaring `group_arn` with `document` as its result file, then
/// build it once and hand back the run the build minted.
async fn built_run(
    router: &MultiServiceRouter,
    project: &str,
    group_arn: &str,
    document: &str,
) -> String {
    create_project(
        router,
        project,
        json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec_for(group_arn, document)}}),
    )
    .await;
    let build = settled_build(router, project, json!({})).await;
    let runs = build["reportArns"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        runs.len(),
        1,
        "the build of {project:?} must mint the one run its buildspec declared, got {build}"
    );
    runs[0].as_str().unwrap_or_default().to_string()
}

/// RULE: the account's listing reports every run of every group, newest first, and the order
/// the request asks for is that order or its reverse.
#[tokio::test]
async fn the_account_listing_reports_every_run_of_every_group_newest_first() {
    let router = emulator();
    // The rows differ along the group a run belongs to and the document it was read from:
    // two groups, three runs, minted oldest first.
    let first_group = create_group(&router, "account-runs-first").await;
    let second_group = create_group(&router, "account-runs-second").await;
    let mut minted = Vec::new();
    for (project, group, document) in [
        ("account-runs-a", &first_group, PASSING_DOCUMENT),
        ("account-runs-b", &second_group, FAILING_DOCUMENT),
        ("account-runs-c", &first_group, PASSING_DOCUMENT),
    ] {
        minted.push(built_run(&router, project, group, document).await);
    }
    let newest_first: Vec<String> = minted.iter().rev().cloned().collect();

    for (case, order, expected) in [
        ("no order asked for", None, newest_first.clone()),
        ("descending", Some("DESCENDING"), newest_first.clone()),
        ("ascending", Some("ASCENDING"), minted.clone()),
    ] {
        let body = order.map_or_else(|| json!({}), |order| json!({"sortOrder": order}));
        let (arns, response) = listed(&router, body).await;
        assert_eq!(
            arns, expected,
            "case {case:?}: expected {expected:?}, got {arns:?} in {response}"
        );
    }

    // The narrower selection is the same series: each group's own listing is this one
    // filtered to that group.
    for (case, group) in [
        ("the first group", &first_group),
        ("the second group", &second_group),
    ] {
        let (group_arns, response) = {
            let (status, response) = call(
                &router,
                "ListReportsForReportGroup",
                json!({"reportGroupArn": group}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {response}"
            );
            let arns: Vec<String> = response["reports"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|arn| arn.as_str().unwrap_or_default().to_string())
                .collect();
            (arns, response)
        };
        let from_account: Vec<String> = newest_first
            .iter()
            .filter(|arn| group_arns.contains(arn))
            .cloned()
            .collect();
        assert_eq!(
            group_arns, from_account,
            "case {case:?}: the group's own listing is the account's narrowed to it, \
             got {response}"
        );
    }
}

/// RULE: a request that filters on a status lists exactly the runs of the account that are in
/// it, which for a status no run reached is the empty page.
#[tokio::test]
async fn the_account_listing_narrows_to_the_status_it_filters_on() {
    let router = emulator();
    let group = create_group(&router, "account-runs-filtered").await;
    let passed = built_run(&router, "account-filter-a", &group, PASSING_DOCUMENT).await;
    let failed = built_run(&router, "account-filter-b", &group, FAILING_DOCUMENT).await;

    // The rows are every word of the catalogue the member takes, so the two statuses the
    // runs reached and the three no run of this account is in are each asserted.
    for status in REPORT_STATUSES {
        let expected: Vec<String> = match status {
            "SUCCEEDED" => vec![passed.clone()],
            "FAILED" => vec![failed.clone()],
            _ => Vec::new(),
        };
        let (arns, response) = listed(&router, json!({"filter": {"status": status}})).await;
        assert_eq!(
            arns, expected,
            "case {status:?}: expected {expected:?}, got {arns:?} in {response}"
        );
    }

    // A status no report run reaches is a bad request, whichever listing serves it.
    let (status, body) = call(
        &router,
        "ListReports",
        json!({"filter": {"status": "NOT_A_STATUS"}}),
    )
    .await;
    assert_eq!(
        status, 400,
        "a status outside the catalogue is refused, got {status} with {body}"
    );
    assert!(
        error_type(&body).contains("InvalidInputException"),
        "a status outside the catalogue is refused as input, got {body}"
    );
}

/// RULE: a page holds at most `maxResults` ARNs and its token resumes the walk at the entry it
/// names, a size outside the range the model declares is refused rather than clamped, and a
/// token opening no page is refused.
///
/// The bounds are `PageSize`'s own (`@range(min: 1, max: 100)`), tested at each bound and one
/// past each.
#[tokio::test]
async fn the_account_listing_pages_the_runs_it_reports() {
    let router = emulator();
    let group = create_group(&router, "account-runs-paged").await;
    let mut minted = Vec::new();
    for project in ["account-page-a", "account-page-b", "account-page-c"] {
        minted.push(built_run(&router, project, &group, PASSING_DOCUMENT).await);
    }
    let newest_first: Vec<String> = minted.iter().rev().cloned().collect();

    // Walked at each page size, a listing reports every run exactly once, in the one order.
    for size in [1, 2, 3, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({"maxResults": size});
            if let (Value::Object(members), Some(resume)) = (&mut body, token.as_ref()) {
                members.insert("nextToken".to_string(), json!(resume));
            }
            let (page, response) = listed(&router, body).await;
            assert!(
                page.len() <= usize::try_from(size).unwrap_or_default(),
                "case {size}: a page holds at most the size asked for, got {response}"
            );
            walked.extend(page);
            token = response["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                walked.len() <= newest_first.len(),
                "case {size}: the walk must terminate, got {walked:?}"
            );
        }
        assert_eq!(
            walked, newest_first,
            "case {size}: expected the whole series once, got {walked:?}"
        );
    }

    for (case, max_results) in [
        ("one below the minimum", 0),
        ("one past the maximum", 101),
        ("negative", -1),
    ] {
        let (status, body) = call(&router, "ListReports", json!({"maxResults": max_results})).await;
        assert_eq!(
            status, 400,
            "case {case:?} (maxResults {max_results}): expected 400, got {status} with {body}"
        );
        assert!(
            error_type(&body).contains("InvalidInputException"),
            "case {case:?} (maxResults {max_results}): expected InvalidInputException, got {body}"
        );
    }

    for (case, token) in [
        ("a token naming no run", "not-a-token"),
        ("an empty token", ""),
    ] {
        let (status, body) = call(&router, "ListReports", json!({"nextToken": token})).await;
        assert_eq!(
            (status, error_type(&body)),
            (400, "InvalidInputException".to_string()),
            "case {case:?} ({token:?}): expected 400 InvalidInputException, got {status} \
             with {body}"
        );
    }
}

/// RULE (the materialisation every reader of a report makes): a run is produced by the build
/// whose buildspec declared its group at the instant the clock made it due, whether or not
/// anybody read that build — so the account's listing reports it without the build having
/// been read at all.
#[tokio::test]
async fn a_run_the_clock_owes_a_build_is_listed_without_the_build_being_read() {
    let router = emulator();
    let group = create_group(&router, "account-runs-owed").await;
    let project = "account-runs-owed-project";
    create_project(
        &router,
        project,
        json!({
            "source": {"type": "NO_SOURCE", "buildspec": buildspec_for(&group, PASSING_DOCUMENT)},
        }),
    )
    .await;
    let (status, started) = call(&router, "StartBuild", json!({"projectName": project})).await;
    assert_eq!(
        status, 200,
        "StartBuild must mint a build, got {status} with {started}"
    );

    // The ONLY reads this makes are of the account's reports: nothing reads the build, so
    // whether its run has been produced is this listing's own to materialise.
    let giving_up_at = ::tokio::time::Instant::now() + RUN_OWED_DEADLINE;
    let listed_run = loop {
        let (arns, response) = listed(&router, json!({})).await;
        if let Some(arn) = arns.first() {
            break arn.clone();
        }
        assert!(
            ::tokio::time::Instant::now() < giving_up_at,
            "the run the clock owes the build must be listed, last read {response}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };

    // And it is the run of THAT group, readable with the cases its result file declared.
    let (status, read) = call(
        &router,
        "BatchGetReports",
        json!({"reportArns": [listed_run.clone()]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReports must serve the listed run, got {status} with {read}"
    );
    assert_eq!(
        read["reports"][0]["reportGroupArn"],
        json!(group),
        "expected the listed run to belong to the group the buildspec declared, got {read}"
    );
    let (status, cases) = call(
        &router,
        "DescribeTestCases",
        json!({"reportArn": listed_run}),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeTestCases must serve the listed run, got {status} with {cases}"
    );
    assert_eq!(
        cases["testCases"].as_array().map(Vec::len),
        Some(1),
        "expected the listed run to serve the one case its result file declared, got {cases}"
    );
}
