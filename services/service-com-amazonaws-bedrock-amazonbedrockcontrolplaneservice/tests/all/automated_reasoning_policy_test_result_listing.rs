// SPDX-License-Identifier: CC0-1.0

//! `ListAutomatedReasoningPolicyTestResults` end to end, over the same `MultiServiceRouter`
//! the emulator boots (`crate::support`).
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **A listing reports one result per test the policy holds**: the run of that test
//!    against this build workflow when a test workflow has run it — the SAME object a read of
//!    that one result reports, member for member — and otherwise the test as the run it has
//!    not had: the status of a run that has not started and none of the members a run reaches.
//!    Rows differ along what the rule generalises over: how many tests the policy holds, how
//!    many of them the test workflow selected, and the forms a test takes
//!    (`queryContent`/`confidenceThreshold` present or absent, and the
//!    `AutomatedReasoningCheckResult` it expects).
//! 2. **The pages partition the results with neither a gap nor a repeat**, for page sizes
//!    spanning one result per page, a size that leaves a short last page, the whole listing in
//!    one page and a size larger than the listing — each page carrying exactly the slice of
//!    the one-page listing it stands for.
//! 3. **A listing is addressed by its policy AND its build workflow**: an ARN naming no
//!    policy of this account and an id naming no build workflow of that policy are refused
//!    with `ResourceNotFoundException` rather than answered with an empty page, each in the
//!    wording that surface states, while a policy holding no test at all is the empty page.
//! 4. **A `nextToken` this listing could never have issued is refused** with 400
//!    `ValidationException` carrying this service's sentence for that refusal, and a token a
//!    page really did hand back still works afterwards.
//!
//! Every expectation is derived from the model, cited per row
//! (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicyTestResults")` /
//! `query="shape"`). A run completes a fraction of a second after the test workflow
//! scheduled it, so the suite POLLS the listing until every run it reports is terminal
//! rather than waiting a fixed time for it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::automated_reasoning_policy_test_cases::{create_policy, create_test_case, CHECK_RESULTS};
use crate::automated_reasoning_policy_test_workflows::{get_test_result, start_test_workflow};
use crate::support::{emulator, label, seed_build_workflow, Emulator, Reply, ACCOUNT, REGION};

/// The `AutomatedReasoningPolicyBuildWorkflowType` these rows build with
/// (`AutomatedReasoningPolicyBuildWorkflowType$INGEST_CONTENT`).
const INGEST_CONTENT: &str = "INGEST_CONTENT";

/// How long ago a seeded build workflow was started, so the clock has already carried it to
/// the terminal status a test workflow may run against: the whole progression a start arms,
/// and more.
const LONG_BUILT: Duration =
    bedrock::state::BUILD_WORKFLOW_COMPLETE_AFTER.saturating_add(Duration::from_secs(1));

/// Every `AutomatedReasoningPolicyTestRunStatus` the model admits
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestRunStatus")`).
const TEST_RUN_STATUSES: &[&str] = &[
    "NOT_STARTED",
    "SCHEDULED",
    "IN_PROGRESS",
    "COMPLETED",
    "FAILED",
];

/// The status a stored test carries in this listing while no test workflow has run it
/// against the build workflow (`AutomatedReasoningPolicyTestRunStatus$NOT_STARTED`).
const NOT_STARTED: &str = "NOT_STARTED";

/// The terminal status the clock owes a run a test workflow scheduled
/// (`AutomatedReasoningPolicyTestRunStatus$COMPLETED`).
const COMPLETED: &str = "COMPLETED";

/// How long the suite is willing to wait for the completion the clock owes a scheduled run.
///
/// Generous on purpose: the span itself is a fraction of a second, and the condition is
/// polled rather than slept through, so a loaded host only makes the walk longer and never
/// makes it fail.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll waits between two looks at the listing.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// A `AutomatedReasoningPolicyBuildWorkflowId` nothing in a fresh store has started, in the
/// hyphenated UUIDv4 form the member's pattern spells
/// (`^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$`).
const UNSTARTED_WORKFLOW_ID: &str = "00000000-0000-4000-8000-000000000000";

/// The `ResourceNotFoundException` sentence the TEST surface answers for a build workflow a
/// request NAMES that nothing holds: fixed text, naming neither the policy nor the id the
/// request carried.
const WORKFLOW_NOT_FOUND_MESSAGE: &str = "Build workflow not found";

/// This service's own sentence for a `nextToken` it never issued, which is what a listing
/// whose own API states no other answers. Spelled out here rather than read off the crate, so
/// a re-wording fails this suite instead of following it.
const PAGINATION_TOKEN_INVALID: &str = "This pagination token is invalid.";

/// The `ResourceNotFoundException` sentence a LISTING answers for a `policyArn` this account
/// holds no policy under — the same words a read of the policy answers, terminated, which is
/// what every listing of this resource and its children states.
const POLICY_NOT_FOUND_ON_LISTING_MESSAGE: &str = "Policy does not exist.";

/// One test to store under a policy, spanning the forms
/// `CreateAutomatedReasoningPolicyTestCase`'s input takes.
struct TestSpec {
    guard_content: &'static str,
    query_content: Option<&'static str>,
    expected_result: &'static str,
    confidence_threshold: Option<f64>,
}

/// Store `specs` under `policy_arn` and hand back the ids the creates minted, in ASCENDING
/// order — the `testCaseId` order both this listing and the listing of the tests walk.
async fn stored_tests(emu: &Emulator, policy_arn: &str, specs: &[TestSpec]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for spec in specs {
        let mut body = json!({
            "guardContent": spec.guard_content,
            "expectedAggregatedFindingsResult": spec.expected_result,
        });
        if let Some(query_content) = spec.query_content {
            body["queryContent"] = json!(query_content);
        }
        if let Some(threshold) = spec.confidence_threshold {
            body["confidenceThreshold"] = json!(threshold);
        }
        let created = create_test_case(emu, policy_arn, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the test create must answer 200, got {} {:?}",
            spec.guard_content, created.status, created.body
        );
        ids.push(created.text("testCaseId"));
    }
    ids.sort();
    ids
}

/// `ListAutomatedReasoningPolicyTestResults`: the policy ARN and the build workflow id are
/// path labels, while `maxResults` and `nextToken` travel in the query string
/// (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicyTestResults")`).
async fn list_test_results(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    query: &str,
) -> Reply {
    let path = format!(
        "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/test-results",
        label(policy_arn)
    );
    let path = if query.is_empty() {
        path
    } else {
        format!("{path}?{query}")
    };
    emu.call("GET", &path, None).await
}

/// The `testResults` of a successful listing, which the model requires of every success
/// (`ListAutomatedReasoningPolicyTestResultsResponse$testResults`).
fn listed(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the listing must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("testResults")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: testResults is modelled @required, got {:?}",
                reply.body
            )
        })
        .clone()
}

/// The `testCase.testCaseId` of every result a listing carries, in the order it carries them.
fn listed_ids(case: &str, reply: &Reply) -> Vec<String> {
    listed(case, reply)
        .iter()
        .map(|result| text_at(case, result, &["testCase", "testCaseId"]))
        .collect()
}

/// A member of a listed result as a string, naming the case when it is absent.
fn text_at(case: &str, result: &Value, path: &[&str]) -> String {
    let mut cursor = result;
    for member in path {
        cursor = cursor.get(member).unwrap_or_else(|| {
            panic!("case {case:?}: the result has no {member}: {result:?}")
        });
    }
    cursor
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {path:?} is not a string: {cursor:?}"))
        .to_string()
}

/// The members a result REACHES, which are reported once a run has completed and not before
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestResult")`, where both are
/// optional).
const REACHED_MEMBERS: &[&str] = &["testRunResult", "aggregatedTestFindingsResult"];

/// That `result` reports a test nothing has run yet: the status of a run that has not started,
/// the EMPTY findings list every projected result carries one of, and neither of the members a
/// run REACHES.
fn assert_not_started(case: &str, result: &Value) {
    let status = text_at(case, result, &["testRunStatus"]);
    assert_eq!(
        status, NOT_STARTED,
        "case {case:?}: a test no run of this build workflow has run carries {NOT_STARTED}, got \
         {status:?} in {result:?}"
    );
    assert_eq!(
        result.get("testFindings").and_then(Value::as_array),
        Some(&Vec::new()),
        "case {case:?}: nothing has run, so the result reports an empty testFindings: {result:?}"
    );
    for member in REACHED_MEMBERS {
        assert_eq!(
            result.get(member),
            None,
            "case {case:?}: nothing has run, so the result reports no {member}: {result:?}"
        );
    }
    // The instant a result reports is modelled `@timestampFormat("date-time")`, so the wire
    // form is an RFC 3339 string whatever the run's state.
    let updated_at = text_at(case, result, &["updatedAt"]);
    crate::support::date_time_seconds(case, &updated_at);
}

/// The whole listing of `(policy_arn, build_workflow_id)`, once every run `completed` names
/// has reached the terminal status the clock owes it — while every other test the policy holds
/// is still reported as the run it has not had.
///
/// The condition is POLLED, not slept for: the completion of a run is due a fraction of a
/// second after the test workflow scheduled it, and looking again until it holds is what
/// makes the walk below independent of how fast the host runs.
async fn settled_listing(
    case: &str,
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    completed: &[String],
    total: usize,
) -> Reply {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let listing =
            list_test_results(emu, policy_arn, build_workflow_id, "maxResults=1000").await;
        let results = listed(case, &listing);
        let settled = results.len() == total
            && results.iter().all(|result| {
                let id = text_at(case, result, &["testCase", "testCaseId"]);
                let status = text_at(case, result, &["testRunStatus"]);
                if completed.contains(&id) {
                    status == COMPLETED
                } else {
                    status == NOT_STARTED
                }
            });
        if settled {
            return listing;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the clock owes every scheduled run its completion, so the listing \
             must report {total} test(s), {} of them in {COMPLETED} and the rest in \
             {NOT_STARTED}, got {:?}",
            completed.len(),
            listing.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------------------
// 1. A listing reports one result per test, as a read of each run reports it.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_listing_reports_every_test_as_the_read_of_that_result_reports_it() {
    /// (case, the tests stored under the policy, which of them the test workflow names by
    /// index — `None` names none at all, so every test of the policy runs; a selection names
    /// at most ONE test, since `testCaseIds` is modelled `@length(max: 1)`).
    struct Row {
        case: &'static str,
        tests: &'static [TestSpec],
        selected: Option<&'static [usize]>,
    }

    // Rows differing along what the rule generalises over: how many tests the policy holds,
    // how many of them the workflow selected, and the forms a test takes.
    const ROWS: &[Row] = &[
        Row {
            case: "one test, the workflow names none, so every test runs",
            tests: &[TestSpec {
                guard_content: "the order was refunded in full",
                query_content: None,
                expected_result: CHECK_RESULTS[0],
                confidence_threshold: None,
            }],
            selected: None,
        },
        Row {
            case: "two tests, the workflow names one",
            tests: &[
                TestSpec {
                    guard_content: "a refund is owed after 30 days",
                    query_content: Some("is a refund owed?"),
                    expected_result: CHECK_RESULTS[1],
                    confidence_threshold: Some(0.5),
                },
                TestSpec {
                    guard_content: "no refund is owed after 30 days",
                    query_content: None,
                    expected_result: CHECK_RESULTS[2],
                    confidence_threshold: None,
                },
            ],
            selected: Some(&[0]),
        },
        Row {
            case: "three tests, the workflow names the last of them",
            tests: &[
                TestSpec {
                    guard_content: "the warranty covers the part",
                    query_content: Some("is the part covered?"),
                    expected_result: CHECK_RESULTS[3],
                    confidence_threshold: Some(1.0),
                },
                TestSpec {
                    guard_content: "the warranty covers labour",
                    query_content: Some("is labour covered?"),
                    expected_result: CHECK_RESULTS[4],
                    confidence_threshold: None,
                },
                TestSpec {
                    guard_content: "the warranty covers nothing",
                    query_content: None,
                    expected_result: CHECK_RESULTS[5],
                    confidence_threshold: Some(0.0),
                },
            ],
            selected: Some(&[2]),
        },
        Row {
            case: "three tests, the workflow names none, so every test runs",
            tests: &[
                TestSpec {
                    guard_content: "the seat is reserved",
                    query_content: Some("is the seat reserved?"),
                    expected_result: CHECK_RESULTS[6],
                    confidence_threshold: Some(0.75),
                },
                TestSpec {
                    guard_content: "the seat is free",
                    query_content: None,
                    expected_result: CHECK_RESULTS[0],
                    confidence_threshold: None,
                },
                TestSpec {
                    guard_content: "the seat does not exist",
                    query_content: Some("does the seat exist?"),
                    expected_result: CHECK_RESULTS[1],
                    confidence_threshold: Some(0.25),
                },
            ],
            selected: None,
        },
    ];

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emu = emulator();
        // `AutomatedReasoningPolicyName` is `[0-9a-zA-Z-_ ]+`, so the row's own case text is
        // not a name this create takes.
        let policy_arn =
            create_policy(&emu, &format!("test result listing policy {index}")).await;
        let ids = stored_tests(&emu, &policy_arn, row.tests).await;
        let build_workflow_id =
            seed_build_workflow(&emu, &policy_arn, INGEST_CONTENT, LONG_BUILT, |_| {});

        // Which ids the workflow runs, in the id order the listing walks.
        let selection: Option<Vec<&str>> = row
            .selected
            .map(|indices| indices.iter().map(|index| ids[*index].as_str()).collect());
        let mut ran_ids: Vec<String> = match row.selected {
            Some(indices) => indices.iter().map(|index| ids[*index].clone()).collect(),
            None => ids.clone(),
        };
        ran_ids.sort();

        // Before any test workflow has run, the listing already reports every test the
        // policy holds, each as the run it has not had.
        let untested = list_test_results(&emu, &policy_arn, &build_workflow_id, "").await;
        assert_eq!(
            listed_ids(case, &untested),
            ids,
            "case {case:?}: before anything ran, the listing reports every test of the policy, \
             got {:?}",
            untested.body
        );
        for result in listed(case, &untested) {
            assert_not_started(case, &result);
        }

        let started = start_test_workflow(
            &emu,
            &policy_arn,
            &build_workflow_id,
            selection.as_deref(),
            None,
        )
        .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: the test workflow must start, got {} {:?}",
            started.status, started.body
        );

        // Whatever the clock has made due by now, every status a listing reports is one the
        // model admits.
        let first = list_test_results(&emu, &policy_arn, &build_workflow_id, "").await;
        for result in listed(case, &first) {
            let status = text_at(case, &result, &["testRunStatus"]);
            assert!(
                TEST_RUN_STATUSES.contains(&status.as_str()),
                "case {case:?}: {status:?} is not an AutomatedReasoningPolicyTestRunStatus"
            );
        }

        let listing = settled_listing(
            case,
            &emu,
            &policy_arn,
            &build_workflow_id,
            &ran_ids,
            ids.len(),
        )
        .await;
        assert_eq!(
            listed_ids(case, &listing),
            ids,
            "case {case:?}: the listing reports every test of the policy, in testCaseId order, \
             got {:?}",
            listing.body
        );
        assert_eq!(
            listing.get("nextToken"),
            Value::Null,
            "case {case:?}: a listing that fits one page carries no nextToken, got {:?}",
            listing.body
        );

        // A test this build workflow RAN is the SAME object a read of that one result
        // reports, member for member save the finding DETAIL the read alone serves; a test it
        // did not run is still listed, as the run it has not had, while a READ of that result
        // is a 404 — the two surfaces answer a result nothing has run differently.
        let results = listed(case, &listing);
        for id in &ids {
            let read = get_test_result(&emu, &policy_arn, &build_workflow_id, id).await;
            let listed_result = results
                .iter()
                .find(|result| text_at(case, result, &["testCase", "testCaseId"]) == *id)
                .unwrap_or_else(|| panic!("case {case:?}: {id:?} must be listed"));
            assert_eq!(
                text_at(case, listed_result, &["policyArn"]),
                policy_arn,
                "case {case:?}: a result carries the policy it was tested against"
            );
            if ran_ids.contains(id) {
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: the read of {id:?} must answer 200, got {} {:?}",
                    read.status, read.body
                );
                let mut read_result = read.get("testResult");
                // The listing reports the verdict with the findings list EMPTY, so the two are
                // compared with the detail the read alone carries set aside.
                let read_findings = read_result
                    .get("testFindings")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the read of {id:?} reports no testFindings")
                    });
                assert!(
                    !read_findings.is_empty(),
                    "case {case:?}: the read of {id:?} serves the finding the run reached, got \
                     {read_findings:?}"
                );
                assert_eq!(
                    listed_result.get("testFindings").and_then(Value::as_array),
                    Some(&Vec::new()),
                    "case {case:?}: the listed result {id:?} withholds the finding detail, got \
                     {listed_result:?}"
                );
                if let Value::Object(members) = &mut read_result {
                    members.insert("testFindings".to_string(), Value::Array(Vec::new()));
                }
                assert_eq!(
                    *listed_result, read_result,
                    "case {case:?}: the listed result {id:?} must match the read, got \
                     {listed_result:?}"
                );
            } else {
                assert_not_started(case, listed_result);
                assert_eq!(
                    read.status, 404,
                    "case {case:?}: {id:?} was not run, so a read of its result is 404, got {} \
                     {:?}",
                    read.status, read.body
                );
            }
        }

        // A listing REPORTS: a second one reports the same results, instants included.
        let again = list_test_results(&emu, &policy_arn, &build_workflow_id, "maxResults=1000").await;
        assert_eq!(
            listed(case, &again),
            results,
            "case {case:?}: a listing writes nothing a later caller sees, got {:?}",
            again.body
        );
    }
}

// ---------------------------------------------------------------------------------------
// 2. The pages.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_pages_of_a_listing_partition_the_results_of_its_build_workflow() {
    let case = "the pages of a test result listing";
    let emu = emulator();
    let policy_arn = create_policy(&emu, "test result paging policy").await;
    let specs: Vec<TestSpec> = (0..5)
        .map(|index| TestSpec {
            guard_content: [
                "claim one",
                "claim two",
                "claim three",
                "claim four",
                "claim five",
            ][index],
            query_content: None,
            expected_result: CHECK_RESULTS[index % CHECK_RESULTS.len()],
            confidence_threshold: None,
        })
        .collect();
    let ids = stored_tests(&emu, &policy_arn, &specs).await;
    let build_workflow_id =
        seed_build_workflow(&emu, &policy_arn, INGEST_CONTENT, LONG_BUILT, |_| {});
    let started =
        start_test_workflow(&emu, &policy_arn, &build_workflow_id, None, None).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: the test workflow must start, got {} {:?}",
        started.status, started.body
    );

    // Every run terminal first, so the pages below are cut over a listing that no longer
    // changes under them.
    let whole = settled_listing(case, &emu, &policy_arn, &build_workflow_id, &ids, ids.len()).await;
    let all_results = listed(case, &whole);

    // Page sizes differing along what the rule generalises over: one run per page, a size
    // that leaves a short last page, the whole listing in one page, and a size larger than
    // the listing.
    for page_size in [1_usize, 2, ids.len(), ids.len() + 3] {
        let page_case = format!("{case}, page size {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let query = match &token {
                Some(token) => format!("maxResults={page_size}&nextToken={token}"),
                None => format!("maxResults={page_size}"),
            };
            let page = list_test_results(&emu, &policy_arn, &build_workflow_id, &query).await;
            let results = listed(&page_case, &page);
            assert!(
                results.len() <= page_size,
                "case {page_case:?}: a page holds at most {page_size} result(s), got {}",
                results.len()
            );
            // Each page is exactly the slice of the one-page listing it stands for.
            let offset = walked.len();
            assert_eq!(
                results,
                all_results[offset..offset + results.len()].to_vec(),
                "case {page_case:?}: the page at offset {offset} must report the same results the \
                 whole listing does, got {:?}",
                page.body
            );
            walked.extend(listed_ids(&page_case, &page));
            pages += 1;
            assert!(
                pages <= ids.len() + 1,
                "case {page_case:?}: the walk must terminate, got {walked:?}"
            );
            match page.get("nextToken").as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, ids,
            "case {page_case:?}: the pages partition the results with neither a gap nor a \
             repeat, got {walked:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 3. What the listing is addressed by.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_listing_is_addressed_by_its_policy_and_its_build_workflow() {
    let emu = emulator();
    let policy_arn = create_policy(&emu, "test result addressing policy").await;
    let other_arn = create_policy(&emu, "test result addressing other policy").await;
    let ids = stored_tests(
        &emu,
        &policy_arn,
        &[TestSpec {
            guard_content: "the addressed claim",
            query_content: None,
            expected_result: CHECK_RESULTS[0],
            confidence_threshold: None,
        }],
    )
    .await;
    let build_workflow_id =
        seed_build_workflow(&emu, &policy_arn, INGEST_CONTENT, LONG_BUILT, |_| {});
    let other_workflow_id =
        seed_build_workflow(&emu, &other_arn, INGEST_CONTENT, LONG_BUILT, |_| {});
    let started =
        start_test_workflow(&emu, &policy_arn, &build_workflow_id, None, None).await;
    assert_eq!(
        started.status, 200,
        "the test workflow must start, got {} {:?}",
        started.status, started.body
    );
    settled_listing(
        "the addressed listing",
        &emu,
        &policy_arn,
        &build_workflow_id,
        &ids,
        ids.len(),
    )
    .await;

    // An ARN naming no policy of this account: an id nothing minted, and a policy of
    // another region. The refusal is about the POLICY, so it is that surface's sentence.
    for (case, arn) in [
        (
            "a policy id nothing minted",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/00000000000z"),
        ),
        (
            "a policy ARN of another region",
            policy_arn.replace(REGION, "eu-west-1"),
        ),
    ] {
        let listing = list_test_results(&emu, &arn, &build_workflow_id, "").await;
        assert_eq!(
            (listing.status, listing.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: {arn:?} names no policy of this account, so the listing is refused, \
             got {} {:?}",
            listing.status,
            listing.body
        );
        assert_eq!(
            listing.text("message"),
            POLICY_NOT_FOUND_ON_LISTING_MESSAGE,
            "case {case:?}: a listing words the absent policy its own way, got {:?}",
            listing.body
        );
    }

    // A build workflow id of that policy that names no workflow of it: one nothing started,
    // and one of ANOTHER policy — the pair addresses the listing, so another policy's id
    // names nothing here.
    for (case, workflow_id) in [
        ("a build workflow id nothing started", UNSTARTED_WORKFLOW_ID),
        (
            "another policy's build workflow id",
            other_workflow_id.as_str(),
        ),
    ] {
        let listing = list_test_results(&emu, &policy_arn, workflow_id, "").await;
        assert_eq!(
            (listing.status, listing.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: {workflow_id:?} names no build workflow of this policy, so the \
             listing is refused, got {} {:?}",
            listing.status,
            listing.body
        );
        assert_eq!(
            listing.text("message"),
            WORKFLOW_NOT_FOUND_MESSAGE,
            "case {case:?}: the absent build workflow carries the test surface's sentence, got \
             {:?}",
            listing.body
        );
    }

    // A build workflow that EXISTS and has run nothing still reports every test the policy
    // holds, each as the run it has not had — which is how a caller sees what is left to run.
    let unrun = seed_build_workflow(&emu, &policy_arn, INGEST_CONTENT, LONG_BUILT, |_| {});
    let untested = list_test_results(&emu, &policy_arn, &unrun, "").await;
    let untested_case = "a build workflow nothing has tested";
    assert_eq!(
        listed_ids(untested_case, &untested),
        ids,
        "case {untested_case:?}: the listing reports every test of the policy, got {:?}",
        untested.body
    );
    for result in listed(untested_case, &untested) {
        assert_not_started(untested_case, &result);
    }

    // A policy holding no test at all is the empty page, which is a different answer from a
    // refusal.
    let bare_arn = create_policy(&emu, "test result addressing bare policy").await;
    let bare_workflow = seed_build_workflow(&emu, &bare_arn, INGEST_CONTENT, LONG_BUILT, |_| {});
    let empty = list_test_results(&emu, &bare_arn, &bare_workflow, "").await;
    let empty_case = "a policy holding no test";
    assert_eq!(
        listed(empty_case, &empty),
        Vec::<Value>::new(),
        "case {empty_case:?}: the listing is the empty page, got {:?}",
        empty.body
    );
    assert_eq!(
        empty.get("nextToken"),
        Value::Null,
        "case {empty_case:?}: an empty page carries no nextToken, got {:?}",
        empty.body
    );
}

// ---------------------------------------------------------------------------------------
// 4. The pagination token.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_next_token_outside_the_cursor_form_is_refused() {
    let case = "an unissued pagination token";
    let emu = emulator();
    let policy_arn = create_policy(&emu, "test result token policy").await;
    let specs: Vec<TestSpec> = ["token claim one", "token claim two", "token claim three"]
        .into_iter()
        .map(|guard_content| TestSpec {
            guard_content,
            query_content: None,
            expected_result: CHECK_RESULTS[0],
            confidence_threshold: None,
        })
        .collect();
    let ids = stored_tests(&emu, &policy_arn, &specs).await;
    let build_workflow_id =
        seed_build_workflow(&emu, &policy_arn, INGEST_CONTENT, LONG_BUILT, |_| {});
    let started =
        start_test_workflow(&emu, &policy_arn, &build_workflow_id, None, None).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: the test workflow must start, got {} {:?}",
        started.status, started.body
    );
    settled_listing(case, &emu, &policy_arn, &build_workflow_id, &ids, ids.len()).await;

    // Rows differing along what a cursor is NOT: too short, too long, lower case (outside
    // `AutomatedReasoningPolicyTestCaseId`'s `^[0-9A-Z]{12}$`) and a token shaped like the
    // cursor another listing of this service pages with. A WELL-FORMED token names a
    // position in the id order, which the paging test walks.
    for (row, token) in [
        ("too short", "AAAA"),
        ("too long", "AAAAAAAAAAAAA"),
        ("lower case", "aaaaaaaaaaaa"),
        ("another listing's cursor", "abc123/00000000"),
    ] {
        let listing = list_test_results(
            &emu,
            &policy_arn,
            &build_workflow_id,
            &format!("nextToken={token}"),
        )
        .await;
        assert_eq!(
            (listing.status, listing.error.as_deref()),
            (400, Some("ValidationException")),
            "case {row:?}: a token outside the cursor form is refused, got {} {:?}",
            listing.status,
            listing.body
        );
        assert_eq!(
            listing.text("message"),
            PAGINATION_TOKEN_INVALID,
            "case {row:?}: the refusal carries this service's sentence for an unissued token, \
             got {:?}",
            listing.body
        );
    }

    // The refusal READ the request and wrote nothing: a token a page really did hand back is
    // still usable after one.
    let first = list_test_results(&emu, &policy_arn, &build_workflow_id, "maxResults=1").await;
    let token = first
        .get("nextToken")
        .as_str()
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a page shorter than the listing hands a token back: {:?}", first.body)
        });
    let next = list_test_results(
        &emu,
        &policy_arn,
        &build_workflow_id,
        &format!("maxResults=1&nextToken={token}"),
    )
    .await;
    assert_eq!(
        listed_ids(case, &next),
        vec![ids[1].clone()],
        "case {case:?}: the token a page handed back resumes the walk, got {:?}",
        next.body
    );
}
