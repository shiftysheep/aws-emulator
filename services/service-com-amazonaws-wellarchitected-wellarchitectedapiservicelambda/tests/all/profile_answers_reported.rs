// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH questions a profile reports as its answers.
//!
//! The rule, pinned over a TABLE of profiles rather than over one recorded request:
//! `Profile$ProfileQuestions` carries the questions the profile HOLDS AN ANSWER TO — one row
//! per answered question, in the published template's own order — and nothing for a question
//! it has not answered. Two consequences a client depends on and this suite asserts:
//!
//! 1. a question answered by selecting NONE of the choices it offers is a row of the profile,
//!    carrying an empty selection, while a question nothing has answered is not a row at all,
//!    whatever the published template asks;
//! 2. the row appears exactly when a revision answers that question, and carries the
//!    published text of the question it answers from that point on.
//!
//! A client discovers the questions a profile has left unanswered, and the catalog it answers
//! them from, by reading `GetProfileTemplate` — the one place either is published.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{member, minimal_profile, Client};

/// One member of a JSON object as a string, empty when the object carries none.
fn text(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `ProfileQuestions` a read reports, in the order it reported them.
fn reported_questions(body: &Value) -> Vec<Value> {
    body.get("Profile")
        .and_then(|profile| profile.get("ProfileQuestions"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `QuestionId`s of `questions`, in the order they are carried.
fn question_ids(questions: &[Value]) -> Vec<String> {
    questions
        .iter()
        .map(|question| text(question, "QuestionId"))
        .collect()
}

/// The choices a question row reports as selected, as a set.
fn selected_of(row: &Value) -> BTreeSet<String> {
    row.get("SelectedChoiceIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// An answer to the published question at `index` selecting its first `count` choices — `0`
/// for an answer that selects none of them at all.
///
/// Read off `state::PROFILE_TEMPLATE_QUESTIONS`, the table `GetProfileTemplate` serves, so a
/// row follows a revision of the published questionnaire instead of restating one.
fn answer_to(index: usize, count: usize) -> Value {
    let question = &state::PROFILE_TEMPLATE_QUESTIONS[index];
    let selected: Vec<&str> = question
        .choices
        .iter()
        .take(count)
        .map(|choice| choice.choice_id)
        .collect();
    json!({ "QuestionId": question.question_id, "SelectedChoiceIds": selected })
}

/// The indices, in the published table, of the questions a create has to answer, and of the
/// questions it does not.
fn required_and_optional() -> (Vec<usize>, Vec<usize>) {
    let required: Vec<usize> = state::PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .enumerate()
        .filter(|(_, question)| question.answer_required)
        .map(|(index, _)| index)
        .collect();
    let optional: Vec<usize> = state::PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .enumerate()
        .filter(|(_, question)| !question.answer_required)
        .map(|(index, _)| index)
        .collect();
    (required, optional)
}

/// Rule 1, over a table of profiles that differ along WHICH questions they answer and along
/// how many choices each answer selects — including an answer that selects none.
#[tokio::test]
async fn a_profile_reports_the_questions_it_answers_and_no_others() {
    let (required, optional) = required_and_optional();
    assert!(
        !required.is_empty() && !optional.is_empty(),
        "case \"published-questionnaire\": the rule is only observable when the template asks \
         both a question a create must answer and one it may leave out, got {required:?} and \
         {optional:?}"
    );

    // (case, (question index, how many of its choices the answer selects))
    let mut rows: Vec<(String, Vec<(usize, usize)>)> = vec![(
        "only-the-questions-a-create-must-answer".to_string(),
        required.iter().map(|index| (*index, 1)).collect(),
    )];
    for index in &optional {
        let mut answered: Vec<(usize, usize)> = required.iter().map(|at| (*at, 1)).collect();
        answered.push((*index, 1));
        rows.push((format!("and-the-optional-question-{index}"), answered));
    }
    // An answer that selects NONE of the choices its question offers still answers it.
    let mut empty_answer: Vec<(usize, usize)> = required.iter().map(|at| (*at, 1)).collect();
    if let Some(last) = empty_answer.last_mut() {
        last.1 = 0;
    }
    rows.push((
        "one-question-answered-with-no-choice-at-all".to_string(),
        empty_answer,
    ));
    // …and one profile that answers every published question, each up to its own bound.
    rows.push((
        "every-published-question-at-its-bound".to_string(),
        state::PROFILE_TEMPLATE_QUESTIONS
            .iter()
            .enumerate()
            .map(|(index, question)| {
                (
                    index,
                    usize::try_from(question.max_selected_choices).unwrap_or(1),
                )
            })
            .collect(),
    ));

    let client = Client::new();
    for (case, answered) in rows {
        let mut request = minimal_profile(&format!("answers-{case}"));
        request["ProfileQuestions"] = Value::Array(
            answered
                .iter()
                .map(|(index, count)| answer_to(*index, *count))
                .collect(),
        );
        let created = client.create_profile(request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: a create answering the published questions is accepted, got \
             {created:?}"
        );
        let arn = member(&created, "ProfileArn").to_string();

        let read = client.get_profile(&arn, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetProfile 200, got {read:?}"
        );
        let reported = reported_questions(&read.body);

        // The rows are the questions this profile answers, in the PUBLISHED order.
        let expected_ids: Vec<String> = state::PROFILE_TEMPLATE_QUESTIONS
            .iter()
            .enumerate()
            .filter(|(index, _)| answered.iter().any(|(at, _)| at == index))
            .map(|(_, question)| question.question_id.to_string())
            .collect();
        assert_eq!(
            question_ids(&reported),
            expected_ids,
            "case {case:?}: expected the questions this profile answers, in the published \
             order, got {reported:?}"
        );

        // Each row carries the selection the request recorded for it, as a set — an answer
        // that selected nothing included.
        for (index, count) in &answered {
            let question = &state::PROFILE_TEMPLATE_QUESTIONS[*index];
            let row = reported
                .iter()
                .find(|row| text(row, "QuestionId") == question.question_id)
                .cloned()
                .unwrap_or(Value::Null);
            let expected: BTreeSet<String> = question
                .choices
                .iter()
                .take(*count)
                .map(|choice| choice.choice_id.to_string())
                .collect();
            assert_eq!(
                (selected_of(&row), text(&row, "QuestionTitle")),
                (expected, question.title.to_string()),
                "case {case:?}/{:?}: expected the recorded selection beside the published \
                 title, got {row:?}",
                question.question_id
            );
        }
    }
}

/// Rule 2: the row for a question appears exactly when a revision answers it, and the
/// questions already answered keep their own rows and selections.
#[tokio::test]
async fn answering_a_further_question_adds_exactly_its_row() {
    let (required, optional) = required_and_optional();
    let client = Client::new();

    for index in optional {
        let question = &state::PROFILE_TEMPLATE_QUESTIONS[index];
        let case = question.question_id;
        let mut request = minimal_profile(&format!("added-{case}"));
        request["ProfileQuestions"] = Value::Array(
            required
                .iter()
                .map(|required_at| answer_to(*required_at, 1))
                .collect(),
        );
        let created = client.create_profile(request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateProfile 200, got {created:?}"
        );
        let arn = member(&created, "ProfileArn").to_string();

        let before = reported_questions(&client.get_profile(&arn, None).await.body);
        assert!(
            !question_ids(&before).iter().any(|id| id == case),
            "case {case:?}: a question the create left unanswered is no answer of the profile, \
             got {before:?}"
        );

        let selected = question.choices[0].choice_id;
        let revised = client
            .update_profile(
                &arn,
                json!({ "ProfileQuestions": [{
                    "QuestionId": question.question_id,
                    "SelectedChoiceIds": [selected],
                }] }),
            )
            .await;
        assert_eq!(
            revised.status, 200,
            "case {case:?}: a revision answering that question is accepted, got {revised:?}"
        );

        let after = reported_questions(&client.get_profile(&arn, None).await.body);
        let mut expected_ids = question_ids(&before);
        let at = state::PROFILE_TEMPLATE_QUESTIONS
            .iter()
            .take(index)
            .filter(|earlier| expected_ids.iter().any(|id| id == earlier.question_id))
            .count();
        expected_ids.insert(at, case.to_string());
        assert_eq!(
            question_ids(&after),
            expected_ids,
            "case {case:?}: answering a question adds exactly its row, at the position the \
             template asks it, got {after:?}"
        );
        let added = after
            .iter()
            .find(|row| text(row, "QuestionId") == case)
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            selected_of(&added),
            [selected.to_string()].into_iter().collect(),
            "case {case:?}: the added row carries the choice the revision selected, got \
             {added:?}"
        );
    }
}
