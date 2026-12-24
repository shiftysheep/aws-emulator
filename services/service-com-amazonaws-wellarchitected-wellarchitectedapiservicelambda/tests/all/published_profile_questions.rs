// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the PUBLISHED profile questionnaire: the questions
//! `GetProfileTemplate` serves, and the question rows `GetProfile` reports a profile's
//! answers beside.
//!
//! The rules pinned here, each over a TABLE of rows rather than over one request:
//!
//! 1. PUBLISHED VOCABULARY. The service publishes ONE profile template, and the questions it
//!    asks are the published ones: their `QuestionId`s, in the published order, each
//!    offering the `ChoiceId`s published for it. That vocabulary is what
//!    `CreateProfile`/`UpdateProfile` take as `ProfileQuestionUpdate$QuestionId` and
//!    `$SelectedChoiceIds`, so a client built against the published catalog has to be able to
//!    send exactly these. The ids, the order, the first question's title and its choices are
//!    written out below rather than read back out of the table under test.
//! 2. A PROFILE IS THAT TEMPLATE, ANSWERED. A read of a profile reports one row per question
//!    the profile has ANSWERED — in the published order, carrying that question's own title,
//!    description, choice catalog and selection bounds (the very values `GetProfileTemplate`
//!    serves for it) beside the choices this profile selected for it — and no row at all for
//!    a question it has not answered, which a client discovers from the template instead.
//!    Each row's text is cross-checked against the template response rather than against a
//!    constant, so a projection that invented text for one reader and not the other cannot
//!    pass.
//! 3. SELECTION BOUNDS ARE PER QUESTION. A question published as asking for exactly one of
//!    its choices refuses a larger selection, while a question whose published bound admits
//!    several records every choice selected and reports them all on a later read.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client lives in `super::workload_harness`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::workload_harness::{member, minimal_profile, Client};

/// The questions the published profile template asks, in the order it publishes them: the
/// `QuestionId` each is named by on the wire, and whether a `CreateProfile` that leaves it
/// unanswered is refused.
///
/// SOURCE: the questionnaire the Well-Architected Tool publishes. Its first question asks
/// for the organization's phase of cloud adoption (`org-cloud-adoption-phase`), followed by
/// the questions about the profile's own workloads and, last, the one about the type of
/// organization around them; the service names the questions a create must answer in the
/// `ValidationException` it refuses an incomplete create with, and the question published
/// last is not among them.
///
/// (QuestionId, a create must answer it)
const PUBLISHED_QUESTIONS: &[(&str, bool)] = &[
    ("org-cloud-adoption-phase", true),
    ("profile-business-priorities", true),
    ("profile-workload-lifecycle", true),
    ("profile-industry", true),
    ("profile-industry-type", false),
];

/// The title the published template gives its first question.
const PUBLISHED_ADOPTION_PHASE_TITLE: &str = "What is the current cloud adoption phase for \
                                              the organization architecting or operating the \
                                              workloads in this profile?";

/// The choices that question offers, in the published order: the phases of the AWS Cloud
/// Adoption Framework, each with the `ChoiceId` a selection names it by and the
/// `ChoiceTitle` published for it.
///
/// (ChoiceId, ChoiceTitle)
const PUBLISHED_ADOPTION_PHASE_CHOICES: &[(&str, &str)] = &[
    ("adoption-envision", "Envision Adoption Phase"),
    ("adoption-align", "Align Adoption Phase"),
    ("adoption-launch", "Launch Adoption Phase"),
    ("adoption-scale", "Scale Adoption Phase"),
    ("adoption-optimize", "Post-Adoption Optimization Phase"),
];

/// The modelled bounds of the members a question carries: `QuestionId` `@length(1, 128)`,
/// `QuestionTitle` `@length(1, 512)`, `QuestionDescription` `@length(1, 1024)`,
/// `ChoiceId` `@length(1, 64)`, `ChoiceTitle` `@length(1, 512)` and `ChoiceDescription`
/// `@length(1, 1024)` (`smithy_query(query="shape",
/// shape="ProfileTemplateQuestion,ProfileTemplateChoice")`).
const MAX_QUESTION_ID: usize = 128;
/// See [`MAX_QUESTION_ID`].
const MAX_CHOICE_ID: usize = 64;
/// See [`MAX_QUESTION_ID`].
const MAX_TITLE: usize = 512;
/// See [`MAX_QUESTION_ID`].
const MAX_DESCRIPTION: usize = 1024;

/// One member of a JSON object as a string, empty when the object carries none.
fn text(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `TemplateQuestions` the published template serves, in the order it serves them.
async fn template_questions(client: &Client) -> Vec<Value> {
    let answer = client.get_profile_template().await;
    assert_eq!(
        answer.status, 200,
        "case \"template\": expected GetProfileTemplate 200, got {answer:?}"
    );
    answer
        .body
        .get("ProfileTemplate")
        .and_then(|template| template.get("TemplateQuestions"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The choices of `question` as `(ChoiceId, ChoiceTitle)` pairs, in the order it offers
/// them.
fn choice_pairs(question: &Value) -> Vec<(String, String)> {
    question
        .get("QuestionChoices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|choice| (text(choice, "ChoiceId"), text(choice, "ChoiceTitle")))
        .collect()
}

/// The `MaxSelectedChoices` the served template publishes for `question_id` — how many
/// choices of it one answer may select.
fn published_maximum(served: &[Value], question_id: &str) -> usize {
    served
        .iter()
        .find(|question| text(question, "QuestionId") == question_id)
        .and_then(|question| question.get("MaxSelectedChoices"))
        .and_then(Value::as_i64)
        .and_then(|maximum| usize::try_from(maximum).ok())
        .unwrap_or(1)
}

/// An answer to `question_id` selecting `count` of the choices that question offers, read
/// off the template the service serves rather than off the table under test.
fn answer_to(served: &[Value], question_id: &str, count: usize) -> Value {
    let question = served
        .iter()
        .find(|question| text(question, "QuestionId") == question_id)
        .unwrap_or_else(|| panic!("case {question_id:?}: the template must publish the question"));
    let selected: Vec<String> = choice_pairs(question)
        .into_iter()
        .take(count)
        .map(|(choice_id, _)| choice_id)
        .collect();
    json!({ "QuestionId": question_id, "SelectedChoiceIds": selected })
}

/// Rule 1, over every published question and over every choice of the first one.
#[tokio::test]
async fn the_template_publishes_its_questions_and_choices_in_the_published_order() {
    let client = Client::new();
    let served = template_questions(&client).await;

    let published: Vec<String> = PUBLISHED_QUESTIONS
        .iter()
        .map(|(question_id, _)| (*question_id).to_string())
        .collect();
    let answered: Vec<String> = served
        .iter()
        .map(|question| text(question, "QuestionId"))
        .collect();
    assert_eq!(
        answered, published,
        "case \"published-questions\": the template must ask the published questions in the \
         published order, got {answered:?}"
    );

    for question in &served {
        let case = text(question, "QuestionId");
        let choices = choice_pairs(question);
        assert!(
            !case.is_empty() && case.len() <= MAX_QUESTION_ID,
            "case {case:?}: QuestionId is @length(1, {MAX_QUESTION_ID}), got {} characters",
            case.len()
        );
        for member_name in ["QuestionTitle", "QuestionDescription"] {
            let value = text(question, member_name);
            let bound = if member_name == "QuestionTitle" {
                MAX_TITLE
            } else {
                MAX_DESCRIPTION
            };
            assert!(
                !value.is_empty() && value.len() <= bound,
                "case {case:?}: {member_name} is published text within @length(1, {bound}), got \
                 {value:?}"
            );
        }
        let minimum = question
            .get("MinSelectedChoices")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        let maximum = question
            .get("MaxSelectedChoices")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        // A question's bounds have to be satisfiable by the choices it offers: at least one
        // choice may be selected, no more than the question publishes, and never more than it
        // offers.
        assert!(
            (0..=maximum).contains(&minimum)
                && maximum >= 1
                && usize::try_from(maximum).unwrap_or(usize::MAX) <= choices.len(),
            "case {case:?}: expected 0 <= Min <= Max <= {} choices, got {minimum} and {maximum}",
            choices.len()
        );
        let distinct: BTreeSet<&String> = choices.iter().map(|(choice_id, _)| choice_id).collect();
        assert_eq!(
            distinct.len(),
            choices.len(),
            "case {case:?}: a question offers each choice once, got {choices:?}"
        );
        for (choice_id, title) in &choices {
            assert!(
                !choice_id.is_empty() && choice_id.len() <= MAX_CHOICE_ID,
                "case {case:?}: ChoiceId is @length(1, {MAX_CHOICE_ID}), got {choice_id:?}"
            );
            assert!(
                !title.is_empty() && title.len() <= MAX_TITLE,
                "case {case:?}/{choice_id:?}: ChoiceTitle is published text within \
                 @length(1, {MAX_TITLE}), got {title:?}"
            );
        }
    }

    // The first published question, whose own text and choices the catalog carries: the
    // phases of cloud adoption, under the ids a selection names them by.
    let adoption = served.first().cloned().unwrap_or(Value::Null);
    assert_eq!(
        text(&adoption, "QuestionTitle"),
        PUBLISHED_ADOPTION_PHASE_TITLE,
        "case \"org-cloud-adoption-phase\": expected the published title, got {adoption:?}"
    );
    let expected_choices: Vec<(String, String)> = PUBLISHED_ADOPTION_PHASE_CHOICES
        .iter()
        .map(|(choice_id, title)| ((*choice_id).to_string(), (*title).to_string()))
        .collect();
    assert_eq!(
        choice_pairs(&adoption),
        expected_choices,
        "case \"org-cloud-adoption-phase\": expected the published phases, got {adoption:?}"
    );
    assert_eq!(
        (
            adoption.get("MinSelectedChoices").and_then(Value::as_i64),
            adoption.get("MaxSelectedChoices").and_then(Value::as_i64),
        ),
        (Some(1), Some(1)),
        "case \"org-cloud-adoption-phase\": the published question asks for one phase, got \
         {adoption:?}"
    );
}

/// Rule 2. The rows differ along WHICH published questions the profile answers and how many
/// choices each answer selects, so the reported catalog is pinned over a set of profiles
/// rather than over one.
#[tokio::test]
async fn a_profile_reports_the_published_row_of_every_question_it_answers() {
    let client = Client::new();
    let served = template_questions(&client).await;
    let required: Vec<&str> = PUBLISHED_QUESTIONS
        .iter()
        .filter(|(_, must_answer)| *must_answer)
        .map(|(question_id, _)| *question_id)
        .collect();
    let optional: Vec<&str> = PUBLISHED_QUESTIONS
        .iter()
        .filter(|(_, must_answer)| !*must_answer)
        .map(|(question_id, _)| *question_id)
        .collect();

    // (case, the questions this profile answers, how many choices each answer selects)
    let mut rows: Vec<(String, Vec<&str>, usize)> =
        vec![("every-required-question".to_string(), required.clone(), 1)];
    for question_id in &optional {
        let mut answered = required.clone();
        answered.push(question_id);
        rows.push((format!("and-the-optional-{question_id}"), answered, 1));
    }
    // …and one that answers a question with as many choices as its published bound admits, so
    // the reported row is pinned over a selection of several choices as well as of one.
    let several: Vec<&str> = PUBLISHED_QUESTIONS
        .iter()
        .filter(|(question_id, must_answer)| {
            *must_answer && published_maximum(&served, question_id) > 1
        })
        .map(|(question_id, _)| *question_id)
        .collect();
    for question_id in several {
        rows.push((
            format!("several-choices-of-{question_id}"),
            required.clone(),
            published_maximum(&served, question_id),
        ));
    }

    for (case, answered, choices) in rows {
        let mut request = minimal_profile(&format!("published-{case}"));
        request["ProfileQuestions"] = Value::Array(
            answered
                .iter()
                .map(|question_id| {
                    let count = if published_maximum(&served, question_id) >= choices {
                        choices
                    } else {
                        1
                    };
                    answer_to(&served, question_id, count)
                })
                .collect(),
        );
        let sent = request["ProfileQuestions"].clone();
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
        let reported = read
            .body
            .get("Profile")
            .and_then(|profile| profile.get("ProfileQuestions"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        // The rows are the questions this profile ANSWERS, in the PUBLISHED order — not the
        // questions it has left unanswered, not the order the request listed them in, and not
        // the order their ids sort in.
        let expected_ids: Vec<String> = PUBLISHED_QUESTIONS
            .iter()
            .map(|(question_id, _)| (*question_id).to_string())
            .filter(|question_id| answered.iter().any(|named| named == question_id))
            .collect();
        let reported_ids: Vec<String> = reported
            .iter()
            .map(|question| text(question, "QuestionId"))
            .collect();
        assert_eq!(
            reported_ids, expected_ids,
            "case {case:?}: expected every question this profile answers in the published \
             order, got {reported:?}"
        );
        // …so a question this profile has not answered is no answer of it and has no row.
        for (question_id, _) in PUBLISHED_QUESTIONS {
            assert!(
                answered.contains(question_id)
                    || !reported_ids.iter().any(|reported| reported == question_id),
                "case {case:?}: {question_id:?} is unanswered by this profile and must not be \
                 reported as one of its answers, got {reported:?}"
            );
        }

        for row in &reported {
            let question_id = text(row, "QuestionId");
            let published = served
                .iter()
                .find(|question| text(question, "QuestionId") == question_id)
                .cloned()
                .unwrap_or(Value::Null);
            for member_name in [
                "QuestionTitle",
                "QuestionDescription",
                "QuestionChoices",
                "MinSelectedChoices",
                "MaxSelectedChoices",
            ] {
                assert_eq!(
                    row.get(member_name),
                    published.get(member_name),
                    "case {case:?}/{question_id:?}: {member_name} must be the template's own, \
                     got {row:?}"
                );
            }
            // …and the selection is the one the request recorded for that question, as a set.
            let expected: BTreeSet<String> = sent
                .as_array()
                .into_iter()
                .flatten()
                .filter(|update| text(update, "QuestionId") == question_id)
                .filter_map(|update| update.get("SelectedChoiceIds"))
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            let selected: BTreeSet<String> = row
                .get("SelectedChoiceIds")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            assert_eq!(
                selected, expected,
                "case {case:?}/{question_id:?}: expected the choices the request selected, got \
                 {row:?}"
            );
        }
    }
}

/// Rule 3, over every published question: the selection one choice past its published
/// maximum is refused, and a selection OF that maximum is recorded and read back whole.
#[tokio::test]
async fn the_published_bound_decides_how_many_choices_one_question_takes() {
    let client = Client::new();
    let served = template_questions(&client).await;
    let created = client.create_profile(minimal_profile("published-bounds")).await;
    assert_eq!(
        created.status, 200,
        "case \"bounds\": expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();

    for question in &served {
        let question_id = text(question, "QuestionId");
        let maximum = usize::try_from(
            question
                .get("MaxSelectedChoices")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        )
        .unwrap_or(0);
        let offered = choice_pairs(question).len();

        if offered > maximum {
            let case = format!("{question_id}-past-its-maximum");
            let refused = client
                .update_profile(
                    &arn,
                    json!({ "ProfileQuestions": [answer_to(&served, &question_id, maximum + 1)] }),
                )
                .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: a selection of {} choices is past the published maximum of \
                 {maximum}, got {refused:?}",
                maximum + 1
            );
        }

        let case = format!("{question_id}-at-its-maximum");
        let accepted = client
            .update_profile(
                &arn,
                json!({ "ProfileQuestions": [answer_to(&served, &question_id, maximum)] }),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: a selection of {maximum} choices is within the published bound, got \
             {accepted:?}"
        );

        let read = client.get_profile(&arn, None).await;
        let reported: BTreeSet<String> = read
            .body
            .get("Profile")
            .and_then(|profile| profile.get("ProfileQuestions"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|row| text(row, "QuestionId") == question_id)
            .filter_map(|row| row.get("SelectedChoiceIds"))
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let expected: BTreeSet<String> = choice_pairs(question)
            .into_iter()
            .take(maximum)
            .map(|(choice_id, _)| choice_id)
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: every choice the update selected must be recorded, got {read:?}"
        );
    }
}
