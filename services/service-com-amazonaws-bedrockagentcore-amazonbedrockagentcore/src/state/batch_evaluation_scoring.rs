// SPDX-License-Identifier: CC0-1.0

//! What a batch evaluation RATES one session as: the score an evaluator gave it, the label that
//! score falls under and the sentence saying what was measured.
//!
//! WHY A SCORE EXISTS AT ALL. A batch evaluation's product is a SCORE per session per evaluator:
//! the result record carries it, `evaluationResults` aggregates it per evaluator and the metrics
//! namespace the job publishes into carries one datapoint of it, so a job that rated nothing
//! leaves every one of those three surfaces empty. No judge model runs in this emulator, so a
//! score here is never a model's opinion: it is a MEASUREMENT over data this emulator really
//! holds — the session's own spans, read out of the log groups the job was pointed at, against
//! the ground truth the start supplied for that session. Nothing is invented and nothing is
//! derived from the request's shape: a session whose spans record no answer and whose ground
//! truth expects one scores what that comparison comes to, which is zero.
//!
//! WHAT IS MEASURED, in the order the ground truth states it (a start may state several, and the
//! score is then the mean of the measures that apply — each of them is a share in `0..=1`, so the
//! mean is one too):
//!
//! * the EXPECTED TRAJECTORY (`expectedTrajectory.toolNames`, "the expected tool call sequence for
//!   trajectory evaluation", source: smithy_query query="shape" shape="InlineGroundTruth"): the
//!   share of the expected tool calls the session really made AT THE SAME POSITION of its own
//!   sequence, so a session that called the right tools in the wrong order scores less than one
//!   and one that called them in the stated order scores one;
//! * the EXPECTED RESPONSE of each turn (`turns[].expectedResponse`): the share of that expected
//!   answer's distinct terms the session's recorded answer carries, averaged over the turns that
//!   state one;
//! * the ASSERTIONS (`assertions`): the share of them the session's recorded answer satisfies, an
//!   assertion being satisfied when the answer carries every term it names.
//!
//! A session the start supplied NO ground truth for is measured against the session's own span
//! data instead: the share of its spans that record what happened inside them — the input they
//! were given, the answer they produced or the tool they called — which is the same completeness
//! `Evaluate` decides a unit's span data by (`crate::ops::evaluate`). It is the one thing a
//! session can be measured by when nothing was stated to expect of it.
//!
//! WHO IS RATED HERE. A batch evaluation rates the sessions it read out of its log groups, and an
//! on-demand `Evaluate` rates the unit a request submitted the spans of: both are the same
//! measurement over the same reading of a span ([`rate_recorded`]), so one unit's score does not
//! depend on which surface asked for it.
//!
//! The terms of both sides are the ONE free-text tokeniser of this workspace
//! (`service_common::document_text_search::query_terms`), the same one this service's memory
//! search ranks records with, so a comparison here is case- and punctuation-insensitive exactly
//! as every other text comparison of this tree is.
//!
//! THE LABEL is the verdict the score falls under on the evaluator's rating scale
//! ([`SCORE_LABEL_PASS`] / [`SCORE_LABEL_FAIL`]): a session passes when everything measured of it
//! held, and fails when any of it did not. Both halves are reported — the label beside the value
//! — because a reader of a results group and a reader of the metrics namespace tell one session's
//! verdict from another's by the label, not by re-deriving it from the number.

use std::collections::HashSet;

use ::serde_json::Value;

use crate::ops::types::{EvaluationContent, EvaluationMetadata, GroundTruthSource};

use super::{recorded_span_content, RecordedSpanContent};

/// The label a session every measured expectation held for is rated under.
pub const SCORE_LABEL_PASS: &str = "pass";

/// The label a session some measured expectation did not hold for is rated under.
pub const SCORE_LABEL_FAIL: &str = "fail";

/// What one evaluator made of one session.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRating {
    /// The score, a share in `0..=1`.
    pub value: f64,
    /// The verdict that score falls under ([`SCORE_LABEL_PASS`] / [`SCORE_LABEL_FAIL`]).
    pub label: &'static str,
    /// What was measured, so a reader of a result is never left guessing where the score came
    /// from.
    pub explanation: String,
}

/// One score a run recorded: the session it rated, the evaluator that rated it and what the
/// rating came to.
///
/// Held on the job ([`super::BatchEvaluationRecord::scores`]) because three surfaces report the
/// same scores — the result record the run writes, the job's own per-evaluator summaries and the
/// datapoints published into its metrics namespace — and they must not be able to disagree.
#[derive(Debug, Clone)]
pub struct EvaluationScore {
    /// The session this score is of.
    pub session_id: String,
    /// The evaluator that rated it, or `None` for a job that names no evaluator at all.
    pub evaluator_id: Option<String>,
    /// The score itself, a share in `0..=1`.
    pub value: f64,
    /// The verdict it falls under.
    pub label: String,
}

/// The ground truth the start supplied for `session_id`, or `None` where it supplied none for
/// that session.
///
/// `EvaluationMetadata` is a union whose only member is `sessionMetadata`, "a list of session
/// metadata entries containing ground truth data […] for specific sessions" (source:
/// smithy_query query="shape" shape="EvaluationMetadata"), so the ground truth of a session is
/// the entry naming it.
#[must_use]
pub fn ground_truth_for<'a>(
    metadata: Option<&'a EvaluationMetadata>,
    session_id: &str,
) -> Option<&'a GroundTruthSource> {
    let EvaluationMetadata::sessionMetadata(entries) = metadata?;
    entries
        .iter()
        .find(|entry| entry.session_id == session_id)
        .and_then(|entry| entry.ground_truth.as_ref())
}

/// Rate one session: what its `spans` record, measured against the `ground_truth` the start
/// supplied for it; see this module's header for the measures.
///
/// A span is read for what it recorded by the one reading of this crate
/// ([`recorded_span_content`]), and the measurement itself is over THAT reading
/// ([`rate_recorded`]) — so a caller that has already read its spans rates them by the same
/// measures without reading them a second way.
#[must_use]
pub fn rate_session(spans: &[Value], ground_truth: Option<&GroundTruthSource>) -> SessionRating {
    let recorded: Vec<RecordedSpanContent> = spans.iter().map(recorded_span_content).collect();
    rate_recorded(&recorded, ground_truth)
}

/// Rate one unit of evaluation from what its spans RECORDED, measured against the `ground_truth`
/// stated for it; see this module's header for the measures.
///
/// This is the measurement itself, over the content a span records rather than over the record it
/// arrived as: a batch evaluation reads that content out of a log group and an on-demand
/// evaluation out of the request, and both are rated here, so one unit cannot be scored two ways
/// depending on which surface asked.
#[must_use]
pub fn rate_recorded(
    spans: &[RecordedSpanContent],
    ground_truth: Option<&GroundTruthSource>,
) -> SessionRating {
    let measures = match ground_truth {
        Some(GroundTruthSource::Inline(stated)) => {
            let mut measured: Vec<(f64, String)> = Vec::new();
            if let Some(expected) = stated
                .expected_trajectory
                .as_ref()
                .and_then(|trajectory| trajectory.tool_names.as_ref())
                .filter(|names| !names.is_empty())
            {
                measured.push(trajectory_measure(spans, expected));
            }
            if let Some(turns) = stated.turns.as_ref().filter(|turns| !turns.is_empty()) {
                let expected: Vec<&EvaluationContent> = turns
                    .iter()
                    .filter_map(|turn| turn.expected_response.as_ref())
                    .collect();
                if !expected.is_empty() {
                    measured.push(expected_response_measure(spans, &expected));
                }
            }
            if let Some(assertions) = stated
                .assertions
                .as_ref()
                .filter(|assertions| !assertions.is_empty())
            {
                measured.push(assertion_measure(spans, assertions));
            }
            measured
        }
        None => Vec::new(),
    };
    let measures = if measures.is_empty() {
        vec![span_data_measure(spans)]
    } else {
        measures
    };
    let total: f64 = measures.iter().map(|(value, _)| value).sum();
    // Every measure is a share in `0..=1` and there is at least one of them, so the mean is a
    // share too.
    let value = (total / measures.len() as f64).clamp(0.0, 1.0);
    let explanation = measures
        .into_iter()
        .map(|(_, stated)| stated)
        .collect::<Vec<String>>()
        .join(" ");
    SessionRating {
        label: label_for(value),
        value,
        explanation,
    }
}

/// The verdict a score falls under: everything measured held, or some of it did not.
#[must_use]
pub fn label_for(value: f64) -> &'static str {
    if value >= 1.0 {
        SCORE_LABEL_PASS
    } else {
        SCORE_LABEL_FAIL
    }
}

/// The tool calls a session's spans record, in the order the spans state them: the trajectory
/// the session really took.
#[must_use]
pub fn recorded_tool_calls(spans: &[RecordedSpanContent]) -> Vec<String> {
    spans
        .iter()
        .filter_map(|span| span.tool.clone())
        .collect()
}

/// The text a session's spans record it ANSWERING with, all of it, as one text to match terms
/// in.
#[must_use]
pub fn recorded_answer(spans: &[RecordedSpanContent]) -> String {
    spans
        .iter()
        .filter_map(|span| span.response.clone())
        .collect::<Vec<String>>()
        .join(" ")
}

/// The share of the expected tool calls the session made at the same position of its own
/// sequence, with the sentence saying so.
fn trajectory_measure(spans: &[RecordedSpanContent], expected: &[String]) -> (f64, String) {
    let took = recorded_tool_calls(spans);
    let in_order = expected
        .iter()
        .enumerate()
        .filter(|(at, wanted)| took.get(*at).is_some_and(|called| called == *wanted))
        .count();
    let value = in_order as f64 / expected.len() as f64;
    (
        value,
        format!(
            "The session called {in_order} of the {} expected tools in the expected order \
             (it called {}).",
            expected.len(),
            took.len()
        ),
    )
}

/// The share of each expected answer's terms the session's recorded answer carries, averaged
/// over the turns that state one.
fn expected_response_measure(
    spans: &[RecordedSpanContent],
    expected: &[&EvaluationContent],
) -> (f64, String) {
    let answered = answer_terms(spans);
    let shares: Vec<f64> = expected
        .iter()
        .map(|content| term_share(content, &answered))
        .collect();
    let value = shares.iter().sum::<f64>() / shares.len() as f64;
    (
        value,
        format!(
            "The session's recorded answer carries {:.0}% of what the {} expected response(s) \
             state.",
            value * 100.0,
            shares.len()
        ),
    )
}

/// The share of the assertions the session's recorded answer satisfies, an assertion being
/// satisfied when the answer carries every term it names.
fn assertion_measure(
    spans: &[RecordedSpanContent],
    assertions: &[EvaluationContent],
) -> (f64, String) {
    let answered = answer_terms(spans);
    let satisfied = assertions
        .iter()
        .filter(|assertion| term_share(assertion, &answered) >= 1.0)
        .count();
    let value = satisfied as f64 / assertions.len() as f64;
    (
        value,
        format!(
            "The session's recorded answer satisfies {satisfied} of the {} assertions stated \
             for it.",
            assertions.len()
        ),
    )
}

/// The share of a session's spans that record what happened inside them — an input, an answer or
/// a tool call — which is what a session with no ground truth stated for it is measured by.
fn span_data_measure(spans: &[RecordedSpanContent]) -> (f64, String) {
    if spans.is_empty() {
        return (
            0.0,
            "The session's spans record nothing that could be measured.".to_string(),
        );
    }
    let recording = spans
        .iter()
        .filter(|span| span.records_anything())
        .count();
    let value = recording as f64 / spans.len() as f64;
    (
        value,
        format!(
            "No ground truth was stated for the session, so it was measured by its own span \
             data: {recording} of its {} spans record what happened inside them.",
            spans.len()
        ),
    )
}

/// The distinct terms a session's recorded answer carries.
fn answer_terms(spans: &[RecordedSpanContent]) -> HashSet<String> {
    ::service_common::document_text_search::query_terms(&recorded_answer(spans))
        .into_iter()
        .collect()
}

/// The share of one piece of expected content's distinct terms that `answered` carries.
///
/// `EvaluationContent` is a union whose only member is `text` (source: smithy_query
/// query="shape" shape="EvaluationContent"), so the expectation is always a text to match terms
/// of. Content naming no term at all — empty, or punctuation alone — expects nothing, and
/// nothing is what satisfies it.
fn term_share(content: &EvaluationContent, answered: &HashSet<String>) -> f64 {
    let EvaluationContent::Text(text) = content;
    let wanted = ::service_common::document_text_search::query_terms(text);
    if wanted.is_empty() {
        return 1.0;
    }
    let carried = wanted.iter().filter(|term| answered.contains(*term)).count();
    carried as f64 / wanted.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        EvaluationExpectedTrajectory, GroundTruthTurn, InlineGroundTruth, SessionMetadataShape,
    };

    /// One span as a source log group holds it, with the attributes stated on it.
    fn span(attributes: Value) -> Value {
        ::serde_json::json!({"name": "invoke_agent", "attributes": attributes})
    }

    /// The ground truth a start states inline.
    fn inline(stated: InlineGroundTruth) -> GroundTruthSource {
        GroundTruthSource::Inline(stated)
    }

    /// One row of the table below: the case, the session's spans, the ground truth stated for
    /// it, the score it must come to and the label that score falls under.
    type Row = (&'static str, Vec<Value>, Option<GroundTruthSource>, f64, &'static str);

    /// RULE: a session is scored by what its spans record measured against the ground truth
    /// stated for it, every measure being a share in `0..=1`, and the label is `pass` only when
    /// everything measured held.
    #[test]
    fn a_session_is_scored_by_what_it_recorded_against_what_was_expected() {
        let answered = |text: &str| span(::serde_json::json!({"gen_ai.completion": text}));
        let called = |tool: &str| span(::serde_json::json!({"gen_ai.tool.name": tool}));
        let rows: Vec<Row> = vec![
            (
                "the expected trajectory, called in the expected order",
                vec![called("search"), called("checkout")],
                Some(inline(InlineGroundTruth {
                    expected_trajectory: Some(EvaluationExpectedTrajectory {
                        tool_names: Some(vec!["search".to_string(), "checkout".to_string()]),
                    }),
                    ..InlineGroundTruth::default()
                })),
                1.0,
                SCORE_LABEL_PASS,
            ),
            (
                "the expected tools in the wrong order",
                vec![called("checkout"), called("search")],
                Some(inline(InlineGroundTruth {
                    expected_trajectory: Some(EvaluationExpectedTrajectory {
                        tool_names: Some(vec!["search".to_string(), "checkout".to_string()]),
                    }),
                    ..InlineGroundTruth::default()
                })),
                0.0,
                SCORE_LABEL_FAIL,
            ),
            (
                "one of two expected tools called",
                vec![called("search")],
                Some(inline(InlineGroundTruth {
                    expected_trajectory: Some(EvaluationExpectedTrajectory {
                        tool_names: Some(vec!["search".to_string(), "checkout".to_string()]),
                    }),
                    ..InlineGroundTruth::default()
                })),
                0.5,
                SCORE_LABEL_FAIL,
            ),
            (
                "the expected answer, carried in full",
                vec![answered("Your refund of 40 dollars is on its way.")],
                Some(inline(InlineGroundTruth {
                    turns: Some(vec![GroundTruthTurn {
                        input: None,
                        expected_response: Some(EvaluationContent::Text(
                            "refund 40 dollars".to_string(),
                        )),
                    }]),
                    ..InlineGroundTruth::default()
                })),
                1.0,
                SCORE_LABEL_PASS,
            ),
            (
                "an answer carrying none of what was expected",
                vec![answered("I cannot help with that.")],
                Some(inline(InlineGroundTruth {
                    turns: Some(vec![GroundTruthTurn {
                        input: None,
                        expected_response: Some(EvaluationContent::Text(
                            "refund 40 dollars".to_string(),
                        )),
                    }]),
                    ..InlineGroundTruth::default()
                })),
                0.0,
                SCORE_LABEL_FAIL,
            ),
            (
                "one assertion of two satisfied",
                vec![answered("The order shipped on Tuesday.")],
                Some(inline(InlineGroundTruth {
                    assertions: Some(vec![
                        EvaluationContent::Text("shipped".to_string()),
                        EvaluationContent::Text("refunded".to_string()),
                    ]),
                    ..InlineGroundTruth::default()
                })),
                0.5,
                SCORE_LABEL_FAIL,
            ),
            (
                "no ground truth at all, so the session's own span data is measured",
                vec![answered("done"), span(::serde_json::json!({}))],
                None,
                0.5,
                SCORE_LABEL_FAIL,
            ),
            (
                "no ground truth and every span records its own content",
                vec![answered("done"), called("search")],
                None,
                1.0,
                SCORE_LABEL_PASS,
            ),
            (
                "a session with no spans at all",
                Vec::new(),
                None,
                0.0,
                SCORE_LABEL_FAIL,
            ),
        ];
        for (case, spans, ground_truth, expected, label) in rows {
            let rated = rate_session(&spans, ground_truth.as_ref());
            assert!(
                (rated.value - expected).abs() < 1e-9,
                "case {case:?}: expected the score {expected}, got {rated:?}"
            );
            assert_eq!(
                rated.label, label,
                "case {case:?}: expected the label {label:?}, got {rated:?}"
            );
            assert!(
                !rated.explanation.is_empty(),
                "case {case:?}: expected the rating to say what it measured, got {rated:?}"
            );
            assert!(
                (0.0..=1.0).contains(&rated.value),
                "case {case:?}: expected a score inside 0..=1, got {rated:?}"
            );
        }
    }

    /// RULE: the ground truth of a session is the `sessionMetadata` entry naming it, and a
    /// session no entry names has none.
    #[test]
    fn the_ground_truth_of_a_session_is_the_entry_naming_it() {
        let metadata = EvaluationMetadata::sessionMetadata(vec![SessionMetadataShape {
            session_id: "sess-1".to_string(),
            test_scenario_id: None,
            ground_truth: Some(inline(InlineGroundTruth {
                assertions: Some(vec![EvaluationContent::Text("shipped".to_string())]),
                ..InlineGroundTruth::default()
            })),
            metadata: None,
        }]);
        for (case, session_id, expected) in [
            ("the session the entry names", "sess-1", true),
            ("a session no entry names", "sess-2", false),
        ] {
            let found = ground_truth_for(Some(&metadata), session_id).is_some();
            assert_eq!(
                found, expected,
                "case {case:?}: expected ground truth to be found: {expected}"
            );
        }
        assert!(
            ground_truth_for(None, "sess-1").is_none(),
            "case \"a start that stated no metadata at all\": expected no ground truth"
        );
    }
}
