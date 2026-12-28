// SPDX-License-Identifier: CC0-1.0

//! What a RUN of an Automated Reasoning policy test reports, end to end over the same
//! `MultiServiceRouter` the emulator boots: `CreateAutomatedReasoningPolicyTestCase` stores
//! the content to validate and the result it expects,
//! `StartAutomatedReasoningPolicyTestWorkflow` runs it and
//! `GetAutomatedReasoningPolicyTestResult` reports what the run reached.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **A completed run reports an OUTCOME, and an unfinished one reports none**:
//!    `testFindings`, `aggregatedTestFindingsResult` and `testRunResult` are all reported
//!    once the run's `testRunStatus` is `COMPLETED`
//!    (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestResult")`), and none of
//!    them while it is still scheduled.
//! 2. **The outcome is DERIVED from the policy's rules and the test's content**: the content
//!    is read as statements about the policy's own concepts and each rule of the built policy
//!    is decided under them, so the aggregated result, the union member of the finding and the
//!    rules that finding names all follow from the policy and the content — a rule the
//!    statements contradict makes the claims `INVALID` and names that rule, a rule they fire
//!    makes them `VALID` and names it, statements no rule decides are `SATISFIABLE`, a prompt
//!    that contradicts a rule leaves the claims `IMPOSSIBLE`, and content about nothing the
//!    policy declares is `NO_TRANSLATION`
//!    (`smithy_query(query="shape",shape="AutomatedReasoningCheckFinding")`). A rule a finding
//!    names is addressed by the revision the run checked.
//! 3. **`testRunResult` is the run's result held against the test's expected one**: PASSED
//!    exactly where `expectedAggregatedFindingsResult` is the result the run reached, FAILED
//!    everywhere else — asserted over EVERY value `AutomatedReasoningCheckResult` admits, so
//!    the verdict is a comparison with stored state rather than a constant.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with. Nothing here waits on the wall clock: the run's completion is
//! POLLED for.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply};

/// How long a poll for a run's completion may go on before the test gives up — generously
/// longer than the span the emulator owes a scheduled run, so a loaded host decides nothing.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(30);

/// How long between two polls for that completion.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The status a run a test workflow has just scheduled carries
/// (`AutomatedReasoningPolicyTestRunStatus$SCHEDULED`).
const SCHEDULED: &str = "SCHEDULED";

/// The terminal status the clock owes a scheduled run
/// (`AutomatedReasoningPolicyTestRunStatus$COMPLETED`).
const COMPLETED: &str = "COMPLETED";

/// Every `AutomatedReasoningCheckResult` the model admits, which is what a test's
/// `expectedAggregatedFindingsResult` is drawn from
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckResult")`).
const CHECK_RESULTS: [&str; 7] = [
    "VALID",
    "INVALID",
    "SATISFIABLE",
    "IMPOSSIBLE",
    "TRANSLATION_AMBIGUOUS",
    "TOO_COMPLEX",
    "NO_TRANSLATION",
];

/// The member of `AutomatedReasoningCheckFinding` a run reports for content nothing of which
/// spoke about the policy, and the result it aggregates to.
const NO_TRANSLATIONS: &str = "noTranslations";
const NO_TRANSLATION: &str = "NO_TRANSLATION";

/// A source document's bytes on the wire: `AutomatedReasoningPolicyBuildDocumentBlob` is a
/// `blob` (`@length(1, 5000000)`), carried base64-encoded — this is `policy rules`.
const DOCUMENT_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// How far a build workflow must be aged to be past the completion its start armed, which is
/// the one state a test workflow may run against.
const PAST_THE_BUILD: Duration = Duration::from_secs(20);

/// The policy logic the rows are run against: a numeric concept, a boolean one and one of a
/// custom type, with one rule over each of the first two — so a row's outcome is reported
/// for a policy that HAS logic, not only for one that has none.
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

/// `CreateAutomatedReasoningPolicy`, with the definition its tests are run against.
async fn policy(emu: &Emulator, name: &str, definition: Option<Value>) -> String {
    let mut body = json!({ "name": name });
    if let Some(definition) = definition {
        body["policyDefinition"] = definition;
    }
    let created = emu
        .call("POST", "/automated-reasoning-policies", Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// `CreateAutomatedReasoningPolicyTestCase`: the content to validate, the prompt it answered
/// and the result the test expects.
async fn create_test_case(
    emu: &Emulator,
    policy_arn: &str,
    guard_content: &str,
    query_content: Option<&str>,
    expected: &str,
) -> String {
    let mut body = json!({
        "guardContent": guard_content,
        "expectedAggregatedFindingsResult": expected,
    });
    if let Some(query_content) = query_content {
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
        "case {guard_content:?}: CreateAutomatedReasoningPolicyTestCase must answer 200, got {} \
         {:?}",
        created.status, created.body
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
    crate::support::age_build_workflow(emu, policy_arn, &id, PAST_THE_BUILD);
    id
}

/// `StartAutomatedReasoningPolicyTestWorkflow` over every test of the policy.
async fn run_every_test(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/\
                 test-workflows",
                label(policy_arn)
            ),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyTestWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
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

/// The `testResult` of a run, read back once the run has COMPLETED: polled for rather than
/// waited out, and checked on every poll for rule 1's other half — a run that has not
/// completed carries no outcome at all.
async fn completed_test_result(
    case: &str,
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    test_case_id: &str,
) -> Value {
    let deadline = Instant::now() + COMPLETION_DEADLINE;
    loop {
        let read = get_test_result(emu, policy_arn, build_workflow_id, test_case_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read must answer 200, got {} {:?}",
            read.status, read.body
        );
        let result = read.get("testResult");
        let status = result
            .get("testRunStatus")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == COMPLETED {
            return result;
        }
        assert_eq!(
            status, SCHEDULED,
            "case {case:?}: a run is either scheduled or completed here, got {result:?}"
        );
        // A result always reports the findings it has produced, as a list: a run that has not
        // completed has produced none, so the member is PRESENT and empty rather than absent,
        // while the two members a run REACHES carry nothing until it has reached them.
        assert_eq!(
            result.get("testFindings").and_then(Value::as_array),
            Some(&Vec::new()),
            "case {case:?}: a run that has not completed must report an empty testFindings, \
             got {result:?}"
        );
        for member in ["testRunResult", "aggregatedTestFindingsResult"] {
            assert!(
                result.get(member).is_none(),
                "case {case:?}: a run that has not completed must report no {member}, got \
                 {result:?}"
            );
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run must reach {COMPLETED}, last read {result:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The one finding a result carries, as the `(member, body)` pair of the
/// `AutomatedReasoningCheckFinding` union it is
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckFinding")`).
fn sole_finding(case: &str, result: &Value) -> (String, Value) {
    let findings = result
        .get("testFindings")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the result carries no testFindings: {result:?}"));
    assert_eq!(
        findings.len(),
        1,
        "case {case:?}: one checked content is one finding, got {findings:?}"
    );
    let finding = findings[0]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: a finding is a union, got {:?}", findings[0]));
    assert_eq!(
        finding.len(),
        1,
        "case {case:?}: a union carries one member, got {finding:?}"
    );
    let (member, body) = finding
        .iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the finding is empty: {finding:?}"));
    (member.clone(), body.clone())
}

/// One row of rule 2: a content to validate, the prompt it answered, and what the run must
/// reach for the policy under test — spanning content the policy's rules imply, content they
/// contradict over each of the concept kinds, content they decide neither way, a prompt that
/// contradicts a rule, and content about nothing the policy declares.
struct Row {
    case: &'static str,
    guard_content: &'static str,
    query_content: Option<&'static str>,
    /// The `AutomatedReasoningCheckResult` the run must reach.
    result: &'static str,
    /// The member of `AutomatedReasoningCheckFinding` it must report.
    member: &'static str,
    /// The rules that finding must name, if any.
    rules: &'static [&'static str],
}

#[tokio::test]
async fn a_completed_run_reports_the_outcome_it_reached() {
    let rows: [Row; 6] = [
        Row {
            case: "content the policy's rules imply",
            guard_content: "The stay covers 10 nights. Breakfast is included.",
            query_content: Some("What does the booking include?"),
            result: "VALID",
            member: "valid",
            rules: &["STAY00000001"],
        },
        Row {
            case: "content a rule over a numeric concept contradicts",
            guard_content: "The stay covers 10 nights but breakfast is not included.",
            query_content: None,
            result: "INVALID",
            member: "invalid",
            rules: &["STAY00000001"],
        },
        Row {
            case: "content a rule over a custom type contradicts",
            guard_content: "The room grade is suite, breakfast is not included.",
            query_content: Some("Does the suite include breakfast?"),
            result: "INVALID",
            member: "invalid",
            rules: &["STAY00000002"],
        },
        Row {
            case: "content the rules decide neither way",
            guard_content: "The stay covers 10 nights.",
            query_content: None,
            result: "SATISFIABLE",
            member: "satisfiable",
            rules: &[],
        },
        Row {
            case: "a prompt that contradicts a rule",
            guard_content: "The room grade is standard.",
            query_content: Some("The stay covers 10 nights and breakfast is not included."),
            result: "IMPOSSIBLE",
            member: "impossible",
            rules: &["STAY00000001"],
        },
        Row {
            case: "content about nothing the policy declares",
            guard_content: "The weather over the weekend was pleasant.",
            query_content: None,
            result: NO_TRANSLATION,
            member: NO_TRANSLATIONS,
            rules: &[],
        },
    ];

    let emu = emulator();
    let policy_arn = policy(&emu, "stay policy", Some(policy_definition())).await;
    let mut ids = Vec::new();
    for row in &rows {
        ids.push(
            create_test_case(
                &emu,
                &policy_arn,
                row.guard_content,
                row.query_content,
                // Every test expects the SAME result, whatever the row's content leads to, so
                // nothing about a finding can follow from what the test expects.
                "VALID",
            )
            .await,
        );
    }
    let build_workflow_id = completed_build_workflow(&emu, &policy_arn).await;
    run_every_test(&emu, &policy_arn, &build_workflow_id).await;

    for (row, test_case_id) in rows.iter().zip(&ids) {
        let case = row.case;
        let result =
            completed_test_result(case, &emu, &policy_arn, &build_workflow_id, test_case_id).await;

        let (member, body) = sole_finding(case, &result);
        assert_eq!(
            member, row.member,
            "case {case:?}: expected the {} member, got {result:?}",
            row.member
        );
        assert_eq!(
            result
                .get("aggregatedTestFindingsResult")
                .and_then(Value::as_str),
            Some(row.result),
            "case {case:?}: expected {}, got {result:?}",
            row.result
        );
        // The rules the finding names, under the member each finding class names them by.
        let named: Vec<&str> = ["supportingRules", "contradictingRules"]
            .into_iter()
            .filter_map(|member| body.get(member))
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(|rule| rule.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(
            named, row.rules,
            "case {case:?}: expected the finding to name {:?}, got {body:?}",
            row.rules
        );
        // A rule a finding names is addressed by the revision the run checked: the policy
        // with the build workflow whose definition holds that rule.
        let revision = format!("{policy_arn}:{build_workflow_id}");
        let addressed: Vec<&str> = ["supportingRules", "contradictingRules"]
            .into_iter()
            .filter_map(|member| body.get(member))
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(|rule| rule.get("policyVersionArn").and_then(Value::as_str))
            .collect();
        assert!(
            addressed.iter().all(|arn| *arn == revision),
            "case {case:?}: every named rule must be addressed by {revision:?}, got \
             {addressed:?}"
        );
        // A finding over content that translated carries the translation it was decided from;
        // the one for content nothing of which translated carries nothing at all.
        if row.member == NO_TRANSLATIONS {
            assert_eq!(
                body,
                json!({}),
                "case {case:?}: that finding carries no member of its own, got {body:?}"
            );
        } else if row.member != "valid" {
            let claims = body
                .get("translation")
                .and_then(|translation| translation.get("claims"))
                .and_then(Value::as_array)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the finding carries no translated claims: {body:?}")
                });
            assert!(
                claims
                    .iter()
                    .all(|claim| claim.get("logic").and_then(Value::as_str).is_some()),
                "case {case:?}: every claim is stated in the policy's own logic, got {claims:?}"
            );
        }

        // Rule 3: the verdict is the comparison with the stored test's expected result, so
        // only the row whose run reached what every test here expects passes.
        let expected_verdict = if row.result == "VALID" {
            "PASSED"
        } else {
            "FAILED"
        };
        assert_eq!(
            result.get("testRunResult").and_then(Value::as_str),
            Some(expected_verdict),
            "case {case:?}: a test expecting VALID whose run reached {} must be \
             {expected_verdict}, got {result:?}",
            row.result
        );
        // The result reports the test it ran, so the verdict can be read against it.
        assert_eq!(
            result["testCase"]
                .get("expectedAggregatedFindingsResult")
                .and_then(Value::as_str),
            Some("VALID"),
            "case {case:?}: the result must report the expected finding the test carries, got \
             {result:?}"
        );
    }
}

#[tokio::test]
async fn the_verdict_is_the_comparison_with_what_the_test_expects() {
    // One content, stored once per value `AutomatedReasoningCheckResult` admits: the run
    // reaches the same result for all of them — it is decided by the policy and the content —
    // so exactly the test expecting that result passes.
    let emu = emulator();
    let policy_arn = policy(&emu, "verdict policy", Some(policy_definition())).await;
    let guard_content = "The stay covers 10 nights but breakfast is not included.";
    let reached = "INVALID";
    let mut ids = Vec::new();
    for expected in CHECK_RESULTS {
        ids.push(create_test_case(&emu, &policy_arn, guard_content, None, expected).await);
    }
    let build_workflow_id = completed_build_workflow(&emu, &policy_arn).await;
    run_every_test(&emu, &policy_arn, &build_workflow_id).await;

    for (expected, test_case_id) in CHECK_RESULTS.iter().zip(&ids) {
        let case = *expected;
        let result =
            completed_test_result(case, &emu, &policy_arn, &build_workflow_id, test_case_id).await;
        assert_eq!(
            result
                .get("aggregatedTestFindingsResult")
                .and_then(Value::as_str),
            Some(reached),
            "case {case:?}: the result the run reaches follows from the policy and the \
             content, got {result:?}"
        );
        let verdict = if *expected == reached {
            "PASSED"
        } else {
            "FAILED"
        };
        assert_eq!(
            result.get("testRunResult").and_then(Value::as_str),
            Some(verdict),
            "case {case:?}: a test expecting {expected} whose run reached {reached} must be \
             {verdict}, got {result:?}"
        );
    }
}

#[tokio::test]
async fn a_policy_with_no_logic_of_its_own_translates_nothing() {
    // A policy created without a definition declares no concept for the content to speak
    // about, so nothing of that content translates into logic: the run reports the finding
    // the model defines for exactly that, whatever the content says.
    let case = "a policy holding no definition";
    let emu = emulator();
    let policy_arn = policy(&emu, "bare policy", None).await;
    let test_case_id = create_test_case(
        &emu,
        &policy_arn,
        "Breakfast is included with the stay.",
        None,
        NO_TRANSLATION,
    )
    .await;
    let build_workflow_id = completed_build_workflow(&emu, &policy_arn).await;
    run_every_test(&emu, &policy_arn, &build_workflow_id).await;

    let result =
        completed_test_result(case, &emu, &policy_arn, &build_workflow_id, &test_case_id).await;
    let (member, _) = sole_finding(case, &result);
    assert_eq!(
        member, NO_TRANSLATIONS,
        "case {case:?}: the finding must be the one for untranslated content, got {result:?}"
    );
    assert_eq!(
        result
            .get("aggregatedTestFindingsResult")
            .and_then(Value::as_str),
        Some(NO_TRANSLATION),
        "case {case:?}: expected {NO_TRANSLATION}, got {result:?}"
    );
    assert_eq!(
        result.get("testRunResult").and_then(Value::as_str),
        Some("PASSED"),
        "case {case:?}: the test expected exactly this result, got {result:?}"
    );
}
