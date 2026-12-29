// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for an `UpgradeLensReview` that has NOTHING TO MOVE.
//!
//! The rule pinned here, over a TABLE of reviews rather than one recorded request: the
//! upgrade moves a lens review to the lens's LATEST published version and keeps the review
//! as it stood in the milestone the request names — so a review that is ALREADY against that
//! version has nothing to move and nothing to keep. Such a request writes nothing at all: no
//! milestone, no re-pin, no `UpdatedAt`. It is still the empty success the operation models,
//! whatever `MilestoneName` it names: this operation meters a name where a milestone is
//! RECORDED under it, so a request that records none takes none and one a milestone of the
//! workload already holds is served here (`super::milestone_name_uniqueness`).
//!
//! What each test adds:
//!
//! 1. Over a table of reviews with no version to move to — an AWS-official lens, a lens this
//!    emulator ships no content for, and a custom lens the review is already at the latest
//!    version of — the upgrade answers 200 and records no milestone, however many times it is
//!    repeated and whichever free `MilestoneName` it names.
//! 2. The counterpart, so the rule is not vacuous: a review with a later version to move to
//!    records exactly one milestone under the name the request named, and the SECOND upgrade
//!    — the one with nothing left to move — records none, so the workload keeps exactly one
//!    milestone.
//!
//! `super::workload_lens_review_upgrade` pins what a MOVING upgrade writes; this suite is
//! about what an upgrade with nothing to move must leave alone.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`; the lens import and publish helpers are the ones
//! `super::custom_lens_import` and `super::custom_lens_versions` already spell.

use serde_json::{json, Value};

use super::custom_lens_import::{import, imported_arn, lens_document, wait_for_the_import_to_land};
use super::custom_lens_versions::create_version;
use super::workload_harness::{
    created_id, encode_path_segment, minimal_create, updated_at_of, Answer, Client,
};

/// The alias AWS publishes the Well-Architected Framework lens under.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// A lens alias AWS publishes that this emulator's official-lens catalog carries no content
/// for, so it has no version a review of it could be at.
const UNSHIPPED_LENS: &str = "games";

/// `PUT /workloads/{WorkloadId}/lensReviews/{LensAlias}/upgrade`, the wire form of
/// `UpgradeLensReview`: both labels are non-greedy, so each travels percent-encoded in one
/// path segment, and `MilestoneName` travels in the body.
async fn upgrade(client: &Client, workload_id: &str, lens: &str, milestone_name: &str) -> Answer {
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

/// The `(MilestoneNumber, MilestoneName)` pairs `ListMilestones` reports for a workload.
async fn milestones(client: &Client, workload_id: &str, case: &str) -> Vec<(i64, String)> {
    let answer = client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/milestonesSummaries"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListMilestones 200, got {answer:?}"
    );
    answer
        .body
        .get("MilestoneSummaries")
        .and_then(Value::as_array)
        .map(|summaries| {
            summaries
                .iter()
                .map(|summary| {
                    (
                        summary
                            .get("MilestoneNumber")
                            .and_then(Value::as_i64)
                            .unwrap_or_default(),
                        summary
                            .get("MilestoneName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `LensReview` a read of one review answers with.
async fn lens_review(client: &Client, workload_id: &str, lens: &str, case: &str) -> Value {
    let answer = client
        .send(
            "GET",
            &format!(
                "/workloads/{}/lensReviews/{}",
                encode_path_segment(workload_id),
                encode_path_segment(lens)
            ),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetLensReview 200, got {answer:?}"
    );
    answer.body.get("LensReview").cloned().unwrap_or(Value::Null)
}

/// A workload created over HTTP reviewing `lenses`.
async fn created_workload(client: &Client, slug: &str, lenses: &[&str]) -> String {
    let mut request = minimal_create(&format!("wl-{slug}"), &format!("tok-wl-{slug}"));
    request["Lenses"] = json!(lenses);
    created_id(&client.create(request).await, slug)
}

/// Import a fresh custom lens and publish it as `version`; answers the lens ARN.
async fn custom_lens_at(client: &Client, slug: &str, questions: usize, version: &str) -> String {
    let document = lens_document(
        &format!("Lens for {slug}"),
        None,
        &[("governance", questions, 2)],
    )
    .to_string();
    let arn = imported_arn(
        &import(client, &document, None, &format!("tok-import-{slug}"), None).await,
        slug,
    );
    wait_for_the_import_to_land();
    let published = create_version(client, &arn, version, Some(true), &format!("tok-pub-{slug}")).await;
    assert_eq!(
        published.status, 200,
        "case {slug:?}: expected CreateLensVersion 200, got {published:?}"
    );
    arn
}

/// Rule 1. An upgrade of a review that is already against its lens's latest version writes
/// nothing, however often it is repeated: the review is untouched, the workload's
/// `UpdatedAt` does not move, and the milestone list stays empty — so the names those
/// requests carried are all still free.
#[tokio::test]
async fn an_upgrade_with_nothing_to_move_records_no_milestone() {
    let client = Client::new();
    let custom_lens = custom_lens_at(&client, "settled", 2, "1.0").await;

    // (case, the lens the workload reviews, the spelling the upgrade names it by)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "an-official-lens-at-its-only-version",
            FRAMEWORK_LENS.to_string(),
            FRAMEWORK_LENS.to_string(),
        ),
        (
            "a-lens-this-emulator-ships-no-content-for",
            UNSHIPPED_LENS.to_string(),
            UNSHIPPED_LENS.to_string(),
        ),
        (
            "a-custom-lens-already-at-its-latest-version",
            custom_lens.clone(),
            custom_lens.clone(),
        ),
    ];

    for (case, reviewed, named_by) in rows {
        let workload_id = created_workload(&client, case, &[reviewed.as_str()]).await;
        let before_review = lens_review(&client, &workload_id, &named_by, case).await;
        let before_updated_at = updated_at_of(&client, &workload_id, case).await;

        // The SAME name twice, and a second name after it: none of them is recorded, so
        // none of them is ever taken.
        for (attempt, milestone_name) in [
            ("first", format!("milestone of {case}")),
            ("repeat", format!("milestone of {case}")),
            ("another-name", format!("another milestone of {case}")),
        ] {
            let answer = upgrade(&client, &workload_id, &named_by, &milestone_name).await;
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (200, ""),
                "case {case:?}/{attempt:?}: an upgrade with nothing to move must answer its \
                 empty success, got {answer:?}"
            );
            assert!(
                milestones(&client, &workload_id, case).await.is_empty(),
                "case {case:?}/{attempt:?}: it must record no milestone, got {:?}",
                milestones(&client, &workload_id, case).await
            );
        }

        assert_eq!(
            lens_review(&client, &workload_id, &named_by, case).await,
            before_review,
            "case {case:?}: the review must be exactly as it was"
        );
        assert_eq!(
            updated_at_of(&client, &workload_id, case).await,
            before_updated_at,
            "case {case:?}: a request that wrote nothing must not move UpdatedAt"
        );
    }
}

/// Rule 2. The counterpart: the upgrade that DOES move the review records exactly one
/// milestone under the name it was given, and a second upgrade — with nothing left to move —
/// records none, so the workload holds one milestone.
///
/// The rows differ along how many versions were published after the lens was associated, so
/// the rule is checked where the review is one version behind and where it is several.
#[tokio::test]
async fn upgrading_twice_records_one_milestone() {
    for (case, later_versions) in [
        ("one-later-version", vec!["2.0"]),
        ("two-later-versions", vec!["2.0", "3.0"]),
    ] {
        let client = Client::new();
        let arn = custom_lens_at(&client, case, 2, "1.0").await;
        let workload_id = created_workload(&client, case, &[arn.as_str()]).await;

        for (index, version) in later_versions.iter().enumerate() {
            let document = lens_document(
                &format!("Lens for {case} revision {index}"),
                None,
                &[("governance", index + 3, 2)],
            )
            .to_string();
            let reimported = import(
                &client,
                &document,
                Some(&arn),
                &format!("tok-reimport-{case}-{index}"),
                None,
            )
            .await;
            assert_eq!(
                reimported.status, 200,
                "case {case:?}: the update import must be accepted, got {reimported:?}"
            );
            wait_for_the_import_to_land();
            let published = create_version(
                &client,
                &arn,
                version,
                Some(false),
                &format!("tok-pub-{case}-{index}"),
            )
            .await;
            assert_eq!(
                published.status, 200,
                "case {case:?}: publishing {version} must succeed, got {published:?}"
            );
        }

        let milestone_name = format!("before upgrading {case}");
        let first = upgrade(&client, &workload_id, &arn, &milestone_name).await;
        assert_eq!(
            (first.status, first.error_code.as_str()),
            (200, ""),
            "case {case:?}: the upgrade that moves the review must answer 200, got {first:?}"
        );
        assert_eq!(
            milestones(&client, &workload_id, case).await,
            vec![(1, milestone_name.clone())],
            "case {case:?}: a moving upgrade records the milestone it was asked for"
        );
        let moved = lens_review(&client, &workload_id, &arn, case).await;
        assert_eq!(
            moved.get("LensVersion").and_then(Value::as_str),
            later_versions.last().copied(),
            "case {case:?}: the review must be at the lens's latest version, got {moved:?}"
        );

        // The second upgrade has nothing left to move, so it records nothing. It names a
        // DIFFERENT milestone name here only to keep the two requests apart; the name the
        // first upgrade recorded would be served just as well, because this operation's
        // upgrade with nothing to move records no milestone and so takes no name
        // (`super::milestone_name_uniqueness`).
        let again = upgrade(
            &client,
            &workload_id,
            &arn,
            &format!("{milestone_name} again"),
        )
        .await;
        assert_eq!(
            (again.status, again.error_code.as_str()),
            (200, ""),
            "case {case:?}: repeating the upgrade under a free milestone name must be \
             served, got {again:?}"
        );
        assert_eq!(
            milestones(&client, &workload_id, case).await,
            vec![(1, milestone_name.clone())],
            "case {case:?}: the repeat records no second milestone"
        );
        assert_eq!(
            lens_review(&client, &workload_id, &arn, case).await,
            moved,
            "case {case:?}: the repeat leaves the review where the first upgrade put it"
        );
    }
}
