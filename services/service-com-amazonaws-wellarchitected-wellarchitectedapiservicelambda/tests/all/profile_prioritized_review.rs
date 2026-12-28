// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH questions of a lens review the associated profile
//! prioritizes.
//!
//! The rule these pin, over a TABLE of profile selections rather than one recorded call: a
//! profile records business priorities and the review is weighed against them, so the
//! questions it prioritizes are the questions of the PILLARS its own selected choices name —
//! a part of the review's question set, never all of it. `ListAnswers` reports those
//! questions' `QuestionType` as `PRIORITIZED` and the rest as `NON_PRIORITIZED`, its
//! `QuestionPriority=PRIORITIZED` filter selects exactly them, and `PrioritizedRiskCounts`
//! totals exactly that many questions.
//!
//! The rows differ along the SELECTION the profile records: each kind of business value the
//! published template offers on its own, and one crossed with a selection of a question that
//! prioritizes nothing of its own — so a mapping keyed to one recorded profile's answers, or
//! one that prioritizes everything, cannot pass. The pillar each selection is expected to
//! prioritize is stated in the row; the lens's questions per pillar are read off
//! `state::FRAMEWORK_LENS_QUESTIONS`, the content that lens IS.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production.

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{
    completed_answers, created_id, member, minimal_create, minimal_profile, Client,
};

/// The lens every row reviews: the AWS Well-Architected Framework lens, whose questions span
/// every pillar of the framework.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// One row: the profile-question selections the created profile records, and the pillars of
/// the reviewed lens those selections are expected to prioritize.
struct PriorityCase {
    case: &'static str,
    /// `(QuestionId, SelectedChoiceIds)` the create sends beyond what every create has to
    /// answer ([`completed_answers`] fills the rest).
    selections: &'static [(&'static str, &'static [&'static str])],
    /// The `PillarId`s the review is expected to be prioritized to.
    pillars: &'static [&'static str],
}

/// The questions the framework lens asks in `pillars`, in the lens's own order — what a
/// prioritized read of the review must report.
fn questions_of(pillars: &[&str]) -> Vec<String> {
    state::FRAMEWORK_LENS_QUESTIONS
        .iter()
        .filter(|question| pillars.contains(&question.pillar_id))
        .map(|question| question.question_id.to_string())
        .collect()
}

/// The `QuestionId`s of an `AnswerSummaries` page, in the order it reported them.
fn question_ids(summaries: &[Value]) -> Vec<String> {
    summaries
        .iter()
        .filter_map(|summary| {
            summary
                .get("QuestionId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

/// The `AnswerSummaries` of one `ListAnswers` page, with `query` sent as given.
async fn listed_answers(client: &Client, workload_id: &str, query: &str, case: &str) -> Vec<Value> {
    let answer = client
        .send(
            "GET",
            &format!(
                "/workloads/{workload_id}/lensReviews/{FRAMEWORK_LENS}/answers?MaxResults=50&{query}"
            ),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListAnswers 200, got {answer:?}"
    );
    answer
        .body
        .get("AnswerSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `PrioritizedRiskCounts` a `GetWorkload` reports, as a total over its buckets.
async fn prioritized_total(client: &Client, workload_id: &str, case: &str) -> i64 {
    let answer = client.get(workload_id).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetWorkload 200, got {answer:?}"
    );
    answer
        .body
        .get("Workload")
        .and_then(|workload| workload.get("PrioritizedRiskCounts"))
        .and_then(Value::as_object)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a profiled workload reports a prioritized roll-up, got {answer:?}")
        })
        .values()
        .filter_map(Value::as_i64)
        .sum()
}

/// Every row: the profile's selections decide which questions of the review are prioritized.
#[tokio::test]
async fn a_profiles_selections_decide_which_questions_the_review_prioritizes() {
    // The pillar each selection names is stated per row rather than derived, so the rows are
    // an independent statement of the mapping. The choice ids are the published profile
    // template's (`state::PROFILE_TEMPLATE_QUESTIONS`, served by `GetProfileTemplate`).
    const ROWS: &[PriorityCase] = &[
        PriorityCase {
            case: "business-critical",
            selections: &[("profile-business-priorities", &["value-business-critical"])],
            pillars: &["reliability", "security"],
        },
        PriorityCase {
            case: "strategic-external-facing",
            selections: &[("profile-business-priorities", &["value-external-strategic"])],
            pillars: &["performance", "security"],
        },
        PriorityCase {
            case: "strategic-internal-facing",
            selections: &[("profile-business-priorities", &["value-internal-strategic"])],
            pillars: &["operationalExcellence"],
        },
        PriorityCase {
            case: "internal-business",
            selections: &[("profile-business-priorities", &["value-internal-business"])],
            pillars: &["operationalExcellence", "costOptimization"],
        },
        PriorityCase {
            case: "general-use",
            selections: &[("profile-business-priorities", &["value-general-use"])],
            pillars: &["costOptimization"],
        },
        PriorityCase {
            case: "experiment-and-test",
            selections: &[("profile-business-priorities", &["value-experiment-test"])],
            pillars: &["costOptimization", "sustainability"],
        },
        // A selection of a question that states an intention or describes the organization,
        // rather than what the review has to protect, prioritizes nothing of its own, so the
        // pillars stay the ones the business value names.
        PriorityCase {
            case: "improvement-priorities-prioritize-nothing-of-their-own",
            selections: &[
                ("profile-business-priorities", &["value-general-use"]),
                (
                    "profile-industry",
                    &["priority-cloud-strategy", "priority-ops-readiness"],
                ),
            ],
            pillars: &["costOptimization"],
        },
    ];

    for row in ROWS {
        let client = Client::new();
        let workload_id = created_id(
            &client
                .create(minimal_create(row.case, &format!("tok-{}", row.case)))
                .await,
            row.case,
        );
        let mut request = minimal_profile(&format!("priority-{}", row.case));
        request["ProfileQuestions"] = completed_answers(&Value::Array(
            row.selections
                .iter()
                .map(|(question_id, selected)| {
                    json!({ "QuestionId": question_id, "SelectedChoiceIds": selected })
                })
                .collect(),
        ));
        let created = client.create_profile(request).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected CreateProfile 200, got {created:?}",
            row.case
        );
        let arn = member(&created, "ProfileArn").to_string();
        let associated = client
            .send(
                "PATCH",
                &format!("/workloads/{workload_id}/associateProfiles"),
                Some(json!({ "ProfileArns": [arn] })),
            )
            .await;
        assert_eq!(
            associated.status, 200,
            "case {:?}: expected AssociateProfiles 200, got {associated:?}",
            row.case
        );

        let expected = questions_of(row.pillars);
        assert!(
            !expected.is_empty() && expected.len() < state::FRAMEWORK_LENS_QUESTIONS.len(),
            "case {:?}: the expected set is a non-empty part of the review, got {} of {}",
            row.case,
            expected.len(),
            state::FRAMEWORK_LENS_QUESTIONS.len()
        );

        // The filter selects exactly the questions of those pillars…
        let prioritized = listed_answers(
            &client,
            &workload_id,
            "QuestionPriority=PRIORITIZED",
            row.case,
        )
        .await;
        assert_eq!(
            question_ids(&prioritized),
            expected,
            "case {:?}: the prioritized review must be the questions of {:?}, got {:?}",
            row.case,
            row.pillars,
            question_ids(&prioritized)
        );

        // …each question reports the priority its pillar gives it…
        for summary in listed_answers(&client, &workload_id, "", row.case).await {
            let question_id = summary
                .get("QuestionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let expected_type = if expected.contains(&question_id) {
                "PRIORITIZED"
            } else {
                "NON_PRIORITIZED"
            };
            assert_eq!(
                summary.get("QuestionType").and_then(Value::as_str),
                Some(expected_type),
                "case {:?}: question {question_id} must be {expected_type}, got {summary:?}",
                row.case
            );
        }

        // …and the prioritized roll-up counts exactly them.
        assert_eq!(
            prioritized_total(&client, &workload_id, row.case).await,
            i64::try_from(expected.len()).unwrap_or(0),
            "case {:?}: the prioritized roll-up counts the prioritized questions",
            row.case
        );
    }
}
