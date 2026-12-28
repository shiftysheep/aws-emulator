// SPDX-License-Identifier: CC0-1.0

//! Where the FINDINGS of an Automated Reasoning policy test run are reported, end to end over
//! the same `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! The rule under test, asserted over a SET of runs rather than over one recorded request:
//!
//! **A projected `AutomatedReasoningPolicyTestResult` always serializes its findings list, and
//! the per-finding DETAIL is served by the read of ONE result alone.** `testFindings` targets
//! `AutomatedReasoningCheckFindingList` (`@length(0, 20)`,
//! `smithy_query(query="shape",shape="AutomatedReasoningPolicyTestResult")`), so "the run
//! produced no finding" is the EMPTY list rather than an absent member — a client that walks
//! the list needs no null guard, and "no finding" and "findings not reported" stay different
//! answers. A LISTING of a build workflow's results reports each result's status, its
//! `aggregatedTestFindingsResult` and its `testRunResult` with that list empty, whatever the
//! run reached; the read of one result reports the findings the run produced, and the member
//! populated there is the one the aggregate names.
//!
//! The rows differ along what the rule generalises over: the `AutomatedReasoningCheckResult`
//! the run reaches (content the policy's rules imply, content they contradict, content they
//! decide neither way, content about nothing the policy declares), and whether a run happened
//! at all — a test stored after the workflow ran is listed as the run it has not had, and its
//! findings list is empty for that reason instead.
//!
//! Nothing here waits on the wall clock: a run completes a fraction of a second after the test
//! workflow schedules it, so the suite POLLS the listing until every run it selected is
//! terminal.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::support::{age_build_workflow, emulator, label, Emulator, Reply};

/// How long the suite is willing to poll for the completion the clock owes a scheduled run.
///
/// Generous on purpose: the span itself is a fraction of a second and the condition is polled
/// rather than slept through, so a loaded host only makes the walk longer.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll waits between two looks at the listing.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far a build workflow is aged to be past the completion its start armed, which is the one
/// state a test workflow may run against.
const PAST_THE_BUILD: Duration = Duration::from_secs(20);

/// A source document's bytes on the wire: `AutomatedReasoningPolicyBuildDocumentBlob` is a
/// `blob`, carried base64-encoded — this is `policy rules`.
const DOCUMENT_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// The terminal status the clock owes a run a test workflow scheduled
/// (`AutomatedReasoningPolicyTestRunStatus$COMPLETED`).
const COMPLETED: &str = "COMPLETED";

/// The status a stored test no run of this build workflow has covered carries in the listing
/// (`AutomatedReasoningPolicyTestRunStatus$NOT_STARTED`).
const NOT_STARTED: &str = "NOT_STARTED";

/// The policy logic the rows are checked against: a numeric concept, a boolean one and one of a
/// custom type, with one rule over each of the first two, so a row's finding comes from a
/// policy that HAS logic.
fn policy_definition() -> Value {
    json!({
        "version": "1",
        "types": [{
            "name": "Room grade",
            "description": "the grade of room a booking is for",
            "values": [
                { "value": "standard", "description": "the usual room" },
                { "value": "suite", "description": "the large room" },
            ],
        }],
        "variables": [
            {
                "name": "nightsBooked",
                "type": "int",
                "description": "how many nights the booking covers",
            },
            {
                "name": "breakfastIncluded",
                "type": "bool",
                "description": "whether the booking includes breakfast",
            },
            {
                "name": "roomGrade",
                "type": "Room grade",
                "description": "the grade of room the booking is for",
            },
        ],
        "rules": [
            {
                "id": "STAY00000001",
                "expression": "(=> (>= nightsBooked 7) breakfastIncluded)",
            },
            {
                "id": "STAY00000002",
                "expression": "(=> (= roomGrade suite) breakfastIncluded)",
            },
        ],
    })
}

/// One row: a content to validate and the result the run over it reaches, with the member of
/// `AutomatedReasoningCheckFinding` the read of that result must populate
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckFinding")`).
struct Row {
    case: &'static str,
    guard_content: &'static str,
    query_content: Option<&'static str>,
    /// The `AutomatedReasoningCheckResult` the run reaches, or `None` for the row no run
    /// covers.
    result: Option<&'static str>,
    /// The union member the READ of that result populates, where a run reached one.
    member: Option<&'static str>,
}

/// The table: one row per shape of outcome the check reaches, plus the row no run covers.
const ROWS: &[Row] = &[
    Row {
        case: "content the policy's rules imply",
        guard_content: "The stay covers 10 nights. Breakfast is included.",
        query_content: Some("What does the booking include?"),
        result: Some("VALID"),
        member: Some("valid"),
    },
    Row {
        case: "content a rule contradicts",
        guard_content: "The stay covers 10 nights but breakfast is not included.",
        query_content: None,
        result: Some("INVALID"),
        member: Some("invalid"),
    },
    Row {
        case: "content the rules decide neither way",
        guard_content: "The stay covers 10 nights.",
        query_content: None,
        result: Some("SATISFIABLE"),
        member: Some("satisfiable"),
    },
    Row {
        case: "content about nothing the policy declares",
        guard_content: "The weather over the weekend was pleasant.",
        query_content: None,
        result: Some("NO_TRANSLATION"),
        member: Some("noTranslations"),
    },
    Row {
        case: "a test no run of this build workflow covers",
        guard_content: "The room grade is suite and breakfast is included.",
        query_content: None,
        result: None,
        member: None,
    },
];

/// `CreateAutomatedReasoningPolicy`, with the definition its tests are checked against.
async fn create_policy(emu: &Emulator, name: &str) -> String {
    let created = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({ "name": name, "policyDefinition": policy_definition() })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// `CreateAutomatedReasoningPolicyTestCase` for one row, as its `testCaseId`.
async fn create_test_case(emu: &Emulator, policy_arn: &str, row: &Row) -> String {
    let mut body = json!({
        "guardContent": row.guard_content,
        // Every row stores the SAME expected result, so nothing a finding reports can follow
        // from what the test expects.
        "expectedAggregatedFindingsResult": "VALID",
    });
    if let Some(query_content) = row.query_content {
        body["queryContent"] = json!(query_content);
    }
    let created = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/test-cases",
                label(policy_arn)
            ),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the test create must answer 200, got {} {:?}",
        row.case, created.status, created.body
    );
    created.text("testCaseId")
}

/// A build workflow of `policy_arn` the clock has already completed — the one state a test
/// workflow may run against. Its instants are shifted rather than slept through.
async fn completed_build_workflow(emu: &Emulator, policy_arn: &str) -> String {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/INGEST_CONTENT/start",
                label(policy_arn)
            ),
            Some(json!({
                "workflowContent": {
                    "documents": [{
                        "document": DOCUMENT_BLOB,
                        "documentContentType": "txt",
                        "documentName": "stays.txt",
                    }],
                },
            })),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyBuildWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
    let id = started.text("buildWorkflowId");
    age_build_workflow(emu, policy_arn, &id, PAST_THE_BUILD);
    id
}

/// `ListAutomatedReasoningPolicyTestResults` over the whole policy in one page.
async fn list_test_results(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/\
             test-results?maxResults=100",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// `GetAutomatedReasoningPolicyTestResult` for one run.
async fn get_test_result(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    test_case_id: &str,
) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/test-cases/\
             {test_case_id}/test-results",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// The `testResults` of a successful listing, keyed by `testCase.testCaseId`.
fn listed(reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "the listing must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("testResults")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "testResults is modelled @required, got {:?}",
                reply.body
            )
        })
        .clone()
}

/// The listed result for `test_case_id`, once every run `ran` names has reached the terminal
/// status the clock owes it.
///
/// POLLED rather than slept for, so the walk is independent of how fast the host runs.
async fn settled_listing(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    ran: &[String],
) -> Vec<Value> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let results = listed(&list_test_results(emu, policy_arn, build_workflow_id).await);
        let settled = ran.iter().all(|id| {
            results.iter().any(|result| {
                result
                    .get("testCase")
                    .and_then(|test_case| test_case.get("testCaseId"))
                    .and_then(Value::as_str)
                    == Some(id.as_str())
                    && result.get("testRunStatus").and_then(Value::as_str) == Some(COMPLETED)
            })
        });
        if settled {
            return results;
        }
        assert!(
            Instant::now() < deadline,
            "every scheduled run must reach {COMPLETED}, last listing {results:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The findings list of `result`, which every projected result carries one of.
fn findings<'a>(case: &str, result: &'a Value) -> &'a Vec<Value> {
    result
        .get("testFindings")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: every projected result carries a findings list: {result:?}")
        })
}

#[tokio::test]
async fn a_listing_reports_an_empty_findings_list_and_the_read_serves_the_detail() {
    let emu = emulator();
    let policy_arn = create_policy(&emu, "stay policy").await;
    // Every row but the last is stored BEFORE the test workflow runs; the last is stored after
    // it, so the policy holds one test no run of this build workflow covers.
    let ran_rows = &ROWS[..ROWS.len() - 1];
    let mut ids = Vec::new();
    for row in ran_rows {
        ids.push(create_test_case(&emu, &policy_arn, row).await);
    }
    let build_workflow_id = completed_build_workflow(&emu, &policy_arn).await;

    // A test workflow that names no test runs every test the policy holds at that instant
    // (`StartAutomatedReasoningPolicyTestWorkflow$testCaseIds` is optional and admits at most
    // one id, so naming none is how a row covers them all).
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/\
                 test-workflows",
                label(&policy_arn)
            ),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyTestWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
    let selected: Vec<String> = ids.clone();
    for row in &ROWS[ROWS.len() - 1..] {
        ids.push(create_test_case(&emu, &policy_arn, row).await);
    }

    let results = settled_listing(&emu, &policy_arn, &build_workflow_id, &selected).await;
    assert_eq!(
        results.len(),
        ROWS.len(),
        "the listing reports one result per test the policy holds, got {results:?}"
    );

    for (row, test_case_id) in ROWS.iter().zip(&ids) {
        let case = row.case;
        let listed_result = results
            .iter()
            .find(|result| {
                result
                    .get("testCase")
                    .and_then(|test_case| test_case.get("testCaseId"))
                    .and_then(Value::as_str)
                    == Some(test_case_id.as_str())
            })
            .unwrap_or_else(|| panic!("case {case:?}: {test_case_id:?} must be listed"));

        // 1. The listing ALWAYS carries the findings list, and always carries it empty.
        assert!(
            findings(case, listed_result).is_empty(),
            "case {case:?}: a listing reports the findings list empty, got {listed_result:?}"
        );

        let Some(expected_result) = row.result else {
            // 2. The row no run covers: the status of a run that has not started, and neither
            //    of the members a run REACHES — its empty list means "nothing ran", not "the
            //    run found nothing".
            assert_eq!(
                listed_result.get("testRunStatus").and_then(Value::as_str),
                Some(NOT_STARTED),
                "case {case:?}: a test no run covers carries {NOT_STARTED}, got {listed_result:?}"
            );
            for member in ["aggregatedTestFindingsResult", "testRunResult"] {
                assert!(
                    listed_result.get(member).is_none(),
                    "case {case:?}: nothing ran, so the result reports no {member}, got \
                     {listed_result:?}"
                );
            }
            continue;
        };

        // 3. The VERDICT travels in the listing even though the detail does not, and it is the
        //    result the check reached rather than a constant.
        assert_eq!(
            listed_result
                .get("aggregatedTestFindingsResult")
                .and_then(Value::as_str),
            Some(expected_result),
            "case {case:?}: expected the listed aggregate {expected_result}, got \
             {listed_result:?}"
        );
        assert_eq!(
            listed_result.get("testRunResult").and_then(Value::as_str),
            // Every row stores VALID as its expected result, so the verdict is PASSED exactly
            // where the check reached VALID.
            Some(if expected_result == "VALID" {
                "PASSED"
            } else {
                "FAILED"
            }),
            "case {case:?}: the verdict is the comparison with what the test expects, got \
             {listed_result:?}"
        );

        // 4. The read of that ONE result serves the detail the listing withholds, and the
        //    member it populates is the one the aggregate names.
        let read = get_test_result(&emu, &policy_arn, &build_workflow_id, test_case_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read of a run that completed must answer 200, got {} {:?}",
            read.status, read.body
        );
        let read_result = read.get("testResult");
        let read_findings = findings(case, &read_result);
        assert_eq!(
            read_findings.len(),
            1,
            "case {case:?}: one checked content is one finding, got {read_findings:?}"
        );
        let finding = read_findings[0]
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: a finding is a union, got {read_findings:?}"));
        assert_eq!(
            finding.keys().map(String::as_str).collect::<Vec<&str>>(),
            vec![row.member.unwrap_or_default()],
            "case {case:?}: expected the union member the aggregate names, got {finding:?}"
        );

        // 5. Everything else the two surfaces report about the run agrees, so the listing is
        //    the same projection with the detail set aside.
        for member in [
            "policyArn",
            "testRunStatus",
            "aggregatedTestFindingsResult",
            "testRunResult",
            "updatedAt",
        ] {
            assert_eq!(
                listed_result.get(member),
                read_result.get(member),
                "case {case:?}: the listed and the read result must agree on {member}, got \
                 {listed_result:?} and {read_result:?}"
            );
        }
    }
}
