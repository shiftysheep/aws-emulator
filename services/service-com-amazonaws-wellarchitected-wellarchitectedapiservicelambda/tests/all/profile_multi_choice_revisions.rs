// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a revision that selects SEVERAL choices of one published profile
//! question, over every question the template publishes such a bound for.
//!
//! The rules pinned here, each over a TABLE of rows rather than over one request:
//!
//! 1. THE PUBLISHED BOUND IS PER QUESTION, AND THE QUESTIONS ABOUT A PROFILE'S WORKLOADS
//!    ADMIT SEVERAL CHOICES. `ProfileTemplateQuestion$MaxSelectedChoices` is the most choices
//!    one answer to that question selects, and the template publishes it question by question:
//!    a question about one attribute of the organization asks for exactly one of its choices,
//!    while a question about the SET of workloads a profile covers — a set that spans
//!    industries and lifecycle phases at once — admits more than one.
//! 2. A SELECTION THE PUBLISHED BOUND ADMITS IS RECORDED AND REACHES EVERY READER. For every
//!    question whose published maximum admits several, a revision selecting any number of its
//!    choices up to that maximum is accepted (200), moves the profile to the next of the
//!    service's revision numbers, and is what every later read of the profile reports: the
//!    profile itself (`GetProfile`), its `ListProfiles` summary and the workload it is
//!    associated with (`GetWorkload`).
//!
//! The rows span what the rules generalise over: every published question (rule 1, bounds and
//! wording) and, for rule 2, every multi-choice question crossed with every selection size
//! from two up to its published maximum.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::workload_harness::{
    created_id, every_required_answer, member, minimal_create, profiles_of, Client,
    PROFILE_DESCRIPTION,
};

/// The description a revision writes, inside the modelled `ProfileDescription`
/// `@length(3, 100)` (`smithy_query(query="shape", shape="ProfileDescription")`) and
/// different from the one a create carries (`PROFILE_DESCRIPTION`), so a reader still
/// reporting the pre-revision text is visible.
const REVISED_DESCRIPTION: &str = "a profile revised across several choices";

/// The selection bounds the service's profile template publishes, question by question:
/// `(QuestionId, MinSelectedChoices, MaxSelectedChoices)`.
///
/// SOURCE: the questionnaire the Well-Architected Tool publishes, which `GetProfileTemplate`
/// serves and which is the only place a client discovers a `QuestionId` or the bound on an
/// answer to it; the model publishes no value for either member
/// (`smithy_query(query="shape", shape="ProfileTemplateQuestion")` states only
/// `@range(min: 0)`). Written out here rather than read back off the table under test, so a
/// change that narrows a question's bound — and with it the answers a client may send — fails
/// instead of re-stating itself.
const PUBLISHED_BOUNDS: &[(&str, i64, i64)] = &[
    ("org-cloud-adoption-phase", 1, 1),
    ("profile-business-priorities", 1, 1),
    ("profile-workload-lifecycle", 1, 1),
    ("profile-industry", 1, 3),
    ("profile-industry-type", 1, 1),
];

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

/// The `ChoiceId`s `question` offers, in the published order.
fn offered_choices(question: &Value) -> Vec<String> {
    question
        .get("QuestionChoices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|choice| text(choice, "ChoiceId"))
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

/// The `Profile` an answer carries, as a JSON object.
fn profile_of(body: &Value) -> Value {
    body.get("Profile").cloned().unwrap_or(Value::Null)
}

/// Assert the revised description and version `profile` must report, whichever reader
/// reported it.
fn assert_revised(case: &str, reader: &str, profile: &Value, version: &str) {
    assert_eq!(
        (
            text(profile, "ProfileDescription"),
            text(profile, "ProfileVersion"),
        ),
        (REVISED_DESCRIPTION.to_string(), version.to_string()),
        "case {case:?}/{reader}: expected the revised description {REVISED_DESCRIPTION:?} at \
         version {version:?}, got {profile:?}"
    );
}

/// Rule 1, over every published question: the bound the template publishes for it, and that a
/// question admitting several choices offers more choices than one answer may select.
#[tokio::test]
async fn the_template_publishes_its_selection_bound_question_by_question() {
    let client = Client::new();
    let served = template_questions(&client).await;

    let published: Vec<(String, i64, i64)> = PUBLISHED_BOUNDS
        .iter()
        .map(|(question_id, minimum, maximum)| ((*question_id).to_string(), *minimum, *maximum))
        .collect();
    let reported: Vec<(String, i64, i64)> = served
        .iter()
        .map(|question| {
            (
                text(question, "QuestionId"),
                question
                    .get("MinSelectedChoices")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1),
                question
                    .get("MaxSelectedChoices")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1),
            )
        })
        .collect();
    assert_eq!(
        reported, published,
        "case \"published-bounds\": the template must publish its questions with the bounds \
         published for them, got {reported:?}"
    );

    for question in &served {
        let case = text(question, "QuestionId");
        let maximum = question
            .get("MaxSelectedChoices")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        let offered = i64::try_from(offered_choices(question).len()).unwrap_or(i64::MAX);
        assert!(
            maximum < offered,
            "case {case:?}: the published maximum must leave a selection past it, got a maximum \
             of {maximum} over {offered} choices"
        );
    }

    let several: Vec<String> = reported
        .iter()
        .filter(|(_, _, maximum)| *maximum > 1)
        .map(|(question_id, _, _)| question_id.clone())
        .collect();
    assert!(
        !several.is_empty(),
        "case \"several-choices\": the template asks at least one question whose published bound \
         admits several of its choices, got {reported:?}"
    );
}

/// Rule 2, over every multi-choice published question crossed with every selection size its
/// published maximum admits.
#[tokio::test]
async fn a_multi_choice_revision_is_recorded_and_read_back_by_every_reader() {
    let client = Client::new();
    let served = template_questions(&client).await;

    for question in &served {
        let question_id = text(question, "QuestionId");
        let maximum = usize::try_from(
            question
                .get("MaxSelectedChoices")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        )
        .unwrap_or(0);
        let offered = offered_choices(question);

        for count in 2..=maximum {
            let case = format!("{question_id}-selecting-{count}");
            // The choices this row selects: `count` of the ones the SERVED template offers for
            // this question, taken from the end of its catalog so the selection is not the one
            // a create's own answer already carries.
            let expected_selection: BTreeSet<String> =
                offered.iter().rev().take(count).cloned().collect();

            let name = format!("multi-{question_id}-{count}");
            let created = client
                .create_profile(json!({
                    "ProfileName": name,
                    "ProfileDescription": PROFILE_DESCRIPTION,
                    "ProfileQuestions": every_required_answer(),
                    "ClientRequestToken": format!("tok-{name}"),
                }))
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected CreateProfile 200, got {created:?}"
            );
            let arn = member(&created, "ProfileArn").to_string();
            let created_version = member(&created, "ProfileVersion").to_string();

            let revised = client
                .update_profile(
                    &arn,
                    json!({
                        "ProfileDescription": REVISED_DESCRIPTION,
                        "ProfileQuestions": [{
                            "QuestionId": question_id,
                            "SelectedChoiceIds": expected_selection
                                .iter()
                                .cloned()
                                .collect::<Vec<String>>(),
                        }],
                    }),
                )
                .await;
            assert_eq!(
                revised.status, 200,
                "case {case:?}: a selection of {count} choices is within the published maximum of \
                 {maximum}, got {revised:?}"
            );

            // The version a revision publishes: the service numbers a profile's revisions as a
            // dotted `<major>.<minor>.<patch>` and a revision advances the MAJOR component,
            // starting the rest over. Computed from the version the create answered.
            let major: u64 = created_version
                .split('.')
                .next()
                .unwrap_or_default()
                .parse()
                .unwrap_or_else(|_| {
                    panic!("case {case:?}: expected a dotted version, got {created_version:?}")
                });
            let expected_version = format!("{}.0.0", major + 1);

            let answered = profile_of(&revised.body);
            assert_revised(&case, "UpdateProfile", &answered, &expected_version);
            assert_eq!(
                selected_of(&question_row(&answered, &question_id)),
                expected_selection,
                "case {case:?}: the revision must record every choice it selected, got {revised:?}"
            );

            // Reader by reader: the profile itself…
            let read = client.get_profile(&arn, None).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected GetProfile 200, got {read:?}"
            );
            let stored = profile_of(&read.body);
            assert_revised(&case, "GetProfile", &stored, &expected_version);
            assert_eq!(
                selected_of(&question_row(&stored, &question_id)),
                expected_selection,
                "case {case:?}: GetProfile must report the recorded selection, got {read:?}"
            );

            // …its own summary in the listing…
            let listed = client
                .list_profiles(&format!("ProfileNamePrefix={name}"))
                .await;
            assert_eq!(
                listed.status, 200,
                "case {case:?}: expected ListProfiles 200, got {listed:?}"
            );
            let summary = listed
                .body
                .get("ProfileSummaries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|summary| text(summary, "ProfileArn") == arn)
                .cloned()
                .unwrap_or(Value::Null);
            assert_revised(&case, "ListProfiles", &summary, &expected_version);

            // …and the workload the profile is associated with.
            let workload_id = created_id(
                &client.create(minimal_create(&name, &format!("wl-{name}"))).await,
                &case,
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
            let associations = profiles_of(&client, &workload_id, &case).await;
            assert_eq!(
                associations,
                vec![json!({
                    "ProfileArn": arn,
                    "ProfileVersion": expected_version,
                    "ProfileName": name,
                    "ProfileDescription": REVISED_DESCRIPTION,
                })],
                "case {case:?}: the workload must report the profile at the revision it is \
                 associated with, got {associations:?}"
            );
        }
    }
}
