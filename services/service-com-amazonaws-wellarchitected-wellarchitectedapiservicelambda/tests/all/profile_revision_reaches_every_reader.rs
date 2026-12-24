// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a PUBLISHED revision of a profile reaching every reader of it:
//! `UpdateProfile` (`PATCH /profiles/{ProfileArn}`), then the three projections of the same
//! stored profile — `GetProfile`, the `ListProfiles` summary, and the association a workload
//! reports (`GetWorkload`).
//!
//! The rules pinned here, each over a TABLE of revisions rather than over one request:
//!
//! 1. A SELECTION THE PUBLISHED TEMPLATE ADMITS IS RECORDED. A `ProfileQuestionUpdate`
//!    selecting up to `MaxSelectedChoices` of the choices one published question offers is
//!    accepted (200) and recorded whole, however many choices it names — the model caps the
//!    size of no selection, so the only bound is the one the service's own profile template
//!    publishes for that question.
//! 2. A REVISION IS PUBLISHED AS THE NEXT VERSION, AND EVERY READER SEES IT. A revision that
//!    changes what a profile records moves it to the next of the service's revision numbers,
//!    and the revised description, that version and the recorded selection are what the
//!    update answers AND what every later read of that profile reports: `GetProfile`, the
//!    profile's `ListProfiles` summary, and the workload the profile is associated with.
//! 3. A PROFILE REPORTS THE QUESTIONS IT HAS ANSWERED. A read of a profile carries one row
//!    per question the profile holds an answer to, so a question the create left unanswered
//!    has no row at all — a client discovers it, and the catalog it answers it from, by
//!    reading the published template — and the row appears once a revision answers it.
//!
//! The rows differ along how many choices the revision selects (one, two, and the published
//! maximum) and along WHICH members it carries (the questions, the description, or both), so
//! the rules are pinned over a set of revisions rather than over the one a recording holds.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{
    created_id, is_profile_version, member, minimal_create, multi_choice_question_index,
    profiles_of, Answer, Client, PROFILE_DESCRIPTION,
};

/// The description a revision writes, inside the modelled `ProfileDescription`
/// `@length(3, 100)` (`smithy_query(query="shape", shape="ProfileDescription")`) and
/// different from the one a create carries (`PROFILE_DESCRIPTION`), so a reader reporting
/// the pre-revision text is visible.
const REVISED_DESCRIPTION: &str = "a profile revised while under test";

/// One revision under test.
struct RevisionCase {
    case: &'static str,
    /// How many of the multi-choice question's choices the revision selects — `0` for a
    /// revision that names no question at all.
    choices: usize,
    /// Whether the revision carries a new `ProfileDescription`.
    revises_description: bool,
}

/// The question whose published `MaxSelectedChoices` admits more than one choice, and the
/// most it admits: the question a revision of several choices has to answer.
fn multi_choice_question() -> &'static state::ProfileTemplateQuestionEntry {
    &state::PROFILE_TEMPLATE_QUESTIONS[multi_choice_question_index()]
}

/// The `ProfileQuestions` a create carries: one choice of every question the published
/// template asks an ANSWER of, and nothing for a question it does not
/// (`ProfileTemplateQuestionEntry::answer_required`), so the profile every row starts from
/// has no answer at all to the question [`unanswered_question`] names.
fn answers_of_the_required_questions() -> Value {
    Value::Array(
        state::PROFILE_TEMPLATE_QUESTIONS
            .iter()
            .filter(|question| question.answer_required)
            .map(|question| {
                let selected: Vec<&str> = question
                    .choices
                    .iter()
                    .take(usize::try_from(question.min_selected_choices).unwrap_or(0).max(1))
                    .map(|choice| choice.choice_id)
                    .collect();
                json!({ "QuestionId": question.question_id, "SelectedChoiceIds": selected })
            })
            .collect(),
    )
}

/// The question the published template asks that a create does NOT have to answer: the one a
/// created profile holds no answer to, so a read of it carries no row for that question
/// until a revision answers it.
fn unanswered_question() -> &'static state::ProfileTemplateQuestionEntry {
    state::PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .find(|question| !question.answer_required)
        .expect("the published template asks a question a create may leave unanswered")
}

/// The first `count` choices the multi-choice question offers, as a selection a request
/// sends and a read reports.
fn selection(count: usize) -> BTreeSet<String> {
    multi_choice_question()
        .choices
        .iter()
        .take(count)
        .map(|choice| choice.choice_id.to_string())
        .collect()
}

/// The version a revision moves a profile to: the service numbers a profile's revisions as
/// a dotted `<major>.<minor>.<patch>` and a revision advances the MAJOR component, starting
/// the rest over. Computed from the version the create answered rather than read back out
/// of the service.
fn next_version(current: &str, case: &str) -> String {
    let major: u64 = current
        .split('.')
        .next()
        .unwrap_or_default()
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a dotted version, got {current:?}"));
    format!("{}.0.0", major + 1)
}

/// The `Profile` an answer carries, as a JSON object.
fn profile_of(answer: &Answer) -> Value {
    answer
        .body
        .get("Profile")
        .cloned()
        .unwrap_or(Value::Null)
}

/// One member of `profile` as a string, empty when it carries none.
fn text(profile: &Value, name: &str) -> String {
    profile
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The row `ProfileQuestions` reports for `question_id`, or `Value::Null` when the profile
/// reports no row for that question at all.
fn question_row(profile: &Value, question_id: &str) -> Value {
    profile
        .get("ProfileQuestions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| text(row, "QuestionId") == question_id)
        .cloned()
        .unwrap_or(Value::Null)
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

/// Assert the revised description and version `profile` must report, whichever reader
/// reported it.
fn assert_revised_text(case: &str, reader: &str, profile: &Value, description: &str, version: &str) {
    assert_eq!(
        text(profile, "ProfileDescription"),
        description,
        "case {case:?}/{reader}: expected the revised ProfileDescription {description:?}, got \
         {profile:?}"
    );
    assert_eq!(
        text(profile, "ProfileVersion"),
        version,
        "case {case:?}/{reader}: expected the profile at version {version:?}, got {profile:?}"
    );
}

/// Rules 1, 2 and 3, over the table of revisions this module documents.
#[tokio::test]
async fn a_revision_the_template_admits_is_published_and_read_back_by_every_reader() {
    let client = Client::new();
    let question = multi_choice_question();
    let maximum = usize::try_from(question.max_selected_choices).unwrap_or(1);
    assert!(
        maximum > 1 && maximum < question.choices.len(),
        "case \"published-bound\": the question a revision of several choices answers must \
         admit more than one of the choices it offers and fewer than all of them, got \
         {maximum} of {} choices",
        question.choices.len()
    );

    let rows = [
        RevisionCase {
            case: "one-choice",
            choices: 1,
            revises_description: true,
        },
        RevisionCase {
            case: "two-choices",
            choices: 2,
            revises_description: true,
        },
        RevisionCase {
            case: "every-choice-the-published-bound-admits",
            choices: maximum,
            revises_description: true,
        },
        RevisionCase {
            case: "questions-only",
            choices: 2,
            revises_description: false,
        },
        RevisionCase {
            case: "description-only",
            choices: 0,
            revises_description: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let name = format!("revision-{case}");

        // A profile that answers every question the template asks an answer of, and not the
        // multi-choice question the revision below answers.
        let request = json!({
            "ProfileName": name,
            "ProfileDescription": PROFILE_DESCRIPTION,
            "ProfileQuestions": answers_of_the_required_questions(),
            "ClientRequestToken": format!("tok-{name}"),
        });
        let created = client.create_profile(request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateProfile 200, got {created:?}"
        );
        let arn = member(&created, "ProfileArn").to_string();
        let created_version = member(&created, "ProfileVersion").to_string();
        assert!(
            is_profile_version(&created_version),
            "case {case:?}: expected a dotted ProfileVersion, got {created_version:?}"
        );

        // Rule 3: the question this profile has not answered is no answer of it, so the read
        // carries no row for it at all.
        let read = client.get_profile(&arn, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetProfile 200, got {read:?}"
        );
        let unanswered = question_row(&profile_of(&read), unanswered_question().question_id);
        assert_eq!(
            unanswered,
            Value::Null,
            "case {case:?}: a question the create left unanswered must not be reported as one \
             of the profile's answers, got {unanswered:?}"
        );

        // The revision itself. A revision that names no question leaves the answer the create
        // recorded for the multi-choice question — its first choice — in place.
        let expected_selection = selection(if row.choices > 0 { row.choices } else { 1 });
        let mut revision = json!({});
        if row.choices > 0 {
            revision["ProfileQuestions"] = json!([{
                "QuestionId": question.question_id,
                "SelectedChoiceIds": expected_selection.iter().cloned().collect::<Vec<String>>(),
            }]);
        }
        let expected_description = if row.revises_description {
            revision["ProfileDescription"] = json!(REVISED_DESCRIPTION);
            REVISED_DESCRIPTION
        } else {
            PROFILE_DESCRIPTION
        };
        let revised = client.update_profile(&arn, revision).await;
        assert_eq!(
            revised.status, 200,
            "case {case:?}: a revision the published template admits is accepted, got {revised:?}"
        );
        let expected_version = next_version(&created_version, case);
        assert_revised_text(
            case,
            "UpdateProfile",
            &profile_of(&revised),
            expected_description,
            &expected_version,
        );
        assert_eq!(
            selected_of(&question_row(&profile_of(&revised), question.question_id)),
            expected_selection,
            "case {case:?}: the revision must record every choice it selected, got {revised:?}"
        );

        // Rule 2, reader by reader. GetProfile first.
        let read = client.get_profile(&arn, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetProfile 200, got {read:?}"
        );
        assert_revised_text(
            case,
            "GetProfile",
            &profile_of(&read),
            expected_description,
            &expected_version,
        );
        assert_eq!(
            selected_of(&question_row(&profile_of(&read), question.question_id)),
            expected_selection,
            "case {case:?}: GetProfile must report the recorded selection, got {read:?}"
        );

        // …the profile's own summary in the listing…
        let listed = client
            .list_profiles(&format!("ProfileNamePrefix={name}"))
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListProfiles 200, got {listed:?}"
        );
        let summaries: Vec<Value> = listed
            .body
            .get("ProfileSummaries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let summary = summaries
            .iter()
            .find(|summary| text(summary, "ProfileArn") == arn)
            .cloned()
            .unwrap_or(Value::Null);
        assert_revised_text(
            case,
            "ListProfiles",
            &summary,
            expected_description,
            &expected_version,
        );

        // …and the workload the profile is associated with, which pins the version it is at.
        let workload_id = created_id(
            &client.create(minimal_create(&name, &format!("wl-{name}"))).await,
            case,
        );
        let associated = client
            .send(
                "PATCH",
                &format!("/workloads/{workload_id}/associateProfiles"),
                Some(json!({ "ProfileArns": [arn.clone()] })),
            )
            .await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: expected AssociateProfiles 200, got {associated:?}"
        );
        let associations = profiles_of(&client, &workload_id, case).await;
        assert_eq!(
            associations,
            vec![json!({
                "ProfileArn": arn,
                "ProfileVersion": expected_version,
                "ProfileName": name,
                "ProfileDescription": expected_description,
            })],
            "case {case:?}: the workload must report the profile at the revision it is \
             associated with, got {associations:?}"
        );

        // Rule 3's other half: once a revision answers the question the create left out, the
        // profile reports it as a row, carrying the published text beside the choice selected.
        let added_id = unanswered_question().question_id;
        let added_choice = unanswered_question().choices[0].choice_id;
        let answered_now = client
            .update_profile(
                &arn,
                json!({ "ProfileQuestions": [{
                    "QuestionId": added_id,
                    "SelectedChoiceIds": [added_choice],
                }] }),
            )
            .await;
        assert_eq!(
            answered_now.status, 200,
            "case {case:?}: answering a question the create left out is accepted, got \
             {answered_now:?}"
        );
        let read_back = client.get_profile(&arn, None).await;
        let added = question_row(&profile_of(&read_back), added_id);
        assert_eq!(
            (selected_of(&added), text(&added, "QuestionTitle")),
            (
                [added_choice.to_string()].into_iter().collect(),
                unanswered_question().title.to_string(),
            ),
            "case {case:?}: the question the revision answered must be a row carrying its \
             published text, got {added:?}"
        );
    }
}
