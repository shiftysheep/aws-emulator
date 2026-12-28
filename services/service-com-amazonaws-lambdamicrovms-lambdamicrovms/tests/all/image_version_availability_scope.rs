// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHOSE record a MicroVM image version's availability belongs to,
//! driven over the same router the emulator boots.
//!
//! RULE: `MicrovmImageVersionSummary$status` is "the availability status of the version:
//! ACTIVE (can be used by RunMicrovm) or INACTIVE (blocked from launching new MicroVMs)"
//! (`smithy_query(query="shape", shape="MicrovmImageVersionSummary")`) and the one
//! operation that publishes a status is addressed at ONE version
//! (`smithy_query(query="operation", operation="UpdateMicrovmImageVersion")`), so a
//! version's `status` — and the `updatedAt` that records a write of it — changes only
//! where that status was published for THAT version, never as a side effect of another
//! version of the same image becoming the latest active one. An image therefore holds as
//! many launchable versions as have been made active, and each of them still launches.
//!
//! Each test states that rule and exercises it over a SET of inputs: the rows differ in
//! how many generations the image holds, in which of them a publication addresses, and in
//! the availability it publishes. The wire harness (`emulator`, `call`, `image_body`,
//! `poll_until`, `run_microvm`, …) is the one `microvm_lifecycle` owns, the version read
//! and the publication are `base_image_release_as_of`'s, and the version listing is
//! `image_version_listing`'s.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    next_image_version, FIRST_IMAGE_VERSION, VERSION_STATE_SUCCESSFUL, VERSION_STATUS_ACTIVE,
    VERSION_STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::base_image_release_as_of::{
    get_version, poll_until_updatable, update_image, update_version_status,
};
use crate::image_version_listing::list_versions;
use crate::microvm_image_and_instance_paths::get_image;
use crate::microvm_lifecycle::{call, emulator, image_body, poll_until, run_microvm};

/// Create the image `name` and hand back the version its create minted.
async fn create_image(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(name, json!({}))),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: creating {name:?} expected 201, got {status} {created}"
    );
    created["imageVersion"]
        .as_str()
        .unwrap_or(FIRST_IMAGE_VERSION)
        .to_string()
}

/// Look again until the version `image_version` of `identifier` reports the state its
/// build settles on, so no assertion races a build that is still in flight.
pub(crate) async fn poll_until_built(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    image_version: &str,
) {
    poll_until(
        case,
        &format!("the build of version {image_version} of {identifier} has settled"),
        || async {
            let (status, read) = get_version(router, identifier, image_version).await;
            status == 200 && read["state"].as_str() == Some(VERSION_STATE_SUCCESSFUL)
        },
    )
    .await;
}

/// An image named `name` holding `count` built generations, oldest first.
///
/// The first is the create's; each further one is minted by an `UpdateMicrovmImage`, the
/// path a client adds a generation by, and every build is polled to its settlement.
async fn image_with_generations(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    count: usize,
) -> Vec<String> {
    let mut generations = vec![create_image(router, case, name).await];
    poll_until_built(router, case, name, &generations[0]).await;
    while generations.len() < count {
        poll_until_updatable(router, name, case).await;
        let (status, updated) = update_image(router, name, name, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: minting a further generation of {name:?} expected 200, got {status} \
             {updated}"
        );
        let minted = updated["imageVersion"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| {
                next_image_version(generations.iter().map(String::as_str).collect::<Vec<&str>>())
            });
        poll_until_built(router, case, name, &minted).await;
        generations.push(minted);
    }
    generations
}

/// The record of every generation in `generations`, keyed by version, read one by one.
async fn records_of(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    generations: &[String],
) -> Vec<(String, Value)> {
    let mut records = Vec::new();
    for image_version in generations {
        let (status, read) = get_version(router, identifier, image_version).await;
        assert_eq!(
            status, 200,
            "case {case:?}: reading version {image_version} expected 200, got {status} {read}"
        );
        records.push((image_version.clone(), read));
    }
    records
}

/// The listing row each of `generations` has, keyed by version — the listing and the
/// single-version read project the same record, so each row must equal that read.
async fn assert_rows_match_reads(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    records: &[(String, Value)],
) {
    let (status, body) = list_versions(router, identifier, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the version listing of {identifier} expected 200, got {status} {body}"
    );
    let rows = body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items is a list, got {body}"))
        .clone();
    for (image_version, read) in records {
        let row = rows
            .iter()
            .find(|row| row["imageVersion"] == json!(image_version))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing holds a row for version {image_version}, got {body}")
            });
        assert_eq!(
            row, read,
            "case {case:?}: the row for version {image_version} is that version's own record, got \
             {row} and {read}"
        );
    }
}

/// The image's `latestActiveImageVersion`.
async fn latest_active(router: &MultiServiceRouter, case: &str, identifier: &str) -> Option<String> {
    let (status, image) = get_image(router, identifier).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading {identifier:?} expected 200, got {status} {image}"
    );
    image["latestActiveImageVersion"]
        .as_str()
        .map(str::to_string)
}

/// RULE: a further generation of an image becoming the latest active one writes no other
/// generation's record, so every generation whose build succeeded is still reported ACTIVE
/// — by its own read and by its listing row alike — however many generations were built
/// after it.
#[tokio::test]
async fn a_newly_built_generation_blocks_no_other_generation() {
    let router = emulator();

    // Rows differ in how many generations the image holds, which is what the rule
    // generalises over: the degenerate single generation, the recorded pair, and a third
    // generation built after both.
    let rows: Vec<(&str, &str, usize)> = vec![
        ("one generation", "avail-one", 1),
        ("two generations", "avail-two", 2),
        ("three generations", "avail-three", 3),
    ];

    for (case, name, count) in rows {
        let generations = image_with_generations(&router, case, name, count).await;
        let records = records_of(&router, case, name, &generations).await;
        for (image_version, read) in &records {
            assert_eq!(
                read["state"].as_str(),
                Some(VERSION_STATE_SUCCESSFUL),
                "case {case:?}: version {image_version}'s build has settled, got {read}"
            );
            assert_eq!(
                read["status"].as_str(),
                Some(VERSION_STATUS_ACTIVE),
                "case {case:?}: version {image_version} was never blocked, so it is still \
                 {VERSION_STATUS_ACTIVE}, got {:?}",
                read["status"]
            );
        }
        assert_rows_match_reads(&router, case, name, &records).await;

        // The image's own pointer still names the LATEST of them, which is the one member
        // a further build moves.
        let newest = generations.last().cloned();
        assert_eq!(
            latest_active(&router, case, name).await,
            newest,
            "case {case:?}: the newest built generation is the latest active one"
        );
    }
}

/// RULE: a status publication writes the availability of the version it ADDRESSES — and
/// the stamp recording that write — and of no other version of the image, whichever
/// availability it publishes and whichever generation it names.
#[tokio::test]
async fn a_status_publication_writes_no_other_generation_s_availability() {
    let router = emulator();

    let case_setup = "setting up three generations";
    let name = "avail-publications";
    let generations = image_with_generations(&router, case_setup, name, 3).await;
    let oldest = generations[0].clone();
    let middle = generations[1].clone();
    let newest = generations[2].clone();

    // Rows differ in which generation the publication addresses — the oldest, the one in
    // between, the newest — and in the availability it publishes, including the one the
    // record already carries. The expectation is the same every time: only the addressed
    // record moves, and the image publishes the LATEST generation it still serves.
    let rows: Vec<(&str, &str, &str, Option<&str>)> = vec![
        (
            "blocking the oldest generation",
            oldest.as_str(),
            VERSION_STATUS_INACTIVE,
            Some(newest.as_str()),
        ),
        (
            "publishing the oldest generation active again",
            oldest.as_str(),
            VERSION_STATUS_ACTIVE,
            Some(newest.as_str()),
        ),
        (
            "publishing the availability the record already carries",
            oldest.as_str(),
            VERSION_STATUS_ACTIVE,
            Some(newest.as_str()),
        ),
        (
            "publishing the generation in between",
            middle.as_str(),
            VERSION_STATUS_ACTIVE,
            Some(newest.as_str()),
        ),
        (
            "blocking the newest generation",
            newest.as_str(),
            VERSION_STATUS_INACTIVE,
            Some(middle.as_str()),
        ),
        (
            "blocking the generation in between as well",
            middle.as_str(),
            VERSION_STATUS_INACTIVE,
            Some(oldest.as_str()),
        ),
        (
            "blocking the last generation it serves",
            oldest.as_str(),
            VERSION_STATUS_INACTIVE,
            None,
        ),
    ];

    for (case, addressed, published, expected_pointer) in rows {
        let before = records_of(&router, case, name, &generations).await;

        let (status, answer) = update_version_status(&router, name, addressed, published).await;
        assert_eq!(
            status, 200,
            "case {case:?}: publishing {published} for {addressed} expected 200, got {status} \
             {answer}"
        );
        assert_eq!(
            answer["status"].as_str(),
            Some(published),
            "case {case:?}: the answer reports the availability it wrote, got {answer}"
        );

        let after = records_of(&router, case, name, &generations).await;
        for ((image_version, was), (_, now)) in before.iter().zip(after.iter()) {
            if image_version == addressed {
                assert_eq!(
                    now["status"].as_str(),
                    Some(published),
                    "case {case:?}: the addressed version {image_version} carries the published \
                     availability, got {now}"
                );
                continue;
            }
            assert_eq!(
                now, was,
                "case {case:?}: version {image_version} was not addressed, so nothing of its \
                 record may be written, got {now} after {was}"
            );
        }
        assert_rows_match_reads(&router, case, name, &after).await;

        // "The latest active version of the MicroVM image": the LATEST of the versions the
        // image serves, so publishing ACTIVE adds the addressed generation to them and
        // blocking one removes it — leaving the newest generation that is still served, and
        // none at all once the last of them is blocked.
        assert_eq!(
            latest_active(&router, case, name).await.as_deref(),
            expected_pointer,
            "case {case:?}: expected latestActiveImageVersion {expected_pointer:?}"
        );
    }
}

/// RULE: ACTIVE means the version "can be used by RunMicrovm", so a generation that was
/// never blocked still launches a MicroVM after newer generations have been built — and
/// the one blocked by a publication is refused, whichever generation it is.
#[tokio::test]
async fn an_older_generation_that_was_never_blocked_still_launches() {
    let router = emulator();

    let case = "launching each generation of a three-generation image";
    let name = "avail-launch";
    let generations = image_with_generations(&router, case, name, 3).await;

    // Every generation the image holds launches, oldest included: each row pins one.
    for image_version in &generations {
        let (status, run) = run_microvm(
            &router,
            json!({"imageIdentifier": name, "imageVersion": image_version}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a MicroVM pinned to the active version {image_version} launches, got \
             {status} {run}"
        );
    }

    // The control: the availability a publication DOES write is the one that blocks a
    // launch, so the oldest generation stops launching exactly when it is blocked.
    let oldest = generations[0].as_str();
    let (status, blocked) = update_version_status(&router, name, oldest, VERSION_STATUS_INACTIVE)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: blocking version {oldest} expected 200, got {status} {blocked}"
    );
    let (status, refused) = run_microvm(
        &router,
        json!({"imageIdentifier": name, "imageVersion": oldest}),
    )
    .await;
    assert_eq!(
        status, 409,
        "case {case:?}: a MicroVM pinned to a blocked version is refused, got {status} {refused}"
    );

    // And the generations the publication did not address still launch.
    for image_version in &generations[1..] {
        let (status, run) = run_microvm(
            &router,
            json!({"imageIdentifier": name, "imageVersion": image_version}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: version {image_version} was not addressed, so it still launches, got \
             {status} {run}"
        );
    }
}
