// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the uniqueness of a `MilestoneName` within its workload.
//!
//! The rule these pin, over a TABLE of spellings rather than one recorded request:
//! "Milestone names must be unique within a workload" (`smithy_query(query="shape",
//! shape="MilestoneName")`), decided by the same loose comparison this service applies to
//! every name it meters for uniqueness — capitalization and whitespace are ignored — so a
//! spelling that differs from a recorded milestone's only in either is a modelled 409
//! `ConflictException` scoped to that workload, it consumes no milestone number, and the
//! SAME name is still free in a different workload.
//!
//! Uniqueness is a property of the milestones a workload HOLDS, so a name is taken only by a
//! milestone recorded under it: the rule is metered wherever one is RECORDED, whichever
//! operation records it — `CreateMilestone`, which exists to record one, and the upgrades
//! that keep the review as it stood before they move it (`UpgradeProfileVersion`,
//! `UpgradeLensReview`) — and an upgrade with nothing to move records none, so it takes no
//! name and is served under a name the workload already holds.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do
//! in production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use serde_json::{json, Value};

use super::workload_harness::{
    created_id, created_profile, encode_path_segment, minimal_create, pinned_profile, profiles_of,
    Answer, Client,
};

/// `MilestoneName` is `@length(min: 3, max: 100)` (`smithy_query(query="shape",
/// shape="MilestoneName")`), so every spelling a row submits stays inside that bound.
const MILESTONE_NAME_RANGE: (usize, usize) = (3, 100);

fn member<'a>(answer: &'a Answer, name: &str) -> &'a str {
    answer.body.get(name).and_then(Value::as_str).unwrap_or("")
}

async fn create_milestone(client: &Client, workload_id: &str, name: &str, token: &str) -> Answer {
    client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/milestones"),
            Some(json!({ "MilestoneName": name, "ClientRequestToken": token })),
        )
        .await
}

async fn list_milestones(client: &Client, workload_id: &str) -> Vec<Value> {
    let answer = client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/milestonesSummaries"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "expected ListMilestones 200, got {answer:?}"
    );
    answer
        .body
        .get("MilestoneSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

async fn workload(client: &Client, name: &str) -> String {
    created_id(
        &client.create(minimal_create(name, &format!("tok-{name}"))).await,
        name,
    )
}

/// The refusal a duplicate name gets: 409 `ConflictException`, `ResourceType`
/// `MILESTONE`, the `ResourceId` of the milestone already holding the name, and a message
/// naming the name AS SUBMITTED by the refused request, the workload the uniqueness is
/// scoped to and the comparison rule.
fn assert_name_conflict(
    case: &str,
    answer: &Answer,
    submitted_name: &str,
    workload_id: &str,
    stored_number: i64,
) {
    assert_eq!(
        answer.status, 409,
        "case {case:?}: expected HTTP 409, got {answer:?}"
    );
    assert_eq!(
        answer.error_code, "ConflictException",
        "case {case:?}: expected ConflictException, got {answer:?}"
    );
    assert_eq!(
        member(answer, "ResourceType"),
        "MILESTONE",
        "case {case:?}: expected ResourceType MILESTONE, got {answer:?}"
    );
    assert_eq!(
        member(answer, "ResourceId"),
        format!("{workload_id}.{stored_number}"),
        "case {case:?}: ResourceId must name the milestone holding the name, got {answer:?}"
    );
    assert_eq!(
        member(answer, "Message"),
        format!(
            "[Conflict] Milestone with name {submitted_name} already exists under workload \
             {workload_id}. Capitalization and whitespace are ignored in milestone names."
        ),
        "case {case:?}: the refusal must quote the submitted name, name its workload and \
         the comparison rule, got {answer:?}"
    );
}

/// Every spelling that differs from a recorded milestone's name only in capitalization or
/// whitespace is refused the same way, and the refusals consume no milestone number: the
/// next genuinely different name is numbered 2. The rows differ along the stored
/// spelling (plain, with inner spaces, mixed case) and, for each, along how the duplicate
/// is respelled (identical, upper, lower, padded, whitespace removed, tab-separated).
#[tokio::test]
async fn a_milestone_name_is_unique_within_its_workload_ignoring_case_and_whitespace() {
    let client = Client::new();

    for (index, stored_name) in ["ms-plain", "ms with inner spaces", "MiXeD Case Name"]
        .iter()
        .enumerate()
    {
        let case_host = format!("host-{index}");
        let workload_id = workload(&client, &case_host).await;

        let first = create_milestone(
            &client,
            &workload_id,
            stored_name,
            &format!("tok-first-{index}"),
        )
        .await;
        assert_eq!(
            first.status, 200,
            "case {stored_name:?}: the first CreateMilestone must succeed, got {first:?}"
        );
        assert_eq!(
            first.body.get("MilestoneNumber").and_then(Value::as_i64),
            Some(1),
            "case {stored_name:?}: the first milestone of a workload is number 1, got {first:?}"
        );

        for (spelling, submitted) in [
            ("identical", (*stored_name).to_string()),
            ("upper", stored_name.to_uppercase()),
            ("lower", stored_name.to_lowercase()),
            ("padded", format!("   {stored_name} ")),
            ("whitespace-removed", stored_name.replace(' ', "")),
            ("tab-separated", stored_name.replace(' ', "\t")),
        ] {
            let case = format!("{stored_name:?}/{spelling}");
            assert!(
                (MILESTONE_NAME_RANGE.0..=MILESTONE_NAME_RANGE.1).contains(&submitted.len()),
                "case {case:?}: the row must stay inside \
                 MilestoneName @length{MILESTONE_NAME_RANGE:?}, got {submitted:?}"
            );
            let refused = create_milestone(
                &client,
                &workload_id,
                &submitted,
                &format!("tok-dup-{index}-{spelling}"),
            )
            .await;
            assert_name_conflict(&case, &refused, &submitted, &workload_id, 1);
        }

        // A refused create records nothing, so the number it would have taken is still
        // free: the next ACCEPTED milestone of this workload is number 2.
        let accepted = create_milestone(
            &client,
            &workload_id,
            &format!("{stored_name}-second"),
            &format!("tok-second-{index}"),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {stored_name:?}: a genuinely different name must be accepted, got {accepted:?}"
        );
        assert_eq!(
            accepted.body.get("MilestoneNumber").and_then(Value::as_i64),
            Some(2),
            "case {stored_name:?}: a refused create must consume no milestone number, \
             got {accepted:?}"
        );

        let listed = list_milestones(&client, &workload_id).await;
        assert_eq!(
            listed.len(),
            2,
            "case {stored_name:?}: only the two accepted milestones must be recorded, \
             got {listed:?}"
        );
    }
}

/// The uniqueness is scoped to ONE workload: the same spelling, and every spelling that
/// collides with it, is free in another workload. The rows differ along the spelling the
/// second workload submits.
#[tokio::test]
async fn the_same_milestone_name_is_free_in_another_workload() {
    let client = Client::new();
    const STORED_NAME: &str = "Shared Milestone Name";

    let first_workload = workload(&client, "scope-first").await;
    let recorded = create_milestone(&client, &first_workload, STORED_NAME, "tok-scope-first").await;
    assert_eq!(
        recorded.status, 200,
        "the first CreateMilestone must succeed, got {recorded:?}"
    );

    for (index, (spelling, submitted)) in [
        ("identical", STORED_NAME.to_string()),
        ("upper", STORED_NAME.to_uppercase()),
        ("whitespace-removed", STORED_NAME.replace(' ', "")),
    ]
    .into_iter()
    .enumerate()
    {
        let other = workload(&client, &format!("scope-other-{index}")).await;
        let accepted = create_milestone(
            &client,
            &other,
            &submitted,
            &format!("tok-scope-other-{index}"),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {spelling:?}: a name recorded in another workload must be free here, \
             got {accepted:?}"
        );
        assert_eq!(
            accepted.body.get("MilestoneNumber").and_then(Value::as_i64),
            Some(1),
            "case {spelling:?}: it is this workload's first milestone, got {accepted:?}"
        );

        // …and inside THAT workload it is now taken, whichever spelling it was stored
        // under: the refusal quotes the name THIS request submitted.
        let refused = create_milestone(
            &client,
            &other,
            STORED_NAME,
            &format!("tok-scope-other-dup-{index}"),
        )
        .await;
        assert_name_conflict(
            &format!("{spelling}/repeat"),
            &refused,
            STORED_NAME,
            &other,
            1,
        );
    }
}

/// The alias AWS publishes the Well-Architected Framework lens under, which
/// [`minimal_create`] has every workload here review. A review of it is at its only
/// version, so an upgrade of that review has nothing to move.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The name the milestone an upgrade row collides with is recorded under: it carries inner
/// spaces and mixed case, so each respelling below differs from it only in what the
/// comparison ignores.
const RECORDED_NAME: &str = "Kept Before The Upgrade";

/// The spellings a row resubmits `RECORDED_NAME` under: identical, and the three kinds of
/// difference the comparison ignores. Each stays inside `MilestoneName`
/// `@length(3, 100)`, which the rows assert.
fn respellings() -> Vec<(&'static str, String)> {
    vec![
        ("identical", RECORDED_NAME.to_string()),
        ("upper", RECORDED_NAME.to_uppercase()),
        ("padded", format!("  {RECORDED_NAME} ")),
        ("whitespace-removed", RECORDED_NAME.replace(' ', "")),
    ]
}

/// `UpgradeProfileVersion`: `PUT /workloads/{WorkloadId}/profiles/{ProfileArn}/upgrade`.
/// The ARN is a non-greedy `@httpLabel`, so it travels percent-encoded in one path segment.
async fn upgrade_profile_version(
    client: &Client,
    workload_id: &str,
    profile_arn: &str,
    milestone_name: &str,
) -> Answer {
    client
        .send(
            "PUT",
            &format!(
                "/workloads/{workload_id}/profiles/{}/upgrade",
                encode_path_segment(profile_arn)
            ),
            Some(json!({ "MilestoneName": milestone_name })),
        )
        .await
}

/// `UpgradeLensReview`: `PUT /workloads/{WorkloadId}/lensReviews/{LensAlias}/upgrade`.
async fn upgrade_lens_review(
    client: &Client,
    workload_id: &str,
    lens: &str,
    milestone_name: &str,
) -> Answer {
    client
        .send(
            "PUT",
            &format!(
                "/workloads/{}/lensReviews/{}/upgrade",
                encode_path_segment(workload_id),
                encode_path_segment(lens)
            ),
            Some(json!({ "MilestoneName": milestone_name })),
        )
        .await
}

/// A workload reviewing the framework lens, with a profile associated over HTTP — which
/// pins the association at the version the profile is at — and one milestone already
/// recorded under [`RECORDED_NAME`]. `latest` revises the profile PAST the pinned version,
/// so the upgrade under test has a version to move; `None` leaves the association current,
/// so it has nothing to move.
///
/// Answers `(WorkloadId, ProfileArn, the version the association is pinned at)`.
async fn workload_holding_a_milestone(
    client: &Client,
    slug: &str,
    latest: Option<&str>,
) -> (String, String, String) {
    let workload_id = created_id(
        &client
            .create(minimal_create(slug, &format!("tok-wl-{slug}")))
            .await,
        slug,
    );
    let (profile_arn, pinned) = created_profile(client, slug).await;
    let associated = client
        .send(
            "PATCH",
            &format!("/workloads/{workload_id}/associateProfiles"),
            Some(json!({ "ProfileArns": [profile_arn] })),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "case {slug:?}: expected AssociateProfiles 200, got {associated:?}"
    );
    let recorded = create_milestone(
        client,
        &workload_id,
        RECORDED_NAME,
        &format!("tok-ms-{slug}"),
    )
    .await;
    assert_eq!(
        recorded.status, 200,
        "case {slug:?}: the milestone the row collides with must be recorded, got {recorded:?}"
    );
    if let Some(latest) = latest {
        client.revise_profile_version(&profile_arn, latest);
    }
    (workload_id, profile_arn, pinned)
}

/// An upgrade meters the `MilestoneName` it names exactly where it RECORDS a milestone under
/// it: an upgrade with a version to move keeps the association as it stood, so a name the
/// workload already holds is refused the same way `CreateMilestone` is and the refusal is
/// decided BEFORE the upgrade — the association stays where it was and the workload keeps the
/// one milestone it had — while an upgrade with nothing to move records nothing under the
/// name, so the same name is served.
///
/// The rows differ along whether the upgrade has a version to move at all, and along how the
/// taken name is respelled.
#[tokio::test]
async fn an_upgrade_meters_a_milestone_name_only_where_it_records_one() {
    let client = Client::new();

    for (index, (moving, latest, records_a_milestone)) in [
        ("with a version to move", Some("2"), true),
        ("with nothing to move", None, false),
    ]
    .into_iter()
    .enumerate()
    {
        for (spelling, submitted) in respellings() {
            let case = format!("{moving}/{spelling}");
            assert!(
                (MILESTONE_NAME_RANGE.0..=MILESTONE_NAME_RANGE.1).contains(&submitted.len()),
                "case {case:?}: the row must stay inside \
                 MilestoneName @length{MILESTONE_NAME_RANGE:?}, got {submitted:?}"
            );
            let slug = format!("upg-{index}-{spelling}");
            let (workload_id, profile_arn, pinned) =
                workload_holding_a_milestone(&client, &slug, latest).await;

            let answer =
                upgrade_profile_version(&client, &workload_id, &profile_arn, &submitted).await;
            if records_a_milestone {
                assert_name_conflict(&case, &answer, &submitted, &workload_id, 1);
            } else {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (200, ""),
                    "case {case:?}: an upgrade with nothing to move records no milestone, so \
                     the name is not taken by it and the request is served, got {answer:?}"
                );
            }

            let listed = list_milestones(&client, &workload_id).await;
            assert_eq!(
                listed.len(),
                1,
                "case {case:?}: no second milestone is recorded, got {listed:?}"
            );
            // Either way the association is still pinned where it was: a refused upgrade is
            // refused before the move, and an upgrade with nothing to move has nothing to
            // re-pin.
            assert_eq!(
                profiles_of(&client, &workload_id, &case).await,
                vec![pinned_profile(&profile_arn, &pinned, &slug)],
                "case {case:?}: the association must stay where it was"
            );
        }
    }
}

/// The counterpart, so the rule above is not vacuous: an upgrade naming a milestone name
/// its workload does NOT hold is served, and records one exactly when it has a version to
/// move. The rows differ along whether there is a move to record.
#[tokio::test]
async fn an_upgrade_under_a_free_milestone_name_is_served() {
    let client = Client::new();

    for (index, (case, latest, recorded_milestones)) in [
        ("with a version to move", Some("2"), 2),
        ("with nothing to move", None, 1),
    ]
    .into_iter()
    .enumerate()
    {
        let slug = format!("free-{index}");
        let (workload_id, profile_arn, _) =
            workload_holding_a_milestone(&client, &slug, latest).await;

        let served = upgrade_profile_version(
            &client,
            &workload_id,
            &profile_arn,
            &format!("{RECORDED_NAME} once more"),
        )
        .await;
        assert_eq!(
            (served.status, served.error_code.as_str()),
            (200, ""),
            "case {case:?}: a free milestone name must be served, got {served:?}"
        );
        assert_eq!(
            list_milestones(&client, &workload_id).await.len(),
            recorded_milestones,
            "case {case:?}: an upgrade records a milestone exactly when it has a move to \
             record"
        );
    }
}

/// The same rule, through the other operation that keeps a milestone before it moves a
/// review: `UpgradeLensReview` of a review that is already at its lens's only version has
/// nothing to move, so it records no milestone and takes no name — a `MilestoneName` the
/// workload already holds is served rather than refused, however it is respelled, and so is a
/// free one. (`super::workload_lens_review_upgrade` pins the refusal where such an upgrade
/// DOES move a review and so does record a milestone under the name.)
#[tokio::test]
async fn a_lens_review_upgrade_with_nothing_to_move_takes_no_milestone_name() {
    let client = Client::new();

    for (spelling, submitted) in respellings() {
        let slug = format!("lens-upg-{spelling}");
        let (workload_id, _, _) = workload_holding_a_milestone(&client, &slug, None).await;

        let served = upgrade_lens_review(&client, &workload_id, FRAMEWORK_LENS, &submitted).await;
        assert_eq!(
            (served.status, served.error_code.as_str()),
            (200, ""),
            "case {spelling:?}: an upgrade with nothing to move records no milestone, so the \
             name the workload holds is not taken by it, got {served:?}"
        );
        let listed = list_milestones(&client, &workload_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {spelling:?}: an upgrade with nothing to move records no milestone, got \
             {listed:?}"
        );
    }

    let (workload_id, _, _) = workload_holding_a_milestone(&client, "lens-upg-free", None).await;
    let served = upgrade_lens_review(
        &client,
        &workload_id,
        FRAMEWORK_LENS,
        &format!("{RECORDED_NAME} once more"),
    )
    .await;
    assert_eq!(
        (served.status, served.error_code.as_str()),
        (200, ""),
        "case \"free\": a free milestone name must be served, got {served:?}"
    );
    assert_eq!(
        list_milestones(&client, &workload_id).await.len(),
        1,
        "case \"free\": an upgrade with nothing to move records no milestone"
    );
}
