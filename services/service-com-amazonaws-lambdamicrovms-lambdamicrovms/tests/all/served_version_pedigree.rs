// SPDX-License-Identifier: CC0-1.0

//! Which version an account's OWN MicroVM image publishes, and the base-image pedigree a
//! build on it records, driven over the same router the emulator boots with Amazon S3
//! mounted beside this service on one engine.
//!
//! RULE: an image publishes the LATEST version it is serving — the highest of the versions
//! a client may launch from it, whatever order their availability was published in — so
//! that one version is what `latestActiveImageVersion` reports, what a launch that pins no
//! version runs, and what a create or update that pins no `baseImageVersion` records as
//! its base-image pedigree; an image serving none publishes nothing, and such a build then
//! records this service's initial version label.
//!
//! The cases differ along WHAT the base image holds and serves: one served version;
//! several, built in order; several with an OLDER one published available again after the
//! newest; the newest served version taken by a delete; and none served at all. Every row
//! is asserted on all three paths that report the pedigree — the create response, the
//! single-version read and the version listing row — because the pedigree is resolved once
//! and persisted on the version record.
//!
//! The wire harness (`call`, `image_body`, …) is the one `microvm_lifecycle` owns, the
//! Amazon S3 router and the object staging are `image_build_outcome`'s, and the create,
//! update, status-publication and settlement helpers are `image_version_pedigree`'s,
//! because a settled build can only be driven with the owner of objects on the same
//! engine.

use serde_json::json;
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    FIRST_IMAGE_VERSION, VERSION_STATUS_ACTIVE, VERSION_STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::image_build_outcome::{emulator, get_image, get_version, stage_object};
use crate::image_version_deletion::delete_version;
use crate::image_version_pedigree::{
    create, publish_status, settled_version, text, update, version_row,
};
use crate::microvm_lifecycle::run_microvm;

/// The bucket and key the staged code artifact lives at, which is the address the
/// harness's default `codeArtifact` names, so every build here is SERVED and settles on
/// the success branch.
const ARTIFACT_BUCKET: &str = "artifacts";
const ARTIFACT_KEY: &str = "app.zip";

/// Create the base image `name` and drive it until it holds `generations` SETTLED
/// versions, handing back its ARN and the versions it holds, oldest first.
///
/// Each generation is one configuration update of the image, and an image admits the next
/// update once the version it is building has settled, so each round waits for that
/// CONDITION rather than for any span of time.
async fn base_image(
    router: &MultiServiceRouter,
    name: &str,
    generations: usize,
) -> (String, Vec<String>) {
    let created = create(router, name, json!({})).await;
    let image_arn = text(&created, "imageArn");
    let mut versions = vec![text(&created, "imageVersion")];
    settled_version(router, &image_arn, &versions[0], name).await;
    for _ in 1..generations {
        let updated = update(router, &image_arn, name, json!({}), name).await;
        let next = text(&updated, "imageVersion");
        settled_version(router, &image_arn, &next, name).await;
        versions.push(next);
    }
    (image_arn, versions)
}

/// What an unpinned build on `base_image_arn` records as its `baseImageVersion`, read off
/// each of the three paths that report it, asserted equal to `pedigree`.
async fn assert_pedigree(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    base_image_arn: &str,
    pedigree: &str,
) {
    let built = create(
        router,
        name,
        json!({"baseImageArn": base_image_arn.to_string()}),
    )
    .await;
    let image_arn = text(&built, "imageArn");
    let image_version = text(&built, "imageVersion");
    let created = text(&built, "baseImageVersion");
    assert_eq!(
        created, pedigree,
        "case {case:?}: the create reports baseImageVersion {pedigree:?}, got {created:?} in {built}"
    );

    let (status, read) = get_version(router, &image_arn, &image_version).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the version reads back: got {status} {read}"
    );
    let stored = text(&read, "baseImageVersion");
    assert_eq!(
        stored, pedigree,
        "case {case:?}: the version read reports baseImageVersion {pedigree:?}, got \
         {stored:?} in {read}"
    );

    let row = version_row(router, &image_arn, &image_version, case).await;
    let listed = text(&row, "baseImageVersion");
    assert_eq!(
        listed, pedigree,
        "case {case:?}: the listing row reports baseImageVersion {pedigree:?}, got \
         {listed:?} in {row}"
    );
}

/// RULE: an image publishes the LATEST version it is serving, so that version is what its
/// own read reports as `latestActiveImageVersion` and what a build naming it as a base
/// image records as its pedigree — whatever order the availability of its versions was
/// published in, and whichever of them a delete has taken; an image serving none publishes
/// nothing, and the build then records the initial version label.
#[tokio::test]
async fn an_image_publishes_the_latest_version_it_serves() {
    let router = emulator();
    stage_object(&router, ARTIFACT_BUCKET, ARTIFACT_KEY).await;

    // One settled build: the image serves the first version it built.
    let (one_arn, one) = base_image(&router, "served-one", 1).await;

    // Two settled builds, in order: the image serves both, and the latest of them is the
    // one built last.
    let (two_arn, two) = base_image(&router, "served-two", 2).await;

    // The same, with the OLDER version published available AGAIN afterwards: that adds to
    // what the image serves without making it the latest version served.
    let (republished_arn, republished) = base_image(&router, "served-republished", 2).await;
    publish_status(
        &router,
        &republished_arn,
        &republished[0],
        VERSION_STATUS_ACTIVE,
        "the older version published available again",
    )
    .await;

    // Two settled builds, the newest taken by a delete: what the image serves is the older
    // version again, which no delete has touched.
    let (deleted_arn, deleted) = base_image(&router, "served-deleted", 2).await;
    let (status, deletion) = delete_version(&router, &deleted_arn, &deleted[1]).await;
    assert_eq!(
        status, 200,
        "deleting the newest served version: got {status} {deletion}"
    );

    // Every version taken out of service: the image serves nothing at all.
    let (unserved_arn, unserved) = base_image(&router, "served-none", 2).await;
    for version in &unserved {
        publish_status(
            &router,
            &unserved_arn,
            version,
            VERSION_STATUS_INACTIVE,
            "every version taken out of service",
        )
        .await;
    }

    // Rows: what the base image holds and serves, the version it therefore publishes, and
    // the pedigree an unpinned build naming it records.
    let rows: Vec<(&str, String, Option<String>, String)> = vec![
        (
            "serving the one version it built",
            one_arn,
            Some(one[0].clone()),
            one[0].clone(),
        ),
        (
            "serving two versions, built in order",
            two_arn,
            Some(two[1].clone()),
            two[1].clone(),
        ),
        (
            "serving two versions, the older one published available last",
            republished_arn,
            Some(republished[1].clone()),
            republished[1].clone(),
        ),
        (
            "serving the older version after a delete took the newest",
            deleted_arn,
            Some(deleted[0].clone()),
            deleted[0].clone(),
        ),
        (
            "serving no version at all",
            unserved_arn,
            None,
            FIRST_IMAGE_VERSION.to_string(),
        ),
    ];

    for (index, (case, base_image_arn, serving, pedigree)) in rows.iter().enumerate() {
        let (status, image) = get_image(&router, base_image_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the base image reads back: got {status} {image}"
        );
        let reported = image["latestActiveImageVersion"]
            .as_str()
            .map(str::to_string);
        assert_eq!(
            &reported, serving,
            "case {case:?}: expected latestActiveImageVersion {serving:?}, got \
             {reported:?} in {image}"
        );

        assert_pedigree(
            &router,
            case,
            &format!("served-build-{index}"),
            base_image_arn,
            pedigree,
        )
        .await;
    }
}

/// RULE, on the launch path: the version a MicroVM run that pins none is placed on is the
/// LATEST version the image serves — the same one the image's own read and a build's
/// resolved pedigree name — so publishing an older version available again does not move a
/// launch onto it.
#[tokio::test]
async fn a_launch_that_pins_no_version_runs_the_latest_served_version() {
    let router = emulator();
    stage_object(&router, ARTIFACT_BUCKET, ARTIFACT_KEY).await;

    let (image_arn, versions) = base_image(&router, "launch-latest-served", 2).await;
    let latest = versions[1].clone();
    let older = versions[0].clone();
    publish_status(
        &router,
        &image_arn,
        &older,
        VERSION_STATUS_ACTIVE,
        "the older version published available again",
    )
    .await;

    let case = "a launch pinning no version, with the older version published last";
    let (status, run) = run_microvm(&router, json!({"imageIdentifier": image_arn.clone()})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the launch got {status} {run}"
    );
    let launched = text(&run, "imageVersion");
    assert_eq!(
        launched, latest,
        "case {case:?}: expected the launch on {latest:?}, got {launched:?} in {run}"
    );

    let (status, image) = get_image(&router, &image_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the image reads back: got {status} {image}"
    );
    let serving = text(&image, "latestActiveImageVersion");
    assert_eq!(
        serving, latest,
        "case {case:?}: expected latestActiveImageVersion {latest:?}, got {serving:?} in \
         {image}"
    );

    // The same version the launch and the image's read name is the pedigree a build on
    // this image as a BASE image records: one answer to "which version does it publish?".
    assert_pedigree(
        &router,
        case,
        "launch-latest-served-build",
        &image_arn,
        &latest,
    )
    .await;
}
